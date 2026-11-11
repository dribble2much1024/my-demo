use crate::session::Session;

/// 把 Provider 的角色映射为**本地定义的权限**。
///
/// 文章第七节的示例：普通用户只有 `profile:read`，admin 额外获得 `admin:read`。
/// 关键点是：服务端只接受角色到权限的显式映射，不能把任意字符串角色
/// 直接拼进 SQL、路径或内部服务名。
pub fn permissions_for_roles(roles: &[String]) -> Vec<String> {
    let mut permissions = vec!["profile:read".to_string()];
    if roles.iter().any(|role| role == "admin") {
        permissions.push("admin:read".into());
    }
    permissions.sort();
    permissions.dedup();
    permissions
}

/// 认证确认“你是谁”，授权判断“你能做什么”。
/// 这一步必须在服务端完成，不能依赖前端传入的角色。
pub fn has_permission(session: &Session, permission: &str) -> bool {
    session.permissions.iter().any(|p| p == permission)
}

/// Demo 回退：未注入 [`crate::UserDirectory`] 时，把 Provider 的 `sub`
/// 映射为本地用户 ID。
///
/// 接入 app crate 的 SQLite 目录后，登录会使用数据库中的真实用户 ID，
/// 这个函数只服务于独立运行 oauth crate 的演示与测试。
pub fn local_user_id(subject: &str) -> u64 {
    match subject {
        "alice" => 42,
        "bob" => 43,
        _ => 0,
    }
}

/// Demo 回退：未注入用户目录时，本地用户所属租户。
pub fn memberships_for(subject: &str) -> Vec<String> {
    match subject {
        "alice" => vec!["acme".into()],
        "bob" => vec!["beta".into()],
        _ => Vec::new(),
    }
}

/// 租户级授权：Session 的 membership 必须包含路径中的 tenant。
///
/// 路由层看到“用户已登录”并不能证明他能访问 other 租户。
pub fn can_access_tenant(session: &Session, tenant: &str) -> bool {
    session.memberships.iter().any(|t| t == tenant)
}

/// 对象级授权：在租户成员身份之外，还要确认当前用户是资源 owner，
/// 或持有该资源的显式权限。
///
/// 注意：`admin:read` 只代表“可以读取管理列表”，**不等于**可以读取任意对象。
/// 这里用独立的 `user:read:any` 权限演示对象级边界。
pub fn can_access_user(session: &Session, tenant: &str, owner_local_id: u64) -> bool {
    if !can_access_tenant(session, tenant) {
        return false;
    }
    owner_local_id == session.local_user_id || has_permission(session, "user:read:any")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_map_to_server_defined_permissions() {
        // 文章第十节要求：角色只能映射为服务端定义的权限。
        assert_eq!(permissions_for_roles(&[]), vec!["profile:read"]);
        assert_eq!(
            permissions_for_roles(&["admin".into()]),
            vec!["admin:read", "profile:read"]
        );
        // 未知角色不会凭空产生权限。
        assert_eq!(
            permissions_for_roles(&["superuser".into()]),
            vec!["profile:read"]
        );
    }

    #[test]
    fn tenant_and_object_level_authorization() {
        let session = Session::for_test(
            "alice",
            42,
            vec!["acme".into()],
            vec!["profile:read".into()],
        );
        // 本租户的 owner：允许。
        assert!(can_access_user(&session, "acme", 42));
        // 本租户但非 owner、也没有 user:read:any：拒绝。
        assert!(!can_access_user(&session, "acme", 43));
        // 其他租户：即使有 profile:read 也拒绝。
        assert!(!can_access_user(&session, "other", 42));
        assert!(!can_access_tenant(&session, "other"));
    }
}
