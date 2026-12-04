//! 对 JWT 解析 / 验签做覆盖率引导 fuzzing。
//!
//! 目标：攻击者构造的三段式字符串、超长 header、非法 base64、`alg: none`
//! 等输入都不能导致 panic，只能返回 `AuthError`。

#![no_main]

use libfuzzer_sys::fuzz_target;
use oauth2_oidc::jwt::verify_jwt;

fuzz_target!(|data: &[u8]| {
    let token = String::from_utf8_lossy(data);
    let _ = verify_jwt(&token, b"development-key", "HS256");
    // 也覆盖“算法白名单为空”的调用形态。
    let _ = verify_jwt(&token, b"", "");
});
