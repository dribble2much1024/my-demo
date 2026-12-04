use serde::{Deserialize, Serialize};

use crate::error::AuthError;

/// `aud` 既可能是单个字符串，也可能是数组（OIDC 规范允许两者）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Audience {
    One(String),       // 单受众：Token 只签发给一个应用
    Many(Vec<String>), // 多受众：Token 签发给多个应用（比如多个微服务共享）
}

impl Audience {
    /// 判断当前 client_id 是否在 audience 中。
    /// 只要 `aud` 包含本客户端，就说明 Token 是签发给我们的。
    pub fn contains(&self, client_id: &str) -> bool {
        match self {
            Audience::One(aud) => aud == client_id,
            Audience::Many(auds) => auds.iter().any(|aud| aud == client_id),
        }
    }

    /// 是否存在多个 audience（此时必须校验 `azp`）。
    pub fn is_multi(&self) -> bool {
        match self {
            Audience::One(_) => false,
            Audience::Many(auds) => auds.len() > 1,
        }
    }
}

/// OIDC ID Token 的 Claims。
///
/// 文章第三节要求验证整组 Claims，而不是只看签名：
/// 签名正确但 `iss`、`aud`、`nonce` 或 `exp` 错了，仍然必须拒绝。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdTokenClaims {
    /// 签发者，必须等于应用配置的 issuer。
    pub iss: String,
    /// 用户唯一标识，是 Provider 侧的身份，不是本地用户 ID。
    pub sub: String,
    /// 受众，必须包含应用自己的 client_id。
    pub aud: Audience,
    /// 过期时间（Unix 秒）。
    pub exp: u64,
    /// 签发时间（Unix 秒），不能在未来。
    pub iat: u64,
    /// OIDC 可选：生效时间。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nbf: Option<u64>,
    /// 必须与本次登录服务端保存的 nonce 一致，防止旧 Token 重放。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    /// 用于把 Provider 身份映射为本地用户。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// Provider 声明的角色。注意：只能作为输入，必须映射成服务端定义的权限。
    #[serde(default)]
    pub roles: Vec<String>,
    /// 多 audience 时用于标识实际客户端。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub azp: Option<String>,
    /// 认证上下文等级（可选校验项）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acr: Option<String>,
    /// 认证方式（可选校验项）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amr: Option<Vec<String>>,
    /// Access Token 的哈希（可选校验项）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_hash: Option<String>,
}

/// 验证 ID Token 时应用期望看到的边界值。
pub struct ExpectedClaims<'a> {
    pub issuer: &'a str,
    pub audience: &'a str,
    pub nonce: &'a str,
    pub now: u64,
    /// 允许的时钟偏差（秒）。
    pub leeway: u64,
}

/// 验证 ID Token：算法 + 签名 + 整组 Claims。
///
/// 与文章中的 `validate_id_token(&token, key, issuer, client, nonce, now)` 一一对应，
/// 这里把期望值收进一个结构体，避免参数顺序出错。
pub fn validate_id_token(
    token: &str,
    key: &[u8],
    allowed_alg: &str,
    expected: &ExpectedClaims<'_>,
) -> Result<IdTokenClaims, AuthError> {
    // 1. 算法白名单 + 签名验证 + 解码。
    let value = crate::jwt::verify_jwt(token, key, allowed_alg)?;
    let claims: IdTokenClaims = serde_json::from_value(value)
        .map_err(|e| AuthError::InvalidIdToken(format!("malformed claims: {e}")))?;

    // 2. issuer 必须完全匹配配置值。
    if claims.iss != expected.issuer {
        return Err(AuthError::InvalidIdToken("issuer mismatch".into()));
    }

    // 3. audience 必须包含本客户端。
    if !claims.aud.contains(expected.audience) {
        return Err(AuthError::InvalidIdToken("audience mismatch".into()));
    }

    // 4. nonce 必须与本次登录保存的值一致。
    if claims.nonce.as_deref() != Some(expected.nonce) {
        return Err(AuthError::InvalidIdToken("nonce mismatch".into()));
    }

    // 5. 过期检查：exp 必须在当前时间之后。
    if claims.exp + expected.leeway <= expected.now {
        return Err(AuthError::InvalidIdToken("token expired".into()));
    }

    // 6. 签发时间不能在未来太远。
    if claims.iat > expected.now + expected.leeway {
        return Err(AuthError::InvalidIdToken("iat in the future".into()));
    }

    // 7. nbf（如果存在）不能在未来。
    if let Some(nbf) = claims.nbf {
        if nbf > expected.now + expected.leeway {
            return Err(AuthError::InvalidIdToken("token not yet valid".into()));
        }
    }

    // 8. aud 有多个值时，azp 必须指向本客户端，防止 Token 被转发给其他客户端使用。
    if claims.aud.is_multi() && claims.azp.as_deref() != Some(expected.audience) {
        return Err(AuthError::InvalidIdToken("azp mismatch".into()));
    }

    // 9. at_hash 需要结合 Access Token 才能校验。
    //    本 Demo 的 ID Token 不携带 at_hash；生产环境如果存在该字段，
    //    必须用 Access Token 的哈希比对，同时校验 acr / amr 是否满足策略。
    Ok(claims)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jwt::sign_jwt;

    fn claims() -> IdTokenClaims {
        IdTokenClaims {
            iss: "https://issuer.test".into(),
            sub: "alice".into(),
            aud: Audience::One("client".into()),
            exp: 2_000,
            iat: 1_000,
            nbf: None,
            nonce: Some("n".into()),
            email: Some("alice@acme.test".into()),
            roles: vec!["admin".into()],
            azp: None,
            acr: None,
            amr: None,
            at_hash: None,
        }
    }

    fn expected<'a>(issuer: &'a str, audience: &'a str, nonce: &'a str) -> ExpectedClaims<'a> {
        ExpectedClaims {
            issuer,
            audience,
            nonce,
            now: 1_500,
            leeway: 0,
        }
    }

    /// 文章第十节的测试思路：签名正确，但 Claims 边界错了也必须拒绝。
    #[test]
    fn signed_id_token_checks_claim_boundaries() {
        let token = sign_jwt(&claims(), b"development-key").unwrap();

        assert!(validate_id_token(
            &token,
            b"development-key",
            "HS256",
            &expected("https://issuer.test", "client", "n")
        )
        .is_ok());

        // issuer 不对
        assert!(validate_id_token(
            &token,
            b"development-key",
            "HS256",
            &expected("https://evil.test", "client", "n")
        )
        .is_err());

        // audience 不对
        assert!(validate_id_token(
            &token,
            b"development-key",
            "HS256",
            &expected("https://issuer.test", "other-client", "n")
        )
        .is_err());

        // nonce 不对（旧 Token 重放）
        assert!(validate_id_token(
            &token,
            b"development-key",
            "HS256",
            &expected("https://issuer.test", "client", "other-nonce")
        )
        .is_err());
    }

    #[test]
    fn expired_and_future_iat_are_rejected() {
        let token = sign_jwt(&claims(), b"development-key").unwrap();
        let mut e = expected("https://issuer.test", "client", "n");

        e.now = 2_500; // exp = 2000，已经过期
        assert!(validate_id_token(&token, b"development-key", "HS256", &e).is_err());

        e.now = 500; // iat = 1000，来自未来
        assert!(validate_id_token(&token, b"development-key", "HS256", &e).is_err());
    }
}
