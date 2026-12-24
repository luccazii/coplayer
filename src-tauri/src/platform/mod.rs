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

fn target_snapshot(app: &AppHandle) -> Result<TargetState, String> {
    app.state::<PlatformState>()
        .target
        .lock()
        .map_err(|e| e.to_string())
        .map(|guard| guard.clone())
}

fn emit_platform_updated(app: &AppHandle) {
    let _ = app.emit_to("main", "platform-updated", ());
}

#[derive(Clone, Debug, PartialEq)]
enum CapturePlan {
    Window(WindowTarget),
    Display { hint: Option<WindowTarget> },
}

fn resolve_capture_request(
    mode: CaptureMode,
    selected: Option<&WindowTarget>,
) -> Result<CapturePlan, String> {
    match mode {
        CaptureMode::Window => selected.cloned().map(CapturePlan::Window).ok_or_else(|| {
            "Nenhuma janela alvo encontrada. Selecione uma janela nas configurações (⚙) ou ative o modo Monitor inteiro.".into()
        }),
        CaptureMode::Display => Ok(CapturePlan::Display {
            hint: selected.cloned(),
        }),
    }
}

fn capture_attachment_name(plan: &CapturePlan) -> String {
    match plan {
        CapturePlan::Window(window) => format!("{} · {}", window.app_name, window.title),
        CapturePlan::Display { .. } => "Monitor inteiro".to_string(),
    }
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
fn is_victoria3_app(app_name: &str) -> bool {
    let lower = app_name.trim().to_ascii_lowercase();
    lower == "victoria 3"
        || lower == "victoria3"
        || lower == "victoria 3.app"
        || lower.starts_with("victoria 3 ")
        || lower.starts_with("victoria3 ")
}

#[cfg(any(target_os = "macos", test))]
fn pick_largest_window<'a>(
    windows: impl Iterator<Item = &'a WindowTarget>,
) -> Option<WindowTarget> {
    windows
        .max_by(|a, b| {
            let area_a = a.width * a.height;
            let area_b = b.width * b.height;
            area_a.total_cmp(&area_b).then_with(|| b.id.cmp(&a.id))
        })
        .cloned()
}

#[cfg(any(target_os = "macos", test))]
fn pick_auto_target(windows: &[WindowTarget], frontmost_pid: Option<i32>) -> Option<WindowTarget> {
    if let Some(pid) = frontmost_pid
        && let Some(best) = pick_largest_window(
            windows
                .iter()
                .filter(|w| w.pid == pid && is_victoria3_app(&w.app_name)),
        )
    {
        return Some(best);
    }
    if let Some(best) =
        pick_largest_window(windows.iter().filter(|w| is_victoria3_app(&w.app_name)))
    {
        return Some(best);
    }
    if let Some(pid) = frontmost_pid {
        return pick_largest_window(windows.iter().filter(|w| w.pid == pid));
    }
    None
}

#[cfg(any(target_os = "macos", test))]
fn parse_resolved_target(value: &Value, frontmost_pid: Option<i32>) -> Option<WindowTarget> {
    if let Some(target) = value.get("target")
        && target.is_object()
        && let Ok(parsed) = serde_json::from_value::<WindowTarget>(target.clone())
    {
        return Some(parsed);
    }
    let windows = value
        .get("windows")
        .and_then(|raw| serde_json::from_value::<Vec<WindowTarget>>(raw.clone()).ok())?;
    pick_auto_target(&windows, frontmost_pid)
}

#[cfg(any(target_os = "macos", test))]
fn should_auto_detect(state: &TargetState, force: bool) -> bool {
    force || state.selected.is_none() || state.auto_detected
}

#[cfg(target_os = "macos")]
fn refresh_auto_target_locked(
    app: &AppHandle,
    force: bool,
) -> Result<Option<WindowTarget>, String> {
    let frontmost_pid = native(json!({"action": "frontmost"}))
        .ok()
        .and_then(|value| value.get("pid").and_then(Value::as_i64))
        .and_then(|pid| i32::try_from(pid).ok())
        .filter(|&pid| pid > 0);

    let (should_detect, existing) = {
        let state = app.state::<PlatformState>();
        let mut target = state.target.lock().map_err(|e| e.to_string())?;
        if let Some(pid) = frontmost_pid {
            target.previous_pid = Some(pid);
        }
        (should_auto_detect(&target, force), target.selected.clone())
    };

    if !should_detect {
        return Ok(existing);
    }

    let resolved_response = native(json!({"action": "resolveTarget", "pid": frontmost_pid}));
    let value = match resolved_response {
        Ok(value) => value,
        Err(error) => {
            if force {
                return Err(error);
            }
            return Ok(existing);
        }
    };

    let resolved = parse_resolved_target(&value, frontmost_pid);
    let live_windows = value
        .get("windows")
        .and_then(|raw| serde_json::from_value::<Vec<WindowTarget>>(raw.clone()).ok())
        .unwrap_or_default();

    let state = app.state::<PlatformState>();
    let mut target = state.target.lock().map_err(|e| e.to_string())?;
    if let Some(found) = resolved {
        target.selected = Some(found.clone());
        target.auto_detected = true;
    } else if force
        || (target.auto_detected
            && target.selected.as_ref().is_some_and(|prev| {
                !live_windows
                    .iter()
                    .any(|w| w.id == prev.id && w.pid == prev.pid)
            }))
    {
        target.selected = None;
        target.auto_detected = false;
    }
    Ok(target.selected.clone())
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
                if let Err(error) = native(json!({"action": "activate", "pid": pid})) {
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
                    let _ = native(json!({"action": "hide"}));
                }
            }
            FocusReturnAction::HideApp => {
                let _ = native(json!({"action": "hide"}));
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
            let _ = native(json!({"action": "unhide"}));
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

fn capture(app: &AppHandle, destination: Option<DraftTarget>) -> Result<CaptureArtifact, String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    #[cfg(target_os = "macos")]
    if destination.is_some() {
        let snapshot = target_snapshot(app)?;
        if snapshot.capture_mode == CaptureMode::Window && should_auto_detect(&snapshot, false) {
            let _ = refresh_auto_target_locked(app, false);
            emit_platform_updated(app);
        }
    }
    let snapshot = target_snapshot(app)?;
    let plan = resolve_capture_request(snapshot.capture_mode, snapshot.selected.as_ref())?;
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
    // Allow the compositor to remove Coplayer surfaces before ScreenCaptureKit runs.
    std::thread::sleep(Duration::from_millis(180));
    let capture_request = match &plan {
        CapturePlan::Window(selected) => json!({
            "action": "capture",
            "mode": "window",
            "windowId": selected.id,
            "pid": selected.pid,
            "path": path,
            "maxDimension": storage::MAX_DIMENSION,
            "maxBytes": storage::MAX_IMAGE_BYTES
        }),
        CapturePlan::Display { hint } => json!({
            "action": "capture",
            "mode": "display",
            "windowId": hint.as_ref().map(|w| w.id),
            "pid": hint.as_ref().map(|w| w.pid),
            "path": path,
            "maxDimension": storage::MAX_DIMENSION,
            "maxBytes": storage::MAX_IMAGE_BYTES
        }),
    };
    let result = native(capture_request);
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
            name: capture_attachment_name(&plan),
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
        {
            let mut target = state.target.lock().map_err(|e| e.to_string())?;
            target.selected = Some(selected.clone());
            target.auto_detected = false;
        }
        #[cfg(target_os = "macos")]
        fit_overlay_to_screen(&app, Some(&selected));
        emit_platform_updated(&app);
        Ok(selected)
    })
    .await
}

#[tauri::command]
pub fn platform_set_capture_mode(app: AppHandle, mode: CaptureMode) -> Result<CaptureMode, String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    state.target.lock().map_err(|e| e.to_string())?.capture_mode = mode;
    emit_platform_updated(&app);
    Ok(mode)
}

#[tauri::command]
pub async fn platform_auto_detect_target(app: AppHandle) -> Result<Option<WindowTarget>, String> {
    worker(move || {
        #[cfg(target_os = "macos")]
        {
            let state = app.state::<PlatformState>();
            let _guard = begin(&state)?;
            let resolved = refresh_auto_target_locked(&app, true)?;
            if let Some(target) = resolved.as_ref() {
                fit_overlay_to_screen(&app, Some(target));
            }
            emit_platform_updated(&app);
            Ok(resolved)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = app;
            native(json!({"action": "resolveTarget"})).map(|_| None)
        }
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
        let _ = native(json!({"action": "observe"}));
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
        unsafe extern "C" {
            fn coplayer_configure_icon(window: *mut std::ffi::c_void, panel: *mut std::ffi::c_void);
        }
        // SAFETY: setup runs on the main thread and both windows are live.
        unsafe { coplayer_configure_icon(icon.ns_window()?, panel.ns_window()?) };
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

    fn sample_window(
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
    fn capture_mode_defaults_to_window_and_serializes_camel_case() {
        assert_eq!(CaptureMode::default(), CaptureMode::Window);
        assert_eq!(
            serde_json::to_value(CaptureMode::Window).unwrap(),
            json!("window")
        );
        assert_eq!(
            serde_json::to_value(CaptureMode::Display).unwrap(),
            json!("display")
        );
        assert_eq!(
            serde_json::from_value::<CaptureMode>(json!("display")).unwrap(),
            CaptureMode::Display
        );
    }

    #[test]
    fn resolve_capture_request_requires_target_in_window_mode_and_allows_fallback_in_display_mode()
    {
        let win = sample_window(10, 42, "Victoria 3", "Victoria 3", 1920.0, 1080.0);
        assert!(resolve_capture_request(CaptureMode::Window, None).is_err());
        assert_eq!(
            resolve_capture_request(CaptureMode::Window, Some(&win)).unwrap(),
            CapturePlan::Window(win.clone())
        );
        assert_eq!(
            resolve_capture_request(CaptureMode::Display, None).unwrap(),
            CapturePlan::Display { hint: None }
        );
        assert_eq!(
            resolve_capture_request(CaptureMode::Display, Some(&win)).unwrap(),
            CapturePlan::Display { hint: Some(win) }
        );
    }

    #[test]
    fn capture_attachment_name_reflects_mode() {
        let win = sample_window(10, 42, "Victoria 3", "Brasil 1836", 1920.0, 1080.0);
        assert_eq!(
            capture_attachment_name(&CapturePlan::Window(win.clone())),
            "Victoria 3 · Brasil 1836"
        );
        assert_eq!(
            capture_attachment_name(&CapturePlan::Display { hint: Some(win) }),
            "Monitor inteiro"
        );
    }

    #[test]
    fn pick_auto_target_prioritizes_victoria3_and_ignores_browser_titles() {
        let browser = sample_window(1, 100, "Safari", "Victoria 3 - Wiki", 1600.0, 1000.0);
        let fixture_small = sample_window(2, 200, "Preview", "Toolbar", 300.0, 200.0);
        let fixture_main = sample_window(3, 200, "Preview", "Fixture 1.2", 1600.0, 1100.0);
        let vic3_main = sample_window(4, 300, "victoria3", "Victoria 3", 1920.0, 1080.0);

        // Browser titled "Victoria 3 - Wiki" must NOT be mistaken for the game.
        assert_eq!(
            pick_auto_target(
                &[browser.clone(), fixture_small.clone(), fixture_main.clone()],
                Some(200)
            ),
            Some(fixture_main.clone())
        );
        // When Victoria 3 is running, it takes priority even if another app was frontmost.
        assert_eq!(
            pick_auto_target(
                &[browser.clone(), fixture_main.clone(), vic3_main.clone()],
                Some(100)
            ),
            Some(vic3_main.clone())
        );
        // Without Victoria 3 or matching frontmost PID, do not pick an unrelated background window.
        assert_eq!(pick_auto_target(&[browser, fixture_main], None), None);
    }

    #[test]
    fn parse_resolved_target_uses_direct_target_or_falls_back_to_window_selection() {
        let vic3 = sample_window(4, 300, "victoria3", "Victoria 3", 1920.0, 1080.0);
        let preview = sample_window(3, 200, "Preview", "Fixture 1.2", 1600.0, 1100.0);

        assert_eq!(
            parse_resolved_target(&json!({"target": vic3, "windows": [preview]}), Some(200)),
            Some(vic3.clone())
        );
        assert_eq!(
            parse_resolved_target(
                &json!({"target": null, "windows": [preview.clone()]}),
                Some(200)
            ),
            Some(preview)
        );
        assert_eq!(parse_resolved_target(&json!({}), Some(200)), None);
    }

    #[test]
    fn should_auto_detect_preserves_manual_selection_unless_forced() {
        let win = sample_window(10, 42, "Preview", "Fixture", 1200.0, 800.0);
        let empty = TargetState::default();
        assert!(should_auto_detect(&empty, false));

        let auto = TargetState {
            selected: Some(win.clone()),
            auto_detected: true,
            ..TargetState::default()
        };
        assert!(should_auto_detect(&auto, false));

        let manual = TargetState {
            selected: Some(win),
            auto_detected: false,
            ..TargetState::default()
        };
        assert!(!should_auto_detect(&manual, false));
        assert!(should_auto_detect(&manual, true));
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
