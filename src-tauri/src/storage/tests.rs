use super::*;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("coplayer-test-{}", identifier())))
    }

    fn open(&self) -> Store {
        Store::open(&self.0).unwrap()
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn png() -> Vec<u8> {
    let image = image::RgbImage::from_pixel(12, 8, image::Rgb([21, 87, 163]));
    let mut data = Cursor::new(Vec::new());
    image.write_to(&mut data, ImageFormat::Png).unwrap();
    data.into_inner()
}

fn pending(name: &str) -> PendingAttachment {
    PendingAttachment {
        name: name.into(),
        data: png(),
    }
}

#[test]
fn reopen_preserves_identity_metadata_and_bytes_without_external_paths() {
    let directory = TestDirectory::new();
    let id = {
        let mut store = directory.open();
        let item = store
            .add(Source::Import, vec![pending("test.png")])
            .unwrap()
            .remove(0);
        assert_eq!((item.width, item.height), (12, 8));
        assert!(item.available);
        let json = serde_json::to_value(&item).unwrap();
        assert!(json.get("path").is_none());
        item.id
    };

    let store = directory.open();
    let restored = store.list(Source::Import).unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].id, id);
    assert!(restored[0].available);
    assert_eq!(
        fs::read(store.resolve(Source::Import, &[id]).unwrap().remove(0)).unwrap(),
        png()
    );
}

#[test]
fn invalid_batch_never_commits_partial_attachments() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    for data in [
        b"<svg></svg>".to_vec(),
        b"\x89PNG\r\n\x1a\n".to_vec(),
        vec![0; MAX_IMAGE_BYTES as usize + 1],
    ] {
        assert!(
            store
                .add(
                    Source::Import,
                    vec![
                        pending("valid.png"),
                        PendingAttachment {
                            name: "bad.png".into(),
                            data
                        }
                    ]
                )
                .is_err()
        );
        assert!(store.list(Source::Import).unwrap().is_empty());
        assert_eq!(fs::read_dir(&store.directory).unwrap().count(), 0);
    }

    let large = image::RgbImage::new(MAX_DIMENSION + 1, 1);
    let mut bytes = Cursor::new(Vec::new());
    large.write_to(&mut bytes, ImageFormat::Png).unwrap();
    assert!(validate(&bytes.into_inner()).is_err());
}

#[test]
fn count_scope_and_identifier_checks_reject_unowned_files() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    let imported = store
        .add(
            Source::Import,
            (0..MAX_ATTACHMENTS).map(|_| pending("a.png")).collect(),
        )
        .unwrap();
    assert!(
        store
            .add(Source::Import, vec![pending("extra.png")])
            .is_err()
    );

    let capture = store
        .add(Source::Capture, vec![pending("game")])
        .unwrap()
        .remove(0);
    assert!(
        store
            .resolve(Source::Import, std::slice::from_ref(&capture.id))
            .is_err()
    );
    assert!(store.remove(Source::Import, &capture.id).is_err());
    assert!(
        store
            .resolve(
                Source::Import,
                &[imported[0].id.clone(), imported[0].id.clone()]
            )
            .is_err()
    );

    let outside = directory.0.join("keep.png");
    fs::write(&outside, png()).unwrap();
    assert!(store.remove(Source::Import, "../keep").is_err());
    assert!(outside.exists());
}

#[test]
fn missing_and_tampered_images_are_visible_but_not_sendable() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    let items = store
        .add(Source::Import, vec![pending("missing"), pending("changed")])
        .unwrap();
    fs::remove_file(store.path(&items[0].id, &items[0].mime).unwrap()).unwrap();
    fs::write(
        store.path(&items[1].id, &items[1].mime).unwrap(),
        b"changed",
    )
    .unwrap();
    assert!(
        store
            .list(Source::Import)
            .unwrap()
            .iter()
            .all(|item| !item.available && item.preview_data_url.is_empty())
    );
    for item in items {
        assert!(
            store
                .resolve(Source::Import, std::slice::from_ref(&item.id))
                .is_err()
        );
        store.remove(Source::Import, &item.id).unwrap();
    }
    assert!(store.list(Source::Import).unwrap().is_empty());
}

#[test]
fn recovery_finishes_deletion_and_removes_only_owned_orphans() {
    let directory = TestDirectory::new();
    let (deleted_path, orphan, unrelated) = {
        let mut store = directory.open();
        let item = store
            .add(Source::Capture, vec![pending("removed")])
            .unwrap()
            .remove(0);
        let deleted_path = store.path(&item.id, &item.mime).unwrap();
        store
            .connection
            .execute("UPDATE attachments SET deleted=1 WHERE id=?1", [&item.id])
            .unwrap();
        let orphan = store.directory.join(format!("{}.png", identifier()));
        let unrelated = store.directory.join("keep.png");
        fs::write(&orphan, png()).unwrap();
        fs::write(&unrelated, png()).unwrap();
        (deleted_path, orphan, unrelated)
    };

    let store = directory.open();
    assert!(store.list(Source::Capture).unwrap().is_empty());
    assert!(!deleted_path.exists());
    assert!(!orphan.exists());
    assert!(unrelated.exists());
}

#[test]
fn failed_transaction_cleans_files_and_preserves_existing_records() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    let existing = store
        .add(Source::Import, vec![pending("existing")])
        .unwrap()
        .remove(0);
    store.connection.execute_batch("CREATE TRIGGER reject_bad BEFORE INSERT ON attachments WHEN NEW.name='bad' BEGIN SELECT RAISE(ABORT, 'test failure'); END;").unwrap();
    assert!(
        store
            .add(Source::Import, vec![pending("first"), pending("bad")])
            .is_err()
    );

    let items = store.list(Source::Import).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, existing.id);
    assert_eq!(fs::read_dir(&store.directory).unwrap().count(), 1);
}

#[test]
fn future_schema_is_not_downgraded() {
    let directory = TestDirectory::new();
    {
        let store = directory.open();
        store
            .connection
            .pragma_update(None, "user_version", 99)
            .unwrap();
    }

    assert!(Store::open(&directory.0).is_err());
}

#[cfg(unix)]
#[test]
fn private_files_and_symlink_rejection() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let directory = TestDirectory::new();
    let mut store = directory.open();
    let item = store
        .add(Source::Import, vec![pending("private")])
        .unwrap()
        .remove(0);
    let path = store.path(&item.id, &item.mime).unwrap();
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(directory.0.join("coplayer.sqlite3"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let link = directory.0.join("link.png");
    let original = directory.0.join("original.png");
    fs::write(&original, png()).unwrap();
    symlink(&original, &link).unwrap();
    assert!(read_image(&link).is_err());
}

#[test]
fn aggregate_byte_limit_is_enforced_before_any_write() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    let mut data = png();
    data.resize(MAX_IMAGE_BYTES as usize, 0);
    let batch = (0..3)
        .map(|_| PendingAttachment {
            name: "large.png".into(),
            data: data.clone(),
        })
        .collect();
    assert_eq!(store.add(Source::Import, batch).unwrap().len(), 3);
    assert!(
        store
            .add(Source::Import, vec![pending("over-total")])
            .is_err()
    );
    assert_eq!(store.list(Source::Import).unwrap().len(), 3);
    assert_eq!(fs::read_dir(&store.directory).unwrap().count(), 3);
}

fn campaign_input(name: &str) -> crate::campaign::NewCampaign {
    crate::campaign::NewCampaign {
        game: Default::default(),
        name: name.into(),
        game_version: "1.15.0".into(),
        active_dlcs: vec![],
        dlcs_confirmed: true,
        no_dlcs_confirmed: true,
    }
}

#[test]
fn campaign_requires_name_version_and_explicit_dlc_confirmation() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    let mut invalid = Vec::new();
    let mut input = campaign_input(" ");
    invalid.push(input);
    input = campaign_input("A");
    input.game_version = " ".into();
    invalid.push(input);
    input = campaign_input("A");
    input.dlcs_confirmed = false;
    invalid.push(input);
    input = campaign_input("A");
    input.no_dlcs_confirmed = false;
    invalid.push(input);
    input = campaign_input("A");
    input.active_dlcs = vec!["DLC".into()];
    invalid.push(input);
    input = campaign_input("A");
    input.active_dlcs = vec!["DLC".into(), " dlc ".into()];
    input.no_dlcs_confirmed = false;
    invalid.push(input);
    input = campaign_input("A");
    input.active_dlcs = vec![" ".into()];
    input.no_dlcs_confirmed = false;
    invalid.push(input);
    input = campaign_input(&"é".repeat(61));
    invalid.push(input);
    for input in invalid {
        assert!(store.create_campaign(input).is_err());
        let state = store.workspace().unwrap();
        assert!(state.campaigns.is_empty());
        assert!(state.chat_id.is_none());
    }
    let state = store
        .create_campaign(campaign_input("  Sem DLCs  "))
        .unwrap();
    assert_eq!(state.campaigns[0].name, "Sem DLCs");
    assert!(state.configuration.unwrap().no_dlcs_confirmed);
    let mut input = campaign_input("Com DLCs");
    input.active_dlcs = vec!["  DLC de teste  ".into()];
    input.no_dlcs_confirmed = false;
    let state = store.create_campaign(input).unwrap();
    assert_eq!(state.configuration.unwrap().active_dlcs, ["DLC de teste"]);
}

#[test]
fn campaign_chats_and_drafts_reopen_without_crossing_ownership() {
    let directory = TestDirectory::new();
    let (a, a_chat, b, b_chat, config) = {
        let mut store = directory.open();
        let state = store.create_campaign(campaign_input("A")).unwrap();
        let a = state.campaign_id.unwrap();
        let a_chat = state.chat_id.unwrap();
        let config = state.configuration.unwrap().id;
        store
            .save_draft(&a, &a_chat, 0, "Rascunho A\ncom contexto")
            .unwrap();
        let state = store.create_campaign(campaign_input("B")).unwrap();
        let b = state.campaign_id.unwrap();
        let b_chat = state.chat_id.unwrap();
        store.save_draft(&b, &b_chat, 0, "Rascunho B").unwrap();
        assert!(store.analysis_context(&a, &b_chat).is_err());
        assert!(store.select_chat(&b, &a_chat).is_err());
        assert!(store.save_draft(&b, &a_chat, 1, "misturado").is_err());
        assert!(store.save_draft(&a, &a_chat, 0, "antigo").is_err());
        assert!(
            store
                .save_draft(
                    &a,
                    &a_chat,
                    1,
                    &"x".repeat(crate::memory::MAX_TEXT_SAFETY_BYTES + 1)
                )
                .is_err()
        );
        assert!(store.select_campaign("missing").is_err());
        assert!(store.create_chat("missing", "Chat").is_err());
        assert!(store.create_chat(&a, " ").is_err());
        let state = store.create_chat(&a, "Outra conversa").unwrap();
        assert_eq!(state.chats.len(), 2);
        assert!(
            state
                .chats
                .iter()
                .find(|c| Some(&c.id) == state.chat_id.as_ref())
                .unwrap()
                .draft
                .is_empty()
        );
        assert_eq!(state.configuration.unwrap().id, config);
        store.select_chat(&b, &b_chat).unwrap();
        (a, a_chat, b, b_chat, config)
    };
    let store = directory.open();
    let state = store.workspace().unwrap();
    assert_eq!(state.campaign_id.as_ref(), Some(&b));
    assert_eq!(state.chat_id.as_ref(), Some(&b_chat));
    assert_eq!(state.chats.len(), 1);
    assert_eq!(state.chats[0].draft, "Rascunho B");
    let state = store.select_chat(&a, &a_chat).unwrap();
    assert_eq!(state.configuration.unwrap().id, config);
    assert_eq!(state.chats[0].draft, "Rascunho A\ncom contexto");
    assert_eq!(state.chats[0].revision, 1);
    assert!(
        store
            .connection
            .execute(
                "UPDATE campaign_configurations SET game_version='changed' WHERE id=?1",
                [&config]
            )
            .is_err()
    );
    assert!(
        store
            .connection
            .execute(
                "UPDATE chats SET configuration_id=?1 WHERE id=?2",
                params![config, b_chat]
            )
            .is_err()
    );
}

#[test]
fn campaign_creation_rolls_back_all_records_and_selection() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    let first = store.create_campaign(campaign_input("Existing")).unwrap();
    store.connection.execute_batch("CREATE TRIGGER reject_chat BEFORE INSERT ON chats BEGIN SELECT RAISE(ABORT, 'test failure'); END;").unwrap();
    assert!(store.create_campaign(campaign_input("Rejected")).is_err());
    assert!(
        store
            .create_chat(first.campaign_id.as_ref().unwrap(), "Rejected chat")
            .is_err()
    );

    let state = store.workspace().unwrap();
    assert_eq!(state.campaigns.len(), 1);
    assert_eq!(state.chat_id, first.chat_id);
    assert_eq!(state.chats.len(), 1);
    let count: i64 = store
        .connection
        .query_row("SELECT count(*) FROM campaign_configurations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn v1_migration_preserves_attachment_files_and_is_atomic() {
    let directory = TestDirectory::new();
    private_directory(&directory.0).unwrap();
    let database = directory.0.join("coplayer.sqlite3");
    {
        let connection = Connection::open(&database).unwrap();
        connection
            .execute_batch(include_str!("schema.sql"))
            .unwrap();
        let attachments = directory.0.join("attachments");
        private_directory(&attachments).unwrap();
        let id = identifier();
        let bytes = png();
        fs::write(attachments.join(format!("{id}.png")), &bytes).unwrap();
        connection.execute("INSERT INTO attachments VALUES (?1,'import','legacy.png','image/png',?2,12,8,?3,1,0)", params![id,bytes.len() as i64,digest(&bytes)]).unwrap();

        // Inject a collision midway through v2 to prove all earlier DDL rolls back.
        connection
            .execute_batch("CREATE TABLE chats (legacy TEXT);")
            .unwrap();
    }

    assert!(Store::open(&directory.0).is_err());
    {
        let connection = Connection::open(&database).unwrap();
        let version: u32 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 1);
        let count: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='campaigns'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
        connection.execute_batch("DROP TABLE chats;").unwrap();
    }

    let store = directory.open();
    let images = store.list(Source::Import).unwrap();
    assert_eq!(images.len(), 1);
    assert!(images[0].available);
    assert_eq!(images[0].name, "legacy.png");
    assert!(store.workspace().unwrap().campaigns.is_empty());
    assert_eq!(
        store
            .connection
            .pragma_query_value::<u32, _>(None, "user_version", |row| row.get(0))
            .unwrap(),
        19
    );
}

fn submission(
    target: &crate::campaign::DraftTarget,
    revision: i64,
    text: &str,
    ids: &[String],
) -> crate::campaign::SubmitMessage {
    crate::campaign::SubmitMessage {
        target: target.clone(),
        revision,
        text: text.into(),
        attachment_ids: ids.to_vec(),
    }
}

#[test]
fn chat_capture_ownership_survives_selection_changes_and_is_separate_from_proofs() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    assert!(store.selected_draft().is_err());
    store.create_campaign(campaign_input("A")).unwrap();
    let a = store.selected_draft().unwrap();
    store.create_campaign(campaign_input("B")).unwrap();
    let b = store.selected_draft().unwrap();
    // The window operation started for A and completed after B was selected.
    let image = store.add_chat_capture(&a, pending("A.png")).unwrap();
    assert!(store.workspace().unwrap().attachments.is_empty());
    assert!(store.list(Source::Capture).unwrap().is_empty());
    assert!(
        store
            .resolve(Source::Capture, std::slice::from_ref(&image.id))
            .is_err()
    );
    assert!(store.remove(Source::Capture, &image.id).is_err());
    assert!(store.remove_chat_attachment(&b, &image.id).is_err());
    let wrong = crate::campaign::DraftTarget {
        campaign_id: b.campaign_id.clone(),
        ..a.clone()
    };
    assert!(
        store
            .add_chat_capture(&wrong, pending("wrong.png"))
            .is_err()
    );
    assert_eq!(
        store
            .select_chat(&a.campaign_id, &a.chat_id)
            .unwrap()
            .attachments[0]
            .id,
        image.id
    );
    let proof = store
        .add(Source::Capture, vec![pending("proof.png")])
        .unwrap()
        .remove(0);
    assert!(store.remove_chat_attachment(&a, &proof.id).is_err());
    store.remove_chat_attachment(&a, &image.id).unwrap();
    assert!(!store.path(&image.id, &image.mime).unwrap().exists());
    assert!(store.workspace().unwrap().attachments.is_empty());
    assert_eq!(store.list(Source::Capture).unwrap().len(), 1);
}

#[test]
fn explicit_local_submission_is_atomic_idempotent_and_rejects_late_capture() {
    let directory = TestDirectory::new();
    let (target, message_id, image_id) = {
        let mut store = directory.open();
        store.create_campaign(campaign_input("A")).unwrap();
        let target = store.selected_draft().unwrap();
        assert!(
            store
                .submit_message(submission(&target, 0, " ", &[]))
                .is_err()
        );
        let first = store
            .add_chat_capture(&target, pending("first.png"))
            .unwrap();
        let removed = store
            .add_chat_capture(&target, pending("removed.png"))
            .unwrap();
        store.remove_chat_attachment(&target, &removed.id).unwrap();
        let ids = vec![first.id.clone()];
        assert!(
            store
                .submit_message(submission(&target, 0, "question", &[]))
                .is_err()
        );
        assert!(
            store
                .submit_message(submission(
                    &target,
                    0,
                    "question",
                    &[first.id.clone(), first.id.clone()]
                ))
                .is_err()
        );
        assert!(
            store
                .submit_message(submission(
                    &target,
                    0,
                    "question",
                    std::slice::from_ref(&removed.id)
                ))
                .is_err()
        );
        assert_eq!(
            store
                .submit_message(submission(&target, 1, "question", &ids))
                .err()
                .as_deref(),
            Some("O rascunho foi alterado. Reabra o chat e revise a mensagem.")
        );
        let mut stale_target = target.clone();
        stale_target.generation -= 1;
        assert_eq!(
            store
                .submit_message(submission(&stale_target, 0, "question", &ids))
                .err()
                .as_deref(),
            Some("O rascunho já foi enviado. Capture novamente para a nova mensagem.")
        );
        let state = store
            .submit_message(submission(&target, 0, "  question\ncontext  ", &ids))
            .unwrap();
        assert!(state.attachments.is_empty());
        assert!(state.chats[0].draft.is_empty());
        assert_eq!(state.chats[0].draft_generation, 1);
        assert_eq!(state.messages.len(), 1);
        assert_eq!(state.messages[0].status, "local_only");
        assert_eq!(state.chats[0].title, "question context");
        assert_eq!(state.messages[0].text, "question\ncontext");
        assert_eq!(state.messages[0].attachment_count, 1);
        let id = state.messages[0].id.clone();
        assert_eq!(
            store
                .submit_message(submission(&target, 0, "question\ncontext", &ids))
                .unwrap()
                .messages
                .len(),
            1
        );
        assert_eq!(
            store
                .submit_message(submission(&target, 0, "different", &ids))
                .err()
                .as_deref(),
            Some("Esta versão do rascunho já foi registrada com outro conteúdo.")
        );
        assert!(
            store
                .add_chat_capture(&target, pending("late.png"))
                .is_err()
        );
        assert!(store.remove_chat_attachment(&target, &first.id).is_err());
        let next = store.selected_draft().unwrap();
        assert!(store.remove_chat_attachment(&next, &first.id).is_err());
        let images = store
            .message_attachments(&target.campaign_id, &target.chat_id, &id)
            .unwrap();
        assert_eq!(images[0].id, first.id);
        assert!(images[0].available);
        (target, id, first.id)
    };
    let mut store = directory.open();
    let restored = store.workspace().unwrap();
    assert_eq!(restored.messages[0].id, message_id);
    assert_eq!(restored.messages[0].status, "local_only");
    assert!(restored.attachments.is_empty());
    assert_eq!(
        store
            .message_attachments(&target.campaign_id, &target.chat_id, &message_id)
            .unwrap()[0]
            .id,
        image_id
    );
    store.create_campaign(campaign_input("B")).unwrap();
    let b = store.selected_draft().unwrap();
    assert!(
        store
            .message_attachments(&b.campaign_id, &b.chat_id, &message_id)
            .is_err()
    );
    assert!(store.workspace().unwrap().messages.is_empty());
}

#[test]
fn new_capture_requires_review_and_tampered_file_cannot_be_submitted() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("A")).unwrap();
    let target = store.selected_draft().unwrap();
    let first = store
        .add_chat_capture(&target, pending("first.png"))
        .unwrap();
    let second = store
        .add_chat_capture(&target, pending("second.png"))
        .unwrap();
    assert!(
        store
            .submit_message(submission(
                &target,
                0,
                "question",
                std::slice::from_ref(&first.id)
            ))
            .is_err()
    );
    let path = store.path(&second.id, &second.mime).unwrap();
    fs::write(&path, b"tampered").unwrap();
    let ids = [first.id.clone(), second.id.clone()];
    assert!(
        store
            .submit_message(submission(&target, 0, "question", &ids))
            .is_err()
    );
    assert!(store.workspace().unwrap().messages.is_empty());
    assert_eq!(store.selected_draft().unwrap().generation, 0);
    assert!(!store.workspace().unwrap().attachments[1].available);
    fs::remove_file(path).unwrap();
    assert!(
        store
            .submit_message(submission(&target, 0, "question", &ids))
            .is_err()
    );
    store.remove_chat_attachment(&target, &second.id).unwrap();
    store
        .submit_message(submission(&target, 0, "", std::slice::from_ref(&first.id)))
        .unwrap();
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn mcp_captures_are_shared_without_occupying_or_replacing_draft_slots() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("A")).unwrap();
    let a = store.selected_draft().unwrap();
    for _ in 0..MAX_ATTACHMENTS {
        store.add_chat_capture(&a, pending("manual.png")).unwrap();
    }

    for _ in 0..=MAX_ATTACHMENTS {
        let image = store
            .add_mcp_capture(&a.campaign_id, pending("game.png"))
            .unwrap();
        let (content, read) = store.shared_capture(&a.campaign_id, &image.id).unwrap();
        assert_eq!(read.id, image.id);
        assert_eq!(content[1]["type"], "image");
        assert!(store.remove_chat_attachment(&a, &image.id).is_err());
    }

    assert_eq!(
        store
            .scoped_rows(None, Some(&a.chat_id), None)
            .unwrap()
            .len(),
        MAX_ATTACHMENTS
    );
    store.create_campaign(campaign_input("B")).unwrap();
    assert!(
        store
            .add_mcp_capture(&a.campaign_id, pending("wrong.png"))
            .is_err()
    );
}

#[test]
fn capture_limits_are_per_draft_and_submission_releases_capacity() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("A")).unwrap();
    let a = store.selected_draft().unwrap();
    let mut ids = Vec::new();
    for _ in 0..MAX_ATTACHMENTS {
        ids.push(
            store
                .add_chat_capture(&a, pending("capture.png"))
                .unwrap()
                .id,
        );
    }
    assert!(store.capture_destination(&a).is_err());
    assert!(store.add_chat_capture(&a, pending("extra.png")).is_err());
    store.create_campaign(campaign_input("B")).unwrap();
    let b = store.selected_draft().unwrap();
    assert!(store.capture_destination(&b).is_ok());
    store
        .add_chat_capture(&b, pending("independent.png"))
        .unwrap();
    store.select_chat(&a.campaign_id, &a.chat_id).unwrap();
    store
        .submit_message(submission(&a, 0, "four images", &ids))
        .unwrap();
    let next = store.selected_draft().unwrap();
    assert!(store.capture_destination(&next).is_ok());
    store
        .add_chat_capture(&next, pending("new draft.png"))
        .unwrap();
    assert_eq!(store.workspace().unwrap().attachments.len(), 1);
    assert_eq!(store.workspace().unwrap().messages[0].attachment_count, 4);
}

#[test]
fn failed_submission_preserves_draft_and_attachment_ownership() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("A")).unwrap();
    let target = store.selected_draft().unwrap();
    store
        .save_draft(&target.campaign_id, &target.chat_id, 0, "saved text")
        .unwrap();
    let item = store
        .add_chat_capture(&target, pending("capture.png"))
        .unwrap();
    store
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER fail_analysis BEFORE INSERT ON chat_analyses
         WHEN EXISTS (SELECT 1 FROM attachments WHERE message_id=NEW.message_id)
         BEGIN SELECT RAISE(ABORT,'test failure after linking attachment'); END;",
        )
        .unwrap();
    let ids = [item.id];
    let error = store
        .prepare_chat_analysis(submission(&target, 1, "saved text", &ids), "model")
        .err()
        .unwrap();
    assert_eq!(
        error,
        "Falha no armazenamento local: test failure after linking attachment"
    );
    let state = store.workspace().unwrap();
    assert_eq!(state.chats[0].draft, "saved text");
    assert_eq!(state.chats[0].revision, 1);
    assert_eq!(state.chats[0].draft_generation, 0);
    assert_eq!(state.attachments[0].id, ids[0]);
    assert!(state.messages.is_empty());
    drop(store);

    let mut store = directory.open();
    let prepared = store
        .prepare_chat_analysis(submission(&target, 1, "saved text", &ids), "model")
        .unwrap()
        .unwrap();
    assert_eq!(prepared.request.current.attachments.len(), 1);
    let state = store.workspace().unwrap();
    assert_eq!(state.messages[0].id, prepared.request.message_id);
    assert_eq!(
        state.messages[0].analysis.as_ref().unwrap().status,
        "pending"
    );
}

#[test]
fn v3_migration_failure_preserves_v2_campaigns_and_recovers_on_retry() {
    let directory = TestDirectory::new();
    private_directory(&directory.0).unwrap();
    let database = directory.0.join("coplayer.sqlite3");
    {
        let connection = Connection::open(&database).unwrap();
        connection
            .execute_batch(include_str!("schema.sql"))
            .unwrap();
        connection
            .execute_batch(include_str!("campaigns.sql"))
            .unwrap();
        connection.execute_batch("INSERT INTO campaigns VALUES ('c','Preserved',1); INSERT INTO campaign_configurations VALUES ('v','c','1.15.0','[]',1,1,'player',1); INSERT INTO chats VALUES ('h','c','v','Chat','Saved',0,1); INSERT INTO local_selection VALUES (1,'c','h'); CREATE TABLE messages (collision TEXT);").unwrap();
    }

    assert!(Store::open(&directory.0).is_err());
    {
        let connection = Connection::open(&database).unwrap();
        assert_eq!(
            connection
                .pragma_query_value::<u32, _>(None, "user_version", |row| row.get(0))
                .unwrap(),
            2
        );
        assert!(
            connection
                .prepare("SELECT draft_generation FROM chats")
                .is_err()
        );
        connection.execute_batch("DROP TABLE messages;").unwrap();
    }
    let store = directory.open();
    let state = store.workspace().unwrap();
    assert_eq!(state.campaigns[0].name, "Preserved");
    assert_eq!(state.chats[0].draft, "Saved");
    assert_eq!(state.chats[0].draft_generation, 0);
    assert!(state.attachments.is_empty());
    assert!(state.messages.is_empty());
}

#[test]
fn chat_analysis_keeps_attachments_and_history_in_the_origin_chat() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("Origem")).unwrap();
    let origin = store.selected_draft().unwrap();
    let capture = store
        .add_chat_capture(&origin, pending("capture.png"))
        .unwrap();
    let ids = [capture.id];

    store
        .create_chat(&origin.campaign_id, "Outra conversa")
        .unwrap();
    let sibling = store.selected_draft().unwrap();
    assert_eq!(
        store
            .prepare_chat_analysis(submission(&sibling, 0, "Outra pergunta", &ids), "model")
            .err()
            .as_deref(),
        Some("Os anexos mudaram. Revise as capturas antes de registrar a mensagem.")
    );

    store
        .create_campaign(campaign_input("Outra campanha"))
        .unwrap();
    let other = store.selected_draft().unwrap();
    assert!(
        store
            .prepare_chat_analysis(submission(&other, 0, "Outra pergunta", &ids), "model")
            .is_err()
    );

    let prepared = store
        .prepare_chat_analysis(submission(&origin, 0, "Qual o saldo?", &ids), "model")
        .unwrap()
        .unwrap();
    assert_eq!(prepared.request.current.attachments.len(), 1);
    assert!(
        store
            .prepare_chat_analysis(submission(&origin, 0, "Qual o saldo?", &ids), "model")
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .prepare_chat_analysis(submission(&other, 0, "Em paralelo", &[]), "model")
            .is_err()
    );
    assert!(store.workspace().unwrap().messages.is_empty());
    assert!(
        store
            .chat_analysis(
                &other.campaign_id,
                &other.chat_id,
                &prepared.request.message_id
            )
            .is_err()
    );

    store
        .finish_chat_analysis(
            &prepared.request.message_id,
            "completed",
            "Saldo +100",
            "Concluída",
        )
        .unwrap();
    store
        .finish_chat_analysis(
            &prepared.request.message_id,
            "failed",
            "resposta tardia",
            "Falhou",
        )
        .unwrap();

    let other_question = store
        .prepare_chat_analysis(submission(&other, 0, "Em outro chat", &[]), "model")
        .unwrap()
        .unwrap();
    assert!(other_question.request.history.is_empty());
    assert!(other_question.request.current.attachments.is_empty());
    store
        .finish_chat_analysis(
            &other_question.request.message_id,
            "failed",
            "parcial",
            "Falhou",
        )
        .unwrap();

    store
        .select_chat(&origin.campaign_id, &origin.chat_id)
        .unwrap();
    let follow_up = store.selected_draft().unwrap();
    let prepared_follow_up = store
        .prepare_chat_analysis(
            submission(&follow_up, 1, "O que isso significa?", &[]),
            "model",
        )
        .unwrap()
        .unwrap();
    assert_eq!(prepared_follow_up.request.history.len(), 1);
    assert_eq!(
        prepared_follow_up.request.history[0].assistant_reply,
        "Saldo +100"
    );
    assert_eq!(prepared_follow_up.request.history[0].attachments.len(), 1);
    assert!(prepared_follow_up.request.current.attachments.is_empty());
    drop(store);

    let mut store = directory.open();
    let state = store.workspace().unwrap();
    assert_eq!(state.messages[0].attachment_count, 1);
    assert_eq!(
        state.messages[0].analysis.as_ref().unwrap().text,
        "Saldo +100"
    );
    assert_eq!(
        state.messages[1].analysis.as_ref().unwrap().status,
        "cancelled"
    );
    assert!(
        store
            .prepare_chat_analysis(
                submission(&follow_up, 1, "O que isso significa?", &[]),
                "model"
            )
            .unwrap()
            .is_none()
    );
    assert_eq!(store.workspace().unwrap().messages.len(), 2);
    assert!(state.attachments.is_empty());
}

#[test]
fn chat_fork_copies_history_and_attachments_without_moving_an_active_analysis() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("Origem")).unwrap();
    let origin = store.selected_draft().unwrap();
    let attached = store
        .add_chat_capture(&origin, pending("captura.png"))
        .unwrap();
    let complete = store
        .prepare_chat_analysis(
            submission(
                &origin,
                0,
                "Qual é o saldo?",
                std::slice::from_ref(&attached.id),
            ),
            "model",
        )
        .unwrap()
        .unwrap();
    store
        .finish_chat_analysis(&complete.request.message_id, "completed", "Saldo +100", "")
        .unwrap();

    let next = store.selected_draft().unwrap();
    let running = store
        .prepare_chat_analysis(submission(&next, 1, "Como investir?", &[]), "model")
        .unwrap()
        .unwrap();
    let draft = store.selected_draft().unwrap();
    store
        .save_draft(&draft.campaign_id, &draft.chat_id, 2, "Rascunho original")
        .unwrap();
    store
        .add_chat_capture(&draft, pending("rascunho.png"))
        .unwrap();
    let fork = store
        .fork_chat(&origin.campaign_id, &origin.chat_id)
        .unwrap();
    let fork_id = fork.chat_id.unwrap();

    assert_eq!(
        fork.campaign_id.as_deref(),
        Some(origin.campaign_id.as_str())
    );
    assert_ne!(fork_id, origin.chat_id);
    assert_eq!(fork.messages.len(), 1);
    assert_ne!(fork.messages[0].id, complete.request.message_id);
    assert_eq!(
        fork.messages[0].analysis.as_ref().unwrap().text,
        "Saldo +100"
    );
    assert!(fork.attachments.is_empty());
    let copy = store
        .message_attachments(&origin.campaign_id, &fork_id, &fork.messages[0].id)
        .unwrap();
    assert_ne!(copy[0].id, attached.id);
    assert_eq!(copy[0].preview_data_url, attached.preview_data_url);

    assert_eq!(
        store
            .chat_analysis(
                &origin.campaign_id,
                &origin.chat_id,
                &running.request.message_id
            )
            .unwrap()
            .status,
        "pending"
    );
    store
        .finish_chat_analysis(
            &running.request.message_id,
            "completed",
            "Resposta original",
            "",
        )
        .unwrap();
    let fork_target = store.selected_draft().unwrap();
    let fork_reply = store
        .submit_message(submission(&fork_target, 0, "Outra estratégia", &[]))
        .unwrap();
    assert_eq!(fork_reply.messages.len(), 2);
    assert_eq!(fork_reply.messages[1].text, "Outra estratégia");
    drop(store);

    let store = directory.open();
    assert_eq!(
        store.workspace().unwrap().chat_id.as_deref(),
        Some(fork_id.as_str())
    );
    assert!(
        store
            .message_attachments(&origin.campaign_id, &fork_id, &fork.messages[0].id)
            .unwrap()[0]
            .available
    );
    let original = store
        .select_chat(&origin.campaign_id, &origin.chat_id)
        .unwrap();
    assert_eq!(
        original.messages[1].analysis.as_ref().unwrap().text,
        "Resposta original"
    );
    assert_eq!(original.attachments.len(), 1);
    assert_eq!(
        original
            .chats
            .iter()
            .find(|chat| chat.id == origin.chat_id)
            .unwrap()
            .draft,
        "Rascunho original"
    );
}

#[test]
fn chat_fork_is_empty_during_the_first_analysis_and_copies_all_idle_messages() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("Origem")).unwrap();
    let origin = store.selected_draft().unwrap();
    let first = store
        .prepare_chat_analysis(submission(&origin, 0, "Primeira pergunta", &[]), "model")
        .unwrap()
        .unwrap();

    assert!(
        store
            .fork_chat("another-campaign", &origin.chat_id)
            .is_err()
    );
    let empty_fork = store
        .fork_chat(&origin.campaign_id, &origin.chat_id)
        .unwrap();
    assert!(empty_fork.messages.is_empty());
    assert_eq!(store.selected_draft().unwrap().generation, 0);

    store
        .finish_chat_analysis(&first.request.message_id, "completed", "Resposta", "")
        .unwrap();
    store
        .select_chat(&origin.campaign_id, &origin.chat_id)
        .unwrap();
    let next = store.selected_draft().unwrap();
    store
        .submit_message(submission(&next, 1, "Mensagem local", &[]))
        .unwrap();
    let fork = store
        .fork_chat(&origin.campaign_id, &origin.chat_id)
        .unwrap();
    assert_eq!(
        fork.messages
            .iter()
            .map(|message| message.text.as_str())
            .collect::<Vec<_>>(),
        ["Primeira pergunta", "Mensagem local"]
    );
    assert_eq!(store.selected_draft().unwrap().generation, 2);
}

#[test]
fn v4_migration_preserves_local_messages_without_creating_analysis_jobs() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("Existente")).unwrap();
    let target = store.selected_draft().unwrap();
    store
        .submit_message(submission(&target, 0, "Antes da migração", &[]))
        .unwrap();
    store
        .connection
        .execute_batch(
            "DROP TABLE strategy_versions; DROP TABLE imported_captures; DROP TABLE external_messages; DROP TRIGGER track_session_revision; DROP TABLE game_sessions; ALTER TABLE attachments DROP COLUMN mcp_capture;
             DROP TABLE mcp_changes;
             DROP TABLE mcp_requests;
             DROP TABLE capture_memory_commits;
             DROP TABLE campaign_summaries;
             DROP TABLE campaign_pending_confirmations;
             DROP TABLE campaign_observations;
             DROP TABLE campaign_items;
             DROP TABLE campaign_memory_commits;
             DROP TABLE campaign_memory_state;
             DROP TABLE provider_settings;
             DROP TABLE app_settings;
             DROP TABLE knowledge_settings;
             DROP TABLE chat_analyses;
             PRAGMA user_version = 3;",
        )
        .unwrap();
    drop(store);

    let store = directory.open();
    let state = store.workspace().unwrap();
    assert_eq!(state.messages.len(), 1);
    assert_eq!(state.messages[0].text, "Antes da migração");
    assert_eq!(state.messages[0].status, "local_only");
    assert!(state.messages[0].analysis.is_none());
    let saved = &state.messages[0];
    let job = store
        .prepare_saved_analysis(
            &saved.campaign_id,
            &saved.chat_id,
            saved.id.clone(),
            "model",
        )
        .unwrap()
        .unwrap();
    assert_eq!(job.request.message_id, saved.id);
    assert_eq!(job.request.current.text, "Antes da migração");
    assert!(
        store
            .prepare_saved_analysis(
                &saved.campaign_id,
                &saved.chat_id,
                saved.id.clone(),
                "model"
            )
            .unwrap()
            .is_none()
    );
    assert_eq!(store.workspace().unwrap().messages.len(), 1);
}

#[test]
fn saved_submission_uses_the_original_message_once_after_selection_changes() {
    use crate::campaign::ChatSubmission;

    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("Origin")).unwrap();
    let origin = store.selected_draft().unwrap();
    let local = store
        .submit_message(submission(&origin, 0, "Saved question", &[]))
        .unwrap();
    let id = &local.messages[0].id;
    store.create_campaign(campaign_input("Other")).unwrap();
    let other = store.selected_draft().unwrap();
    let saved = |target: &crate::campaign::DraftTarget| ChatSubmission::Saved {
        campaign_id: target.campaign_id.clone(),
        chat_id: target.chat_id.clone(),
        message_id: id.clone(),
    };
    assert!(
        store
            .prepare_submission(
                saved(&other),
                crate::provider::ActiveProviderKind::Chatgpt,
                "model",
                crate::memory::TokenBudget::for_model("model"),
            )
            .is_err()
    );
    let job = store
        .prepare_submission(
            saved(&origin),
            crate::provider::ActiveProviderKind::Chatgpt,
            "model",
            crate::memory::TokenBudget::for_model("model"),
        )
        .unwrap()
        .unwrap();
    assert_eq!(&job.request.message_id, id);
    assert_eq!(job.request.current.text, "Saved question");
    assert!(
        store
            .prepare_submission(
                saved(&origin),
                crate::provider::ActiveProviderKind::Chatgpt,
                "model",
                crate::memory::TokenBudget::for_model("model"),
            )
            .unwrap()
            .is_none()
    );
    store
        .finish_chat_analysis(id, "completed", "Answer", "Done")
        .unwrap();

    let draft = || ChatSubmission::Draft(submission(&other, 0, "New question", &[]));
    let next = store
        .prepare_submission(
            draft(),
            crate::provider::ActiveProviderKind::Chatgpt,
            "model",
            crate::memory::TokenBudget::for_model("model"),
        )
        .unwrap()
        .unwrap();
    assert_ne!(&next.request.message_id, id);
    assert_eq!(next.request.current.text, "New question");
    assert!(next.request.history.is_empty());
    assert!(
        store
            .prepare_submission(
                draft(),
                crate::provider::ActiveProviderKind::Chatgpt,
                "model",
                crate::memory::TokenBudget::for_model("model"),
            )
            .unwrap()
            .is_none()
    );
    assert_eq!(store.workspace().unwrap().messages.len(), 1);
}

#[test]
fn new_chat_keeps_its_first_title_after_follow_up_and_restart() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("A")).unwrap();
    let campaign = store.selected_draft().unwrap().campaign_id;
    store.create_chat(&campaign, "Nova conversa").unwrap();
    let target = store.selected_draft().unwrap();
    store
        .submit_message(submission(&target, 0, "Como reduzir a inflação?", &[]))
        .unwrap();

    let next = store.selected_draft().unwrap();
    store
        .submit_message(submission(&next, 1, "E os juros?", &[]))
        .unwrap();
    drop(store);

    let state = directory.open().workspace().unwrap();
    let chat = state.chats.iter().find(|c| c.id == target.chat_id).unwrap();
    assert_eq!(chat.title, "Como reduzir a inflação?");
}

#[test]
fn v5_migration_preserves_existing_workspace_and_rolls_back_on_error() {
    let directory = TestDirectory::new();
    private_directory(&directory.0).unwrap();
    let database = directory.0.join("coplayer.sqlite3");
    {
        let connection = Connection::open(&database).unwrap();
        connection
            .execute_batch(include_str!("schema.sql"))
            .unwrap();
        connection
            .execute_batch(include_str!("campaigns.sql"))
            .unwrap();
        connection
            .execute_batch(include_str!("messages.sql"))
            .unwrap();
        connection
            .execute_batch(include_str!("analyses.sql"))
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO campaigns VALUES ('c','Brasil',1);
                 INSERT INTO campaign_configurations VALUES ('v','c','1.15.0','[]',1,1,'player',1);
                 INSERT INTO chats VALUES ('h','c','v','Economia','Rascunho intacto',0,1,0);
                 INSERT INTO local_selection VALUES (1,'c','h');
                 INSERT INTO messages VALUES ('m1','c','h','v',0,'Pergunta antiga','local_only',10);
                 INSERT INTO chat_analyses VALUES ('m1','gpt-5','completed','Resposta antiga','OK');
                 CREATE TABLE campaign_items (collision TEXT);",
            )
            .unwrap();
    }

    assert!(Store::open(&directory.0).is_err());
    {
        let connection = Connection::open(&database).unwrap();
        assert_eq!(
            connection
                .pragma_query_value::<u32, _>(None, "user_version", |row| row.get(0))
                .unwrap(),
            4
        );
        connection
            .execute_batch("DROP TABLE campaign_items;")
            .unwrap();
    }

    let store = directory.open();
    let ws = store.workspace().unwrap();
    assert_eq!(ws.campaigns[0].name, "Brasil");
    assert_eq!(ws.campaigns[0].game.game_id, Some("victoria3"));
    assert_eq!(ws.chats[0].draft, "Rascunho intacto");
    assert_eq!(ws.messages.len(), 1);
    assert_eq!(
        ws.messages[0].analysis.as_ref().unwrap().text,
        "Resposta antiga"
    );
    assert!(ws.memory.is_some());
}

#[test]
fn m1_m2_saved_message_stops_before_original_position_and_tolerates_broken_historical_image() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.create_campaign(campaign_input("Brasil")).unwrap();

    // Turn 1 (completed, with 1 image that will later be corrupted on disk)
    let t1 = store.selected_draft().unwrap();
    let cap1 = store.add_chat_capture(&t1, pending("t1.png")).unwrap();
    let p1 = store
        .prepare_chat_analysis(
            submission(&t1, 0, "Turno 1", std::slice::from_ref(&cap1.id)),
            "gpt-5",
        )
        .unwrap()
        .unwrap();
    store
        .finish_chat_analysis(&p1.request.message_id, "completed", "Resposta 1", "OK")
        .unwrap();

    // Turn 2 (saved locally, NOT sent yet)
    let t2 = store.selected_draft().unwrap();
    let ws_t2 = store
        .submit_message(submission(&t2, 1, "Salva no meio", &[]))
        .unwrap();
    let saved_id = ws_t2.messages[1].id.clone();

    // Turn 3 (completed AFTER turn 2, with same timestamp to test rowid tie-break!)
    let t3 = store.selected_draft().unwrap();
    let p3 = store
        .prepare_chat_analysis(submission(&t3, 2, "Turno 3 futuro", &[]), "gpt-5")
        .unwrap()
        .unwrap();
    store
        .finish_chat_analysis(
            &p3.request.message_id,
            "completed",
            "Resposta 3 futura",
            "OK",
        )
        .unwrap();

    // Force equal timestamps on all 3 messages to verify stable rowid ordering.
    store
        .connection
        .execute("UPDATE messages SET created_at_ms = 5000", [])
        .unwrap();

    // Corrupt turn 1's historical image on disk.
    let cap1_path = store.path(&cap1.id, &cap1.mime).unwrap();
    fs::write(&cap1_path, b"corrupted").unwrap();

    // Sending saved turn 2 must include turn 1 (with 1 omitted historical image) and exclude turn 3!
    let job = store
        .prepare_saved_analysis(&t2.campaign_id, &t2.chat_id, saved_id, "gpt-5")
        .unwrap()
        .unwrap();

    assert_eq!(job.request.history.len(), 1);
    assert_eq!(job.request.history[0].player_text, "Turno 1");
    assert_eq!(job.request.history[0].attachments.len(), 0);
    assert_eq!(job.request.history[0].omitted_images, 1);
    assert_eq!(job.request.history_stats.omitted_historical_images, 1);
}

#[test]
fn m4_m5_m6_memory_commit_cross_chat_retrieval_correction_config_update_and_branch() {
    use crate::memory::{
        BranchCampaignInput, CorrectMemoryInput, EvidenceSource, ProposalKind, RawMemoryProposal,
        UpdateCampaignConfiguration,
        proposals::{MemoryConcept, ProposalCertainty},
        validate_and_classify_proposals,
    };

    let directory = TestDirectory::new();
    let mut store = directory.open();
    let ws = store.create_campaign(campaign_input("Campanha A")).unwrap();
    let camp_a = ws.campaign_id.unwrap();
    let econ_chat = ws.chat_id.unwrap();

    let draft1 = store.selected_draft().unwrap();
    let p1 = store
        .prepare_chat_analysis(
            submission(
                &draft1,
                0,
                "Estou jogando com o Brasil. Nossa dívida está crítica.",
                &[],
            ),
            "gpt-5",
        )
        .unwrap()
        .unwrap();
    store
        .finish_chat_analysis(&p1.request.message_id, "completed", "Entendido.", "OK")
        .unwrap();

    let proposals = vec![
        RawMemoryProposal {
            concept: MemoryConcept::Country,
            key: "country".into(),
            label: "País".into(),
            kind: ProposalKind::Statement,
            certainty: ProposalCertainty::Confirmed,
            value_type: "text".into(),
            text_value: Some("Brasil".into()),
            number_value: None,
            boolean_value: None,
            list_value: None,
            unit: None,
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            evidence_source: EvidenceSource::CurrentMessage,
            evidence_id: p1.request.message_id.clone(),
            observed_in_game_date: None,
            rationale: "Declarado pelo jogador.".into(),
        },
        RawMemoryProposal {
            concept: MemoryConcept::Objective,
            key: "industrialize".into(),
            label: "Industrialização".into(),
            kind: ProposalKind::Statement,
            certainty: ProposalCertainty::Confirmed,
            value_type: "text".into(),
            text_value: Some("Industrializar o país".into()),
            number_value: None,
            boolean_value: None,
            list_value: None,
            unit: None,
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            evidence_source: EvidenceSource::CurrentMessage,
            evidence_id: p1.request.message_id.clone(),
            observed_in_game_date: None,
            rationale: "Objetivo estratégico.".into(),
        },
        RawMemoryProposal {
            concept: MemoryConcept::Indicator,
            key: "Dívida nacional".into(),
            label: "Dívida".into(),
            kind: ProposalKind::Statement,
            certainty: ProposalCertainty::Confirmed,
            value_type: "text".into(),
            text_value: Some("Crítica (85% do crédito)".into()),
            number_value: None,
            boolean_value: None,
            list_value: None,
            unit: None,
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            evidence_source: EvidenceSource::CurrentMessage,
            evidence_id: p1.request.message_id.clone(),
            observed_in_game_date: Some("1840-05-01".into()),
            rationale: "Restrição fiscal informada.".into(),
        },
        RawMemoryProposal {
            concept: MemoryConcept::GoalTarget,
            key: "gdp_goal".into(),
            label: "Meta de PIB".into(),
            kind: ProposalKind::Suggestion,
            certainty: ProposalCertainty::Confirmed,
            value_type: "text".into(),
            text_value: Some("Dobrar o PIB".into()),
            number_value: None,
            boolean_value: None,
            list_value: None,
            unit: None,
            target_metric: Some("PIB".into()),
            target_deadline: Some("1860".into()),
            related_objective_key: Some("industrialize".into()),
            evidence_source: EvidenceSource::CurrentMessage,
            evidence_id: p1.request.message_id.clone(),
            observed_in_game_date: None,
            rationale: "Sugestão de meta.".into(),
        },
    ];

    let existing = store.existing_campaign_facts(&camp_a).unwrap();
    let change_set = validate_and_classify_proposals(
        &crate::game::victoria3::PRESET.memory,
        &proposals,
        &p1.evidence_map,
        &existing,
    )
    .unwrap();
    let outcome = store
        .commit_analysis_memory(
            &camp_a,
            &p1.request.message_id,
            p1.prepared_memory_revision,
            &change_set,
        )
        .unwrap();
    assert!(!outcome.already_committed);
    assert_eq!(outcome.applied_count, 3);
    assert_eq!(outcome.pending_count, 1);

    // Duplicate completion is idempotent.
    let dup = store
        .commit_analysis_memory(
            &camp_a,
            &p1.request.message_id,
            p1.prepared_memory_revision,
            &change_set,
        )
        .unwrap();
    assert!(dup.already_committed);

    // Confirm the pending goal target.
    let pending_id = store
        .campaign_memory(&camp_a)
        .unwrap()
        .pending_confirmations[0]
        .id
        .clone();
    let after_confirm = store
        .resolve_confirmation(&camp_a, &pending_id, true)
        .unwrap();
    assert!(
        after_confirm
            .memory
            .as_ref()
            .unwrap()
            .pending_confirmations
            .is_empty()
    );
    assert_eq!(
        after_confirm
            .memory
            .as_ref()
            .unwrap()
            .summary
            .confirmed_targets
            .len(),
        1
    );

    // M5: Open a Diplomacy chat in Campanha A and ask about a costly treaty.
    store.create_chat(&camp_a, "Diplomacia").unwrap();
    let dip_draft = store.selected_draft().unwrap();
    assert_ne!(dip_draft.chat_id, econ_chat);
    let dip_req = store
        .prepare_chat_analysis(
            submission(&dip_draft, 0, "Posso assinar esse tratado caro?", &[]),
            "gpt-5",
        )
        .unwrap()
        .unwrap();
    assert!(dip_req.request.history.is_empty());
    assert_eq!(
        dip_req
            .request
            .campaign_context
            .country
            .as_ref()
            .unwrap()
            .value,
        "Brasil"
    );
    assert_eq!(
        dip_req.request.campaign_context.relevant_facts[0].key,
        "debt"
    );
    store
        .finish_chat_analysis(&dip_req.request.message_id, "completed", "Cuidado.", "OK")
        .unwrap();

    // M5 isolation: Another campaign B must NOT see Campanha A's facts.
    store.create_campaign(campaign_input("Campanha B")).unwrap();
    let b_draft = store.selected_draft().unwrap();
    let b_req = store
        .prepare_chat_analysis(
            submission(&b_draft, 0, "Posso assinar esse tratado caro?", &[]),
            "gpt-5",
        )
        .unwrap()
        .unwrap();
    assert!(b_req.request.campaign_context.country.is_none());
    assert!(b_req.request.campaign_context.relevant_facts.is_empty());
    store
        .finish_chat_analysis(&b_req.request.message_id, "completed", "Sem dados.", "OK")
        .unwrap();

    // M6.3: Player corrects debt in Campanha A without a screenshot.
    store.select_campaign(&camp_a).unwrap();
    let debt_obs_id = store
        .campaign_memory(&camp_a)
        .unwrap()
        .summary
        .known_situation[0]
        .id
        .clone();
    let corrected_ws = store
        .correct_memory(CorrectMemoryInput {
            campaign_id: camp_a.clone(),
            target_kind: "observation".into(),
            record_id: debt_obs_id.clone(),
            new_value: "Controlada (20% do crédito)".into(),
            unit: None,
        })
        .unwrap();
    let mem = corrected_ws.memory.unwrap();
    assert_eq!(
        mem.summary.known_situation[0].display_value,
        "Controlada (20% do crédito)"
    );
    assert_eq!(
        mem.summary.known_situation[0].provenance.source_kind,
        "correction"
    );
    assert_eq!(
        mem.summary.known_situation[0]
            .provenance
            .replaces_id
            .as_deref(),
        Some(debt_obs_id.as_str())
    );
    assert!(
        mem.historical_records
            .iter()
            .any(|r| r.id == debt_obs_id && r.status == "corrected")
    );

    // M6.4: Update version/DLCs preserves old config and flags observations for reevaluation.
    let updated_ws = store
        .update_campaign_configuration(UpdateCampaignConfiguration {
            campaign_id: camp_a.clone(),
            game_version: "1.16.0".into(),
            active_dlcs: vec!["Sphere of Influence".into()],
            dlcs_confirmed: true,
            no_dlcs_confirmed: false,
        })
        .unwrap();
    assert_eq!(
        updated_ws.configuration.as_ref().unwrap().game_version,
        "1.16.0"
    );
    assert!(
        updated_ws.memory.as_ref().unwrap().summary.known_situation[0]
            .provenance
            .needs_reevaluation
    );
    assert_eq!(
        updated_ws.memory.as_ref().unwrap().summary.known_situation[0]
            .provenance
            .game_version,
        "1.15.0"
    );

    // M6.4 (C07): Branch for an earlier save copying objectives only.
    let branched_ws = store
        .branch_campaign_from_save(BranchCampaignInput {
            source_campaign_id: camp_a.clone(),
            copy_objectives: true,
            campaign: campaign_input("Campanha A — Save 1840"),
        })
        .unwrap();
    let branched_mem = branched_ws.memory.unwrap();
    assert_eq!(branched_mem.summary.objectives.len(), 1);
    assert_eq!(branched_mem.summary.confirmed_targets.len(), 1);
    assert!(branched_mem.summary.known_situation.is_empty());
    assert!(branched_ws.messages.is_empty());
    // Original campaign preserved intact.
    assert_eq!(
        store
            .campaign_memory(&camp_a)
            .unwrap()
            .summary
            .known_situation
            .len(),
        1
    );
}

#[test]
fn m4_failed_memory_write_rolls_back_and_preserves_completed_reply_and_prior_state() {
    use crate::memory::{
        EvidenceSource, ProposalKind, RawMemoryProposal,
        proposals::{MemoryConcept, ProposalCertainty},
        validate_and_classify_proposals,
    };

    let directory = TestDirectory::new();
    let mut store = directory.open();
    let ws = store.create_campaign(campaign_input("Rollback")).unwrap();
    let camp = ws.campaign_id.unwrap();

    let draft = store.selected_draft().unwrap();
    let p = store
        .prepare_chat_analysis(
            submission(&draft, 0, "Estou jogando com o Brasil.", &[]),
            "gpt-5",
        )
        .unwrap()
        .unwrap();
    store
        .finish_chat_analysis(
            &p.request.message_id,
            "completed",
            "Resposta legível preservada.",
            "Concluída",
        )
        .unwrap();

    // Inject a write failure on campaign_items to verify atomic rollback.
    store
        .connection
        .execute_batch(
            "CREATE TRIGGER fail_memory_write BEFORE INSERT ON campaign_items
             BEGIN SELECT RAISE(ABORT, 'simulated disk error'); END;",
        )
        .unwrap();

    let proposals = vec![
        RawMemoryProposal {
            concept: MemoryConcept::Indicator,
            key: "iron_price".into(),
            label: "Preço do ferro".into(),
            kind: ProposalKind::Statement,
            certainty: ProposalCertainty::Confirmed,
            value_type: "number".into(),
            text_value: None,
            number_value: Some(42.0),
            boolean_value: None,
            list_value: None,
            unit: Some("£".into()),
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            evidence_source: EvidenceSource::CurrentMessage,
            evidence_id: p.request.message_id.clone(),
            observed_in_game_date: None,
            rationale: "Informado.".into(),
        },
        RawMemoryProposal {
            concept: MemoryConcept::Country,
            key: "country".into(),
            label: "País".into(),
            kind: ProposalKind::Statement,
            certainty: ProposalCertainty::Confirmed,
            value_type: "text".into(),
            text_value: Some("Brasil".into()),
            number_value: None,
            boolean_value: None,
            list_value: None,
            unit: None,
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            evidence_source: EvidenceSource::CurrentMessage,
            evidence_id: p.request.message_id.clone(),
            observed_in_game_date: None,
            rationale: "Declarado.".into(),
        },
    ];
    let existing = store.existing_campaign_facts(&camp).unwrap();
    let change_set = validate_and_classify_proposals(
        &crate::game::victoria3::PRESET.memory,
        &proposals,
        &p.evidence_map,
        &existing,
    )
    .unwrap();

    assert!(
        store
            .commit_analysis_memory(
                &camp,
                &p.request.message_id,
                p.prepared_memory_revision,
                &change_set,
            )
            .is_err()
    );

    store
        .connection
        .execute_batch("DROP TRIGGER fail_memory_write;")
        .unwrap();

    // Neither observation nor country was partially committed, and revision stayed 0.
    let mem = store.campaign_memory(&camp).unwrap();
    assert_eq!(mem.memory_revision, 0);
    assert!(mem.summary.country.is_none());
    assert!(mem.summary.known_situation.is_empty());
    // Readable reply remains completed and intact.
    let analysis = store
        .chat_analysis(&camp, &draft.chat_id, &p.request.message_id)
        .unwrap();
    assert_eq!(analysis.status, "completed");
    assert_eq!(analysis.text, "Resposta legível preservada.");
}

#[test]
fn v6_migrates_populated_v5_atomically_and_restores_constraints() {
    let directory = TestDirectory::new();
    private_directory(&directory.0).unwrap();
    let database = directory.0.join("coplayer.sqlite3");
    {
        let conn = Connection::open(&database).unwrap();
        for schema in [
            include_str!("schema.sql"),
            include_str!("campaigns.sql"),
            include_str!("messages.sql"),
            include_str!("analyses.sql"),
            include_str!("memory.sql"),
        ] {
            conn.execute_batch(schema).unwrap();
        }

        conn.execute_batch(
            "INSERT INTO campaigns VALUES ('c','Legacy',1);
            INSERT INTO campaign_configurations VALUES ('v','c','1.15','[]',1,1,'player',1);
            INSERT INTO chats VALUES ('h','c','v','Chat','Draft',0,1,0);
            INSERT INTO local_selection VALUES (1,'c','h');
            INSERT INTO campaign_memory_state VALUES ('c',7,1);
            CREATE TABLE configurations_v6 (collision TEXT);",
        )
        .unwrap();
    }

    assert!(Store::open(&directory.0).is_err());
    {
        let conn = Connection::open(&database).unwrap();
        assert_eq!(
            conn.pragma_query_value::<u32, _>(None, "user_version", |row| row.get(0))
                .unwrap(),
            5
        );
        assert!(conn.prepare("SELECT game_id FROM campaigns").is_err());
        conn.execute_batch("DROP TABLE configurations_v6").unwrap();
    }

    let store = directory.open();
    let ws = store.workspace().unwrap();
    assert_eq!(ws.campaigns[0].game.game_id, Some("victoria3"));
    assert_eq!(ws.chats[0].draft, "Draft");
    assert_eq!(store.memory_revision("c").unwrap(), 7);
    let conn = &store.connection;
    assert!(
        conn.pragma_query_value::<bool, _>(None, "foreign_keys", |row| row.get(0))
            .unwrap()
    );
    assert!(
        !conn
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    assert!(
        conn.execute("UPDATE campaigns SET game_id='other'", [])
            .is_err()
    );
    assert!(
        conn.execute("UPDATE campaign_configurations SET game_version='2'", [])
            .is_err()
    );
}

#[test]
fn custom_game_survives_configuration_changes_reopen_and_branch_override() {
    use crate::memory::{BranchCampaignInput, UpdateCampaignConfiguration};

    let directory = TestDirectory::new();
    let mut store = directory.open();
    let mut input = campaign_input("Generic");
    input.game = crate::game::GameSelection::Custom {
        custom_name: " Example ".into(),
        process_hint: Some(" ExampleApp ".into()),
    };
    input.game_version.clear();
    input.dlcs_confirmed = false;
    input.no_dlcs_confirmed = false;
    let ws = store.create_campaign(input).unwrap();
    let id = ws.campaign_id.unwrap();
    let original = ws.configuration.unwrap();
    assert!(original.game_version.is_empty());
    assert!(!original.dlcs_confirmed);

    let updated = store
        .update_campaign_configuration(UpdateCampaignConfiguration {
            campaign_id: id.clone(),
            game_version: String::new(),
            active_dlcs: vec!["Extra".into()],
            dlcs_confirmed: false,
            no_dlcs_confirmed: false,
        })
        .unwrap()
        .configuration
        .unwrap();
    assert_ne!(updated.id, original.id);
    assert!(!updated.dlcs_confirmed);
    assert!(
        store
            .configuration_by_id(&id, &original.id)
            .unwrap()
            .active_dlcs
            .is_empty()
    );

    store
        .branch_campaign_from_save(BranchCampaignInput {
            source_campaign_id: id,
            copy_objectives: false,
            campaign: campaign_input("Earlier"),
        })
        .unwrap();
    drop(store);

    let ws = directory.open().workspace().unwrap();
    assert_eq!(ws.campaigns.len(), 2);
    for campaign in ws.campaigns {
        assert_eq!(campaign.game.display_name, "Example");
        assert_eq!(campaign.game.process_hint.as_deref(), Some("ExampleApp"));
    }
    assert!(!ws.configuration.unwrap().dlcs_confirmed);
}

#[test]
fn v7_knowledge_settings_and_retrieval_records_persist_and_map_games() {
    let directory = TestDirectory::new();
    let message_id = {
        let mut store = directory.open();
        assert!(store.save_knowledge_settings(true, "").is_err());
        assert!(
            store
                .save_knowledge_settings(true, "http://example.org:8000")
                .is_err()
        );
        let saved = store
            .save_knowledge_settings(true, "http://localhost:8000/")
            .unwrap();
        assert!(saved.enabled);
        assert_eq!(saved.api_url, "http://127.0.0.1:8000");

        store.create_campaign(campaign_input("Brasil")).unwrap();
        let target = store.selected_draft().unwrap();
        let prepared = store
            .prepare_chat_analysis(
                submission(&target, 0, "Quanto custa a ferrovia?", &[]),
                "model",
            )
            .unwrap()
            .unwrap();
        assert_eq!(prepared.retrieval.game_id.as_deref(), Some("victoria_3"));

        let record = crate::knowledge::RetrievalRecord {
            status: "attached".into(),
            outcome: "attached".into(),
            detail: "1 evidência(s) da base (snapshot #3, v1.15.0) enviadas ao ChatGPT.".into(),
            snapshot_id: Some(3),
            evidence_count: 1,
            sources: Vec::new(),
        };
        store
            .record_retrieval(&prepared.request.message_id, &record)
            .unwrap();
        store
            .finish_chat_analysis(
                &prepared.request.message_id,
                "completed",
                "Resposta com base.",
                "Ok",
            )
            .unwrap();

        let custom_frontier = crate::campaign::NewCampaign {
            game: crate::game::GameSelection::Custom {
                custom_name: "Frontier Ledger".into(),
                process_hint: None,
            },
            name: "Isolamento".into(),
            game_version: "1.0".into(),
            active_dlcs: vec![],
            dlcs_confirmed: false,
            no_dlcs_confirmed: false,
        };
        store.create_campaign(custom_frontier).unwrap();
        let fl_target = store.selected_draft().unwrap();
        let fl_prepared = store
            .prepare_chat_analysis(
                submission(&fl_target, 0, "Quanto custa a ferrovia?", &[]),
                "model",
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            fl_prepared.retrieval.game_id.as_deref(),
            Some("frontier_ledger")
        );

        prepared.request.message_id
    };

    let store = directory.open();
    let settings = store.knowledge_settings().unwrap();
    assert!(settings.enabled);
    assert_eq!(settings.api_url, "http://127.0.0.1:8000");

    let campaigns = store.workspace().unwrap().campaigns;
    let brasil = campaigns.iter().find(|c| c.name == "Brasil").unwrap();
    let state = store.select_campaign(&brasil.id).unwrap();
    let message = state
        .messages
        .iter()
        .find(|item| item.id == message_id)
        .unwrap();
    let analysis = message.analysis.as_ref().unwrap();
    assert_eq!(analysis.retrieval_status, "attached");
    assert_eq!(analysis.retrieval_snapshot_id, Some(3));
    assert_eq!(analysis.retrieval_evidence_count, 1);
    assert!(analysis.retrieval_detail.contains("enviadas ao ChatGPT"));
}

#[test]
fn v8_capture_shortcut_setting_persists_and_migration_preserves_v7_data() {
    let directory = TestDirectory::new();
    private_directory(&directory.0).unwrap();
    let database = directory.0.join("coplayer.sqlite3");
    {
        let connection = Connection::open(&database).unwrap();
        for schema in [
            include_str!("schema.sql"),
            include_str!("campaigns.sql"),
            include_str!("messages.sql"),
            include_str!("analyses.sql"),
            include_str!("memory.sql"),
            include_str!("knowledge.sql"),
        ] {
            connection.execute_batch(schema).unwrap();
        }
        connection
            .execute_batch(
                "INSERT INTO knowledge_settings (singleton, enabled, api_url)
                 VALUES (1, 1, 'http://127.0.0.1:8000');
                 CREATE TABLE app_settings (collision TEXT);",
            )
            .unwrap();
    }

    assert!(Store::open(&directory.0).is_err());
    {
        let connection = Connection::open(&database).unwrap();
        assert_eq!(
            connection
                .pragma_query_value::<u32, _>(None, "user_version", |row| row.get(0))
                .unwrap(),
            7
        );
        connection
            .execute_batch("DROP TABLE app_settings;")
            .unwrap();
    }

    let store = directory.open();
    assert!(store.knowledge_settings().unwrap().enabled);
    assert_eq!(store.capture_shortcut().unwrap(), None);
    assert_eq!(
        store
            .connection
            .pragma_query_value::<u32, _>(None, "user_version", |row| row.get(0))
            .unwrap(),
        19
    );
    drop(store);

    let mut store = directory.open();
    store
        .save_capture_shortcut(Some("shift+super+KeyP"))
        .unwrap();
    drop(store);

    let store = directory.open();
    assert_eq!(
        store.capture_shortcut().unwrap().as_deref(),
        Some("shift+super+KeyP")
    );
    drop(store);

    let mut store = directory.open();
    store.save_capture_shortcut(None).unwrap();
    drop(store);

    let store = directory.open();
    assert_eq!(store.capture_shortcut().unwrap(), None);
}

#[test]
fn sqlite_v8_to_v9_migration_defaults_existing_analyses_and_persists_provider_settings() {
    let directory = TestDirectory::new();
    let database = directory.0.join("coplayer.sqlite3");
    private_directory(&directory.0).unwrap();

    {
        let connection = Connection::open(&database).unwrap();
        for schema in [
            include_str!("schema.sql"),
            include_str!("campaigns.sql"),
            include_str!("messages.sql"),
            include_str!("analyses.sql"),
            include_str!("memory.sql"),
            include_str!("games.sql"),
            include_str!("knowledge.sql"),
            include_str!("settings.sql"),
        ] {
            connection.execute_batch(schema).unwrap();
        }
        connection
            .execute_batch(
                "INSERT INTO campaigns (id, name, created_at_ms, game_kind, game_id)
                 VALUES ('camp-1', 'Brasil', 1, 'builtin', 'victoria3');
                 INSERT INTO campaign_configurations
                 VALUES ('cfg-1', 'camp-1', '1.15.0', '[]', 1, 1, 'player', 1);
                 INSERT INTO chats
                 VALUES ('chat-1', 'camp-1', 'cfg-1', 'Chat', '', 0, 1, 1);
                 INSERT INTO messages
                 VALUES ('msg-1', 'camp-1', 'chat-1', 'cfg-1', 0, 'Pergunta v8', 'local_only', 10);
                 INSERT INTO chat_analyses (message_id, model, status, response, detail)
                 VALUES ('msg-1', 'gpt-5', 'completed', 'Resposta v8', 'OK');",
            )
            .unwrap();
    }

    let mut store = directory.open();
    assert_eq!(
        store
            .connection
            .pragma_query_value::<u32, _>(None, "user_version", |row| row.get(0))
            .unwrap(),
        19
    );
    let migrated = store.chat_analysis("camp-1", "chat-1", "msg-1").unwrap();
    assert_eq!(migrated.provider, "chatgpt");
    assert_eq!(
        store.provider_settings().unwrap(),
        crate::provider::ProviderSettings::default()
    );

    assert!(
        store
            .connection
            .execute(
                "INSERT INTO provider_settings (singleton, active_provider, opencode_go_model)
                 VALUES (1, 'invalid_provider', '')",
                [],
            )
            .is_err()
    );

    store
        .save_active_provider(crate::provider::ActiveProviderKind::OpencodeGo)
        .unwrap();
    store.save_opencode_go_model("kimi-k2.5").unwrap();
    drop(store);

    let mut reopened = directory.open();
    let settings = reopened.provider_settings().unwrap();
    assert_eq!(
        settings.active_provider,
        crate::provider::ActiveProviderKind::OpencodeGo
    );
    assert_eq!(settings.opencode_go_model, "kimi-k2.5");

    reopened.select_chat("camp-1", "chat-1").unwrap();
    let target = reopened.selected_draft().unwrap();
    let prepared = reopened
        .prepare_submission(
            crate::campaign::ChatSubmission::Draft(submission(
                &target,
                0,
                "Pergunta OpenCode",
                &[],
            )),
            crate::provider::ActiveProviderKind::OpencodeGo,
            "kimi-k2.5",
            crate::memory::TokenBudget::for_limits(Some(64_000), Some(8_000)),
        )
        .unwrap()
        .unwrap();
    let saved = reopened
        .chat_analysis("camp-1", "chat-1", &prepared.request.message_id)
        .unwrap();
    assert_eq!(saved.provider, "opencode_go");
    assert_eq!(saved.model, "kimi-k2.5");
}

#[test]
fn v10_keeps_the_message_origin_of_existing_pending_confirmations() {
    let directory = TestDirectory::new();
    private_directory(&directory.0).unwrap();
    {
        let db = Connection::open(directory.0.join("coplayer.sqlite3")).unwrap();
        for schema in [
            include_str!("schema.sql"),
            include_str!("campaigns.sql"),
            include_str!("messages.sql"),
            include_str!("analyses.sql"),
            include_str!("memory.sql"),
            include_str!("games.sql"),
            include_str!("knowledge.sql"),
            include_str!("settings.sql"),
            include_str!("providers.sql"),
        ] {
            db.execute_batch(schema).unwrap();
        }
        db.execute_batch(r#"
            INSERT INTO campaigns VALUES ('c','Synthetic',1,'builtin','victoria3',NULL,NULL);
            INSERT INTO campaign_configurations VALUES ('cfg','c','1','[]',1,1,'player',1);
            INSERT INTO chats(id,campaign_id,configuration_id,title,created_at_ms) VALUES ('chat','c','cfg','Test',1);
            INSERT INTO messages VALUES ('m','c','chat','cfg',0,'Historical question','local_only',2);
            INSERT INTO campaign_pending_confirmations
                (id,campaign_id,chat_id,message_id,configuration_id,target_table,concept,canonical_key,
                 label,proposal_kind,certainty,reason,value_type,value_json,evidence_source,
                 evidence_id,observed_at_ms,rationale,status,created_at_ms)
            VALUES ('p','c','chat','m','cfg','item','country','country','Country','observation',
                    'uncertain','uncertain_reading','text','"Brazil"','current_message','m',2,'Test','pending',3);
        "#).unwrap();
    }

    let mut db = directory.open();
    let memory = db.campaign_memory("c").unwrap();
    assert_eq!(
        memory.pending_confirmations[0].message_id.as_deref(),
        Some("m")
    );
    db.resolve_confirmation("c", "p", true).unwrap();
    let origin: String = db.connection.query_row(
        "SELECT origin_message_id FROM campaign_items WHERE campaign_id='c' AND canonical_key='country'",
        [],|row|row.get(0)).unwrap();
    assert_eq!(origin, "m");
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn legacy_mcp_permissions_keep_scope_without_broadening_writes() {
    let directory = tempfile::tempdir().unwrap();
    let db = Store::open(directory.path()).unwrap();
    db.connection.execute("INSERT OR REPLACE INTO app_settings(singleton,mcp_policy) VALUES(1,?1)",
        [r#"{"activeOnly":true,"mode":"automatic","categories":["decision"],"allowCaptures":false}"#]).unwrap();
    let policy = db.mcp_policy().unwrap();
    assert!(policy.active_only);
    assert!(!policy.automatic);
}

#[test]
fn poe2_campaign_reopens_and_retrieves_only_with_the_selected_game_identity() {
    let directory = TestDirectory::new();
    let mut input = campaign_input("New character");
    input.game = crate::game::GameSelection::Builtin {
        game_id: "poe2".into(),
    };
    input.game_version = "1.0.0".into();
    input.dlcs_confirmed = false;
    input.no_dlcs_confirmed = false;

    let mut store = directory.open();
    store.create_campaign(campaign_input("Existing")).unwrap();
    store.create_campaign(input).unwrap();
    drop(store);

    let mut store = directory.open();
    let origin = store.selected_draft().unwrap();
    let prepared = store
        .prepare_chat_analysis(submission(&origin, 0, "Freythorn?", &[]), "model")
        .unwrap()
        .unwrap();
    assert_eq!(prepared.retrieval.game_id.as_deref(), Some("poe2"));
    assert_eq!(prepared.retrieval.game_version, "latest");
    assert!(prepared.retrieval.settings.enabled);
    assert!(prepared.retrieval.settings.api_url.is_empty());

    let prompt =
        crate::game::compose_instructions(&prepared.request.game, crate::i18n::Locale::PtBr);
    assert!(prompt.contains("Path of Exile 2"));
    assert!(!prompt.contains("Victoria 3"));

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let context = store.shared_context(&origin.campaign_id).unwrap();
        assert_eq!(context["captureGuidance"]["manualOnly"], true);
        let plan = store
            .shared_rules_plan(&origin.campaign_id, "Freythorn?".into())
            .unwrap();
        assert_eq!(plan.game_id, prepared.retrieval.game_id);
    }
}

#[test]
fn locale_migration_v16_to_v17_preserves_settings_and_validates_values() {
    let _guard = crate::i18n::set_test_locale(crate::i18n::Locale::En);
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store
        .save_capture_shortcut(Some("CommandOrControl+Shift+8"))
        .unwrap();
    assert_eq!(store.locale().unwrap(), None);

    store.set_locale(crate::i18n::Locale::En).unwrap();
    assert_eq!(store.locale().unwrap(), Some(crate::i18n::Locale::En));
    assert_eq!(
        store.capture_shortcut().unwrap().as_deref(),
        Some("CommandOrControl+Shift+8")
    );

    let invalid = store.connection.execute(
        "UPDATE app_settings SET locale = 'fr' WHERE singleton = 1",
        [],
    );
    assert!(invalid.is_err());

    drop(store);

    let reopened = directory.open();
    assert_eq!(reopened.locale().unwrap(), Some(crate::i18n::Locale::En));
    assert_eq!(
        reopened.capture_shortcut().unwrap().as_deref(),
        Some("CommandOrControl+Shift+8")
    );

    let version: u32 = reopened
        .connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 19);
}

#[test]
fn distinct_game_versions_returns_recency_ordered_versions_for_builtin_and_custom_games() {
    let directory = TestDirectory::new();
    let mut store = directory.open();

    assert!(
        store
            .distinct_game_versions(Some("victoria3"), None)
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .distinct_game_versions(None, Some("   "))
            .unwrap()
            .is_empty()
    );

    let mut v1 = campaign_input("Vic Old");
    v1.game_version = "1.8.0".into();
    store.create_campaign(v1).unwrap();

    let mut v2 = campaign_input("Vic New");
    v2.game_version = "1.9.8".into();
    store.create_campaign(v2).unwrap();

    let mut v3 = campaign_input("Vic Repeat");
    v3.game_version = "1.8.0".into();
    store.create_campaign(v3).unwrap();

    let mut poe = campaign_input("PoE2 Run");
    poe.game = crate::game::GameSelection::Builtin {
        game_id: "poe2".into(),
    };
    poe.game_version = "0.2.0b".into();
    poe.dlcs_confirmed = false;
    poe.no_dlcs_confirmed = false;
    store.create_campaign(poe).unwrap();

    let mut custom_empty = campaign_input("Custom Empty");
    custom_empty.game = crate::game::GameSelection::Custom {
        custom_name: "Frontier Ledger".into(),
        process_hint: None,
    };
    custom_empty.game_version = "".into();
    custom_empty.dlcs_confirmed = false;
    custom_empty.no_dlcs_confirmed = false;
    store.create_campaign(custom_empty).unwrap();

    let mut custom_v1 = campaign_input("Custom Run 1");
    custom_v1.game = crate::game::GameSelection::Custom {
        custom_name: "Frontier Ledger".into(),
        process_hint: None,
    };
    custom_v1.game_version = "1.2".into();
    custom_v1.dlcs_confirmed = false;
    custom_v1.no_dlcs_confirmed = false;
    store.create_campaign(custom_v1).unwrap();

    let mut custom_v2 = campaign_input("Custom Run 2");
    custom_v2.game = crate::game::GameSelection::Custom {
        custom_name: "  frontier ledger ".into(),
        process_hint: None,
    };
    custom_v2.game_version = "1.4".into();
    custom_v2.dlcs_confirmed = false;
    custom_v2.no_dlcs_confirmed = false;
    store.create_campaign(custom_v2).unwrap();

    assert_eq!(
        store
            .distinct_game_versions(Some("victoria3"), None)
            .unwrap(),
        vec!["1.8.0", "1.9.8"]
    );
    assert!(
        store
            .distinct_game_versions(Some("poe2"), None)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store
            .distinct_game_versions(None, Some("FRONTIER LEDGER"))
            .unwrap(),
        vec!["1.4", "1.2"]
    );
}

#[test]
fn resolve_confirmation_with_edited_value_and_resolve_open_question() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path()).unwrap();
    let workspace = store.create_campaign(campaign_input("Brazil")).unwrap();
    let campaign_id = workspace.campaign_id.unwrap();
    let chat_id = workspace.chat_id.unwrap();
    let chat = workspace.chats.into_iter().next().unwrap();

    let submitted = store
        .submit_message(crate::campaign::SubmitMessage {
            target: crate::campaign::DraftTarget {
                campaign_id: campaign_id.clone(),
                chat_id: chat_id.clone(),
                generation: chat.draft_generation,
            },
            revision: chat.revision,
            text: "Acho que o saldo está por volta de 1000.".into(),
            attachment_ids: vec![],
        })
        .unwrap();
    let message_id = submitted.messages[0].id.clone();

    let mut evidence = crate::memory::SubmittedEvidenceMap::default();
    evidence.insert(
        crate::memory::EvidenceSource::CurrentMessage,
        message_id.clone(),
        crate::memory::VerifiedEvidenceOrigin {
            chat_id: chat_id.clone(),
            message_id: Some(message_id.clone()),
            configuration_id: workspace.configuration.unwrap().id,
            observed_at_ms: 100,
            player_text: Some("Acho que o saldo está por volta de 1000.".into()),
        },
    );

    let proposals = vec![
        crate::memory::RawMemoryProposal {
            concept: crate::memory::proposals::MemoryConcept::Indicator,
            key: "weekly_balance".into(),
            label: "Saldo semanal".into(),
            kind: crate::memory::ProposalKind::Observation,
            certainty: crate::memory::proposals::ProposalCertainty::Uncertain,
            value_type: "number".into(),
            text_value: None,
            number_value: Some(1000.0),
            boolean_value: None,
            list_value: None,
            unit: Some("£".into()),
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            evidence_source: crate::memory::EvidenceSource::CurrentMessage,
            evidence_id: message_id.clone(),
            observed_in_game_date: None,
            rationale: "Número aproximado informado pelo jogador.".into(),
        },
        crate::memory::RawMemoryProposal {
            concept: crate::memory::proposals::MemoryConcept::OpenQuestion,
            key: "target_law".into(),
            label: "Qual lei você pretende aprovar primeiro?".into(),
            kind: crate::memory::ProposalKind::Suggestion,
            certainty: crate::memory::proposals::ProposalCertainty::Confirmed,
            value_type: "text".into(),
            text_value: Some("Definir prioridade entre Laissez-Faire e Agrarianismo.".into()),
            number_value: None,
            boolean_value: None,
            list_value: None,
            unit: None,
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            evidence_source: crate::memory::EvidenceSource::CurrentMessage,
            evidence_id: message_id.clone(),
            observed_in_game_date: None,
            rationale: "Necessário para comparar próximos passos.".into(),
        },
    ];

    let existing = store.existing_campaign_facts(&campaign_id).unwrap();
    let change_set = crate::memory::validate_and_classify_proposals(
        &crate::game::victoria3::PRESET.memory,
        &proposals,
        &evidence,
        &existing,
    )
    .unwrap();
    store
        .commit_analysis_memory(&campaign_id, &message_id, 0, &change_set)
        .unwrap();

    let memory = store.campaign_memory(&campaign_id).unwrap();
    assert_eq!(memory.pending_confirmations.len(), 1);
    assert_eq!(memory.summary.open_questions.len(), 1);

    let confirmation_id = memory.pending_confirmations[0].id.clone();
    let after_edit = store
        .resolve_confirmation_with_value(&campaign_id, &confirmation_id, true, Some("1450".into()))
        .unwrap();
    let updated_memory = after_edit.memory.unwrap();
    assert!(updated_memory.pending_confirmations.is_empty());
    let balance = updated_memory
        .summary
        .known_situation
        .iter()
        .find(|item| item.key == "weekly_balance")
        .unwrap();
    assert_eq!(balance.display_value, "1450 £");
    assert_eq!(balance.provenance.source_kind, "correction");

    let question_id = updated_memory.summary.open_questions[0].id.clone();
    let after_resolve = store
        .resolve_open_question(&campaign_id, &question_id)
        .unwrap();
    assert!(
        after_resolve
            .memory
            .unwrap()
            .summary
            .open_questions
            .is_empty()
    );
}

#[test]
fn v18_migration_preserves_app_settings_and_persists_updater_preferences() {
    let directory = TestDirectory::new();
    let mut store = directory.open();
    store.set_locale(crate::i18n::Locale::En).unwrap();
    store
        .connection
        .execute_batch(
            "ALTER TABLE app_settings DROP COLUMN include_prereleases;
             ALTER TABLE app_settings DROP COLUMN auto_check_updates;
             ALTER TABLE chat_analyses DROP COLUMN cited_sources_json;
             ALTER TABLE chat_analyses DROP COLUMN retrieval_sources_json;
             ALTER TABLE chat_analyses DROP COLUMN citation_status;
             ALTER TABLE chat_analyses DROP COLUMN retrieval_outcome;
             PRAGMA user_version = 17;",
        )
        .unwrap();
    drop(store);

    let mut store = directory.open();
    assert_eq!(store.locale().unwrap(), Some(crate::i18n::Locale::En));
    assert_eq!(
        store.updater_preferences().unwrap(),
        UpdaterPreferences {
            auto_check: true,
            include_prereleases: true,
        }
    );

    let saved = store
        .set_updater_preferences(UpdaterPreferences {
            auto_check: false,
            include_prereleases: false,
        })
        .unwrap();
    assert_eq!(
        saved,
        UpdaterPreferences {
            auto_check: false,
            include_prereleases: false,
        }
    );
    drop(store);

    let reopened = directory.open();
    assert_eq!(
        reopened.updater_preferences().unwrap(),
        UpdaterPreferences {
            auto_check: false,
            include_prereleases: false,
        }
    );
}

#[test]
fn v19_migration_and_independent_retrieval_citation_persistence() {
    use crate::knowledge::citations::KnowledgeSourceView;

    let directory = TestDirectory::new();
    let store = directory.open();
    store
        .connection
        .execute_batch(
            "ALTER TABLE chat_analyses DROP COLUMN cited_sources_json;
             ALTER TABLE chat_analyses DROP COLUMN retrieval_sources_json;
             ALTER TABLE chat_analyses DROP COLUMN citation_status;
             ALTER TABLE chat_analyses DROP COLUMN retrieval_outcome;
             PRAGMA user_version = 18;",
        )
        .unwrap();
    drop(store);

    let mut store = directory.open();
    let version: u32 = store
        .connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 19);

    store.create_campaign(campaign_input("PoE2")).unwrap();
    let target = store.selected_draft().unwrap();
    let campaign_id = target.campaign_id.clone();
    let chat_id = target.chat_id.clone();

    let attached_source = KnowledgeSourceView {
        citation_id: "note:42".into(),
        kind: "note".into(),
        label: "Essence Dowsing: Electricity".into(),
        source_label: "RePoE export".into(),
        provenance_id: "prov:atlas:42".into(),
        patch: Some("1.0.1.2.2".into()),
        limitations: vec!["partial_export_only".into()],
        stale_dependencies: false,
    };
    let prepared = store
        .prepare_chat_analysis(submission(&target, 0, "Qual foco?", &[]), "gpt-5")
        .unwrap()
        .unwrap();
    let record = crate::knowledge::RetrievalRecord {
        status: "attached".into(),
        outcome: "attached".into(),
        detail: "1 evidência(s) da base.".into(),
        snapshot_id: Some(12),
        evidence_count: 1,
        sources: vec![attached_source.clone()],
    };
    store
        .record_retrieval(&prepared.request.message_id, &record)
        .unwrap();
    let pending = store
        .chat_analysis(&campaign_id, &chat_id, &prepared.request.message_id)
        .unwrap();
    assert_eq!(pending.retrieval_outcome, "attached");
    assert_eq!(pending.citation_status, "pending");
    assert_eq!(pending.retrieval_sources.len(), 1);
    assert!(pending.cited_sources.is_empty());

    store
        .finish_chat_analysis_with_citations(
            &prepared.request.message_id,
            "completed",
            "Compare conforme seu objetivo.",
            "Concluída",
            "none_cited",
            &[],
        )
        .unwrap();
    let uncited = store
        .chat_analysis(&campaign_id, &chat_id, &prepared.request.message_id)
        .unwrap();
    assert_eq!(uncited.retrieval_outcome, "attached");
    assert_eq!(uncited.citation_status, "none_cited");
    assert_eq!(uncited.retrieval_sources, vec![attached_source.clone()]);
    assert!(uncited.cited_sources.is_empty());

    let target2 = store.selected_draft().unwrap();
    let prepared2 = store
        .prepare_chat_analysis(submission(&target2, 1, "E agora?", &[]), "gpt-5")
        .unwrap()
        .unwrap();
    store
        .record_retrieval(&prepared2.request.message_id, &record)
        .unwrap();
    store
        .finish_chat_analysis_with_citations(
            &prepared2.request.message_id,
            "completed",
            "Resposta verificada.",
            "Concluída",
            "verified",
            std::slice::from_ref(&attached_source),
        )
        .unwrap();

    let forked = store.fork_chat(&campaign_id, &chat_id).unwrap();
    let forked_verified = forked
        .messages
        .iter()
        .find_map(|msg| {
            msg.analysis
                .as_ref()
                .filter(|a| a.text == "Resposta verificada.")
        })
        .unwrap();
    assert_eq!(forked_verified.retrieval_outcome, "attached");
    assert_eq!(forked_verified.citation_status, "verified");
    assert_eq!(
        forked_verified.retrieval_sources,
        vec![attached_source.clone()]
    );
    assert_eq!(forked_verified.cited_sources, vec![attached_source]);
}
