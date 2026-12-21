//! 防重放的行为契约：每一层防线单独失效时，下一层必须还在。

use solana_replay_demo::{
    keypair, pubkey, transfer_tx, Bank, Instruction, Message, Transaction, TxError,
    MAX_PROCESSING_AGE, MAX_RECENT_BLOCKHASHES,
};

const SOL: u64 = 1_000_000_000;

fn funded_bank() -> (
    Bank,
    solana_replay_demo::SigningKey,
    solana_replay_demo::SigningKey,
) {
    let mut bank = Bank::new();
    let alice = keypair(1);
    let bob = keypair(2);
    bank.deposit(pubkey(&alice), 1_000 * SOL);
    (bank, alice, bob)
}

// ------------------------------------------------------------ 第一层：时间窗

#[test]
fn fresh_transaction_lands() {
    let (mut bank, alice, bob) = funded_bank();
    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());

    let outcome = bank.process_transaction(&tx).expect("新鲜交易应当成功");
    assert_eq!(outcome.lamports_transferred, SOL);
    assert_eq!(bank.balance(&pubkey(&bob)), SOL);
}

#[test]
fn blockhash_valid_up_to_age_150() {
    let (mut bank, alice, bob) = funded_bank();
    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());

    bank.advance_slots(MAX_PROCESSING_AGE as u64);
    assert_eq!(
        bank.blockhash_age(&tx.message.recent_blockhash),
        Some(MAX_PROCESSING_AGE)
    );
    assert!(
        bank.process_transaction(&tx).is_ok(),
        "年龄正好 {} 仍在上链窗口内",
        MAX_PROCESSING_AGE
    );
}

#[test]
fn blockhash_rejected_at_age_151() {
    let (mut bank, alice, bob) = funded_bank();
    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());

    bank.advance_slots(MAX_PROCESSING_AGE as u64 + 1);
    // 即使去重层被绕过，时间窗也挡住了
    bank.clear_status_cache();
    assert_eq!(
        bank.process_transaction(&tx),
        Err(TxError::BlockhashNotFound)
    );
    assert_eq!(bank.balance(&pubkey(&bob)), 0);
}

#[test]
fn expired_blockhash_is_still_remembered() {
    let (mut bank, alice, bob) = funded_bank();
    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());

    bank.advance_slots(200);
    // 200 < 300：队列里还留着，只是过期了
    assert!(bank.blockhash_age(&tx.message.recent_blockhash).is_some());
    assert_eq!(
        bank.process_transaction(&tx),
        Err(TxError::BlockhashNotFound)
    );
}

#[test]
fn evicted_blockhash_is_unknown() {
    let (mut bank, alice, bob) = funded_bank();
    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());

    bank.advance_slots(MAX_RECENT_BLOCKHASHES as u64 + 1);
    assert_eq!(bank.blockhash_age(&tx.message.recent_blockhash), None);
    assert_eq!(
        bank.process_transaction(&tx),
        Err(TxError::BlockhashNotFound)
    );
}

// ------------------------------------------------------------ 第二层：签名绑定

#[test]
fn rewriting_blockhash_breaks_signature() {
    let (mut bank, alice, bob) = funded_bank();
    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());
    bank.advance_slots(MAX_PROCESSING_AGE as u64 + 50);

    // 攻击者把 blockhash 换成新鲜的，签名却没法跟着换
    let mut forged = tx.clone();
    forged.message.recent_blockhash = bank.latest_blockhash();

    assert_eq!(
        bank.process_transaction(&forged),
        Err(TxError::SignatureFailure)
    );
}

#[test]
fn rewriting_amount_breaks_signature() {
    let (mut bank, alice, bob) = funded_bank();
    let mut tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());
    if let Instruction::Transfer { lamports, .. } = &mut tx.message.instructions[0] {
        *lamports = 500 * SOL;
    }
    assert_eq!(
        bank.process_transaction(&tx),
        Err(TxError::SignatureFailure)
    );
    assert_eq!(bank.balance(&pubkey(&bob)), 0);
}

// ------------------------------------------------------------ 第三层：状态去重

#[test]
fn exact_replay_is_already_processed() {
    let (mut bank, alice, bob) = funded_bank();
    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());

    bank.process_transaction(&tx).unwrap();
    assert_eq!(
        bank.process_transaction(&tx),
        Err(TxError::AlreadyProcessed)
    );
    // 双花没有发生
    assert_eq!(bank.balance(&pubkey(&alice)), 999 * SOL);
    assert_eq!(bank.balance(&pubkey(&bob)), SOL);
}

#[test]
fn status_cache_survives_slot_advance() {
    let (mut bank, alice, bob) = funded_bank();
    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());
    bank.process_transaction(&tx).unwrap();

    bank.advance_slots(5);
    assert!(bank.is_processed(&tx.signature));
    assert_eq!(
        bank.process_transaction(&tx),
        Err(TxError::AlreadyProcessed)
    );
}

// ------------------------------------------------------------ durable nonce

fn nonce_tx(
    bank: &Bank,
    alice: &solana_replay_demo::SigningKey,
    bob: &solana_replay_demo::SigningKey,
    nonce_account: [u8; 32],
) -> Transaction {
    let nonce = bank
        .nonce_account(&nonce_account)
        .expect("nonce 账户存在")
        .durable_nonce;
    Transaction::sign(
        alice,
        Message::new(
            pubkey(alice),
            nonce,
            vec![
                Instruction::AdvanceNonce {
                    nonce_account,
                    authority: pubkey(alice),
                },
                Instruction::Transfer {
                    from: pubkey(alice),
                    to: pubkey(bob),
                    lamports: 2 * SOL,
                },
            ],
        ),
    )
}

#[test]
fn durable_nonce_ignores_blockhash_expiry() {
    let (mut bank, alice, bob) = funded_bank();
    let nonce_account = bank.create_nonce_account(pubkey(&alice));
    let tx = nonce_tx(&bank, &alice, &bob, nonce_account);

    // 离线签名放了两天
    bank.advance_slots(5_000);
    let outcome = bank
        .process_transaction(&tx)
        .expect("nonce 交易不该受时间窗限制");

    assert!(outcome.nonce_advanced_to.is_some());
    assert_eq!(bank.balance(&pubkey(&bob)), 2 * SOL);
}

#[test]
fn durable_nonce_is_single_use() {
    let (mut bank, alice, bob) = funded_bank();
    let nonce_account = bank.create_nonce_account(pubkey(&alice));
    let tx = nonce_tx(&bank, &alice, &bob, nonce_account);

    bank.process_transaction(&tx).unwrap();

    // 1) 原样重放
    assert_eq!(
        bank.process_transaction(&tx),
        Err(TxError::AlreadyProcessed)
    );

    // 2) 去重层失效后，nonce 推进兜底
    bank.clear_status_cache();
    assert_eq!(
        bank.process_transaction(&tx),
        Err(TxError::BlockhashNotValidForNonce)
    );
    assert_eq!(bank.balance(&pubkey(&bob)), 2 * SOL);
}

#[test]
fn nonce_account_advances_monotonically() {
    let (mut bank, alice, bob) = funded_bank();
    let nonce_account = bank.create_nonce_account(pubkey(&alice));
    let before = bank.nonce_account(&nonce_account).unwrap().durable_nonce;

    let tx = nonce_tx(&bank, &alice, &bob, nonce_account);
    bank.process_transaction(&tx).unwrap();

    let after = bank.nonce_account(&nonce_account).unwrap().durable_nonce;
    // 关键不变量：推进后的 nonce 必须和旧值不同，否则重放又能通过
    assert_ne!(before, after);

    // 新票据可以正常再用一次
    let next = nonce_tx(&bank, &alice, &bob, nonce_account);
    assert!(bank.process_transaction(&next).is_ok());

    let third = bank.nonce_account(&nonce_account).unwrap().durable_nonce;
    assert_ne!(after, third);
}

#[test]
fn nonce_requires_authority_signature() {
    let (mut bank, alice, _bob) = funded_bank();
    let nonce_account = bank.create_nonce_account(pubkey(&alice));
    let mallory = keypair(9);
    bank.deposit(pubkey(&mallory), 10 * SOL);

    let nonce = bank.nonce_account(&nonce_account).unwrap().durable_nonce;
    // Mallory 冒充 authority，用自己的私钥签
    let forged = Transaction::sign(
        &mallory,
        Message::new(
            pubkey(&mallory),
            nonce,
            vec![Instruction::AdvanceNonce {
                nonce_account,
                authority: pubkey(&alice),
            }],
        ),
    );

    assert_eq!(
        bank.process_transaction(&forged),
        Err(TxError::MissingRequiredSignature)
    );
}

#[test]
fn unknown_nonce_account_is_rejected() {
    let (mut bank, alice, bob) = funded_bank();
    let phantom = [0xAB; 32];
    let tx = Transaction::sign(
        &alice,
        Message::new(
            pubkey(&alice),
            bank.latest_blockhash(),
            vec![Instruction::AdvanceNonce {
                nonce_account: phantom,
                authority: pubkey(&alice),
            }],
        ),
    );
    assert_eq!(
        bank.process_transaction(&tx),
        Err(TxError::NonceAccountNotFound)
    );
    let _ = bob;
}

// ------------------------------------------------------------ 执行层

#[test]
fn insufficient_funds_is_rejected() {
    let (mut bank, alice, bob) = funded_bank();
    let tx = transfer_tx(&alice, pubkey(&bob), 2_000 * SOL, bank.latest_blockhash());

    assert_eq!(
        bank.process_transaction(&tx),
        Err(TxError::InsufficientFunds)
    );
    // 失败交易不动账
    assert_eq!(bank.balance(&pubkey(&alice)), 1_000 * SOL);
    assert_eq!(bank.balance(&pubkey(&bob)), 0);
}
