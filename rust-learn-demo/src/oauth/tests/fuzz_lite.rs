//! Stable 工具链下的 fuzzing 兜底。
//!
//! 真正的覆盖率引导 fuzzing 见 `fuzz/fuzz_targets/`（需要 nightly + cargo-fuzz）。
//! 这里用 proptest 生成大量任意字节 / Token 形态的输入，验证所有直接处理
//! 不可信输入的解析器都只返回错误而不会 panic。CI 中无需 nightly 即可运行。

use axum::http::{header::COOKIE, HeaderMap, HeaderValue};
use oauth2_oidc::claims::{validate_id_token, ExpectedClaims};
use oauth2_oidc::cookie;
use oauth2_oidc::jwt::verify_jwt;
use oauth2_oidc::util::{parse_query, urlencode};
use proptest::prelude::*;

fn parse_into_header(value: &str) -> Option<HeaderMap> {
    let mut headers = HeaderMap::new();
    headers.insert(COOKIE, HeaderValue::from_str(value).ok()?);
    Some(headers)
}

proptest! {
    /// 任意字节流都不能让解析器崩溃。
    #[test]
    fn parsers_survive_arbitrary_bytes(data in prop::collection::vec(any::<u8>(), 0..1024)) {
        let input = String::from_utf8_lossy(&data);

        let _ = parse_query(&input);
        let _ = urlencode(&input);
        let _ = verify_jwt(&input, b"development-key", "HS256");

        if let Some(headers) = parse_into_header(&input) {
            let _ = cookie::parse_session(&headers);
        }

        let expected = ExpectedClaims {
            issuer: "https://issuer.test",
            audience: "client",
            nonce: "n",
            now: 1_500,
            leeway: 0,
        };
        // 任意输入都不可能是我们签发的合法 ID Token。
        prop_assert!(validate_id_token(&input, b"development-key", "HS256", &expected).is_err());
    }

    /// 典型攻击形态：分段 JWT / 查询串 / Cookie。
    #[test]
    fn parsers_survive_adversarial_shapes(
        input in "[A-Za-z0-9+/=_.%&;= -]{0,512}",
        dots in 0usize..5,
    ) {
        let shaped = format!("{}{}", input, ".".repeat(dots));

        let _ = parse_query(&shaped);
        let _ = verify_jwt(&shaped, b"development-key", "HS256");
        if let Some(headers) = parse_into_header(&shaped) {
            let _ = cookie::parse_session(&headers);
        }
    }
}
