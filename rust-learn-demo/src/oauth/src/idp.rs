use std::collections::HashMap;
use std::sync::Mutex;

use crate::claims::{Audience, IdTokenClaims};
use crate::config::OAuthConfig;
use crate::error::AuthError;
use crate::jwt::sign_jwt;
use crate::pkce::verify_pkce;
use crate::util::{lock, random_token};

/// Demo 用户。生产环境这些数据来自 Provider 的用户目录或本地用户表。
#[derive(Debug, Clone)]
pub struct DemoUser {
    pub sub: String,
    pub email: String,
    pub roles: Vec<String>,
}

/// 浏览器发往授权端点的参数。
pub struct AuthorizeRequest {
    pub client_id: String,
    pub redirect_uri: String,
    pub state: String,
    pub nonce: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    /// Demo 用 `login_hint` 切换 alice / bob，真实场景由 Provider 登录页决定。
    pub login_hint: Option<String>,
}

/// Token Endpoint 返回值。
///
/// 三种 Token 的职责完全不同（文章第一节）：
/// - `id_token` 给 OAuth Client，只用来确认这次登录的身份；
/// - `access_token` 给 Resource Server，调用受保护 API，不应当成本地 Session；
/// - `refresh_token` 只给 Client 换新 Access Token，必须服务端加密保存。
pub struct TokenResponse {
    pub access_token: String,
    pub id_token: String,
    pub refresh_token: String,
    pub token_type: String,
    pub expires_in: u64,
}

struct CodeRecord {
    sub: String,
    email: String,
    roles: Vec<String>,
    nonce: String,
    code_challenge: String,
    redirect_uri: String,
    expires_at: u64,
    used: bool,
}

/// 内置 Mock IdP。
///
/// 文章说明：Demo 用同一进程模拟 Provider，因此不需要外部账号。
/// 生产环境要换成 HTTPS、Provider discovery、JWKS 和经过审计的 OAuth/OIDC crate。
pub struct MockIdp {
    config: OAuthConfig,
    codes: Mutex<HashMap<String, CodeRecord>>,
    users: HashMap<String, DemoUser>,
}

impl MockIdp {
    pub fn new(config: OAuthConfig) -> Self {
        let users = HashMap::from([
            (
                "alice".to_string(),
                DemoUser {
                    sub: "alice".into(),
                    email: "alice@acme.test".into(),
                    roles: vec!["admin".into()],
                },
            ),
            (
                "bob".to_string(),
                DemoUser {
                    sub: "bob".into(),
                    email: "bob@beta.test".into(),
                    roles: vec!["user".into()],
                },
            ),
        ]);

        Self {
            config,
            codes: Mutex::new(HashMap::new()),
            users,
        }
    }

    pub fn config(&self) -> &OAuthConfig {
        &self.config
    }

    /// Authorization Endpoint。
    ///
    /// 校验 client_id / redirect_uri / PKCE，然后签发一次性 authorization code，
    /// 并通过 302 把浏览器送回应用的回调地址。
    pub fn authorize(&self, req: AuthorizeRequest, now: u64) -> Result<String, AuthError> {
        // redirect_uri 必须是预先登记的值，防止开放重定向。
        if req.client_id != self.config.client_id {
            return Err(AuthError::Provider("unknown client".into()));
        }
        if req.redirect_uri != self.config.redirect_uri {
            return Err(AuthError::Provider("redirect_uri mismatch".into()));
        }
        // 只接受 S256；不接受 plain。
        if req.code_challenge_method != "S256" || req.code_challenge.is_empty() {
            return Err(AuthError::PkceMismatch);
        }
        if req.state.is_empty() || req.nonce.is_empty() {
            return Err(AuthError::InvalidState);
        }

        let user = self
            .users
            .get(req.login_hint.as_deref().unwrap_or("alice"))
            .ok_or_else(|| AuthError::Provider("unknown user".into()))?;

        let code = random_token(24);
        let record = CodeRecord {
            sub: user.sub.clone(),
            email: user.email.clone(),
            roles: user.roles.clone(),
            nonce: req.nonce,
            code_challenge: req.code_challenge,
            redirect_uri: req.redirect_uri.clone(),
            expires_at: now + 60,
            used: false,
        };
        lock(&self.codes).insert(code.clone(), record);

        let separator = if req.redirect_uri.contains('?') {
            '&'
        } else {
            '?'
        };
        Ok(format!(
            "{}{separator}code={code}&state={}",
            req.redirect_uri, req.state
        ))
    }

    /// Token Endpoint。
    ///
    /// 文章第二节的核心约束：
    /// 1. code 一次性消费（先标记 used，再验证）；
    /// 2. 用保存的 verifier 重算 challenge，匹配后才签发 Token；
    /// 3. redirect_uri 必须与授权时一致。
    pub fn exchange_code(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
        now: u64,
    ) -> Result<TokenResponse, AuthError> {
        let mut codes = lock(&self.codes);
        let record = codes.get_mut(code).ok_or(AuthError::InvalidCode)?;

        // 先消费再验证：即使后续校验失败，同一组 code/state 也不能重试。
        if record.used {
            return Err(AuthError::InvalidCode);
        }
        record.used = true;

        if now >= record.expires_at {
            return Err(AuthError::InvalidCode);
        }
        if record.redirect_uri != redirect_uri {
            return Err(AuthError::InvalidCode);
        }
        // Provider 重新计算 challenge，证明请求来自最初发起登录的客户端。
        if !verify_pkce(verifier, &record.code_challenge) {
            return Err(AuthError::PkceMismatch);
        }

        let claims = IdTokenClaims {
            iss: self.config.issuer.clone(),
            sub: record.sub.clone(),
            aud: Audience::One(self.config.client_id.clone()),
            exp: now + self.config.id_token_ttl,
            iat: now,
            nbf: None,
            nonce: Some(record.nonce.clone()),
            email: Some(record.email.clone()),
            roles: record.roles.clone(),
            azp: None,
            acr: Some("urn:demo:loa1".into()),
            amr: Some(vec!["pwd".into()]),
            at_hash: None,
        };
        let id_token = sign_jwt(&claims, &self.config.signing_key)?;

        Ok(TokenResponse {
            // Access Token 在本项目里只作为 Provider API 的访问凭据而存在。
            // 它不能替代 ID Token，也不能直接当成本地 Session / 权限来源。
            access_token: random_token(24),
            id_token,
            // Demo 返回但不使用 Refresh Token；生产环境必须加密存储并支持轮换。
            refresh_token: random_token(24),
            token_type: "Bearer".into(),
            expires_in: self.config.id_token_ttl,
        })
    }
}
