use image::{ImageFormat, RgbaImage, imageops::FilterType};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    io::Cursor,
    os::windows::ffi::OsStringExt,
    path::Path,
    ptr::null_mut,
    sync::atomic::{AtomicI32, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
                DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, HMONITOR,
                MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
                MonitorFromWindow, RGBQUAD, ReleaseDC, SRCCOPY, SelectObject,
            },
        },
        Storage::Xps::PrintWindow,
        System::Threading::{
            AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{
                BringWindowToTop, EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW,
                GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
                IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow,
                SetWindowDisplayAffinity, SetWindowLongPtrW, ShowWindow, WDA_EXCLUDEFROMCAPTURE,
                WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            },
        },
    },
    core::BOOL,
};

const PW_RENDERFULLCONTENT: u32 = 0x0000_0002;

static LAST_EXTERNAL_PID: AtomicI32 = AtomicI32::new(0);

#[derive(Clone)]
struct EnumeratedWindow {
    hwnd: HWND,
    id: u32,
    pid: i32,
    title: String,
    app_name: String,
    width: f64,
    height: f64,
    rect: RECT,
}

fn current_pid() -> i32 {
    std::process::id() as i32
}

fn window_pid(hwnd: HWND) -> i32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };

    pid as i32
}

fn process_name(pid: i32) -> Option<String> {
    if pid <= 0 {
        return None;
    }

    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32) };
    if handle.is_null() {
        return None;
    }

    let mut buffer = vec![0u16; 1024];
    let mut len = buffer.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut len) };
    unsafe { CloseHandle(handle) };

    if ok == 0 || len == 0 {
        return None;
    }

    let path = OsString::from_wide(&buffer[..len as usize]);
    let name = Path::new(&path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|value| !value.trim().is_empty())?;

    Some(name)
}

fn window_title(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return "Janela sem título".to_string();
    }

    let mut buffer = vec![0u16; (len + 1) as usize];
    let copied = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    if copied <= 0 {
        return "Janela sem título".to_string();
    }

    let text = String::from_utf16_lossy(&buffer[..copied as usize]);
    if text.trim().is_empty() {
        "Janela sem título".to_string()
    } else {
        text
    }
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };

    hr == 0 && cloaked != 0
}

fn window_rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut rect as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if hr == 0 && rect.right > rect.left && rect.bottom > rect.top {
        return Some(rect);
    }

    if unsafe { GetWindowRect(hwnd, &mut rect) } != 0
        && rect.right > rect.left
        && rect.bottom > rect.top
    {
        return Some(rect);
    }

    None
}

fn window_scale(hwnd: HWND) -> f64 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi >= 48 {
        f64::from(dpi) / 96.0
    } else {
        1.0
    }
}

fn enumerate_windows() -> Vec<EnumeratedWindow> {
    struct Context {
        own_pid: i32,
        windows: Vec<EnumeratedWindow>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let context = unsafe { &mut *(lparam as *mut Context) };
        if unsafe { IsWindowVisible(hwnd) } == 0 || unsafe { IsIconic(hwnd) } != 0 {
            return 1;
        }

        let pid = window_pid(hwnd);
        if pid <= 0 || pid == context.own_pid {
            return 1;
        }

        let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        if (ex_style & WS_EX_TOOLWINDOW) != 0 && (ex_style & WS_EX_APPWINDOW) == 0 {
            return 1;
        }

        if is_cloaked(hwnd) {
            return 1;
        }

        let Some(rect) = window_rect(hwnd) else {
            return 1;
        };

        let scale = window_scale(hwnd);
        let width = f64::from(rect.right - rect.left) / scale;
        let height = f64::from(rect.bottom - rect.top) / scale;
        if width < 80.0 || height < 80.0 {
            return 1;
        }

        let app_name = process_name(pid).unwrap_or_else(|| "Aplicativo".to_string());
        let title = window_title(hwnd);
        context.windows.push(EnumeratedWindow {
            hwnd,
            id: hwnd as usize as u32,
            pid,
            title,
            app_name,
            width,
            height,
            rect,
        });

        1
    }

    let mut context = Context {
        own_pid: current_pid(),
        windows: Vec::new(),
    };
    unsafe {
        EnumWindows(Some(callback), (&mut context as *mut Context) as isize);
    }

    context.windows
}

fn window_json(window: &EnumeratedWindow) -> Value {
    json!({
        "id": window.id,
        "pid": window.pid,
        "title": window.title,
        "appName": window.app_name,
        "width": window.width,
        "height": window.height,
    })
}

fn record_foreground_external() -> Option<i32> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return None;
    }

    let pid = window_pid(hwnd);
    if pid > 0 && pid != current_pid() {
        LAST_EXTERNAL_PID.store(pid, Ordering::Release);
        return Some(pid);
    }

    None
}

fn resolve_frontmost() -> Value {
    if let Some(pid) = record_foreground_external() {
        let app_name = process_name(pid).unwrap_or_else(|| "Aplicativo".to_string());
        return json!({ "pid": pid, "appName": app_name });
    }

    let tracked = LAST_EXTERNAL_PID.load(Ordering::Acquire);
    if tracked > 0 && tracked != current_pid() {
        if let Some(app_name) = process_name(tracked) {
            return json!({ "pid": tracked, "appName": app_name });
        }
        LAST_EXTERNAL_PID.store(0, Ordering::Release);
    }

    json!({ "pid": null, "appName": null })
}

fn find_window(windows: &[EnumeratedWindow], request: &Value) -> Option<EnumeratedWindow> {
    let window_id = request.get("windowId").and_then(Value::as_u64)? as u32;
    let pid = request.get("pid").and_then(Value::as_i64)? as i32;

    windows
        .iter()
        .find(|window| window.id == window_id && window.pid == pid && window.pid != current_pid())
        .cloned()
}

fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        rcMonitor: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        rcWork: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        dwFlags: 0,
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
        Some(info)
    } else {
        None
    }
}

fn resolve_monitor(target: Option<&EnumeratedWindow>) -> HMONITOR {
    if let Some(window) = target {
        let monitor = unsafe { MonitorFromWindow(window.hwnd, MONITOR_DEFAULTTONEAREST) };
        if !monitor.is_null() {
            return monitor;
        }
    }

    unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) }
}

fn screen_bounds(request: &Value) -> Result<Value, String> {
    let windows = enumerate_windows();
    let target = find_window(&windows, request);
    let monitor = resolve_monitor(target.as_ref());
    let info = monitor_info(monitor).ok_or("Não foi possível obter a área visível do monitor.")?;
    let work = info.rcWork;
    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    let scale = if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }
        == 0
        && dpi_x >= 48
    {
        f64::from(dpi_x) / 96.0
    } else {
        1.0
    };

    Ok(json!({
        "x": f64::from(work.left),
        "y": f64::from(work.top),
        "width": f64::from(work.right - work.left),
        "height": f64::from(work.bottom - work.top),
        "scale": scale,
    }))
}

fn find_activation_target(pid: i32) -> Option<HWND> {
    struct Context {
        pid: i32,
        best_visible: Option<(HWND, i64)>,
        fallback_iconic: Option<HWND>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let context = unsafe { &mut *(lparam as *mut Context) };
        if unsafe { IsWindowVisible(hwnd) } == 0 || window_pid(hwnd) != context.pid {
            return 1;
        }

        let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        if (ex_style & WS_EX_TOOLWINDOW) != 0 && (ex_style & WS_EX_APPWINDOW) == 0 {
            return 1;
        }

        if unsafe { IsIconic(hwnd) } != 0 {
            if context.fallback_iconic.is_none() {
                context.fallback_iconic = Some(hwnd);
            }
            return 1;
        }

        if let Some(rect) = window_rect(hwnd) {
            let area = i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top);
            if context
                .best_visible
                .is_none_or(|(_, best_area)| area > best_area)
            {
                context.best_visible = Some((hwnd, area));
            }
        }

        1
    }

    let mut context = Context {
        pid,
        best_visible: None,
        fallback_iconic: None,
    };
    unsafe {
        EnumWindows(Some(callback), (&mut context as *mut Context) as isize);
    }

    context
        .best_visible
        .map(|(hwnd, _)| hwnd)
        .or(context.fallback_iconic)
}

fn activate_pid(request: &Value) -> Result<Value, String> {
    let pid = request
        .get("pid")
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .unwrap_or(0);
    if pid <= 0 || pid == current_pid() {
        return Err("Selecione uma janela externa ao Coplayer.".into());
    }

    let hwnd = find_activation_target(pid).ok_or(
        "O Windows não encontrou uma janela ativa do aplicativo selecionado. Verifique se ele continua aberto.",
    )?;

    if unsafe { IsIconic(hwnd) } != 0 {
        unsafe { ShowWindow(hwnd, SW_RESTORE) };
    }

    let fg = unsafe { GetForegroundWindow() };
    let fg_thread = if fg.is_null() {
        0
    } else {
        unsafe { GetWindowThreadProcessId(fg, null_mut()) }
    };
    let current_thread = unsafe { GetCurrentThreadId() };
    let attached = fg_thread != 0
        && fg_thread != current_thread
        && unsafe { AttachThreadInput(current_thread, fg_thread, 1) } != 0;

    unsafe {
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
    }

    if attached {
        unsafe { AttachThreadInput(current_thread, fg_thread, 0) };
    }

    Ok(json!({ "activated": true }))
}

fn capture_dib_pixels(
    width: i32,
    height: i32,
    draw: impl FnOnce(*mut std::ffi::c_void) -> bool,
) -> Result<Vec<u8>, String> {
    if width <= 0 || height <= 0 {
        return Err("Dimensões de captura inválidas.".into());
    }

    let screen_dc = unsafe { GetDC(null_mut()) };
    if screen_dc.is_null() {
        return Err("Não foi possível acessar o contexto gráfico do Windows.".into());
    }

    let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
    if mem_dc.is_null() {
        unsafe { ReleaseDC(null_mut(), screen_dc) };
        return Err("Não foi possível criar o buffer de captura.".into());
    }

    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let info = BITMAPINFO {
        bmiHeader: header,
        bmiColors: [RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        }],
    };
    let mut bits: *mut std::ffi::c_void = null_mut();
    let bitmap =
        unsafe { CreateDIBSection(screen_dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0) };
    if bitmap.is_null() || bits.is_null() {
        unsafe {
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);
        }
        return Err("Não foi possível alocar imagem para captura.".into());
    }

    let previous = unsafe { SelectObject(mem_dc, bitmap) };
    let ok = draw(mem_dc);
    let byte_len = (width as usize) * (height as usize) * 4;
    let pixels = if ok {
        let slice = unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), byte_len) };
        let mut rgba = Vec::with_capacity(byte_len);
        for chunk in slice.as_chunks::<4>().0 {
            rgba.push(chunk[2]);
            rgba.push(chunk[1]);
            rgba.push(chunk[0]);
            rgba.push(255);
        }
        Some(rgba)
    } else {
        None
    };

    unsafe {
        SelectObject(mem_dc, previous);
        DeleteObject(bitmap);
        DeleteDC(mem_dc);
        ReleaseDC(null_mut(), screen_dc);
    }

    pixels.ok_or_else(|| "O Windows não retornou uma imagem para a captura.".to_string())
}

fn capture_screen_rect(rect: RECT) -> Result<Vec<u8>, String> {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;

    capture_dib_pixels(width, height, |mem_dc| {
        let screen_dc = unsafe { GetDC(null_mut()) };
        if screen_dc.is_null() {
            return false;
        }
        let ok = unsafe {
            BitBlt(
                mem_dc, 0, 0, width, height, screen_dc, rect.left, rect.top, SRCCOPY,
            )
        } != 0;
        unsafe { ReleaseDC(null_mut(), screen_dc) };

        ok
    })
}

fn is_all_black(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0)
}

fn capture_window_pixels(
    window: &EnumeratedWindow,
    window_only: bool,
) -> Result<(u32, u32, Vec<u8>), String> {
    let rect = window_rect(window.hwnd).unwrap_or(window.rect);
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;

    let printed = capture_dib_pixels(width, height, |mem_dc| unsafe {
        PrintWindow(window.hwnd, mem_dc, PW_RENDERFULLCONTENT) != 0
    });

    let rgba = match printed {
        Ok(pixels) if !is_all_black(&pixels) => pixels,
        _ if window_only => return Err("Captura isolada da janela indisponível.".into()),
        _ => capture_screen_rect(rect)?,
    };

    Ok((width as u32, height as u32, rgba))
}

fn capture(request: &Value) -> Result<Value, String> {
    let mode = request
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("window");
    let path = request
        .get("path")
        .and_then(Value::as_str)
        .ok_or("Destino da captura ausente.")?;
    let max_dimension = request
        .get("maxDimension")
        .and_then(Value::as_u64)
        .unwrap_or(1920) as u32;
    let max_bytes = request
        .get("maxBytes")
        .and_then(Value::as_u64)
        .unwrap_or(8 * 1024 * 1024) as usize;

    let windows = enumerate_windows();
    let (width, height, rgba) = if mode == "display" {
        let hint = find_window(&windows, request);
        let monitor = resolve_monitor(hint.as_ref());
        let info = monitor_info(monitor)
            .ok_or("Nenhum monitor disponível foi encontrado para captura.")?;
        let rect = info.rcMonitor;
        let rgba = capture_screen_rect(rect)?;
        (
            (rect.right - rect.left) as u32,
            (rect.bottom - rect.top) as u32,
            rgba,
        )
    } else {
        let selected = find_window(&windows, request).ok_or(
            "A janela selecionada não está mais disponível. Atualize a lista e selecione novamente.",
        )?;
        capture_window_pixels(&selected, request["windowOnly"] == true)?
    };

    let image =
        RgbaImage::from_raw(width, height, rgba).ok_or("Falha ao montar imagem capturada.")?;
    let resized = if width > max_dimension || height > max_dimension {
        let longest = width.max(height) as f64;
        let ratio = f64::from(max_dimension) / longest;
        let target_w = ((f64::from(width) * ratio).round() as u32).max(1);
        let target_h = ((f64::from(height) * ratio).round() as u32).max(1);
        image::imageops::resize(&image, target_w, target_h, FilterType::Triangle)
    } else {
        image
    };

    let mut png = Vec::new();
    resized
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|_| "Não foi possível codificar a captura em PNG.".to_string())?;
    if png.len() > max_bytes {
        return Err("A captura excede o limite de 8 MiB.".into());
    }

    std::fs::write(path, &png)
        .map_err(|_| "Não foi possível salvar a captura local.".to_string())?;

    Ok(json!({
        "width": resized.width(),
        "height": resized.height(),
    }))
}

pub(super) fn request(request: Value) -> Result<Value, String> {
    let action = request
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default();

    match action {
        "status" | "permission" => Ok(json!({
            "supported": true,
            "permissionGranted": true,
        })),
        "observe" => {
            let _ = record_foreground_external();
            Ok(json!({ "observing": true }))
        }
        "frontmost" => Ok(resolve_frontmost()),
        "hide" => Ok(json!({ "hidden": true })),
        "unhide" => Ok(json!({ "visible": true })),
        "screen" => screen_bounds(&request),
        "activate" => activate_pid(&request),
        "windows" => {
            let windows: Vec<Value> = enumerate_windows().iter().map(window_json).collect();
            Ok(json!({ "windows": windows }))
        }
        "resolveTarget" => {
            let requested_pid = request
                .get("pid")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .or_else(|| {
                    resolve_frontmost()
                        .get("pid")
                        .and_then(Value::as_i64)
                        .and_then(|value| i32::try_from(value).ok())
                });
            let windows: Vec<Value> = enumerate_windows().iter().map(window_json).collect();

            Ok(json!({
                "windows": windows,
                "frontmostPid": requested_pid,
            }))
        }
        "capture" => capture(&request),
        _ => Err("Operação de plataforma desconhecida.".into()),
    }
}

pub(super) fn configure_icon(
    icon: &tauri::WebviewWindow,
    panel: &tauri::WebviewWindow,
) -> tauri::Result<()> {
    let panel_hwnd = panel.hwnd()?.0;
    let icon_hwnd = icon.hwnd()?.0;

    unsafe {
        // Exclude both Coplayer surfaces from Windows capture APIs.
        let _ = SetWindowDisplayAffinity(panel_hwnd, WDA_EXCLUDEFROMCAPTURE);
        let _ = SetWindowDisplayAffinity(icon_hwnd, WDA_EXCLUDEFROMCAPTURE);

        // Prevent the floating icon from stealing game focus or showing in Alt-Tab.
        let style = GetWindowLongPtrW(icon_hwnd, GWL_EXSTYLE);
        let updated = style | (WS_EX_NOACTIVATE as isize) | (WS_EX_TOOLWINDOW as isize);
        SetWindowLongPtrW(icon_hwnd, GWL_EXSTYLE, updated);
    }

    Ok(())
}
