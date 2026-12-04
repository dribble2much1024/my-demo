//! 对 Cookie 头解析做覆盖率引导 fuzzing。
//!
//! 目标：任意 `Cookie` 头字节流都不能让 `parse_session` panic。

#![no_main]

use axum::http::{header::COOKIE, HeaderMap, HeaderValue};
use libfuzzer_sys::fuzz_target;
use oauth2_oidc::cookie::parse_session;

fuzz_target!(|data: &[u8]| {
    let Ok(value) = HeaderValue::from_bytes(data) else {
        return;
    };
    let mut headers = HeaderMap::new();
    headers.insert(COOKIE, value);
    let _ = parse_session(&headers);
});
