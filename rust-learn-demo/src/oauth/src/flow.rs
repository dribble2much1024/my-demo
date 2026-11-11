use axum::http::HeaderMap;

use crate::claims::{validate_id_token, ExpectedClaims};
use crate::error::AuthError;
use crate::idp::AuthorizeRequest;
use crate::pkce::{new_verifier, pkce_challenge};
use crate::session::{create_session, Session};
use crate::state::OAuthState;
use crate::util::{lock, parse_query, random_token, urlencode};

/// 一次尚未完成的登录。
///
/// `verifier` 只保存在服务端；URL 里只有 `code_challenge`。
#[derive(Debug)]
pub struct PendingLogin {
    pub verifier: String,
    pub nonce: String,
    pub redirect_uri: String,
    pub expires_at: u64,
}

/// 发起登录：生成 state / nonce / PKCE，返回跳转到授权端点的 URL。
///
/// 文章第二节：
/// - state 绑定应用回调，防 CSRF；
/// - nonce 绑定本次 OIDC 登录与 ID Token，防重放；
/// - verifier 留在服务端，不进入 URL、日志或浏览器可读 Cookie。
pub fn begin_login(
    oauth: &OAuthState,
    login_hint: Option<&str>,
    now: u64,
) -> Result<String, AuthError> {
    let state_token = random_token(32);
    let verifier = new_verifier();
    let nonce = random_token(32);
    let challenge = pkce_challenge(&verifier);

    // state 一次性、短 TTL。成功后由回调 remove 掉。
    lock(&oauth.pending).insert(
        state_token.clone(),
        PendingLogin {
            verifier,
            nonce: nonce.clone(),
            redirect_uri: oauth.config.redirect_uri.clone(),
            expires_at: now + oauth.config.login_state_ttl,
        },
    );

    let mut url = format!(
        "/idp/authorize?response_type=code&client_id={}&redirect_uri={}&scope={}\
         &state={}&nonce={}&code_challenge={}&code_challenge_method=S256",
        urlencode(&oauth.config.client_id),
        urlencode(&oauth.config.redirect_uri),
        urlencode("openid profile email"),
        urlencode(&state_token),
        urlencode(&nonce),
        urlencode(&challenge),
    );
    if let Some(hint) = login_hint {
        url.push_str(&format!("&login_hint={}", urlencode(hint)));
    }
    Ok(url)
}

/// 处理 OAuth 回调：一次性消费 state → 交换 Token → 验证 ID Token
/// → 映射本地用户 → 创建 Session。
pub async fn handle_callback(
    oauth: &OAuthState,
    code: &str,
    state_token: &str,
    now: u64,
) -> Result<(String, Session), AuthError> {
    // 1. 一次性消费 state。必须在任何验证之前 remove：
    //    这样失败的回调也无法反复尝试同一组凭据。
    let pending = lock(&oauth.pending)
        .remove(state_token)
        .ok_or(AuthError::InvalidState)?;

    // 2. state 有短 TTL；过期同样视为无效（文章第十节测试项）。
    if now >= pending.expires_at {
        return Err(AuthError::InvalidState);
    }

    // 3. 用 code + verifier 交换 Token。
    //    Demo 直接调用同进程的 Mock IdP；生产环境是到 Token Endpoint 的 HTTPS 请求，
    //    且 authorization code 只能在服务端交换。
    let tokens = oauth
        .idp
        .exchange_code(code, &pending.verifier, &pending.redirect_uri, now)?;

    // 4. 验证 ID Token 的算法、签名和整组 Claims。
    //    iss / aud / nonce / exp / iat 任何一项不符都必须拒绝。
    let claims = validate_id_token(
        &tokens.id_token,
        &oauth.config.signing_key,
        &oauth.config.allowed_alg,
        &ExpectedClaims {
            issuer: &oauth.config.issuer,
            audience: &oauth.config.client_id,
            nonce: &pending.nonce,
            now,
            leeway: 60,
        },
    )?;

    // 5. 文章第七节：Provider subject -> local user -> membership -> permissions。
    //    只有 Claims 验证通过后才调用用户目录，目录实现负责查找 / 创建本地用户。
    //    未注入目录时退回 Demo 固定映射。
    let local_user = match &oauth.user_directory {
        Some(directory) => Some(directory.upsert_by_subject(&claims).await?),
        None => None,
    };

    // 6. 登录成功：创建一个**全新**的 Session ID（防 Session Fixation）。
    //    ID Token 到这里就完成使命了，它不会被放进 Cookie，也不用于调用业务 API。
    let (session_token, mut session) =
        create_session(&claims, &oauth.config, now, local_user.as_ref());

    // Access Token 需要调用 Provider API 时使用，只保存在服务端。
    // 生产环境应加密保存 Refresh Token 并按需换取新的 Access Token。
    session.provider_access_token = Some(tokens.access_token);

    lock(&oauth.sessions).insert(&session_token, session.clone());

    Ok((session_token, session))
}

/// 从请求 Cookie 中恢复 Session，并检查过期时间。
///
/// 浏览器只携带随机 Session ID；身份、权限、过期时间全部来自服务端。
pub fn require_session(
    oauth: &OAuthState,
    headers: &HeaderMap,
    now: u64,
) -> Result<Session, AuthError> {
    let token = crate::cookie::parse_session(headers).ok_or(AuthError::MissingSession)?;
    lock(&oauth.sessions)
        .get_and_touch(&token, now)
        .ok_or(AuthError::ExpiredSession)
}

/// 注销：撤销服务端 Session。返回是否确实撤销了一个会话。
pub fn logout(oauth: &OAuthState, headers: &HeaderMap) -> bool {
    match crate::cookie::parse_session(headers) {
        Some(token) => lock(&oauth.sessions).revoke(&token),
        None => false,
    }
}

/// 测试 / Demo 辅助：解析授权 URL 并让内置 Mock IdP 完成授权，返回回调地址。
///
/// 浏览器实际流程是 `/login -> 302 /idp/authorize -> 302 /oauth/callback`；
/// 这个函数把中间两跳合并，方便单元测试与命令行验证。
pub fn complete_mock_authorize(
    oauth: &OAuthState,
    authorize_url: &str,
    now: u64,
) -> Result<String, AuthError> {
    let query = authorize_url.split_once('?').map(|(_, q)| q).unwrap_or("");
    let params = parse_query(query);

    let req = AuthorizeRequest {
        client_id: params.get("client_id").cloned().unwrap_or_default(),
        redirect_uri: params.get("redirect_uri").cloned().unwrap_or_default(),
        state: params.get("state").cloned().unwrap_or_default(),
        nonce: params.get("nonce").cloned().unwrap_or_default(),
        code_challenge: params.get("code_challenge").cloned().unwrap_or_default(),
        code_challenge_method: params
            .get("code_challenge_method")
            .cloned()
            .unwrap_or_default(),
        login_hint: params.get("login_hint").cloned(),
    };
    oauth.idp.authorize(req, now)
}
