use base64::Engine;
use serde::Serialize;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

#[derive(Serialize)]
pub struct DocPayload {
    pub path: String,
    pub content: String,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Serialize)]
pub struct SaveResult {
    pub mtime: i64,
    pub history: Option<String>,
}

/// 把相对路径安全地拼到 base 下，拒绝穿越、绝对路径。
pub fn safe_join(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.replace('\\', "/");
    let rel = rel.trim_start_matches("./");
    if rel.is_empty() {
        return Ok(base.to_path_buf());
    }
    for comp in Path::new(&rel).components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err("非法路径".to_string());
            }
            _ => {}
        }
    }
    Ok(base.join(&rel))
}

pub fn read_doc(base: &Path, rel: &str) -> Result<DocPayload, String> {
    let abs = safe_join(base, rel)?;
    let meta = std::fs::metadata(&abs).map_err(|e| format!("读取失败：{e}"))?;
    if meta.is_dir() {
        return Err("这是一个目录".to_string());
    }
    let content = std::fs::read_to_string(&abs).map_err(|e| format!("读取失败：{e}"))?;
    Ok(DocPayload {
        path: rel.to_string(),
        content,
        size: meta.len(),
        mtime: mtime_ms(&meta),
    })
}

/// 原子写入：tmp → sync_all → rename；内容变化时把旧版本存进 history。
pub fn save_doc(
    base: &Path,
    internal: &Path,
    rel: &str,
    content: &str,
) -> Result<SaveResult, String> {
    let abs = safe_join(base, rel)?;
    if let Some(parent) = abs.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    }

    let old = if abs.exists() {
        std::fs::read(&abs).ok()
    } else {
        None
    };
    let old_hash = old
        .as_ref()
        .map(|b| blake3::hash(b).to_hex().to_string());

    atomic_write(&abs, content)?;

    let mut history = None;
    if let (Some(bytes), Some(oh)) = (old.as_ref(), old_hash.as_ref()) {
        let new_hash = blake3::hash(content.as_bytes()).to_hex().to_string();
        if &new_hash != oh {
            let hd = history_dir(internal, rel);
            if std::fs::create_dir_all(&hd).is_ok() {
                let hpath = hd.join(format!("{}.md", &oh[..8.min(oh.len())]));
                if std::fs::write(&hpath, bytes).is_ok() {
                    history = Some(hpath.to_string_lossy().to_string());
                }
            }
        }
    }

    let mtime = std::fs::metadata(&abs)
        .map(|m| mtime_ms(&m))
        .unwrap_or(0);
    Ok(SaveResult { mtime, history })
}

pub fn create_doc(base: &Path, rel: &str, title: &str, doc_type: &str) -> Result<String, String> {
    let abs = safe_join(base, rel)?;
    if abs.exists() {
        return Err("文件已存在".to_string());
    }
    if let Some(parent) = abs.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    }
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let name = if title.trim().is_empty() {
        abs.file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "未命名".to_string())
    } else {
        title.trim().to_string()
    };
    let ty = if doc_type.trim().is_empty() {
        "note"
    } else {
        doc_type.trim()
    };
    let fm = format!(
        "---\ntitle: {name}\ncreated: {today}\nupdated: {today}\ntype: {ty}\ntags: []\nsources: []\n---\n\n# {name}\n\n"
    );
    atomic_write(&abs, &fm)?;
    Ok(rel.to_string())
}

/// 软删除：移动到 .quarkwiki/trash/<时间戳>/<原相对路径>，返回回收站路径。
pub fn delete_doc(base: &Path, internal: &Path, rel: &str) -> Result<String, String> {
    let abs = safe_join(base, rel)?;
    if !abs.exists() {
        return Err("文件不存在".to_string());
    }
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string();
    let trash = internal.join("trash").join(&ts).join(&rel);
    if let Some(parent) = trash.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建回收站失败：{e}"))?;
    }
    if std::fs::rename(&abs, &trash).is_err() {
        std::fs::copy(&abs, &trash).map_err(|e| format!("移入回收站失败：{e}"))?;
        std::fs::remove_file(&abs).map_err(|e| format!("删除失败：{e}"))?;
    }
    Ok(trash.to_string_lossy().to_string())
}

pub fn read_asset(base: &Path, rel: &str) -> Result<String, String> {
    let abs = safe_join(base, rel)?;
    let bytes = std::fs::read(&abs).map_err(|e| format!("读取资源失败：{e}"))?;
    let mime = mime_of(&abs);
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{};base64,{}", mime, b64))
}

fn atomic_write(abs: &Path, content: &str) -> Result<(), String> {
    let parent = abs.parent().unwrap_or_else(|| Path::new("."));
    let fname = abs
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "out".to_string());
    let tmp = parent.join(format!(".{}.tmp", fname));
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("写入失败：{e}"))?;
        f.write_all(content.as_bytes())
            .map_err(|e| format!("写入失败：{e}"))?;
        f.sync_all().map_err(|e| format!("落盘失败：{e}"))?;
    }
    std::fs::rename(&tmp, abs).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("替换失败：{e}")
    })
}

fn history_dir(internal: &Path, rel: &str) -> PathBuf {
    let key = rel.replace(['/', '\\'], "__");
    internal.join("history").join(key)
}

fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn mime_of(abs: &Path) -> &'static str {
    match abs
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("webp") => "image/webp",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}
