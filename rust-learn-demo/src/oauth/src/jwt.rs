use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;

use crate::error::AuthError;

/// JWT 头部。文章第三节：只允许配置的签名算法。
#[derive(Debug, Serialize, Deserialize)]
pub struct JwtHeader {
    pub alg: String,
    #[serde(default)]
    pub typ: String,
}

/// 使用 HMAC-SHA256 签发 JWT。
///
/// Demo 用 HMAC 模拟 OIDC Provider 的签名过程；
/// 生产环境应由 Provider 用私钥签名，应用用 JWKS 公钥验签。
pub fn sign_jwt<T: Serialize>(claims: &T, key: &[u8]) -> Result<String, AuthError> {
    let header = JwtHeader {
        alg: "HS256".into(),
        typ: "JWT".into(),
    };
    let header_b64 = URL_SAFE_NO_PAD
        .encode(serde_json::to_vec(&header).map_err(|e| AuthError::InvalidIdToken(e.to_string()))?);
    let payload_b64 = URL_SAFE_NO_PAD
        .encode(serde_json::to_vec(claims).map_err(|e| AuthError::InvalidIdToken(e.to_string()))?);

    let signing_input = format!("{header_b64}.{payload_b64}");
    let mut mac = Hmac::<Sha256>::new_from_slice(key)
        .map_err(|e| AuthError::InvalidIdToken(e.to_string()))?;
    mac.update(signing_input.as_bytes());
    let signature = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());

    Ok(format!("{signing_input}.{signature}"))
}

/// 验证 JWT 的算法、签名，并返回解码后的 Claims。
///
/// 顺序很重要：先读 header 确认 `alg` 在允许列表内，再用对应密钥验签，
/// 最后才解析 payload。绝不能先信任 payload 再验签。
pub fn verify_jwt(token: &str, key: &[u8], allowed_alg: &str) -> Result<Value, AuthError> {
    let mut parts = token.split('.');
    let (Some(header_b64), Some(payload_b64), Some(signature_b64), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(AuthError::InvalidIdToken("malformed jwt".into()));
    };

    let header_bytes = URL_SAFE_NO_PAD
        .decode(header_b64)
        .map_err(|_| AuthError::InvalidIdToken("malformed header".into()))?;
    let header: JwtHeader = serde_json::from_slice(&header_bytes)
        .map_err(|_| AuthError::InvalidIdToken("malformed header".into()))?;

    // 1. 算法白名单。拒绝 `alg: none` 或攻击者替换算法。
    if header.alg != allowed_alg {
        return Err(AuthError::InvalidIdToken("unexpected alg".into()));
    }

    let signature = URL_SAFE_NO_PAD
        .decode(signature_b64)
        .map_err(|_| AuthError::InvalidIdToken("malformed signature".into()))?;

    // 2. 常量时间比较签名，避免时序侧信道。
    let mut mac = Hmac::<Sha256>::new_from_slice(key)
        .map_err(|e| AuthError::InvalidIdToken(e.to_string()))?;
    mac.update(format!("{header_b64}.{payload_b64}").as_bytes());
    mac.verify_slice(&signature)
        .map_err(|_| AuthError::InvalidIdToken("bad signature".into()))?;

    // 3. 验签通过后才解析 payload。
    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| AuthError::InvalidIdToken("malformed payload".into()))?;
    serde_json::from_slice(&payload_bytes)
        .map_err(|_| AuthError::InvalidIdToken("malformed claims".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_tampered_signature_and_wrong_alg() {
        let token = sign_jwt(&json!({"sub": "alice"}), b"development-key").unwrap();
        assert!(verify_jwt(&token, b"development-key", "HS256").is_ok());
        // 密钥不对 → 拒绝。
        assert!(verify_jwt(&token, b"other-key", "HS256").is_err());
        // 算法不在白名单 → 拒绝。
        assert!(verify_jwt(&token, b"development-key", "RS256").is_err());

        // 篡改 payload 后签名失效。
        let mut parts: Vec<&str> = token.split('.').collect();
        let tampered = URL_SAFE_NO_PAD.encode(br#"{"sub":"admin"}"#);
        parts[1] = &tampered;
        let tampered = parts.join(".");
        assert!(verify_jwt(&tampered, b"development-key", "HS256").is_err());
    }
}
