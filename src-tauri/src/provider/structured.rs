use crate::knowledge::client::ApprovedEvidence;
use crate::memory::{AnalysisRequest, RawMemoryProposal, SCHEMA_VERSION};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub enum StructuredParseOutcome {
    Valid {
        reply: String,
        proposals: Vec<RawMemoryProposal>,
    },
    MalformedProposals {
        reply: String,
        reason: String,
    },
    InvalidOutput(String),
}

/// Strict OpenAI-compatible JSON Schema for campaign chat analyses (M3).
/// Structural types and enums only; all length/value bounds are validated in Rust.
pub fn structured_analysis_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "schemaVersion": {
                "type": "integer",
                "enum": [SCHEMA_VERSION]
            },
            "reply": {
                "type": "string"
            },
            "proposals": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "concept": {
                            "type": "string",
                            "enum": [
                                "country",
                                "in_game_date",
                                "objective",
                                "priority_order",
                                "goal_target",
                                "decision",
                                "open_question",
                                "indicator"
                            ]
                        },
                        "key": { "type": "string" },
                        "label": { "type": "string" },
                        "kind": {
                            "type": "string",
                            "enum": ["statement", "observation", "inference", "suggestion"]
                        },
                        "certainty": {
                            "type": "string",
                            "enum": ["confirmed", "uncertain", "hypothetical", "conflict"]
                        },
                        "valueType": {
                            "type": "string",
                            "enum": ["text", "number", "boolean", "list"]
                        },
                        "textValue": { "type": ["string", "null"] },
                        "numberValue": { "type": ["number", "null"] },
                        "booleanValue": { "type": ["boolean", "null"] },
                        "listValue": {
                            "anyOf": [
                                { "type": "array", "items": { "type": "string" } },
                                { "type": "null" }
                            ]
                        },
                        "unit": { "type": ["string", "null"] },
                        "targetMetric": { "type": ["string", "null"] },
                        "targetDeadline": { "type": ["string", "null"] },
                        "relatedObjectiveKey": { "type": ["string", "null"] },
                        "evidenceSource": {
                            "type": "string",
                            "enum": [
                                "current_message",
                                "current_image",
                                "historical_message",
                                "historical_image"
                            ]
                        },
                        "evidenceId": { "type": "string" },
                        "observedInGameDate": { "type": ["string", "null"] },
                        "rationale": { "type": "string" }
                    },
                    "required": [
                        "concept",
                        "key",
                        "label",
                        "kind",
                        "certainty",
                        "valueType",
                        "textValue",
                        "numberValue",
                        "booleanValue",
                        "listValue",
                        "unit",
                        "targetMetric",
                        "targetDeadline",
                        "relatedObjectiveKey",
                        "evidenceSource",
                        "evidenceId",
                        "observedInGameDate",
                        "rationale"
                    ]
                }
            }
        },
        "required": ["schemaVersion", "reply", "proposals"]
    })
}

fn configuration_block(
    game: &crate::game::ResolvedGame,
    config: &crate::memory::ConfigurationSnapshot,
) -> Value {
    let confirmed = game.view.dlc_policy == crate::game::DlcPolicy::ConfirmableChecklist;
    let status = match (confirmed, config.active_dlcs.is_empty()) {
        (true, true) => "confirmed_none",
        (true, false) => "confirmed",
        (false, true) => "unspecified",
        (false, false) => "optional_specified",
    };

    json!({
        "game":game.view.display_name,
        "gameKind":game.view.kind,
        "configurationId":config.id,
        "version":(!config.game_version.is_empty()).then_some(&config.game_version),
        "activeDlcs":config.active_dlcs,
        "dlcsStatus":status,
    })
}

/// Encode historical exchanges (player text + historical images + reply, oldest first)
/// followed by the current request and its images for `turn/start` `input`.
#[cfg_attr(not(test), expect(dead_code))]
pub fn encode_analysis_input(request: &AnalysisRequest) -> Vec<Value> {
    encode_analysis_input_with_evidence(request, None)
}

pub(crate) fn build_historical_player_block(
    game: &crate::game::ResolvedGame,
    exchange: &crate::memory::HistoricalExchange,
) -> Value {
    let attached_meta: Vec<Value> = exchange
        .attachments
        .iter()
        .map(|img| json!({ "attachmentId": img.id, "name": img.name }))
        .collect();

    json!({
        "role": "historical_exchange_player",
        "historicalNotice": "Historical turn from earlier in this chat. Values and screenshots reflect that past moment and may no longer be current.",
        "exchangeId": exchange.message_id,
        "recordedAtMs": exchange.created_at_ms,
        "originalConfiguration": configuration_block(game, &exchange.configuration),
        "attachedImages": attached_meta,
        "omittedImageCount": exchange.omitted_images,
        "playerMessage": exchange.player_text,
    })
}

pub(crate) fn build_current_request_block(
    request: &AnalysisRequest,
    evidence: Option<&ApprovedEvidence>,
) -> Value {
    let current_attached_meta: Vec<Value> = request
        .current
        .attachments
        .iter()
        .map(|img| json!({ "attachmentId": img.id, "name": img.name }))
        .collect();

    let mut current_block = json!({
        "role": "current_request",
        "playerConfirmedConfiguration": configuration_block(&request.game, &request.configuration),
        "campaignContext": request.campaign_context,
        "historyWindow": request.history_stats,
        "currentMessage": {
            "messageId": request.current.message_id,
            "recordedAtMs": request.current.created_at_ms,
            "attachedImages": current_attached_meta,
            "playerMessage": request.current.text,
        }
    });
    if let Some(evidence) = evidence
        && let Some(object) = current_block.as_object_mut()
        && let Ok(encoded) = serde_json::to_value(evidence)
    {
        object.insert("knowledgeBaseEvidence".into(), encoded);
    }
    if let Some(economy) = &request.poe2_economy_evidence
        && let Some(object) = current_block.as_object_mut()
    {
        object.insert("poe2EconomyEvidence".into(), economy.clone());
    }

    current_block
}

/// Encode the structured analysis input with optional approved knowledge-base evidence.
pub fn encode_analysis_input_with_evidence(
    request: &AnalysisRequest,
    evidence: Option<&ApprovedEvidence>,
) -> Vec<Value> {
    let mut items = Vec::new();

    for exchange in &request.history {
        let player_block = build_historical_player_block(&request.game, exchange);
        items.push(json!({
            "type": "text",
            "text": player_block.to_string(),
            "text_elements": []
        }));

        for img in &exchange.attachments {
            items.push(json!({
                "type": "localImage",
                "path": img.path
            }));
        }

        let assistant_block = json!({
            "role": "historical_exchange_assistant",
            "exchangeId": exchange.message_id,
            "recordedAtMs": exchange.created_at_ms,
            "historicalReply": exchange.assistant_reply,
        });
        items.push(json!({
            "type": "text",
            "text": assistant_block.to_string(),
            "text_elements": []
        }));
    }

    let current_block = build_current_request_block(request, evidence);
    items.push(json!({
        "type": "text",
        "text": current_block.to_string(),
        "text_elements": []
    }));

    for img in &request.current.attachments {
        items.push(json!({
            "type": "localImage",
            "path": img.path
        }));
    }

    items
}

fn skip_optional_leading_json_fence(raw: &str) -> &str {
    let trimmed = raw.trim_start();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return raw;
    };

    let Some(newline) = rest.find('\n') else {
        return "";
    };

    let header = rest[..newline].trim();
    if !header.is_empty() && !header.eq_ignore_ascii_case("json") {
        return raw;
    }

    &rest[newline + 1..]
}

/// Extract only the decoded readable text of top-level `"reply"` from a partial
/// or complete structured JSON stream without ever exposing raw JSON or `"proposals"`.
pub fn extract_streaming_reply(raw_json_prefix: &str) -> String {
    let src = skip_optional_leading_json_fence(raw_json_prefix);
    let bytes = src.as_bytes();
    let mut i = 0;
    let len = bytes.len();

    let mut depth: usize = 0;
    let mut expect_key_at_depth1 = false;
    let mut expect_colon_at_depth1 = false;
    let mut expect_value_at_depth1 = false;
    let mut current_key_is_reply = false;

    while i < len {
        let b = bytes[i];
        match b {
            b' ' | b'\t' | b'\r' | b'\n' => {
                i += 1;
            }
            b'{' => {
                depth += 1;
                if depth == 1 {
                    expect_key_at_depth1 = true;
                    expect_colon_at_depth1 = false;
                    expect_value_at_depth1 = false;
                    current_key_is_reply = false;
                } else if depth == 2 && expect_value_at_depth1 {
                    expect_value_at_depth1 = false;
                }
                i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
                i += 1;
            }
            b'[' => {
                depth += 1;
                if depth == 2 && expect_value_at_depth1 {
                    expect_value_at_depth1 = false;
                }
                i += 1;
            }
            b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b':' => {
                if depth == 1 && expect_colon_at_depth1 {
                    expect_colon_at_depth1 = false;
                    expect_value_at_depth1 = true;
                }
                i += 1;
            }
            b',' => {
                if depth == 1 {
                    expect_key_at_depth1 = true;
                    expect_colon_at_depth1 = false;
                    expect_value_at_depth1 = false;
                    current_key_is_reply = false;
                }
                i += 1;
            }
            b'"' => {
                if depth == 1 && expect_value_at_depth1 && current_key_is_reply {
                    return decode_json_string_prefix(&src[i + 1..]);
                }

                let (decoded, next_idx) = scan_json_string(src, i);
                if depth == 1 && expect_key_at_depth1 {
                    current_key_is_reply = decoded.as_deref() == Some("reply");
                    expect_key_at_depth1 = false;
                    expect_colon_at_depth1 = true;
                } else if depth == 1 && expect_value_at_depth1 {
                    expect_value_at_depth1 = false;
                }

                let Some(next) = next_idx else {
                    break;
                };
                i = next;
            }
            _ => {
                if depth == 1 && expect_value_at_depth1 {
                    expect_value_at_depth1 = false;
                }
                i += 1;
            }
        }
    }

    String::new()
}

fn scan_json_string(src: &str, quote_pos: usize) -> (Option<String>, Option<usize>) {
    let bytes = src.as_bytes();
    let mut i = quote_pos + 1;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            i += 1;
            continue;
        }
        if b == b'"' {
            let slice = &src[quote_pos..=i];
            let parsed = serde_json::from_str::<String>(slice).ok();
            return (parsed, Some(i + 1));
        }
        i += 1;
    }

    (None, None)
}

fn decode_json_string_prefix(rest: &str) -> String {
    let mut out = String::new();
    let mut chars = rest.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '"' {
            break;
        }

        if ch != '\\' {
            out.push(ch);
            continue;
        }

        let Some(esc) = chars.next() else {
            break;
        };

        match esc {
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000C}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'u' => {
                let Some(code_unit) = read_hex4(&mut chars) else {
                    break;
                };
                if (0xD800..=0xDBFF).contains(&code_unit) {
                    // High surrogate: wait for complete low surrogate pair before emitting.
                    let mut lookahead = chars.clone();
                    if lookahead.next() == Some('\\') && lookahead.next() == Some('u') {
                        if let Some(low) = read_hex4(&mut lookahead)
                            && (0xDC00..=0xDFFF).contains(&low)
                        {
                            chars = lookahead;
                            let combined = 0x10000
                                + (((code_unit as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                            if let Some(unicode_char) = char::from_u32(combined) {
                                out.push(unicode_char);
                            }
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                } else if let Some(unicode_char) = char::from_u32(code_unit as u32) {
                    out.push(unicode_char);
                }
            }
            _ => break,
        }
    }

    out
}

fn read_hex4(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<u16> {
    let mut value: u16 = 0;
    for _ in 0..4 {
        let ch = chars.next()?;
        let digit = ch.to_digit(16)? as u16;
        value = (value << 4) | digit;
    }

    Some(value)
}

fn strip_optional_json_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };

    let Some(newline) = rest.find('\n') else {
        return trimmed;
    };
    let header = rest[..newline].trim();
    if !header.is_empty() && !header.eq_ignore_ascii_case("json") {
        return trimmed;
    }

    let body = &rest[newline + 1..];
    let Some(stripped) = body.trim_end().strip_suffix("```") else {
        return trimmed;
    };

    stripped.trim()
}

pub fn parse_structured_output(raw: &str) -> StructuredParseOutcome {
    let cleaned = strip_optional_json_fence(raw);
    let parsed: Value = match serde_json::from_str(cleaned) {
        Ok(value) => value,
        Err(_) => {
            return StructuredParseOutcome::InvalidOutput(
                "O provedor retornou um formato estruturado inválido. A memória da campanha não foi alterada."
                    .into(),
            );
        }
    };

    let Some(obj) = parsed.as_object() else {
        return StructuredParseOutcome::InvalidOutput(
            "O provedor não retornou um objeto estruturado válido.".into(),
        );
    };

    let Some(reply) = obj
        .get("reply")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
    else {
        return StructuredParseOutcome::InvalidOutput(
            "O provedor não retornou texto legível na resposta estruturada.".into(),
        );
    };

    if obj.get("schemaVersion").and_then(Value::as_u64) != Some(SCHEMA_VERSION as u64) {
        return StructuredParseOutcome::MalformedProposals {
            reply,
            reason: "Versão do esquema estruturado incompatível.".into(),
        };
    }

    let Some(proposals_val) = obj.get("proposals") else {
        return StructuredParseOutcome::MalformedProposals {
            reply,
            reason: "Lista de propostas ausente.".into(),
        };
    };

    match serde_json::from_value::<Vec<RawMemoryProposal>>(proposals_val.clone()) {
        Ok(proposals) => StructuredParseOutcome::Valid { reply, proposals },
        Err(_) => StructuredParseOutcome::MalformedProposals {
            reply,
            reason: "Propostas estruturadas malformadas.".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{
        CampaignContextPacket, ConfigurationSnapshot, CurrentTurnInput, HistoricalExchange,
        HistoryWindowStats, VerifiedImageRef,
    };
    use std::path::PathBuf;

    #[test]
    fn streaming_reply_extractor_handles_split_chunks_escapes_and_surrogates() {
        let full = r#"{"schemaVersion":1,"reply":"Linha 1\n\"Aspas\" e café \uD83D\uDE80","proposals":[{"concept":"country"}]}"#;
        let mut last = String::new();
        for end in 1..=full.len() {
            if !full.is_char_boundary(end) {
                continue;
            }
            let extracted = extract_streaming_reply(&full[..end]);
            assert!(!extracted.contains("schemaVersion"));
            assert!(!extracted.contains("proposals"));
            assert!(extracted.starts_with(&last));
            last = extracted;
        }

        assert_eq!(last, "Linha 1\n\"Aspas\" e café 🚀");
    }

    #[test]
    fn streaming_reply_extractor_works_when_proposals_precede_reply() {
        let full = r#"{"proposals":[{"nested":{"reply":"fake"}}],"schemaVersion":1,"reply":"Resposta real"}"#;
        assert_eq!(extract_streaming_reply(full), "Resposta real");
    }

    #[test]
    fn streaming_reply_extractor_skips_optional_leading_json_fence() {
        let fenced =
            "```json\n{\"schemaVersion\":1,\"reply\":\"Texto com cerca\",\"proposals\":[]}\n```";
        let mut last = String::new();
        for end in 1..=fenced.len() {
            if !fenced.is_char_boundary(end) {
                continue;
            }
            let extracted = extract_streaming_reply(&fenced[..end]);
            assert!(!extracted.contains("```"));
            assert!(!extracted.contains("schemaVersion"));
            assert!(extracted.starts_with(&last));
            last = extracted;
        }

        assert_eq!(last, "Texto com cerca");
        assert_eq!(
            extract_streaming_reply("```\n{\"schemaVersion\":1,\"reply\":\"Sem tag"),
            "Sem tag"
        );
    }

    #[test]
    fn malformed_proposals_keep_readable_reply_and_discard_changes() {
        let raw = r#"{"schemaVersion":1,"reply":"Texto útil ao jogador.","proposals":[{"concept":"unknown"}]}"#;
        match parse_structured_output(raw) {
            StructuredParseOutcome::MalformedProposals { reply, .. } => {
                assert_eq!(reply, "Texto útil ao jogador.");
            }
            other => panic!("expected MalformedProposals, got {other:?}"),
        }
    }

    #[test]
    fn parse_structured_output_accepts_optional_json_fences_and_rejects_prose() {
        let fenced =
            "```json\n{\"schemaVersion\":1,\"reply\":\"Texto limpo.\",\"proposals\":[]}\n```";
        match parse_structured_output(fenced) {
            StructuredParseOutcome::Valid { reply, proposals } => {
                assert_eq!(reply, "Texto limpo.");
                assert!(proposals.is_empty());
            }
            other => panic!("expected Valid, got {other:?}"),
        }

        let prose = "Aqui está o JSON:\n{\"schemaVersion\":1,\"reply\":\"Texto\",\"proposals\":[]}";
        assert!(matches!(
            parse_structured_output(prose),
            StructuredParseOutcome::InvalidOutput(_)
        ));
    }

    #[test]
    fn encoder_interleaves_historical_turns_images_and_current_request_in_order() {
        let cfg = ConfigurationSnapshot {
            id: "cfg-1".into(),
            game_version: "1.15.0".into(),
            active_dlcs: vec![],
            source: "player".into(),
            created_at_ms: 1,
        };
        let img = |id: &str| VerifiedImageRef {
            id: id.into(),
            name: format!("{id}.png"),
            mime: "image/png".into(),
            bytes: 100,
            width: 100,
            height: 100,
            created_at_ms: 10,
            path: PathBuf::from(format!("/tmp/{id}.png")),
        };
        let req = AnalysisRequest {
            game: crate::game::GameSelection::default().resolve().unwrap(),
            campaign_id: "c1".into(),
            chat_id: "h1".into(),
            message_id: "m2".into(),
            configuration: cfg.clone(),
            campaign_context: CampaignContextPacket::default(),
            history: vec![HistoricalExchange {
                message_id: "m1".into(),
                created_at_ms: 100,
                configuration: cfg,
                player_text: "Resumo".into(),
                assistant_reply: "Saldo +100".into(),
                attachments: vec![img("att-1")],
                omitted_images: 0,
            }],
            history_stats: HistoryWindowStats {
                included_exchanges: 1,
                omitted_exchanges: 0,
                included_historical_images: 1,
                omitted_historical_images: 0,
            },
            current: CurrentTurnInput {
                message_id: "m2".into(),
                created_at_ms: 200,
                text: "Qual o preço do ferro?".into(),
                attachments: vec![img("att-2")],
            },
            poe2_economy_evidence: None,
        };

        let encoded = encode_analysis_input(&req);
        assert_eq!(encoded.len(), 5);
        assert_eq!(encoded[0]["type"], "text");
        assert!(
            encoded[0]["text"]
                .as_str()
                .unwrap()
                .contains("historical_exchange_player")
        );
        assert_eq!(encoded[1]["type"], "localImage");
        assert_eq!(encoded[1]["path"], "/tmp/att-1.png");
        assert_eq!(encoded[2]["type"], "text");
        assert!(
            encoded[2]["text"]
                .as_str()
                .unwrap()
                .contains("historical_exchange_assistant")
        );
        assert_eq!(encoded[3]["type"], "text");
        assert!(
            encoded[3]["text"]
                .as_str()
                .unwrap()
                .contains("current_request")
        );
        assert_eq!(encoded[4]["type"], "localImage");
        assert_eq!(encoded[4]["path"], "/tmp/att-2.png");
        let block = |items: &[Value], index: usize| {
            serde_json::from_str::<Value>(items[index]["text"].as_str().unwrap()).unwrap()
        };
        assert_eq!(
            block(&encoded, 0)["originalConfiguration"]["dlcsStatus"],
            "confirmed_none"
        );

        let mut req = req;
        req.configuration.active_dlcs.push("Extra".into());
        assert_eq!(
            block(&encode_analysis_input(&req), 3)["playerConfirmedConfiguration"]["dlcsStatus"],
            "confirmed"
        );

        req.game = crate::game::GameSelection::Custom {
            custom_name: "Example".into(),
            process_hint: Some("LocalOnly".into()),
        }
        .resolve()
        .unwrap();
        req.history[0].configuration.game_version.clear();
        let items = encode_analysis_input(&req);
        let old = &block(&items, 0)["originalConfiguration"];
        assert_eq!(old["game"], "Example");
        assert_eq!(old["gameKind"], "custom");
        assert!(old["version"].is_null());
        assert_eq!(old["dlcsStatus"], "unspecified");
        let current = &block(&items, 3)["playerConfirmedConfiguration"];
        assert_eq!(current["dlcsStatus"], "optional_specified");
        assert_eq!(current["version"], "1.15.0");
        assert!(!json!(items).to_string().contains("LocalOnly"));
    }

    #[test]
    fn analysis_input_includes_version_match_and_notice_for_fallback_evidence() {
        let req = AnalysisRequest {
            game: crate::game::GameSelection::default().resolve().unwrap(),
            campaign_id: "c1".into(),
            chat_id: "h1".into(),
            message_id: "m1".into(),
            configuration: ConfigurationSnapshot {
                id: "cfg-1".into(),
                game_version: "1.15.4".into(),
                active_dlcs: vec![],
                source: "player".into(),
                created_at_ms: 1,
            },
            campaign_context: CampaignContextPacket::default(),
            history: vec![],
            history_stats: HistoryWindowStats {
                included_exchanges: 0,
                omitted_exchanges: 0,
                included_historical_images: 0,
                omitted_historical_images: 0,
            },
            current: CurrentTurnInput {
                message_id: "m1".into(),
                created_at_ms: 2,
                text: "Quanto custa a ferrovia?".into(),
                attachments: vec![],
            },
            poe2_economy_evidence: None,
        };
        let evidence = ApprovedEvidence {
            versioned: Some(crate::knowledge::client::VersionedEvidence {
                untrusted_data_notice: "Untrusted reference data.",
                game_id: "victoria_3".into(),
                requested_version: Some("1.15.4".into()),
                version: "1.15.3".into(),
                version_match: crate::knowledge::client::VersionMatch::MinorFallback,
                version_notice: Some("Version fallback: indexed 1.15.3 vs campaign 1.15.4.".into()),
                build: String::new(),
                snapshot_id: 9,
                dlc_status: crate::knowledge::client::DlcStatus::Confirmed,
                facts: Vec::new(),
                notes: vec![crate::knowledge::client::ApprovedNote {
                    id: 1,
                    topic: "guia".into(),
                    body: "Nota evergreen.".into(),
                    provenance_id: "prov:ev:1".into(),
                    verified_version: Some("1.10".into()),
                    stale_dependencies: true,
                }],
                removal_notices: vec![crate::knowledge::client::ApprovedRemovalNotice {
                    id: 2,
                    entity_key: "canal".into(),
                    entity_type: "building".into(),
                    aliases: vec!["canal antigo".into()],
                    last_present_version: "1.10".into(),
                    removed_in_version: "1.15".into(),
                    replacement_entity_key: Some("rail".into()),
                    body: "Removido na 1.15.".into(),
                    provenance_id: "prov:rem:1".into(),
                }],
                comparison_groups: Vec::new(),
                incomplete: false,
            }),
            wiki_reference: Some(crate::knowledge::client::WikiReference {
                game_id: "victoria_3".into(),
                source: "Victoria 3 Wiki",
                snapshot_id: 10,
                untrusted_data_notice: "Wiki background without verified patch applicability.",
                notes: vec![crate::knowledge::client::ApprovedNote {
                    id: 11,
                    topic: "Market".into(),
                    body: "Wiki reference with attribution.".into(),
                    provenance_id: "prov:wiki:11".into(),
                    verified_version: None,
                    stale_dependencies: false,
                }],
            }),
        };

        let items = encode_analysis_input_with_evidence(&req, Some(&evidence));
        let current: Value = serde_json::from_str(items[0]["text"].as_str().unwrap()).unwrap();
        let kb = &current["knowledgeBaseEvidence"];

        assert_eq!(kb["requestedVersion"], "1.15.4");
        assert_eq!(kb["version"], "1.15.3");
        assert_eq!(kb["versionMatch"], "minor_fallback");
        assert_eq!(
            kb["versionNotice"],
            "Version fallback: indexed 1.15.3 vs campaign 1.15.4."
        );
        assert_eq!(kb["notes"][0]["verifiedVersion"], "1.10");
        assert_eq!(kb["wikiReference"]["snapshotId"], 10);
        assert_eq!(kb["wikiReference"]["notes"][0]["topic"], "Market");
        assert!(
            kb["wikiReference"]["notes"][0]
                .get("verifiedVersion")
                .is_none()
        );
        assert_eq!(current["playerConfirmedConfiguration"]["version"], "1.15.4");
        assert_eq!(kb["notes"][0]["staleDependencies"], true);
        assert_eq!(kb["removalNotices"][0]["entityKey"], "canal");
        assert_eq!(kb["removalNotices"][0]["removedInVersion"], "1.15");
    }
}
