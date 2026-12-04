use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// LLM 配置。放在用户主目录下，避免被 kb.py 推送到网盘。
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct LlmConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub max_tokens: u32,
}

impl Default for LlmConfig {
    fn default() -> Self {
        LlmConfig {
            base_url: "https://api.deepseek.com/v1".to_string(),
            api_key: String::new(),
            model: "deepseek-chat".to_string(),
            max_tokens: 8000,
        }
    }
}

impl LlmConfig {
    /// 配置文件固定放在 ~/.quarkwiki/llm.json。
    pub fn path() -> Option<PathBuf> {
        dirs::home_dir().map(|h| h.join(".quarkwiki").join("llm.json"))
    }

    /// 文件不存在或解析失败时返回带缺省值的配置。
    pub fn load() -> LlmConfig {
        if let Some(p) = Self::path() {
            if let Ok(txt) = std::fs::read_to_string(p) {
                if let Ok(mut cfg) = serde_json::from_str::<LlmConfig>(&txt) {
                    if cfg.base_url.trim().is_empty() {
                        cfg.base_url = "https://api.deepseek.com/v1".to_string();
                    }
                    if cfg.model.trim().is_empty() {
                        cfg.model = "deepseek-chat".to_string();
                    }
                    if cfg.max_tokens == 0 {
                        cfg.max_tokens = 8000;
                    }
                    return cfg;
                }
            }
        }
        LlmConfig::default()
    }

    /// 创建父目录后写入。权限等失败原样返回错误。
    pub fn save(&self) -> Result<(), String> {
        let p = Self::path().ok_or_else(|| "无法确定用户主目录".to_string())?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
        }
        let txt = serde_json::to_string_pretty(self).map_err(|e| format!("序列化失败：{e}"))?;
        std::fs::write(&p, txt).map_err(|e| format!("写入失败：{e}"))
    }

    /// 三项齐全才算可用的配置。
    pub fn ready(&self) -> bool {
        !self.base_url.trim().is_empty()
            && !self.api_key.trim().is_empty()
            && !self.model.trim().is_empty()
    }
}

/// 提供给前端的视图：不回传完整 key。
#[derive(Serialize)]
pub struct LlmConfigView {
    pub base_url: String,
    pub model: String,
    pub max_tokens: u32,
    pub has_key: bool,
    pub key_tail: String,
}

impl LlmConfigView {
    pub fn from_config(cfg: &LlmConfig) -> Self {
        LlmConfigView {
            base_url: cfg.base_url.clone(),
            model: cfg.model.clone(),
            max_tokens: cfg.max_tokens,
            has_key: !cfg.api_key.trim().is_empty(),
            key_tail: key_tail(&cfg.api_key),
        }
    }
}

/// 仅末 4 位，如 "…a1b2"；无 key 时为空。
fn key_tail(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let take = chars.len().min(4);
    let tail: String = chars[chars.len() - take..].iter().collect();
    format!("…{tail}")
}
