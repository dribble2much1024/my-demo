use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

/// 当前位置的 Unix 时间戳（秒）。
///
/// 文章强调所有 Token / Session 都必须检查 `exp`。把“当前时间”抽成函数，
/// 是为了让单元测试可以传入固定的 `now`，不需要真的等待五分钟。
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_secs()
}

/// 生成密码学安全的随机字符串（URL 安全、无填充）。
///
/// 文章明确要求 state / nonce / code_verifier / Session ID 使用
/// “不可预测的随机字符串，用户 ID、时间戳和固定常量都不合格”。
/// 这里使用操作系统的 CSPRNG（`OsRng`），而不是 `rand::thread_rng` 之外的弱随机源。
pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

/// 只保存 Session ID 的哈希，不保存明文。
///
/// 文章提到数据库发生只读泄露时，攻击者拿到记录也无法直接登录。
/// Demo 用内存 Map 模拟数据库，但同样只存哈希。
pub fn hash_session_id(token: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(token.as_bytes()))
}

/// 极简 URL 编码，只为 Demo 拼授权 URL 使用。
/// 生产环境应使用 `url` crate 的 `form_urlencoded`。
pub fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// 获取互斥锁；锁中毒时取回内部数据，Demo 不因此 panic。
pub fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    out.push(byte);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 从 `a=1&b=2` 形式的查询串中读取参数（仅测试与 Mock IdP 内部使用）。
pub fn parse_query(query: &str) -> std::collections::HashMap<String, String> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            Some((percent_decode(key), percent_decode(value)))
        })
        .collect()
}
