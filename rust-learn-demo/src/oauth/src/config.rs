/// Demo 的 OAuth / OIDC 配置。
///
/// 文章多次强调：issuer、audience、允许的签名算法必须由应用**显式配置**，
/// 不能信任 Token 自己声明的值。这里的字段就是“应用认可的信任边界”。
#[derive(Debug, Clone)]
pub struct OAuthConfig {
    /// ID Token 的 `iss` 必须等于它。
    pub issuer: String,
    /// ID Token 的 `aud` 必须包含它。
    pub client_id: String,
    /// 回调地址必须与授权时使用的完全一致（生产环境要配合严格白名单）。
    pub redirect_uri: String,
    /// 只允许这一种签名算法；生产环境从 Provider discovery 文档读取并固定。
    pub allowed_alg: String,
    /// Demo 用 HMAC 模拟签名；生产环境应使用 Provider JWKS 中的公钥。
    pub signing_key: Vec<u8>,
    /// ID Token 的有效期（秒）。文章示例：5 分钟。
    pub id_token_ttl: u64,
    /// 一次性 state 的有效期（秒）。文章示例：300 秒。
    pub login_state_ttl: u64,
    /// 本地 Session 的绝对有效期（秒）。文章示例：24 小时。
    pub session_absolute_ttl: u64,
    /// 本地 Session 的空闲有效期（秒）。文章示例：1 小时。
    pub session_idle_ttl: u64,
    /// 是否给 Cookie 加 `Secure`。
    /// 文章说明：生产环境必须为 true；本地 HTTP Demo 可暂时关闭，
    /// 否则浏览器不会在 http:// 下回传 Cookie。
    pub secure_cookie: bool,
}

impl Default for OAuthConfig {
    fn default() -> Self {
        Self {
            issuer: "https://issuer.test".into(),
            client_id: "client".into(),
            redirect_uri: "http://127.0.0.1:3000/oauth/callback".into(),
            // 只允许 HS256，直接拒绝 `alg: none` 或任意算法替换。
            allowed_alg: "HS256".into(),
            // Demo 专用开发密钥。文章明确：开发密钥不能带到生产环境。
            signing_key: b"development-key".to_vec(),
            id_token_ttl: 300,
            login_state_ttl: 300,
            session_absolute_ttl: 24 * 3600,
            session_idle_ttl: 3600,
            secure_cookie: false,
        }
    }
}
