use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

/// 认证 / 授权错误。
///
/// 文章第九节：
/// - 对外只区分 401（没有有效 Session，需要重新登录）和 403（身份有效但无权限）；
/// - “签名错了 / nonce 错了 / 用户不存在”等细节不能原样返回；
/// - 详细原因只写入结构化审计日志。
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("state is missing, expired or already consumed")]
    InvalidState,
    #[error("authorization callback contained an error")]
    CallbackError,
    #[error("authorization code is invalid, expired or already used")]
    InvalidCode,
    #[error("PKCE verification failed")]
    PkceMismatch,
    #[error("ID token rejected: {0}")]
    InvalidIdToken(String),
    #[error("missing session cookie")]
    MissingSession,
    #[error("session expired or revoked")]
    ExpiredSession,
    #[error("forbidden")]
    Forbidden,
    #[error("provider error: {0}")]
    Provider(String),
}

impl AuthError {
    /// 只暴露粗粒度状态码，避免帮助攻击者区分失败原因。
    pub fn status(&self) -> StatusCode {
        match self {
            AuthError::Forbidden => StatusCode::FORBIDDEN,
            AuthError::MissingSession | AuthError::ExpiredSession => StatusCode::UNAUTHORIZED,
            AuthError::Provider(_) => StatusCode::BAD_GATEWAY,
            _ => StatusCode::BAD_REQUEST,
        }
    }

    /// 返回给客户端的通用文案。
    pub fn public_message(&self) -> &'static str {
        match self {
            AuthError::Forbidden => "forbidden",
            AuthError::MissingSession | AuthError::ExpiredSession => "authentication required",
            _ => "login failed",
        }
    }

    /// 结构化审计日志。
    ///
    /// 注意这里只记录错误类别；authorization code、Token、Cookie、verifier
    /// 都不进入日志（文章第九、十二节反复强调）。
    pub fn audit(&self, request_id: &str) {
        tracing::warn!(error = %self, request_id, "oauth request rejected");
    }
}

impl IntoResponse for AuthError {
    fn into_response(self) -> Response {
        // 生产环境应由中间件注入真实的 request_id，用于把客户端看到的通用错误
        // 与审计日志关联起来。Demo 生成一个短随机 ID。
        let request_id = crate::util::random_token(8);
        self.audit(&request_id);
        let body = Json(json!({
            "error": self.public_message(),
            "request_id": request_id,
        }));
        (self.status(), body).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_errors_map_to_401_and_403() {
        // 没有 Session / Session 过期 → 401。
        assert_eq!(AuthError::MissingSession.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(AuthError::ExpiredSession.status(), StatusCode::UNAUTHORIZED);
        // 身份有效但没有权限 → 403。
        assert_eq!(AuthError::Forbidden.status(), StatusCode::FORBIDDEN);
        // 细节不暴露给客户端。
        assert_eq!(AuthError::Forbidden.public_message(), "forbidden");
    }
}
