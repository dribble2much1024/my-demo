use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use axum_macros::get;
use serde::{Deserialize, Serialize};

use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
struct Order {
    id: u64,
    code: String,
}

pub fn orders_router() -> Router<AppState> {
    Router::<AppState>::new()
        .merge(get_order())
        .nest("/orders", Router::new().route("/", get(list_orders)))
}

async fn list_orders(State(state): State<AppState>) -> Result<Json<Vec<Order>>, StatusCode> {
    let orders = sqlx::query_as::<_, Order>("SELECT id, code FROM orders")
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
    let order = sqlx::query_as::<_, Order>("SELECT id, code FROM orders WHERE id = ?")
        .bind(id as i64)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    order.map(Json).ok_or(StatusCode::NOT_FOUND)
}
