//! The Settings of this pack as the values its code reads, from the Settings in force for one act. A value its
//! reader cannot take is refused with [`crate::words::SETTING_REFUSED`], and the text names the key that would let
//! the act through.

use crate::clauses::{Cadence, DEFAULT_MIN_WORDS, DEFAULT_PUNCTUATION};
use crate::declaration::defaults;
use crate::floor::{CUT_HOLD_MAX_MS, CUT_HOLD_MIN_MS, FloorHolds};
use crate::listen_words::ListenWords;
use crate::{keys, words};
use core_pack_api::SettingsInForce;
use core_pack_api::base::register::{Name, Refusal};

/// The Settings in force for the act.
pub struct InForce<'a>(pub &'a SettingsInForce);

impl InForce<'_> {
    /// A number of at least `least`; a key with no value in force reads its default.
    fn number(&self, key: &Name, default: i64, least: u64) -> Result<u64, Refusal> {
        let value = self.0.get(key).and_then(|v| v.as_int()).unwrap_or(default);
        u64::try_from(value)
            .ok()
            .filter(|n| *n >= least)
            .ok_or_else(|| Refusal::new(words::SETTING_REFUSED, format!("{key} is {value}; set it to {least} or more")))
    }

    /// `voice.clause.max_bytes`: at least one byte, so a text is always cut into pieces that say something.
    pub fn clause_max_bytes(&self) -> Result<usize, Refusal> {
        Ok(usize::try_from(self.number(&keys::CLAUSE_MAX_BYTES, defaults::CLAUSE_MAX_BYTES, 1)?).unwrap_or(usize::MAX))
    }

    /// `voice.clause.punctuation` and `voice.clause.min_words`: at least one word, so no character goes alone.
    pub fn cadence(&self) -> Result<Cadence, Refusal> {
        let punctuation = self.0.get(&keys::CLAUSE_PUNCTUATION).and_then(|v| v.as_text()).unwrap_or(DEFAULT_PUNCTUATION);
        let min_words = usize::try_from(self.number(&keys::CLAUSE_MIN_WORDS, DEFAULT_MIN_WORDS as i64, 1)?).unwrap_or(usize::MAX);
        Ok(Cadence::new(punctuation, min_words).expect("at least one word"))
    }

    /// `voice.utterance.max_seconds`: at least one second.
    pub fn utterance_max_seconds(&self) -> Result<u32, Refusal> {
        Ok(u32::try_from(self.number(&keys::UTTERANCE_MAX_SECONDS, defaults::UTTERANCE_MAX_SECONDS, 1)?).unwrap_or(u32::MAX))
    }

    /// `voice.cut.hold` and `voice.cut.sustained`; the hold is kept inside 100 to 150 ms as the old session kept it.
    pub fn floor_holds(&self) -> Result<FloorHolds, Refusal> {
        let hold = self.number(&keys::CUT_HOLD, defaults::CUT_HOLD_MS, 0)?;
        let sustained = self.number(&keys::CUT_SUSTAINED, defaults::CUT_SUSTAINED_MS, 0)?;
        FloorHolds::new(hold, sustained).map_err(|_| {
            Refusal::new(
                words::SETTING_REFUSED,
                format!("{} is {hold} ms; set it to a value from {CUT_HOLD_MIN_MS} to {CUT_HOLD_MAX_MS}", keys::CUT_HOLD),
            )
        })
    }

    /// `voice.listen.words`: the sounds of every language together, as the old list was one list at match time.
    pub fn listen_words(&self) -> Result<ListenWords, Refusal> {
        let Some(by_language) = self.0.get(&keys::LISTEN_WORDS).and_then(|v| v.as_map()) else {
            return Ok(ListenWords::shipped());
        };
        let sounds = by_language.values().filter_map(|v| v.as_list()).flatten().filter_map(|v| v.as_text());
        ListenWords::from_words(sounds)
            .map_err(|_| Refusal::new(words::SETTING_REFUSED, format!("{} holds more sounds than the list takes; shorten it", keys::LISTEN_WORDS)))
    }

    /// `voice.recall.deadline`, in milliseconds: at least one.
    pub fn recall_deadline_ms(&self) -> Result<u64, Refusal> {
        self.number(&keys::RECALL_DEADLINE, defaults::RECALL_DEADLINE_MS, 1)
    }

    /// The entry `final` of `voice.early_recall.rows`: the rows asked of recall at the end of the speech. An entry
    /// that is missing or no number reads today's value.
    pub fn recall_final_rows(&self) -> u32 {
        let rows = self.0.get(&keys::EARLY_RECALL_ROWS).and_then(|v| v.as_map()).and_then(|map| map.get("final")).and_then(|v| v.as_int());
        u32::try_from(rows.unwrap_or(defaults::FINAL_ROWS)).unwrap_or(defaults::FINAL_ROWS as u32)
    }

    /// `voice.transcripts.keep`: off, nothing of the call is kept. A value that does not read keeps none, as the
    /// old record did ("the choice did not read"); a Setting that cannot be read arrives here as the key's
    /// strictest value, which is off.
    pub fn transcripts_keep(&self) -> bool {
        self.0.get(&keys::TRANSCRIPTS_KEEP).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    /// `voice.transcripts.announce`: on, the start of a transcribed call that others hear tells
    /// them so. A value that does not read tells nothing, as `transcripts_keep` reads its key; a
    /// Setting that cannot be read arrives here as the key's strictest value, which is off.
    pub fn transcripts_announce(&self) -> bool {
        self.0.get(&keys::TRANSCRIPTS_ANNOUNCE).and_then(|v| v.as_bool()).unwrap_or(false)
    }
}
