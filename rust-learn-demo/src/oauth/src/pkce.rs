use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};

/// 计算 PKCE 的 `code_challenge`。
///
/// 文章第二节：
/// `code_challenge = BASE64URL(SHA256(code_verifier))`
/// 必须使用 URL 安全、**无填充**的 Base64（RFC 7636 规定）。
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// 校验 Verifier 与 Challenge 是否匹配。
///
/// 比较的是重新计算出的 challenge，而不是直接比较 verifier。
/// verifier 只存在于服务端内存，不能出现在 URL、日志或浏览器可读 Cookie 中。
pub fn verify_pkce(verifier: &str, challenge: &str) -> bool {
    pkce_challenge(verifier) == challenge
}

/// 生成一个新的 verifier（32 字节随机数 → 43 字符 Base64URL）。
pub fn new_verifier() -> String {
    crate::util::random_token(32)
}

/// 生成随机 `code_challenge`，返回 `(verifier, challenge)`。
pub fn new_challenge() -> (String, String) {
    let verifier = new_verifier();
    let challenge = pkce_challenge(&verifier);
    (verifier, challenge)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 7636 官方测试向量：证明编码方式完全正确（无填充、URL 安全）。
    #[test]
    fn pkce_challenge_is_standard_base64url_sha256() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(pkce_challenge(verifier), expected);
        assert!(verify_pkce(verifier, expected));
        assert!(!verify_pkce("wrong-verifier", expected));
    }
}
