use crate::config::Config;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// 全局应用状态：解析好的配置与数据根目录。
pub struct AppState {
    pub cfg: Config,
    pub base: PathBuf,
    /// 提炼生成的取消标记，每次 digest_run 开头重置。
    pub cancel: Arc<AtomicBool>,
}

impl AppState {
    pub fn new() -> Self {
        let cfg = Config::load();
        let base = PathBuf::from(&cfg.data_dir);
        // 首次启动时确保数据目录存在
        let _ = std::fs::create_dir_all(&base);
        AppState {
            cfg,
            base,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// 派生目录（回收站 / 历史），都放在 data_dir/.quarkwiki 下，不会被 kb.py 推送到网盘。
    pub fn internal_dir(&self) -> PathBuf {
        self.base.join(".quarkwiki")
    }
}
