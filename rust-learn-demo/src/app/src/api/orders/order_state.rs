use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum OrderState {
    Pending,
    Paid { amount: u32 },
    Shipped { amount: u32, tracking: String },
    Done { tracking: String },
    Cancelled { reason: String },
    // Refunding { amount: u32 },
}

impl OrderState {
    pub fn label(&self) -> String {
        match self {
            OrderState::Pending => "待付款".to_string(),
            OrderState::Paid { amount } => format!("已付款({}.{:02})", amount / 100, amount % 100),
            OrderState::Shipped { tracking, .. } => format!("已发货({tracking})"),
            OrderState::Done { tracking } => format!("已完成({tracking})"),
            OrderState::Cancelled { reason } => format!("已取消({reason})"),
            // OrderState::Refunding { amount } => format!("退款中"),
        }
    }
}
