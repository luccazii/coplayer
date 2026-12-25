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
#[cfg(any(target_os = "macos", test))]
use serde_json::Value;
#[cfg(target_os = "macos")]
use target::refresh_auto_target_locked;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FocusReturnIntent {
    HideOverlay,
    TogglePanel,
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FocusReturnAction {
    Activate { pid: i32, strict: bool },
    HideApp,
}

#[cfg(any(target_os = "macos", test))]
fn resolve_focus_return(state: &TargetState, intent: FocusReturnIntent) -> FocusReturnAction {
    match intent {
        FocusReturnIntent::HideOverlay => {
            if let Some(pid) = state.previous_pid {
                FocusReturnAction::Activate { pid, strict: false }
            } else if let Some(selected) = &state.selected {
                FocusReturnAction::Activate {
                    pid: selected.pid,
                    strict: false,
                }
            } else {
                FocusReturnAction::HideApp
            }
        }
        FocusReturnIntent::TogglePanel => {
            if !state.auto_detected
                && let Some(selected) = &state.selected
            {
                FocusReturnAction::Activate {
                    pid: selected.pid,
                    strict: true,
                }
            } else if let Some(pid) = state.previous_pid {
                FocusReturnAction::Activate { pid, strict: false }
            } else if let Some(selected) = &state.selected {
                FocusReturnAction::Activate {
                    pid: selected.pid,
                    strict: false,
                }
            } else {
                FocusReturnAction::HideApp
            }
        }
    }
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq)]
struct ScreenBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[cfg(any(target_os = "macos", test))]
fn parse_screen_bounds(value: &Value) -> Option<ScreenBounds> {
    let x = value.get("x")?.as_f64()?;
    let y = value.get("y")?.as_f64()?;
    let width = value.get("width")?.as_f64()?;
    let height = value.get("height")?.as_f64()?;
    if !x.is_finite() || !y.is_finite() || !width.is_finite() || !height.is_finite() {
        return None;
    }
    if width < 320.0 || height < 240.0 {
        return None;
    }
    Some(ScreenBounds {
        x,
        y,
        width,
        height,
    })
}

#[cfg(target_os = "macos")]
fn query_screen_bounds(target: Option<&WindowTarget>) -> Option<ScreenBounds> {
    let request = match target {
        Some(target) => json!({"action": "screen", "windowId": target.id, "pid": target.pid}),
        None => json!({"action": "screen"}),
    };
    native_request(request)
        .ok()
        .and_then(|value| parse_screen_bounds(&value))
}

#[cfg(target_os = "macos")]
fn fit_overlay_to_screen(app: &AppHandle, target: Option<&WindowTarget>) {
    let Some(panel) = app.get_webview_window("main") else {
        return;
    };
    let Some(bounds) = query_screen_bounds(target) else {
        return;
    };
    let _ = panel.set_position(tauri::LogicalPosition::new(bounds.x, bounds.y));
    let _ = panel.set_size(tauri::LogicalSize::new(bounds.width, bounds.height));
}

fn hide_panel_surface(
    app: &AppHandle,
    panel: &tauri::WebviewWindow,
    intent: FocusReturnIntent,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let snapshot = target_snapshot(app)?;
        let action = resolve_focus_return(&snapshot, intent);
        panel.hide().map_err(|e| e.to_string())?;
        match action {
            FocusReturnAction::Activate { pid, strict } => {
                if let Err(error) = native_request(json!({"action": "activate", "pid": pid})) {
                    if strict {
                        let _ = panel.show();
                        let _ = panel.set_focus();
                        return Err(error);
                    }
                    if let Ok(mut target) = app.state::<PlatformState>().target.lock()
                        && target.previous_pid == Some(pid)
                    {
                        target.previous_pid = None;
                    }
                    let _ = native_request(json!({"action": "hide"}));
                }
            }
            FocusReturnAction::HideApp => {
                let _ = native_request(json!({"action": "hide"}));
            }
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, intent);
        panel.minimize().map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn hide_overlay(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    let panel = app
        .get_webview_window("main")
        .ok_or("Painel indisponível.")?;
    hide_panel_surface(app, &panel, FocusReturnIntent::HideOverlay)
}

fn toggle_panel(app: &AppHandle) -> Result<(), String> {
    update_panel(app, true)
}

fn update_panel(app: &AppHandle, toggle: bool) -> Result<(), String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    let panel = app
        .get_webview_window("main")
        .ok_or("Painel indisponível.")?;
    if toggle && panel.is_visible().map_err(|e| e.to_string())? {
        hide_panel_surface(app, &panel, FocusReturnIntent::TogglePanel)?;
    } else {
        #[cfg(target_os = "macos")]
        {
            // Capture frontmost application BEFORE activating Coplayer.
            let resolved = refresh_auto_target_locked(app, false).ok().flatten();
            let _ = native_request(json!({"action": "unhide"}));
            fit_overlay_to_screen(app, resolved.as_ref());
        }
        panel.show().map_err(|e| e.to_string())?;
        panel.set_focus().map_err(|e| e.to_string())?;
        emit_platform_updated(app);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn reopen_overlay(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<PlatformState>();
        if let Ok(_guard) = begin(&state) {
            let resolved = refresh_auto_target_locked(&app, false).ok().flatten();
            fit_overlay_to_screen(&app, resolved.as_ref());
            if let Some(panel) = app.get_webview_window("main") {
                let _ = panel.show();
                let _ = panel.set_focus();
            }
            emit_platform_updated(&app);
        } else if let Some(panel) = app.get_webview_window("main") {
            let _ = panel.show();
            let _ = panel.set_focus();
        }
    });
}

#[tauri::command]
pub async fn platform_toggle_panel(app: AppHandle) -> Result<(), String> {
    worker(move || toggle_panel(&app)).await
}

#[tauri::command]
pub async fn platform_hide_overlay(app: AppHandle) -> Result<(), String> {
    worker(move || hide_overlay(&app)).await
}

#[tauri::command]
pub async fn platform_open_panel(app: AppHandle) -> Result<(), String> {
    worker(move || update_panel(&app, false)).await
}

#[tauri::command]
pub fn platform_drag_icon(app: AppHandle) -> Result<(), String> {
    app.get_webview_window("coplayer-icon")
        .ok_or("Ícone indisponível.")?
        .start_dragging()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn platform_set_icon_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    let icon = app
        .get_webview_window("coplayer-icon")
        .ok_or("Ícone disponível apenas no macOS.")?;
    if visible { icon.show() } else { icon.hide() }.map_err(|e| e.to_string())?;
    if let Some(panel) = app.get_webview_window("main") {
        panel
            .set_always_on_top(visible)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Returns true when the main-window close button must hide the panel instead
/// of destroying it. The caller must prevent the default close in that case.
pub fn close_to_overlay(app: &AppHandle) -> bool {
    let visible = app
        .get_webview_window("coplayer-icon")
        .is_some_and(|window| window.is_visible().unwrap_or(false));
    if !visible {
        return false;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = toggle_panel(&app) {
            let _ = app.emit_to("main", "platform-error", error);
        }
    });
    true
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
        let _ = native_request(json!({"action": "observe"}));
        let bounds = query_screen_bounds(None).unwrap_or(ScreenBounds {
            x: 60.0,
            y: 60.0,
            width: 1280.0,
            height: 800.0,
        });
        let panel = tauri::WebviewWindowBuilder::new(
            app,
            "main",
            tauri::WebviewUrl::App("index.html".into()),
        )
        .title("Coplayer")
        .position(bounds.x, bounds.y)
        .inner_size(bounds.width, bounds.height)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .visible(true)
        .focused(true)
        .build()?;
        let icon = tauri::WebviewWindowBuilder::new(
            app,
            "coplayer-icon",
            tauri::WebviewUrl::App("index.html?surface=icon".into()),
        )
        .title("Coplayer · Ícone")
        .inner_size(48.0, 48.0)
        .position(24.0, 140.0)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .accept_first_mouse(true)
        .focusable(false)
        .focused(false)
        .visible(true)
        .build()?;
        native::configure_icon(&icon, &panel)?;
        let initial_app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let state = initial_app.state::<PlatformState>();
            if let Ok(_guard) = begin(&state)
                && let Ok(Some(target)) = refresh_auto_target_locked(&initial_app, false)
            {
                fit_overlay_to_screen(&initial_app, Some(&target));
                emit_platform_updated(&initial_app);
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
            .title("Coplayer")
            .inner_size(1180.0, 760.0)
            .min_inner_size(480.0, 560.0)
            .visible(true)
            .build()?;
    }
    Ok(())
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
    #[test]
    fn parse_screen_bounds_accepts_valid_and_multi_monitor_coordinates() {
        let primary = parse_screen_bounds(&json!({
            "x": 0.0,
            "y": 37.0,
            "width": 1512.0,
            "height": 945.0
        }))
        .unwrap();
        assert_eq!(
            primary,
            ScreenBounds {
                x: 0.0,
                y: 37.0,
                width: 1512.0,
                height: 945.0
            }
        );

        let left_monitor = parse_screen_bounds(&json!({
            "x": -1920.0,
            "y": 25.0,
            "width": 1920.0,
            "height": 1055.0
        }))
        .unwrap();
        assert_eq!(left_monitor.x, -1920.0);
        assert_eq!(left_monitor.width, 1920.0);
    }

    #[test]
    fn parse_screen_bounds_rejects_too_small_or_missing_values() {
        assert!(
            parse_screen_bounds(&json!({"x": 0.0, "y": 0.0, "width": 200.0, "height": 400.0}))
                .is_none()
        );
        assert!(
            parse_screen_bounds(&json!({"x": 0.0, "y": 0.0, "width": 800.0, "height": 120.0}))
                .is_none()
        );
        assert!(parse_screen_bounds(&json!({"x": 0.0, "y": 0.0})).is_none());
    }

    #[test]
    fn resolve_focus_return_uses_previous_pid_for_overlay_hide_and_preserves_manual_toggle() {
        let win = sample_window(10, 42, "Victoria 3", "Victoria 3", 1920.0, 1080.0);

        let auto_with_prev = TargetState {
            selected: Some(win.clone()),
            auto_detected: true,
            previous_pid: Some(99),
            ..TargetState::default()
        };
        assert_eq!(
            resolve_focus_return(&auto_with_prev, FocusReturnIntent::HideOverlay),
            FocusReturnAction::Activate {
                pid: 99,
                strict: false
            }
        );
        assert_eq!(
            resolve_focus_return(&auto_with_prev, FocusReturnIntent::TogglePanel),
            FocusReturnAction::Activate {
                pid: 99,
                strict: false
            }
        );

        let manual = TargetState {
            selected: Some(win),
            auto_detected: false,
            previous_pid: Some(99),
            ..TargetState::default()
        };
        assert_eq!(
            resolve_focus_return(&manual, FocusReturnIntent::HideOverlay),
            FocusReturnAction::Activate {
                pid: 99,
                strict: false
            }
        );
        assert_eq!(
            resolve_focus_return(&manual, FocusReturnIntent::TogglePanel),
            FocusReturnAction::Activate {
                pid: 42,
                strict: true
            }
        );

        assert_eq!(
            resolve_focus_return(&TargetState::default(), FocusReturnIntent::HideOverlay),
            FocusReturnAction::HideApp
        );
    }
}
