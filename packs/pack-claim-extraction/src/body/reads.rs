//! The reads: `extract.screen` (the five-axis score of one text), `extract.phrase.read` (one temporal phrase), and
//! `extract.candidates` (candidates from rows of source content).

use super::{ExtractBody, done};
use crate::forms::{PhraseAsked, PhraseRead, ScreenAsked, Screened, Speaker};
use crate::screen_score::{
    NoveltyWindow, PrefilterConfig, PrefilterWeights, SpeakerRole, prefilter_turn,
    validate_prefilter_config,
};
use crate::temporal::{TemporalExpression, TemporalReference, TemporalRefusal};
use crate::{keys, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::{ActContext, Answer};
use std::collections::BTreeSet;

/// Per mille of a score in `[0, 1]`.
pub(crate) fn per_mille(x: f32) -> u16 {
    (x.clamp(0.0, 1.0) * 1000.0).round() as u16
}

impl Speaker {
    /// The old screen's role of this speaker.
    pub(super) const fn role(self) -> SpeakerRole {
        match self {
            Speaker::Person => SpeakerRole::User,
            Speaker::Agent => SpeakerRole::Assistant,
            Speaker::Counterparty => SpeakerRole::Counterparty,
            Speaker::System => SpeakerRole::System,
            Speaker::Tool => SpeakerRole::Tool,
            Speaker::Injected => SpeakerRole::Injected,
            Speaker::Unknown => SpeakerRole::Unknown,
        }
    }
}

impl ExtractBody {
    /// The screen's weights from `extract.screen.w` (per mille by axis). A map that does not give five valid
    /// weights reads as the default (the key's strictest is its default).
    pub(super) fn screen_config(&self, cx: &ActContext) -> PrefilterConfig {
        let axis = |map: &std::collections::BTreeMap<String, Value>, name: &str| {
            map.get(name)
                .and_then(Value::as_int)
                .map(|w| w as f32 / 1000.0)
        };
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
        let config = PrefilterConfig {
            threshold: 0.0,
            weights: weights.unwrap_or_default(),
        };
        if validate_prefilter_config(&config).is_ok() {
            config
        } else {
            PrefilterConfig::default()
        }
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
    ) -> (u16, Screened) {
        let verdict = prefilter_turn(
            &self.screen_config(cx),
            text,
            speaker.role(),
            known,
            &NoveltyWindow::new(),
        );
        let score = per_mille(verdict.score);
        let floor = self.floor(cx);
        let features = verdict
            .features
            .iter()
            .map(|(name, v)| (name.to_string(), per_mille(*v)))
            .collect();
        (
            score,
            Screened {
                score,
                features,
                clears_floor: score >= floor,
                estimated_tokens: verdict.estimated_tokens,
            },
        )
    }

    pub(super) fn screen(&self, cx: &ActContext, asked: ScreenAsked) -> Result<Answer, Refusal> {
        let known: BTreeSet<String> = asked.known.into_iter().collect();
        Ok(done(&self.score(cx, &asked.text, asked.speaker, &known).1))
    }

    pub(super) fn phrase_read(
        &self,
        cx: &ActContext,
        asked: PhraseAsked,
    ) -> Result<Answer, Refusal> {
        let reference = TemporalReference {
            now: asked.now.unwrap_or(cx.at.0 / 1000),
            utc_offset_secs: asked.utc_offset_secs,
            week_start: asked.week_start,
        };
        let read = match TemporalExpression::parse(&asked.phrase).and_then(|e| e.resolve(reference))
        {
            Ok(range) => PhraseRead::Range {
                start: range.start,
                end: range.end,
            },
            Err(TemporalRefusal::Empty) => PhraseRead::Empty,
            Err(TemporalRefusal::Unsupported { expression }) => {
                PhraseRead::Unsupported { expression }
            }
            Err(TemporalRefusal::PhraseTooLong | TemporalRefusal::TextTooLong) => {
                return Err(Refusal::new(
                    words::OVER_CEILING,
                    "a temporal phrase is at most 256 bytes",
                ));
            }
            Err(
                r @ (TemporalRefusal::ReferenceOutOfRange
                | TemporalRefusal::ZoneOutOfRange
                | TemporalRefusal::WeekStartOutOfRange),
            ) => {
                return Err(Refusal::new(
                    words::REFERENCE_OUT_OF_RANGE,
                    format!("the reference is out of range: {r:?}"),
                ));
            }
        };
        Ok(done(&read))
    }
}
