//! Local attachment ownership. No platform or provider API belongs in this module.
mod campaigns;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) mod configuration_proposals;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) mod conversations;
mod fork;
pub(crate) mod imports;
mod memory;
mod messages;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) mod sessions;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod sharing;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) mod strategy;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod timeline;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) mod updates;
use crate::i18n::{Locale, pick};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits};
pub(crate) use messages::PreparedAnalysis;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) use sharing::CaptureRead;
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const MAX_ATTACHMENTS: usize = 4;
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: u64 = 24 * 1024 * 1024;
pub const MAX_DIMENSION: u32 = 4096;

#[derive(Clone, Copy)]
pub enum Source {
    Capture,
    Import,
}
impl Source {
    fn value(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Import => "import",
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub created_at_ms: i64,
    pub available: bool,
    pub preview_data_url: String,
}

pub struct PendingAttachment {
    pub name: String,
    pub data: Vec<u8>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterPreferences {
    pub auto_check: bool,
    pub include_prereleases: bool,
}

impl Default for UpdaterPreferences {
    fn default() -> Self {
        Self {
            auto_check: true,
            include_prereleases: true,
        }
    }
}

pub struct StorageState(pub Mutex<Store>);
pub struct Store {
    connection: Connection,
    root: PathBuf,
    directory: PathBuf,
}

fn failure(error: impl std::fmt::Display) -> String {
    format!(
        "{}: {error}",
        pick("Local storage failure", "Falha no armazenamento local")
    )
}
pub fn private_directory(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(failure)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(failure)?;
    }
    Ok(())
}
fn private_file(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(failure)?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn create_attachment_file(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    options.open(path).map_err(failure)
}
pub fn identifier() -> String {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "attachment-{time}-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}
fn valid_id(id: &str) -> bool {
    id.starts_with("attachment-")
        && id.len() < 100
        && id[11..].bytes().all(|c| c.is_ascii_digit() || c == b'-')
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Bounded reads also reject symlinks and files changed during the read.
pub fn read_image(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| pick("Image unavailable.", "Imagem indisponível.").to_string())?;
    if !metadata.file_type().is_file() || metadata.len() == 0 || metadata.len() > MAX_IMAGE_BYTES {
        return Err(pick(
            "Select a PNG or JPEG file up to 8 MiB.",
            "Selecione um arquivo PNG ou JPEG de até 8 MiB.",
        )
        .into());
    }

    let mut bytes = Vec::new();
    File::open(path)
        .map_err(failure)?
        .take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(failure)?;

    if bytes.len() as u64 != metadata.len() {
        return Err(pick(
            "The image changed while being read; select it again.",
            "A imagem mudou durante a leitura; selecione novamente.",
        )
        .into());
    }

    Ok(bytes)
}

fn validate(data: &[u8]) -> Result<(&'static str, u32, u32), String> {
    if data.is_empty() || data.len() as u64 > MAX_IMAGE_BYTES {
        return Err(pick(
            "Each image must be up to 8 MiB.",
            "Cada imagem deve ter até 8 MiB.",
        )
        .into());
    }

    let format = image::guess_format(data).map_err(|_| {
        pick("Invalid PNG or JPEG image.", "Imagem PNG ou JPEG inválida.").to_string()
    })?;
    let mime = match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpeg => "image/jpeg",
        _ => {
            return Err(pick(
                "Only PNG and JPEG images are accepted.",
                "Somente PNG e JPEG são aceitos.",
            )
            .into());
        }
    };

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(256 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| {
        pick(
            "Invalid image or larger than 4096 pixels per side.",
            "Imagem inválida ou acima de 4096 pixels por lado.",
        )
        .to_string()
    })?;

    Ok((mime, image.width(), image.height()))
}

impl Store {
    pub fn open(root: &Path) -> Result<Self, String> {
        private_directory(root)?;
        let directory = root.join("attachments");
        private_directory(&directory)?;

        let database = root.join("coplayer.sqlite3");
        let mut connection = Connection::open(&database).map_err(failure)?;
        private_file(&database)?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(failure)?;
        connection.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = FULL; PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;").map_err(failure)?;

        let version: u32 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(failure)?;
        if version > 19 {
            return Err(pick(
                "This database was created by a newer version of Coplayer.",
                "Este banco foi criado por uma versão mais recente do Coplayer.",
            )
            .into());
        }

        if version == 0 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("schema.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 2 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("campaigns.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 3 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("messages.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 4 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("analyses.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 5 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("memory.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 6 {
            // SQLite only changes foreign key enforcement outside a transaction.
            // Any failure drops the transaction and this unopened store's connection.
            connection
                .execute_batch("PRAGMA foreign_keys = OFF")
                .map_err(failure)?;
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("games.sql"))
                .map_err(failure)?;

            if tx
                .prepare("PRAGMA foreign_key_check")
                .map_err(failure)?
                .exists([])
                .map_err(failure)?
            {
                return Err(pick(
                    "Invalid references during campaign migration.",
                    "Vínculos inválidos na migração das campanhas.",
                )
                .into());
            }

            tx.commit().map_err(failure)?;
            connection
                .execute_batch("PRAGMA foreign_keys = ON")
                .map_err(failure)?;
        }

        if version < 7 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("knowledge.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 8 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("settings.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 9 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("providers.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 10 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("capture_memory.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 11 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("mcp_memory.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 12 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch("ALTER TABLE attachments ADD COLUMN mcp_capture INTEGER NOT NULL DEFAULT 0 CHECK(mcp_capture IN (0,1));
                              PRAGMA user_version = 12;").map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 13 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("game_sessions.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 14 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("conversations.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 15 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("imports.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 16 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("strategy.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 17 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("locale.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 18 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("updater.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        if version < 19 {
            let tx = connection.transaction().map_err(failure)?;
            tx.execute_batch(include_str!("citations.sql"))
                .map_err(failure)?;
            tx.commit().map_err(failure)?;
        }

        let store = Self {
            connection,
            root: root.to_path_buf(),
            directory,
        };

        if let Ok(Some(saved_locale)) = store.locale() {
            crate::i18n::set_current(saved_locale);
        }

        store
            .connection
            .execute(
                "UPDATE chat_analyses
                 SET status='cancelled',
                     detail=?1,
                     citation_status=CASE WHEN citation_status='pending' THEN 'not_applicable' ELSE citation_status END
                 WHERE status='pending'",
                [pick(
                    "App closed before completion. The message was not resent.",
                    "Aplicativo encerrado antes da conclusão. A mensagem não foi reenviada.",
                )],
            )
            .map_err(failure)?;

        store.recover_files()?;

        let staging = root.join("staging");
        private_directory(&staging)?;
        for entry in fs::read_dir(&staging).map_err(failure)? {
            let entry = entry.map_err(failure)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type().map_err(failure)?.is_file()
                && name.strip_suffix(".png").is_some_and(valid_id)
            {
                fs::remove_file(entry.path()).map_err(failure)?;
            }
        }

        Ok(store)
    }

    pub fn root_dir(&self) -> &Path {
        &self.root
    }

    pub fn locale(&self) -> Result<Option<Locale>, String> {
        let raw: Option<String> = self
            .connection
            .query_row(
                "SELECT locale FROM app_settings WHERE singleton = 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(failure)?
            .flatten();

        Ok(raw.as_deref().and_then(Locale::from_str_code))
    }

    pub fn set_locale(&mut self, locale: Locale) -> Result<(), String> {
        self.connection
            .execute(
                "INSERT INTO app_settings (singleton, locale) VALUES (1, ?1)
                 ON CONFLICT(singleton) DO UPDATE SET locale = excluded.locale",
                [locale.as_str()],
            )
            .map_err(failure)?;

        Ok(())
    }

    pub fn updater_preferences(&self) -> Result<UpdaterPreferences, String> {
        let row: Option<(i64, i64)> = self
            .connection
            .query_row(
                "SELECT auto_check_updates, include_prereleases FROM app_settings WHERE singleton = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(failure)?;

        let Some((auto_check, include_prereleases)) = row else {
            return Ok(UpdaterPreferences::default());
        };

        Ok(UpdaterPreferences {
            auto_check: auto_check != 0,
            include_prereleases: include_prereleases != 0,
        })
    }

    pub fn set_updater_preferences(
        &mut self,
        preferences: UpdaterPreferences,
    ) -> Result<UpdaterPreferences, String> {
        let auto_check = i64::from(preferences.auto_check);
        let include_prereleases = i64::from(preferences.include_prereleases);

        self.connection
            .execute(
                "INSERT INTO app_settings (singleton, auto_check_updates, include_prereleases)
                 VALUES (1, ?1, ?2)
                 ON CONFLICT(singleton) DO UPDATE SET
                   auto_check_updates = excluded.auto_check_updates,
                   include_prereleases = excluded.include_prereleases",
                params![auto_check, include_prereleases],
            )
            .map_err(failure)?;

        self.updater_preferences()
    }

    fn path(&self, id: &str, mime: &str) -> Result<PathBuf, String> {
        if !valid_id(id) {
            return Err(pick("Invalid attachment ID.", "Identificador de anexo inválido.").into());
        }

        let extension = match mime {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            _ => {
                return Err(
                    pick("Invalid attachment format.", "Formato de anexo inválido.").into(),
                );
            }
        };

        Ok(self.directory.join(format!("{id}.{extension}")))
    }

    // Deletion intent is committed before unlink. Crashes never resurrect an attachment.
    // Only this store's generated names are eligible for orphan cleanup.
    fn recover_files(&self) -> Result<(), String> {
        for entry in fs::read_dir(&self.directory).map_err(failure)? {
            let entry = entry.map_err(failure)?;
            if !entry.file_type().map_err(failure)?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = name
                .strip_suffix(".png")
                .or_else(|| name.strip_suffix(".jpg"))
            else {
                continue;
            };
            if !valid_id(id) {
                continue;
            }
            let live: bool = self
                .connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM attachments WHERE id = ?1 AND deleted = 0)",
                    [id],
                    |row| row.get(0),
                )
                .map_err(failure)?;
            if !live {
                fs::remove_file(entry.path()).map_err(failure)?;
            }
        }
        Ok(())
    }

    fn rows(&self, source: Source) -> Result<Vec<(Attachment, String)>, String> {
        self.scoped_rows(Some(source), None, None)
    }

    fn scoped_rows(
        &self,
        source: Option<Source>,
        chat_id: Option<&str>,
        message_id: Option<&str>,
    ) -> Result<Vec<(Attachment, String)>, String> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, mime, byte_count, width, height, created_at_ms, sha256 FROM attachments WHERE (?1 IS NULL OR source = ?1) AND owner_chat_id IS ?2 AND message_id IS ?3 AND (mcp_capture=0 OR ?3 IS NOT NULL) AND deleted = 0 ORDER BY created_at_ms, rowid"
        ).map_err(failure)?;
        statement
            .query_map(
                params![source.map(Source::value), chat_id, message_id],
                |row| {
                    Ok((
                        Attachment {
                            id: row.get(0)?,
                            name: row.get(1)?,
                            mime: row.get(2)?,
                            bytes: u64::from(row.get::<_, u32>(3)?),
                            width: row.get(4)?,
                            height: row.get(5)?,
                            created_at_ms: row.get(6)?,
                            available: false,
                            preview_data_url: String::new(),
                        },
                        row.get(7)?,
                    ))
                },
            )
            .map_err(failure)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failure)
    }

    fn verified_bytes(&self, attachment: &Attachment, expected: &str) -> Result<Vec<u8>, String> {
        let bytes = read_image(&self.path(&attachment.id, &attachment.mime)?)?;
        if bytes.len() as u64 != attachment.bytes || digest(&bytes) != expected {
            return Err(pick(
                "The attachment file changed; remove and import it again.",
                "O arquivo do anexo foi alterado; remova e importe novamente.",
            )
            .into());
        }
        Ok(bytes)
    }

    pub fn list(&self, source: Source) -> Result<Vec<Attachment>, String> {
        self.previews(self.rows(source)?)
    }

    fn previews(&self, rows: Vec<(Attachment, String)>) -> Result<Vec<Attachment>, String> {
        rows.into_iter()
            .map(|(mut attachment, hash)| {
                if let Ok(bytes) = self.verified_bytes(&attachment, &hash) {
                    attachment.available = true;
                    attachment.preview_data_url =
                        format!("data:{};base64,{}", attachment.mime, STANDARD.encode(bytes));
                }
                Ok(attachment)
            })
            .collect()
    }

    pub fn add(
        &mut self,
        source: Source,
        pending: Vec<PendingAttachment>,
    ) -> Result<Vec<Attachment>, String> {
        self.add_scoped(source, None, pending, false, None)
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn add_mcp_capture(
        &mut self,
        campaign: &str,
        pending: PendingAttachment,
    ) -> Result<Attachment, String> {
        let target = self.selected_draft()?;
        if target.campaign_id != campaign {
            return Err(pick("The active campaign changed.", "A campanha ativa mudou.").into());
        }

        self.check_scope(campaign)?;

        self.add_scoped(
            Source::Capture,
            Some(&target.chat_id),
            vec![pending],
            true,
            None,
        )?
        .pop()
        .ok_or_else(|| pick("Capture unavailable.", "Captura indisponível.").into())
    }

    fn add_scoped(
        &mut self,
        source: Source,
        chat_id: Option<&str>,
        pending: Vec<PendingAttachment>,
        mcp_capture: bool,
        import: Option<&imports::Import>,
    ) -> Result<Vec<Attachment>, String> {
        let existing = if mcp_capture {
            Vec::new()
        } else {
            self.scoped_rows(
                if chat_id.is_some() {
                    None
                } else {
                    Some(source)
                },
                chat_id,
                None,
            )?
        };

        if existing.len() + pending.len() > MAX_ATTACHMENTS {
            return Err(pick(
                "Up to 4 attachments are allowed; remove one before continuing.",
                "São permitidos até 4 anexos; remova um antes de continuar.",
            )
            .into());
        }

        let mut total: u64 = existing.iter().map(|(item, _)| item.bytes).sum();
        let mut prepared = Vec::new();
        for item in pending {
            total = total.saturating_add(item.data.len() as u64);
            if total > MAX_TOTAL_BYTES {
                return Err(pick(
                    "Attachments must total at most 24 MiB.",
                    "Os anexos devem somar no máximo 24 MiB.",
                )
                .into());
            }
            let (mime, width, height) = validate(&item.data)?;
            let attachment = Attachment {
                id: identifier(),
                name: item.name.chars().take(240).collect(),
                mime: mime.into(),
                bytes: item.data.len() as u64,
                width,
                height,
                created_at_ms: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(failure)?
                    .as_millis()
                    .try_into()
                    .map_err(failure)?,
                available: true,
                preview_data_url: format!("data:{mime};base64,{}", STANDARD.encode(&item.data)),
            };
            prepared.push((attachment, item.data));
        }

        let paths = prepared
            .iter()
            .map(|(item, _)| self.path(&item.id, &item.mime))
            .collect::<Result<Vec<_>, _>>()?;

        let mut created = Vec::new();
        let result = (|| {
            let tx = self.connection.transaction().map_err(failure)?;
            for ((item, bytes), path) in prepared.iter().zip(&paths) {
                let mut file = create_attachment_file(path)?;
                created.push(path.clone());
                file.write_all(bytes)
                    .and_then(|_| file.sync_all())
                    .map_err(failure)?;
                tx.execute("INSERT INTO attachments (id, source, name, mime, byte_count, width, height, sha256, created_at_ms, owner_chat_id,mcp_capture) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                    params![item.id, source.value(), item.name, item.mime, item.bytes as i64, item.width, item.height, digest(bytes), item.created_at_ms, chat_id,mcp_capture]).map_err(failure)?;

                if let Some(input) = import {
                    input.attach(&tx, item)?;
                }
            }

            // Persist directory entries before committing metadata that references them.
            #[cfg(unix)]
            File::open(&self.directory)
                .and_then(|file| file.sync_all())
                .map_err(failure)?;
            tx.commit().map_err(failure)
        })();

        if let Err(error) = result {
            for path in created {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }

        Ok(prepared.into_iter().map(|(item, _)| item).collect())
    }

    pub fn remove(&mut self, source: Source, id: &str) -> Result<(), String> {
        self.remove_scoped(Some(source), None, id)
    }

    fn remove_scoped(
        &mut self,
        source: Option<Source>,
        chat_id: Option<&str>,
        id: &str,
    ) -> Result<(), String> {
        let found: Option<(String, String)> = self
            .connection
            .query_row(
                "SELECT source, mime FROM attachments WHERE id = ?1 AND owner_chat_id IS ?2 AND message_id IS NULL AND mcp_capture=0",
                params![id, chat_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(failure)?;
        let (owner, mime) = found.ok_or_else(|| {
            pick(
                "Attachment not found in this collection.",
                "Anexo não encontrado nesta coleção.",
            )
        })?;
        if source.is_some_and(|source| owner != source.value()) {
            return Err(pick(
                "Attachment not found in this collection.",
                "Anexo não encontrado nesta coleção.",
            )
            .into());
        }

        let path = self.path(id, &mime)?;
        self.connection
            .execute("UPDATE attachments SET deleted = 1 WHERE id = ?1", [id])
            .map_err(failure)?;

        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(pick(
                "Attachment removed; file cleanup will retry on restart.",
                "Anexo desativado; a limpeza do arquivo será repetida ao reiniciar.",
            )
            .into()),
        }
    }

    pub fn resolve(&self, source: Source, ids: &[String]) -> Result<Vec<PathBuf>, String> {
        if ids.len() > MAX_ATTACHMENTS || ids.iter().collect::<HashSet<_>>().len() != ids.len() {
            return Err(pick("Invalid attachment list.", "Lista de anexos inválida.").into());
        }

        let rows = self.rows(source)?;
        ids.iter()
            .map(|id| {
                let (item, hash) =
                    rows.iter()
                        .find(|(item, _)| &item.id == id)
                        .ok_or_else(|| {
                            pick(
                                "Attachment unavailable in this collection.",
                                "Anexo indisponível nesta coleção.",
                            )
                        })?;
                self.verified_bytes(item, hash)?;
                self.path(id, &item.mime)
            })
            .collect()
    }

    pub(crate) fn poe2_builds_dir(&self, campaign_id: &str) -> Result<PathBuf, String> {
        if campaign_id.is_empty()
            || !campaign_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(pick(
                "Invalid campaign identifier.",
                "Identificador de campanha inválido.",
            )
            .into());
        }

        let dir = self.root.join("poe2-builds").join(campaign_id);
        private_directory(&dir)?;

        Ok(dir)
    }

    pub(crate) fn poe2_economy_dir(&self, campaign_id: &str) -> Result<PathBuf, String> {
        if campaign_id.is_empty()
            || !campaign_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(pick(
                "Invalid campaign identifier.",
                "Identificador de campanha inválido.",
            )
            .into());
        }

        let dir = self.root.join("poe2-economy").join(campaign_id);
        private_directory(&dir)?;

        Ok(dir)
    }

    pub(crate) fn poe2_economy_cache_dir(&self) -> Result<PathBuf, String> {
        let dir = self.root.join("poe2-economy").join("cache");
        private_directory(&dir)?;

        Ok(dir)
    }
}

#[cfg(test)]
mod tests;
