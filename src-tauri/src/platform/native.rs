use serde_json::Value;
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
use serde_json::json;

#[cfg(target_os = "macos")]
pub(super) fn request(request: Value) -> Result<Value, String> {
    use std::ffi::{CStr, CString, c_char};
    unsafe extern "C" {
        fn coplayer_platform_request(input: *const c_char) -> *mut c_char;
        fn coplayer_platform_free(value: *mut c_char);
    }

    let input = CString::new(request.to_string()).map_err(|e| e.to_string())?;
    // The bridge returns an owned, NUL-terminated UTF-8 JSON allocation.
    let output = unsafe { coplayer_platform_request(input.as_ptr()) };
    if output.is_null() {
        return Err(crate::i18n::pick(
            "The native bridge returned no result.",
            "O bridge nativo não retornou resultado.",
        )
        .into());
    }
    let encoded = unsafe { CStr::from_ptr(output) }
        .to_string_lossy()
        .into_owned();
    unsafe { coplayer_platform_free(output) };

    let value: Value = serde_json::from_str(&encoded).map_err(|e| e.to_string())?;
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        return Err(localize_macos_error(error));
    }

    Ok(value)
}

#[cfg(target_os = "macos")]
fn localize_macos_error(raw: &str) -> String {
    match raw {
        "Não foi possível obter a área visível da tela." => crate::i18n::pick(
            "Could not determine the visible screen area.",
            "Não foi possível obter a área visível da tela.",
        )
        .into(),
        "O macOS não confirmou a ativação do aplicativo selecionado. Verifique se o jogo continua aberto." => crate::i18n::pick(
            "macOS did not confirm activating the selected app. Check whether the game is still open.",
            "O macOS não confirmou a ativação do aplicativo selecionado. Verifique se o jogo continua aberto.",
        )
        .into(),
        "Permita Gravação da Tela para o Coplayer nos Ajustes do Sistema. Se necessário, encerre e abra o aplicativo novamente." => crate::i18n::pick(
            "Allow Screen Recording for Coplayer in System Settings. If needed, quit and reopen the app.",
            "Permita Gravação da Tela para o Coplayer nos Ajustes do Sistema. Se necessário, encerre e abra o aplicativo novamente.",
        )
        .into(),
        "Não foi possível consultar as janelas." => crate::i18n::pick(
            "Could not list windows.",
            "Não foi possível consultar as janelas.",
        )
        .into(),
        "A janela selecionada não está mais disponível. Atualize a lista e selecione novamente." => crate::i18n::pick(
            "The selected window is no longer available. Refresh the list and select it again.",
            "A janela selecionada não está mais disponível. Atualize a lista e selecione novamente.",
        )
        .into(),
        "Nenhum monitor disponível foi encontrado para captura." => crate::i18n::pick(
            "No available display was found for capture.",
            "Nenhum monitor disponível foi encontrado para captura.",
        )
        .into(),
        "O macOS não retornou uma imagem." => crate::i18n::pick(
            "macOS did not return an image.",
            "O macOS não retornou uma imagem.",
        )
        .into(),
        "Operação de plataforma desconhecida." => crate::i18n::pick(
            "Unknown platform operation.",
            "Operação de plataforma desconhecida.",
        )
        .into(),
        "Pedido de plataforma inválido." => crate::i18n::pick(
            "Invalid platform request.",
            "Pedido de plataforma inválido.",
        )
        .into(),
        other => other.to_owned(),
    }
}

#[cfg(target_os = "windows")]
pub(super) fn request(request: Value) -> Result<Value, String> {
    super::windows::request(request)
}

#[cfg(target_os = "linux")]
pub(super) fn request(request: Value) -> Result<Value, String> {
    super::linux::request(request)
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub(super) fn request(request: Value) -> Result<Value, String> {
    if request["action"] == "status" {
        Ok(json!({"supported": false, "permissionGranted": false}))
    } else {
        Err(crate::i18n::pick(
            "Native capture, overlay, and focus are not yet available on this system.",
            "Captura, overlay e foco nativos ainda não estão disponíveis neste sistema.",
        )
        .into())
    }
}

#[cfg(target_os = "macos")]
pub(super) fn configure_icon(
    icon: &tauri::WebviewWindow,
    panel: &tauri::WebviewWindow,
) -> tauri::Result<()> {
    unsafe extern "C" {
        fn coplayer_configure_icon(window: *mut std::ffi::c_void, panel: *mut std::ffi::c_void);
    }

    // SAFETY: setup runs on the main thread and both windows are live.
    unsafe { coplayer_configure_icon(icon.ns_window()?, panel.ns_window()?) };
    Ok(())
}

#[cfg(target_os = "windows")]
pub(super) fn configure_icon(
    icon: &tauri::WebviewWindow,
    panel: &tauri::WebviewWindow,
) -> tauri::Result<()> {
    super::windows::configure_icon(icon, panel)
}
