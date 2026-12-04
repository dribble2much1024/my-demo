use serde::Serialize;
use std::path::Path;

/// 目录树节点，字段与前端约定一致：{ type, name, path, children?, size? }
#[derive(Serialize, Clone)]
pub struct Node {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<Node>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// 构建整棵树：每个库是一级节点，内容是它的子节点。
pub fn build_tree(base: &Path, vaults: &[String]) -> Vec<Node> {
    let mut out = Vec::new();
    for v in vaults {
        let vp = base.join(v);
        if vp.is_dir() {
            out.push(Node {
                kind: "dir",
                name: v.clone(),
                path: v.clone(),
                children: Some(walk(&vp, v)),
                size: None,
            });
        }
    }
    out
}

fn walk(dir: &Path, rel: &str) -> Vec<Node> {
    let mut dirs: Vec<Node> = Vec::new();
    let mut files: Vec<Node> = Vec::new();

    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return Vec::new(),
    };

    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let child_rel = format!("{}/{}", rel, name);
        if path.is_dir() {
            dirs.push(Node {
                kind: "dir",
                name: name.clone(),
                path: child_rel.clone(),
                children: Some(walk(&path, &child_rel)),
                size: None,
            });
        } else if is_markdown(&name) {
            if is_hidden(&child_rel) {
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            files.push(Node {
                kind: "file",
                name,
                path: child_rel,
                children: None,
                size: Some(size),
            });
        }
    }

    dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    dirs.extend(files);
    dirs
}

pub fn is_markdown(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

/// 各子库根下不展示的管理文件。只匹配库根第一层，子目录里的同名文件不受影响。
pub const HIDDEN_ROOT_FILES: [&str; 3] = ["index.md", "log.md", "SCHEMA.md"];

/// 判断是否应隐藏。rel 为文件相对库根的路径。
pub fn is_hidden(rel: &str) -> bool {
    // 仅「库名/文件名」两层命中：斜杠数恰好为 1
    if rel.matches('/').count() != 1 {
        return false;
    }
    let file = match rel.rsplit_once('/') {
        Some((_, f)) => f,
        None => return false,
    };
    HIDDEN_ROOT_FILES
        .iter()
        .any(|h| h.eq_ignore_ascii_case(file))
}

#[cfg(test)]
mod tests {
    use super::is_hidden;

    #[test]
    fn hides_root_index() {
        assert!(is_hidden("wiki-tech/index.md"));
    }

    #[test]
    fn keeps_nested_index() {
        assert!(!is_hidden("wiki-tech/notes/index.md"));
    }

    #[test]
    fn case_insensitive_schema() {
        assert!(is_hidden("wiki-tech/SCHEMA.md"));
    }

    #[test]
    fn hides_other_vault_index() {
        assert!(is_hidden("wiki/index.md"));
    }
}
