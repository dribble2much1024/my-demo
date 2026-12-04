use crate::api::orders::order_state::OrderState;

#[derive(Debug, Clone)]
pub enum OrderEvent {
    Pay { amount: u32 },
    Ship { tracking: String },
    Confirm,
    Cancel { reason: String },
}

impl OrderEvent {
    pub fn name(&self) -> &'static str {
        match self {
            OrderEvent::Pay { .. } => "付款",
            OrderEvent::Ship { .. } => "发货",
            OrderEvent::Confirm => "确认收货",
            OrderEvent::Cancel { .. } => "取消",
        }
    }
}

pub fn next(state: &OrderState, event: OrderEvent) -> Option<OrderState> {
    use OrderState::*;

    match (state, event) {
        (Pending, OrderEvent::Pay { amount }) => Some(Paid { amount }),
        (Pending, OrderEvent::Cancel { reason }) => Some(Cancelled { reason }),
        (Paid { amount }, OrderEvent::Ship { tracking }) => Some(Shipped {
            amount: *amount,
            tracking,
        }),
        (Paid { .. }, OrderEvent::Cancel { reason }) => Some(Cancelled { reason }),
        (Shipped { tracking, .. }, OrderEvent::Confirm) => Some(Done {
            tracking: tracking.clone(),
        }),
        _ => None,
    }
}
