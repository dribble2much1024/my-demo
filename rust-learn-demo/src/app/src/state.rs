use sqlx::SqlitePool;

#[derive(Clone)]
pub struct AppState {
    pub app_name: String,
    pub db: SqlitePool, // 加入连接池
}
