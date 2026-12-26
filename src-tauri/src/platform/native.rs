use serde_json::Value;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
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

#[cfg(target_os = "windows")]
pub(super) fn request(request: Value) -> Result<Value, String> {
    super::windows::request(request)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) fn request(request: Value) -> Result<Value, String> {
    if request["action"] == "status" {
        Ok(json!({"supported": false, "permissionGranted": false}))
    } else {
        Err("Captura, overlay e foco nativos ainda não estão disponíveis neste sistema.".into())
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
