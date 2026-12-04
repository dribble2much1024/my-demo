//! 订单状态机的 property-based + snapshot 测试。
//!
//! 状态机适合用性质描述：无论事件序列如何，
//! 终态不可再转移、金额在流转中保持不变、物流单号一路传递。

use super::*;
use proptest::prelude::*;
use serde_json::json;

fn event_strategy() -> impl Strategy<Value = OrderEvent> {
    prop_oneof![
        any::<u32>().prop_map(|amount| OrderEvent::Pay { amount }),
        "[A-Za-z0-9-]{0,16}".prop_map(|tracking| OrderEvent::Ship { tracking }),
        Just(OrderEvent::Confirm),
        "\\PC{0,16}".prop_map(|reason| OrderEvent::Cancel { reason }),
    ]
}

fn terminal_state_strategy() -> impl Strategy<Value = OrderState> {
    prop_oneof![
        "[A-Za-z0-9-]{0,16}".prop_map(|tracking| OrderState::Done { tracking }),
        "\\PC{0,16}".prop_map(|reason| OrderState::Cancelled { reason }),
    ]
}

proptest! {
    /// 性质：`apply` 与 `next` 一致——接受事件必然改变状态，拒绝事件必然保持原状态。
    #[test]
    fn apply_never_silently_drops_or_fakes_a_transition(
        events in prop::collection::vec(event_strategy(), 0..32),
    ) {
        let mut order = Order::new(1, "initial-code".into());

        for event in events {
            let before = order.state().clone();
            let accepted = order.apply(event);
            prop_assert_eq!(accepted, order.state() != &before);
        }
    }

    /// 性质：已完成 / 已取消是终态，任何事件都不能再改变它们。
    #[test]
    fn terminal_states_reject_every_event(
        state in terminal_state_strategy(),
        event in event_strategy(),
    ) {
        let mut order = Order {
            id: 1,
            code: "code".into(),
            state,
        };
        prop_assert!(!order.apply(event));
    }

    /// 性质：付款金额原样进入发货状态，物流单号进入 Done，code 同步为单号。
    #[test]
    fn amount_and_tracking_flow_through_the_machine(
        amount in any::<u32>(),
        tracking in "[A-Za-z0-9-]{0,16}",
    ) {
        let mut order = Order::new(1, "initial-code".into());

        let paid = order.apply(OrderEvent::Pay { amount });
        let shipped = order.apply(OrderEvent::Ship {
            tracking: tracking.clone(),
        });
        prop_assert!(paid);
        prop_assert!(shipped);
        prop_assert_eq!(
            order.state(),
            &OrderState::Shipped {
                amount,
                tracking: tracking.clone(),
            }
        );
        prop_assert_eq!(order.code.as_str(), tracking.as_str());

        prop_assert!(order.apply(OrderEvent::Confirm));
        prop_assert_eq!(order.state(), &OrderState::Done { tracking });
    }

    /// 性质：取消原因原样保存；Pending 和 Paid 都可以取消。
    #[test]
    fn cancel_reason_is_preserved(paid_first in any::<bool>(), reason in "\\PC{0,16}") {
        let mut order = Order::new(1, "code".into());
        if paid_first {
            let paid = order.apply(OrderEvent::Pay { amount: 1 });
            prop_assert!(paid);
        }

        let cancelled = order.apply(OrderEvent::Cancel {
            reason: reason.clone(),
        });
        prop_assert!(cancelled);
        prop_assert_eq!(order.state(), &OrderState::Cancelled { reason });
    }

    /// 性质：`can_cancel` 当且仅当处于 Pending / Paid。
    #[test]
    fn can_cancel_matches_the_state(
        events in prop::collection::vec(event_strategy(), 0..24),
    ) {
        let mut order = Order::new(1, "code".into());
        for event in events {
            order.apply(event);
        }

        let cancellable = matches!(order.state(), OrderState::Pending | OrderState::Paid { .. });
        prop_assert_eq!(order.can_cancel(), cancellable);
    }
}

/// 状态机对外的文案结构由快照锁定。
#[test]
fn order_state_labels_snapshot() {
    let states = [
        OrderState::Pending,
        OrderState::Paid { amount: 12_345 },
        OrderState::Shipped {
            amount: 12_345,
            tracking: "SF1001234".into(),
        },
        OrderState::Done {
            tracking: "SF1001234".into(),
        },
        OrderState::Cancelled {
            reason: "用户点错了".into(),
        },
    ];

    let observed: Vec<_> = states
        .iter()
        .map(|state| json!({ "state": state, "label": state.label() }))
        .collect();

    insta::assert_json_snapshot!(observed);
}

/// 订单 JSON 是 API 契约，字段与枚举的序列化形状必须稳定。
#[test]
fn order_json_snapshot() {
    let mut order = Order::new(1_001, "SF1001234".into());
    order.apply(OrderEvent::Pay { amount: 29_900 });
    order.apply(OrderEvent::Ship {
        tracking: "SF1001234".into(),
    });

    insta::assert_json_snapshot!(order);
}
