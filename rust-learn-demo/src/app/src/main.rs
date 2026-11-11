use axum::{http::StatusCode, routing::get, Json, Router};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use state::AppState;
use std::sync::Arc;
use tokio::net::TcpListener;

mod api;
mod state;
use api::orders::orders_router;
use api::users::{users_router, SqliteUserDirectory}; // 引入 users 路由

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

    // 2. 老库迁移：users 表补上 OAuth 身份关联列。
    //    列已存在时 SQLite 会报 duplicate column name，演示项目直接忽略。
    for stmt in [
        "ALTER TABLE users ADD COLUMN provider_sub TEXT",
        "ALTER TABLE users ADD COLUMN email TEXT",
        "ALTER TABLE users ADD COLUMN tenant TEXT",
    ] {
        let _ = sqlx::query(stmt).execute(&mut *tx).await;
    }
    sqlx::query("CREATE UNIQUE INDEX IF NOT EXISTS idx_users_provider_sub ON users(provider_sub)")
        .execute(&mut *tx)
        .await
        .unwrap();

    // orders 表补上订单状态机的列；已有数据的行默认视为待付款。
    for stmt in [
        "ALTER TABLE orders ADD COLUMN state TEXT NOT NULL DEFAULT 'Pending'",
        "ALTER TABLE orders ADD COLUMN amount INTEGER",
    ] {
        let _ = sqlx::query(stmt).execute(&mut *tx).await;
    }

    // 3. 插入初始化数据（假设 id 是主键，如果 id=1 存在，则忽略）
    sqlx::query("INSERT OR IGNORE INTO users (id, name) VALUES (1, 'Alice')")
        .execute(&mut *tx)
        .await
        .unwrap();

    // 把种子用户关联到 Mock IdP 的 subject，供登录时 upsert 复用。
    sqlx::query(
        "UPDATE users SET provider_sub = 'alice',
                          email = 'alice@acme.test',
                          tenant = 'acme'
         WHERE id = 1",
    )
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

    // 登录回调时按 Provider sub upsert 本地用户（见 SqliteUserDirectory）。
    let user_directory = Arc::new(SqliteUserDirectory::new(pool.clone()));

    let state = AppState {
        app_name: "app".into(),
        db: pool,
        oauth: oauth2_oidc::OAuthState::dev().with_user_directory(user_directory),
    };

    let app = Router::new()
        .route("/", get(index))
        // .fallback(not_found)
        .fallback(fallback)
        .merge(users_router())
        .merge(orders_router())
        // OAuth2/OIDC 登录闭环：/login、/oauth/callback、/me、/admin、/logout 等
        .merge(oauth2_oidc::oauth_router::<AppState>())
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
