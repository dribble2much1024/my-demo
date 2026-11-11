use async_trait::async_trait;

use crate::claims::IdTokenClaims;
use crate::error::AuthError;

/// Provider 身份映射到本地用户后的结果。
///
/// 文章第七节的生产模型：
/// `Provider subject -> local user -> membership -> permissions`
/// 这里把“本地用户”和“membership”交给宿主应用实现，
/// oauth crate 只负责确认 Claims 可信，然后调用这个端口。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalUser {
    /// 本地用户主键（数据库 ID），不是 Provider 的 `sub`。
    pub id: u64,
    /// 本地显示名。
    pub name: String,
    pub email: Option<String>,
    /// 本地租户 / 组织成员身份。
    pub memberships: Vec<String>,
    /// 应用自己的授权数据库额外授予的权限。
    /// Provider 的 roles 仍会经过 `permissions_for_roles` 映射后再合并。
    pub permissions: Vec<String>,
}

/// 登录成功时把已验证的 Provider Claims 映射为本地用户。
///
/// 实现方（通常是 app crate）负责：
/// - 按 `claims.sub` 查找或创建本地用户；
/// - 读取本地租户 / membership；
/// - 读取服务端可控的授权数据。
///
/// 注意这里只接收**已经验签并校验过 Claims** 的 `IdTokenClaims`，
/// 不会把未经信任的输入写入数据库。
#[async_trait]
pub trait UserDirectory: Send + Sync {
    async fn upsert_by_subject(&self, claims: &IdTokenClaims) -> Result<LocalUser, AuthError>;
}
