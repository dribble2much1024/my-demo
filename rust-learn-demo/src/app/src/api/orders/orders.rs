use super::order_event::next;
use super::order_event::OrderEvent;
use super::order_state::OrderState;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use axum_macros::get;
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqliteRow, FromRow, Row};

use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Order {
    id: u64,
    code: String,
    state: OrderState,
}

impl Order {
    pub fn new(id: u64, code: String) -> Self {
        Order {
            id,
            code,
            state: OrderState::Pending,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn state(&self) -> &OrderState {
        &self.state
    }

    pub fn apply(&mut self, event: OrderEvent) -> bool {
        match next(&self.state, event) {
            Some(s) => {
                self.state = s;
                if let OrderState::Shipped { tracking, .. } = &self.state {
                    self.code = tracking.clone();
                }
                true
            }
            None => false,
        }
    }

    pub fn can_cancel(&self) -> bool {
        matches!(self.state, OrderState::Pending | OrderState::Paid { .. })
    }
}

impl<'r> FromRow<'r, SqliteRow> for Order {
    fn from_row(row: &'r SqliteRow) -> Result<Self, sqlx::Error> {
        let id: u64 = row.try_get("id")?;
        let code: String = row.try_get("code")?;

        // 这里手动读取状态相关的列并转换
        let state_str: String = row.try_get("state")?;
        let state = match state_str.as_str() {
            "Pending" => OrderState::Pending,
            "Paid" => OrderState::Paid {
                amount: row.try_get("amount")?,
            },
            _ => OrderState::Pending, // 处理错误
        };

        Ok(Order { id, code, state })
    }
}

pub fn orders_router() -> Router<AppState> {
    Router::<AppState>::new()
        .merge(get_order())
        .nest("/orders", Router::new().route("/", get(list_orders)))
}

async fn list_orders(State(state): State<AppState>) -> Result<Json<Vec<Order>>, StatusCode> {
    let orders = sqlx::query_as::<_, Order>("SELECT id, code, state FROM orders")
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(orders))
}

#[get("/orders/{id}")]
async fn get_order(
    Path(id): Path<u64>,
    State(state): State<AppState>,
) -> Result<Json<Order>, StatusCode> {
    let order = sqlx::query_as::<_, Order>("SELECT id, code, state FROM orders WHERE id = ?")
        .bind(id as i64)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    order.map(Json).ok_or(StatusCode::NOT_FOUND)
}

#[cfg(test)]
mod properties;

#[cfg(test)]
mod tests {
    // 引入父模块（也就是当前这个文件）里的所有内容
    use super::*;

    #[test]
    fn test_unpaid_to_ship() {
        let mut o = Order::new(1001, "SF1001234".into());

        let steps = vec![
            // 第一步故意不合法：没付款就发货
            OrderEvent::Ship {
                tracking: "SF1001234".to_string(),
            },
            OrderEvent::Pay { amount: 29900 },
            OrderEvent::Ship {
                tracking: "SF1001234".to_string(),
            },
            OrderEvent::Confirm,
            OrderEvent::Cancel {
                reason: "用户点错了".to_string(),
            },
        ];

        for e in steps {
            let name = e.name();
            let ok = o.apply(e);
            println!(
                "订单 {} {} {}，当前状态：{}",
                o.id(),
                name,
                if ok { "成功" } else { "被拒绝" },
                o.state().label()
            );
        }
    }
}
