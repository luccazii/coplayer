use crate::campaign::{DraftTarget, Workspace};
use crate::storage::{self, PendingAttachment, StorageState};
use image::{ImageFormat, RgbaImage, imageops::FilterType};
use std::io::Cursor;
use tauri::{AppHandle, Manager};

fn clipboard_image_name() -> &'static str {
    crate::i18n::pick("Pasted image", "Imagem colada")
}
const MAX_DOWNSCALE_ATTEMPTS: u8 = 8;

fn open_clipboard() -> Result<arboard::Clipboard, String> {
    arboard::Clipboard::new().map_err(|error| {
        format!(
            "{}: {error}",
            crate::i18n::pick(
                "Could not access the clipboard",
                "Não foi possível acessar a área de transferência",
            )
        )
    })
}

fn read_text(clipboard: &mut arboard::Clipboard) -> Result<String, String> {
    match clipboard.get_text() {
        Ok(text) => Ok(text),
        Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
        Err(error) => Err(format!(
            "{}: {error}",
            crate::i18n::pick(
                "Could not read text from the clipboard",
                "Não foi possível ler o texto da área de transferência",
            )
        )),
    }
}

fn read_image(clipboard: &mut arboard::Clipboard) -> Result<Option<PendingAttachment>, String> {
    let image = match clipboard.get_image() {
        Ok(image) => image,
        Err(arboard::Error::ContentNotAvailable) => return Ok(None),
        Err(error) => {
            return Err(format!(
                "{}: {error}",
                crate::i18n::pick(
                    "Could not read image from the clipboard",
                    "Não foi possível ler a imagem da área de transferência",
                )
            ));
        }
    };
    let width = u32::try_from(image.width).map_err(|_| {
        crate::i18n::pick(
            "The pasted image is too large.",
            "A imagem colada é grande demais.",
        )
        .to_string()
    })?;
    let height = u32::try_from(image.height).map_err(|_| {
        crate::i18n::pick(
            "The pasted image is too large.",
            "A imagem colada é grande demais.",
        )
        .to_string()
    })?;
    let data = encode_image(width, height, image.bytes.as_ref())?;

    Ok(Some(PendingAttachment {
        name: clipboard_image_name().into(),
        data,
    }))
}

fn encode_image(width: u32, height: u32, bytes: &[u8]) -> Result<Vec<u8>, String> {
    encode_image_with_limit(width, height, bytes, storage::MAX_IMAGE_BYTES)
}

fn encode_image_with_limit(
    width: u32,
    height: u32,
    bytes: &[u8],
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err(
            crate::i18n::pick("The pasted image is empty.", "A imagem colada está vazia.").into(),
        );
    }

    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| {
            crate::i18n::pick(
                "The pasted image is too large.",
                "A imagem colada é grande demais.",
            )
            .to_string()
        })?;
    if bytes.len() != expected {
        return Err(crate::i18n::pick(
            "The pasted image is corrupted.",
            "A imagem colada está corrompida.",
        )
        .into());
    }

    let image = RgbaImage::from_raw(width, height, bytes.to_vec()).ok_or_else(|| {
        crate::i18n::pick(
            "The pasted image is corrupted.",
            "A imagem colada está corrompida.",
        )
        .to_string()
    })?;
    let mut current = fit_dimensions(image);
    let mut attempts = 0;

    loop {
        let data = encode_png(&current)?;
        if data.len() as u64 <= max_bytes {
            return Ok(data);
        }
        if attempts >= MAX_DOWNSCALE_ATTEMPTS {
            return Err(crate::i18n::pick(
                "The pasted image exceeds the 8 MiB limit.",
                "A imagem colada excede o limite de 8 MiB.",
            )
            .into());
        }

        let next = downscale(&current);
        if next.width() == current.width() && next.height() == current.height() {
            return Err(crate::i18n::pick(
                "The pasted image exceeds the 8 MiB limit.",
                "A imagem colada excede o limite de 8 MiB.",
            )
            .into());
        }

        current = next;
        attempts += 1;
    }
}

fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut cursor = Cursor::new(Vec::new());
    image
        .write_to(&mut cursor, ImageFormat::Png)
        .map_err(|error| {
            format!(
                "{}: {error}",
                crate::i18n::pick(
                    "Could not convert the pasted image",
                    "Não foi possível converter a imagem colada",
                )
            )
        })?;

    Ok(cursor.into_inner())
}

fn fit_dimensions(image: RgbaImage) -> RgbaImage {
    if image.width() <= storage::MAX_DIMENSION && image.height() <= storage::MAX_DIMENSION {
        return image;
    }
    let scale = f64::from(storage::MAX_DIMENSION) / f64::from(image.width().max(image.height()));

    scale_image(&image, scale)
}

fn downscale(image: &RgbaImage) -> RgbaImage {
    scale_image(image, 0.75)
}

fn scale_image(image: &RgbaImage, scale: f64) -> RgbaImage {
    let width = scaled_dimension(image.width(), scale);
    let height = scaled_dimension(image.height(), scale);

    image::imageops::resize(image, width, height, FilterType::Lanczos3)
}

fn scaled_dimension(value: u32, scale: f64) -> u32 {
    ((f64::from(value) * scale).round() as u32).max(1)
}

fn paste_image(app: &AppHandle, target: &DraftTarget) -> Result<Option<Workspace>, String> {
    let mut clipboard = open_clipboard()?;
    let Some(pending) = read_image(&mut clipboard)? else {
        return Ok(None);
    };
    let storage = app.state::<StorageState>();
    let mut store = storage.0.lock().map_err(|error| error.to_string())?;
    store.add_chat_capture(target, pending)?;

    Ok(Some(store.workspace()?))
}

#[tauri::command]
pub async fn clipboard_read_text() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| read_text(&mut open_clipboard()?))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn chat_paste_clipboard_image(
    app: AppHandle,
    target: DraftTarget,
) -> Result<Option<Workspace>, String> {
    super::worker(move || paste_image(&app, &target)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_clipboard_pixels_as_png() {
        let data = encode_image(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n");
        let decoded = image::load_from_memory(&data).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (2, 1));
    }

    #[test]
    fn scales_clipboard_images_to_the_storage_dimension_limit() {
        let width = storage::MAX_DIMENSION + 100;
        let pixels = vec![255u8; width as usize * 4];
        let data = encode_image(width, 1, &pixels).unwrap();
        let decoded = image::load_from_memory(&data).unwrap();
        assert_eq!(decoded.width(), storage::MAX_DIMENSION);
        assert_eq!(decoded.height(), 1);
    }

    #[test]
    fn downscales_clipboard_images_until_the_byte_limit_is_met() {
        let width = 64u32;
        let mut pixels = Vec::with_capacity((width * width * 4) as usize);
        for y in 0..width {
            for x in 0..width {
                let value = ((x * 37 + y * 71) % 256) as u8;
                pixels.extend_from_slice(&[value, value.wrapping_mul(3), 255 - value, 255]);
            }
        }
        let data = encode_image_with_limit(width, width, &pixels, 2048).unwrap();
        assert!(data.len() <= 2048);
        assert!(image::load_from_memory(&data).is_ok());
    }

    #[test]
    fn rejects_empty_or_malformed_clipboard_pixels() {
        assert!(encode_image(0, 1, &[]).is_err());
        assert!(encode_image(2, 2, &[0; 4]).is_err());
    }
}
