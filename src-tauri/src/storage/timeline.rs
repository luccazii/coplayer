use super::{Store, campaigns::now, failure};
use rusqlite::params;
use serde_json::{Value, json};

impl Store {
    pub(crate) fn timeline(
        &self,
        id: &str,
        key: Option<&str>,
        limit: usize,
    ) -> Result<Value, String> {
        self.check_scope(id)?;
        if !(1..=50).contains(&limit) {
            return Err("Limite inválido.".into());
        }

        let config = self.current_campaign_configuration(id)?;
        let mut query = self.connection.prepare(
            "WITH events AS (
               SELECT id,concept kind,canonical_key metric,label,value_json,unit,observed_in_game_date game_date,observed_at_ms observed,created_at_ms recorded,status,evidence_id,configuration_id,needs_reevaluation,replaces_id
               FROM campaign_items WHERE campaign_id=?1
               UNION ALL SELECT id,'indicator',indicator_key,label,value_json,unit,observed_in_game_date,observed_at_ms,created_at_ms,status,evidence_id,configuration_id,needs_reevaluation,replaces_id
               FROM campaign_observations WHERE campaign_id=?1
               UNION ALL SELECT id,'session','session','Sessão',report,NULL,NULL,ended_at_ms,ended_at_ms,'closed',NULL,NULL,0,NULL FROM game_sessions WHERE campaign_id=?1 AND ended_at_ms IS NOT NULL
               UNION ALL SELECT CAST(version AS TEXT),'strategy','strategy','Plano',plan,NULL,NULL,created_at_ms,created_at_ms,'saved',NULL,NULL,0,NULL FROM strategy_versions WHERE campaign_id=?1
             )
             SELECT e.id,e.kind,e.metric,e.label,e.value_json,e.unit,e.game_date,e.observed,e.recorded,e.status,e.evidence_id,
                    e.needs_reevaluation OR (e.configuration_id IS NOT NULL AND e.configuration_id<>?2),e.replaces_id,h.statement,h.category,
                    i.capture_id IS NOT NULL AND i.original_at_ms IS NULL
             FROM events e LEFT JOIN mcp_changes h ON h.campaign_id=?1 AND h.evidence_id=e.evidence_id
             LEFT JOIN imported_captures i ON i.capture_id=e.evidence_id
             WHERE (?3 IS NULL OR e.metric=?3) ORDER BY e.recorded DESC,e.id DESC LIMIT ?4"
        ).map_err(failure)?;
        let timestamp = now();
        let events = query.query_map(params![id, config.id, key, limit as i64], |r| {
            let observed: i64 = r.get(7)?;
            let unknown = r.get::<_,bool>(15)?;
            let raw: String = r.get(4)?;
            let value: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
            let kind: String = r.get(1)?;
            let stale = r.get::<_,bool>(11)? || unknown || (kind == "indicator" && timestamp.saturating_sub(observed) >= 1_800_000);

            Ok(json!({"id":r.get::<_,String>(0)?,"kind":kind,"key":r.get::<_,String>(2)?,"label":r.get::<_,String>(3)?,
                "value":value,"unit":r.get::<_,Option<String>>(5)?,"gameDate":r.get::<_,Option<String>>(6)?,
                "observedAtMs":(!unknown).then_some(observed),"recordedAtMs":r.get::<_,i64>(8)?,"status":r.get::<_,String>(9)?,
                "evidenceId":r.get::<_,Option<String>>(10)?,"stale":stale,"replacesId":r.get::<_,Option<String>>(12)?,
                "statement":r.get::<_,Option<String>>(13)?,"category":r.get::<_,Option<String>>(14)?}))
        }).map_err(failure)?.collect::<Result<Vec<_>,_>>().map_err(failure)?;

        Ok(
            json!({"campaignId":id,"events":events,"order":"recordedAtMs descending, not game time"}),
        )
    }

    pub(crate) fn comparison(
        &self,
        id: &str,
        key: &str,
        baseline: Option<&str>,
        current: Option<&str>,
    ) -> Result<Value, String> {
        let timeline = self.timeline(id, Some(key), 50)?;
        let rows: Vec<_> = timeline["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["kind"] == "indicator" && r["status"] != "corrected")
            .collect();
        let find = |wanted: &str| rows.iter().copied().find(|r| r["id"] == wanted);
        let after = match current {
            Some(wanted) => find(wanted),
            None => rows.iter().copied().find(|r| r["status"] == "current"),
        };
        let before = match baseline {
            Some(wanted) => find(wanted),
            None => after.and_then(|a| {
                let candidates = rows
                    .iter()
                    .copied()
                    .filter(|r| r["id"] != a["id"] && r["status"] == "historical");
                let date = date_parts(&a["gameDate"]);
                candidates.max_by_key(|r| {
                    let earlier = date_parts(&r["gameDate"]);
                    let compatible = earlier
                        .as_ref()
                        .zip(date.as_ref())
                        .is_some_and(|(x, y)| x.len() == y.len() && x < y);

                    (
                        r["unit"] == a["unit"],
                        compatible,
                        earlier,
                        r["observedAtMs"].as_i64(),
                    )
                })
            }),
        };
        let mut result = json!({"campaignId":id,"key":key,"baseline":before,"current":after,"causality":"Timing alone does not establish cause."});
        let reason = match (before, after) {
            (_, None) => "missing_current",
            (None, _) => "missing_baseline",
            (Some(a), Some(b)) if a["id"] == b["id"] => "same_record",
            (Some(a), Some(b)) if a["unit"] != b["unit"] => "incompatible_units",
            (Some(a), Some(b))
                if a["gameDate"].is_null()
                    || b["gameDate"].is_null()
                    || a["gameDate"] == b["gameDate"] =>
            {
                "missing_distinct_game_dates"
            }
            (Some(a), Some(_)) if a["unit"].is_null() => "unknown_unit",
            (Some(a), Some(b))
                if date_parts(&a["gameDate"]).is_none() || date_parts(&b["gameDate"]).is_none() =>
            {
                "unknown_period"
            }
            (Some(a), Some(b))
                if date_parts(&a["gameDate"]).map(|d| d.len())
                    != date_parts(&b["gameDate"]).map(|d| d.len()) =>
            {
                "incompatible_periods"
            }
            (Some(a), Some(b)) if date_parts(&a["gameDate"]) >= date_parts(&b["gameDate"]) => {
                "invalid_period_order"
            }
            (Some(a), Some(b)) => {
                if let (Some(x), Some(y)) = (a["value"].as_f64(), b["value"].as_f64()) {
                    result["delta"] = json!(y - x);
                    result["percent"] = json!((x != 0.0).then(|| 100.0 * (y - x) / x.abs()));
                    "comparable"
                } else {
                    "non_numeric"
                }
            }
        };
        result["status"] = json!(reason);

        Ok(result)
    }
}

fn date_parts(value: &Value) -> Option<Vec<u32>> {
    let parts = value
        .as_str()?
        .split(['-', '.', '/'])
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if parts.is_empty()
        || parts.len() > 3
        || parts[0] < 1000
        || parts.get(1).is_some_and(|m| !(1..=12).contains(m))
        || parts.get(2).is_some_and(|d| !(1..=31).contains(d))
    {
        return None;
    }

    Some(parts)
}
