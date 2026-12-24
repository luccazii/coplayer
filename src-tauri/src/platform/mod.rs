pub mod browser;

use crate::campaign::DraftTarget;
use crate::storage::{self, Attachment, PendingAttachment, Source, StorageState};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowTarget {
    pub id: u32,
    pub pid: i32,
    pub title: String,
    pub app_name: String,
    pub width: f64,
    pub height: f64,
}

pub type CaptureArtifact = Attachment;

#[derive(Default)]
pub struct PlatformState {
    selected: Mutex<Option<WindowTarget>>,
    busy: AtomicBool,
    shortcut_error: Mutex<Option<String>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformStatus {
    supported: bool,
    permission_granted: bool,
    selected: Option<WindowTarget>,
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

#[cfg(target_os = "macos")]
fn native(request: Value) -> Result<Value, String> {
    use std::ffi::{CStr, CString, c_char};
    unsafe extern "C" {
        fn coplayer_platform_request(input: *const c_char) -> *mut c_char;
        fn coplayer_platform_free(value: *mut c_char);
    }
    let input = CString::new(request.to_string()).map_err(|e| e.to_string())?;
    // The bridge returns an owned, NUL-terminated UTF-8 JSON allocation.
    let output = unsafe { coplayer_platform_request(input.as_ptr()) };
    if output.is_null() {
        return Err("O bridge nativo não retornou resultado.".into());
    }
    let encoded = unsafe { CStr::from_ptr(output) }
        .to_string_lossy()
        .into_owned();
    unsafe { coplayer_platform_free(output) };
    let value: Value = serde_json::from_str(&encoded).map_err(|e| e.to_string())?;
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        return Err(error.to_owned());
    }
    Ok(value)
}

#[cfg(not(target_os = "macos"))]
fn native(request: Value) -> Result<Value, String> {
    if request["action"] == "status" {
        Ok(json!({"supported": false, "permissionGranted": false}))
    } else {
        Err("A prova de plataforma 0.3 está disponível somente no macOS.".into())
    }
}

async fn worker<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|e| e.to_string())?
}

fn targets() -> Result<Vec<WindowTarget>, String> {
    serde_json::from_value(native(json!({"action": "windows"}))?["windows"].clone())
        .map_err(|e| e.to_string())
}

fn selection(app: &AppHandle) -> Result<WindowTarget, String> {
    app.state::<PlatformState>()
        .selected
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or_else(|| "Selecione uma janela antes de capturar ou devolver o foco.".into())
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
    native(request)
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

fn hide_panel_surface(app: &AppHandle, panel: &tauri::WebviewWindow) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(target) = selection(app) {
            panel.hide().map_err(|e| e.to_string())?;
            if let Err(error) = native(json!({"action": "activate", "pid": target.pid})) {
                let _ = panel.show();
                let _ = panel.set_focus();
                return Err(error);
            }
        } else {
            panel.hide().map_err(|e| e.to_string())?;
            let _ = native(json!({"action": "hide"}));
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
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
    hide_panel_surface(app, &panel)
}

fn toggle_panel(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    let panel = app
        .get_webview_window("main")
        .ok_or("Painel indisponível.")?;
    if panel.is_visible().map_err(|e| e.to_string())? {
        hide_panel_surface(app, &panel)?;
    } else {
        #[cfg(target_os = "macos")]
        {
            let _ = native(json!({"action": "unhide"}));
            fit_overlay_to_screen(app, selection(app).ok().as_ref());
        }
        panel.show().map_err(|e| e.to_string())?;
        panel.set_focus().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn capture(app: &AppHandle, destination: Option<DraftTarget>) -> Result<CaptureArtifact, String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    let selected = selection(app)?;
    if let Some(target) = &destination {
        app.state::<StorageState>()
            .0
            .lock()
            .map_err(|e| e.to_string())?
            .capture_destination(target)?;
    }
    let directory = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("data-v1/staging");
    storage::private_directory(&directory)?;
    let path = directory.join(format!("{}.png", storage::identifier()));
    let windows = app.webview_windows();
    let mut hidden: Vec<String> = Vec::new();
    for window in windows.values() {
        let visible = match window.is_visible() {
            Ok(visible) => visible,
            Err(error) => {
                for label in &hidden {
                    if let Some(previous) = app.get_webview_window(label) {
                        let _ = previous.show();
                    }
                }
                return Err(error.to_string());
            }
        };
        if visible {
            if let Err(error) = window.hide() {
                for label in &hidden {
                    if let Some(previous) = app.get_webview_window(label) {
                        let _ = previous.show();
                    }
                }
                return Err(error.to_string());
            }
            hidden.push(window.label().to_owned());
        }
    }
    // Allow the compositor to remove Coplayer surfaces. The ScreenCaptureKit
    // filter independently isolates the chosen window even if another app overlaps it.
    std::thread::sleep(Duration::from_millis(180));
    let result = native(
        json!({"action": "capture", "windowId": selected.id, "pid": selected.pid, "path": path, "maxDimension": storage::MAX_DIMENSION, "maxBytes": storage::MAX_IMAGE_BYTES}),
    );
    let mut restoration_error = None;
    for label in hidden {
        if let Some(window) = app.get_webview_window(&label)
            && let Err(error) = window.show()
        {
            restoration_error = Some(error.to_string());
        }
    }
    // Both button and shortcut return to the panel so the new attachment is visible.
    if let Some(panel) = app.get_webview_window("main")
        && let Err(error) = panel.show().and_then(|_| panel.set_focus())
    {
        restoration_error = Some(error.to_string());
    }
    let persisted = (|| {
        result?;
        if let Some(error) = restoration_error {
            return Err(format!(
                "Captura realizada, mas não foi possível restaurar o painel: {error}"
            ));
        }
        let bytes = storage::read_image(&path)?;
        let pending = PendingAttachment {
            name: format!("{} · {}", selected.app_name, selected.title),
            data: bytes,
        };
        let storage = app.state::<StorageState>();
        let mut store = storage.0.lock().map_err(|e| e.to_string())?;
        if let Some(target) = &destination {
            store.add_chat_capture(target, pending)
        } else {
            store
                .add(Source::Capture, vec![pending])?
                .pop()
                .ok_or_else(|| "Nenhuma captura foi armazenada.".to_string())
        }
    })();
    let _ = std::fs::remove_file(&path);
    let artifact = persisted?;
    // Persistence is authoritative. A lost notification must not invite duplicate capture.
    if let Some(target) = destination {
        let _ = app.emit_to(
            "main",
            "chat-capture",
            json!({"target": target, "attachment": artifact}),
        );
    } else {
        let _ = app.emit_to("main", "platform-capture", &artifact);
    }
    Ok(artifact)
}

#[tauri::command]
pub async fn platform_status(app: AppHandle) -> Result<PlatformStatus, String> {
    worker(move || {
        let status = native(json!({"action": "status"}))?;
        let state = app.state::<PlatformState>();
        Ok(PlatformStatus {
            supported: status["supported"].as_bool().unwrap_or(false),
            permission_granted: status["permissionGranted"].as_bool().unwrap_or(false),
            selected: state.selected.lock().map_err(|e| e.to_string())?.clone(),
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
    worker(|| native(json!({"action": "permission"})).map(|_| ())).await
}

#[tauri::command]
pub async fn platform_list_windows() -> Result<Vec<WindowTarget>, String> {
    worker(targets).await
}

#[tauri::command]
pub async fn platform_select_window(
    app: AppHandle,
    window_id: u32,
    pid: i32,
) -> Result<WindowTarget, String> {
    worker(move || {
        let state = app.state::<PlatformState>();
        let _guard = begin(&state)?;
        let selected = targets()?
            .into_iter()
            .find(|window| window.id == window_id && window.pid == pid)
            .ok_or("A janela não está mais disponível. Atualize a lista.")?;
        *state.selected.lock().map_err(|e| e.to_string())? = Some(selected.clone());
        #[cfg(target_os = "macos")]
        fit_overlay_to_screen(&app, Some(&selected));
        Ok(selected)
    })
    .await
}

#[tauri::command]
pub async fn platform_capture(app: AppHandle) -> Result<CaptureArtifact, String> {
    worker(move || capture(&app, None)).await
}

#[tauri::command]
pub async fn chat_capture(app: AppHandle, target: DraftTarget) -> Result<CaptureArtifact, String> {
    worker(move || capture(&app, Some(target))).await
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
    if visible {
        selection(&app)?;
    }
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

#[tauri::command]
pub fn platform_remove_capture(app: AppHandle, id: String) -> Result<(), String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    app.state::<StorageState>()
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .remove(Source::Capture, &id)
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
        let bounds = query_screen_bounds(None).unwrap_or(ScreenBounds {
            x: 60.0,
            y: 60.0,
            width: 1280.0,
            height: 800.0,
        });
        tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
            .title("Coplayer")
            .position(bounds.x, bounds.y)
            .inner_size(bounds.width, bounds.height)
            .transparent(true)
            .decorations(false)
            .shadow(false)
            .resizable(false)
            .visible(true)
            .focused(true)
            .build()?;
        tauri::WebviewWindowBuilder::new(
            app,
            "coplayer-icon",
            tauri::WebviewUrl::App("index.html?surface=icon".into()),
        )
        .title("Coplayer · Ícone")
        .inner_size(60.0, 92.0)
        .position(24.0, 140.0)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .build()?;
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
}
