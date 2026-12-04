//! Snapshot 测试：把对外输出的结构固化成可审阅的快照。
//!
//! 适合字段多、手写断言成本高的场景（HTTP JSON、错误契约、Cookie 头）。
//! 字段增删或语义变化会以 diff 形式暴露，重构时能尽早发现回归。
//! 时间戳、随机 request_id 等不稳定字段使用 insta redaction 替换。

use axum::body::Body;
use axum::http::{header::COOKIE, HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt;
use oauth2_oidc::claims::{Audience, IdTokenClaims};
use oauth2_oidc::util::parse_query;
use oauth2_oidc::{cookie, flow, oauth_router, AuthError, OAuthState};
use serde_json::{json, Value};
use tower::ServiceExt;

async fn login(oauth: &OAuthState, user: &str) -> String {
    let now = oauth2_oidc::util::now_unix();
    let authorize_url = flow::begin_login(oauth, Some(user), now).unwrap();
    let callback_url = flow::complete_mock_authorize(oauth, &authorize_url, now).unwrap();
    let params = parse_query(callback_url.split_once('?').unwrap().1);

    let (token, _session) = flow::handle_callback(oauth, &params["code"], &params["state"], now)
        .await
        .unwrap();
    token
}

async fn call(
    router: &axum::Router<()>,
    method: Method,
    uri: &str,
    token: Option<&str>,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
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

fn parse_body(body: &str) -> Value {
    serde_json::from_str(body).expect("response body is json")
}

/// 错误契约快照：状态码与对外文案必须稳定，且细节不外泄。
#[test]
fn auth_error_public_contract_snapshot() {
    let errors = [
        ("invalid_state", AuthError::InvalidState),
        ("callback_error", AuthError::CallbackError),
        ("invalid_code", AuthError::InvalidCode),
        ("pkce_mismatch", AuthError::PkceMismatch),
        (
            "invalid_id_token",
            AuthError::InvalidIdToken("issuer mismatch".into()),
        ),
        ("missing_session", AuthError::MissingSession),
        ("expired_session", AuthError::ExpiredSession),
        ("forbidden", AuthError::Forbidden),
        ("provider", AuthError::Provider("boom".into())),
    ];

    let observed: serde_json::Map<String, Value> = errors
        .iter()
        .map(|(name, error)| {
            (
                (*name).to_string(),
                json!({
                    "status": error.status().as_u16(),
                    "public_message": error.public_message(),
                }),
            )
        })
        .collect();

    insta::assert_json_snapshot!(Value::Object(observed));
}

/// `/me` 只返回服务端 Session 的派生信息；时间戳用占位符脱敏。
#[tokio::test]
async fn me_response_snapshot() {
    let oauth = OAuthState::dev();
    let token = login(&oauth, "alice").await;
    let router = oauth_router::<OAuthState>().with_state(oauth.clone());

    let (status, _, body) = call(&router, Method::GET, "/me", Some(&token)).await;
    assert_eq!(status, StatusCode::OK);

    insta::assert_json_snapshot!(parse_body(&body), {
        ".absolute_expiry" => "[absolute_expiry]",
        ".last_seen_at" => "[last_seen_at]",
    });
}

/// 管理接口：成功体 + 普通用户的 403 体（request_id 是随机值，脱敏）。
#[tokio::test]
async fn admin_response_snapshots() {
    let oauth = OAuthState::dev();
    let alice = login(&oauth, "alice").await;
    let bob = login(&oauth, "bob").await;
    let router = oauth_router::<OAuthState>().with_state(oauth.clone());

    let (status, _, body) = call(&router, Method::GET, "/admin", Some(&alice)).await;
    assert_eq!(status, StatusCode::OK);
    insta::assert_json_snapshot!("admin_ok", parse_body(&body));

    let (status, _, body) = call(&router, Method::GET, "/admin", Some(&bob)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    insta::assert_json_snapshot!("admin_forbidden", parse_body(&body), {
        ".request_id" => "[request_id]",
    });
}

/// 没有 Session 时的 401 契约。
#[tokio::test]
async fn unauthenticated_response_snapshot() {
    let oauth = OAuthState::dev();
    let router = oauth_router::<OAuthState>().with_state(oauth);

    let (status, _, body) = call(&router, Method::GET, "/me", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    insta::assert_json_snapshot!(parse_body(&body), {
        ".request_id" => "[request_id]",
    });
}

/// 多租户 / 对象级授权的两种结果。
#[tokio::test]
async fn tenant_authorization_snapshots() {
    let oauth = OAuthState::dev();
    let alice = login(&oauth, "alice").await;
    let router = oauth_router::<OAuthState>().with_state(oauth.clone());

    let (status, _, body) =
        call(&router, Method::GET, "/tenants/acme/users/42", Some(&alice)).await;
    assert_eq!(status, StatusCode::OK);
    insta::assert_json_snapshot!("tenant_owner_ok", parse_body(&body));

    let (status, _, body) = call(
        &router,
        Method::GET,
        "/tenants/other/users/42",
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    insta::assert_json_snapshot!("tenant_forbidden", parse_body(&body), {
        ".request_id" => "[request_id]",
    });
}

/// Cookie 头是浏览器安全边界的直接体现，逐字符锁定。
#[test]
fn session_cookie_snapshot() {
    let secure = cookie::set_session_cookie("opaque-session-id", 3600, true);
    insta::assert_snapshot!("session_cookie_secure", secure.to_str().unwrap());

    let local = cookie::set_session_cookie("opaque-session-id", 3600, false);
    insta::assert_snapshot!("session_cookie_local_http", local.to_str().unwrap());

    let cleared = cookie::clear_session_cookie();
    insta::assert_snapshot!("session_cookie_cleared", cleared.to_str().unwrap());
}

/// ID Token 的序列化结构（可选字段缺省时不出现）。
#[test]
fn id_token_claims_serialization_snapshot() {
    let claims = IdTokenClaims {
        iss: "https://issuer.test".into(),
        sub: "alice".into(),
        aud: Audience::Many(vec!["client".into(), "admin-api".into()]),
        exp: 2_000,
        iat: 1_000,
        nbf: None,
        nonce: Some("nonce-value".into()),
        email: Some("alice@acme.test".into()),
        roles: vec!["admin".into()],
        azp: Some("client".into()),
        acr: Some("urn:demo:loa1".into()),
        amr: Some(vec!["pwd".into()]),
        at_hash: None,
    };

    insta::assert_json_snapshot!(serde_json::to_value(&claims).unwrap());
}
