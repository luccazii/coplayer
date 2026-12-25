#[cfg(target_os = "macos")]
use super::overlay::fit_overlay_to_screen;
use super::{
    CaptureMode, PlatformState, TargetState, WindowTarget, begin, emit_platform_updated, native,
    worker,
};
#[cfg(any(target_os = "macos", test))]
use serde_json::Value;
use serde_json::json;
use tauri::{AppHandle, Manager};

fn targets() -> Result<Vec<WindowTarget>, String> {
    serde_json::from_value(native::request(json!({"action": "windows"}))?["windows"].clone())
        .map_err(|e| e.to_string())
}

pub(super) fn target_snapshot(app: &AppHandle) -> Result<TargetState, String> {
    app.state::<PlatformState>()
        .target
        .lock()
        .map_err(|e| e.to_string())
        .map(|guard| guard.clone())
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
pub(super) fn should_auto_detect(state: &TargetState, force: bool) -> bool {
    force || state.selected.is_none() || state.auto_detected
}

#[cfg(target_os = "macos")]
pub(super) fn refresh_auto_target_locked(
    app: &AppHandle,
    force: bool,
) -> Result<Option<WindowTarget>, String> {
    let frontmost_pid = native::request(json!({"action": "frontmost"}))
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

    let resolved_response =
        native::request(json!({"action": "resolveTarget", "pid": frontmost_pid}));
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
            native::request(json!({"action": "resolveTarget"})).map(|_| None)
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::tests::sample_window;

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
}
