//! 六个场景，把 Solana 的防重放机制一层层拆开看。
//!
//! 运行：`cargo run`
//!
//! 场景 1~5 走普通交易：时间窗 + 签名绑定 + 状态去重。
//! 场景 6 走 durable nonce：一次性票据，离线签名也不会被重放。

use solana_replay_demo::{
    keypair, pubkey, short, transfer_tx, Bank, Instruction, Message, Transaction, TxError,
    MAX_PROCESSING_AGE, MAX_RECENT_BLOCKHASHES,
};

const SOL: u64 = 1_000_000_000;

fn main() {
    banner();
    scenario_1_normal_transfer();
    scenario_2_replay_same_bytes();
    scenario_3_rewrite_blockhash();
    scenario_4_expired_blockhash();
    scenario_5_evicted_blockhash();
    scenario_6_durable_nonce();
    summary();
}

// ---------------------------------------------------------------- 场景

/// 场景一：一切正常，交易上链。
fn scenario_1_normal_transfer() {
    section("场景 1", "正常转账：blockhash 新鲜，签名有效");
    let mut bank = setup();
    let (alice, bob) = (keypair(1), keypair(2));

    let blockhash = bank.latest_blockhash();
    let tx = transfer_tx(&alice, pubkey(&bob), SOL, blockhash);
    report(&bank, &tx);

    match bank.process_transaction(&tx) {
        Ok(outcome) => {
            pass(&format!(
                "上链成功，slot {}，转账 {}",
                outcome.slot,
                sol(outcome.lamports_transferred)
            ));
            balances(&bank, &alice, &bob);
        }
        Err(err) => fail(err),
    }
}

/// 场景二：把同一份字节原样再提交一次——最朴素的重放攻击。
fn scenario_2_replay_same_bytes() {
    section("场景 2", "原样重放：把同一笔交易再提交一次");
    let mut bank = setup();
    let (alice, bob) = (keypair(1), keypair(2));

    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());
    let _ = bank.process_transaction(&tx);
    println!(
        "  第一次提交：上链成功，Bob 收到 {}",
        sol(bank.balance(&pubkey(&bob)))
    );

    println!("\n  攻击者把 mempool 里那份原始字节又发了一遍……");
    match bank.process_transaction(&tx) {
        Ok(_) => pass("竟然又成功了？（不该发生）"),
        Err(err) => {
            fail(err);
            println!(
                "  命中 status cache：签名 {} 已经处理过，余额保持不变。",
                tx.signature_hex()
            );
            balances(&bank, &alice, &bob);
        }
    }
}

/// 场景三：攻击者想给旧交易"续命"——把 blockhash 换成新的。
fn scenario_3_rewrite_blockhash() {
    section("场景 3", "篡改 blockhash 续命：签名会立刻失效");
    let mut bank = setup();
    let (alice, bob) = (keypair(1), keypair(2));

    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());
    bank.advance_slots(MAX_PROCESSING_AGE as u64 + 10);

    let mut forged = tx.clone();
    forged.message.recent_blockhash = bank.latest_blockhash();
    println!(
        "  攻击者把 recent_blockhash 改成 {}（看起来又是新鲜的了）",
        short(&forged.message.recent_blockhash)
    );
    match bank.process_transaction(&forged) {
        Ok(_) => pass("竟然又成功了？（不该发生）"),
        Err(err) => {
            fail(err);
            println!(
                "  blockhash 在 message 里，签名覆盖 message 的每个字节。\n  \
                 想改 blockhash 就得有 Alice 的私钥——有私钥的话，他直接转钱就行了，何必重放。"
            );
        }
    }
}

/// 场景四：blockhash 还在队列里，但已经过期（150 < age < 300）。
fn scenario_4_expired_blockhash() {
    section("场景 4", "过期但还没被忘掉：150 / 300 双窗口");
    let mut bank = setup();
    let (alice, bob) = (keypair(1), keypair(2));

    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());
    bank.advance_slots(200);
    // 缓存被裁剪 / 换节点，去重这一层暂时失效，看看时间窗自己能不能扛住
    bank.clear_status_cache();

    println!(
        "  过了 200 个 slot，缓存也清空了。blockhash 年龄 = {:?}（有效窗口 {}）",
        bank.blockhash_age(&tx.message.recent_blockhash),
        MAX_PROCESSING_AGE
    );
    match bank.process_transaction(&tx) {
        Ok(_) => pass("竟然又成功了？（不该发生）"),
        Err(err) => {
            fail(err);
            println!(
                "  hash 仍在最近 {} 条队列中，只是年龄超过 {} —— 依然拒绝。",
                MAX_RECENT_BLOCKHASHES, MAX_PROCESSING_AGE
            );
        }
    }
}

/// 场景五：blockhash 已经被挤出队列，节点根本不认识它。
fn scenario_5_evicted_blockhash() {
    section("场景 5", "被挤出队列：节点连这个 hash 都不认识了");
    let mut bank = setup();
    let (alice, bob) = (keypair(1), keypair(2));

    let tx = transfer_tx(&alice, pubkey(&bob), SOL, bank.latest_blockhash());
    bank.advance_slots(MAX_RECENT_BLOCKHASHES as u64 + 50);
    bank.clear_status_cache();

    println!(
        "  过了 350 个 slot，blockhash 年龄 = {:?}（None 表示已被挤出队列）",
        bank.blockhash_age(&tx.message.recent_blockhash)
    );
    match bank.process_transaction(&tx) {
        Ok(_) => pass("竟然又成功了？（不该发生）"),
        Err(err) => fail(err),
    }
}

/// 场景六：durable nonce——离线签名，等多久都能上链，但只能用一次。
fn scenario_6_durable_nonce() {
    section("场景 6", "durable nonce：离线签名的一次性票据");

    let mut bank = setup();
    let (alice, bob) = (keypair(1), keypair(2));

    let nonce_account = bank.create_nonce_account(pubkey(&alice));
    let nonce = bank
        .nonce_account(&nonce_account)
        .expect("nonce 账户刚创建")
        .durable_nonce;
    println!(
        "  开一个 nonce 账户 {}，当前票据 = {}",
        short(&nonce_account),
        short(&nonce)
    );

    // 离线签名：把 nonce 当 recent_blockhash 填进去
    let message = Message::new(
        pubkey(&alice),
        nonce,
        vec![
            Instruction::AdvanceNonce {
                nonce_account,
                authority: pubkey(&alice),
            },
            Instruction::Transfer {
                from: pubkey(&alice),
                to: pubkey(&bob),
                lamports: 2 * SOL,
            },
        ],
    );
    let tx = Transaction::sign(&alice, message);

    // 签完放了很久才广播
    bank.advance_slots(1_000);
    println!("  签完放了 1000 个 slot，现在 slot = {}……", bank.slot());
    match bank.process_transaction(&tx) {
        Ok(outcome) => {
            pass("依然上链成功：走 nonce 路径，跳过 blockhash 年龄检查");
            if let Some(new_nonce) = outcome.nonce_advanced_to {
                println!("  票据已推进为 {}，同一份签名作废", short(&new_nonce));
            }
            balances(&bank, &alice, &bob);
        }
        Err(err) => fail(err),
    }

    println!("\n  攻击者重放同一份签名：");
    match bank.process_transaction(&tx) {
        Ok(_) => pass("竟然又成功了？（不该发生）"),
        Err(err) => fail(err),
    }

    println!("\n  就算 status cache 被清空（换节点 / 缓存裁剪），再试一次：");
    bank.clear_status_cache();
    match bank.process_transaction(&tx) {
        Ok(_) => pass("竟然又成功了？（不该发生）"),
        Err(err) => fail(err),
    }

    // 票据推进后，Alice 用新 nonce 再签一笔，正常可用
    let new_nonce = bank
        .nonce_account(&nonce_account)
        .expect("nonce 账户存在")
        .durable_nonce;
    let next = Transaction::sign(
        &alice,
        Message::new(
            pubkey(&alice),
            new_nonce,
            vec![
                Instruction::AdvanceNonce {
                    nonce_account,
                    authority: pubkey(&alice),
                },
                Instruction::Transfer {
                    from: pubkey(&alice),
                    to: pubkey(&bob),
                    lamports: SOL,
                },
            ],
        ),
    );
    println!("\n  Alice 用推进后的新票据再签一笔：");
    match bank.process_transaction(&next) {
        Ok(_) => {
            pass("正常上链，票据机制不挡正常业务");
            balances(&bank, &alice, &bob);
        }
        Err(err) => fail(err),
    }
}

// ---------------------------------------------------------------- 脚手架

fn setup() -> Bank {
    let mut bank = Bank::new();
    bank.deposit(pubkey(&keypair(1)), 1_000 * SOL);
    bank
}

fn report(bank: &Bank, tx: &Transaction) {
    println!(
        "  交易：payer {} -> {}，金额 1.000 SOL",
        short(&tx.message.payer),
        short(match &tx.message.instructions[0] {
            Instruction::Transfer { to, .. } => to,
            _ => &[0u8; 32],
        })
    );
    println!(
        "  recent_blockhash = {}（slot {}，年龄 {:?}）",
        short(&tx.message.recent_blockhash),
        bank.slot(),
        bank.blockhash_age(&tx.message.recent_blockhash)
    );
}

fn balances(
    bank: &Bank,
    alice: &solana_replay_demo::SigningKey,
    bob: &solana_replay_demo::SigningKey,
) {
    println!(
        "  Alice = {}   Bob = {}",
        sol(bank.balance(&pubkey(alice))),
        sol(bank.balance(&pubkey(bob)))
    );
}

fn sol(lamports: u64) -> String {
    format!("{:.3} SOL", lamports as f64 / SOL as f64)
}

fn banner() {
    println!("\n══════════════════════════════════════════════════════════════");
    println!("  Solana 防重放机制演示");
    println!("  时间窗(150) + 签名绑定 + status cache 去重 + durable nonce");
    println!("══════════════════════════════════════════════════════════════");
}

fn section(no: &str, title: &str) {
    println!("\n──────────────────────────────────────────────────────────────");
    println!("{no}  {title}");
    println!("──────────────────────────────────────────────────────────────");
}

fn pass(msg: &str) {
    println!("  ✅ {msg}");
}

fn fail(err: TxError) {
    println!("  ⛔ {}：{}", err.as_str(), err.explain());
}

fn summary() {
    println!("\n══════════════════════════════════════════════════════════════");
    println!("三层防线，任何一层单独失效都不至于失守：");
    println!(
        "  ① 时间窗    blockhash 只在最近 {} 个 slot 内有效",
        MAX_PROCESSING_AGE
    );
    println!("  ② 签名绑定  签名覆盖 blockhash，改一个字就 SignatureFailure");
    println!("  ③ 状态去重  签名进 status cache，重复提交即 AlreadyProcessed");
    println!("  + durable nonce  离线场景把时间窗换成一次性票据，用掉即作废");
    println!("══════════════════════════════════════════════════════════════\n");
}
