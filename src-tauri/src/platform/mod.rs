pub(crate) mod browser;
pub(crate) mod capture;
pub(crate) mod clipboard;
pub(crate) mod game_capture;
#[cfg(target_os = "linux")]
mod linux;
mod native;
pub(crate) mod overlay;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod shortcuts;
pub(crate) mod target;
#[cfg(target_os = "windows")]
mod windows;

use crate::storage::{Attachment, Source, StorageState};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use target::target_snapshot;
use tauri::{AppHandle, Emitter, Manager};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use tauri_plugin_global_shortcut::Shortcut;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WindowTarget {
    pub id: u32,
    pub pid: i32,
    pub title: String,
    pub app_name: String,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CaptureMode {
    #[default]
    Window,
    Display,
}

#[derive(Clone, Debug, Default)]
struct TargetState {
    grant: Option<game_capture::Grant>,
    campaign_generation: u64,
    selected: Option<WindowTarget>,
    auto_detected: bool,
    capture_mode: CaptureMode,
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    previous_pid: Option<i32>,
    #[cfg(target_os = "linux")]
    previous_window: Option<WindowTarget>,
}

pub type CaptureArtifact = Attachment;

#[derive(Default)]
pub struct PlatformState {
    target: Mutex<TargetState>,
    busy: AtomicBool,
    #[cfg(target_os = "linux")]
    overlay_enabled: AtomicBool,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    capture_shortcut: Mutex<Option<Shortcut>>,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    capture_shortcut_custom: AtomicBool,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    panel_shortcut_error: Mutex<Option<String>>,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    capture_shortcut_error: Mutex<Option<String>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformStatus {
    supported: bool,
    permission_granted: bool,
    selected: Option<WindowTarget>,
    auto_detected: bool,
    capture_mode: CaptureMode,
    mcp_capture: bool,
    captures: Vec<CaptureArtifact>,
    busy: bool,
    icon_visible: bool,
    shortcut_error: Option<String>,
    panel_shortcut: &'static str,
    capture_shortcut: String,
    capture_shortcut_custom: bool,
}

struct OperationGuard<'a>(&'a AtomicBool);

impl Drop for OperationGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn begin(state: &PlatformState) -> Result<OperationGuard<'_>, String> {
    state
        .busy
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| {
            crate::i18n::pick(
                "Wait for the current capture or focus operation to finish.",
                "Aguarde a operação de captura ou foco em andamento.",
            )
            .to_string()
        })?;
    Ok(OperationGuard(&state.busy))
}

async fn worker<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|e| e.to_string())?
}

fn emit_platform_updated(app: &AppHandle) {
    let _ = app.emit_to("main", "platform-updated", ());
}

#[tauri::command]
pub async fn platform_status(app: AppHandle) -> Result<PlatformStatus, String> {
    worker(move || {
        let status = native::request(json!({"action": "status"}))?;
        let state = app.state::<PlatformState>();
        let snapshot = target_snapshot(&app)?;
        let (capture_shortcut, capture_shortcut_custom) = capture_shortcut_info(&app)?;

        Ok(PlatformStatus {
            supported: status["supported"].as_bool().unwrap_or(false),
            permission_granted: status["permissionGranted"].as_bool().unwrap_or(false),
            mcp_capture: snapshot.grant.is_some(),
            selected: snapshot.selected,
            auto_detected: snapshot.auto_detected,
            capture_mode: snapshot.capture_mode,
            captures: app
                .state::<StorageState>()
                .0
                .lock()
                .map_err(|e| e.to_string())?
                .list(Source::Capture)?,
            busy: state.busy.load(Ordering::Acquire),
            icon_visible: app
                .get_webview_window("coplayer-icon")
                .is_some_and(|window| window.is_visible().unwrap_or(false)),
            shortcut_error: shortcut_error(&state)?,
            panel_shortcut: panel_shortcut_label(),
            capture_shortcut,
            capture_shortcut_custom,
        })
    })
    .await
}

fn panel_shortcut_label() -> &'static str {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        shortcuts::panel_shortcut_label()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        crate::i18n::pick("Ctrl+Shift+Space", "Ctrl+Shift+Espaço")
    }
}

fn capture_shortcut_info(app: &AppHandle) -> Result<(String, bool), String> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        shortcuts::capture_shortcut_info(app)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = app;

        Ok(("Ctrl+Shift+9".to_string(), false))
    }
}

fn shortcut_error(state: &PlatformState) -> Result<Option<String>, String> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        let mut errors = Vec::new();
        if let Some(error) = state
            .panel_shortcut_error
            .lock()
            .map_err(|e| e.to_string())?
            .as_ref()
        {
            errors.push(error.clone());
        }
        if let Some(error) = state
            .capture_shortcut_error
            .lock()
            .map_err(|e| e.to_string())?
            .as_ref()
        {
            errors.push(error.clone());
        }

        Ok((!errors.is_empty()).then(|| errors.join("; ")))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = state;

        Ok(None)
    }
}

#[tauri::command]
pub async fn platform_set_capture_shortcut(
    app: AppHandle,
    shortcut: Option<String>,
) -> Result<String, String> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        worker(move || shortcuts::set_capture_shortcut(&app, shortcut)).await
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (app, shortcut);

        Err(crate::i18n::pick(
            "Global shortcuts are not yet available on this system.",
            "Atalhos globais ainda não estão disponíveis neste sistema.",
        )
        .into())
    }
}

#[tauri::command]
pub async fn platform_request_permission() -> Result<(), String> {
    worker(|| native::request(json!({"action": "permission"})).map(|_| ())).await
}

pub fn setup(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    shortcuts::register(app)?;

    // The main webview can query its presentation before the floating icon exists.
    #[cfg(target_os = "linux")]
    app.state::<PlatformState>()
        .overlay_enabled
        .store(linux::overlay_session_available(), Ordering::Release);

    overlay::create_windows(app)?;

    #[cfg(target_os = "linux")]
    if has_native_overlay(app)
        && let Err(error) = shortcuts::register(app)
    {
        let message = error.to_string();
        let state = app.state::<PlatformState>();
        *state
            .panel_shortcut_error
            .lock()
            .map_err(|error| error.to_string())? = Some(message);
    }

    Ok(())
}

pub(crate) fn has_native_overlay(app: &AppHandle) -> bool {
    #[cfg(target_os = "linux")]
    {
        app.state::<PlatformState>()
            .overlay_enabled
            .load(Ordering::Acquire)
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;

        cfg!(any(target_os = "macos", target_os = "windows"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_and_focus_operations_are_exclusive_and_release_on_error() {
        let state = PlatformState::default();
        let first = begin(&state).unwrap();
        assert!(begin(&state).is_err());
        drop(first);
        assert!(begin(&state).is_ok());
    }

    pub(super) fn sample_window(
        id: u32,
        pid: i32,
        app_name: &str,
        title: &str,
        w: f64,
        h: f64,
    ) -> WindowTarget {
        WindowTarget {
            id,
            pid,
            title: title.to_string(),
            app_name: app_name.to_string(),
            width: w,
            height: h,
        }
    }
}
