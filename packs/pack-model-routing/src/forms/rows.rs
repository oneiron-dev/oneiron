//! The rows of the pack's tables: the catalogue (also the inputs of the `put` verbs), a rest and a filler's report.

use super::{CallKind, Locality, LoginHandle, ModelHere};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
pub use forms_model_call::{
    CooldownWhy, HealReport, Model, ModelAbility, Offer, PaidBy, Prices, Scored,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How long a provider keeps a prompt cache warm (the old vendor list of `models/ladder/cache_warmth.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheWindows {
    /// Seconds a cached prefix stays warm after a call; 0: the provider keeps none.
    pub warm_secs: u64,
    /// Seconds of the longer window a caller can ask for; 0: none.
    pub long_warm_secs: u64,
    /// The most cache blocks one request may mark; 0: none.
    pub blocks: u32,
}

/// A row of `model.provider`, keyed by `name` and the place that wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    pub name: String,
    /// The pack that fills `model.slot` for this provider.
    pub filler: Name,
    pub locality: Locality,
    pub host: Option<String>,
    pub base_path: String,
    pub login: Option<LoginHandle>,
    /// The codec of each kind of call it serves.
    pub codecs: BTreeMap<CallKind, String>,
    /// The limits it states: requests a minute, 0 for none stated.
    pub requests_a_minute: u64,
    pub cache: CacheWindows,
    /// Prepaid: when its credit is spent, every offer of it rests until an Owner clears it.
    pub prepaid: bool,
    /// Its codecs carry a caller's `max_output_tokens` to the model: only then does that figure bound the quote.
    pub sends_output_cap: bool,
    /// Its own ceiling of output tokens, 0 for none stated: sent also when the caller asked none (old
    /// `models/output_cap.rs`), beside the model's `max_output_tokens`.
    pub max_output_tokens: u64,
}

/// A row of `model.offer` as it is stored and as `model.offer.put` takes it: the six fields of its [`Offer`], then
/// its mark. A row that is not marked has the bytes of its `Offer`, stored and in a put, so a caller that writes an
/// `Offer` puts a row with no mark.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferRow {
    pub name: String,
    pub model: String,
    pub provider: String,
    pub wire_model: String,
    pub kinds: Vec<CallKind>,
    pub paid: PaidBy,
    /// An agent outside this engine answers at this offer (a seat at an endpoint). Every walk passes it over with
    /// [`super::Unable::OutsideAgent`]; only an attempt that names it is served by it. Left out of the bytes when not
    /// set, so a row and a put written before the field read as not marked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside_agent: bool,
}

impl OfferRow {
    /// The offer of this row, without its mark.
    pub fn offer(self) -> Offer {
        Offer {
            name: self.name,
            model: self.model,
            provider: self.provider,
            wire_model: self.wire_model,
            kinds: self.kinds,
            paid: self.paid,
        }
    }
}

/// A row of `model.season`, keyed by `name` and the place that wrote it: for each role an ordered list of offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Season {
    pub name: String,
    pub roles: BTreeMap<String, Vec<String>>,
    /// The season it replaced: the way back is this name as the value of the key `model.season`.
    pub replaced: Option<String>,
}

/// The input of a `remove` and of `model.cooldown.clear`: a row by its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub name: String,
}

/// The output of a `put`, a `remove`, `model.cooldown.clear` and the two jobs' verbs: counts, never words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowsChanged {
    pub put: u32,
    pub removed: u32,
}

/// A row of `model.heal`, keyed by the model's id and the place, and the output of `model.heal.report` and
/// `model.heal.count`: the replies healed, the repairs they took in all, the moment of the last report. A model
/// with no report at the place reads as zero and no moment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealCount {
    pub model: String,
    pub replies: u64,
    pub repairs: u64,
    pub last_at: Option<Moment>,
}

/// A row of `model.cooldown`, keyed by its offer and the place of the act that wrote it. One writer a row; a reader
/// takes the longest. (The key gains the machine when a body is told which machine it runs on: request MR-1.)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cooldown {
    pub offer: String,
    pub until: Moment,
    pub why: CooldownWhy,
    /// The refusals or failures in a row that the next rest's length counts.
    pub strikes: u32,
    /// After a health rest: the answers since it ended, and when the first came. Stable again after
    /// `model.health.stable_answers` of them over `model.health.stable_secs`.
    pub answers: u32,
    pub first_answer_at: Option<Moment>,
    /// The moment the one probe after a health rest went out; none when none is out.
    pub probe_since: Option<Moment>,
}

/// A row of `model.here`, keyed by its filler and the place of the report: what that filler serves on the machine
/// the report ran on; a reader takes the latest. (The key gains the machine when a body is told which machine it
/// runs on: request MR-1.)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Here {
    pub filler: Name,
    pub models: Vec<ModelHere>,
    pub seen_at: Moment,
    /// As [`super::SlotDescribed::serve_keeps_no_answer`], at this report.
    pub serve_keeps_no_answer: bool,
}
