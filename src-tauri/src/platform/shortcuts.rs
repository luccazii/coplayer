use super::{PlatformState, capture::capture, emit_platform_updated, overlay::toggle_panel};
use crate::storage::StorageState;
use std::str::FromStr;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[cfg(target_os = "macos")]
pub(super) fn panel_shortcut_label() -> &'static str {
    crate::i18n::pick("⌘⇧Space", "⌘⇧Espaço")
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(super) fn panel_shortcut_label() -> &'static str {
    crate::i18n::pick("Ctrl+Shift+Space", "Ctrl+Shift+Espaço")
}

fn default_modifiers() -> Modifiers {
    #[cfg(target_os = "macos")]
    {
        Modifiers::SUPER | Modifiers::SHIFT
    }
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        Modifiers::CONTROL | Modifiers::SHIFT
    }
}

fn panel_shortcut() -> Shortcut {
    Shortcut::new(Some(default_modifiers()), Code::Space)
}

fn default_capture_shortcut() -> Shortcut {
    Shortcut::new(Some(default_modifiers()), Code::Digit9)
}

pub(super) fn register(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let panel = panel_shortcut();

    app.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(move |app, shortcut, event| {
                if event.state() != ShortcutState::Pressed {
                    return;
                }

                let is_capture = app
                    .state::<PlatformState>()
                    .capture_shortcut
                    .lock()
                    .ok()
                    .and_then(|current| *current)
                    .is_some_and(|current| current == *shortcut);
                if !is_capture && *shortcut != panel {
                    return;
                }

                let app = app.clone();
                tauri::async_runtime::spawn_blocking(move || dispatch(&app, is_capture));
            })
            .build(),
    )?;

    let state = app.state::<PlatformState>();
    let panel_error = app
        .global_shortcut()
        .register(panel)
        .err()
        .map(|error| format!("{}: {error}", panel_shortcut_label()));
    *state
        .panel_shortcut_error
        .lock()
        .map_err(|e| e.to_string())? = panel_error;

    let stored = app
        .state::<StorageState>()
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .capture_shortcut()?;
    let default_capture = default_capture_shortcut();
    let mut active_capture = default_capture;
    let mut custom = stored.is_some();
    let mut capture_error = None;

    if let Some(raw) = stored.as_deref() {
        let desired = parse_capture_shortcut(raw).and_then(|shortcut| {
            if shortcut == default_capture {
                return Ok((shortcut, false));
            }
            validate_capture_shortcut(shortcut, panel)?;

            Ok((shortcut, true))
        });

        match desired {
            Ok((_, false)) => {
                custom = false;
                if let Err(error) = app.global_shortcut().register(default_capture) {
                    capture_error = Some(format!("{}: {error}", format_shortcut(default_capture)));
                }
            }
            Ok((shortcut, true)) => {
                match register_capture_with_fallback(app, shortcut, default_capture) {
                    Ok(()) => active_capture = shortcut,
                    Err(error) => capture_error = Some(error),
                }
            }
            Err(error) => {
                let fallback = format_shortcut(default_capture);
                let mut message = match crate::i18n::current() {
                    crate::i18n::Locale::En => {
                        format!("Saved custom shortcut is invalid ({error}); using {fallback}.")
                    }
                    crate::i18n::Locale::PtBr => {
                        format!("Atalho personalizado salvo inválido ({error}); usando {fallback}.")
                    }
                };
                if let Err(default_error) = app.global_shortcut().register(default_capture) {
                    message = format!("{message} {fallback}: {default_error}");
                }
                capture_error = Some(message);
            }
        }
    } else if let Err(error) = app.global_shortcut().register(default_capture) {
        capture_error = Some(format!("{}: {error}", format_shortcut(default_capture)));
    }

    *state.capture_shortcut.lock().map_err(|e| e.to_string())? = Some(active_capture);
    state
        .capture_shortcut_custom
        .store(custom, Ordering::Release);
    *state
        .capture_shortcut_error
        .lock()
        .map_err(|e| e.to_string())? = capture_error;

    Ok(())
}

pub(super) fn capture_shortcut_info(app: &AppHandle) -> Result<(String, bool), String> {
    let state = app.state::<PlatformState>();
    let shortcut = state
        .capture_shortcut
        .lock()
        .map_err(|e| e.to_string())?
        .unwrap_or_else(default_capture_shortcut);
    let custom = state.capture_shortcut_custom.load(Ordering::Acquire);

    Ok((format_shortcut(shortcut), custom))
}

pub(super) fn set_capture_shortcut(
    app: &AppHandle,
    requested: Option<String>,
) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    if app
        .try_state::<tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>>()
        .is_none()
    {
        return Err(crate::i18n::pick(
            "Global shortcuts are unavailable in this session.",
            "Atalhos globais indisponíveis nesta sessão.",
        )
        .into());
    }

    let default_capture = default_capture_shortcut();
    let shortcut = match requested.as_deref() {
        None => default_capture,
        Some(raw) => {
            let parsed = parse_capture_shortcut(raw)?;
            validate_capture_shortcut(parsed, panel_shortcut())?;
            parsed
        }
    };
    let stored_value = (shortcut != default_capture).then(|| shortcut.to_string());

    let state = app.state::<PlatformState>();
    let _guard = super::begin(&state)?;
    let previous = state
        .capture_shortcut
        .lock()
        .map_err(|e| e.to_string())?
        .unwrap_or(default_capture);

    if !app.global_shortcut().is_registered(shortcut) {
        if previous != shortcut {
            let _ = app.global_shortcut().unregister(previous);
        }

        if let Err(error) = app.global_shortcut().register(shortcut) {
            let formatted = format_shortcut(shortcut);
            let mut message = match crate::i18n::current() {
                crate::i18n::Locale::En => format!("Could not register {formatted}: {error}"),
                crate::i18n::Locale::PtBr => {
                    format!("Não foi possível registrar {formatted}: {error}")
                }
            };
            let mut active_shortcut_lost = previous == shortcut;
            if previous != shortcut
                && let Err(rollback_error) = app.global_shortcut().register(previous)
            {
                let prev_formatted = format_shortcut(previous);
                message = match crate::i18n::current() {
                    crate::i18n::Locale::En => format!(
                        "{message}. Could not restore {prev_formatted} either: {rollback_error}"
                    ),
                    crate::i18n::Locale::PtBr => format!(
                        "{message}. Também não foi possível restaurar {prev_formatted}: {rollback_error}"
                    ),
                };
                *state.capture_shortcut.lock().map_err(|e| e.to_string())? = None;
                active_shortcut_lost = true;
            }
            if active_shortcut_lost {
                *state
                    .capture_shortcut_error
                    .lock()
                    .map_err(|e| e.to_string())? = Some(message.clone());
                emit_platform_updated(app);
            }

            return Err(message);
        }
    }

    if let Err(error) = persist_capture_shortcut(app, stored_value.as_deref()) {
        if previous != shortcut {
            let _ = app.global_shortcut().unregister(shortcut);
            let _ = app.global_shortcut().register(previous);
        }
        return Err(error);
    }

    *state.capture_shortcut.lock().map_err(|e| e.to_string())? = Some(shortcut);
    state
        .capture_shortcut_custom
        .store(shortcut != default_capture, Ordering::Release);
    *state
        .capture_shortcut_error
        .lock()
        .map_err(|e| e.to_string())? = None;
    emit_platform_updated(app);

    Ok(format_shortcut(shortcut))
}

fn register_capture_with_fallback(
    app: &AppHandle,
    shortcut: Shortcut,
    default_capture: Shortcut,
) -> Result<(), String> {
    if let Err(error) = app.global_shortcut().register(shortcut) {
        let fallback = format_shortcut(default_capture);
        let label = format_shortcut(shortcut);
        if let Err(fallback_error) = app.global_shortcut().register(default_capture) {
            return Err(match crate::i18n::current() {
                crate::i18n::Locale::En => format!(
                    "Could not use {label}: {error}. Could not use {fallback} either: {fallback_error}."
                ),
                crate::i18n::Locale::PtBr => format!(
                    "Não foi possível usar {label}: {error}. Também não foi possível usar {fallback}: {fallback_error}."
                ),
            });
        }

        return Err(match crate::i18n::current() {
            crate::i18n::Locale::En => format!("Could not use {label}: {error}. Using {fallback}."),
            crate::i18n::Locale::PtBr => {
                format!("Não foi possível usar {label}: {error}. Usando {fallback}.")
            }
        });
    }

    Ok(())
}

fn persist_capture_shortcut(app: &AppHandle, shortcut: Option<&str>) -> Result<(), String> {
    app.state::<StorageState>()
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .save_capture_shortcut(shortcut)
}

fn parse_capture_shortcut(raw: &str) -> Result<Shortcut, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(crate::i18n::pick("Empty shortcut.", "Atalho vazio.").into());
    }

    Shortcut::from_str(trimmed).map_err(|_| {
        crate::i18n::pick(
            "Unrecognized key combination.",
            "Combinação de teclas não reconhecida.",
        )
        .into()
    })
}

fn validate_capture_shortcut(shortcut: Shortcut, panel: Shortcut) -> Result<(), String> {
    if shortcut == panel {
        return Err(crate::i18n::pick(
            "That shortcut already opens the Coplayer panel. Choose another combination.",
            "Esse atalho já abre o painel do Coplayer. Escolha outra combinação.",
        )
        .into());
    }

    let primary = Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER;
    if !shortcut.mods.intersects(primary) {
        return Err(primary_modifier_hint().into());
    }

    Ok(())
}

#[cfg(target_os = "macos")]
fn primary_modifier_hint() -> &'static str {
    crate::i18n::pick(
        "Use ⌘, ⌃, or ⌥ together with a key to capture.",
        "Use ⌘, ⌃ ou ⌥ junto com uma tecla para capturar.",
    )
}

#[cfg(target_os = "windows")]
fn primary_modifier_hint() -> &'static str {
    crate::i18n::pick(
        "Use Ctrl, Alt, or the Windows key together with a key to capture.",
        "Use Ctrl, Alt ou a tecla Windows junto com uma tecla para capturar.",
    )
}

#[cfg(target_os = "linux")]
fn primary_modifier_hint() -> &'static str {
    crate::i18n::pick(
        "Use Ctrl, Alt, or Super together with a key to capture.",
        "Use Ctrl, Alt ou Super junto com uma tecla para capturar.",
    )
}

fn format_shortcut(shortcut: Shortcut) -> String {
    let mut label = String::new();

    #[cfg(target_os = "macos")]
    {
        for (modifier, symbol) in [
            (Modifiers::SUPER, '⌘'),
            (Modifiers::CONTROL, '⌃'),
            (Modifiers::ALT, '⌥'),
            (Modifiers::SHIFT, '⇧'),
        ] {
            if shortcut.mods.contains(modifier) {
                label.push(symbol);
            }
        }
    }

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let mut parts: Vec<&str> = Vec::new();
        if shortcut.mods.contains(Modifiers::CONTROL) {
            parts.push("Ctrl");
        }
        if shortcut.mods.contains(Modifiers::ALT) {
            parts.push("Alt");
        }
        if shortcut.mods.contains(Modifiers::SHIFT) {
            parts.push("Shift");
        }
        if shortcut.mods.contains(Modifiers::SUPER) {
            parts.push(if cfg!(target_os = "linux") {
                "Super"
            } else {
                "Win"
            });
        }
        if !parts.is_empty() {
            label.push_str(&parts.join("+"));
            label.push('+');
        }
    }

    label.push_str(&key_label(shortcut.key));
    label
}

fn key_label(code: Code) -> String {
    let raw = code.to_string();
    if let Some(digit) = raw.strip_prefix("Digit") {
        return digit.to_string();
    }
    if let Some(letter) = raw.strip_prefix("Key") {
        return letter.to_string();
    }
    if let Some(numpad) = raw.strip_prefix("Numpad") {
        return format!("Num {numpad}");
    }

    let label = match raw.as_str() {
        "Space" => crate::i18n::pick("Space", "Espaço"),
        "PrintScreen" => "Print Screen",
        "Escape" => "Esc",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "Backquote" => "`",
        "Minus" => "-",
        "Equal" => "=",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        other => other,
    };

    label.to_string()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_custom_shortcuts_format_for_the_platform() {
        let default_label = format_shortcut(default_capture_shortcut());
        #[cfg(target_os = "macos")]
        assert_eq!(default_label, "⌘⇧9");
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        assert_eq!(default_label, "Ctrl+Shift+9");

        let custom = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::F9);
        let custom_label = format_shortcut(custom);
        #[cfg(target_os = "macos")]
        assert_eq!(custom_label, "⌃⌥F9");
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        assert_eq!(custom_label, "Ctrl+Alt+F9");
    }

    #[test]
    fn capture_shortcut_requires_a_primary_modifier_and_cannot_match_the_panel() {
        let panel = panel_shortcut();
        assert!(
            validate_capture_shortcut(Shortcut::new(Some(Modifiers::SHIFT), Code::KeyP), panel)
                .is_err()
        );
        assert!(
            validate_capture_shortcut(Shortcut::new(Some(default_modifiers()), Code::Space), panel)
                .is_err()
        );
        assert!(
            validate_capture_shortcut(
                Shortcut::new(Some(default_modifiers() | Modifiers::CONTROL), Code::KeyP),
                panel
            )
            .is_ok()
        );
    }

    #[test]
    fn stored_shortcut_strings_round_trip_through_the_plugin_parser() {
        let custom = Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyP);
        let encoded = custom.to_string();
        let parsed = parse_capture_shortcut(&encoded).unwrap();
        assert_eq!(parsed, custom);
        assert!(parse_capture_shortcut("").is_err());
        assert!(parse_capture_shortcut("not+a+shortcut").is_err());
    }
}
