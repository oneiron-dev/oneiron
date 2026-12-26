//! The reads: `extract.screen` (the five-axis score of one text), `extract.phrase.read` (one temporal phrase), and
//! `extract.candidates` (candidates from rows of source content).

use super::{ExtractBody, done};
use crate::forms::{PhraseAsked, PhraseRead, ScreenAsked, Screened, Speaker};
use crate::screen_score::{NoveltyWindow, PrefilterConfig, PrefilterWeights, SpeakerRole, prefilter_turn, validate_prefilter_config};
use crate::{keys, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::temporal::{
    TEMPORAL_MAX_PHRASES, TemporalExpression, TemporalReference, TemporalRefusal,
};
use core_pack_api::{ActContext, Answer};
use std::collections::BTreeSet;

/// The weights `extract.screen.w` holds by default, also in force when the Setting's map does not read
/// (CHOICE[CE2-NOVELTY]: novelty 0), never the old scorer's own.
pub(crate) fn default_weights() -> PrefilterWeights {
    let w = |name: &str| crate::declaration::SCREEN_WEIGHTS_DEFAULT.iter().find(|(axis, _)| *axis == name).map_or(0.0, |(_, w)| *w as f32 / 1000.0);
    PrefilterWeights { len: w("len"), ttr: w("ttr"), entity_density: w("entity_density"), novelty: w("novelty"), role: w("role") }
}

/// Per mille of a score in `[0, 1]`.
pub(crate) fn per_mille(x: f32) -> u16 {
    (x.clamp(0.0, 1.0) * 1000.0).round() as u16
}

/// The old screen's role of this speaker.
pub(super) const fn role_of(speaker: Speaker) -> SpeakerRole {
    match speaker {
        Speaker::Person => SpeakerRole::User,
        Speaker::Agent => SpeakerRole::Assistant,
        Speaker::Counterparty => SpeakerRole::Counterparty,
        Speaker::System => SpeakerRole::System,
        Speaker::Tool => SpeakerRole::Tool,
        Speaker::Injected => SpeakerRole::Injected,
        Speaker::Unknown => SpeakerRole::Unknown,
    }
}

/// The screen's reading of one text: either a scored five-axis reading or an unscored pass when
/// scratch limits prevented screening. Keeping them distinct prevents comparing an unscored pass
/// against the floor as score `0`.
pub(super) enum ScreenReading {
    Scored {
        score: u16,
        features: Vec<(String, u16)>,
        clears_floor: bool,
        estimated_tokens: u64,
    },
    Unscored {
        estimated_tokens: u64,
    },
}

impl ScreenReading {
    pub(super) const fn is_unscored(&self) -> bool {
        matches!(self, Self::Unscored { .. })
    }

    pub(super) fn into_screened(self) -> Screened {
        match self {
            Self::Scored { score, features, clears_floor, estimated_tokens } => {
                Screened { score, features, clears_floor, estimated_tokens }
            }
            Self::Unscored { estimated_tokens } => {
                Screened { score: 0, features: Vec::new(), clears_floor: true, estimated_tokens }
            }
        }
    }
}

impl ExtractBody {
    /// The screen's weights from `extract.screen.w` (per mille by axis). A map that does not give five valid
    /// weights reads as the default (the key's strictest is its default).
    pub(super) fn screen_config(&self, cx: &ActContext) -> PrefilterConfig {
        let axis = |map: &std::collections::BTreeMap<String, Value>, name: &str| map.get(name).and_then(Value::as_int).map(|w| w as f32 / 1000.0);
        let weights = match self.setting(cx, &keys::SCREEN_WEIGHTS) {
            Value::Map(map) => (|| {
                Some(PrefilterWeights {
                    len: axis(&map, "len")?,
                    ttr: axis(&map, "ttr")?,
                    entity_density: axis(&map, "entity_density")?,
                    novelty: axis(&map, "novelty")?,
                    role: axis(&map, "role")?,
                })
            })(),
            _ => None,
        };
        let config = PrefilterConfig { threshold: 0.0, weights: weights.unwrap_or_else(default_weights) };
        if validate_prefilter_config(&config).is_ok() { config } else { PrefilterConfig { threshold: 0.0, weights: default_weights() } }
    }

    /// The floor in force, per mille, 0 to 1000.
    pub(super) fn floor(&self, cx: &ActContext) -> u16 {
        self.setting_int(cx, &keys::SCREEN_FLOOR).clamp(0, 1000) as u16
    }

    /// One text's score. The novelty axis reads a window of the turns before it; a text scored alone has none.
    pub(super) fn score(
        &self,
        cx: &ActContext,
        text: &str,
        speaker: Speaker,
        known: &BTreeSet<String>,
    ) -> ScreenReading {
        let (config, window) = (self.screen_config(cx), NoveltyWindow::new());
        let verdict = prefilter_turn(&config, text, role_of(speaker), known, &window);
        if verdict.is_unscored_pass() {
            return ScreenReading::Unscored { estimated_tokens: verdict.estimated_tokens };
        }
        let score = per_mille(verdict.score);
        let floor = self.floor(cx);
        let features = verdict
            .features
            .iter()
            .map(|(name, v)| (name.to_string(), per_mille(*v)))
            .collect();
        ScreenReading::Scored {
            score,
            features,
            clears_floor: score >= floor,
            estimated_tokens: verdict.estimated_tokens,
        }
    }

    pub(super) fn screen(&self, cx: &ActContext, asked: ScreenAsked) -> Result<Answer, Refusal> {
        let known: BTreeSet<String> = asked.known.into_iter().collect();
        Ok(done(&self.score(cx, &asked.text, asked.speaker, &known).into_screened()))
    }

    pub(super) fn phrase_read(&self, cx: &ActContext, asked: PhraseAsked) -> Result<Answer, Refusal> {
        let reference = TemporalReference { now: asked.now.unwrap_or(cx.at.0 / 1000), utc_offset_secs: asked.utc_offset_secs, week_start: asked.week_start };
        let read = match TemporalExpression::parse(&asked.phrase).and_then(|e| e.resolve(reference)) {
            Ok(range) => PhraseRead::Range { start: range.start, end: range.end },
            Err(refusal) => phrase_refused(refusal)?,
        };
        Ok(done(&read))
    }
}

/// What `extract.phrase.read` says of each refusal of the reader: an answer where the text is no phrase it resolves,
/// else a refusal by the pack's own word. Every refusal stands here by name, so a new one does not compile until it
/// has its answer. No phrase handed to the verb is a weekday past Sunday or too many phrases: the first comes of an
/// expression built by hand, the second of a whole text read at once (the sieve reads its text in steps).
pub(crate) fn phrase_refused(refusal: TemporalRefusal) -> Result<PhraseRead, Refusal> {
    match refusal {
        TemporalRefusal::Empty => Ok(PhraseRead::Empty),
        TemporalRefusal::Unsupported { expression } => Ok(PhraseRead::Unsupported { expression }),
        TemporalRefusal::PhraseTooLong | TemporalRefusal::TextTooLong => Err(Refusal::new(
            words::OVER_CEILING,
            "a temporal phrase is at most 256 bytes",
        )),
        TemporalRefusal::TooManyPhrases => Err(Refusal::new(
            words::OVER_CEILING,
            format!("a text read at once holds at most {TEMPORAL_MAX_PHRASES} temporal phrases"),
        )),
        TemporalRefusal::BeforeEpoch => Err(Refusal::new(
            words::REFERENCE_OUT_OF_RANGE,
            "the phrase names a time wholly before 1970, which a range of Unix seconds cannot hold",
        )),
        TemporalRefusal::ReferenceOutOfRange
        | TemporalRefusal::ZoneOutOfRange
        | TemporalRefusal::WeekStartOutOfRange => Err(Refusal::new(
            words::REFERENCE_OUT_OF_RANGE,
            format!("the reference is out of range: {refusal:?}"),
        )),
    }
}
