mod commands;
mod config;
mod digest;
pub mod fsops;
mod llm;
pub mod recall;
pub mod searchmod;
mod state;
pub mod vault;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(state::AppState::new())
        .invoke_handler(tauri::generate_handler![
            commands::get_meta,
            commands::get_tree,
            commands::read_doc,
            commands::save_doc,
            commands::create_doc,
            commands::delete_doc,
            commands::search,
            commands::recall_docs,
            commands::read_asset,
            commands::sync,
            commands::get_llm_config,
            commands::save_llm_config,
            commands::test_llm_config,
            commands::digest_estimate,
            commands::digest_run,
            commands::digest_cancel,
            commands::save_digest_doc,
        ])
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
