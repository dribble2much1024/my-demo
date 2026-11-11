use std::collections::HashMap;

use crate::claims::IdTokenClaims;
use crate::config::OAuthConfig;
use crate::permissions::{local_user_id, memberships_for, permissions_for_roles};
use crate::user_directory::LocalUser;
use crate::util::hash_session_id;

/// 服务端保存的登录会话。
///
/// 文章第四、六节：
/// - 浏览器 Cookie 里只放高熵随机 Session ID，不放 JWT；
/// - Session 有自己的生命周期，与 Provider Token 的生命周期解耦；
/// - 同时存在 absolute expiry 和 idle expiry。
#[derive(Debug, Clone)]
pub struct Session {
    /// Provider 侧的 `sub`，用于回溯身份来源。
    pub subject: String,
    pub email: Option<String>,
    /// 本地用户显示名（来自 UserDirectory；未配置目录时为 subject / email）。
    pub display_name: Option<String>,
    /// 来自 Provider 的原始角色（仅作记录，不直接用于鉴权）。
    pub roles: Vec<String>,
    /// 由角色映射出的本地权限，鉴权只看这个字段。
    pub permissions: Vec<String>,
    /// 本地用户所属租户（membership）。
    pub memberships: Vec<String>,
    /// Provider subject 映射后的本地用户 ID。
    pub local_user_id: u64,
    pub created_at: u64,
    /// 绝对过期：登录时间 + 24h，不可滑动。
    pub absolute_expiry: u64,
    /// 空闲过期：最后访问时间 + 1h，可滑动但不超过 absolute_expiry。
    pub idle_expiry: u64,
    /// 创建时的空闲窗口长度，用于续期时重新计算 idle_expiry。
    pub idle_window: u64,
    pub last_seen_at: u64,
    /// Provider 的 Access Token 只保存在服务端，供调用 Provider API 使用。
    /// 它不进入浏览器，也不被当作本地权限。
    pub provider_access_token: Option<String>,
}

impl Session {
    /// 测试辅助：构造一个用于权限函数的最小 Session。
    #[cfg(test)]
    pub fn for_test(
        subject: &str,
        local_user_id: u64,
        memberships: Vec<String>,
        permissions: Vec<String>,
    ) -> Self {
        Self {
            subject: subject.into(),
            email: None,
            display_name: Some(subject.into()),
            roles: Vec::new(),
            permissions,
            memberships,
            local_user_id,
            created_at: 0,
            absolute_expiry: u64::MAX,
            idle_expiry: u64::MAX,
            idle_window: 3600,
            last_seen_at: 0,
            provider_access_token: None,
        }
    }
}

/// 内存 Session 存储，模拟生产环境的 Redis / 数据库表。
///
/// 关键安全点：Map 的 key 是 **Session ID 的哈希**，不是明文 ID。
#[derive(Default)]
pub struct SessionStore {
    inner: HashMap<String, Session>,
}

impl SessionStore {
    /// 保存会话。传入的是浏览器持有的明文 ID，落库时只保留哈希。
    pub fn insert(&mut self, token: &str, session: Session) {
        self.inner.insert(hash_session_id(token), session);
    }

    /// 读取会话并续期。
    ///
    /// 同时检查 absolute expiry 与 idle expiry：
    /// `有效期 = min(absolute_expiry, idle_expiry)`。
    /// 过期的会话会立即删除，即使浏览器 Cookie 还在，也只能拿到 401。
    pub fn get_and_touch(&mut self, token: &str, now: u64) -> Option<Session> {
        let key = hash_session_id(token);
        let session = self.inner.get(&key)?;

        if now >= session.absolute_expiry || now >= session.idle_expiry {
            self.inner.remove(&key);
            return None;
        }

        let mut session = session.clone();
        session.last_seen_at = now;
        // 滑动续期，但永远不能超过绝对过期时间。
        // 这样即使 Cookie 被盗，攻击者也无法无限延长会话。
        session.idle_expiry = (now + session.idle_window).min(session.absolute_expiry);
        self.inner.insert(key, session.clone());
        Some(session)
    }

    /// 注销：删除服务端 Session。只删 Cookie 是不够的。
    pub fn revoke(&mut self, token: &str) -> bool {
        self.inner.remove(&hash_session_id(token)).is_some()
    }

    /// 高风险操作后轮换 Session ID：旧 ID 立即失效，签发全新的随机 ID。
    pub fn rotate(
        &mut self,
        old_token: &str,
        new_token: &str,
        mut session: Session,
        now: u64,
    ) -> Option<Session> {
        self.inner.remove(&hash_session_id(old_token))?;
        session.last_seen_at = now;
        session.idle_expiry = (now + session.idle_window).min(session.absolute_expiry);
        self.insert(new_token, session.clone());
        Some(session)
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

/// 登录成功后创建**全新的** Session。
///
/// 文章第五节：登录成功时必须生成新的 Session ID（防止 Session Fixation）。
/// 每一次登录都从随机 ID 开始，绝不复用登录前的标识。
///
/// `local_user` 来自宿主应用的 [`crate::UserDirectory`]。它必须在 Claims
/// 验证通过之后才被调用，因此这里写入 Session 的本地用户信息是可信的。
/// 未注入目录时退回 Demo 的固定映射，保证独立 Demo 仍可运行。
pub fn create_session(
    claims: &IdTokenClaims,
    config: &OAuthConfig,
    now: u64,
    local_user: Option<&LocalUser>,
) -> (String, Session) {
    let token = crate::util::random_token(32);

    // 服务端定义的权限始终来自角色映射；本地授权库可以额外补充。
    let mut permissions = permissions_for_roles(&claims.roles);
    if let Some(local) = local_user {
        permissions.extend(local.permissions.iter().cloned());
        permissions.sort();
        permissions.dedup();
    }

    let (local_user_id, memberships, display_name) = match local_user {
        Some(local) => (
            local.id,
            local.memberships.clone(),
            Some(local.name.clone()),
        ),
        None => (
            local_user_id(&claims.sub),
            memberships_for(&claims.sub),
            Some(claims.sub.clone()),
        ),
    };

    let session = Session {
        subject: claims.sub.clone(),
        email: claims.email.clone(),
        display_name,
        roles: claims.roles.clone(),
        permissions,
        memberships,
        local_user_id,
        created_at: now,
        absolute_expiry: now + config.session_absolute_ttl,
        idle_expiry: now + config.session_idle_ttl,
        idle_window: config.session_idle_ttl,
        last_seen_at: now,
        provider_access_token: None,
    };

    (token, session)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(now: u64, absolute_ttl: u64, idle_ttl: u64) -> Session {
        Session {
            subject: "alice".into(),
            email: None,
            display_name: Some("Alice".into()),
            roles: vec!["admin".into()],
            permissions: vec!["profile:read".into(), "admin:read".into()],
            memberships: vec!["acme".into()],
            local_user_id: 42,
            created_at: now,
            absolute_expiry: now + absolute_ttl,
            idle_expiry: now + idle_ttl,
            idle_window: idle_ttl,
            last_seen_at: now,
            provider_access_token: None,
        }
    }

    #[test]
    fn expired_session_is_rejected_even_if_cookie_still_exists() {
        let mut store = SessionStore::default();
        store.insert("session-token", session(0, 100, 50));

        // 空闲未过期：可以访问，并发生滑动续期。
        assert!(store.get_and_touch("session-token", 40).is_some());
        // 超过绝对过期时间：拒绝并删除。
        assert!(store.get_and_touch("session-token", 100).is_none());
        assert!(store.is_empty());
    }

    #[test]
    fn idle_expiry_never_exceeds_absolute_expiry() {
        let mut store = SessionStore::default();
        store.insert("session-token", session(0, 100, 60));

        // 在 50 秒时访问：空闲续期应被 absolute_expiry(100) 截断。
        let touched = store.get_and_touch("session-token", 50).unwrap();
        assert_eq!(touched.idle_expiry, 100);
        assert!(store.get_and_touch("session-token", 100).is_none());
    }

    #[test]
    fn logout_revokes_server_side_session_and_rotation_invalidates_old_id() {
        let mut store = SessionStore::default();
        store.insert("old-token", session(0, 1000, 500));

        // 轮换后旧 ID 失效，新 ID 可用。
        let rotated = store
            .rotate("old-token", "new-token", session(10, 1000, 500), 10)
            .unwrap();
        assert_eq!(rotated.last_seen_at, 10);
        assert!(store.get_and_touch("old-token", 20).is_none());
        assert!(store.get_and_touch("new-token", 20).is_some());

        // 注销删除服务端记录。
        assert!(store.revoke("new-token"));
        assert!(store.get_and_touch("new-token", 21).is_none());
    }
}
