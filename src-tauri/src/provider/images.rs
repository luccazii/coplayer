use super::{Analysis, ProviderState};
use crate::storage::{self, Attachment, PendingAttachment, Source, StorageState};
use tauri::{AppHandle, Manager, State};

pub type ImageAttachment = Attachment;

#[tauri::command]
pub async fn provider_images(app: AppHandle) -> Result<Vec<ImageAttachment>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<StorageState>()
            .0
            .lock()
            .map_err(|e| e.to_string())?
            .list(Source::Import)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn provider_import_images(
    app: AppHandle,
    state: State<'_, ProviderState>,
) -> Result<Vec<ImageAttachment>, String> {
    let files = rfd::AsyncFileDialog::new()
        .set_title(crate::i18n::pick(
            "Select images for subscription proof",
            "Selecionar imagens para a prova de assinatura",
        ))
        .add_filter(
            crate::i18n::pick("Images", "Imagens"),
            &["png", "jpg", "jpeg"],
        )
        .pick_files()
        .await;
    let Some(files) = files else {
        return Ok(Vec::new());
    };

    let inner = state.inner.lock().await;
    if inner.status.analysis.as_ref().is_some_and(Analysis::active) {
        return Err(crate::i18n::pick(
            "Wait for the analysis to finish before changing attachments.",
            "Aguarde o fim da análise para alterar os anexos.",
        )
        .into());
    }

    tauri::async_runtime::spawn_blocking(move || {
        if files.len() > storage::MAX_ATTACHMENTS {
            return Err(crate::i18n::pick(
                "Up to 4 attachments are allowed.",
                "São permitidos até 4 anexos.",
            )
            .into());
        }

        let pending = files
            .into_iter()
            .map(|file| {
                Ok(PendingAttachment {
                    name: file.file_name(),
                    data: storage::read_image(file.path())?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;

        app.state::<StorageState>()
            .0
            .lock()
            .map_err(|e| e.to_string())?
            .add(Source::Import, pending)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn provider_remove_image(
    id: String,
    app: AppHandle,
    state: State<'_, ProviderState>,
) -> Result<(), String> {
    let inner = state.inner.lock().await;
    if inner.status.analysis.as_ref().is_some_and(Analysis::active) {
        return Err(crate::i18n::pick(
            "Cannot remove attachments during analysis.",
            "Não é possível remover anexos durante a análise.",
        )
        .into());
    }

    tauri::async_runtime::spawn_blocking(move || {
        app.state::<StorageState>()
            .0
            .lock()
            .map_err(|e| e.to_string())?
            .remove(Source::Import, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}
