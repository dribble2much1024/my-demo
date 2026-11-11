//! # OAuth2 / OIDC 登录闭环 Demo
//!
//! 本 crate 按文章《Rust OAuth2/OIDC 登录：Token、Session 与权限边界》
//! （见项目根目录 `ARTICLE.md`）逐节实现一个可运行的最小登录闭环。
//!
//! ## 文章要点与代码位置
//!
//! | 文章要点 | 代码位置 |
//! |---|---|
//! | OAuth2 与 OIDC、四种 Token 的职责边界 | [`idp`] 的 [`idp::TokenResponse`] 文档 |
//! | Authorization Code + PKCE | [`pkce`]、[`flow::begin_login`] |
//! | state / nonce 防 CSRF 与重放 | [`flow`]、[`claims::validate_id_token`] |
//! | ID Token 整组 Claims 校验 | [`claims`]、[`jwt`] |
//! | Cookie 只保存 opaque Session ID 及属性 | [`cookie`]、[`session`] |
//! | Session Fixation 与轮换 | [`session::create_session`]、[`session::SessionStore::rotate`] |
//! | Token / Session 生命周期分离 | [`session::SessionStore`] 的 absolute + idle expiry |
//! | Provider subject → 本地用户 | [`user_directory`]（app crate 用 SQLite 实现） |
//! | 认证与授权分离 | [`permissions`] |
//! | 多租户 / 对象级授权 | [`permissions::can_access_tenant`]、[`permissions::can_access_user`] |
//! | 浏览器不能决定角色 | [`routes`] 的 `admin` handler |
//! | 401 / 403 语义与错误脱敏 | [`error`] |
//! | 可测试的状态机边界 | 各模块 `#[cfg(test)]` 与 `tests/flow.rs` |
//!
//! ## 生产环境替换清单
//!
//! Demo 中的 HMAC JWT、内存 Session、内置 Mock IdP 都是教学替身。
//! 上线前必须替换为：HTTPS + 严格 redirect_uri、Provider discovery + JWKS、
//! 经过审计的 OAuth/OIDC crate、Redis/数据库中的哈希 Session ID、
//! CSRF/Origin 防护、速率限制、审计日志、多租户与对象级授权、
//! Refresh Token 加密存储与轮换。

pub mod claims;
pub mod config;
pub mod cookie;
pub mod error;
pub mod flow;
pub mod idp;
pub mod jwt;
pub mod permissions;
pub mod pkce;
pub mod routes;
pub mod session;
pub mod state;
pub mod user_directory;
pub mod util;

pub use config::OAuthConfig;
pub use error::AuthError;
pub use idp::MockIdp;
pub use routes::oauth_router;
pub use session::{Session, SessionStore};
pub use state::OAuthState;
pub use user_directory::{LocalUser, UserDirectory};
