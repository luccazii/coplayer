use crate::storage::Store;
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn tool(name: &str) -> Value {
    let mut properties = json!({"campaignId":{"type":"string"}});
    let mut required = vec!["campaignId"];
    if matches!(
        name,
        "get_campaign_timeline" | "get_comparison_context" | "show_overlay_content"
    ) {
        properties["key"] = json!({"type":"string","description":"Exact canonical or indicator key from campaign_context."});
    }

    if matches!(name, "get_comparison_context" | "show_overlay_content") {
        properties["baselineId"] = json!({"type":"string"});
        properties["currentId"] = json!({"type":"string"});
    }

    let description = match name {
        "get_campaign_timeline" => {
            properties["limit"] = json!({"type":"integer","minimum":1,"maximum":50});
            "Read recent versioned facts, decisions, statements, strategy versions and session outcomes. Filter by key. Game dates and recording times are separate."
        }
        "get_comparison_context" => {
            required.push("key");
            "Compare dated observations for one indicator. Check units, time periods, staleness and missing baselines. Never infer cause from timing."
        }
        "get_strategy_plan" => {
            properties["version"] = json!({"type":"integer","minimum":1});
            "Read the latest ordered plan, advisor style and progress, or a specific previous version."
        }
        "update_strategy_plan" => {
            required.extend(["expectedVersion", "requestId"]);
            properties["expectedVersion"] = json!({"type":"integer","minimum":0});
            properties["requestId"] = json!({"type":"string","maxLength":128});
            properties["style"] =
                json!({"type":"string","enum":["advisor","teacher","strategist"]});
            properties["actions"] = json!({"type":"array","maxItems":50,"items":{"type":"object","additionalProperties":false,
                "required":["id","text","priority","status"],"properties":{
                "id":{"type":"string","maxLength":80},"text":{"type":"string","maxLength":400},
                "priority":{"type":"integer","minimum":1,"maximum":3},
                "status":{"type":"string","enum":["pending","in_progress","completed"]},
                "playerReport":{"type":"string","maxLength":400},"evidenceId":{"type":"string"}}}});
            "Save player-approved actions or speaking style. Read current version first. Reuse IDs when editing. Priority 1 first. Send the full ordered list to reorder tasks within priority. Omitted actions remain. Progress requires a player report or current observation ID."
        }
        _ => {
            required.extend(["kind", "requested"]);
            properties["kind"] = json!({"type":"string","enum":["plan","priorities","comparison"]});
            properties["requested"] = json!({"type":"boolean","const":true});
            "Only when the player asks to display content. Show a saved plan, priorities or a comparison by indicator key in Coplayer."
        }
    };

    json!({"name":name,"description":description,"inputSchema":{"type":"object","additionalProperties":false,"properties":properties,"required":required},
        "annotations":{"readOnlyHint":name.starts_with("get_"),"destructiveHint":false}})
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Query {
    campaign_id: String,
    key: Option<String>,
    current_id: Option<String>,
    baseline_id: Option<String>,
    limit: Option<usize>,
    version: Option<i64>,
    kind: Option<String>,
    requested: Option<bool>,
}

pub(super) fn execute(store: &Store, name: &str, args: Value) -> Result<Value, String> {
    if name == "update_strategy_plan" {
        return store.update_strategy(
            serde_json::from_value(args).map_err(|_| "Invalid strategy update.")?,
        );
    }

    let query: Query = serde_json::from_value(args).map_err(|_| "Invalid briefing request.")?;
    let id = &query.campaign_id;
    let comparison = || {
        store.comparison(
            id,
            query.key.as_deref().ok_or("Informe o indicador.")?,
            query.baseline_id.as_deref(),
            query.current_id.as_deref(),
        )
    };

    match name {
        "get_campaign_timeline" => {
            store.timeline(id, query.key.as_deref(), query.limit.unwrap_or(15))
        }
        "get_comparison_context" => comparison(),
        "get_strategy_plan" => store.strategy(id, query.version),
        "show_overlay_content" if query.requested == Some(true) => {
            store.active_strategy(id)?;
            let content = match query.kind.as_deref() {
                Some("plan") => {
                    let plan = store.strategy(id, None)?;
                    if plan["actions"].as_array().is_none_or(Vec::is_empty) {
                        return Err("Nenhuma ação salva.".into());
                    }

                    plan
                }
                Some("priorities") => {
                    let context = store.shared_context(id)?;
                    let items = context["activeItems"]
                        .as_array()
                        .ok_or("Memória indisponível.")?;
                    let priorities = items
                        .iter()
                        .find(|v| v["concept"] == "priority_order")
                        .ok_or("Sem prioridades registradas.")?;

                    json!({"priorities":priorities["rawValue"]})
                }
                Some("comparison") => comparison()?,
                _ => return Err("Conteúdo inválido.".into()),
            };

            Ok(json!({"campaignId":id,"kind":query.kind,"content":content}))
        }
        _ => Err("Solicitação explícita necessária.".into()),
    }
}
