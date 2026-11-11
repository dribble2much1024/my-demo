use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::config::OAuthConfig;
use crate::flow::PendingLogin;
use crate::idp::MockIdp;
use crate::session::SessionStore;
use crate::user_directory::UserDirectory;

/// OAuth 模块的运行时状态。
///
/// - `config`：issuer / audience / 算法白名单等信任边界；
/// - `pending`：尚未完成的登录（state → verifier + nonce）；
/// - `sessions`：已登录的本地会话（只存 Session ID 哈希）；
/// - `idp`：内置 Mock Provider。
///
/// 生产环境里 `pending` 应使用短 TTL 的 Redis 键，`sessions` 应落在共享存储，
/// 这样多实例部署时撤销状态才能一致（文章第五节）。
#[derive(Clone)]
pub struct OAuthState {
    pub config: OAuthConfig,
    pub pending: Arc<Mutex<HashMap<String, PendingLogin>>>,
    pub sessions: Arc<Mutex<SessionStore>>,
    pub idp: Arc<MockIdp>,
    /// 登录时把 Provider subject 映射为本地用户。
    /// 未设置时退回 Demo 的固定映射（alice=42 / bob=43）。
    pub user_directory: Option<Arc<dyn UserDirectory>>,
}

impl OAuthState {
    pub fn new(config: OAuthConfig) -> Self {
        let idp = Arc::new(MockIdp::new(config.clone()));
        Self {
            config,
            pending: Arc::new(Mutex::new(HashMap::new())),
            sessions: Arc::new(Mutex::new(SessionStore::default())),
            idp,
            user_directory: None,
        }
    }

    /// 注入宿主应用的用户目录：登录回调时会按 Provider `sub` upsert 本地用户。
    pub fn with_user_directory(mut self, directory: Arc<dyn UserDirectory>) -> Self {
        self.user_directory = Some(directory);
        self
    }

    /// 开发用默认配置：Mock IdP + 内存 Session。
    pub fn dev() -> Self {
        Self::new(OAuthConfig::default())
    }

    pub fn config(&self) -> &OAuthConfig {
        &self.config
    }
}
