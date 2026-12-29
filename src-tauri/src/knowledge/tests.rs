use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use super::client::{
    DlcStatus, VersionMatch, build_search_request, retrieve_with_timeout, validate_api_url,
};
use super::games::{
    display_name, instructions_for_game, normalize_dlcs, resolve_terms, validate_game_id,
};
use super::{KnowledgeSettings, RetrievalOutcome, RetrievalPlan};

fn sample_plan(game_id: Option<&str>, version: &str, text: &str, api_url: &str) -> RetrievalPlan {
    RetrievalPlan {
        game_id: game_id.map(str::to_string),
        game_version: version.into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: text.into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: api_url.into(),
        },
    }
}

async fn spawn_mock_server(
    status: &'static str,
    body: Value,
    delay: Duration,
) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let captured = recorded.clone();
    let payload = body.to_string();

    tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut buffer = vec![0u8; 16_384];
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            let raw = String::from_utf8_lossy(&buffer[..read]);

            if let Some((_, body_part)) = raw.split_once("\r\n\r\n")
                && let Ok(parsed) = serde_json::from_str::<Value>(body_part.trim())
            {
                captured.lock().await.push(parsed);
            }

            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }

            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });

    (format!("http://127.0.0.1:{}", addr.port()), recorded)
}

#[test]
fn local_alias_resolution_isolates_games_and_never_echoes_raw_prompt() {
    assert_eq!(
        resolve_terms("victoria_3", "", "Quanto custa a ferrovia de aço?"),
        vec!["ferrovia", "aço"]
    );
    assert_eq!(
        resolve_terms(
            "victoria_3",
            "",
            "Qual o efeito dos trens a vapor no carvao?"
        ),
        vec!["carvão", "trens a vapor"]
    );
    assert_eq!(
        resolve_terms("frontier_ledger", "", "Quanto custa a ferrovia de madeira?"),
        vec!["ferrovia", "madeira"]
    );
    assert!(resolve_terms("frontier_ledger", "", "Qual é o efeito dos trens a vapor?").is_empty());
    assert!(resolve_terms("unknown_game", "", "Quanto custa a ferrovia?").is_empty());

    let plan = sample_plan(
        Some("victoria_3"),
        "1.0",
        "Minha campanha Brasil 1836: quanto custa a ferrovia?",
        "http://127.0.0.1:8000",
    );
    let request = build_search_request(&plan, "victoria_3").unwrap();
    let encoded = serde_json::to_string(&request).unwrap();

    assert!(!encoded.contains("Brasil 1836"));
    assert!(!encoded.contains("Minha campanha"));
    assert_eq!(request.terms, vec!["ferrovia"]);
    assert_eq!(request.applicable_dlcs, Some(Vec::new()));
}

#[test]
fn dlc_normalization_maps_known_names_and_preserves_unmapped_entries() {
    assert_eq!(normalize_dlcs("victoria_3", &[], true), Some(Vec::new()));
    assert_eq!(normalize_dlcs("victoria_3", &[], false), None);
    assert_eq!(
        normalize_dlcs(
            "victoria_3",
            &[
                "Voice of the People".into(),
                "sphere_of_influence".into(),
                "Custom Pack".into()
            ],
            false,
        ),
        Some(vec![
            "voice_of_the_people".into(),
            "sphere_of_influence".into(),
            "custom_pack".into()
        ])
    );
}

#[test]
fn game_instructions_never_leak_victoria_3_to_other_or_unbound_games() {
    assert!(instructions_for_game(Some("victoria_3")).contains("Victoria 3"));
    assert!(!instructions_for_game(Some("frontier_ledger")).contains("Victoria 3"));
    assert!(instructions_for_game(Some("frontier_ledger")).contains("Frontier Ledger"));
    assert!(!instructions_for_game(Some("other_game")).contains("Victoria 3"));
    assert!(!instructions_for_game(None).contains("Victoria 3"));
    assert_eq!(display_name(None), None);
    assert_eq!(
        display_name(Some("victoria_3")).as_deref(),
        Some("Victoria 3")
    );
}

#[test]
fn api_url_and_game_id_validation_reject_unsafe_inputs() {
    assert_eq!(validate_api_url("").unwrap(), "");
    assert_eq!(
        validate_api_url("http://localhost:8000/").unwrap(),
        "http://127.0.0.1:8000"
    );
    assert_eq!(
        validate_api_url("http://[::1]:8000/").unwrap(),
        "http://[::1]:8000"
    );
    assert_eq!(
        validate_api_url("https://content.example.com/").unwrap(),
        "https://content.example.com"
    );
    assert_eq!(
        validate_api_url("https://content.example.com:8443/").unwrap(),
        "https://content.example.com:8443"
    );

    for bad in [
        "http://example.org:8000",
        "http://127.0.0.1:8000/v1",
        "http://127.0.0.1:0",
        "http://user@127.0.0.1:8000",
        "https://user:pass@content.example.com",
        "https://content.example.com/v1",
        "https://content.example.com?a=1",
        "https://content.example.com#frag",
        "file:///etc/passwd",
    ] {
        assert!(validate_api_url(bad).is_err(), "{bad} should be rejected");
    }

    assert_eq!(validate_game_id("victoria_3").unwrap(), "victoria_3");
    for bad in ["", "Victoria 3", "_bad", "bad/id"] {
        assert!(validate_game_id(bad).is_err(), "{bad} should be rejected");
    }

    let defaults = KnowledgeSettings::default();
    assert!(defaults.enabled);
    assert!(defaults.api_url.is_empty());
}

#[tokio::test]
async fn retrieval_attaches_matching_evidence_and_strips_raw_prompt() {
    let (url, recorded) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "victoria_3",
            "version": "1.0",
            "build": "rev:synthetic-v1",
            "snapshot_id": 7,
            "dlc_status": "confirmed",
            "facts": [{
                "id": 1,
                "subject_entity_key": "rail",
                "relation": "construction_input_steel",
                "object_entity_key": null,
                "decimal_value": "12",
                "text_value": null,
                "unit": "units_of_steel",
                "scaling": "per_building_level",
                "conditions": ["synthetic_isolation_fixture"],
                "required_dlcs": [],
                "excluded_dlcs": [],
                "provenance_id": "prov:synthetic:v3:rail:cost:v1"
            }],
            "notes": [{
                "id": 10,
                "topic": "ferrovia_custo_sintetico",
                "body": "Cada nível de ferrovia consome 12 unidades de aço.",
                "provenance_id": "prov:note:1"
            }]
        }),
        Duration::ZERO,
    )
    .await;

    let plan = sample_plan(
        Some("victoria_3"),
        "1.0",
        "Quanto custa a ferrovia na minha campanha secreta?",
        &url,
    );
    let outcome = retrieve_with_timeout(&plan, Some("test-token"), Duration::from_secs(2)).await;

    let RetrievalOutcome::Attached {
        evidence,
        snapshot_id,
        evidence_count,
        detail,
    } = outcome
    else {
        panic!("expected attached evidence, got {outcome:?}");
    };

    assert_eq!(snapshot_id, 7);
    assert_eq!(evidence_count, 2);
    assert!(detail.contains("enviadas ao provedor de IA"));
    assert_eq!(evidence.game_id, "victoria_3");
    assert_eq!(evidence.dlc_status, DlcStatus::Confirmed);
    assert_eq!(evidence.facts[0].value.as_deref(), Some("12"));

    let requests = recorded.lock().await;
    assert_eq!(requests.len(), 1);
    let wire = requests[0].to_string();
    assert!(!wire.contains("campanha secreta"));
    assert_eq!(requests[0]["game_id"], "victoria_3");
    assert_eq!(requests[0]["terms"], json!(["ferrovia"]));
}

#[tokio::test]
async fn retrieval_discards_mismatched_game_and_version_and_handles_missing_release() {
    let (wrong_game_url, _) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "victoria_3",
            "version": "1.0",
            "build": "",
            "snapshot_id": 1,
            "dlc_status": "confirmed",
            "facts": [],
            "notes": []
        }),
        Duration::ZERO,
    )
    .await;
    let plan = sample_plan(
        Some("frontier_ledger"),
        "1.0",
        "Quanto custa a ferrovia?",
        &wrong_game_url,
    );
    assert_eq!(
        retrieve_with_timeout(&plan, Some("token"), Duration::from_secs(2)).await,
        RetrievalOutcome::Fallback {
            reason: "Resposta da base descartada: jogo incompatível.".into(),
        }
    );

    let (wrong_version_url, _) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "victoria_3",
            "version": "1.9",
            "build": "",
            "snapshot_id": 2,
            "dlc_status": "confirmed",
            "facts": [],
            "notes": []
        }),
        Duration::ZERO,
    )
    .await;
    let plan = sample_plan(
        Some("victoria_3"),
        "1.8",
        "Quanto custa a ferrovia?",
        &wrong_version_url,
    );
    assert_eq!(
        retrieve_with_timeout(&plan, Some("token"), Duration::from_secs(2)).await,
        RetrievalOutcome::Fallback {
            reason: "Resposta da base descartada: versão incompatível.".into(),
        }
    );

    let (missing_release_url, _) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "victoria_3",
            "version": "9.9",
            "build": "",
            "snapshot_id": null,
            "dlc_status": "unresolved_release",
            "facts": [],
            "notes": []
        }),
        Duration::ZERO,
    )
    .await;
    let plan = sample_plan(
        Some("victoria_3"),
        "9.9",
        "Quanto custa a ferrovia?",
        &missing_release_url,
    );
    assert_eq!(
        retrieve_with_timeout(&plan, Some("token"), Duration::from_secs(2)).await,
        RetrievalOutcome::Fallback {
            reason: "Sem base compatível com esta versão.".into(),
        }
    );
}

#[tokio::test]
async fn retrieval_handles_auth_outage_timeout_and_omits_local_paths() {
    let (auth_url, _) = spawn_mock_server(
        "401 Unauthorized",
        json!({"error": "expired"}),
        Duration::ZERO,
    )
    .await;
    let plan = sample_plan(
        Some("victoria_3"),
        "1.0",
        "Quanto custa a ferrovia?",
        &auth_url,
    );
    assert_eq!(
        retrieve_with_timeout(&plan, Some("expired"), Duration::from_secs(2)).await,
        RetrievalOutcome::Fallback {
            reason: "Credencial da base expirada ou recusada; análise continuou sem consulta."
                .into(),
        }
    );

    let (slow_url, _) = spawn_mock_server(
        "200 OK",
        json!({"game_id": "victoria_3", "version": "1.0", "snapshot_id": null}),
        Duration::from_millis(400),
    )
    .await;
    let plan = sample_plan(
        Some("victoria_3"),
        "1.0",
        "Quanto custa a ferrovia?",
        &slow_url,
    );
    assert_eq!(
        retrieve_with_timeout(&plan, Some("token"), Duration::from_millis(80)).await,
        RetrievalOutcome::Fallback {
            reason: "Tempo esgotado ao consultar a base; análise continuou sem consulta.".into(),
        }
    );

    let (unsafe_url, _) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "frontier_ledger",
            "version": "1.0",
            "build": "",
            "snapshot_id": 3,
            "dlc_status": "confirmed",
            "facts": [{
                "id": 1,
                "subject_entity_key": "rail",
                "relation": "construction_input_wood",
                "object_entity_key": null,
                "decimal_value": "4",
                "text_value": null,
                "unit": "units_of_wood",
                "scaling": "per_track_segment",
                "conditions": [],
                "required_dlcs": [],
                "excluded_dlcs": [],
                "provenance_id": "prov:safe:1"
            }],
            "notes": [{
                "id": 2,
                "topic": "leaked_path",
                "body": "Extraído de /Users/owner/secret/game.txt",
                "provenance_id": "prov:unsafe:2"
            }]
        }),
        Duration::ZERO,
    )
    .await;
    let plan = sample_plan(
        Some("frontier_ledger"),
        "1.0",
        "Quanto custa a ferrovia?",
        &unsafe_url,
    );
    let RetrievalOutcome::Attached {
        evidence,
        evidence_count,
        ..
    } = retrieve_with_timeout(&plan, Some("token"), Duration::from_secs(2)).await
    else {
        panic!("expected safe fact to remain attached");
    };

    assert_eq!(evidence_count, 1);
    assert_eq!(evidence.facts.len(), 1);
    assert!(evidence.notes.is_empty());

    let unbound = sample_plan(
        None,
        "1.0",
        "Quanto custa a ferrovia?",
        "http://127.0.0.1:9",
    );
    assert_eq!(
        retrieve_with_timeout(&unbound, Some("token"), Duration::from_secs(1)).await,
        RetrievalOutcome::Fallback {
            reason: "Jogo sem base compatível cadastrada; análise continuou sem consulta.".into(),
        }
    );

    let (empty_version_url, empty_recorded) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "victoria_3",
            "requested_version": null,
            "version": "1.15.3",
            "version_match": "latest_fallback",
            "build": "",
            "snapshot_id": 11,
            "dlc_status": "confirmed",
            "facts": [{
                "id": 1,
                "subject_entity_key": "rail",
                "relation": "construction_input_steel",
                "object_entity_key": null,
                "decimal_value": "12",
                "text_value": null,
                "unit": "units_of_steel",
                "scaling": "per_building_level",
                "conditions": [],
                "required_dlcs": [],
                "excluded_dlcs": [],
                "provenance_id": "prov:safe:11"
            }],
            "notes": []
        }),
        Duration::ZERO,
    )
    .await;
    let missing_version = sample_plan(
        Some("victoria_3"),
        "",
        "Quanto custa a ferrovia?",
        &empty_version_url,
    );
    let RetrievalOutcome::Attached {
        evidence, detail, ..
    } = retrieve_with_timeout(&missing_version, Some("token"), Duration::from_secs(2)).await
    else {
        panic!("expected latest_fallback when game_version is empty");
    };

    assert_eq!(evidence.version, "1.15.3");
    assert_eq!(evidence.requested_version, None);
    assert_eq!(evidence.version_match, VersionMatch::LatestFallback);
    assert!(
        evidence
            .version_notice
            .as_deref()
            .unwrap()
            .contains("1.15.3")
    );
    assert!(detail.contains("v1.15.3 — última disponível; versão da campanha não informada"));

    let empty_reqs = empty_recorded.lock().await;
    assert_eq!(empty_reqs.len(), 1);
    assert!(empty_reqs[0].get("version").is_none());
    assert_eq!(empty_reqs[0]["version_policy"], "fallback_latest");
}

#[tokio::test]
async fn retrieval_handles_labeled_version_fallback_and_rejects_unlabeled_mismatches() {
    let (minor_url, _) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "victoria_3",
            "requested_version": "1.15.4",
            "version": "1.15.3",
            "version_match": "minor_fallback",
            "build": "",
            "snapshot_id": 12,
            "dlc_status": "confirmed",
            "facts": [{
                "id": 1,
                "subject_entity_key": "rail",
                "relation": "construction_input_steel",
                "object_entity_key": null,
                "decimal_value": "12",
                "text_value": null,
                "unit": "units_of_steel",
                "scaling": "per_building_level",
                "conditions": [],
                "required_dlcs": [],
                "excluded_dlcs": [],
                "provenance_id": "prov:12"
            }],
            "notes": []
        }),
        Duration::ZERO,
    )
    .await;
    let plan = sample_plan(
        Some("victoria_3"),
        "1.15.4",
        "Quanto custa a ferrovia?",
        &minor_url,
    );
    let RetrievalOutcome::Attached {
        evidence, detail, ..
    } = retrieve_with_timeout(&plan, Some("token"), Duration::from_secs(2)).await
    else {
        panic!("expected minor_fallback evidence");
    };

    assert_eq!(evidence.requested_version.as_deref(), Some("1.15.4"));
    assert_eq!(evidence.version, "1.15.3");
    assert_eq!(evidence.version_match, VersionMatch::MinorFallback);
    assert!(
        evidence
            .version_notice
            .as_deref()
            .unwrap()
            .contains("1.15.4")
    );
    assert_eq!(
        detail,
        "1 evidência(s) da base (v1.15.3 — versão mais próxima disponível; campanha em v1.15.4) enviadas ao provedor de IA."
    );

    let (wrong_game_fallback_url, _) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "frontier_ledger",
            "requested_version": "1.15.4",
            "version": "1.15.3",
            "version_match": "minor_fallback",
            "build": "",
            "snapshot_id": 12,
            "dlc_status": "confirmed",
            "facts": [],
            "notes": []
        }),
        Duration::ZERO,
    )
    .await;
    let plan = sample_plan(
        Some("victoria_3"),
        "1.15.4",
        "Quanto custa a ferrovia?",
        &wrong_game_fallback_url,
    );
    assert_eq!(
        retrieve_with_timeout(&plan, Some("token"), Duration::from_secs(2)).await,
        RetrievalOutcome::Fallback {
            reason: "Resposta da base descartada: jogo incompatível.".into(),
        }
    );

    let (exact_mismatch_url, _) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "victoria_3",
            "requested_version": "1.15.4",
            "version": "1.15.3",
            "version_match": "exact",
            "build": "",
            "snapshot_id": 12,
            "dlc_status": "confirmed",
            "facts": [],
            "notes": []
        }),
        Duration::ZERO,
    )
    .await;
    let plan = sample_plan(
        Some("victoria_3"),
        "1.15.4",
        "Quanto custa a ferrovia?",
        &exact_mismatch_url,
    );
    assert_eq!(
        retrieve_with_timeout(&plan, Some("token"), Duration::from_secs(2)).await,
        RetrievalOutcome::Fallback {
            reason: "Resposta da base descartada: versão incompatível.".into(),
        }
    );

    let (minor_empty_req_url, _) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "victoria_3",
            "requested_version": null,
            "version": "1.15.3",
            "version_match": "minor_fallback",
            "build": "",
            "snapshot_id": 12,
            "dlc_status": "confirmed",
            "facts": [],
            "notes": []
        }),
        Duration::ZERO,
    )
    .await;
    let plan = sample_plan(
        Some("victoria_3"),
        "",
        "Quanto custa a ferrovia?",
        &minor_empty_req_url,
    );
    assert_eq!(
        retrieve_with_timeout(&plan, Some("token"), Duration::from_secs(2)).await,
        RetrievalOutcome::Fallback {
            reason: "Resposta da base descartada: versão incompatível.".into(),
        }
    );

    let (unmapped_dlc_url, _) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "victoria_3",
            "requested_version": "1.16.0",
            "version": "1.15.3",
            "version_match": "latest_fallback",
            "build": "",
            "snapshot_id": 12,
            "dlc_status": "unmapped",
            "facts": [],
            "notes": []
        }),
        Duration::ZERO,
    )
    .await;
    let plan = sample_plan(
        Some("victoria_3"),
        "1.16.0",
        "Quanto custa a ferrovia?",
        &unmapped_dlc_url,
    );
    assert_eq!(
        retrieve_with_timeout(&plan, Some("token"), Duration::from_secs(2)).await,
        RetrievalOutcome::Fallback {
            reason: "DLCs da campanha não mapeadas na base v1.15.3 (versão de referência); análise continuou sem consulta.".into(),
        }
    );
}

#[tokio::test]
async fn retrieval_preserves_evergreen_provenance_and_filters_removal_notices() {
    let (url, _) = spawn_mock_server(
        "200 OK",
        json!({
            "game_id": "victoria_3",
            "requested_version": "1.15",
            "version": "1.15",
            "version_match": "exact",
            "build": "",
            "snapshot_id": 20,
            "dlc_status": "confirmed",
            "facts": [],
            "notes": [{
                "id": 1,
                "topic": "ferrovia_eterna",
                "body": "Nota evergreen verificada na 1.10.",
                "provenance_id": "prov:ev:1",
                "verified_version": "1.10",
                "stale_dependencies": true
            }],
            "removal_notices": [
                {
                    "id": 2,
                    "entity_key": "old_rail",
                    "entity_type": "building",
                    "aliases": ["ferrovia"],
                    "last_present_version": "1.10",
                    "removed_in_version": "1.15",
                    "replacement_entity_key": "rail",
                    "body": "Removida na versão 1.15.",
                    "provenance_id": "prov:rem:2"
                },
                {
                    "id": 3,
                    "entity_key": "leaked_notice",
                    "entity_type": "building",
                    "aliases": ["ferrovia"],
                    "last_present_version": "1.10",
                    "removed_in_version": "1.15",
                    "body": "Extraído de /Users/owner/game.txt",
                    "provenance_id": "prov:rem:3"
                }
            ]
        }),
        Duration::ZERO,
    )
    .await;

    let plan = sample_plan(Some("victoria_3"), "1.15", "Quanto custa a ferrovia?", &url);
    let RetrievalOutcome::Attached {
        evidence,
        evidence_count,
        ..
    } = retrieve_with_timeout(&plan, Some("token"), Duration::from_secs(2)).await
    else {
        panic!("expected attached evidence with evergreen note and removal notice");
    };

    assert_eq!(evidence_count, 2);
    assert_eq!(evidence.notes.len(), 1);
    assert_eq!(evidence.notes[0].verified_version.as_deref(), Some("1.10"));
    assert!(evidence.notes[0].stale_dependencies);
    assert_eq!(evidence.removal_notices.len(), 1);
    assert_eq!(evidence.removal_notices[0].entity_key, "old_rail");
    assert_eq!(
        evidence.removal_notices[0]
            .replacement_entity_key
            .as_deref(),
        Some("rail")
    );
}

#[test]
fn poe2_resolves_only_scoped_labels_and_requires_exact_patch_and_tier() {
    for question in [
        "Tiro Múltiplo I com Flecha Relampejante?",
        "Lightning Arrow (Multishot 1)",
        "Flecha Relampejante + Multishot I",
    ] {
        assert_eq!(
            resolve_terms("poe2", "1.0.0", question),
            ["lightning_arrow", "multishot_i"]
        );
    }

    assert_eq!(
        resolve_terms("poe2", "1.0.0", "O que falta no ato 1?"),
        ["act_1"]
    );
    assert_eq!(
        resolve_terms("poe2", "1.0.0", "Perfuracao 3"),
        ["pierce_iii"]
    );
    assert_eq!(
        resolve_terms("poe2", "1.0.0", "Tiro Multiplo II"),
        ["multishot_ii"]
    );

    for question in ["Tiro Múltiplo", "Pierce", "ferrovia", "PoE 1 Freythorn"] {
        assert!(
            resolve_terms("poe2", "1.0.0", question).is_empty(),
            "{question}"
        );
    }

    assert!(resolve_terms("victoria_3", "", "Freythorn").is_empty());

    for version in ["", "1.0", "1.0.0aa", "1.0.0.1"] {
        let plan = sample_plan(Some("poe2"), version, "Freythorn", "http://localhost");
        assert!(build_search_request(&plan, "poe2").is_none());
    }
}

#[tokio::test]
async fn poe2_rejects_version_fallback_and_outdated_notes_without_sending_player_text() {
    for (version, matched) in [("1.0.0", "exact"), ("1.0.1", "minor_fallback")] {
        let (url, recorded) = spawn_mock_server(
            "200 OK",
            json!({
                "game_id":"poe2",
                "requested_version":"1.0.0",
                "version":version,
                "version_match":matched,
                "snapshot_id":5,
                "dlc_status":"unsupported",
                "notes":[
                    {"id":1, "topic":"claim", "body":"Verify the reward.", "provenance_id":"p1", "verified_version":"1.0.0"},
                    {"id":2, "topic":"old", "body":"Old rule", "provenance_id":"p2", "verified_version":"0.5.0"},
                    {"id":3, "topic":"stale", "body":"Stale rule", "provenance_id":"p3", "stale_dependencies":true}
                ]
            }),
            Duration::ZERO,
        ).await;
        let plan = sample_plan(Some("poe2"), "1.0.0", "Private name, Freythorn?", &url);
        let result = retrieve_with_timeout(&plan, Some("test-token"), Duration::from_secs(2)).await;
        let requests = recorded.lock().await;
        assert_eq!(requests[0]["terms"], json!(["freythorn"]));
        assert_eq!(requests[0]["version_policy"], "exact");
        assert!(!requests[0].to_string().contains("Private name"));

        if matched == "exact" {
            let RetrievalOutcome::Attached { evidence, .. } = result else {
                panic!("expected the current note");
            };
            assert_eq!(evidence.notes.len(), 1);
            assert_eq!(evidence.notes[0].id, 1);
        } else {
            assert!(matches!(result, RetrievalOutcome::Fallback { .. }));
        }
    }
}

#[test]
#[ignore = "requires the private Content Host pilot manifest via COPLAYER_POE2_CASES"]
fn poe2_private_corpus_parity() {
    let path = std::path::PathBuf::from(std::env::var_os("COPLAYER_POE2_CASES").unwrap());
    let manifest: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let notes = path.parent().unwrap().join("../notes/poe2.notes.json");
    let package: Value = serde_json::from_slice(&std::fs::read(notes).unwrap()).unwrap();
    let cases = manifest["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 24);
    assert_eq!(package["game_id"], "poe2");

    let mut errors = Vec::new();
    let mut resolved = serde_json::Map::new();
    for case in cases {
        let id = case["case_id"].as_str().unwrap();
        let mut expected: Vec<String> = serde_json::from_value(case["terms"].clone()).unwrap();
        expected.retain(|key| {
            package["entities"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entity| entity["key"] == *key)
        });
        expected.sort();

        for locale in ["question_pt_br", "question_en"] {
            let terms = resolve_terms("poe2", "1.0.0", case[locale].as_str().unwrap());
            resolved.insert(format!("{id}.{locale}"), json!(&terms));
            if terms != expected {
                errors.push(format!("{id} {locale}: {terms:?} vs {expected:?}"));
            }

            for note_id in case["expected_note_ids"].as_array().unwrap() {
                let note = package["notes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|note| note["note_id"] == *note_id)
                    .unwrap();
                if !terms.iter().any(|key| {
                    note["entity_keys"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(key))
                }) {
                    errors.push(format!("{id} {locale}: missing key for {note_id}"));
                }
            }
        }
    }

    if let Some(path) = std::env::var_os("COPLAYER_POE2_RESOLVED") {
        std::fs::write(path, serde_json::to_vec_pretty(&resolved).unwrap()).unwrap();
    }

    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
#[ignore = "requires the private 1.0.1.2.2 vocabulary via COPLAYER_POE2_DIR"]
fn poe2_repoe_vocabulary_smoke() {
    let request = |text: &str| {
        let plan = sample_plan(Some("poe2"), "1.0.1.2.2", text, "http://localhost");
        let request = build_search_request(&plan, "poe2").expect("installed RePoE vocabulary");
        assert_eq!(request.version.as_deref(), Some("1.0.1.2.2"));
        assert_eq!(request.version_policy, "exact");

        request.terms
    };

    assert_eq!(
        request("Lightning Arrow e Tiro Múltiplo I"),
        ["lightning_arrow", "multishot_i"]
    );

    for (english, portuguese) in [
        ("Fireball", "Bola de Fogo"),
        ("Frost Bomb", "Bomba Congelante"),
    ] {
        let terms = request(english);
        assert_eq!(terms.len(), 1);
        assert_eq!(terms, request(portuguese));

        let mut expected = terms;
        expected.push("gem_level_12".into());
        expected.sort();
        assert_eq!(request(&format!("{english} level 12")), expected);
        assert_eq!(request(&format!("{portuguese} nível 12")), expected);
    }
}

#[test]
#[ignore = "requires the expanded private 1.0.1.2.2 vocabulary"]
fn poe2_repoe_expanded_vocabulary_smoke() {
    let terms = |text: &str| {
        let plan = sample_plan(Some("poe2"), "1.0.1.2.2", text, "http://localhost");

        build_search_request(&plan, "poe2").map(|request| request.terms)
    };

    for (english, portuguese, key) in [
        (
            "Chaos Inoculation",
            "Inoculação do Caos",
            "passive_30c89e8ac7225add3d29",
        ),
        ("Deadeye", "Atiradora", "ascendancy_bcb0679a20594d3dcb10"),
        (
            "Endless Munitions",
            "Munições Infinitas",
            "passive_60ff7e3d59c432d4d8c6",
        ),
        ("Headhunter", "Caça-cabeças", "unique_7f6475cc08272202ad9c"),
        (
            "passive Lightning Rod",
            "passiva Lightning Rod",
            "passive_8b29468d293f36fa66b9",
        ),
        (
            "gem Lightning Rod",
            "gema Lightning Rod",
            "gem_fc8a48d2beda8d0594f1",
        ),
    ] {
        for name in [english, portuguese] {
            assert_eq!(terms(name).expect(name), [key], "{name}");
        }
    }

    assert!(terms("Lightning Rod").is_none());
    assert!(terms("Para-raios").is_none());
}

#[test]
fn poe2_outbound_search_never_contains_raw_character_or_item_clipboard_text() {
    let clipboard_question = "\
Estou comparando essas botas com minha Lightning Arrow:
Item Class: Boots
Rarity: Rare
Storm Stride
+24% to Fire Resistance
+78 to maximum Life
Character totals: Fire Res 78%, Dex 112, Level 42";

    let plan = sample_plan(
        Some("poe2"),
        "1.0.0",
        clipboard_question,
        "http://127.0.0.1:8000",
    );
    let request =
        super::client::build_search_request(&plan, "poe2").expect("expected canonical gem key");
    let serialized = serde_json::to_string(&request).unwrap();

    assert_eq!(request.terms, vec!["lightning_arrow"]);
    assert!(!serialized.contains("Storm Stride"));
    assert!(!serialized.contains("Fire Res 78%"));
    assert!(!serialized.contains("Dex 112"));
}

#[test]
fn poe2_outbound_search_never_contains_raw_map_modifiers_or_private_atlas_allocations() {
    let map_and_atlas_question = "\
Esse mapa é perigoso para minha Lightning Arrow?
Waystone (Tier 14)
Players have -14% to all Maximum Resistances
Monsters gain 28% of Damage as Extra Fire Damage
My allocated Atlas nodes: AtlasGenericStart, Delwyn's Tracking (14 points left)";

    let plan = sample_plan(
        Some("poe2"),
        "1.0.0",
        map_and_atlas_question,
        "http://127.0.0.1:8000",
    );
    let request =
        super::client::build_search_request(&plan, "poe2").expect("expected canonical gem key");
    let serialized = serde_json::to_string(&request).unwrap();

    assert_eq!(request.terms, vec!["lightning_arrow"]);
    assert!(!serialized.contains("Waystone (Tier 14)"));
    assert!(!serialized.contains("-14% to all Maximum Resistances"));
    assert!(!serialized.contains("AtlasGenericStart"));
}

#[test]
fn poe2_outbound_search_never_contains_private_build_export_or_simulation_payloads() {
    let build_question = r#"
Qual troca ajuda mais para minha Lightning Arrow?
<PathOfBuilding>
  <Build className="Ranger" ascendClassName="Deadeye" level="78" accountName="PrivatePlayer123"/>
  <Tree><Spec nodes="100,101,102"/></Tree>
</PathOfBuilding>
"#;

    let plan = sample_plan(
        Some("poe2"),
        "1.0.0",
        build_question,
        "http://127.0.0.1:8000",
    );
    let request =
        super::client::build_search_request(&plan, "poe2").expect("expected canonical gem key");
    let serialized = serde_json::to_string(&request).unwrap();

    assert_eq!(request.terms, vec!["lightning_arrow"]);
    assert!(!serialized.contains("PathOfBuilding"));
    assert!(!serialized.contains("PrivatePlayer123"));
    assert!(!serialized.contains("100,101,102"));
}

static OAUTH_TEST_GUARD: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

#[test]
fn pkce_s256_generation_produces_rfc7636_compliant_pair() {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use sha2::{Digest, Sha256};

    let (verifier, challenge) = super::auth::generate_pkce().unwrap();

    assert_eq!(verifier.len(), 43);
    assert_eq!(challenge.len(), 43);
    assert!(
        verifier
            .bytes()
            .all(|b| matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'))
    );
    assert_eq!(
        challenge,
        URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
    );

    let local_auth = super::auth::build_authorize_url(
        &validate_api_url("http://localhost:8001/").unwrap(),
        "http://127.0.0.1:49200/callback",
        "state-custom-port",
        &challenge,
        "MacBook",
    )
    .unwrap();
    assert!(local_auth.starts_with("http://127.0.0.1:8001/oauth/authorize?"));

    let https_auth = super::auth::build_authorize_url(
        &validate_api_url("https://content.example.com:8443/").unwrap(),
        "http://127.0.0.1:49200/callback",
        "state-custom-https-port",
        &challenge,
        "MacBook",
    )
    .unwrap();
    assert!(https_auth.starts_with("https://content.example.com:8443/oauth/authorize?"));
}

#[tokio::test]
async fn oauth_loopback_listener_exchanges_code_ignores_favicon_and_handles_disconnect() {
    let _serial = OAUTH_TEST_GUARD.lock().await;
    super::test_store::clear_all();

    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = server.local_addr().unwrap().port();
    let api_url = format!("http://127.0.0.1:{port}");
    let logout_called = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let logout_flag = logout_called.clone();

    tokio::spawn(async move {
        for _ in 0..2 {
            let Ok((mut stream, _)) = server.accept().await else {
                break;
            };
            let mut buf = vec![0u8; 8192];
            let read = stream.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..read]);

            if req.starts_with("POST /v1/auth/token ") {
                let body = json!({
                    "access_token": "cph_initial_access",
                    "refresh_token": "cpr_initial_refresh",
                    "token_type": "Bearer",
                    "expires_in": 900,
                    "expires_at": "2026-12-29T14:00:00Z",
                    "scope": "search",
                    "session_id": 42,
                    "user": {
                        "id": 7,
                        "name": "Lucca",
                        "email": "lucca@example.test",
                        "role": "user"
                    }
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            } else if req.starts_with("POST /v1/auth/logout ") {
                logout_flag.store(true, std::sync::atomic::Ordering::SeqCst);
                let _ = stream
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .await;
            }
            let _ = stream.shutdown().await;
        }
    });

    let auth_state = super::auth::KnowledgeAuthState::default();
    let snapshot = auth_state
        .start_login(&api_url, None, false)
        .await
        .expect("start_login should succeed");
    assert!(snapshot.pending);

    let authorize_url = tauri::Url::parse(snapshot.login_url.as_deref().unwrap()).unwrap();
    let params: std::collections::HashMap<_, _> =
        authorize_url.query_pairs().into_owned().collect();
    let redirect_uri = params.get("redirect_uri").unwrap();
    let state = params.get("state").unwrap();

    // First send /favicon.ico to verify the listener returns 404 and keeps listening.
    let cb_origin = redirect_uri.trim_end_matches("/callback");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let fav = client
        .get(format!("{cb_origin}/favicon.ico"))
        .send()
        .await
        .unwrap();
    assert_eq!(fav.status(), reqwest::StatusCode::NOT_FOUND);

    // Then deliver the real OAuth callback.
    let cb = client
        .get(format!("{redirect_uri}?code=cpc_mock_code&state={state}"))
        .send()
        .await
        .unwrap();
    assert_eq!(cb.status(), reqwest::StatusCode::OK);

    // Wait briefly for the background task to finalize snapshot.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let done = auth_state.snapshot().await;
    assert!(!done.pending);
    assert!(done.error.is_none());

    let session = super::load_oauth_session_for_url(&api_url).expect("oauth session saved");
    assert_eq!(session.access_token, "cph_initial_access");
    assert_eq!(session.user.email, "lucca@example.test");

    // Different host must NEVER receive this host's OAuth session.
    assert!(super::load_oauth_session_for_url("https://other.example.com").is_none());

    // Disconnect calls POST /v1/auth/logout and clears the stored session.
    super::auth::disconnect(&api_url, &auth_state)
        .await
        .expect("disconnect should succeed");
    assert!(logout_called.load(std::sync::atomic::Ordering::SeqCst));
    assert!(super::load_oauth_session_for_url(&api_url).is_none());
}

#[tokio::test]
async fn concurrent_401_requests_deduplicate_refresh_and_invalid_grant_clears_session() {
    let _serial = OAUTH_TEST_GUARD.lock().await;
    super::test_store::clear_all();

    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = server.local_addr().unwrap().port();
    let api_url = format!("http://127.0.0.1:{port}");
    let refresh_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let refresh_counter = refresh_calls.clone();

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = server.accept().await else {
                break;
            };
            let counter = refresh_counter.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let read = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..read]);

                if req.starts_with("POST /v1/auth/refresh ") {
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    let body = json!({
                        "access_token": "cph_rotated_access",
                        "refresh_token": "cpr_rotated_refresh",
                        "token_type": "Bearer",
                        "expires_in": 900,
                        "expires_at": "2026-12-29T15:00:00Z",
                        "scope": "search",
                        "session_id": 42,
                        "user": {
                            "id": 7,
                            "name": "Lucca",
                            "email": "lucca@example.test",
                            "role": "user"
                        }
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                } else if req.starts_with("GET /v1/games ") {
                    if req.contains("Bearer cph_rotated_access") {
                        let body = json!({ "games": [] }).to_string();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                    } else {
                        let _ = stream
                            .write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                    }
                }
                let _ = stream.shutdown().await;
            });
        }
    });

    // Save an OAuth session whose access_token will be rejected with 401 by the mock server.
    super::save_oauth_session(&super::StoredOAuthSession {
        api_url: api_url.clone(),
        client_id: super::auth::OAUTH_CLIENT_ID.into(),
        access_token: "cph_stale_access".into(),
        refresh_token: "cpr_valid_refresh".into(),
        expires_at: "2026-12-29T15:00:00Z".into(),
        expires_at_epoch: super::auth::now_unix_secs() + 600,
        session_id: 42,
        user: super::KnowledgeAccount {
            id: 7,
            name: "Lucca".into(),
            email: "lucca@example.test".into(),
            role: "user".into(),
        },
    })
    .unwrap();

    // Fire two concurrent fetch_games_authenticated requests that both hit 401.
    let (res_a, res_b) = tokio::join!(
        super::client::fetch_games_authenticated(&api_url),
        super::client::fetch_games_authenticated(&api_url),
    );
    assert!(res_a.is_ok(), "first call failed: {res_a:?}");
    assert!(res_b.is_ok(), "second call failed: {res_b:?}");
    assert_eq!(
        refresh_calls.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "concurrent 401s must deduplicate to a single /v1/auth/refresh call"
    );

    // Now test invalid_grant clearing the stored session vs 500 preserving it.
    let bad_server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bad_port = bad_server.local_addr().unwrap().port();
    let bad_url = format!("http://127.0.0.1:{bad_port}");

    tokio::spawn(async move {
        for status in ["500 Internal Server Error", "401 Unauthorized"] {
            let Ok((mut stream, _)) = bad_server.accept().await else {
                break;
            };
            let mut buf = vec![0u8; 4096];
            let _ = stream.read(&mut buf).await;
            let resp =
                format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });

    super::save_oauth_session(&super::StoredOAuthSession {
        api_url: bad_url.clone(),
        client_id: super::auth::OAUTH_CLIENT_ID.into(),
        access_token: "cph_exp".into(),
        refresh_token: "cpr_revoked".into(),
        expires_at: "2026-12-29T15:00:00Z".into(),
        expires_at_epoch: 1,
        session_id: 99,
        user: super::KnowledgeAccount {
            id: 7,
            name: "Lucca".into(),
            email: "lucca@example.test".into(),
            role: "user".into(),
        },
    })
    .unwrap();

    // 500 must NOT clear the stored session.
    let transient = super::auth::refresh_oauth_session(&bad_url, "cph_exp").await;
    assert!(matches!(
        transient,
        Err(super::auth::RefreshFailure::Transient(_))
    ));
    assert!(super::load_oauth_session_for_url(&bad_url).is_some());

    // 401 invalid_grant MUST clear the stored session.
    let revoked = super::auth::refresh_oauth_session(&bad_url, "cph_exp").await;
    assert!(matches!(
        revoked,
        Err(super::auth::RefreshFailure::InvalidGrant(_))
    ));
    assert!(super::load_oauth_session_for_url(&bad_url).is_none());
}
