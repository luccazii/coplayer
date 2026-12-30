// Tauri embeds Common Controls v6 in the app binary, but the library tests
// also load the desktop UI through the MCP protocol.
#[cfg(all(
    test,
    target_os = "windows",
    target_env = "msvc",
    target_arch = "x86_64"
))]
#[link(name = "resource", kind = "dylib")]
unsafe extern "C" {}

mod campaign;
mod commands;
mod game;
pub(crate) mod i18n;
mod knowledge;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod mcp;
mod memory;
mod platform;
mod provider;
mod storage;
mod updater;
use tauri::Manager;

pub fn run() {
    #[cfg(target_os = "windows")]
    if let Some(code) = mcp::bridge_from_args() {
        std::process::exit(code);
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(platform::PlatformState::default())
        .manage(provider::ProviderState::default())
        .manage(knowledge::auth::KnowledgeAuthState::default())
        .manage(updater::UpdaterState::default())
        .setup(|app| {
            let root = app.path().app_local_data_dir()?.join("data-v1");
            app.manage(storage::StorageState(std::sync::Mutex::new(
                storage::Store::open(&root)?,
            )));

            #[cfg(any(target_os = "macos", target_os = "windows"))]
            app.manage(mcp::start(app.handle().clone(), &root.join("mcp")));

            platform::setup(app.handle())?;
            provider::runtime::spawn_auto_start(app.handle().clone());
            updater::spawn_auto_check(app.handle().clone());

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main"
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
            {
                if platform::overlay::close_to_overlay(window.app_handle()) {
                    api.prevent_close();
                } else {
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            mcp::mcp_settings,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            mcp::mcp_preferences,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            mcp::mcp_save_policy,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            mcp::mcp_undo,
            commands::get_app_info,
            commands::app_quit,
            commands::app_get_locale,
            commands::app_set_locale,
            commands::game_catalog,
            commands::game_available_versions,
            commands::knowledge_status,
            commands::knowledge_save_settings,
            commands::knowledge_save_token,
            commands::knowledge_clear_token,
            commands::knowledge_start_login,
            commands::knowledge_cancel_login,
            commands::knowledge_disconnect,
            commands::knowledge_refresh_account,
            commands::knowledge_test_connection,
            commands::campaign_workspace,
            commands::campaign_create,
            commands::campaign_select,
            commands::chat_create,
            commands::chat_fork,
            commands::chat_select,
            commands::chat_save_draft,
            commands::chat_remove_attachment,
            commands::chat_submit_message,
            commands::chat_send,
            commands::chat_analysis_status,
            commands::chat_cancel_analysis,
            commands::chat_message_attachments,
            commands::campaign_resolve_confirmation,
            commands::campaign_resolve_open_question,
            commands::campaign_correct_memory,
            commands::campaign_update_configuration,
            commands::campaign_branch_from_save,
            commands::poe2_campaign_checklist,
            commands::poe2_compare_equipment,
            commands::poe2_analyze_map_hazards,
            commands::poe2_atlas_reachable_nodes,
            commands::poe2_encounter_guide,
            commands::poe2_preview_build_import,
            commands::poe2_save_build_import,
            commands::poe2_get_campaign_builds,
            commands::poe2_simulate_build_change,
            commands::poe2_compare_guide_progress,
            commands::poe2_get_economy_config,
            commands::poe2_set_economy_config,
            commands::poe2_check_chat_economy_prompt,
            commands::poe2_list_economy_leagues,
            commands::poe2_quote_economy,
            commands::poe2_build_trade_filter,
            platform::capture::chat_capture,
            platform::clipboard::clipboard_read_text,
            platform::clipboard::chat_paste_clipboard_image,
            commands::get_attachment_policy,
            platform::platform_status,
            platform::platform_set_capture_shortcut,
            platform::platform_request_permission,
            platform::target::platform_list_windows,
            platform::target::platform_select_window,
            platform::target::platform_set_capture_mode,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            platform::game_capture::platform_set_mcp_capture,
            platform::target::platform_auto_detect_target,
            platform::capture::platform_capture,
            platform::overlay::platform_toggle_panel,
            platform::overlay::platform_open_panel_with_capture,
            platform::overlay::platform_hide_overlay,
            platform::overlay::platform_drag_icon,
            platform::overlay::platform_set_icon_visible,
            platform::capture::platform_remove_capture,
            provider::provider_status,
            provider::chat_provider_status,
            provider::provider_set_active,
            provider::opencode_go_save_key,
            provider::opencode_go_clear_key,
            provider::opencode_go_refresh_models,
            provider::opencode_go_set_model,
            provider::images::provider_images,
            provider::runtime::provider_start,
            provider::auth::provider_login,
            provider::auth::provider_cancel_login,
            provider::images::provider_import_images,
            provider::images::provider_remove_image,
            provider::analysis::provider_analyze,
            provider::analysis::provider_cancel,
            provider::runtime::provider_stop,
            updater::updater_status,
            updater::updater_set_preferences,
            updater::updater_check,
            updater::updater_install,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build Coplayer")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                tauri::async_runtime::block_on(app.state::<provider::ProviderState>().shutdown());
            }

            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                platform::overlay::reopen_overlay(app);
            }
        });
}
