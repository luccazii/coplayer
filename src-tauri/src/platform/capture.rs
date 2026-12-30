use super::{
    CaptureArtifact, CaptureMode, PlatformState, WindowTarget, begin, native,
    target::target_snapshot, worker,
};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use super::{
    emit_platform_updated,
    overlay::fit_overlay_to_screen,
    target::{refresh_auto_target_locked, should_auto_detect},
};
use crate::campaign::DraftTarget;
use crate::storage::{self, PendingAttachment, Source, StorageState};
use serde_json::json;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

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
            if cfg!(target_os = "linux") {
                return crate::i18n::pick(
                    "No game window found. Select one in settings (⚙).",
                    "Nenhuma janela do jogo encontrada. Selecione uma nas configurações (⚙).",
                ).into();
            }

            crate::i18n::pick(
                "No target window found. Select a window in settings (⚙) or switch to Full display mode.",
                "Nenhuma janela alvo encontrada. Selecione uma janela nas configurações (⚙) ou ative o modo Monitor inteiro.",
            )
            .into()
        }),
        CaptureMode::Display => Ok(CapturePlan::Display {
            hint: selected.cloned(),
        }),
    }
}

fn capture_attachment_name(plan: &CapturePlan) -> String {
    match plan {
        CapturePlan::Window(window) => format!("{} · {}", window.app_name, window.title),
        CapturePlan::Display { .. } => {
            crate::i18n::pick("Full display", "Monitor inteiro").to_string()
        }
    }
}

fn restore_capture_windows(app: &AppHandle, hidden: &[String]) -> Result<(), String> {
    // Try every surface even if an earlier one failed to reappear.
    let mut result = Ok(());
    for label in hidden {
        if let Some(window) = app.get_webview_window(label)
            && let Err(error) = window.show()
        {
            result = Err(error.to_string());
        }
    }

    result
}

pub(super) fn capture(
    app: &AppHandle,
    destination: Option<DraftTarget>,
) -> Result<CaptureArtifact, String> {
    let state = app.state::<PlatformState>();
    let _guard = begin(&state)?;

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    if destination.is_some() {
        let snapshot = target_snapshot(app)?;
        if snapshot.capture_mode == CaptureMode::Window && should_auto_detect(&snapshot, false) {
            let _ = refresh_auto_target_locked(app, false);
            emit_platform_updated(app);
        }
    }

    capture_locked(app, destination)
}

pub(super) fn capture_locked(
    app: &AppHandle,
    destination: Option<DraftTarget>,
) -> Result<CaptureArtifact, String> {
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

    let mut hidden = Vec::new();
    let windows = app.webview_windows();
    let hide_result = windows
        .values()
        .try_for_each(|window| -> tauri::Result<()> {
            if window.is_visible()? {
                window.hide()?;
                hidden.push(window.label().to_owned());
            }
            Ok(())
        });
    if let Err(error) = hide_result {
        let _ = restore_capture_windows(app, &hidden);
        return Err(error.to_string());
    }

    // Allow the compositor to remove Coplayer surfaces before capturing.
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
    let result = native::request(capture_request);

    let mut restoration_error = restore_capture_windows(app, &hidden).err();

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = native::request(json!({"action": "unhide"}));
        fit_overlay_to_screen(app, snapshot.selected.as_ref());
    }

    // Button, shortcut, and floating icon all return to the panel so the new attachment is visible.
    if let Some(panel) = app.get_webview_window("main")
        && let Err(error) = panel.show().and_then(|_| panel.set_focus())
    {
        restoration_error = Some(error.to_string());
    }

    let persisted = (|| {
        result?;
        if let Some(error) = restoration_error {
            return Err(format!(
                "{}: {error}",
                crate::i18n::pick(
                    "Capture succeeded, but the panel could not be restored",
                    "Captura realizada, mas não foi possível restaurar o painel",
                )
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
                .ok_or_else(|| {
                    crate::i18n::pick("No capture was stored.", "Nenhuma captura foi armazenada.")
                        .to_string()
                })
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
pub async fn platform_capture(app: AppHandle) -> Result<CaptureArtifact, String> {
    worker(move || capture(&app, None)).await
}

#[tauri::command]
pub async fn chat_capture(app: AppHandle, target: DraftTarget) -> Result<CaptureArtifact, String> {
    worker(move || capture(&app, Some(target))).await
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::tests::sample_window;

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
}
