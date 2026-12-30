use super::*;
use crate::campaign::{Campaign, Chat, Configuration, NewCampaign, Workspace, bounded_text};
use crate::game::GameSelection;

pub(super) fn entity_id(kind: &str) -> String {
    identifier().replacen("attachment", kind, 1)
}

pub(super) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn read_game(row: &rusqlite::Row<'_>) -> rusqlite::Result<GameSelection> {
    match row.get::<_, String>("game_kind")?.as_str() {
        "builtin" => Ok(GameSelection::Builtin {
            game_id: row.get("game_id")?,
        }),
        "custom" => Ok(GameSelection::Custom {
            custom_name: row.get("custom_game_name")?,
            process_hint: row.get("process_hint")?,
        }),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}

pub(super) fn insert_campaign(
    tx: &Connection,
    id: &str,
    input: &NewCampaign,
    timestamp: i64,
) -> Result<(), String> {
    let game = input.game.resolve()?.view;
    let custom_name = game.game_id.is_none().then_some(&game.display_name);

    tx.execute(
        "INSERT INTO campaigns (id, name, created_at_ms, game_kind, game_id, custom_game_name, process_hint)
         VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![id,input.name,timestamp,game.kind,game.game_id,custom_name,game.process_hint],
    ).map_err(failure)?;

    Ok(())
}

pub(super) fn insert_configuration(
    tx: &Connection,
    campaign_id: &str,
    config_id: &str,
    input: &NewCampaign,
    timestamp: i64,
) -> Result<(), String> {
    tx.execute(
        "INSERT INTO campaign_configurations VALUES (?1,?2,?3,?4,?5,?6,'player',?7)",
        params![
            config_id,
            campaign_id,
            input.game_version,
            serde_json::to_string(&input.active_dlcs).map_err(failure)?,
            input.dlcs_confirmed,
            input.no_dlcs_confirmed,
            timestamp
        ],
    )
    .map_err(failure)?;

    Ok(())
}

impl Store {
    pub(crate) fn campaign_game(&self, id: &str) -> Result<GameSelection, String> {
        self.connection
            .query_row(
                "SELECT game_kind,game_id,custom_game_name,process_hint FROM campaigns WHERE id=?1",
                [id],
                read_game,
            )
            .map_err(failure)
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn active_game(&self) -> Result<Option<crate::game::ResolvedGame>, String> {
        self.connection
            .query_row(
                "SELECT game_kind, game_id, custom_game_name, process_hint
                 FROM campaigns JOIN local_selection ON campaigns.id=local_selection.campaign_id
                 WHERE singleton=1",
                [],
                read_game,
            )
            .optional()
            .map_err(failure)?
            .map(|game| game.resolve())
            .transpose()
    }

    pub fn workspace(&self) -> Result<Workspace, String> {
        let mut statement = self
            .connection
            .prepare("SELECT id, name, created_at_ms, game_kind,game_id,custom_game_name,process_hint FROM campaigns ORDER BY created_at_ms, id")
            .map_err(failure)?;
        let campaigns = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    read_game(row)?,
                ))
            })
            .map_err(failure)?
            .map(|row| {
                let (id, name, created_at_ms, game) = row.map_err(failure)?;

                Ok(Campaign {
                    game: game.resolve()?.view,
                    id,
                    name,
                    created_at_ms,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let selection: Option<(String, String)> = self
            .connection
            .query_row(
                "SELECT campaign_id, chat_id FROM local_selection WHERE singleton=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(failure)?;
        let (campaign_id, chat_id) = selection
            .map(|(a, b)| (Some(a), Some(b)))
            .unwrap_or_default();
        let mut chats = Vec::new();
        let mut configuration = None;
        let mut memory = None;
        if let (Some(campaign), Some(chat)) = (&campaign_id, &chat_id) {
            let mut statement = self.connection.prepare("SELECT id, campaign_id, configuration_id, title, draft, revision, created_at_ms, draft_generation FROM chats WHERE campaign_id=?1 ORDER BY created_at_ms, id").map_err(failure)?;
            chats = statement
                .query_map([campaign], |row| {
                    Ok(Chat {
                        id: row.get(0)?,
                        campaign_id: row.get(1)?,
                        configuration_id: row.get(2)?,
                        title: row.get(3)?,
                        draft: row.get(4)?,
                        revision: row.get(5)?,
                        created_at_ms: row.get(6)?,
                        draft_generation: row.get(7)?,
                    })
                })
                .map_err(failure)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(failure)?;
            self.analysis_context(campaign, chat)?;
            configuration = Some(self.current_campaign_configuration(campaign)?);
            memory = Some(self.campaign_memory(campaign)?);
        }
        let attachments = match chat_id.as_deref() {
            Some(id) => self.previews(self.scoped_rows(None, Some(id), None)?)?,
            None => vec![],
        };
        let messages = match chat_id.as_deref() {
            Some(id) => self.messages(id)?,
            None => vec![],
        };
        Ok(Workspace {
            campaigns,
            campaign_id,
            chat_id,
            chats,
            configuration,
            memory,
            attachments,
            messages,
        })
    }
    /// Resolve an explicit owned chat, never infer it from the current UI selection.
    pub fn analysis_context(
        &self,
        campaign_id: &str,
        chat_id: &str,
    ) -> Result<Configuration, String> {
        let id: String = self
            .connection
            .query_row(
                "SELECT configuration_id FROM chats WHERE campaign_id=?1 AND id=?2",
                params![campaign_id, chat_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(failure)?
            .ok_or("Selecione um chat pertencente à campanha.")?;

        self.configuration_by_id(campaign_id, &id)
    }

    pub fn create_campaign(&mut self, input: NewCampaign) -> Result<Workspace, String> {
        let input = input.validate()?;
        let campaign = entity_id("campaign");
        let config = entity_id("configuration");
        let chat = entity_id("chat");
        let timestamp = now();

        let tx = self.connection.transaction().map_err(failure)?;
        insert_campaign(&tx, &campaign, &input, timestamp)?;
        insert_configuration(&tx, &campaign, &config, &input, timestamp)?;
        tx.execute("INSERT INTO chats (id,campaign_id,configuration_id,title,created_at_ms) VALUES (?1,?2,?3,'Primeira conversa',?4)", params![chat, campaign, config, timestamp]).map_err(failure)?;
        tx.execute(
            "INSERT OR REPLACE INTO local_selection VALUES (1,?1,?2)",
            params![campaign, chat],
        )
        .map_err(failure)?;
        tx.commit().map_err(failure)?;

        self.workspace()
    }

    pub fn select_chat(&self, campaign_id: &str, chat_id: &str) -> Result<Workspace, String> {
        self.analysis_context(campaign_id, chat_id)?;
        self.connection
            .execute(
                "INSERT OR REPLACE INTO local_selection VALUES (1,?1,?2)",
                params![campaign_id, chat_id],
            )
            .map_err(failure)?;

        self.workspace()
    }

    pub fn select_campaign(&self, campaign_id: &str) -> Result<Workspace, String> {
        let chat: String = self
            .connection
            .query_row(
                "SELECT id FROM chats WHERE campaign_id=?1 ORDER BY created_at_ms, id LIMIT 1",
                [campaign_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(failure)?
            .ok_or("Campanha indisponível.")?;

        self.select_chat(campaign_id, &chat)
    }

    /// Resolve the latest player-confirmed configuration for a campaign.
    pub fn current_campaign_configuration(
        &self,
        campaign_id: &str,
    ) -> Result<Configuration, String> {
        let id: String = self
            .connection
            .query_row(
                "SELECT id FROM campaign_configurations WHERE campaign_id=?1 ORDER BY created_at_ms DESC, rowid DESC LIMIT 1",
                [campaign_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(failure)?
            .ok_or("Campanha indisponível.")?;

        self.configuration_by_id(campaign_id, &id)
    }

    pub(super) fn configuration_by_id(
        &self,
        campaign_id: &str,
        configuration_id: &str,
    ) -> Result<Configuration, String> {
        let (mut config, dlcs, name, game) = self
            .connection
            .query_row(
                "SELECT c.id, c.campaign_id, c.game_version, c.active_dlcs,
                        c.dlcs_confirmed, c.no_dlcs_confirmed, c.source, c.created_at_ms,
                        g.name, g.game_kind, g.game_id, g.custom_game_name, g.process_hint
                 FROM campaign_configurations c JOIN campaigns g ON g.id=c.campaign_id
                 WHERE c.campaign_id=?1 AND c.id=?2",
                params![campaign_id, configuration_id],
                |row| {
                    Ok((
                        Configuration {
                            id: row.get(0)?,
                            campaign_id: row.get(1)?,
                            game_version: row.get(2)?,
                            active_dlcs: vec![],
                            dlcs_confirmed: row.get(4)?,
                            no_dlcs_confirmed: row.get(5)?,
                            source: row.get(6)?,
                            created_at_ms: row.get(7)?,
                        },
                        row.get::<_, String>(3)?,
                        row.get("name")?,
                        read_game(row)?,
                    ))
                },
            )
            .optional()
            .map_err(failure)?
            .ok_or("Configuração de origem indisponível nesta campanha.")?;
        config.active_dlcs = serde_json::from_str(&dlcs).map_err(failure)?;

        NewCampaign {
            game,
            name,
            game_version: config.game_version.clone(),
            active_dlcs: config.active_dlcs.clone(),
            dlcs_confirmed: config.dlcs_confirmed,
            no_dlcs_confirmed: config.no_dlcs_confirmed,
        }
        .validate()?;

        Ok(config)
    }

    pub fn create_chat(&mut self, campaign_id: &str, title: &str) -> Result<Workspace, String> {
        let title = bounded_text(title, 120, "Informe o título do chat (até 120 bytes).")?;
        let config: String = self.connection.query_row("SELECT id FROM campaign_configurations WHERE campaign_id=?1 ORDER BY created_at_ms DESC, rowid DESC LIMIT 1", [campaign_id], |row| row.get(0)).optional().map_err(failure)?.ok_or("Campanha indisponível.")?;
        let chat = entity_id("chat");

        let tx = self.connection.transaction().map_err(failure)?;
        tx.execute("INSERT INTO chats (id,campaign_id,configuration_id,title,created_at_ms) VALUES (?1,?2,?3,?4,?5)", params![chat, campaign_id, config, title, now()]).map_err(failure)?;
        tx.execute(
            "INSERT OR REPLACE INTO local_selection VALUES (1,?1,?2)",
            params![campaign_id, chat],
        )
        .map_err(failure)?;
        tx.commit().map_err(failure)?;

        self.workspace()
    }

    pub fn save_draft(
        &self,
        campaign_id: &str,
        chat_id: &str,
        revision: i64,
        draft: &str,
    ) -> Result<Workspace, String> {
        if draft.len() > crate::memory::MAX_TEXT_SAFETY_BYTES || draft.contains('\0') {
            return Err(
                "O rascunho excedeu o limite local de texto ou contém caracteres nulos.".into(),
            );
        }

        let changed = self.connection.execute("UPDATE chats SET draft=?1, revision=revision+1 WHERE campaign_id=?2 AND id=?3 AND revision=?4", params![draft, campaign_id, chat_id, revision]).map_err(failure)?;
        if changed != 1 {
            return Err(
                "Chat indisponível ou alterado. Reabra o chat antes de salvar novamente.".into(),
            );
        }

        self.workspace()
    }

    pub fn distinct_game_versions(
        &self,
        game_id: Option<&str>,
        custom_name: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let mut versions = Vec::new();

        if let Some(id) = game_id.map(str::trim).filter(|id| !id.is_empty()) {
            let mut statement = self
                .connection
                .prepare(
                    "SELECT trim(cc.game_version) AS version
                     FROM campaign_configurations cc
                     JOIN campaigns c ON c.id = cc.campaign_id
                     WHERE c.game_kind = 'builtin'
                       AND c.game_id = ?1
                       AND trim(cc.game_version) != ''
                       AND lower(trim(cc.game_version)) != 'latest'
                     GROUP BY trim(cc.game_version)
                     ORDER BY MAX(cc.created_at_ms) DESC, MAX(cc.rowid) DESC",
                )
                .map_err(failure)?;

            let rows = statement
                .query_map([id], |row| row.get::<_, String>(0))
                .map_err(failure)?;

            for row in rows {
                versions.push(row.map_err(failure)?);
            }

            return Ok(versions);
        }

        let Some(name) = custom_name.map(str::trim).filter(|name| !name.is_empty()) else {
            return Ok(versions);
        };

        let mut statement = self
            .connection
            .prepare(
                "SELECT trim(cc.game_version) AS version
                 FROM campaign_configurations cc
                 JOIN campaigns c ON c.id = cc.campaign_id
                 WHERE c.game_kind = 'custom'
                   AND lower(trim(c.custom_game_name)) = lower(trim(?1))
                   AND trim(cc.game_version) != ''
                   AND lower(trim(cc.game_version)) != 'latest'
                 GROUP BY trim(cc.game_version)
                 ORDER BY MAX(cc.created_at_ms) DESC, MAX(cc.rowid) DESC",
            )
            .map_err(failure)?;

        let rows = statement
            .query_map([name], |row| row.get::<_, String>(0))
            .map_err(failure)?;

        for row in rows {
            versions.push(row.map_err(failure)?);
        }

        Ok(versions)
    }

    pub fn knowledge_settings(&self) -> Result<crate::knowledge::KnowledgeSettings, String> {
        let settings = self
            .connection
            .query_row(
                "SELECT enabled, api_url FROM knowledge_settings WHERE singleton = 1",
                [],
                |row| {
                    Ok(crate::knowledge::KnowledgeSettings {
                        enabled: row.get(0)?,
                        api_url: row.get(1)?,
                    })
                },
            )
            .optional()
            .map_err(failure)?;

        Ok(settings.unwrap_or_default())
    }

    pub fn save_knowledge_settings(
        &mut self,
        enabled: bool,
        api_url: &str,
    ) -> Result<crate::knowledge::KnowledgeSettings, String> {
        let normalized_url = crate::knowledge::client::validate_api_url(api_url)?;

        if enabled && normalized_url.is_empty() {
            return Err(crate::i18n::pick(
                "Enter the knowledge base URL (e.g. https://content.example.com or http://127.0.0.1:8000) to enable it.",
                "Informe o endereço da base de conhecimento (ex.: https://content.example.com ou http://127.0.0.1:8000) para ativá-la.",
            )
            .into());
        }

        crate::knowledge::client::clear_rule_cache();

        self.connection
            .execute(
                "INSERT INTO knowledge_settings (singleton, enabled, api_url)
                 VALUES (1, ?1, ?2)
                 ON CONFLICT(singleton) DO UPDATE SET enabled = excluded.enabled, api_url = excluded.api_url",
                params![enabled, normalized_url],
            )
            .map_err(failure)?;

        Ok(crate::knowledge::KnowledgeSettings {
            enabled,
            api_url: normalized_url,
        })
    }

    #[cfg(any(test, target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn capture_shortcut(&self) -> Result<Option<String>, String> {
        self.connection
            .query_row(
                "SELECT capture_shortcut FROM app_settings WHERE singleton = 1",
                [],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map_err(failure)
            .map(Option::flatten)
            .map(|value| value.filter(|shortcut| !shortcut.is_empty()))
    }

    #[cfg(any(test, target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn save_capture_shortcut(&mut self, shortcut: Option<&str>) -> Result<(), String> {
        self.connection
            .execute(
                "INSERT INTO app_settings (singleton, capture_shortcut)
                 VALUES (1, ?1)
                 ON CONFLICT(singleton) DO UPDATE SET capture_shortcut = excluded.capture_shortcut",
                [shortcut],
            )
            .map_err(failure)?;

        Ok(())
    }

    pub fn provider_settings(&self) -> Result<crate::provider::ProviderSettings, String> {
        let row = self
            .connection
            .query_row(
                "SELECT active_provider, opencode_go_model FROM provider_settings WHERE singleton = 1",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(failure)?;

        let Some((active_raw, opencode_go_model)) = row else {
            return Ok(crate::provider::ProviderSettings::default());
        };

        Ok(crate::provider::ProviderSettings {
            active_provider: crate::provider::ActiveProviderKind::from_db(&active_raw)?,
            opencode_go_model,
        })
    }

    pub fn save_active_provider(
        &mut self,
        provider: crate::provider::ActiveProviderKind,
    ) -> Result<(), String> {
        self.connection
            .execute(
                "INSERT INTO provider_settings (singleton, active_provider, opencode_go_model)
                 VALUES (1, ?1, '')
                 ON CONFLICT(singleton) DO UPDATE SET active_provider = excluded.active_provider",
                [provider.as_str()],
            )
            .map_err(failure)?;

        Ok(())
    }

    pub fn save_opencode_go_model(&mut self, model: &str) -> Result<(), String> {
        let trimmed = model.trim();
        if trimmed.len() > 256 || trimmed.chars().any(char::is_control) {
            return Err("Identificador de modelo inválido.".into());
        }

        self.connection
            .execute(
                "INSERT INTO provider_settings (singleton, active_provider, opencode_go_model)
                 VALUES (1, 'chatgpt', ?1)
                 ON CONFLICT(singleton) DO UPDATE SET opencode_go_model = excluded.opencode_go_model",
                [trimmed],
            )
            .map_err(failure)?;

        Ok(())
    }
}
