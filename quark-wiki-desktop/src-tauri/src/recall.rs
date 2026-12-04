use crate::vault::{is_hidden, is_markdown};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Serialize, Clone)]
pub struct RecallHit {
    pub path: String,
    pub title: String,
    pub score: f64,
    pub snippets: Vec<String>,
    pub matched: Vec<String>,
}

/// 内置同义词表：关键词 -> 同义词列表。命中同义词按 0.6 计权。
pub const DEFAULT_SYNONYMS: &[(&str, &[&str])] = &[
    ("面经", &["interview", "面试", "面题"]),
    ("缓存", &["cache", "caching", "redis"]),
    ("数据库", &["database", "db", "mysql", "sql"]),
    ("并发", &["concurrent", "concurrency", "并行"]),
    ("分布式", &["distributed", "集群"]),
    ("算法", &["algorithm", "leetcode", "刷题"]),
    ("网络", &["network", "tcp", "http"]),
    ("性能", &["performance", "优化", "optimize"]),
];

/// 关键词召回：遍历各库，按标题/路径/正文加权打分，返回相关度降序的前 100 条。
pub fn recall(base: &Path, vaults: &[String], query: &str) -> Vec<RecallHit> {
    let keywords = parse_keywords(query);
    if keywords.is_empty() {
        return Vec::new();
    }
    let synonyms = build_synonyms(base);
    let ctx = Ctx { keywords, synonyms };
    let mut hits = Vec::new();
    for v in vaults {
        let vp = base.join(v);
        if vp.is_dir() {
            walk(&vp, v, &ctx, &mut hits);
        }
    }
    hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    hits.truncate(100);
    hits
}

struct Ctx {
    keywords: Vec<String>,
    synonyms: HashMap<String, Vec<String>>,
}

/// 按空白切分、去重、丢弃空词，英文统一转小写。
fn parse_keywords(q: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for tok in q.split_whitespace() {
        let t = tok.to_lowercase();
        if t.is_empty() || !seen.insert(t.clone()) {
            continue;
        }
        out.push(t);
    }
    out
}

/// 默认同义词表 + 数据根目录下的 synonyms.json（同名以文件为准）。
fn build_synonyms(base: &Path) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for (k, vals) in DEFAULT_SYNONYMS {
        map.insert(k.to_lowercase(), vals.iter().map(|s| s.to_lowercase()).collect());
    }
    if let Ok(txt) = std::fs::read_to_string(base.join("synonyms.json")) {
        if let Ok(serde_json::Value::Object(obj)) = serde_json::from_str(&txt) {
            for (k, v) in obj {
                if let Some(arr) = v.as_array() {
                    let vals: Vec<String> = arr
                        .iter()
                        .filter_map(|x| x.as_str())
                        .map(|s| s.to_lowercase())
                        .collect();
                    map.insert(k.to_lowercase(), vals);
                }
            }
        }
    }
    map
}

fn walk(dir: &Path, rel: &str, ctx: &Ctx, out: &mut Vec<RecallHit>) {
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
            walk(&path, &child_rel, ctx, out);
        } else if is_markdown(&name) {
            if is_hidden(&child_rel) {
                continue;
            }
            let content = match std::fs::read_to_string(&path) {
                Ok(c) => c,
                Err(_) => continue,
            };
            let stem = stem_of(&name);
            let dir_rel = child_rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            let (score, k, matched, snippets) =
                score_doc(&stem, dir_rel, &content, &ctx.keywords, &ctx.synonyms);
            if k > 0 {
                let title = frontmatter_title(&content).unwrap_or_else(|| stem.clone());
                out.push(RecallHit {
                    path: child_rel,
                    title,
                    score,
                    snippets,
                    matched,
                });
            }
        }
    }
}

/// 打分核心：标题原词 10 / 同义词 6；路径原词 5 / 同义词 3；
/// 正文原词 1/次、同义词 0.6/次，正文命中累计上限 8 次；
/// 多关键词时总分再乘 (1 + 0.25 * (k - 1))，k 为命中的关键词种类数。
/// 返回 (总分, 命中关键词种类数 k, 命中关键词, 片段)。
pub fn score_doc(
    title: &str,
    dir: &str,
    body: &str,
    keywords: &[String],
    synonyms: &HashMap<String, Vec<String>>,
) -> (f64, usize, Vec<String>, Vec<String>) {
    let title_lower = title.to_lowercase();
    let dir_lower = dir.to_lowercase();
    let body_lower = body.to_lowercase();

    let mut base = 0.0f64;
    let mut k = 0usize;
    let mut matched = Vec::new();
    let mut body_hits = 0usize;

    for kw in keywords {
        let empty: Vec<String> = Vec::new();
        let syns = synonyms.get(kw).unwrap_or(&empty);
        let mut hit = false;

        if title_lower.contains(kw.as_str()) {
            base += 10.0;
            hit = true;
        } else if syns.iter().any(|s| title_lower.contains(s.as_str())) {
            base += 6.0;
            hit = true;
        }

        if dir_lower.contains(kw.as_str()) {
            base += 5.0;
            hit = true;
        } else if syns.iter().any(|s| dir_lower.contains(s.as_str())) {
            base += 3.0;
            hit = true;
        }

        for _ in 0..count_occ(&body_lower, kw) {
            if body_hits >= 8 {
                break;
            }
            base += 1.0;
            body_hits += 1;
            hit = true;
        }
        for s in syns {
            for _ in 0..count_occ(&body_lower, s) {
                if body_hits >= 8 {
                    break;
                }
                base += 0.6;
                body_hits += 1;
                hit = true;
            }
        }

        if hit {
            k += 1;
            matched.push(kw.clone());
        }
    }

    let factor = if k > 1 { 1.0 + 0.25 * (k as f64 - 1.0) } else { 1.0 };
    let score = base * factor;

    let mut needles: Vec<String> = keywords.to_vec();
    for kw in keywords {
        if let Some(syns) = synonyms.get(kw) {
            needles.extend(syns.iter().cloned());
        }
    }
    let snippets = build_snippets(body, &needles);

    (score, k, matched, snippets)
}

fn count_occ(haystack_lower: &str, needle_lower: &str) -> usize {
    if needle_lower.is_empty() {
        return 0;
    }
    haystack_lower.matches(needle_lower).count()
}

/// 每处命中取前后各 80 字符（按字符边界切），压缩空白，最多 3 段去重。
fn build_snippets(body: &str, needles: &[String]) -> Vec<String> {
    let lower = body.to_lowercase();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for n in needles {
        if n.is_empty() {
            continue;
        }
        let mut from = 0usize;
        while from <= lower.len() {
            match lower[from..].find(n.as_str()) {
                Some(rel) => {
                    let start = from + rel;
                    let end = start + n.len();
                    spans.push((start, end));
                    from = end;
                }
                None => break,
            }
        }
    }
    spans.sort_unstable();
    let mut out: Vec<String> = Vec::new();
    for (s, e) in spans {
        let w = window(body, s, e);
        if !w.is_empty() && !out.contains(&w) {
            out.push(w);
            if out.len() >= 3 {
                break;
            }
        }
    }
    out
}

/// 取命中位置前后各 80 字符，确保按字符边界切分，再压缩空白。
fn window(text: &str, start: usize, end: usize) -> String {
    let mut s = start.min(text.len());
    while s > 0 && !text.is_char_boundary(s) {
        s -= 1;
    }
    let mut e = end.min(text.len());
    while e < text.len() && !text.is_char_boundary(e) {
        e += 1;
    }

    let mut left = s;
    let mut count = 0;
    while count < 80 && left > 0 {
        left -= 1;
        while left > 0 && !text.is_char_boundary(left) {
            left -= 1;
        }
        count += 1;
    }
    let mut right = e;
    count = 0;
    while count < 80 && right < text.len() {
        right += 1;
        while right < text.len() && !text.is_char_boundary(right) {
            right += 1;
        }
        count += 1;
    }

    text[left..right].split_whitespace().collect::<Vec<_>>().join(" ")
}

fn stem_of(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.ends_with(".markdown") {
        name[..name.len() - ".markdown".len()].to_string()
    } else if lower.ends_with(".md") {
        name[..name.len() - ".md".len()].to_string()
    } else {
        name.to_string()
    }
}

/// 从 frontmatter 的 `title:` 取标题（去掉首尾引号）。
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

#[cfg(test)]
mod tests {
    use super::*;

    fn no_syn() -> HashMap<String, Vec<String>> {
        HashMap::new()
    }

    fn kws(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn title_original_beats_synonym_and_body() {
        let mut syn = HashMap::new();
        syn.insert("缓存".to_string(), vec!["cache".to_string()]);

        // 标题原词命中 10
        let (title_orig, k, _, _) = score_doc("缓存", "wiki/notes", "正文", &kws(&["缓存"]), &syn);
        // 标题同义词命中 6
        let (title_syn, _, _, _) = score_doc("cache-guide", "wiki/notes", "正文", &kws(&["缓存"]), &syn);
        // 路径命中 5
        let (path_hit, _, _, _) = score_doc("其它", "wiki/缓存", "正文", &kws(&["缓存"]), &syn);
        // 正文命中 1
        let (body_hit, _, _, _) = score_doc("其它", "wiki/notes", "这里讲缓存", &kws(&["缓存"]), &syn);

        assert_eq!(k, 1);
        assert!(title_orig > title_syn, "{title_orig} vs {title_syn}");
        assert!(title_syn > path_hit, "{title_syn} vs {path_hit}");
        assert!(path_hit > body_hit, "{path_hit} vs {body_hit}");
    }

    #[test]
    fn two_keywords_beat_one() {
        let syn = no_syn();
        let (both, k, matched, _) =
            score_doc("其它", "wiki/notes", "redis 与 缓存 都在这", &kws(&["redis", "缓存"]), &syn);
        let (one, k1, _, _) = score_doc("其它", "wiki/notes", "只有缓存", &kws(&["redis", "缓存"]), &syn);

        assert_eq!(k, 2);
        assert_eq!(matched.len(), 2);
        assert_eq!(k1, 1);
        assert!(both > one, "{both} vs {one}");
    }

    #[test]
    fn snippet_respects_char_boundary() {
        let body = "前面很多字".repeat(20) + "关键词" + &"后面很多字".repeat(20);
        let snips = build_snippets(&body, &["关键词".to_string()]);
        assert_eq!(snips.len(), 1);
        assert!(snips[0].contains("关键词"));
    }

    #[test]
    fn frontmatter_title_parsed() {
        let c = "---\ntitle: \"我的标题\"\ntags: [a]\n---\n正文";
        assert_eq!(frontmatter_title(c).as_deref(), Some("我的标题"));
        assert_eq!(frontmatter_title("无 frontmatter"), None);
    }

    #[test]
    fn stem_strips_extension() {
        assert_eq!(stem_of("Redis.md"), "Redis");
        assert_eq!(stem_of("notes.markdown"), "notes");
    }
}
