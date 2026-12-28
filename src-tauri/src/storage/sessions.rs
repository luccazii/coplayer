use super::{Store, campaigns::now, failure, identifier};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CloseSession {
    pub campaign_id: String,
    pub session_id: String,
    pub memory_revision: i64,
    summary: String,
    outcomes: Vec<String>,
    next_actions: Vec<String>,
}

impl Store {
    fn active_session_campaign(
        &self,
        campaign: &str,
    ) -> Result<crate::campaign::DraftTarget, String> {
        self.check_scope(campaign)?;
        let target = self.selected_draft()?;
        if target.campaign_id != campaign {
            return Err("A campanha ativa mudou. Consulte o briefing novamente.".into());
        }

        Ok(target)
    }

    pub(crate) fn start_session(&self, campaign: &str) -> Result<Value, String> {
        let target = self.active_session_campaign(campaign)?;
        self.mcp_policy()?.require_updates()?;
        let mut briefing = self.session_briefing(campaign)?;
        if briefing["session"].is_object() {
            briefing["resumed"] = json!(true);

            return Ok(briefing);
        }

        let id = identifier();
        let started = now();
        let revision = self.memory_revision(campaign)?;
        self.connection.execute("INSERT INTO game_sessions(id,campaign_id,chat_id,memory_revision,started_at_ms) VALUES(?1,?2,?3,?4,?5)",
            params![id,campaign,target.chat_id,revision,started]).map_err(failure)?;
        briefing["session"] = session_info(&id, &target.chat_id, revision, started);
        briefing["resumed"] = json!(false);

        Ok(briefing)
    }

    pub(crate) fn session_briefing(&self, campaign: &str) -> Result<Value, String> {
        let target = self.active_session_campaign(campaign)?;
        let context = self.shared_context(campaign)?;
        let session = self
            .connection
            .query_row(
                "SELECT id,chat_id,memory_revision,started_at_ms FROM game_sessions
             WHERE campaign_id=?1 AND ended_at_ms IS NULL",
                [campaign],
                |r| {
                    Ok(session_info(
                        &r.get::<_, String>(0)?,
                        &r.get::<_, String>(1)?,
                        r.get(2)?,
                        r.get(3)?,
                    ))
                },
            )
            .optional()
            .map_err(failure)?;
        let previous = self.last_session_report(campaign)?;
        let mut briefing = json!({"campaignId":campaign,"name":context["name"],"game":context["game"],
            "configuration":context["configuration"],"memoryRevision":context["memoryRevision"],
            "selectedChatId":target.chat_id,"session":session,"lastClosedSession":previous,
            "freshness":context["freshness"],"memoryPolicy":context["memoryPolicy"],
            "latestCaptureId":context["captureGuidance"]["latestCaptureId"]});
        let mut items = context["activeItems"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        items.sort_by_key(|item| std::cmp::Reverse(item["provenance"]["observedAtMs"].as_i64()));
        for (concept, key) in [
            ("country", "country"),
            ("in_game_date", "inGameDate"),
            ("objective", "goals"),
            ("priority_order", "priorities"),
            ("goal_target", "targets"),
            ("decision", "strategyAndDecisions"),
            ("open_question", "outstandingActions"),
        ] {
            let matching = items.iter().filter(|item| item["concept"] == concept);
            let records: Vec<_> = matching.take(6).map(|item| {
                json!({"key":item["key"],"label":item["label"],"value":item["displayValue"].as_str().unwrap_or_default().chars().take(240).collect::<String>(),
                "observedAtMs":item["provenance"]["observedAtMs"],"stale":item["provenance"]["isStale"]})
            }).collect();
            briefing[key] = json!(records);
        }

        let plan = self.strategy(campaign, None)?;
        let remaining: Vec<_> = plan["actions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["status"] != "completed")
            .take(3)
            .collect();
        briefing["strategy"] =
            json!({"style":plan["style"],"version":plan["version"],"nextActions":remaining});

        Ok(briefing)
    }

    pub(super) fn last_session_report(&self, campaign: &str) -> Result<Option<Value>, String> {
        let raw: Option<String> = self
            .connection
            .query_row(
                "SELECT report FROM game_sessions WHERE campaign_id=?1 AND ended_at_ms IS NOT NULL
             ORDER BY ended_at_ms DESC,rowid DESC LIMIT 1",
                [campaign],
                |r| r.get(0),
            )
            .optional()
            .map_err(failure)?;

        raw.map(|s| serde_json::from_str(&s).map_err(failure))
            .transpose()
    }

    pub(crate) fn close_session(&self, input: &CloseSession) -> Result<(Value, bool), String> {
        let campaign = &input.campaign_id;
        self.active_session_campaign(campaign)?;
        self.mcp_policy()?.require_updates()?;
        let valid = |lines: &[String]| {
            lines.len() <= 5
                && lines
                    .iter()
                    .all(|s| !s.trim().is_empty() && s.chars().count() <= 160)
        };
        if input.summary.trim().is_empty()
            || input.summary.chars().count() > 600
            || !valid(&input.outcomes)
            || !valid(&input.next_actions)
        {
            return Err("Resumo ou lista de ações inválidos.".into());
        }

        let mut report = json!({"sessionId":input.session_id,"memoryRevision":input.memory_revision,"summary":input.summary,"outcomes":input.outcomes,"nextActions":input.next_actions});
        let saved: Option<String> = self
            .connection
            .query_row(
                "SELECT report FROM game_sessions WHERE campaign_id=?1 AND id=?2",
                params![campaign, input.session_id],
                |r| r.get(0),
            )
            .map_err(|_| "Sessão indisponível.")?;
        if let Some(saved) = saved {
            let previous: Value = serde_json::from_str(&saved).map_err(failure)?;
            report["endedAtMs"] = previous["endedAtMs"].clone();
            if report != previous {
                return Err("Sessão já encerrada com outro resumo.".into());
            }

            return Ok((previous, false));
        }

        let ended = now();
        report["endedAtMs"] = json!(ended);
        let changed = self
            .connection
            .execute(
                "UPDATE game_sessions SET ended_at_ms=?1,report=?2
             WHERE campaign_id=?3 AND id=?4 AND memory_revision=?5 AND ended_at_ms IS NULL",
                params![
                    ended,
                    report.to_string(),
                    campaign,
                    input.session_id,
                    input.memory_revision
                ],
            )
            .map_err(failure)?;
        if changed != 1 {
            return Err("Memória alterada. Atualize o briefing antes de encerrar.".into());
        }

        Ok((report, true))
    }
}

fn session_info(id: &str, chat: &str, revision: i64, started: i64) -> Value {
    json!({"sessionId":id,"defaultChatId":chat,"memoryRevision":revision,"startedAtMs":started,"summaryMissing":true})
}
