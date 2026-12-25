pub mod browser;
mod native;
pub(crate) mod target;
use crate::storage::{Attachment, Source, StorageState};
use native::request as native_request;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use target::target_snapshot;
use tauri::{AppHandle, Emitter, Manager};
pub(crate) mod capture;
#[cfg(target_os = "macos")]
use capture::capture;
pub(crate) mod overlay;
#[cfg(target_os = "macos")]
use overlay::toggle_panel;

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
    selected: Option<WindowTarget>,
    auto_detected: bool,
    capture_mode: CaptureMode,
    #[cfg(any(target_os = "macos", test))]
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
        let status = native_request(json!({"action": "status"}))?;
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
        })
    })
    .await
}

#[tauri::command]
pub async fn platform_request_permission() -> Result<(), String> {
    worker(|| native_request(json!({"action": "permission"})).map(|_| ())).await
}

pub fn setup(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    {
        use tauri_plugin_global_shortcut::{
            Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState,
        };
        let panel_shortcut = Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Space);
        let capture_shortcut =
            Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Digit9);
        app.plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let app = app.clone();
                    let is_capture = shortcut == &capture_shortcut;
                    if !is_capture && shortcut != &panel_shortcut {
                        return;
                    }
                    tauri::async_runtime::spawn_blocking(move || {
                        let result = if is_capture {
                            let target = app
                                .state::<StorageState>()
                                .0
                                .lock()
                                .map_err(|e| e.to_string())
                                .and_then(|store| store.selected_draft());
                            target
                                .and_then(|target| capture(&app, Some(target)))
                                .map(|_| ())
                        } else {
                            toggle_panel(&app)
                        };
                        if let Err(error) = result {
                            let _ = app.emit_to(
                                "main",
                                if is_capture {
                                    "chat-capture-error"
                                } else {
                                    "platform-error"
                                },
                                &error,
                            );
                            if !app.state::<PlatformState>().busy.load(Ordering::Acquire)
                                && let Some(panel) = app.get_webview_window("main")
                            {
                                let _ = panel.show();
                                let _ = panel.set_focus();
                            }
                        }
                    });
                })
                .build(),
        )?;
        let mut errors = Vec::new();
        for (shortcut, label) in [(panel_shortcut, "⌘⇧Espaço"), (capture_shortcut, "⌘⇧9")]
        {
            if let Err(error) = app.global_shortcut().register(shortcut) {
                errors.push(format!("{label}: {error}"));
            }
        }
        if !errors.is_empty() {
            *app.state::<PlatformState>()
                .shortcut_error
                .lock()
                .map_err(|e| e.to_string())? = Some(errors.join("; "));
        }
    }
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
