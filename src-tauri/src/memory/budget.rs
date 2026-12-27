use super::{
    ConfigurationSnapshot, CurrentTurnInput, HistoricalExchange, HistoryWindowStats,
    VerifiedImageRef,
};

/// Upper safety bound for local draft and message text storage (replaces the old 16 KiB cut).
pub const MAX_TEXT_SAFETY_BYTES: usize = 512 * 1024;
pub const MAX_HISTORICAL_ATTACHMENTS: usize = 4;
pub const MAX_HISTORICAL_TOTAL_BYTES: u64 = 24 * 1024 * 1024;

const BASE_EXCHANGE_FRAMING_TOKENS: usize = 96;
const BASE_CURRENT_FRAMING_TOKENS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenBudget {
    pub total_tokens: usize,
    pub reserved_instructions_tokens: usize,
    pub reserved_output_tokens: usize,
    pub reserved_campaign_context_tokens: usize,
}

impl TokenBudget {
    /// Conservative context budget for ChatGPT subscription vision models.
    pub fn for_model(_model: &str) -> Self {
        Self::for_limits(None, None)
    }

    /// Bounded context budget derived from provider-advertised model limits.
    pub fn for_limits(context_limit: Option<usize>, output_limit: Option<usize>) -> Self {
        let total_tokens = context_limit.unwrap_or(128_000).clamp(32_000, 128_000);
        let reserved_output_tokens = output_limit.unwrap_or(12_000).clamp(4_096, 12_000);

        Self {
            total_tokens,
            reserved_instructions_tokens: 2_800,
            reserved_output_tokens,
            reserved_campaign_context_tokens: 6_000,
        }
    }

    #[cfg(test)]
    pub fn custom(
        total_tokens: usize,
        reserved_instructions_tokens: usize,
        reserved_output_tokens: usize,
        reserved_campaign_context_tokens: usize,
    ) -> Self {
        Self {
            total_tokens,
            reserved_instructions_tokens,
            reserved_output_tokens,
            reserved_campaign_context_tokens,
        }
    }

    pub fn available_for_current_and_history(&self) -> usize {
        self.total_tokens
            .saturating_sub(self.reserved_instructions_tokens)
            .saturating_sub(self.reserved_output_tokens)
            .saturating_sub(self.reserved_campaign_context_tokens)
    }
}

/// Conservative, deterministic UTF-8 token estimator (never slices or truncates text).
pub fn estimate_text_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }

    let utf8_estimate = text.len().div_ceil(3);
    let char_estimate = text.chars().count().div_ceil(2);
    utf8_estimate.max(char_estimate)
}

/// Deterministic high-detail vision tile token estimator (OpenAI 512x512 tiling formula).
pub fn estimate_image_tokens(width: u32, height: u32) -> usize {
    let mut w = width.max(1) as f64;
    let mut h = height.max(1) as f64;

    if w > 2048.0 || h > 2048.0 {
        let scale = 2048.0 / w.max(h);
        w *= scale;
        h *= scale;
    }

    if w.min(h) > 768.0 {
        let scale = 768.0 / w.min(h);
        w *= scale;
        h *= scale;
    }

    let tiles_x = (w / 512.0).ceil().max(1.0) as usize;
    let tiles_y = (h / 512.0).ceil().max(1.0) as usize;
    (85 + 170 * tiles_x * tiles_y).max(255)
}

#[derive(Clone, Debug)]
pub enum HistoricalAttachmentCandidate {
    Available(VerifiedImageRef),
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct HistoricalExchangeCandidate {
    pub message_id: String,
    pub created_at_ms: i64,
    pub configuration: ConfigurationSnapshot,
    pub player_text: String,
    pub assistant_reply: String,
    pub attachments: Vec<HistoricalAttachmentCandidate>,
}

#[derive(Clone, Debug)]
pub struct CurrentTurnCandidate {
    pub message_id: String,
    pub created_at_ms: i64,
    pub text: String,
    pub attachments: Vec<VerifiedImageRef>,
}

#[derive(Clone, Debug)]
pub struct AssembledHistory {
    pub history: Vec<HistoricalExchange>,
    pub stats: HistoryWindowStats,
    pub current: CurrentTurnInput,
}

fn exchange_text_tokens(candidate: &HistoricalExchangeCandidate) -> usize {
    let dlcs_tokens: usize = candidate
        .configuration
        .active_dlcs
        .iter()
        .map(|dlc| estimate_text_tokens(dlc) + 2)
        .sum();

    BASE_EXCHANGE_FRAMING_TOKENS
        + estimate_text_tokens(&candidate.configuration.game_version)
        + dlcs_tokens
        + estimate_text_tokens(&candidate.player_text)
        + estimate_text_tokens(&candidate.assistant_reply)
        + candidate.attachments.len() * 16
}

fn current_turn_tokens(current: &CurrentTurnCandidate, config: &ConfigurationSnapshot) -> usize {
    let dlcs_tokens: usize = config
        .active_dlcs
        .iter()
        .map(|dlc| estimate_text_tokens(dlc) + 2)
        .sum();
    let images_tokens: usize = current
        .attachments
        .iter()
        .map(|img| estimate_image_tokens(img.width, img.height) + 16)
        .sum();

    BASE_CURRENT_FRAMING_TOKENS
        + estimate_text_tokens(&config.game_version)
        + dlcs_tokens
        + estimate_text_tokens(&current.text)
        + images_tokens
}

/// Select consecutive newest completed exchanges and up to 4 / 24 MiB of historical images
/// within the model token budget, returning them oldest-first for provider encoding.
pub fn assemble_history_window(
    budget: TokenBudget,
    current_config: &ConfigurationSnapshot,
    current_turn: CurrentTurnCandidate,
    prior_completed_newest_first: Vec<HistoricalExchangeCandidate>,
    total_prior_completed_count: usize,
    extra_omitted_historical_images: usize,
) -> Result<AssembledHistory, String> {
    let available = budget.available_for_current_and_history();
    let current_tokens = current_turn_tokens(&current_turn, current_config);

    if current_tokens > available {
        return Err(
            "A mensagem atual excede o orçamento de contexto do modelo selecionado. Reduza o texto ou remova capturas antes de enviar."
                .into(),
        );
    }

    let mut remaining_tokens = available - current_tokens;
    let mut selected_newest_first: Vec<HistoricalExchangeCandidate> = Vec::new();
    let mut omitted_from_dropped_exchanges = extra_omitted_historical_images;
    let mut stopped = false;

    for candidate in prior_completed_newest_first {
        if stopped {
            omitted_from_dropped_exchanges += candidate.attachments.len();
            continue;
        }

        let cost = exchange_text_tokens(&candidate);
        if cost <= remaining_tokens {
            remaining_tokens -= cost;
            selected_newest_first.push(candidate);
        } else {
            stopped = true;
            omitted_from_dropped_exchanges += candidate.attachments.len();
        }
    }

    let included_exchanges = selected_newest_first.len();
    let omitted_exchanges = total_prior_completed_count.saturating_sub(included_exchanges);

    let mut hist_images_used: usize = 0;
    let mut hist_bytes_used: u64 = 0;
    let mut omitted_in_selected: usize = 0;
    let mut finalized_newest_first: Vec<HistoricalExchange> =
        Vec::with_capacity(selected_newest_first.len());

    for candidate in selected_newest_first {
        let mut chosen_images = Vec::new();
        let mut turn_omitted = 0usize;

        for attachment in candidate.attachments {
            match attachment {
                HistoricalAttachmentCandidate::Unavailable => {
                    turn_omitted += 1;
                    omitted_in_selected += 1;
                }
                HistoricalAttachmentCandidate::Available(img) => {
                    let img_tokens = estimate_image_tokens(img.width, img.height);
                    let fits_count = hist_images_used < MAX_HISTORICAL_ATTACHMENTS;
                    let fits_bytes =
                        hist_bytes_used.saturating_add(img.bytes) <= MAX_HISTORICAL_TOTAL_BYTES;
                    let fits_tokens = img_tokens <= remaining_tokens;

                    if fits_count && fits_bytes && fits_tokens {
                        hist_images_used += 1;
                        hist_bytes_used = hist_bytes_used.saturating_add(img.bytes);
                        remaining_tokens -= img_tokens;
                        chosen_images.push(img);
                    } else {
                        turn_omitted += 1;
                        omitted_in_selected += 1;
                    }
                }
            }
        }

        finalized_newest_first.push(HistoricalExchange {
            message_id: candidate.message_id,
            created_at_ms: candidate.created_at_ms,
            configuration: candidate.configuration,
            player_text: candidate.player_text,
            assistant_reply: candidate.assistant_reply,
            attachments: chosen_images,
            omitted_images: turn_omitted,
        });
    }

    finalized_newest_first.reverse();

    Ok(AssembledHistory {
        history: finalized_newest_first,
        stats: HistoryWindowStats {
            included_exchanges,
            omitted_exchanges,
            included_historical_images: hist_images_used,
            omitted_historical_images: omitted_in_selected + omitted_from_dropped_exchanges,
        },
        current: CurrentTurnInput {
            message_id: current_turn.message_id,
            created_at_ms: current_turn.created_at_ms,
            text: current_turn.text,
            attachments: current_turn.attachments,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn config() -> ConfigurationSnapshot {
        ConfigurationSnapshot {
            id: "cfg-1".into(),
            game_version: "1.15.0".into(),
            active_dlcs: vec!["Sphere of Influence".into()],
            source: "player".into(),
            created_at_ms: 1,
        }
    }

    fn verified_image(id: &str, bytes: u64, width: u32, height: u32) -> VerifiedImageRef {
        VerifiedImageRef {
            id: id.into(),
            name: format!("{id}.png"),
            mime: "image/png".into(),
            bytes,
            width,
            height,
            created_at_ms: 10,
            path: PathBuf::from(format!("/tmp/{id}.png")),
        }
    }

    fn exchange(
        id: &str,
        text: &str,
        reply: &str,
        attachments: Vec<HistoricalAttachmentCandidate>,
    ) -> HistoricalExchangeCandidate {
        HistoricalExchangeCandidate {
            message_id: id.into(),
            created_at_ms: 100,
            configuration: config(),
            player_text: text.into(),
            assistant_reply: reply.into(),
            attachments,
        }
    }

    #[test]
    fn preserves_unicode_past_4000_chars_and_stops_at_exact_budget_boundary() {
        let long_unicode_reply = format!("{} detalhe final: preço do ferro 42£", "é".repeat(4200));
        let ex3 = exchange("m3", "P3", "R3", vec![]);
        let ex2 = exchange("m2", "P2", &long_unicode_reply, vec![]);
        let ex1 = exchange("m1", "P1", "R1", vec![]);

        let cfg = config();
        let current = CurrentTurnCandidate {
            message_id: "m4".into(),
            created_at_ms: 400,
            text: "Pergunta atual".into(),
            attachments: vec![],
        };
        let exact_for_two = current_turn_tokens(&current, &cfg)
            + exchange_text_tokens(&ex3)
            + exchange_text_tokens(&ex2);
        let budget = TokenBudget::custom(exact_for_two + 100, 30, 50, 20);

        let assembled =
            assemble_history_window(budget, &cfg, current, vec![ex3, ex2, ex1], 3, 0).unwrap();

        assert_eq!(assembled.stats.included_exchanges, 2);
        assert_eq!(assembled.stats.omitted_exchanges, 1);
        assert_eq!(assembled.history[0].message_id, "m2");
        assert_eq!(assembled.history[1].message_id, "m3");
        assert!(
            assembled.history[0]
                .assistant_reply
                .ends_with("preço do ferro 42£")
        );
    }

    #[test]
    fn oversized_previous_reply_sends_current_request_alone_with_omission_count() {
        let huge = exchange("m1", "P1", &"a".repeat(20_000), vec![]);
        let cfg = config();
        let current = CurrentTurnCandidate {
            message_id: "m2".into(),
            created_at_ms: 200,
            text: "Atual".into(),
            attachments: vec![],
        };
        let budget = TokenBudget::custom(600, 100, 100, 100);

        let assembled = assemble_history_window(budget, &cfg, current, vec![huge], 1, 0).unwrap();

        assert!(assembled.history.is_empty());
        assert_eq!(assembled.stats.omitted_exchanges, 1);
    }

    #[test]
    fn oversized_current_request_is_rejected_before_sending() {
        let cfg = config();
        let current = CurrentTurnCandidate {
            message_id: "m1".into(),
            created_at_ms: 100,
            text: "x".repeat(5_000),
            attachments: vec![],
        };
        let budget = TokenBudget::custom(500, 100, 100, 100);

        assert!(assemble_history_window(budget, &cfg, current, vec![], 0, 0).is_err());
    }

    #[test]
    fn historical_images_respect_count_bytes_order_and_skip_broken_files() {
        let cfg = config();
        let newest = exchange(
            "m2",
            "P2",
            "R2",
            vec![
                HistoricalAttachmentCandidate::Available(verified_image(
                    "img-2a",
                    10 * 1024 * 1024,
                    800,
                    600,
                )),
                HistoricalAttachmentCandidate::Unavailable,
                HistoricalAttachmentCandidate::Available(verified_image(
                    "img-2b",
                    10 * 1024 * 1024,
                    800,
                    600,
                )),
            ],
        );
        let older = exchange(
            "m1",
            "P1",
            "R1",
            vec![
                HistoricalAttachmentCandidate::Available(verified_image(
                    "img-1a",
                    6 * 1024 * 1024,
                    800,
                    600,
                )),
                HistoricalAttachmentCandidate::Available(verified_image(
                    "img-1b",
                    2 * 1024 * 1024,
                    800,
                    600,
                )),
            ],
        );
        let current = CurrentTurnCandidate {
            message_id: "m3".into(),
            created_at_ms: 300,
            text: "Qual o preço?".into(),
            attachments: vec![],
        };

        let assembled = assemble_history_window(
            TokenBudget::for_model("gpt-5"),
            &cfg,
            current,
            vec![newest, older],
            2,
            0,
        )
        .unwrap();

        assert_eq!(assembled.history.len(), 2);
        // Oldest first: m1 then m2
        assert_eq!(assembled.history[0].message_id, "m1");
        assert_eq!(assembled.history[1].message_id, "m2");
        // m2 selected img-2a (10 MiB) and img-2b (10 MiB) in original order, skipping Unavailable.
        assert_eq!(
            assembled.history[1]
                .attachments
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec!["img-2a", "img-2b"]
        );
        assert_eq!(assembled.history[1].omitted_images, 1);
        // m1: img-1a (6 MiB) would exceed 24 MiB, so omitted; img-1b (2 MiB) fits!
        assert_eq!(
            assembled.history[0]
                .attachments
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec!["img-1b"]
        );
        assert_eq!(assembled.history[0].omitted_images, 1);
        assert_eq!(assembled.stats.included_historical_images, 3);
        assert_eq!(assembled.stats.omitted_historical_images, 2);
    }

    #[test]
    fn historical_images_cap_at_four_across_turns() {
        let cfg = config();
        let make_img = |id: &str| {
            HistoricalAttachmentCandidate::Available(verified_image(id, 50_000, 512, 512))
        };
        let newest = exchange(
            "m2",
            "P2",
            "R2",
            vec![make_img("a"), make_img("b"), make_img("c")],
        );
        let older = exchange(
            "m1",
            "P1",
            "R1",
            vec![make_img("d"), make_img("e"), make_img("f")],
        );
        let current = CurrentTurnCandidate {
            message_id: "m3".into(),
            created_at_ms: 300,
            text: "Compare".into(),
            attachments: vec![verified_image("cur-1", 50_000, 512, 512)],
        };

        let assembled = assemble_history_window(
            TokenBudget::for_model("gpt-5"),
            &cfg,
            current,
            vec![newest, older],
            2,
            0,
        )
        .unwrap();

        assert_eq!(assembled.stats.included_historical_images, 4);
        assert_eq!(assembled.stats.omitted_historical_images, 2);
        assert_eq!(assembled.history[1].attachments.len(), 3);
        assert_eq!(assembled.history[0].attachments.len(), 1);
        assert_eq!(assembled.history[0].attachments[0].id, "d");
    }

    #[test]
    fn for_limits_clamps_context_and_output_conservatively() {
        let small = TokenBudget::for_limits(Some(16_000), Some(1_024));
        assert_eq!(small.total_tokens, 32_000);
        assert_eq!(small.reserved_output_tokens, 4_096);

        let large = TokenBudget::for_limits(Some(1_000_000), Some(64_000));
        assert_eq!(large.total_tokens, 128_000);
        assert_eq!(large.reserved_output_tokens, 12_000);

        let mid = TokenBudget::for_limits(Some(64_000), Some(8_000));
        assert_eq!(mid.total_tokens, 64_000);
        assert_eq!(mid.reserved_output_tokens, 8_000);
    }
}
