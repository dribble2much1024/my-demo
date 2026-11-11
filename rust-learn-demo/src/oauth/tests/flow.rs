//! 端到端登录流程测试：覆盖文章第十节列出的关键不变量。

use async_trait::async_trait;
use axum::body::Body;
use axum::http::header::COOKIE;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use oauth2_oidc::claims::IdTokenClaims;
use oauth2_oidc::{flow, oauth_router, AuthError, LocalUser, OAuthState, UserDirectory};
use tower::ServiceExt;

/// 走完 Mock IdP，返回会话 Token。
async fn login(oauth: &OAuthState, user: &str, now: u64) -> String {
    let authorize_url = flow::begin_login(oauth, Some(user), now).unwrap();

    // verifier 绝不能出现在浏览器可见的授权 URL 中。
    assert!(!authorize_url.contains("code_verifier"));
    assert!(authorize_url.contains("code_challenge="));

    let callback_url = flow::complete_mock_authorize(oauth, &authorize_url, now).unwrap();
    let query = callback_url.split_once('?').unwrap().1;
    let params = oauth2_oidc::util::parse_query(query);
    let code = params.get("code").unwrap();
    let state = params.get("state").unwrap();

    let (token, _session) = flow::handle_callback(oauth, code, state, now)
        .await
        .unwrap();
    token
}

#[tokio::test]
async fn full_login_creates_opaque_session_and_state_is_single_use() {
    let oauth = OAuthState::dev();
    let now = 1_000;

    let authorize_url = flow::begin_login(&oauth, Some("alice"), now).unwrap();
    let callback_url = flow::complete_mock_authorize(&oauth, &authorize_url, now).unwrap();
    let params = oauth2_oidc::util::parse_query(callback_url.split_once('?').unwrap().1);
    let code = params.get("code").unwrap();
    let state = params.get("state").unwrap();

    let (token, session) = flow::handle_callback(&oauth, code, state, now)
        .await
        .unwrap();

    // Cookie 里是随机 opaque ID，不是 JWT。
    assert!(!token.contains('.'));
    assert_eq!(session.subject, "alice");
    // 角色已经映射为服务端定义的权限。
    assert!(session.permissions.contains(&"admin:read".to_string()));
    // Provider Access Token 只保存在服务端。
    assert!(session.provider_access_token.is_some());

    // 同一个 state / code 不能重放。
    assert!(matches!(
        flow::handle_callback(&oauth, code, state, now).await,
        Err(AuthError::InvalidState)
    ));
}

#[tokio::test]
async fn expired_state_and_used_code_are_rejected() {
    let oauth = OAuthState::dev();
    let now = 1_000;

    let authorize_url = flow::begin_login(&oauth, Some("alice"), now).unwrap();
    let callback_url = flow::complete_mock_authorize(&oauth, &authorize_url, now).unwrap();
    let params = oauth2_oidc::util::parse_query(callback_url.split_once('?').unwrap().1);
    let code = params.get("code").unwrap();
    let state = params.get("state").unwrap();

    // state TTL 是 300 秒。
    assert!(matches!(
        flow::handle_callback(&oauth, code, state, now + 301).await,
        Err(AuthError::InvalidState)
    ));
}

#[tokio::test]
async fn session_fixation_is_prevented_by_fresh_id_per_login() {
    let oauth = OAuthState::dev();
    let now = 1_000;

    let first = login(&oauth, "alice", now).await;
    let second = login(&oauth, "alice", now + 1).await;

    // 每次登录都生成全新的随机 Session ID，绝不复用旧标识。
    assert_ne!(first, second);
    assert!(!first.contains('.'));
    assert!(!second.contains('.'));
}

#[tokio::test]
async fn roles_are_mapped_and_browser_headers_cannot_grant_admin() {
    let oauth = OAuthState::dev();
    let now = 1_000;

    let bob_token = login(&oauth, "bob", now).await;
    let alice_token = login(&oauth, "alice", now).await;

    assert!(
        !flow::require_session(&oauth, &cookie_header(&bob_token), now)
            .unwrap()
            .permissions
            .contains(&"admin:read".to_string())
    );
    assert!(
        flow::require_session(&oauth, &cookie_header(&alice_token), now)
            .unwrap()
            .permissions
            .contains(&"admin:read".to_string())
    );
}

#[tokio::test]
async fn expired_session_returns_401_even_with_cookie() {
    let oauth = OAuthState::dev();
    let now = 1_000;
    let token = login(&oauth, "alice", now).await;

    // 空闲过期 1 小时；超过后即使 Cookie 还在，也必须拒绝。
    assert!(matches!(
        flow::require_session(&oauth, &cookie_header(&token), now + 3601),
        Err(AuthError::ExpiredSession)
    ));
}

#[tokio::test]
async fn logout_revokes_server_side_session() {
    let oauth = OAuthState::dev();
    let now = 1_000;
    let token = login(&oauth, "alice", now).await;
    let headers = cookie_header(&token);

    assert!(flow::require_session(&oauth, &headers, now).is_ok());
    assert!(flow::logout(&oauth, &headers));
    // 只删 Cookie 不够：服务端记录也必须消失。
    assert!(matches!(
        flow::require_session(&oauth, &headers, now),
        Err(AuthError::ExpiredSession)
    ));
}

/// 模拟 app crate 的 SQLite 用户目录。
struct TestDirectory;

#[async_trait]
impl UserDirectory for TestDirectory {
    async fn upsert_by_subject(&self, claims: &IdTokenClaims) -> Result<LocalUser, AuthError> {
        // 登录时把 Provider subject 映射成本地用户 7。
        Ok(LocalUser {
            id: 7,
            name: "本地 Alice".into(),
            email: claims.email.clone(),
            memberships: vec!["db-tenant".into()],
            permissions: vec!["user:read:any".into()],
        })
    }
}

#[tokio::test]
async fn login_uses_user_directory_mapping() {
    let oauth = OAuthState::dev().with_user_directory(std::sync::Arc::new(TestDirectory));
    let now = 1_000;

    let token = login(&oauth, "alice", now).await;
    let session = flow::require_session(&oauth, &cookie_header(&token), now).unwrap();

    // 本地用户信息来自 UserDirectory，而不是 Demo 固定映射（42）。
    assert_eq!(session.local_user_id, 7);
    assert_eq!(session.display_name.as_deref(), Some("本地 Alice"));
    assert_eq!(session.memberships, vec!["db-tenant"]);
    // Provider 角色映射出的权限与本地授权库权限合并。
    assert!(session.permissions.contains(&"admin:read".to_string()));
    assert!(session.permissions.contains(&"user:read:any".to_string()));
}

fn cookie_header(token: &str) -> axum::http::HeaderMap {
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(COOKIE, format!("app_session={token}").parse().unwrap());
    headers
}

async fn send(
    router: &axum::Router<()>,
    method: axum::http::Method,
    uri: &str,
    cookie: Option<&str>,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = cookie {
        builder = builder.header(COOKIE, format!("app_session={token}"));
    }
    let response = router
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();

    let status = response.status();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn http_boundaries_return_401_or_403_and_ignore_role_headers() {
    let oauth = OAuthState::dev();
    let now = oauth2_oidc::util::now_unix();

    let alice = login(&oauth, "alice", now).await;
    let bob = login(&oauth, "bob", now).await;

    let router = oauth_router::<OAuthState>().with_state(oauth.clone());

    // 没有 Session → 401。
    let (status, _, _) = send(&router, axum::http::Method::GET, "/me", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 有 Session → 200。
    let (status, _, _) = send(&router, axum::http::Method::GET, "/me", Some(&alice)).await;
    assert_eq!(status, StatusCode::OK);

    // 普通用户访问管理接口 → 403，而不是 401。
    let (status, _, _) = send(&router, axum::http::Method::GET, "/admin", Some(&bob)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 即使浏览器伪造 X-Role，没有 Session 仍然是 401，绝不会因此获得权限。
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/admin")
                .header("X-Role", "admin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // 同租户 owner → 200。
    let (status, _, _) = send(
        &router,
        axum::http::Method::GET,
        "/tenants/acme/users/42",
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 其他租户 → 403。
    let (status, _, _) = send(
        &router,
        axum::http::Method::GET,
        "/tenants/other/users/42",
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 本租户但不是 owner，且没有 user:read:any → 403（对象级越权）。
    let (status, _, _) = send(
        &router,
        axum::http::Method::GET,
        "/tenants/acme/users/43",
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 注销返回过期 Cookie，并使旧 Session 立即失效。
    let (status, headers, _) =
        send(&router, axum::http::Method::POST, "/logout", Some(&alice)).await;
    assert_eq!(status, StatusCode::OK);
    let set_cookie = headers.get(axum::http::header::SET_COOKIE).unwrap();
    assert!(set_cookie.to_str().unwrap().contains("Max-Age=0"));

    let (status, _, _) = send(&router, axum::http::Method::GET, "/me", Some(&alice)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
