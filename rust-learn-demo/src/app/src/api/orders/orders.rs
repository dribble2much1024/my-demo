use axum::{extract::Path, routing::get, Json, Router};
use axum_macros::get;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Order {
    id: u64,
    code: String,
}

pub fn orders_router() -> Router {
    Router::new()
        .nest("/orders", Router::new().route("/", get(list_orders)))
        .merge(get_order())
}

async fn list_orders() -> Json<Vec<Order>> {
    Json(vec![
        Order {
            id: 1,
            code: "SH001".into(),
        },
        Order {
            id: 2,
            code: "SH002".into(),
        },
    ])
}

#[get("/orders/{id}")]
async fn get_order(Path(id): Path<u64>) -> Json<Order> {
    Json(Order {
        id,
        code: format!("SH{id:03}"),
    })
}
