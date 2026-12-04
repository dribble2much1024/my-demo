//! Property-based 测试：不枚举具体输入，而是描述代码必须始终成立的性质。
//!
//! 与 `flow.rs` 的固定用例互补：
//! - 固定用例锁定已知攻击路径；
//! - 属性测试让 proptest 批量生成随机输入（默认 256 组），失败时自动 shrinking
//!   到最小复现用例。

use axum::http::{header::COOKIE, HeaderMap, HeaderValue};
use oauth2_oidc::claims::{validate_id_token, Audience, ExpectedClaims, IdTokenClaims};
use oauth2_oidc::cookie;
use oauth2_oidc::idp::{AuthorizeRequest, MockIdp};
use oauth2_oidc::jwt::{sign_jwt, verify_jwt};
use oauth2_oidc::permissions::{can_access_tenant, can_access_user, permissions_for_roles};
use oauth2_oidc::pkce::{pkce_challenge, verify_pkce};
use oauth2_oidc::session::{create_session, Session, SessionStore};
use oauth2_oidc::util::{parse_query, urlencode};
use oauth2_oidc::{flow, AuthError, OAuthConfig, OAuthState};
use proptest::prelude::*;
use serde_json::Value;

// ---------------------------------------------------------------------------
// 生成器
// ---------------------------------------------------------------------------

/// RFC 7636 允许的 verifier 字符集与长度（43–128）。
fn verifier_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            (b'A'..=b'Z').prop_map(|b| b as char),
            (b'a'..=b'z').prop_map(|b| b as char),
            (b'0'..=b'9').prop_map(|b| b as char),
            Just('-'),
            Just('.'),
            Just('_'),
            Just('~'),
        ],
        43..=128,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

/// 任意 JSON（只包含可精确往返的数字，不生成浮点避免精度噪声）。
fn json_value_strategy() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(Value::from),
        "\\PC{0,16}".prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 32, 8, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            prop::collection::hash_map("\\PC{0,8}", inner, 0..6)
                .prop_map(|map| { Value::Object(map.into_iter().collect()) }),
        ]
    })
}

fn roles_strategy() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(
        prop_oneof![
            Just("admin".to_string()),
            "[a-z]{1,10}".prop_map(String::from),
        ],
        0..8,
    )
}

fn claims_with(roles: Vec<String>) -> IdTokenClaims {
    IdTokenClaims {
        iss: "https://issuer.test".into(),
        sub: "alice".into(),
        aud: Audience::One("client".into()),
        exp: 2_000,
        iat: 1_000,
        nbf: None,
        nonce: Some("n".into()),
        email: Some("alice@acme.test".into()),
        roles,
        azp: None,
        acr: None,
        amr: None,
        at_hash: None,
    }
}

fn expected_at<'a>(now: u64, leeway: u64) -> ExpectedClaims<'a> {
    ExpectedClaims {
        issuer: "https://issuer.test",
        audience: "client",
        nonce: "n",
        now,
        leeway,
    }
}

fn test_session(local_user_id: u64, memberships: Vec<String>, permissions: Vec<String>) -> Session {
    Session {
        subject: "alice".into(),
        email: None,
        display_name: Some("Alice".into()),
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

fn stored_session(absolute_expiry: u64, idle_expiry: u64) -> Session {
    Session {
        subject: "alice".into(),
        email: None,
        display_name: Some("Alice".into()),
        roles: Vec::new(),
        permissions: Vec::new(),
        memberships: Vec::new(),
        local_user_id: 1,
        created_at: 0,
        absolute_expiry,
        idle_expiry,
        idle_window: idle_expiry,
        last_seen_at: 0,
        provider_access_token: None,
    }
}

fn headers_with_cookie(value: &str) -> Option<HeaderMap> {
    let mut headers = HeaderMap::new();
    headers.insert(COOKIE, HeaderValue::from_str(value).ok()?);
    Some(headers)
}

// ---------------------------------------------------------------------------
// PKCE
// ---------------------------------------------------------------------------

proptest! {
    /// 性质：任意合法 verifier 的 challenge 都是 43 字符、无填充的 base64url，
    /// 且 verifier 与 challenge 始终能互相验证。
    #[test]
    fn pkce_challenge_round_trips(verifier in verifier_strategy()) {
        let challenge = pkce_challenge(&verifier);

        prop_assert_eq!(challenge.len(), 43);
        prop_assert!(!challenge.contains('='));
        prop_assert!(challenge
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        prop_assert!(verify_pkce(&verifier, &challenge));
    }

    /// 性质：不同的 verifier 产生不同的 challenge（SHA-256 无实际碰撞）。
    #[test]
    fn pkce_challenge_is_injective(a in verifier_strategy(), b in verifier_strategy()) {
        prop_assume!(a != b);
        prop_assert_ne!(pkce_challenge(&a), pkce_challenge(&b));
    }

    /// 性质：对任意（可能非法的）字符串，verify_pkce 都不会 panic。
    #[test]
    fn pkce_verification_never_panics(verifier in "\\PC{0,256}", challenge in "\\PC{0,256}") {
        let _ = verify_pkce(&verifier, &challenge);
    }
}

// ---------------------------------------------------------------------------
// JWT
// ---------------------------------------------------------------------------

proptest! {
    /// 性质：签发再验证必须还原出完全相同的 JSON。
    #[test]
    fn sign_then_verify_preserves_claims(claims in json_value_strategy()) {
        let token = sign_jwt(&claims, b"development-key").unwrap();
        let decoded = verify_jwt(&token, b"development-key", "HS256").unwrap();
        prop_assert_eq!(decoded, claims);
    }

    /// 性质：换密钥、换算法都必须拒绝。
    #[test]
    fn verification_requires_the_signing_key(claims in json_value_strategy()) {
        let token = sign_jwt(&claims, b"development-key").unwrap();
        prop_assert!(verify_jwt(&token, b"development-key", "HS256").is_ok());
        prop_assert!(verify_jwt(&token, b"other-key", "HS256").is_err());
        prop_assert!(verify_jwt(&token, b"development-key", "RS256").is_err());
    }

    /// 性质：任意不可信字符串都不能让解析器 panic；非本密钥签发的 Token 必须失败。
    #[test]
    fn verify_jwt_never_panics_on_garbage(token in "\\PC{0,512}") {
        prop_assert!(verify_jwt(&token, b"development-key", "HS256").is_err());
    }

    /// 性质：三段式但篡改任意一段的 Token 一律拒绝。
    #[test]
    fn tampered_tokens_are_always_rejected(
        claims in json_value_strategy(),
        replacement in "[A-Za-z0-9_-]{1,64}",
    ) {
        let token = sign_jwt(&claims, b"development-key").unwrap();
        let parts: Vec<&str> = token.split('.').collect();

        for index in 0..3 {
            let mut mutated = parts.clone();
            mutated[index] = replacement.as_str();
            let mutated = mutated.join(".");
            prop_assert!(verify_jwt(&mutated, b"development-key", "HS256").is_err());
        }
    }
}

// ---------------------------------------------------------------------------
// ID Token Claims
// ---------------------------------------------------------------------------

proptest! {
    /// 性质：`exp + leeway > now` 是唯一的过期判定边界。
    #[test]
    fn expiration_boundary_is_exact(
        exp in 1_000u64..3_000,
        now in 0u64..3_000,
        leeway in 0u64..200,
    ) {
        let mut claims = claims_with(Vec::new());
        claims.exp = exp;
        claims.iat = 0;
        let token = sign_jwt(&claims, b"k").unwrap();

        let result = validate_id_token(&token, b"k", "HS256", &expected_at(now, leeway));
        prop_assert_eq!(result.is_ok(), exp + leeway > now);
    }

    /// 性质：`iat <= now + leeway` 是唯一的签发时间判定边界。
    #[test]
    fn issued_at_boundary_is_exact(
        iat in 0u64..3_000,
        now in 0u64..3_000,
        leeway in 0u64..200,
    ) {
        let mut claims = claims_with(Vec::new());
        claims.exp = 10_000;
        claims.iat = iat;
        let token = sign_jwt(&claims, b"k").unwrap();

        let result = validate_id_token(&token, b"k", "HS256", &expected_at(now, leeway));
        prop_assert_eq!(result.is_ok(), iat <= now + leeway);
    }

    /// 性质：`nbf <= now + leeway` 是唯一的生效时间判定边界。
    #[test]
    fn not_before_boundary_is_exact(
        nbf in 0u64..3_000,
        now in 0u64..3_000,
        leeway in 0u64..200,
    ) {
        let mut claims = claims_with(Vec::new());
        claims.exp = 10_000;
        claims.iat = 0;
        claims.nbf = Some(nbf);
        let token = sign_jwt(&claims, b"k").unwrap();

        let result = validate_id_token(&token, b"k", "HS256", &expected_at(now, leeway));
        prop_assert_eq!(result.is_ok(), nbf <= now + leeway);
    }

    /// 性质：iss / aud / nonce 任一不匹配都必须拒绝。
    #[test]
    fn trust_boundaries_are_rejected_on_mismatch(
        wrong_issuer in "[a-z]{1,12}",
        wrong_audience in "[a-z]{1,12}",
        wrong_nonce in "[a-z0-9]{1,12}",
    ) {
        let token = sign_jwt(&claims_with(Vec::new()), b"k").unwrap();

        if wrong_issuer != "https://issuer.test" {
            let mut expected = expected_at(1_500, 0);
            expected.issuer = &wrong_issuer;
            prop_assert!(validate_id_token(&token, b"k", "HS256", &expected).is_err());
        }
        if wrong_audience != "client" {
            let mut expected = expected_at(1_500, 0);
            expected.audience = &wrong_audience;
            prop_assert!(validate_id_token(&token, b"k", "HS256", &expected).is_err());
        }
        if wrong_nonce != "n" {
            let mut expected = expected_at(1_500, 0);
            expected.nonce = &wrong_nonce;
            prop_assert!(validate_id_token(&token, b"k", "HS256", &expected).is_err());
        }
    }

    /// 性质：多 audience 时，azp 必须指向本客户端。
    #[test]
    fn multi_audience_requires_matching_azp(extra in "[a-z]{1,10}", azp_matches in any::<bool>()) {
        prop_assume!(extra != "client");

        let mut claims = claims_with(Vec::new());
        claims.aud = Audience::Many(vec!["client".to_string(), extra]);
        claims.azp = if azp_matches { Some("client".into()) } else { None };
        let token = sign_jwt(&claims, b"k").unwrap();

        let result = validate_id_token(&token, b"k", "HS256", &expected_at(1_500, 0));
        prop_assert_eq!(result.is_ok(), azp_matches);
    }

    /// 性质：Audience 的 contains 与底层集合一致。
    #[test]
    fn audience_contains_matches_membership(
        audiences in prop::collection::vec("[a-z]{1,8}", 1..6),
        pick in any::<prop::sample::Index>(),
    ) {
        let client = audiences[pick.index(audiences.len())].clone();
        let audience = Audience::Many(audiences.clone());

        let missing = format!("missing-{client}");
        prop_assert!(audience.contains(&client));
        prop_assert_eq!(audience.is_multi(), audiences.len() > 1);
        prop_assert!(!audience.contains(&missing));
    }
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

proptest! {
    /// 性质：会话只在 `now < min(absolute_expiry, idle_expiry)` 时有效；
    /// 成功后一定发生滑动续期，且空闲过期永不超过绝对过期。
    #[test]
    fn session_validity_follows_min_of_expiries(
        now in 0u64..2_000,
        absolute in 0u64..2_000,
        idle in 0u64..2_000,
    ) {
        let mut store = SessionStore::default();
        store.insert("token", stored_session(absolute, idle));

        let result = store.get_and_touch("token", now);
        prop_assert_eq!(result.is_some(), now < absolute.min(idle));

        match result {
            Some(session) => {
                prop_assert_eq!(session.last_seen_at, now);
                prop_assert_eq!(session.idle_expiry, (now + idle).min(absolute));
                prop_assert!(session.idle_expiry <= absolute);
            }
            None => prop_assert!(store.is_empty()),
        }
    }

    /// 性质：任意 token 字符串都能被安全存取；注销后不可恢复。
    #[test]
    fn arbitrary_tokens_can_be_inserted_and_revoked(token in "\\PC{0,64}") {
        let mut store = SessionStore::default();
        store.insert(&token, stored_session(10_000, 10_000));

        prop_assert!(store.get_and_touch(&token, 1).is_some());
        prop_assert!(store.revoke(&token));
        prop_assert!(store.get_and_touch(&token, 1).is_none());
        prop_assert!(store.is_empty());
    }

    /// 性质：轮换后旧 ID 立即失效，新 ID 可用。
    #[test]
    fn rotation_invalidates_the_old_id(old in "\\PC{0,32}", new in "\\PC{0,32}") {
        let mut store = SessionStore::default();
        store.insert(&old, stored_session(10_000, 10_000));

        if old != new {
            let rotated = store.rotate(&old, &new, stored_session(10_000, 10_000), 5);
            prop_assert!(rotated.is_some());
            prop_assert!(store.get_and_touch(&old, 6).is_none());
            prop_assert!(store.get_and_touch(&new, 6).is_some());
        }
    }

    /// 性质：create_session 严格遵守配置的 TTL，且权限始终来自服务端映射。
    #[test]
    fn created_session_honours_ttls(
        now in 0u64..1_000_000,
        absolute_ttl in 0u64..1_000_000,
        idle_ttl in 0u64..1_000_000,
        roles in roles_strategy(),
    ) {
        let config = OAuthConfig {
            session_absolute_ttl: absolute_ttl,
            session_idle_ttl: idle_ttl,
            ..OAuthConfig::default()
        };
        let (token, session) = create_session(&claims_with(roles.clone()), &config, now, None);

        prop_assert!(!token.contains('.'));
        prop_assert_eq!(session.absolute_expiry, now + absolute_ttl);
        prop_assert_eq!(session.idle_expiry, now + idle_ttl);
        prop_assert_eq!(session.idle_window, idle_ttl);
        prop_assert_eq!(session.last_seen_at, now);
        prop_assert_eq!(session.created_at, now);
        prop_assert_eq!(session.permissions, permissions_for_roles(&roles));
    }
}

// ---------------------------------------------------------------------------
// 授权
// ---------------------------------------------------------------------------

proptest! {
    /// 性质：角色只能映射为服务端定义的白名单权限；
    /// admin:read 当且仅当出现 admin 角色。
    #[test]
    fn role_mapping_is_closed(roles in roles_strategy()) {
        let permissions = permissions_for_roles(&roles);

        prop_assert!(permissions.contains(&"profile:read".to_string()));
        prop_assert_eq!(
            permissions.contains(&"admin:read".to_string()),
            roles.iter().any(|role| role == "admin")
        );
        prop_assert!(permissions
            .iter()
            .all(|p| p == "profile:read" || p == "admin:read"));

        let mut sorted = permissions.clone();
        sorted.sort();
        sorted.dedup();
        prop_assert_eq!(permissions, sorted);
    }

    /// 性质：对象级访问蕴含租户级访问；租户成员 + owner 必然允许。
    #[test]
    fn object_access_implies_tenant_access(
        viewer in 0u64..1_000,
        owner in 0u64..1_000,
        tenants in prop::collection::vec("[a-z]{1,6}", 0..4),
        query_tenant in "[a-z]{1,6}",
        permissions in prop::collection::vec(
            prop_oneof![
                Just("profile:read".to_string()),
                Just("user:read:any".to_string()),
            ],
            0..3,
        ),
    ) {
        let session = test_session(viewer, tenants.clone(), permissions);
        let allowed = can_access_user(&session, &query_tenant, owner);

        if allowed {
            prop_assert!(can_access_tenant(&session, &query_tenant));
        }
        if !tenants.contains(&query_tenant) {
            prop_assert!(!allowed);
        }
        if tenants.contains(&query_tenant) && owner == viewer {
            prop_assert!(allowed);
        }
    }
}

// ---------------------------------------------------------------------------
// 查询串 / Cookie 解析
// ---------------------------------------------------------------------------

proptest! {
    /// 性质：urlencode 后重新解析必须还原任意 UTF-8 键值。
    #[test]
    fn query_encoding_round_trips(key in "\\PC{0,32}", value in "\\PC{0,32}") {
        let query = format!("{}={}", urlencode(&key), urlencode(&value));
        let parsed = parse_query(&query);
        prop_assert_eq!(parsed.get(&key).map(String::as_str), Some(value.as_str()));
    }

    /// 性质：编码输出只包含 unreserved 字符或 %XX 转义。
    #[test]
    fn url_encoding_is_canonical(input in "\\PC{0,64}") {
        let encoded = urlencode(&input);
        let canonical = encoded
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'%'));
        prop_assert!(canonical);
    }

    /// 性质：任意查询串解析都不会 panic。
    #[test]
    fn query_parser_never_panics(query in "\\PC{0,256}") {
        let _ = parse_query(&query);
    }

    /// 性质：Cookie 头中任意位置的 app_session 都能被取出。
    #[test]
    fn cookie_parser_finds_session_anywhere(
        token in "[A-Za-z0-9_-]{0,64}",
        others in prop::collection::vec(("[a-z]{1,6}", "[A-Za-z0-9]{0,12}"), 0..5),
    ) {
        let mut header = format!("app_session={token}");
        for (key, value) in others {
            if key != "app_session" {
                header.push_str(&format!("; {key}={value}"));
            }
        }

        if let Some(headers) = headers_with_cookie(&header) {
            let parsed = cookie::parse_session(&headers);
            prop_assert_eq!(parsed.as_deref(), Some(token.as_str()));
        }
    }

    /// 性质：任意 Cookie 值都不会让解析器 panic。
    #[test]
    fn cookie_parser_never_panics(value in "\\PC{0,256}") {
        if let Some(headers) = headers_with_cookie(&value) {
            let _ = cookie::parse_session(&headers);
        }
    }
}

// ---------------------------------------------------------------------------
// 登录流程 / Mock IdP
// ---------------------------------------------------------------------------

proptest! {
    /// 性质：授权 URL 里只有 challenge；verifier / nonce 只存在于服务端 pending。
    #[test]
    fn begin_login_keeps_secrets_server_side(
        hint in prop::option::of("[A-Za-z0-9@._-]{2,24}"),
    ) {
        let oauth = OAuthState::dev();
        let url = flow::begin_login(&oauth, hint.as_deref(), 1_000).unwrap();

        prop_assert!(!url.contains("code_verifier"));
        let params = parse_query(url.split_once('?').unwrap().1);
        let state = params.get("state").unwrap();
        let pending = oauth.pending.lock().unwrap();
        let pending = pending.get(state).unwrap();

        prop_assert_eq!(
            pkce_challenge(&pending.verifier),
            params["code_challenge"].clone()
        );
        prop_assert_eq!(&pending.nonce, &params["nonce"]);
        prop_assert_eq!(pending.expires_at, 1_000 + oauth.config.login_state_ttl);
    }

    /// 性质：Token Endpoint 只接受与 challenge 匹配的 verifier。
    #[test]
    fn token_endpoint_rejects_wrong_verifier(
        verifier in verifier_strategy(),
        wrong in verifier_strategy(),
    ) {
        prop_assume!(verifier != wrong);

        let config = OAuthConfig::default();
        let idp = MockIdp::new(config.clone());
        let request = AuthorizeRequest {
            client_id: config.client_id.clone(),
            redirect_uri: config.redirect_uri.clone(),
            state: "s".into(),
            nonce: "n".into(),
            code_challenge: pkce_challenge(&verifier),
            code_challenge_method: "S256".into(),
            login_hint: Some("alice".into()),
        };
        let callback = idp.authorize(request, 1_000).unwrap();
        let codes = parse_query(callback.split_once('?').unwrap().1);
        let code = codes.get("code").unwrap();

        prop_assert!(matches!(
            idp.exchange_code(code, &wrong, &config.redirect_uri, 1_000),
            Err(AuthError::PkceMismatch)
        ));
        // 失败的交换已经消费掉 code，不能再用正确 verifier 重试。
        prop_assert!(idp.exchange_code(code, &verifier, &config.redirect_uri, 1_000).is_err());
    }

    /// 性质：authorize 只接受已登记的 redirect_uri 与 S256。
    #[test]
    fn authorize_rejects_unregistered_redirect_uri(
        other_redirect in "https?://[a-z.]{1,20}/[a-z/]{0,20}",
    ) {
        prop_assume!(other_redirect != OAuthConfig::default().redirect_uri);

        let config = OAuthConfig::default();
        let idp = MockIdp::new(config.clone());
        let request = AuthorizeRequest {
            client_id: config.client_id.clone(),
            redirect_uri: other_redirect,
            state: "s".into(),
            nonce: "n".into(),
            code_challenge: pkce_challenge("verifier"),
            code_challenge_method: "S256".into(),
            login_hint: None,
        };
        prop_assert!(idp.authorize(request, 1_000).is_err());

        let request = AuthorizeRequest {
            client_id: config.client_id.clone(),
            redirect_uri: config.redirect_uri.clone(),
            state: "s".into(),
            nonce: "n".into(),
            code_challenge: pkce_challenge("verifier"),
            code_challenge_method: "plain".into(),
            login_hint: None,
        };
        prop_assert!(idp.authorize(request, 1_000).is_err());
    }
}
