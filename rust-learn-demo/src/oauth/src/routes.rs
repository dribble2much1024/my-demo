use axum::extract::{FromRef, Path, Query, State};
use axum::http::header::SET_COOKIE;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::cookie;
use crate::error::AuthError;
use crate::flow;
use crate::idp::AuthorizeRequest;
use crate::permissions::{can_access_tenant, can_access_user, has_permission};
use crate::state::OAuthState;
use crate::util::now_unix;

/// OAuth 路由。
///
/// 通过 `FromRef` 泛型化，宿主应用只要实现
/// `impl FromRef<AppState> for OAuthState`，就能把本路由 merge 进自己的 Router，
/// 不会与业务状态（例如数据库连接池）冲突。
pub fn oauth_router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    OAuthState: FromRef<S>,
{
    Router::<S>::new()
        // 登录入口：生成 state / nonce / PKCE，302 到授权端点。
        .route("/login", get(login::<S>))
        // 内置 Mock IdP 的 Authorization Endpoint。
        .route("/idp/authorize", get(idp_authorize::<S>))
        // Provider 回调：交换 code、验证 ID Token、创建 Session。
        .route("/oauth/callback", get(oauth_callback::<S>))
        // 需要登录的接口。
        .route("/me", get(me::<S>))
        .route("/admin", get(admin::<S>))
        // 注销：撤销服务端 Session 并清除 Cookie。
        .route("/logout", post(logout::<S>))
        // 多租户 + 对象级授权示例。
        .route("/tenants/{tenant}/users/{user_id}", get(tenant_user::<S>))
}

#[derive(Debug, Deserialize)]
pub struct LoginParams {
    /// Demo：`alice`（admin）或 `bob`（普通用户）。
    pub user: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AuthorizeParams {
    pub client_id: String,
    pub redirect_uri: String,
    pub state: String,
    pub nonce: String,
    pub code_challenge: String,
    pub code_challenge_method: Option<String>,
    pub login_hint: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CallbackParams {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

/// GET /login
///
/// 这一步只负责生成并保存登录状态，然后把浏览器送去 Provider。
/// 注意返回的 URL 中只有 `code_challenge`，没有 `code_verifier`。
async fn login<S>(
    State(oauth): State<OAuthState>,
    Query(params): Query<LoginParams>,
) -> Result<Redirect, AuthError>
where
    S: Clone + Send + Sync + 'static,
    OAuthState: FromRef<S>,
{
    let location = flow::begin_login(&oauth, params.user.as_deref(), now_unix())?;
    Ok(Redirect::temporary(&location))
}

/// GET /idp/authorize（Mock IdP）
///
/// 真实环境中这个地址属于外部 Provider；Demo 把它放在同一进程里，
/// 仍然完整保留 redirect_uri、state、nonce、PKCE 的协议约束。
async fn idp_authorize<S>(
    State(oauth): State<OAuthState>,
    Query(params): Query<AuthorizeParams>,
) -> Result<Redirect, AuthError>
where
    S: Clone + Send + Sync + 'static,
    OAuthState: FromRef<S>,
{
    let location = oauth.idp.authorize(
        AuthorizeRequest {
            client_id: params.client_id,
            redirect_uri: params.redirect_uri,
            state: params.state,
            nonce: params.nonce,
            code_challenge: params.code_challenge,
            code_challenge_method: params.code_challenge_method.unwrap_or_default(),
            login_hint: params.login_hint,
        },
        now_unix(),
    )?;
    Ok(Redirect::temporary(&location))
}

/// GET /oauth/callback?code=...&state=...
///
/// 回调只接受一次 state；成功后创建全新的 opaque Session，
/// 并把随机 Session ID 写入 Cookie。
async fn oauth_callback<S>(
    State(oauth): State<OAuthState>,
    Query(params): Query<CallbackParams>,
) -> Result<Response, AuthError>
where
    S: Clone + Send + Sync + 'static,
    OAuthState: FromRef<S>,
{
    // Provider 返回 error（例如用户拒绝授权）时，不把细节透传给客户端。
    if params.error.is_some() {
        return Err(AuthError::CallbackError);
    }
    let code = params.code.ok_or(AuthError::InvalidCode)?;
    let state = params.state.ok_or(AuthError::InvalidState)?;

    let (session_token, _session) =
        flow::handle_callback(&oauth, &code, &state, now_unix()).await?;

    // 浏览器 Cookie 只保存高熵随机 Session ID。
    // 身份、角色、权限和过期时间全部留在服务端。
    let session_cookie = cookie::set_session_cookie(
        &session_token,
        oauth.config.session_idle_ttl,
        oauth.config.secure_cookie,
    );

    let mut response = Redirect::temporary("/me").into_response();
    response.headers_mut().insert(SET_COOKIE, session_cookie);
    Ok(response)
}

/// GET /me
///
/// 每次请求都从服务端 Session 恢复身份，并检查绝对 / 空闲过期时间。
async fn me<S>(
    State(oauth): State<OAuthState>,
    headers: HeaderMap,
) -> Result<Json<Value>, AuthError>
where
    S: Clone + Send + Sync + 'static,
    OAuthState: FromRef<S>,
{
    let session = flow::require_session(&oauth, &headers, now_unix())?;
    Ok(Json(json!({
        "sub": session.subject,
        "local_user_id": session.local_user_id,
        "name": session.display_name,
        "email": session.email,
        "permissions": session.permissions,
        "memberships": session.memberships,
        // 只告诉浏览器服务端是否持有 Access Token，绝不把 Token 本身返回。
        "has_provider_access_token": session.provider_access_token.is_some(),
        "absolute_expiry": session.absolute_expiry,
        "last_seen_at": session.last_seen_at,
    })))
}

/// GET /admin
///
/// 认证通过只代表“你是谁”，这里还要做本地授权判断“你能做什么”。
///
/// 文章第八节：浏览器传来的 `X-Role: admin`、localStorage 里的角色
/// 只能影响界面显示，服务端必须完全忽略它们。本处理器只读取 Cookie，
/// 权限来源只有服务端 Session 中由已验证 Claims 映射出的 `permissions`。
async fn admin<S>(
    State(oauth): State<OAuthState>,
    headers: HeaderMap,
) -> Result<Json<Value>, AuthError>
where
    S: Clone + Send + Sync + 'static,
    OAuthState: FromRef<S>,
{
    let session = flow::require_session(&oauth, &headers, now_unix())?;

    if !has_permission(&session, "admin:read") {
        // 身份有效但没有权限 → 403（不是 401）。
        return Err(AuthError::Forbidden);
    }

    Ok(Json(json!({ "ok": true, "sub": session.subject })))
}

/// POST /logout
///
/// 文章第五节：只删除浏览器 Cookie 不够，服务端 Session 必须同时撤销，
/// 否则复制过 Cookie 的攻击者仍可继续使用。
///
/// 生产环境还需要 CSRF Token 或 Origin/Referer 校验；
/// Demo 的注销只作用于当前会话，风险较低，故仅保留服务端撤销 + 过期 Cookie。
async fn logout<S>(State(oauth): State<OAuthState>, headers: HeaderMap) -> Response
where
    S: Clone + Send + Sync + 'static,
    OAuthState: FromRef<S>,
{
    let revoked = flow::logout(&oauth, &headers);

    let mut response = Json(json!({ "ok": true, "revoked": revoked })).into_response();
    response
        .headers_mut()
        .insert(SET_COOKIE, cookie::clear_session_cookie());
    response
}

/// GET /tenants/{tenant}/users/{user_id}
///
/// 文章第七节的多租户 / 对象级授权示例：
/// - `GET /tenants/acme/users/42` 与 `GET /tenants/other/users/42`
///   即使都带 `profile:read`，授权结果也不同；
/// - 路由层“已登录”不能证明能访问 `other` 租户；
/// - `admin:read` 也不自动等于可以读取任意用户对象。
async fn tenant_user<S>(
    State(oauth): State<OAuthState>,
    Path((tenant, user_id)): Path<(String, u64)>,
    headers: HeaderMap,
) -> Result<Json<Value>, AuthError>
where
    S: Clone + Send + Sync + 'static,
    OAuthState: FromRef<S>,
{
    let session = flow::require_session(&oauth, &headers, now_unix())?;

    // 1. 租户级：路径中的 tenant 必须属于 Session 的 membership。
    if !can_access_tenant(&session, &tenant) {
        return Err(AuthError::Forbidden);
    }

    // 2. 对象级：必须是资源 owner，或持有显式的跨用户读取权限。
    if !can_access_user(&session, &tenant, user_id) {
        return Err(AuthError::Forbidden);
    }

    Ok(Json(json!({
        "tenant": tenant,
        "user_id": user_id,
        "viewer_local_user_id": session.local_user_id,
    })))
}
