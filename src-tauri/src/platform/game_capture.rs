#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::{PlatformState, begin, emit_platform_updated, native, target::target_snapshot, worker};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::storage::{self, CaptureRead, PendingAttachment, StorageState};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use serde_json::{Value, json};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tauri::{AppHandle, Emitter, Manager};

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
use super::{CaptureMode, TargetState};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Grant {
    campaign: String,
    window_id: u32,
    pid: i32,
    nonce: String,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn disabled_message() -> &'static str {
    crate::i18n::pick(
        "Capture unavailable. Select the game window and allow capture in Local MCP.",
        "Captura indisponível. Selecione a janela do jogo e autorize a captura em MCP local.",
    )
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
fn authorized<'a>(target: &'a TargetState, campaign: &str) -> Option<&'a Grant> {
    let grant = target.grant.as_ref()?;
    let window = target.selected.as_ref()?;

    (target.capture_mode == CaptureMode::Window
        && grant.campaign == campaign
        && grant.window_id == window.id
        && grant.pid == window.pid)
        .then_some(grant)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn enabled(app: &AppHandle, campaign: &str) -> bool {
    target_snapshot(app).is_ok_and(|target| authorized(&target, campaign).is_some())
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[tauri::command]
pub fn platform_set_mcp_capture(
    app: AppHandle,
    window_id: Option<u32>,
    pid: Option<i32>,
    enabled: bool,
) -> Result<(), String> {
    let state = app.state::<PlatformState>();
    if enabled {
        let storage = app.state::<StorageState>();
        let store = storage.0.lock().map_err(|e| e.to_string())?;
        let campaign = store.selected_draft()?.campaign_id;
        if store
            .active_game()?
            .is_some_and(|game| game.view.game_id == Some("poe2"))
        {
            return Err(crate::i18n::pick(
                "In Path of Exile 2, use one manual capture at a time via the Coplayer shortcut.",
                "No Path of Exile 2, use uma captura manual por vez pelo atalho do Coplayer.",
            )
            .into());
        }

        let mut target = state.target.lock().map_err(|e| e.to_string())?;
        let window = target.selected.as_ref().ok_or_else(disabled_message)?;
        if target.capture_mode != CaptureMode::Window
            || window_id != Some(window.id)
            || pid != Some(window.pid)
        {
            return Err(disabled_message().into());
        }

        target.grant = Some(Grant {
            campaign,
            window_id: window.id,
            pid: window.pid,
            nonce: storage::identifier(),
        });
    } else {
        state.target.lock().map_err(|e| e.to_string())?.grant = None;
    }

    emit_platform_updated(&app);

    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) async fn capture(
    app: AppHandle,
    campaign: String,
) -> Result<(Value, CaptureRead), String> {
    let grant = authorized(&target_snapshot(&app)?, &campaign)
        .ok_or_else(disabled_message)?
        .clone();

    worker(move || capture_window(&app, &campaign, &grant)).await
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn capture_window(
    app: &AppHandle,
    campaign: &str,
    grant: &Grant,
) -> Result<(Value, CaptureRead), String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    let storage = app.state::<StorageState>();
    let active = storage
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .selected_draft()?;
    if active.campaign_id != campaign {
        return Err(disabled_message().into());
    }

    let directory = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("data-v1/staging");
    storage::private_directory(&directory)?;
    let path = directory.join(format!("{}.png", storage::identifier()));
    if authorized(&target_snapshot(app)?, campaign) != Some(grant) {
        return Err(disabled_message().into());
    }

    // Isolate the application surface at the source. Showing a hidden panel would take focus.
    let _ = app.emit("mcp-capturing", true);
    let result = native::request(json!({
        "action":"capture","mode":"window","windowOnly":true,
        "windowId":grant.window_id,"pid":grant.pid,"path":path,
        "maxDimension":storage::MAX_DIMENSION,"maxBytes":storage::MAX_IMAGE_BYTES
    }))
    .and_then(|_| storage::read_image(&path));
    let _ = std::fs::remove_file(&path);
    let _ = app.emit("mcp-capturing", false);
    let data = result?;

    let mut store = storage.0.lock().map_err(|e| e.to_string())?;
    let target = state.target.lock().map_err(|e| e.to_string())?;
    if authorized(&target, campaign) != Some(grant) {
        return Err(disabled_message().into());
    }

    let image = store.add_mcp_capture(
        campaign,
        PendingAttachment {
            name: crate::i18n::pick("MCP capture", "Captura MCP").into(),
            data,
        },
    )?;
    let (mut content, read) = store.shared_capture(campaign, &image.id)?;
    let details = json!({"captureId":image.id,"source":"game_window","createdAtMs":image.created_at_ms,"reused":false});
    content[0]["text"] = json!(format!(
        "{} {}",
        details,
        content[0]["text"].as_str().unwrap_or_default()
    ));

    Ok((content, read))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn expire(app: &AppHandle, campaign: &str) {
    let state = app.state::<PlatformState>();
    if let Ok(mut target) = state.target.lock()
        && target
            .grant
            .as_ref()
            .is_some_and(|grant| grant.campaign == campaign)
    {
        target.grant = None;
        drop(target);
        emit_platform_updated(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::WindowTarget;

    #[test]
    fn grant_requires_same_campaign_window_and_process() {
        let mut target = TargetState {
            selected: Some(WindowTarget {
                id: 1,
                pid: 2,
                title: "Game".into(),
                app_name: "Fixture".into(),
                width: 800.,
                height: 600.,
            }),
            ..Default::default()
        };
        assert!(authorized(&target, "a").is_none());

        target.grant = Some(Grant {
            campaign: "a".into(),
            window_id: 1,
            pid: 2,
            nonce: "first".into(),
        });
        assert!(authorized(&target, "a").is_some());
        assert!(authorized(&target, "b").is_none());

        target.capture_mode = CaptureMode::Display;
        assert!(authorized(&target, "a").is_none());

        target.capture_mode = CaptureMode::Window;
        target.selected.as_mut().unwrap().pid = 3;
        assert!(authorized(&target, "a").is_none());

        target.selected = None;
        assert!(authorized(&target, "a").is_none());
    }
}
