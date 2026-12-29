#[cfg(any(target_os = "macos", target_os = "windows", test))]
use super::TargetState;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::native;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use super::target::{refresh_auto_target_locked, target_snapshot};
use super::{
    PlatformState, WindowTarget, begin, capture::capture_locked, emit_platform_updated, worker,
};
use crate::storage::StorageState;
#[cfg(any(target_os = "macos", target_os = "windows", test))]
use serde_json::Value;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", test))]
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FocusReturnIntent {
    HideOverlay,
    TogglePanel,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FocusReturnAction {
    Activate { pid: i32, strict: bool },
    HideApp,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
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

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", test))]
#[derive(Clone, Copy, Debug, PartialEq)]
struct ScreenBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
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

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn query_screen_bounds(target: Option<&WindowTarget>) -> Option<ScreenBounds> {
    let request = match target {
        Some(target) => json!({"action": "screen", "windowId": target.id, "pid": target.pid}),
        None => json!({"action": "screen"}),
    };
    native::request(request)
        .ok()
        .and_then(|value| parse_screen_bounds(&value))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) fn fit_overlay_to_screen(app: &AppHandle, target: Option<&WindowTarget>) {
    let Some(panel) = app.get_webview_window("main") else {
        return;
    };
    let Some(bounds) = query_screen_bounds(target) else {
        return;
    };
    #[cfg(target_os = "windows")]
    {
        let _ = panel.set_position(tauri::PhysicalPosition::new(
            bounds.x.round() as i32,
            bounds.y.round() as i32,
        ));
        let _ = panel.set_size(tauri::PhysicalSize::new(
            bounds.width.round() as u32,
            bounds.height.round() as u32,
        ));
    }
    #[cfg(target_os = "macos")]
    {
        let _ = panel.set_position(tauri::LogicalPosition::new(bounds.x, bounds.y));
        let _ = panel.set_size(tauri::LogicalSize::new(bounds.width, bounds.height));
    }
}

#[cfg(target_os = "linux")]
pub(super) fn fit_overlay_to_screen(app: &AppHandle, target: Option<&WindowTarget>) {
    if !super::has_native_overlay(app) {
        return;
    }

    let Some(panel) = app.get_webview_window("main") else {
        return;
    };
    let monitor = target
        .and_then(super::linux::window_center)
        .and_then(|(x, y)| panel.monitor_from_point(x, y).ok().flatten())
        .or_else(|| panel.current_monitor().ok().flatten())
        .or_else(|| panel.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };

    let work_area = monitor.work_area();
    let _ = panel.set_position(work_area.position);
    let _ = panel.set_size(work_area.size);
}

fn hide_panel_surface(
    app: &AppHandle,
    panel: &tauri::WebviewWindow,
    intent: FocusReturnIntent,
) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let snapshot = target_snapshot(app)?;
        let action = resolve_focus_return(&snapshot, intent);
        panel.hide().map_err(|e| e.to_string())?;

        match action {
            FocusReturnAction::Activate { pid, strict } => {
                if let Err(error) = native::request(json!({"action": "activate", "pid": pid})) {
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
                    let _ = native::request(json!({"action": "hide"}));
                }
            }
            FocusReturnAction::HideApp => {
                let _ = native::request(json!({"action": "hide"}));
            }
        }

        Ok(())
    }
    #[cfg(target_os = "linux")]
    if super::has_native_overlay(app) {
        let snapshot = target_snapshot(app)?;
        let target = if intent == FocusReturnIntent::TogglePanel && !snapshot.auto_detected {
            snapshot
                .selected
                .as_ref()
                .or(snapshot.previous_window.as_ref())
        } else {
            snapshot
                .previous_window
                .as_ref()
                .or(snapshot.selected.as_ref())
        };
        panel.hide().map_err(|error| error.to_string())?;

        if let Some(target) = target
            && let Err(error) = super::native::request(
                json!({"action": "activate", "windowId": target.id, "pid": target.pid}),
            )
        {
            let _ = panel.show();
            let _ = panel.set_focus();

            return Err(error);
        }

        return Ok(());
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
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
        .ok_or_else(|| crate::i18n::pick("Panel unavailable.", "Painel indisponível."))?;
    hide_panel_surface(app, &panel, FocusReturnIntent::HideOverlay)
}

fn show_panel_surface(
    app: &AppHandle,
    panel: &tauri::WebviewWindow,
    target: Option<&WindowTarget>,
) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let _ = native::request(json!({"action": "unhide"}));
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    fit_overlay_to_screen(app, target);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = target;
    }

    panel.show().map_err(|e| e.to_string())?;
    panel.set_focus().map_err(|e| e.to_string())?;
    emit_platform_updated(app);

    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn show_advisor(app: &AppHandle, content: Value) -> Result<(), String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    let panel = app
        .get_webview_window("main")
        .ok_or_else(|| crate::i18n::pick("Panel unavailable.", "Painel indisponível."))?;
    if !panel.is_visible().map_err(|e| e.to_string())? {
        let resolved = refresh_auto_target_locked(app, false).ok().flatten();
        show_panel_surface(app, &panel, resolved.as_ref())?;
    }

    app.state::<StorageState>()
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .active_strategy(
            content["campaignId"]
                .as_str()
                .ok_or_else(|| crate::i18n::pick("Invalid campaign.", "Campanha inválida."))?,
        )?;

    app.emit_to("main", "advisor-content", content)
        .map_err(|e| e.to_string())
}

pub(super) fn toggle_panel(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    let panel = app
        .get_webview_window("main")
        .ok_or_else(|| crate::i18n::pick("Panel unavailable.", "Painel indisponível."))?;

    let visible = panel.is_visible().map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    let visible = visible && panel.is_focused().map_err(|e| e.to_string())?;
    if visible {
        return hide_panel_surface(app, &panel, FocusReturnIntent::TogglePanel);
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    // Capture frontmost application BEFORE activating Coplayer.
    let resolved = refresh_auto_target_locked(app, false).ok().flatten();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let resolved: Option<WindowTarget> = None;

    show_panel_surface(app, &panel, resolved.as_ref())
}

fn open_panel_with_capture(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    let panel = app
        .get_webview_window("main")
        .ok_or_else(|| crate::i18n::pick("Panel unavailable.", "Painel indisponível."))?;

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    // Capture frontmost application BEFORE activating Coplayer.
    let resolved = refresh_auto_target_locked(app, false).ok().flatten();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let resolved: Option<WindowTarget> = None;

    let draft = app
        .state::<StorageState>()
        .0
        .lock()
        .map_err(|e| e.to_string())
        .and_then(|store| store.selected_draft());

    match draft.and_then(|target| capture_locked(app, Some(target))) {
        Ok(_) => {
            emit_platform_updated(app);

            Ok(())
        }
        Err(error) => {
            show_panel_surface(app, &panel, resolved.as_ref())?;
            let _ = app.emit_to("main", "chat-capture-error", &error);

            Ok(())
        }
    }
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
pub async fn platform_open_panel_with_capture(app: AppHandle) -> Result<(), String> {
    worker(move || open_panel_with_capture(&app)).await
}

#[tauri::command]
pub fn platform_drag_icon(app: AppHandle) -> Result<(), String> {
    app.get_webview_window("coplayer-icon")
        .ok_or_else(|| crate::i18n::pick("Icon unavailable.", "Ícone indisponível."))?
        .start_dragging()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn platform_set_icon_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    let icon = app.get_webview_window("coplayer-icon").ok_or_else(|| {
        crate::i18n::pick(
            "Floating icon is unavailable on this system.",
            "Ícone flutuante indisponível neste sistema.",
        )
    })?;
    if visible { icon.show() } else { icon.hide() }.map_err(|e| e.to_string())?;

    #[cfg(not(target_os = "linux"))]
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

pub(super) fn create_windows(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let enable_overlay = true;
    #[cfg(target_os = "linux")]
    let enable_overlay = super::linux::overlay_session_available();

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    if enable_overlay {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = native::request(json!({"action": "observe"}));
        let fallback_bounds = ScreenBounds {
            x: 60.0,
            y: 60.0,
            width: 1280.0,
            height: 800.0,
        };
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let bounds = query_screen_bounds(None).unwrap_or(fallback_bounds);
        #[cfg(target_os = "linux")]
        let bounds = fallback_bounds;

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

        #[cfg(target_os = "windows")]
        fit_overlay_to_screen(app, None);

        let icon = tauri::WebviewWindowBuilder::new(
            app,
            "coplayer-icon",
            tauri::WebviewUrl::App("index.html?surface=icon".into()),
        )
        .title(crate::i18n::current().icon_window_title())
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

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        native::configure_icon(&icon, &panel)?;
        #[cfg(target_os = "linux")]
        {
            let _ = (panel, icon);
            fit_overlay_to_screen(app, None);
        }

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

        return Ok(());
    }

    tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
        .title("Coplayer")
        .inner_size(1180.0, 760.0)
        .min_inner_size(480.0, 560.0)
        .visible(true)
        .build()?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::tests::sample_window;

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
