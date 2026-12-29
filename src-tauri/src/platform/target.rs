#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use super::overlay::fit_overlay_to_screen;
use super::{
    CaptureMode, PlatformState, TargetState, WindowTarget, begin, emit_platform_updated, native,
    worker,
};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", test))]
fn matches_game_process(app_name: &str, matchers: &[String]) -> bool {
    let name = app_name.trim().to_lowercase();

    matchers.iter().any(|matcher| {
        let prefix = matcher.trim().to_lowercase();

        !prefix.is_empty()
            && name.strip_prefix(&prefix).is_some_and(|suffix| {
                matches!(suffix, "" | ".app" | ".exe") || suffix.starts_with(' ')
            })
    })
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", test))]
fn matches_game_window(window: &WindowTarget, matchers: &[String]) -> bool {
    matches_game_process(&window.app_name, matchers)
        || (cfg!(target_os = "linux") && matches_game_process(&window.title, matchers))
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", test))]
fn process_matchers(game: Option<&crate::game::ResolvedGame>) -> Vec<String> {
    if let Some(game) = game {
        if game.view.game_id.is_none() {
            return game.view.process_hint.iter().cloned().collect();
        }

        return game
            .preset
            .process_matchers
            .iter()
            .map(|name| name.to_string())
            .collect();
    }

    crate::game::BUILTIN_GAMES
        .iter()
        .flat_map(|preset| preset.process_matchers.iter().map(|name| name.to_string()))
        .collect()
}

fn invalidate_auto_target(target: &mut TargetState) {
    target.grant = None;
    target.campaign_generation = target.campaign_generation.wrapping_add(1);
    if target.auto_detected {
        target.selected = None;
        target.auto_detected = false;
        #[cfg(any(target_os = "macos", target_os = "windows", test))]
        {
            target.previous_pid = None;
        }
        #[cfg(target_os = "linux")]
        {
            target.previous_window = None;
        }
    }
}

pub(crate) fn campaign_changed(app: &AppHandle) {
    let state = app.state::<PlatformState>();
    if let Ok(mut target) = state.target.lock() {
        invalidate_auto_target(&mut target);
    }
    emit_platform_updated(app);
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", test))]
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

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", test))]
fn pick_auto_target(
    matchers: &[String],
    windows: &[WindowTarget],
    frontmost_pid: Option<i32>,
) -> Option<WindowTarget> {
    if let Some(pid) = frontmost_pid
        && let Some(best) = pick_largest_window(
            windows
                .iter()
                .filter(|w| w.pid == pid && matches_game_window(w, matchers)),
        )
    {
        return Some(best);
    }

    if let Some(best) =
        pick_largest_window(windows.iter().filter(|w| matches_game_window(w, matchers)))
    {
        return Some(best);
    }

    if let Some(pid) = frontmost_pid {
        return pick_largest_window(windows.iter().filter(|w| w.pid == pid));
    }

    None
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", test))]
pub(super) fn should_auto_detect(state: &TargetState, force: bool) -> bool {
    force || state.selected.is_none() || state.auto_detected
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub(super) fn refresh_auto_target_locked(
    app: &AppHandle,
    force: bool,
) -> Result<Option<WindowTarget>, String> {
    let frontmost = native::request(json!({"action": "frontmost"})).unwrap_or(Value::Null);
    let frontmost_pid = frontmost["pid"]
        .as_i64()
        .and_then(|pid| i32::try_from(pid).ok())
        .filter(|&pid| pid > 0);

    let (should_detect, existing, generation) = {
        let state = app.state::<PlatformState>();
        let mut target = state.target.lock().map_err(|e| e.to_string())?;

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(pid) = frontmost_pid {
            target.previous_pid = Some(pid);
        }

        #[cfg(target_os = "linux")]
        if let Ok(window) = serde_json::from_value::<WindowTarget>(frontmost["window"].clone()) {
            target.previous_window = Some(window);
        }

        (
            should_auto_detect(&target, force),
            target.selected.clone(),
            target.campaign_generation,
        )
    };

    if !should_detect {
        return Ok(existing);
    }

    let game = app
        .state::<crate::storage::StorageState>()
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .active_game()?;
    let matchers = process_matchers(game.as_ref());

    let resolved_response =
        native::request(json!({"action": "resolveTarget", "pid": frontmost_pid}));
    let value = match resolved_response {
        Ok(value) => value,
        Err(error) => {
            if force {
                return Err(error);
            }
            return Ok(target_snapshot(app)?.selected);
        }
    };

    let frontmost_pid = value["frontmostPid"]
        .as_i64()
        .and_then(|pid| i32::try_from(pid).ok())
        .or(frontmost_pid);
    let live_windows = value
        .get("windows")
        .and_then(|raw| serde_json::from_value::<Vec<WindowTarget>>(raw.clone()).ok())
        .unwrap_or_default();
    #[cfg(target_os = "linux")]
    let live_windows: Vec<_> = live_windows
        .into_iter()
        .filter(|window| matchers.is_empty() || matches_game_window(window, &matchers))
        .collect();

    let state = app.state::<PlatformState>();
    let mut target = state.target.lock().map_err(|e| e.to_string())?;
    if generation != target.campaign_generation {
        return Ok(target.selected.clone());
    }

    if let Some(found) = pick_auto_target(&matchers, &live_windows, frontmost_pid) {
        if target.selected.as_ref().is_none_or(|old| {
            old.id != found.id || old.pid != found.pid || old.app_name != found.app_name
        }) {
            target.grant = None;
        }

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
        target.grant = None;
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
            .ok_or_else(|| {
                crate::i18n::pick(
                    "The window is no longer available. Refresh the list.",
                    "A janela não está mais disponível. Atualize a lista.",
                )
            })?;

        {
            let mut target = state.target.lock().map_err(|e| e.to_string())?;
            target.grant = None;
            target.selected = Some(selected.clone());
            target.auto_detected = false;
        }

        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        fit_overlay_to_screen(&app, Some(&selected));
        emit_platform_updated(&app);

        Ok(selected)
    })
    .await
}

#[tauri::command]
pub fn platform_set_capture_mode(app: AppHandle, mode: CaptureMode) -> Result<CaptureMode, String> {
    if cfg!(target_os = "linux") && mode == CaptureMode::Display {
        return Err(crate::i18n::pick(
            "Linux capture requires a game window.",
            "A captura no Linux exige uma janela do jogo.",
        )
        .into());
    }

    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;
    {
        let mut target = state.target.lock().map_err(|e| e.to_string())?;
        if mode != target.capture_mode {
            target.grant = None;
        }

        target.capture_mode = mode;
    }

    emit_platform_updated(&app);
    Ok(mode)
}

#[tauri::command]
pub async fn platform_auto_detect_target(app: AppHandle) -> Result<Option<WindowTarget>, String> {
    worker(move || {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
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
                &process_matchers(None),
                &[browser.clone(), fixture_small.clone(), fixture_main.clone()],
                Some(200)
            ),
            Some(fixture_main.clone())
        );

        // When Victoria 3 is running, it takes priority even if another app was frontmost.
        assert_eq!(
            pick_auto_target(
                &process_matchers(None),
                &[browser.clone(), fixture_main.clone(), vic3_main.clone()],
                Some(100)
            ),
            Some(vic3_main.clone())
        );

        // Without Victoria 3 or matching frontmost PID, do not pick an unrelated background window.
        assert_eq!(
            pick_auto_target(&process_matchers(None), &[browser, fixture_main], None),
            None
        );
    }

    #[test]
    fn campaign_matchers_never_fall_back_to_another_game() {
        use crate::game::GameSelection;
        let vic = sample_window(1, 1, "Victoria3.app", "", 900., 900.);
        let front = sample_window(2, 2, "Browser", "Game", 500., 500.);
        let other = sample_window(3, 3, "Game.exe", "", 400., 400.);
        let windows = [vic.clone(), front.clone(), other.clone()];
        let custom = |process_hint| {
            GameSelection::Custom {
                custom_name: "Example".into(),
                process_hint,
            }
            .resolve()
            .unwrap()
        };
        let pick = |game| pick_auto_target(&process_matchers(Some(&game)), &windows, Some(2));

        assert_eq!(pick(GameSelection::default().resolve().unwrap()), Some(vic));
        assert_eq!(pick(custom(Some("game".into()))), Some(other));
        assert_eq!(pick(custom(None)), Some(front));
        assert!(!matches_game_process("GameHelper", &["Game".into()]));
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

        let mut auto = auto;
        invalidate_auto_target(&mut auto);
        assert!(auto.selected.is_none());

        let mut manual = TargetState {
            selected: Some(win),
            auto_detected: false,
            ..TargetState::default()
        };
        invalidate_auto_target(&mut manual);
        assert!(manual.selected.is_some());
        assert!(!should_auto_detect(&manual, false));
        assert!(should_auto_detect(&manual, true));
    }
}
