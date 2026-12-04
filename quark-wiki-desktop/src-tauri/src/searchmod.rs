use crate::vault::{is_hidden, is_markdown};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize)]
pub struct Hit {
    pub path: String,
    pub name: String,
    pub snippet: String,
    pub rank: u8,
}

/// M0 的字面全文检索：逐文件扫描，行为对齐 Web 版 server.js 的 search()。
/// M1 会替换为 tantivy BM25 + jieba 分词。
pub fn search(base: &Path, q: &str) -> Vec<Hit> {
    let kw = q.trim().to_lowercase();
    let mut hits = Vec::new();
    if kw.is_empty() {
        return hits;
    }
    walk(base, "", &kw, &mut hits);
    hits
}

fn walk(dir: &Path, rel: &str, kw: &str, hits: &mut Vec<Hit>) {
    if hits.len() >= 200 {
        return;
    }
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return,
    };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let child_rel = if rel.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", rel, name)
        };
        if path.is_dir() {
            walk(&path, &child_rel, kw, hits);
        } else if is_markdown(&name) {
            if is_hidden(&child_rel) {
                continue;
            }
            let name_hit = name.to_lowercase().contains(kw);
            let mut snippet = String::new();
            let mut content_hit = false;
            if let Ok(text) = std::fs::read_to_string(&path) {
                for line in text.lines() {
                    if line.to_lowercase().contains(kw) {
                        content_hit = true;
                        snippet = line.trim().chars().take(160).collect();
                        break;
                    }
                }
            }
            if name_hit || content_hit {
                hits.push(Hit {
                    path: child_rel,
                    name,
                    snippet,
                    rank: if name_hit { 4 } else { 1 },
                });
            }
            if hits.len() >= 200 {
                return;
            }
        }
    }
}
