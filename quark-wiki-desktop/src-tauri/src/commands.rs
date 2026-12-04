use crate::config::Config;
use crate::digest;
use crate::fsops;
use crate::llm;
use crate::recall;
use crate::searchmod;
use crate::state::AppState;
use crate::vault::{self, Node};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, State};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub root: String,
    pub backend: String,
    pub cache: String,
    pub vaults: Vec<String>,
    pub remote_files: usize,
    pub manifest_updated: Option<String>,
}

#[tauri::command]
pub fn get_meta(state: State<AppState>) -> Meta {
    let mut remote_files = 0usize;
    let mut updated = None;
    if let Some(mp) = state.cfg.manifest_path() {
        if let Ok(txt) = std::fs::read_to_string(mp) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                if let Some(files) = v.get("files").and_then(|f| f.as_object()) {
                    remote_files = files.len();
                }
                updated = v.get("updated_at").and_then(|x| x.as_str()).map(|s| s.to_string());
            }
        }
    }
    let root = if state.cfg.remote_root_name.trim().is_empty() {
        "本地知识库".to_string()
    } else {
        state.cfg.remote_root_name.clone()
    };
    Meta {
        root,
        backend: state.cfg.backend.clone(),
        cache: state.base.to_string_lossy().to_string(),
        vaults: state.cfg.vaults.clone(),
        remote_files,
        manifest_updated: updated,
    }
}

#[tauri::command]
pub fn get_tree(state: State<AppState>) -> Vec<Node> {
    vault::build_tree(&state.base, &state.cfg.vaults)
}

#[tauri::command]
pub fn read_doc(state: State<AppState>, path: String) -> Result<fsops::DocPayload, String> {
    fsops::read_doc(&state.base, &path)
}

#[tauri::command]
pub fn save_doc(
    state: State<AppState>,
    path: String,
    content: String,
) -> Result<fsops::SaveResult, String> {
    fsops::save_doc(&state.base, &state.internal_dir(), &path, &content)
}

#[tauri::command]
pub fn create_doc(
    state: State<AppState>,
    path: String,
    title: String,
    doc_type: String,
) -> Result<String, String> {
    fsops::create_doc(&state.base, &path, &title, &doc_type)
}

#[tauri::command]
pub fn delete_doc(state: State<AppState>, path: String) -> Result<String, String> {
    fsops::delete_doc(&state.base, &state.internal_dir(), &path)
}

#[tauri::command]
pub fn search(state: State<AppState>, q: String) -> Vec<searchmod::Hit> {
    searchmod::search(&state.base, &q)
}

#[tauri::command]
pub fn recall_docs(state: State<AppState>, q: String) -> Vec<recall::RecallHit> {
    recall::recall(&state.base, &state.cfg.vaults, &q)
}

#[tauri::command]
pub fn read_asset(state: State<AppState>, path: String) -> Result<String, String> {
    fsops::read_asset(&state.base, &path)
}

#[derive(Serialize)]
pub struct SyncResult {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

#[tauri::command]
pub async fn sync(state: State<'_, AppState>, action: String) -> Result<SyncResult, String> {
    let cfg: Config = state.cfg.clone();
    tauri::async_runtime::spawn_blocking(move || do_sync(&cfg, &action))
        .await
        .map_err(|e| e.to_string())?
}

fn do_sync(cfg: &Config, action: &str) -> Result<SyncResult, String> {
    if cfg.kb_script.trim().is_empty() {
        return Err("尚未配置同步（缺少 kb_script）".to_string());
    }
    let kb = std::path::Path::new(&cfg.kb_script);
    if !kb.exists() {
        return Err(format!("kb.py 不存在：{}", cfg.kb_script));
    }
    let python = if cfg.python.trim().is_empty() {
        "python"
    } else {
        cfg.python.trim()
    };
    let act = match action {
        "pull" | "push" | "refresh" | "status" => action,
        _ => "status",
    };
    let mut cmd = std::process::Command::new(python);
    cmd.arg(kb).arg(act);
    if let Some(c) = kb.parent() {
        cmd.current_dir(c);
    }
    let out = cmd.output().map_err(|e| format!("启动同步失败：{e}"))?;
    let mut stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let mut stderr = String::from_utf8_lossy(&out.stderr).to_string();
    truncate_tail(&mut stdout, 8000);
    truncate_tail(&mut stderr, 4000);
    Ok(SyncResult {
        ok: out.status.success(),
        stdout,
        stderr,
    })
}

#[tauri::command]
pub fn get_llm_config() -> llm::LlmConfigView {
    llm::LlmConfigView::from_config(&llm::LlmConfig::load())
}

#[tauri::command]
pub fn save_llm_config(
    base_url: String,
    api_key: String,
    model: String,
    max_tokens: u32,
) -> Result<(), String> {
    let mut cfg = llm::LlmConfig::load();
    if !base_url.trim().is_empty() {
        cfg.base_url = base_url.trim().to_string();
    }
    // 空字符串表示「不修改已存的 key」
    if !api_key.trim().is_empty() {
        cfg.api_key = api_key.trim().to_string();
    }
    if !model.trim().is_empty() {
        cfg.model = model.trim().to_string();
    }
    if max_tokens > 0 {
        cfg.max_tokens = max_tokens;
    }
    cfg.save()
}

/// 用传入的非空覆盖值合成一份临时测试配置；不读写文件。
fn merge_test_config(
    base: &llm::LlmConfig,
    base_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
) -> llm::LlmConfig {
    let mut cfg = base.clone();
    if let Some(v) = base_url {
        if !v.trim().is_empty() {
            cfg.base_url = v.trim().to_string();
        }
    }
    if let Some(v) = api_key {
        if !v.trim().is_empty() {
            cfg.api_key = v.trim().to_string();
        }
    }
    if let Some(v) = model {
        if !v.trim().is_empty() {
            cfg.model = v.trim().to_string();
        }
    }
    cfg
}

#[tauri::command]
pub async fn test_llm_config(
    base_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
) -> Result<String, String> {
    let base = llm::LlmConfig::load();
    let cfg = merge_test_config(&base, base_url, api_key, model);
    if !cfg.ready() {
        return Err("未配置 LLM，请先在「设置」里填写 API Key".to_string());
    }
    let mut test_cfg = cfg;
    test_cfg.max_tokens = 8;
    let collected = Arc::new(Mutex::new(String::new()));
    let sink = collected.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    digest::stream_chat(
        &test_cfg,
        "你是一个简洁的助手，只回复一句话。",
        "你好",
        cancel,
        move |d| {
            if let Ok(mut s) = sink.lock() {
                s.push_str(d);
            }
        },
    )
    .await?;
    let text = collected.lock().map(|s| s.clone()).unwrap_or_default();
    let reply: String = text.chars().take(50).collect();
    Ok(if reply.is_empty() {
        "连接成功".to_string()
    } else {
        reply
    })
}

#[tauri::command]
pub fn digest_estimate(state: State<AppState>, paths: Vec<String>) -> serde_json::Value {
    let ctx = digest::build_context(&state.base, &paths);
    let est = (ctx.chars as f64 / 1.6).round() as usize;
    serde_json::json!({
        "used": ctx.used.len(),
        "chars": ctx.chars,
        "estTokens": est,
    })
}

#[tauri::command]
pub async fn digest_run(
    window: tauri::Window,
    state: State<'_, AppState>,
    query: String,
    paths: Vec<String>,
) -> Result<(), String> {
    // 先把需要的值拷成 owned，避免跨 await 持有 State。
    let cfg = llm::LlmConfig::load();
    let base = state.base.clone();
    let cancel = state.cancel.clone();
    cancel.store(false, Ordering::Relaxed);

    if !cfg.ready() {
        return Err("未配置 LLM，请先在「设置」里填写 API Key".to_string());
    }

    let ctx = digest::build_context(&base, &paths);
    if ctx.used.is_empty() {
        return Err("没有可用的材料，请检查所选文件".to_string());
    }

    let _ = window.emit(
        "digest-start",
        serde_json::json!({ "used": ctx.used.len(), "chars": ctx.chars }),
    );

    let (system, user) = digest::build_prompt(&query, &ctx);
    let collected = Arc::new(Mutex::new(String::new()));
    let sink = collected.clone();
    let win = window.clone();
    let res = digest::stream_chat(&cfg, &system, &user, cancel, move |d| {
        let _ = win.emit("digest-chunk", serde_json::json!({ "delta": d }));
        if let Ok(mut s) = sink.lock() {
            s.push_str(d);
        }
    })
    .await;

    match res {
        Ok(()) => {
            let text = collected.lock().map(|s| s.clone()).unwrap_or_default();
            let _ = window.emit("digest-done", serde_json::json!({ "text": text }));
            Ok(())
        }
        Err(e) => {
            let _ = window.emit("digest-error", serde_json::json!({ "message": e }));
            Err(e)
        }
    }
}

#[tauri::command]
pub fn digest_cancel(state: State<AppState>) {
    state.cancel.store(true, Ordering::Relaxed);
}

#[tauri::command]
pub fn save_digest_doc(
    state: State<AppState>,
    path: String,
    title: String,
    body: String,
    sources: Vec<String>,
    overwrite: bool,
) -> Result<String, String> {
    digest::save_digest(&state.base, &path, &title, &body, &sources, overwrite)
}

fn truncate_tail(s: &mut String, n: usize) {
    if s.len() > n {
        let target = s.len() - n;
        let start = s
            .char_indices()
            .map(|(i, _)| i)
            .find(|&i| i >= target)
            .unwrap_or(s.len());
        *s = s[start..].to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_llm_config_does_not_persist() {
        // 真实配置文件位于用户主目录，测试前备份、测试后还原，避免污染本机配置。
        let path = llm::LlmConfig::path().expect("无法确定用户主目录");
        let backup = std::fs::read_to_string(&path).ok();

        let stored = llm::LlmConfig {
            base_url: "http://old/v1".to_string(),
            api_key: "old".to_string(),
            model: "m".to_string(),
            max_tokens: 8,
        };
        stored.save().unwrap();

        let base = llm::LlmConfig::load();
        let merged = merge_test_config(&base, None, Some("new".to_string()), None);
        assert_eq!(merged.api_key, "new", "传入的 key 应覆盖到测试配置");

        let reloaded = llm::LlmConfig::load();
        assert_eq!(reloaded.api_key, "old", "测试连接不应把覆盖值落盘");

        match backup {
            Some(txt) => std::fs::write(&path, txt).ok(),
            None => std::fs::remove_file(&path).ok(),
        };
    }
}
