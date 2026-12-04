use crate::llm::LlmConfig;
use futures_util::StreamExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// 单篇正文上限 / 总预算（按字符计）。
const PER_DOC_LIMIT: usize = 8000;
const TOTAL_BUDGET: usize = 40000;
const TRUNC_MARK: &str = "…（已截断）";

/// 拼装好的材料上下文。
pub struct Context {
    pub text: String,
    pub used: Vec<String>,
    pub chars: usize,
}

/// 按传入顺序读取路径，去掉 frontmatter、单篇截断、总量超预算时从尾部丢弃整篇。
pub fn build_context(base: &Path, paths: &[String]) -> Context {
    let mut text = String::new();
    let mut used: Vec<String> = Vec::new();
    let mut chars = 0usize;

    for rel in paths {
        let abs = match crate::fsops::safe_join(base, rel) {
            Ok(p) => p,
            Err(_) => continue,
        };
        let content = match std::fs::read_to_string(&abs) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let body = strip_frontmatter(&content);
        let title = frontmatter_title(&content).unwrap_or_else(|| stem_of(rel));
        let piece = truncate_chars(body, PER_DOC_LIMIT);
        let chunk = format!("## {}\n{}\n\n{}", title, rel, piece);
        let chunk_chars = chunk.chars().count();

        if chars + chunk_chars > TOTAL_BUDGET {
            // 保持顺序，从尾部丢弃，不再跳着取后续文章。
            break;
        }
        text.push_str(&chunk);
        used.push(rel.clone());
        chars += chunk_chars;
    }

    Context { text, used, chars }
}

/// 固定的 system 提示词 + 带关键词与材料的 user 内容。
pub fn build_prompt(query: &str, ctx: &Context) -> (String, String) {
    let system = "你是知识库整理助手。用户会给你若干篇笔记，要求你按主题合成一篇汇总。\n\
硬性要求：\n\
1. 只使用给定材料中的信息，不得补充材料之外的事实、数字或结论。\n\
2. 合并重复观点，同一件事只说一次，不要按原文逐篇复述。\n\
3. 按主题分节，用二级标题；保留关键技术细节、命令、数字。\n\
4. 材料之间如有冲突，明确指出分歧，不要自行裁决。\n\
5. 全文用中文，Markdown 格式，不要输出 frontmatter。\n\
6. 结尾用「## 引用来源」列出用到的文章路径，格式为 - [[路径]]。\n\
如果材料与问题无关，直接说明「材料中没有相关内容」，不要编造。"
        .to_string();
    let user = format!("关键词：{}\n\n材料如下：\n{}", query, ctx.text);
    (system, user)
}

/// 流式调用 OpenAI 兼容的 /chat/completions，逐段回调增量文本。
pub async fn stream_chat(
    cfg: &LlmConfig,
    system: &str,
    user: &str,
    cancel: Arc<AtomicBool>,
    mut on_delta: impl FnMut(&str),
) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消".to_string());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败：{e}"))?;
    let base = cfg.base_url.trim().trim_end_matches('/');
    let payload = serde_json::json!({
        "model": cfg.model,
        "stream": true,
        "max_tokens": cfg.max_tokens,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
    });

    let resp = client
        .post(format!("{base}/chat/completions"))
        .header("Authorization", format!("Bearer {}", cfg.api_key.trim()))
        .header("Content-Type", "application/json")
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("请求失败：{e}"))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp
            .text()
            .await
            .unwrap_or_else(|e| format!("读取响应失败：{e}"));
        return Err(format!("HTTP {}：{}", status.as_u16(), body));
    }

    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".to_string());
        }
        let chunk = chunk.map_err(|e| format!("读取流失败：{e}"))?;
        buf.push_str(&String::from_utf8_lossy(&chunk));

        loop {
            let nl = match buf.find('\n') {
                Some(i) => i,
                None => break,
            };
            let line: String = buf[..nl].to_string();
            buf.drain(..=nl);
            let line = line.trim_end_matches('\r');
            let data = match line.strip_prefix("data: ") {
                Some(d) => d.trim(),
                None => continue,
            };
            if data == "[DONE]" {
                return Ok(());
            }
            if data.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(data) {
                if let Some(c) = v
                    .get("choices")
                    .and_then(|c| c.get(0))
                    .and_then(|c| c.get("delta"))
                    .and_then(|d| d.get("content"))
                    .and_then(|x| x.as_str())
                {
                    if !c.is_empty() {
                        on_delta(c);
                    }
                }
            }
        }
    }

    Ok(())
}

/// 写入带 digest frontmatter 的笔记；已存在且不允许覆盖时返回错误由前端询问。
pub fn save_digest(
    base: &Path,
    path: &str,
    title: &str,
    body: &str,
    sources: &[String],
    overwrite: bool,
) -> Result<String, String> {
    let abs = crate::fsops::safe_join(base, path)?;
    if abs.exists() && !overwrite {
        return Err(format!("文件已存在：{path}"));
    }
    if let Some(parent) = abs.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    }

    let clean_body = strip_frontmatter(body);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut fm = String::new();
    fm.push_str("---\n");
    fm.push_str(&format!("title: {}\n", yaml_quote(title.trim())));
    fm.push_str("type: digest\n");
    fm.push_str(&format!("created: {today}\n"));
    fm.push_str("sources:\n");
    for s in sources {
        fm.push_str(&format!("  - {}\n", yaml_quote(s)));
    }
    fm.push_str("---\n\n");

    let full = format!("{fm}{}", clean_body.trim_start());
    std::fs::write(&abs, full).map_err(|e| format!("写入失败：{e}"))?;
    Ok(path.to_string())
}

/// 把任意字符串安全地写进 YAML 双引号标量。
fn yaml_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// 去掉开头的 YAML frontmatter（兼容 CRLF），返回正文。
fn strip_frontmatter(s: &str) -> &str {
    let start = if s.starts_with("---\r\n") {
        5
    } else if s.starts_with("---\n") {
        4
    } else {
        return s;
    };
    if let Some(rel) = s[start..].find("\n---") {
        let after = start + rel + 4; // 跳过 "\n---"
        let rest = &s[after..];
        let rest = rest.strip_prefix('\r').unwrap_or(rest);
        let rest = rest.strip_prefix('\n').unwrap_or(rest);
        return rest;
    }
    s
}

fn frontmatter_title(content: &str) -> Option<String> {
    let body = content.replace("\r\n", "\n");
    let rest = body.strip_prefix("---\n")?;
    let end = rest.find("\n---")?;
    let fm = &rest[..end];
    for line in fm.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("title:") {
            let v = v.trim().trim_matches(|c| c == '"' || c == '\'').trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn stem_of(rel: &str) -> String {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let lower = name.to_lowercase();
    if lower.ends_with(".markdown") {
        name[..name.len() - ".markdown".len()].to_string()
    } else if lower.ends_with(".md") {
        name[..name.len() - ".md".len()].to_string()
    } else {
        name.to_string()
    }
}

/// 按字符边界截断，超出时追加截断标记。
fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut = s
        .char_indices()
        .nth(max)
        .map(|(i, _)| i)
        .unwrap_or(s.len());
    format!("{}{TRUNC_MARK}", &s[..cut])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp_base(tag: &str) -> PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let mut p = std::env::temp_dir();
        p.push(format!("qw-digest-{}-{}-{}", tag, std::process::id(), n));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn build_context_truncates_single_doc() {
        let base = tmp_base("one");
        let content = format!("---\ntitle: 大文档\n---\n{}", "字".repeat(20000));
        std::fs::write(base.join("big.md"), content).unwrap();

        let ctx = build_context(&base, &["big.md".to_string()]);
        assert_eq!(ctx.used, vec!["big.md".to_string()]);
        assert!(ctx.text.contains("## 大文档"), "标题应取自 frontmatter");
        assert!(ctx.text.contains(TRUNC_MARK), "超长正文应带截断标记");
        assert!(ctx.chars < 9000, "单篇应被截到约 8000 字符，实际 {}", ctx.chars);

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn build_context_drops_tail_when_over_budget() {
        let base = tmp_base("many");
        let mut paths = Vec::new();
        // 每篇截断后约 8000 字符，5 篇约 40000，超出预算时尾部整篇丢弃。
        for i in 0..6 {
            let name = format!("d{i}.md");
            let content = format!("---\ntitle: doc{i}\n---\n{}", "文".repeat(10000));
            std::fs::write(base.join(&name), content).unwrap();
            paths.push(name);
        }

        let ctx = build_context(&base, &paths);
        assert!(
            ctx.used.len() < paths.len(),
            "预算超出时应丢弃尾部整篇：used={} input={}",
            ctx.used.len(),
            paths.len()
        );
        assert!(!ctx.used.is_empty());
        assert!(ctx.chars <= TOTAL_BUDGET, "总字符不应超预算：{}", ctx.chars);

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn save_digest_refuses_existing_without_overwrite() {
        let base = tmp_base("exists");
        std::fs::create_dir_all(base.join("notes")).unwrap();
        std::fs::write(base.join("notes/d.md"), "old").unwrap();

        let err = save_digest(
            &base,
            "notes/d.md",
            "标题",
            "正文",
            &["a.md".to_string()],
            false,
        )
        .unwrap_err();
        assert!(err.contains("文件已存在"), "错误信息：{err}");
        assert_eq!(std::fs::read_to_string(base.join("notes/d.md")).unwrap(), "old");

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn save_digest_writes_frontmatter_and_sources() {
        let base = tmp_base("write");
        let out = save_digest(
            &base,
            "notes/out.md",
            "汇总标题",
            "正文内容",
            &["a.md".to_string(), "b.md".to_string()],
            false,
        )
        .unwrap();
        assert_eq!(out, "notes/out.md");

        let txt = std::fs::read_to_string(base.join("notes/out.md")).unwrap();
        assert!(txt.contains("title: \"汇总标题\""));
        assert!(txt.contains("type: digest"));
        assert!(txt.contains("created:"));
        assert!(txt.contains("sources:"));
        assert!(txt.contains("  - \"a.md\""));
        assert!(txt.contains("  - \"b.md\""));
        assert!(txt.contains("正文内容"));

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn save_digest_escapes_yaml_scalars() {
        let base = tmp_base("escape");
        save_digest(
            &base,
            "notes/esc.md",
            "redis: 缓存 \"汇总\"",
            "正文",
            &["a#b:c.md".to_string()],
            false,
        )
        .unwrap();

        let txt = std::fs::read_to_string(base.join("notes/esc.md")).unwrap();
        assert!(
            txt.contains("title: \"redis: 缓存 \\\"汇总\\\"\""),
            "标题应被双引号包裹并转义引号：{txt}"
        );
        assert!(
            txt.contains("  - \"a#b:c.md\""),
            "含特殊字符的 sources 应被双引号包裹：{txt}"
        );

        std::fs::remove_dir_all(&base).ok();
    }

    /// 启动一次性本地 HTTP 服务，返回 (地址, JoinHandle)。
    fn mock_server(status_line: &'static str, content_type: &'static str, body: &'static str) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                let mut req = [0u8; 4096];
                let _ = sock.read(&mut req);
                let resp = format!(
                    "{status_line}\r\nContent-Type: {content_type}\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes());
                let _ = sock.flush();
            }
        });
        (format!("http://{addr}/v1"), handle)
    }

    fn test_cfg(base_url: String) -> LlmConfig {
        LlmConfig {
            base_url,
            api_key: "k".to_string(),
            model: "m".to_string(),
            max_tokens: 8,
        }
    }

    #[test]
    fn stream_chat_parses_sse_deltas() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n\
data: {\"choices\":[{\"delta\":{\"content\":\"世界\"}}]}\n\n\
data: [DONE]\n\n";
        let (url, handle) = mock_server("HTTP/1.1 200 OK", "text/event-stream", body);
        let mut out = String::new();
        let res = tauri::async_runtime::block_on(stream_chat(
            &test_cfg(url),
            "s",
            "u",
            Arc::new(AtomicBool::new(false)),
            |d| out.push_str(d),
        ));
        handle.join().ok();
        assert!(res.is_ok(), "err={res:?}");
        assert_eq!(out, "你好世界");
    }

    #[test]
    fn stream_chat_reports_http_status_and_body() {
        let (url, handle) = mock_server(
            "HTTP/1.1 401 Unauthorized",
            "application/json",
            "{\"error\":\"invalid api key\"}",
        );
        let res = tauri::async_runtime::block_on(stream_chat(
            &test_cfg(url),
            "s",
            "u",
            Arc::new(AtomicBool::new(false)),
            |_| {},
        ));
        handle.join().ok();
        let err = res.unwrap_err();
        assert!(err.starts_with("HTTP 401："), "err={err}");
        assert!(err.contains("invalid api key"), "err={err}");
    }

    #[test]
    fn stream_chat_aborts_immediately_when_cancelled() {
        // 取消标记已置位时应在发起请求前直接返回。
        let res = tauri::async_runtime::block_on(stream_chat(
            &test_cfg("http://127.0.0.1:9/v1".to_string()),
            "s",
            "u",
            Arc::new(AtomicBool::new(true)),
            |_| {},
        ));
        assert_eq!(res.unwrap_err(), "已取消");
    }

    #[test]
    fn save_digest_strips_existing_frontmatter() {
        let base = tmp_base("strip");
        let body = "---\ntitle: 旧\n---\n真正的正文";
        save_digest(&base, "x.md", "新标题", body, &[], false).unwrap();
        let txt = std::fs::read_to_string(base.join("x.md")).unwrap();
        assert_eq!(txt.matches("title:").count(), 1, "不应出现重复 frontmatter");
        assert_eq!(txt.matches("---").count(), 2, "只应有一对分隔符");
        assert!(txt.contains("真正的正文"));

        std::fs::remove_dir_all(&base).ok();
    }
}
