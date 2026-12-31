//! Shared synthetic PoE2 H4/H5 host fixture server and synthetic Atlas Skills PNG generator.
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use image::{ImageFormat, Rgb, RgbImage};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

#[derive(Clone, Debug)]
pub(super) struct CapturedHostRequest {
    pub id: u64,
    pub path: String,
    pub body: Value,
    pub status: u16,
    pub incomplete: bool,
    pub elapsed_ms: f64,
}

#[derive(Clone)]
pub(super) struct FixtureHostConfig {
    pub active_snapshot_id: i64,
    pub legacy_host: bool,
    pub delay: Duration,
    pub force_incomplete_after_groups: Option<usize>,
    pub pad_note_body_bytes: usize,
}

impl Default for FixtureHostConfig {
    fn default() -> Self {
        Self {
            active_snapshot_id: 12,
            legacy_host: false,
            delay: Duration::ZERO,
            force_incomplete_after_groups: None,
            pad_note_body_bytes: 0,
        }
    }
}

pub(super) struct FixtureHost {
    pub url: String,
    pub config: Arc<Mutex<FixtureHostConfig>>,
    pub captured: Arc<Mutex<Vec<CapturedHostRequest>>>,
    handle: JoinHandle<()>,
}

impl Drop for FixtureHost {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

impl FixtureHost {
    pub(super) async fn spawn(initial: FixtureHostConfig) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let config = Arc::new(Mutex::new(initial));
        let captured = Arc::new(Mutex::new(Vec::new()));
        let next_id = Arc::new(AtomicU64::new(1));
        let cfg_clone = Arc::clone(&config);
        let cap_clone = Arc::clone(&captured);
        let id_clone = Arc::clone(&next_id);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let cfg = Arc::clone(&cfg_clone);
                let cap = Arc::clone(&cap_clone);
                let req_id = id_clone.fetch_add(1, Ordering::Relaxed);
                tokio::spawn(async move {
                    handle_connection(&mut stream, req_id, &cfg, &cap).await;
                });
            }
        });

        Self {
            url: format!("http://{addr}"),
            config,
            captured,
            handle,
        }
    }

    pub(super) fn set_snapshot(&self, snapshot_id: i64) {
        self.config.lock().unwrap().active_snapshot_id = snapshot_id;
    }

    pub(super) fn set_delay(&self, delay: Duration) {
        self.config.lock().unwrap().delay = delay;
    }

    pub(super) fn set_force_incomplete(&self, after_groups: Option<usize>) {
        self.config.lock().unwrap().force_incomplete_after_groups = after_groups;
    }

    pub(super) fn take_captured(&self) -> Vec<CapturedHostRequest> {
        std::mem::take(&mut *self.captured.lock().unwrap())
    }
}

struct RuleFixture {
    entity_key: &'static str,
    display_name: &'static str,
    aliases: &'static [&'static str],
    note_id: i64,
    topic: &'static str,
    body: &'static str,
    provenance_id: &'static str,
    limitations: &'static [&'static str],
}

const POE2_RULES: &[RuleFixture] = &[
    RuleFixture {
        entity_key: "lightning_arrow",
        display_name: "Lightning Arrow",
        aliases: &["lightning_arrow", "Lightning Arrow", "Flecha Relampejante"],
        note_id: 100,
        topic: "skill_gem",
        body: "Lightning Arrow is a Bow attack skill in Path of Exile 2 that converts physical damage to lightning and fires chaining lightning beams at nearby enemies on hit.",
        provenance_id: "repoe:poe2:1.0.1.2.2:gem:lightning_arrow",
        limitations: &[],
    },
    RuleFixture {
        entity_key: "atlas_skills",
        display_name: "Atlas Skills",
        aliases: &[
            "atlas_skills",
            "Atlas Skills",
            "Atlas",
            "Habilidades do Atlas",
        ],
        note_id: 101,
        topic: "atlas",
        body: "Atlas Skills let players specialize endgame map encounters, including Essence Dowsing selectors for Essence types.",
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:skills",
        limitations: &[],
    },
    RuleFixture {
        entity_key: "essence",
        display_name: "Essence",
        aliases: &["essence", "Essence", "Essências", "Essência"],
        note_id: 102,
        topic: "crafting",
        body: "Essences upgrade or modify equipment with targeted modifier categories; Greater and Perfect tiers correspond to specific stat families. partial_export_only: exact affix roll tables are unverified.",
        provenance_id: "repoe:poe2:1.0.1.2.2:crafting:essence",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "essence_dowsing",
        display_name: "Essence Dowsing",
        aliases: &[
            "essence_dowsing",
            "Essence Dowsing",
            "Radiestesia de Essência",
        ],
        note_id: 103,
        topic: "atlas",
        body: "Essence Dowsing offers eight mutually exclusive Atlas specialization choices that grant 150% increased chance for found Essences to belong to the chosen family.",
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:essence_dowsing",
        limitations: &[],
    },
    RuleFixture {
        entity_key: "essence_dowsing_body",
        display_name: "Essence Dowsing: Body",
        aliases: &["Essence Dowsing: Body", "Radiestesia de Essência: Corpo"],
        note_id: 110,
        topic: "atlas",
        body: "Essence Dowsing: Body — 150% increased chance for found Essences to be Life family (Greater Essence of the Body, Perfect Essence of the Body). Does not guarantee total drop rate or trade value.",
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_body",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "essence_dowsing_mind",
        display_name: "Essence Dowsing: Mind",
        aliases: &["Essence Dowsing: Mind", "Radiestesia de Essência: Mente"],
        note_id: 111,
        topic: "atlas",
        body: "Essence Dowsing: Mind — 150% increased chance for found Essences to be Mana family (Greater Essence of the Mind, Perfect Essence of the Mind).",
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_mind",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "essence_dowsing_enhancement",
        display_name: "Essence Dowsing: Enhancement",
        aliases: &[
            "Essence Dowsing: Enhancement",
            "Radiestesia de Essência: Melhoria",
        ],
        note_id: 112,
        topic: "atlas",
        body: "Essence Dowsing: Enhancement — 150% increased chance for found Essences to be Armour, Evasion, and Energy Shield defence family (Greater Essence of Enhancement, Perfect Essence of Enhancement).",
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_enhancement",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "essence_dowsing_abrasion",
        display_name: "Essence Dowsing: Abrasion",
        aliases: &[
            "Essence Dowsing: Abrasion",
            "Radiestesia de Essência: Abrasão",
        ],
        note_id: 113,
        topic: "atlas",
        body: "Essence Dowsing: Abrasion — 150% increased chance for found Essences to be Physical family (Greater Essence of Abrasion, Perfect Essence of Abrasion).",
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_abrasion",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "essence_dowsing_flames",
        display_name: "Essence Dowsing: Flames",
        aliases: &["Essence Dowsing: Flames", "Radiestesia de Essência: Chamas"],
        note_id: 114,
        topic: "atlas",
        body: "Essence Dowsing: Flames — 150% increased chance for found Essences to be Fire family (Greater Essence of Flames, Perfect Essence of Flames, Greater Essence of Insulation, Perfect Essence of Insulation).",
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_flames",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "essence_dowsing_ice",
        display_name: "Essence Dowsing: Ice",
        aliases: &["Essence Dowsing: Ice", "Radiestesia de Essência: Gelo"],
        note_id: 115,
        topic: "atlas",
        body: "Essence Dowsing: Ice — 150% increased chance for found Essences to be Cold family (Greater Essence of Ice, Perfect Essence of Ice, Greater Essence of Thawing, Perfect Essence of Thawing).",
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_ice",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "essence_dowsing_electricity",
        display_name: "Essence Dowsing: Electricity",
        aliases: &[
            "Essence Dowsing: Electricity",
            "Radiestesia de Essência: Eletricidade",
        ],
        note_id: 116,
        topic: "atlas",
        body: "Essence Dowsing: Electricity — 150% increased chance for found Essences to be Lightning family (Greater Essence of Electricity, Perfect Essence of Electricity, Greater Essence of Grounding, Perfect Essence of Grounding).",
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_electricity",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "essence_dowsing_ruin",
        display_name: "Essence Dowsing: Ruin",
        aliases: &["Essence Dowsing: Ruin", "Radiestesia de Essência: Ruína"],
        note_id: 117,
        topic: "atlas",
        body: "Essence Dowsing: Ruin — 150% increased chance for found Essences to be Chaos family (Greater Essence of Ruin, Perfect Essence of Ruin).",
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_ruin",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "greater_essence_of_the_body",
        display_name: "Greater Essence of the Body",
        aliases: &["Greater Essence of the Body", "Essência de Corpo Superior"],
        note_id: 210,
        topic: "essence",
        body: "Greater Essence of the Body targets Life modifiers on eligible items. partial_export_only: exact affix tiers are not verified in this export.",
        provenance_id: "repoe:poe2:1.0.1.2.2:essence:greater_body",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "greater_essence_of_electricity",
        display_name: "Greater Essence of Electricity",
        aliases: &[
            "Greater Essence of Electricity",
            "Essência de Eletricidade Superior",
        ],
        note_id: 216,
        topic: "essence",
        body: "Greater Essence of Electricity targets Lightning offensive modifiers on eligible items. partial_export_only: exact affix roll bounds are unverified.",
        provenance_id: "repoe:poe2:1.0.1.2.2:essence:greater_electricity",
        limitations: &["partial_export_only"],
    },
    RuleFixture {
        entity_key: "perfect_essence_of_grounding",
        display_name: "Perfect Essence of Grounding",
        aliases: &[
            "Perfect Essence of Grounding",
            "Essência de Aterramento Perfeita",
        ],
        note_id: 217,
        topic: "essence",
        body: "Perfect Essence of Grounding targets Lightning resistance/defensive modifiers on eligible items. partial_export_only: exact affix roll bounds are unverified.",
        provenance_id: "repoe:poe2:1.0.1.2.2:essence:perfect_grounding",
        limitations: &["partial_export_only"],
    },
];

fn find_rule(term: &str) -> Option<&'static RuleFixture> {
    let lowered = term.trim().to_lowercase();

    POE2_RULES.iter().find(|rule| {
        rule.entity_key.eq_ignore_ascii_case(&lowered)
            || rule.display_name.to_lowercase() == lowered
            || rule
                .aliases
                .iter()
                .any(|alias| alias.to_lowercase() == lowered)
    })
}

async fn handle_connection(
    stream: &mut tokio::net::TcpStream,
    req_id: u64,
    config: &Arc<Mutex<FixtureHostConfig>>,
    captured: &Arc<Mutex<Vec<CapturedHostRequest>>>,
) {
    let started = Instant::now();
    let Some((path, body)) = read_http_json(stream).await else {
        return;
    };
    captured.lock().unwrap().push(CapturedHostRequest {
        id: req_id,
        path: path.clone(),
        body: body.clone(),
        status: 0,
        incomplete: false,
        elapsed_ms: 0.0,
    });

    let cfg = config.lock().unwrap().clone();
    if !cfg.delay.is_zero() {
        tokio::time::sleep(cfg.delay).await;
    }

    let (status, response_body) = match path.as_str() {
        "/v1/discover" if cfg.legacy_host => ("404 Not Found", None),
        "/v1/discover" => build_discover_response(&body, &cfg),
        "/v1/search" => build_search_response(&body, &cfg),
        _ => ("404 Not Found", None),
    };
    let status_code = status
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(500);
    let incomplete = response_body
        .as_ref()
        .and_then(|val| val.get("incomplete").and_then(Value::as_bool))
        .unwrap_or(false);

    let bytes = response_body
        .map(|val| serde_json::to_vec(&val).unwrap())
        .unwrap_or_default();
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    );
    let wrote =
        stream.write_all(header.as_bytes()).await.is_ok() && stream.write_all(&bytes).await.is_ok();

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    if wrote
        && let Some(slot) = captured
            .lock()
            .unwrap()
            .iter_mut()
            .find(|entry| entry.id == req_id)
    {
        slot.status = status_code;
        slot.incomplete = incomplete;
        slot.elapsed_ms = elapsed_ms;
    }
}

async fn read_http_json(stream: &mut tokio::net::TcpStream) -> Option<(String, Value)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            break pos + 4;
        }
    };

    let headers = String::from_utf8_lossy(&buf[..header_end]);
    let path = headers
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .to_owned();
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (name, val) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| val.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);

    while buf.len() < header_end + content_length {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }

    let body = serde_json::from_slice(&buf[header_end..header_end + content_length]).ok()?;

    Some((path, body))
}

fn note_json(rule: &RuleFixture, pad_bytes: usize) -> Value {
    let body = if pad_bytes > 0 {
        format!("{} {}", rule.body, "x".repeat(pad_bytes))
    } else {
        rule.body.to_owned()
    };

    json!({
        "id": rule.note_id,
        "topic": rule.topic,
        "body": body,
        "provenance_id": rule.provenance_id,
        "verified_version": "1.0.1.2.2",
        "stale_dependencies": false,
        "source_label": "RePoE export",
        "limitations": rule.limitations,
    })
}

fn build_search_response(body: &Value, cfg: &FixtureHostConfig) -> (&'static str, Option<Value>) {
    let game_id = body["game_id"].as_str().unwrap_or("poe2");
    let version = body["version"].as_str().unwrap_or("1.0.1.2.2");
    if game_id != "poe2" || version != "1.0.1.2.2" {
        return (
            "200 OK",
            Some(json!({
                "game_id": game_id,
                "requested_version": version,
                "version": version,
                "version_match": "exact",
                "build": "",
                "snapshot_id": 0,
                "dlc_status": "confirmed",
                "facts": [],
                "notes": [],
                "removal_notices": []
            })),
        );
    }

    let notes: Vec<Value> = body["terms"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(find_rule)
        .map(|rule| note_json(rule, cfg.pad_note_body_bytes))
        .collect();

    (
        "200 OK",
        Some(json!({
            "game_id": "poe2",
            "requested_version": "1.0.1.2.2",
            "version": "1.0.1.2.2",
            "version_match": "exact",
            "build": "",
            "snapshot_id": cfg.active_snapshot_id,
            "dlc_status": "confirmed",
            "facts": [],
            "notes": notes,
            "removal_notices": []
        })),
    )
}

fn build_discover_response(body: &Value, cfg: &FixtureHostConfig) -> (&'static str, Option<Value>) {
    if let Some(expected) = body["expected_snapshot_id"].as_i64()
        && expected != cfg.active_snapshot_id
    {
        return ("409 Conflict", Some(json!({"error": "snapshot_changed"})));
    }

    let version = body["version"].as_str().unwrap_or("1.0.1.2.2");
    if body["game_id"].as_str() != Some("poe2") || version != "1.0.1.2.2" {
        return (
            "422 Unprocessable Entity",
            Some(json!({"error": "incompatible"})),
        );
    }

    let force_incomplete = cfg.force_incomplete_after_groups.is_some();
    if !force_incomplete && body["known_snapshot_id"].as_i64() == Some(cfg.active_snapshot_id) {
        return ("304 Not Modified", None);
    }

    let terms: Vec<&str> = body["terms"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut results = Vec::with_capacity(terms.len());
    let mut matched_rules: Vec<Option<&'static RuleFixture>> = Vec::with_capacity(terms.len());

    for &term in &terms {
        let Some(rule) = find_rule(term) else {
            results.push(json!({"term": term, "status": "unmatched", "candidates": []}));
            matched_rules.push(None);
            continue;
        };

        let match_kind = if rule.display_name.eq_ignore_ascii_case(term) {
            "exact"
        } else {
            "alias"
        };
        results.push(json!({
            "term": term,
            "status": "matched",
            "candidates": [{
                "entity_key": rule.entity_key,
                "display_name": rule.display_name,
                "match_kind": match_kind,
            }]
        }));
        matched_rules.push(Some(rule));
    }

    let (notes, groups, incomplete) =
        build_grouped_evidence(&body["comparison_groups"], &terms, &matched_rules, cfg);

    (
        "200 OK",
        Some(json!({
            "results": results,
            "evidence": {
                "game_id": "poe2",
                "requested_version": "1.0.1.2.2",
                "version": "1.0.1.2.2",
                "version_match": "exact",
                "build": "",
                "snapshot_id": cfg.active_snapshot_id,
                "dlc_status": "confirmed",
                "facts": [],
                "notes": notes,
                "removal_notices": []
            },
            "groups": groups,
            "incomplete": incomplete
        })),
    )
}

fn build_grouped_evidence(
    raw_groups: &Value,
    terms: &[&str],
    matched_rules: &[Option<&'static RuleFixture>],
    cfg: &FixtureHostConfig,
) -> (Vec<Value>, Vec<Value>, bool) {
    let Some(group_specs) = raw_groups.as_array().filter(|items| !items.is_empty()) else {
        let notes = matched_rules
            .iter()
            .flatten()
            .map(|rule| note_json(rule, cfg.pad_note_body_bytes))
            .collect();

        return (notes, Vec::new(), false);
    };

    let cutoff = cfg.force_incomplete_after_groups.unwrap_or(usize::MAX);
    let mut notes = Vec::new();
    let mut groups = Vec::new();
    let mut incomplete = false;

    for (group_index, spec) in group_specs.iter().enumerate() {
        let indices: Vec<usize> = spec
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().map(|n| n as usize))
            .collect();
        let entity_keys: Vec<&str> = indices
            .iter()
            .filter_map(|&idx| matched_rules.get(idx)?.as_ref().map(|r| r.entity_key))
            .collect();

        if group_index >= cutoff {
            incomplete = true;
            let missing_terms: Vec<&str> = indices
                .iter()
                .filter_map(|&idx| terms.get(idx).copied())
                .collect();
            groups.push(json!({
                "group_index": group_index,
                "term_indices": indices,
                "entity_keys": entity_keys,
                "status": "timed_out",
                "missing_reason": "timed_out",
                "patch": "1.0.1.2.2",
                "fact_ids": [],
                "note_ids": [],
                "removal_notice_ids": [],
                "provenance_ids": [],
                "source_labels": [],
                "limitations": [],
                "missing_terms": missing_terms,
            }));
            continue;
        }

        let mut note_ids = Vec::new();
        let mut prov_ids = Vec::new();
        let mut limitations = Vec::new();
        for &idx in &indices {
            let Some(rule) = matched_rules.get(idx).copied().flatten() else {
                continue;
            };
            notes.push(note_json(rule, cfg.pad_note_body_bytes));
            note_ids.push(rule.note_id);
            prov_ids.push(rule.provenance_id);
            limitations.extend(rule.limitations.iter().copied());
        }

        groups.push(json!({
            "group_index": group_index,
            "term_indices": indices,
            "entity_keys": entity_keys,
            "status": "complete",
            "patch": "1.0.1.2.2",
            "fact_ids": [],
            "note_ids": note_ids,
            "removal_notice_ids": [],
            "provenance_ids": prov_ids,
            "source_labels": ["RePoE export"],
            "limitations": limitations,
            "missing_terms": [],
        }));
    }

    (notes, groups, incomplete)
}

pub(super) fn write_paired_vocabulary(
    root: &Path,
    version: &str,
    aliases: BTreeMap<&str, Vec<&str>>,
    gem_keys: Vec<&str>,
) {
    let digest = Sha256::digest(serde_json::to_vec(&aliases).unwrap());
    let file = json!({
        "schema_version": 1,
        "game_id": "poe2",
        "version": version,
        "digest": format!("sha256:{digest:x}"),
        "aliases": aliases,
        "gem_keys": gem_keys,
    });
    let dir = root.join(version);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("vocabulary.json"),
        serde_json::to_vec(&file).unwrap(),
    )
    .unwrap();
}

/// Renders a 100% synthetic PoE2 Atlas Skills / Essence Dowsing PNG with crisp readable text
/// and the Electricity choice highlighted in cyan, without using any private game screenshot.
pub(super) fn render_synthetic_atlas_png() -> Vec<u8> {
    let mut img = RgbImage::from_pixel(920, 560, Rgb([18, 20, 28]));

    fill_rect(&mut img, 24, 20, 872, 520, Rgb([26, 30, 42]));
    draw_text(&mut img, 48, 36, "ATLAS SKILLS", 3, Rgb([236, 214, 152]));
    draw_text(&mut img, 48, 76, "ESSENCE DOWSING", 3, Rgb([242, 244, 248]));
    draw_text(
        &mut img,
        48,
        116,
        "CHOOSE ONE ESSENCE FAMILY (150% CHANCE):",
        2,
        Rgb([178, 186, 204]),
    );

    let options = [
        ("1. BODY", "LIFE"),
        ("2. MIND", "MANA"),
        ("3. ENHANCEMENT", "DEFENCES"),
        ("4. ABRASION", "PHYSICAL"),
        ("5. FLAMES", "FIRE / INSULATION"),
        ("6. ICE", "COLD / THAWING"),
        ("7. ELECTRICITY", "LIGHTNING / GROUNDING [SELECTED]"),
        ("8. RUIN", "CHAOS"),
    ];

    for (idx, (title, subtitle)) in options.iter().enumerate() {
        let y = 160 + (idx as u32) * 44;
        let selected = idx == 6;
        let bg = if selected {
            Rgb([28, 74, 108])
        } else {
            Rgb([36, 42, 58])
        };
        let fg = if selected {
            Rgb([255, 255, 255])
        } else {
            Rgb([224, 228, 236])
        };

        fill_rect(&mut img, 48, y, 824, 36, bg);
        draw_text(&mut img, 64, y + 10, title, 2, fg);
        draw_text(&mut img, 340, y + 10, subtitle, 2, Rgb([194, 212, 230]));
    }

    let mut data = Cursor::new(Vec::new());
    img.write_to(&mut data, ImageFormat::Png).unwrap();

    data.into_inner()
}

fn fill_rect(img: &mut RgbImage, x0: u32, y0: u32, w: u32, h: u32, color: Rgb<u8>) {
    for y in y0..(y0 + h).min(img.height()) {
        for x in x0..(x0 + w).min(img.width()) {
            img.put_pixel(x, y, color);
        }
    }
}

fn draw_text(img: &mut RgbImage, x0: u32, y0: u32, text: &str, scale: u32, color: Rgb<u8>) {
    let mut cursor = x0;
    for ch in text.chars() {
        let glyph = bitmap_glyph(ch.to_ascii_uppercase());
        for (row_idx, row_bits) in glyph.iter().enumerate() {
            for col_idx in 0..5 {
                if (row_bits & (1 << (4 - col_idx))) == 0 {
                    continue;
                }
                fill_rect(
                    img,
                    cursor + (col_idx as u32) * scale,
                    y0 + (row_idx as u32) * scale,
                    scale,
                    scale,
                    color,
                );
            }
        }
        cursor += 6 * scale;
    }
}

fn bitmap_glyph(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        _ => [0x00; 7],
    }
}
