pub(crate) mod browser;
pub(crate) mod capture;
pub(crate) mod clipboard;
mod native;
pub(crate) mod overlay;
#[cfg(any(target_os = "macos", target_os = "windows"))]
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
    campaign_generation: u64,
    selected: Option<WindowTarget>,
    auto_detected: bool,
    capture_mode: CaptureMode,
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    previous_pid: Option<i32>,
}

pub type CaptureArtifact = Attachment;

#[derive(Default)]
pub struct PlatformState {
    target: Mutex<TargetState>,
    busy: AtomicBool,
    shortcut_error: Mutex<Option<String>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformStatus {
    supported: bool,
    permission_granted: bool,
    selected: Option<WindowTarget>,
    auto_detected: bool,
    capture_mode: CaptureMode,
    captures: Vec<CaptureArtifact>,
    busy: bool,
    icon_visible: bool,
    shortcut_error: Option<String>,
    panel_shortcut: &'static str,
    capture_shortcut: &'static str,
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
        .map_err(|_| "Aguarde a operação de captura ou foco em andamento.".to_string())?;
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

        Ok(PlatformStatus {
            supported: status["supported"].as_bool().unwrap_or(false),
            permission_granted: status["permissionGranted"].as_bool().unwrap_or(false),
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
            shortcut_error: state
                .shortcut_error
                .lock()
                .map_err(|e| e.to_string())?
                .clone(),
            panel_shortcut: panel_shortcut_label(),
            capture_shortcut: capture_shortcut_label(),
        })
    })
    .await
}

fn panel_shortcut_label() -> &'static str {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        shortcuts::PANEL_SHORTCUT_LABEL
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "Ctrl+Shift+Espaço"
    }
}

fn capture_shortcut_label() -> &'static str {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        shortcuts::CAPTURE_SHORTCUT_LABEL
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "Ctrl+Shift+9"
    }
}

#[tauri::command]
pub async fn platform_request_permission() -> Result<(), String> {
    worker(|| native::request(json!({"action": "permission"})).map(|_| ())).await
}

pub fn setup(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    shortcuts::register(app)?;
    overlay::create_windows(app)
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
