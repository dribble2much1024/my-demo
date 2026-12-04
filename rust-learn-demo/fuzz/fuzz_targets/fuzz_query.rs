//! 对 `parse_query` / `urlencode` 做覆盖率引导 fuzzing。
//!
//! 目标：任意字节流都不能让解析器 panic、越界或死循环。
//! 协议实现直接处理来自浏览器的不可信输入，属于文章第二节的典型 fuzzing 场景。

#![no_main]

use libfuzzer_sys::fuzz_target;
use oauth2_oidc::util::{parse_query, urlencode};

fuzz_target!(|data: &[u8]| {
    let input = String::from_utf8_lossy(data);

    // 解析任意查询串。
    let _ = parse_query(&input);

    // 编码后重新解析必须能往返，且编码输出只含合法字符。
    let encoded = urlencode(&input);
    assert!(encoded
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'%')));
    let round_trip = parse_query(&format!("k={encoded}"));
    assert_eq!(round_trip.get("k").map(String::as_str), Some(input.as_ref()));
});
