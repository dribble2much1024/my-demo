use async_trait::async_trait;
use oauth2_oidc::claims::IdTokenClaims;
use oauth2_oidc::{AuthError, LocalUser, UserDirectory};
use sqlx::SqlitePool;

/// app crate 的本地用户目录实现。
///
/// 文章第七节：Provider subject -> local user -> membership -> permissions。
/// oauth crate 校验完 ID Token 后调用这里，用 `claims.sub` 查找 / 创建本地用户。
/// 只有通过验签和 Claims 校验的身份才会到达这里，因此可以安全写入数据库。
pub struct SqliteUserDirectory {
    pool: SqlitePool,
}

impl SqliteUserDirectory {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct LocalUserRow {
    id: i64,
    name: String,
    email: Option<String>,
    tenant: String,
}

#[async_trait]
impl UserDirectory for SqliteUserDirectory {
    async fn upsert_by_subject(&self, claims: &IdTokenClaims) -> Result<LocalUser, AuthError> {
        let name = display_name(&claims.sub);
        let tenant = tenant_for(&claims.sub);

        // provider_sub 是 Provider 身份与本地用户的唯一关联键。
        // 首次登录创建，之后只同步可变字段。
        sqlx::query(
            "INSERT INTO users (provider_sub, name, email, tenant)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(provider_sub) DO UPDATE SET
                 name = excluded.name,
                 email = excluded.email,
                 tenant = excluded.tenant",
        )
        .bind(&claims.sub)
        .bind(&name)
        .bind(claims.email.as_deref())
        .bind(&tenant)
        .execute(&self.pool)
        .await
        .map_err(|e| AuthError::Provider(format!("user directory upsert failed: {e}")))?;

        let row: LocalUserRow =
            sqlx::query_as("SELECT id, name, email, tenant FROM users WHERE provider_sub = ?")
                .bind(&claims.sub)
                .fetch_one(&self.pool)
                .await
                .map_err(|e| AuthError::Provider(format!("user directory lookup failed: {e}")))?;

        Ok(LocalUser {
            id: row.id as u64,
            name: row.name,
            email: row.email,
            memberships: vec![row.tenant],
            // 额外的服务端权限可以在这里从本地授权表读取。
            permissions: Vec::new(),
        })
    }
}

/// Demo 的租户分配规则。生产环境应来自邀请 / 组织成员表。
fn tenant_for(subject: &str) -> String {
    match subject {
        "alice" => "acme",
        "bob" => "beta",
        _ => "default",
    }
    .to_string()
}

fn display_name(subject: &str) -> String {
    match subject {
        "alice" => "Alice".to_string(),
        "bob" => "Bob".to_string(),
        other => other.to_string(),
    }
}
