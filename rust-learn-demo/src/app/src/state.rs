use axum::extract::FromRef;
use sqlx::SqlitePool;

#[derive(Clone)]
pub struct AppState {
    pub app_name: String,
    pub db: SqlitePool, // 加入连接池
    /// OAuth2 / OIDC 登录闭环的运行时状态（Mock IdP + 内存 Session）。
    pub oauth: oauth2_oidc::OAuthState,
}

/// 让 oauth crate 里的 handler 能从 `AppState` 中取出 `OAuthState`。
///
/// axum 的 `State<T>` 提取器要求 `T: FromRef<S>`；实现了这个转换后，
/// `oauth_router::<AppState>()` 就能和 users / orders 路由 merge 进同一个 Router。
impl FromRef<AppState> for oauth2_oidc::OAuthState {
    fn from_ref(state: &AppState) -> Self {
        state.oauth.clone()
    }
}
