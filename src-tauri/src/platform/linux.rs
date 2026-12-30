//! X11/XWayland window targeting, activation and isolated capture.
use super::WindowTarget;
use crate::i18n::pick;
use serde_json::{Value, json};
use x11rb::{
    connection::Connection,
    protocol::{composite::ConnectionExt as _, xproto::*},
    rust_connection::RustConnection,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) fn overlay_session_available() -> bool {
    x11_session() && x11rb::connect(None).is_ok()
}

fn x11_session() -> bool {
    if let Ok(backend) = std::env::var("GDK_BACKEND") {
        return backend == "x11";
    }

    std::env::var_os("WAYLAND_DISPLAY").is_none()
        && std::env::var("XDG_SESSION_TYPE").as_deref() != Ok("wayland")
}

fn atom(c: &RustConnection, name: &str) -> Result<u32> {
    Ok(c.intern_atom(false, name.as_bytes())?.reply()?.atom)
}

fn property(c: &RustConnection, window: u32, name: &str) -> Result<GetPropertyReply> {
    Ok(
        c.get_property(false, window, atom(c, name)?, AtomEnum::ANY, 0, 4096)?
            .reply()?,
    )
}

fn number(c: &RustConnection, window: u32, name: &str) -> Result<u32> {
    property(c, window, name)?
        .value32()
        .and_then(|mut values| values.next())
        .ok_or_else(|| {
            format!(
                "{}: {name}",
                pick("Missing X11 property", "Propriedade X11 ausente")
            )
            .into()
        })
}

fn window_target(c: &RustConnection, id: u32) -> Result<WindowTarget> {
    let pid = number(c, id, "_NET_WM_PID")?;
    if pid == 0 || pid == std::process::id() || pid > i32::MAX as u32 {
        return Err(pick(
            "Window has no eligible process.",
            "Janela sem processo elegível.",
        )
        .into());
    }

    let attributes = c.get_window_attributes(id)?.reply()?;
    if attributes.map_state != MapState::VIEWABLE {
        return Err(pick("Window is not visible.", "Janela não visível.").into());
    }

    let geometry = c.get_geometry(id)?.reply()?;
    let name = property(c, id, "_NET_WM_NAME")?;
    let name = if name.value.is_empty() {
        property(c, id, "WM_NAME")?
    } else {
        name
    };
    let class = property(c, id, "WM_CLASS")?;
    let app_name = class
        .value
        .split(|&byte| byte == 0)
        .next()
        .unwrap_or_default();

    Ok(WindowTarget {
        id,
        pid: pid as i32,
        title: String::from_utf8_lossy(&name.value).into_owned(),
        app_name: String::from_utf8_lossy(app_name).into_owned(),
        width: geometry.width.into(),
        height: geometry.height.into(),
    })
}

fn windows(c: &RustConnection, root: u32) -> Result<Vec<WindowTarget>> {
    let list = property(c, root, "_NET_CLIENT_LIST")?;
    let ids = list.value32().ok_or_else(|| {
        pick(
            "The compositor did not publish an X11 window list.",
            "O compositor não anuncia a lista de janelas X11.",
        )
    })?;

    Ok(ids.filter_map(|id| window_target(c, id).ok()).collect())
}

fn verify_pid(target: &WindowTarget, expected: Option<i64>) -> Result<()> {
    if Some(i64::from(target.pid)) != expected {
        return Err(pick(
            "The window changed process. Select it again.",
            "A janela mudou de processo. Selecione novamente.",
        )
        .into());
    }

    Ok(())
}

fn verify(c: &RustConnection, request: &Value) -> Result<WindowTarget> {
    let id = request["windowId"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| pick("Invalid window.", "Janela inválida."))?;
    let target = window_target(c, id)?;
    verify_pid(&target, request["pid"].as_i64())?;

    Ok(target)
}

fn check_composite(c: &RustConnection) -> Result<()> {
    let version = c.composite_query_version(0, 4)?.reply()?;
    if version.major_version == 0 && version.minor_version < 2 {
        return Err(pick(
            "Composite 0.2 is unavailable.",
            "Composite 0.2 indisponível.",
        )
        .into());
    }

    Ok(())
}

fn capture(c: &RustConnection, screen: usize, target: &WindowTarget, path: &str) -> Result<()> {
    check_composite(c)?;

    // Name a window redirected by the compositor without changing its rendering.
    let pixmap = c.generate_id()?;
    c.composite_name_window_pixmap(target.id, pixmap)?
        .check()
        .map_err(|error| {
            format!(
                "{} ({error})",
                pick(
                    "Could not isolate the selected window. Keep it visible and check desktop compositing.",
                    "Não foi possível isolar a janela selecionada. Mantenha-a visível e confira a composição da área de trabalho.",
                )
            )
        })?;
    let geometry = c.get_geometry(pixmap)?.reply()?;
    let width = u32::from(geometry.width);
    let height = u32::from(geometry.height);
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 33_554_432 {
        return Err(pick(
            "The native image dimensions are out of range.",
            "As dimensões nativas da imagem estão fora do limite.",
        )
        .into());
    }

    let attributes = c.get_window_attributes(target.id)?.reply()?;
    let visual = c.setup().roots[screen]
        .allowed_depths
        .iter()
        .flat_map(|depth| &depth.visuals)
        .find(|visual| visual.visual_id == attributes.visual)
        .ok_or_else(|| pick("Unknown X11 visual.", "Visual X11 desconhecido."))?;
    let format = c
        .setup()
        .pixmap_formats
        .iter()
        .find(|format| format.depth == geometry.depth)
        .ok_or_else(|| {
            pick(
                "Unknown X11 pixel format.",
                "Formato de pixels X11 desconhecido.",
            )
        })?;
    if format.bits_per_pixel != 32
        || visual.red_mask != 0xff0000
        || visual.green_mask != 0xff00
        || visual.blue_mask != 0xff
    {
        return Err(pick(
            "This X11 pixel format is unsupported.",
            "Este formato de pixels X11 não é compatível.",
        )
        .into());
    }

    let reply = c
        .get_image(
            ImageFormat::Z_PIXMAP,
            pixmap,
            0,
            0,
            geometry.width,
            geometry.height,
            u32::MAX,
        )?
        .reply()?;
    let rgb = decode_pixels(
        &reply.data,
        width,
        height,
        c.setup().image_byte_order == ImageOrder::LSB_FIRST,
    )?;
    let image = image::RgbImage::from_raw(width, height, rgb)
        .ok_or_else(|| pick("Invalid image.", "Imagem inválida."))?;
    let image = image::DynamicImage::ImageRgb8(image);
    let limit = crate::storage::MAX_DIMENSION;
    let image = if width > limit || height > limit {
        image.resize(limit, limit, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    image.save_with_format(path, image::ImageFormat::Png)?;

    // The short-lived connection releases the pixmap on success and error.
    Ok(())
}

fn decode_pixels(data: &[u8], width: u32, height: u32, little_endian: bool) -> Result<Vec<u8>> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > 33_554_432 || data.len() as u64 != pixels * 4 {
        return Err(pick("Invalid pixel buffer size.", "Tamanho de pixels inválido.").into());
    }

    let mut output = Vec::with_capacity(pixels as usize * 3);
    for bytes in data.as_chunks::<4>().0 {
        if little_endian {
            output.extend_from_slice(&[bytes[2], bytes[1], bytes[0]]);
        } else {
            output.extend_from_slice(&bytes[1..4]);
        }
    }

    Ok(output)
}

fn activate(c: &RustConnection, root: u32, selected: &WindowTarget) -> Result<()> {
    let active = atom(c, "_NET_ACTIVE_WINDOW")?;
    let event = ClientMessageEvent::new(32, selected.id, active, [2, x11rb::CURRENT_TIME, 0, 0, 0]);
    c.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?
    .check()?;
    c.flush()?;

    for _ in 0..20 {
        if number(c, root, "_NET_ACTIVE_WINDOW").ok() == Some(selected.id) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    Err(pick(
        "The compositor did not confirm focus return.",
        "O compositor não confirmou o retorno de foco.",
    )
    .into())
}

pub(super) fn window_center(target: &WindowTarget) -> Option<(f64, f64)> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let live = window_target(&connection, target.id).ok()?;
    verify_pid(&live, Some(i64::from(target.pid))).ok()?;

    let root = connection.setup().roots[screen].root;
    let position = connection
        .translate_coordinates(live.id, root, 0, 0)
        .ok()?
        .reply()
        .ok()?;

    Some((
        f64::from(position.dst_x) + live.width / 2.0,
        f64::from(position.dst_y) + live.height / 2.0,
    ))
}

fn check_window_mode(request: &Value) -> Result<()> {
    if request["mode"] != "window" {
        return Err(pick(
            "Linux capture requires a game window.",
            "A captura no Linux exige uma janela do jogo.",
        )
        .into());
    }

    Ok(())
}

pub(super) fn request(request: Value) -> std::result::Result<Value, String> {
    execute(&request).map_err(|error| format!("X11/XWayland: {error}"))
}

fn execute(request: &Value) -> Result<Value> {
    if !x11_session() {
        return if request["action"] == "status" {
            Ok(json!({"supported": false, "permissionGranted": false}))
        } else {
            Err(pick(
                "Start Coplayer with the launcher in an X11/XWayland session.",
                "Abra o Coplayer pelo inicializador em uma sessão X11/XWayland.",
            )
            .into())
        };
    }

    let connection = x11rb::connect(None);
    if request["action"] == "status" {
        let ready = connection
            .as_ref()
            .is_ok_and(|(c, _)| check_composite(c).is_ok());

        return Ok(json!({"supported": connection.is_ok(), "permissionGranted": ready}));
    }

    let (c, screen) = connection?;
    let root = c.setup().roots[screen].root;

    match request["action"].as_str().unwrap_or_default() {
        "windows" | "resolveTarget" => Ok(json!({"windows": windows(&c, root)?})),
        "permission" => {
            check_composite(&c)?;

            Ok(json!({}))
        }
        "frontmost" => {
            let window = number(&c, root, "_NET_ACTIVE_WINDOW")
                .ok()
                .and_then(|id| window_target(&c, id).ok());
            let pid = window.as_ref().map(|window| window.pid);

            Ok(json!({"pid": pid, "window": window}))
        }
        "capture" => {
            check_window_mode(request)?;
            let selected = verify(&c, request)?;
            let path = request["path"]
                .as_str()
                .ok_or_else(|| pick("Missing capture path.", "Caminho de captura ausente."))?;
            capture(&c, screen, &selected, path)?;

            Ok(json!({}))
        }
        "activate" => {
            let selected = verify(&c, request)?;
            activate(&c, root, &selected)?;

            Ok(json!({}))
        }
        _ => Err(pick(
            "Unsupported platform operation.",
            "Operação de plataforma indisponível.",
        )
        .into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an explicitly selected synthetic X11 window"]
    fn captures_explicit_synthetic_window() {
        let id = std::env::var("COPLAYER_TEST_WINDOW_ID")
            .unwrap()
            .parse()
            .unwrap();
        let path = std::env::var("COPLAYER_TEST_CAPTURE_PATH").unwrap();
        let (connection, screen) = x11rb::connect(None).unwrap();
        let selected = window_target(&connection, id).unwrap();
        capture(&connection, screen, &selected, &path).unwrap();
        let captured = image::open(path).unwrap();

        assert_eq!(f64::from(captured.width()), selected.width);
        assert_eq!(f64::from(captured.height()), selected.height);
    }

    #[test]
    fn pixels_handle_byte_order_and_ignore_alpha() {
        assert_eq!(decode_pixels(&[3, 2, 1, 0], 1, 1, true).unwrap(), [1, 2, 3]);
        assert_eq!(
            decode_pixels(&[0, 1, 2, 3], 1, 1, false).unwrap(),
            [1, 2, 3]
        );
    }

    #[test]
    fn rejects_truncated_and_oversized_images() {
        assert!(decode_pixels(&[0; 3], 1, 1, true).is_err());
        assert!(decode_pixels(&[], u32::MAX, u32::MAX, true).is_err());
        assert!(decode_pixels(&[], 0, 0, true).is_err());
    }

    #[test]
    fn capture_requires_window_mode() {
        assert!(check_window_mode(&json!({"mode": "display"})).is_err());
        assert!(check_window_mode(&json!({})).is_err());
        assert!(check_window_mode(&json!({"mode": "window"})).is_ok());
    }

    #[test]
    fn stale_window_pid_cannot_activate_or_capture() {
        let window = WindowTarget {
            id: 19,
            pid: 102,
            title: "Synthetic window".into(),
            app_name: "Synthetic".into(),
            width: 640.0,
            height: 400.0,
        };

        assert!(verify_pid(&window, Some(102)).is_ok());
        assert!(verify_pid(&window, Some(103)).is_err());
        assert!(verify_pid(&window, None).is_err());
    }
}
