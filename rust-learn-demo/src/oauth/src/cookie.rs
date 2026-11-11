use axum::http::{header::COOKIE, HeaderMap, HeaderValue};

/// Cookie 名称。Cookie 里只保存高熵随机 Session ID，绝不保存 JWT。
pub const SESSION_COOKIE: &str = "app_session";

/// 从请求头解析 Session ID。
pub fn parse_session(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| {
            let (key, value) = pair.trim().split_once('=')?;
            (key == SESSION_COOKIE).then(|| value.to_string())
        })
        .next()
}

/// 构造登录成功后的 `Set-Cookie`。
///
/// 文章第四节逐项解释了属性：
/// - `HttpOnly`：页面 JS 读不到，降低 XSS 窃取风险；
/// - `Secure`：只在 HTTPS 下发送（本地 HTTP Demo 可关闭）；
/// - `SameSite=Lax`：限制跨站携带，同时兼容顶层 OAuth 回调；
/// - `Path=/`：明确作用路径；
/// - `Max-Age`：浏览器侧过期时间与服务端 Session 生命周期接近。
pub fn set_session_cookie(token: &str, max_age: u64, secure: bool) -> HeaderValue {
    let mut value =
        format!("{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}");
    if secure {
        value.push_str("; Secure");
    }
    HeaderValue::from_str(&value).expect("session cookie is valid header value")
}

/// 注销时让浏览器立即删除 Cookie。
///
/// 只删 Cookie 不够：服务端 Session 必须同时撤销（文章第五节）。
pub fn clear_session_cookie() -> HeaderValue {
    HeaderValue::from_static("app_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_contains_required_attributes() {
        let cookie = set_session_cookie("opaque-token", 3600, true);
        let cookie = cookie.to_str().unwrap();

        assert!(cookie.contains("app_session=opaque-token"));
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("Secure"));
        assert!(cookie.contains("SameSite=Lax"));
        assert!(cookie.contains("Path=/"));
        assert!(cookie.contains("Max-Age=3600"));
        // Cookie 里不应该出现 JWT 的三段结构。
        assert!(!cookie.contains('.'));
    }

    #[test]
    fn local_http_can_disable_secure_but_keeps_httponly() {
        let cookie = set_session_cookie("opaque-token", 3600, false);
        let cookie = cookie.to_str().unwrap();
        assert!(!cookie.contains("Secure"));
        assert!(cookie.contains("HttpOnly"));
    }
}
