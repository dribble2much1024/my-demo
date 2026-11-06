use axum::{http::StatusCode, routing::get, Json, Router};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use state::AppState;
use tokio::net::TcpListener;

mod api;
mod state;
use api::orders::orders_router;
use api::users::users_router; // 引入 users 路由

#[tokio::main]
async fn main() {
    let pool = SqlitePool::connect("sqlite:app.db?mode=rwc")
        .await
        .expect("Failed to connect to SQLite");

    let mut tx = pool.begin().await.expect("Failed to start transaction");

    // 1. 建表
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS orders (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            code TEXT NOT NULL
        );",
    )
    .execute(&mut *tx)
    .await
    .unwrap();

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL
        );",
    )
    .execute(&mut *tx)
    .await
    .unwrap();

    // 2. 插入初始化数据（假设 id 是主键，如果 id=1 存在，则忽略）
    sqlx::query("INSERT OR IGNORE INTO users (id, name) VALUES (1, 'Alice')")
        .execute(&mut *tx)
        .await
        .unwrap();

    sqlx::query("INSERT OR IGNORE INTO orders (id, code) VALUES (1, 'SH001')")
        .execute(&mut *tx)
        .await
        .unwrap();

    sqlx::query("INSERT OR IGNORE INTO orders (id, code) VALUES (2, 'SH002')")
        .execute(&mut *tx)
        .await
        .unwrap();

    tx.commit().await.expect("Failed to commit transaction");

    let state = AppState {
        app_name: "app".into(),
        db: pool,
    };

    let app = Router::new()
        .route("/", get(index))
        // .fallback(not_found)
        .fallback(fallback)
        .merge(users_router())
        .merge(orders_router())
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn index() -> &'static str {
    "index"
}

// async fn not_found() -> (StatusCode, &'static str) {
//     (StatusCode::NOT_FOUND, "接口不存在")
// }

async fn fallback() -> (StatusCode, Json<Value>) {
    (
        StatusCode::NOT_FOUND,
        Json(json!({
            "code":404,
            "message":"API不存在"
        })),
    )
}
