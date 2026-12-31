//! On-device send signals and short-lived records of completed local warm-ups.
//! The scorer never needs draft text. The cache keeps neither text nor generated tokens.

use core_pack_api::ContentHash;
use core_rows::store::BlobHash;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const TIER1_PRESEARCH_THRESHOLD: f32 = 0.45;
pub const TIER2_LOCAL_KV_PREFILL_THRESHOLD: f32 = 0.75;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DraftTelemetry {
    pub draft_chars: usize,
    pub word_count: usize,
    pub pause_ms: u64,
    pub pasted: bool,
    pub cursor_back_edits: u32,
    pub voice_partial: bool,
    pub ends_with_terminal_punct: bool,
    pub recent_cps: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeculativeTier {
    #[default]
    None,
    Tier1Presearch,
    Tier2LocalKvPrefill,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConfidenceScore {
    pub p_send: f32,
    pub tier: SpeculativeTier,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SendConfidenceGate;

impl SendConfidenceGate {
    /// A bounded linear heuristic, not a model call. Size alone never admits a draft.
    pub fn score(&self, telemetry: &DraftTelemetry) -> ConfidenceScore {
        let t = telemetry;
        let minimum = if t.voice_partial { 6 } else { 12 };
        if t.draft_chars < minimum || !t.recent_cps.is_finite() {
            return ConfidenceScore::default();
        }

        // A paste, an edit and a short pause are alternative signs of a break in
        // typing. Do not count the same break three times or penalize stale speed.
        let gap = if t.pasted || t.cursor_back_edits > 0 {
            1.0
        } else {
            t.pause_ms.min(350) as f32 / 350.0
        };
        let typing = (1.0 - gap) * t.recent_cps.clamp(0.0, 8.0) / 8.0;
        let score = 0.16
            + 0.14 * (t.draft_chars.min(48) as f32 / 48.0)
            + 0.08 * (t.word_count.min(8) as f32 / 8.0)
            + 0.30 * gap
            + 0.12 * (t.pause_ms.min(1200) as f32 / 1200.0)
            + if t.ends_with_terminal_punct {
                0.22
            } else {
                0.0
            }
            + if t.voice_partial { 0.32 } else { 0.0 }
            - 0.24 * typing;
        let p_send = score.clamp(0.0, 1.0);
        let tier = if p_send >= TIER2_LOCAL_KV_PREFILL_THRESHOLD {
            SpeculativeTier::Tier2LocalKvPrefill
        } else if p_send >= TIER1_PRESEARCH_THRESHOLD {
            SpeculativeTier::Tier1Presearch
        } else {
            SpeculativeTier::None
        };
        ConfidenceScore { p_send, tier }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefillTarget {
    LocalModel { model_hash: BlobHash },
    CloudApi { provider: String },
    RemoteEndpoint { host: String },
}

#[derive(Clone)]
pub struct PrefillRequest {
    pub target: PrefillTarget,
    /// Identifies the caller, room and thread together.
    pub scope_digest: [u8; 32],
    pub prompt: String,
    pub confidence: ConfidenceScore,
    pub read_only: bool,
    pub write_tools_present: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefillGuardrailError {
    CloudSpeculationDisallowed,
    WriteToolsDisallowed,
    BelowThreshold,
    PromptBounds,
}

/// Only a local model identity can cross the boundary to the pool.
pub fn validate_prefill_request(
    req: &PrefillRequest,
    max_prompt_bytes: usize,
) -> Result<BlobHash, PrefillGuardrailError> {
    let PrefillTarget::LocalModel { model_hash } = req.target else {
        return Err(PrefillGuardrailError::CloudSpeculationDisallowed);
    };
    if !req.read_only || req.write_tools_present {
        return Err(PrefillGuardrailError::WriteToolsDisallowed);
    }
    // A caller can construct a score without going through the scorer. The closed
    // interval also excludes NaN and both infinities.
    if !(TIER2_LOCAL_KV_PREFILL_THRESHOLD..=1.0).contains(&req.confidence.p_send)
        || req.confidence.tier != SpeculativeTier::Tier2LocalKvPrefill
    {
        return Err(PrefillGuardrailError::BelowThreshold);
    }
    if req.prompt.is_empty() || req.prompt.len() > max_prompt_bytes {
        return Err(PrefillGuardrailError::PromptBounds);
    }
    Ok(model_hash)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefillOutcome {
    Warmed { prompt_bytes: usize },
    DedupHit,
    SkippedWorkerCold,
    SkippedWorkerBusy,
    Rejected(PrefillGuardrailError),
}

// Caller/room/thread scope, resident model, exact prompt bytes.
type Key = ([u8; 32], BlobHash, ContentHash);

/// Least recently used first. A hit promotes the entry without extending its
/// lifetime: only a completed worker call can refresh the warm-up time.
pub struct KvPrefillCache {
    entries: VecDeque<(Key, Instant)>,
    capacity: usize,
    ttl: Duration,
}

impl Default for KvPrefillCache {
    fn default() -> Self {
        Self::new(16, Duration::from_secs(25))
    }
}

impl KvPrefillCache {
    pub fn new(capacity: usize, ttl: Duration) -> Self {
        Self {
            entries: VecDeque::new(),
            capacity,
            ttl,
        }
    }

    fn expire(&mut self, now: Instant) {
        self.entries
            .retain(|(_, at)| now.duration_since(*at) < self.ttl);
    }

    pub fn lookup(&mut self, key: Key, now: Instant) -> bool {
        self.expire(now);
        let Some(index) = self.entries.iter().position(|(k, _)| *k == key) else {
            return false;
        };
        let hit = self.entries.remove(index).expect("entry just found");
        self.entries.push_back(hit);
        true
    }

    pub fn insert(&mut self, key: Key, now: Instant) {
        if self.capacity == 0 {
            return;
        }
        self.expire(now);
        self.entries.retain(|(k, _)| *k != key);
        if self.entries.len() == self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back((key, now));
    }

    pub fn evict_model(&mut self, model_hash: BlobHash) {
        self.entries
            .retain(|((_, model, _), _)| *model != model_hash);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::hint::black_box;

    #[test]
    fn breaks_in_typing_admit_presearch_and_stronger_cues_admit_local_warming() {
        use SpeculativeTier::{None, Tier1Presearch, Tier2LocalKvPrefill};

        let typing = DraftTelemetry {
            draft_chars: 28,
            word_count: 5,
            recent_cps: 8.0,
            ..DraftTelemetry::default()
        };
        let finished = DraftTelemetry {
            draft_chars: 56,
            word_count: 10,
            pause_ms: 800,
            ends_with_terminal_punct: true,
            ..typing
        };
        let voice = DraftTelemetry {
            voice_partial: true,
            ..typing
        };
        for (draft, expected) in [
            (typing, None),
            (
                DraftTelemetry {
                    draft_chars: 11,
                    ..finished
                },
                None,
            ),
            (
                DraftTelemetry {
                    pause_ms: 400,
                    ..typing
                },
                Tier1Presearch,
            ),
            (
                DraftTelemetry {
                    pasted: true,
                    ..typing
                },
                Tier1Presearch,
            ),
            (
                DraftTelemetry {
                    cursor_back_edits: 1,
                    ..typing
                },
                Tier1Presearch,
            ),
            (finished, Tier2LocalKvPrefill),
            (
                DraftTelemetry {
                    pause_ms: 600,
                    ..voice
                },
                Tier2LocalKvPrefill,
            ),
            (
                DraftTelemetry {
                    draft_chars: 5,
                    pause_ms: 800,
                    ..voice
                },
                None,
            ),
            (
                DraftTelemetry {
                    draft_chars: 6,
                    pause_ms: 800,
                    ..voice
                },
                Tier2LocalKvPrefill,
            ),
        ] {
            assert_eq!(SendConfidenceGate.score(&draft).tier, expected, "{draft:?}");
        }
        for recent_cps in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let score = SendConfidenceGate.score(&DraftTelemetry {
                recent_cps,
                ..finished
            });
            assert!(score.p_send.is_finite());
            assert_eq!(score.tier, None);
        }
    }

    proptest! {
        #[test]
        fn every_score_is_deterministic_bounded_and_in_its_tier(
            draft_chars in prop_oneof![0..96usize, any::<usize>()],
            word_count in 0..16usize,
            pause_ms in prop_oneof![0..1400u64, any::<u64>()],
            pasted in any::<bool>(),
            cursor_back_edits in 0..2u32,
            voice_partial in any::<bool>(),
            ends_with_terminal_punct in any::<bool>(),
            bits in any::<u32>(),
        ) {
            let draft = DraftTelemetry {
                draft_chars, word_count, pause_ms, pasted, cursor_back_edits, voice_partial,
                ends_with_terminal_punct, recent_cps: f32::from_bits(bits),
            };
            let score = SendConfidenceGate.score(&draft);
            prop_assert_eq!(score, SendConfidenceGate.score(&draft));
            let range_ok = match score.tier {
                SpeculativeTier::None => (0.0..0.45).contains(&score.p_send),
                SpeculativeTier::Tier1Presearch => (0.45..0.75).contains(&score.p_send),
                SpeculativeTier::Tier2LocalKvPrefill => (0.75..=1.0).contains(&score.p_send),
            };
            prop_assert!(range_ok);
        }
    }

    #[test]
    fn one_thousand_local_scores_take_less_than_fifty_milliseconds() {
        let start = Instant::now();
        for pause_ms in 0..1000 {
            let draft = DraftTelemetry {
                draft_chars: 48,
                word_count: 8,
                pause_ms,
                recent_cps: 4.0,
                ..DraftTelemetry::default()
            };
            black_box(SendConfidenceGate.score(black_box(&draft)));
        }
        assert!(start.elapsed() < Duration::from_millis(50));
    }

    #[test]
    fn hits_promote_but_do_not_extend_the_warm_time() {
        let mut cache = KvPrefillCache::new(2, Duration::from_secs(5));
        let at = Instant::now();
        let later = at + Duration::from_secs(4);
        let scope = *proofs_host::models::id("thread").as_bytes();
        let a = (scope, BlobHash::of(b"a"), ContentHash::of(b"draft"));
        let b = (scope, BlobHash::of(b"b"), a.2);
        let edited = (scope, a.1, ContentHash::of(b"draft!"));
        cache.insert(a, at);
        assert!(!cache.lookup(b, at));
        cache.insert(b, later);
        assert!(cache.lookup(a, later));
        cache.insert(edited, later);
        assert!(!cache.lookup(b, later));
        assert!(cache.lookup(a, later));
        let expiry = at + Duration::from_secs(5);
        assert!(!cache.lookup(a, expiry));
        assert!(cache.lookup(edited, expiry));
    }
}
