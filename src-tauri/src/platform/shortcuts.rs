use super::{PlatformState, capture::capture, overlay::toggle_panel};
use crate::storage::StorageState;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[cfg(target_os = "macos")]
pub(super) const PANEL_SHORTCUT_LABEL: &str = "⌘⇧Espaço";
#[cfg(target_os = "macos")]
pub(super) const CAPTURE_SHORTCUT_LABEL: &str = "⌘⇧9";

#[cfg(target_os = "windows")]
pub(super) const PANEL_SHORTCUT_LABEL: &str = "Ctrl+Shift+Espaço";
#[cfg(target_os = "windows")]
pub(super) const CAPTURE_SHORTCUT_LABEL: &str = "Ctrl+Shift+9";

fn default_modifiers() -> Modifiers {
    #[cfg(target_os = "macos")]
    {
        Modifiers::SUPER | Modifiers::SHIFT
    }
    #[cfg(target_os = "windows")]
    {
        Modifiers::CONTROL | Modifiers::SHIFT
    }
}

pub(super) fn register(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let modifiers = default_modifiers();
    let panel_shortcut = Shortcut::new(Some(modifiers), Code::Space);
    let capture_shortcut = Shortcut::new(Some(modifiers), Code::Digit9);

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

                tauri::async_runtime::spawn_blocking(move || dispatch(&app, is_capture));
            })
            .build(),
    )?;

    let mut errors = Vec::new();
    for (shortcut, label) in [
        (panel_shortcut, PANEL_SHORTCUT_LABEL),
        (capture_shortcut, CAPTURE_SHORTCUT_LABEL),
    ] {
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

    Ok(())
}

fn dispatch(app: &AppHandle, is_capture: bool) {
    let result = if is_capture {
        let target = app
            .state::<StorageState>()
            .0
            .lock()
            .map_err(|e| e.to_string())
            .and_then(|store| store.selected_draft());
        target
            .and_then(|target| capture(app, Some(target)))
            .map(|_| ())
    } else {
        toggle_panel(app)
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
}
