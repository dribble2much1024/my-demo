use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 应用配置。字段尽量兼容现有 quark-wiki 的 config.json，便于直接复用同一份数据。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub data_dir: String,
    #[serde(default)]
    pub vaults: Vec<String>,
    #[serde(default)]
    pub backend: String,
    // 同步相关（复用现有 kb.py，M5）
    #[serde(default)]
    pub kb_script: String,
    #[serde(default)]
    pub python: String,
    #[serde(default)]
    pub node: String,
    #[serde(default)]
    pub cli: String,
    #[serde(default)]
    pub remote_root_fid: String,
    #[serde(default)]
    pub remote_root_name: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub session_input: String,
    #[serde(default)]
    pub manifest: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            data_dir: String::new(),
            vaults: Vec::new(),
            backend: String::new(),
            kb_script: String::new(),
            python: String::new(),
            node: String::new(),
            cli: String::new(),
            remote_root_fid: String::new(),
            remote_root_name: String::new(),
            session_id: String::new(),
            session_input: String::new(),
            manifest: String::new(),
        }
    }
}

impl Config {
    pub fn load() -> Config {
        let mut cfg = match Self::config_path().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(txt) => serde_json::from_str::<Config>(&txt).unwrap_or_default(),
            None => Config::default(),
        };

        if let Ok(d) = std::env::var("QUARKWIKI_DATA_DIR") {
            if !d.trim().is_empty() {
                cfg.data_dir = d;
            }
        }
        if cfg.data_dir.trim().is_empty() {
            cfg.data_dir = default_data_dir();
        }
        if cfg.backend.trim().is_empty() {
            cfg.backend = "local".to_string();
        }
        if cfg.vaults.is_empty() {
            cfg.vaults = detect_vaults(Path::new(&cfg.data_dir));
        }
        cfg
    }

    /// 配置文件查找顺序：环境变量 → 当前目录（dev）→ exe 目录 → 用户配置目录。
    fn config_path() -> Option<PathBuf> {
        if let Ok(p) = std::env::var("QUARKWIKI_CONFIG") {
            if !p.trim().is_empty() {
                return Some(PathBuf::from(p));
            }
        }
        let mut cands: Vec<PathBuf> = Vec::new();
        if let Ok(cwd) = std::env::current_dir() {
            cands.push(cwd.join("config.json"));
            cands.push(cwd.join("src-tauri").join("config.json"));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                cands.push(dir.join("config.json"));
            }
        }
        if let Some(cd) = dirs::config_dir() {
            cands.push(cd.join("QuarkWiki").join("config.json"));
        }
        if let Some(hd) = dirs::home_dir() {
            cands.push(hd.join(".quarkwiki").join("config.json"));
        }
        cands.into_iter().find(|p| p.exists())
    }

    /// manifest.json 的绝对路径（用于统计远端文件数）。
    pub fn manifest_path(&self) -> Option<PathBuf> {
        if !self.manifest.trim().is_empty() {
            return Some(PathBuf::from(&self.manifest));
        }
        if !self.kb_script.trim().is_empty() {
            if let Some(dir) = Path::new(&self.kb_script).parent() {
                return Some(dir.join("manifest.json"));
            }
        }
        None
    }
}

fn default_data_dir() -> String {
    dirs::home_dir()
        .map(|h| h.join("QuarkWiki"))
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "QuarkWiki".to_string())
}

/// 扫描 data_dir 下的一级目录作为库，跳过点目录。
fn detect_vaults(base: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(base) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if e.path().is_dir() {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}
