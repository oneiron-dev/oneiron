//! The rows of the pack's tables: the catalogue (also the inputs of the `put` verbs), a rest and a filler's report.

use super::{CallKind, Locality, LoginHandle, ModelHere};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, level};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How an offer is paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PaidBy {
    /// Money leaves with each call: only `model.attempt.paid` may try it.
    Use,
    /// A plan with usage windows: a spent window is a cooldown and leads to no charge.
    Plan,
    Free,
}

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

/// A provider, keyed by `name` and the place that wrote it: the fields other packs write in full. A row of
/// `model.provider` is a [`ProviderRow`], whose bytes are these when its level is the rule's.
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

/// A row of `model.provider` as it is stored and as `model.provider.put` takes it: the fields of its [`Provider`],
/// then the default leave level of its route. A row with no level set has the bytes of its `Provider`, stored and in
/// a put: a caller that writes a `Provider` (and every row written before 0.3.0) puts a row whose level is the rule's
/// ([`ProviderRow::leave_level_by_rule`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderRow {
    pub name: String,
    pub filler: Name,
    pub locality: Locality,
    pub host: Option<String>,
    pub base_path: String,
    pub login: Option<LoginHandle>,
    pub codecs: BTreeMap<CallKind, String>,
    pub requests_a_minute: u64,
    pub cache: CacheWindows,
    pub prepaid: bool,
    pub sends_output_cap: bool,
    pub max_output_tokens: u64,
    /// The level up to which a row may leave by this row's route, a band of `core_rows::scope::level` (PUBLIC to
    /// RESTRICTED; SEALED never), as the Owner set it. It is the DEFAULT of the core's Setting `leave.route.level`
    /// for this route: the core judges what leaves, this row judges nothing. None: the rule's level. A level above
    /// the rule's widens what leaves and is the Owner's (`model.provider.put`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_leave_level: Option<u8>,
}

/// The first segments of every route name: `model.route.<provider's name>`.
pub const ROUTE_NAME_PREFIX: &str = "model.route.";

impl ProviderRow {
    /// The row of this provider with the rule's level.
    pub fn of(provider: Provider) -> ProviderRow {
        let Provider { name, filler, locality, host, base_path, login, codecs, requests_a_minute, cache, prepaid, sends_output_cap, max_output_tokens } = provider;
        ProviderRow { name, filler, locality, host, base_path, login, codecs, requests_a_minute, cache, prepaid, sends_output_cap, max_output_tokens, default_leave_level: None }
    }

    /// The provider of this row, without its level.
    pub fn provider(self) -> Provider {
        let ProviderRow { name, filler, locality, host, base_path, login, codecs, requests_a_minute, cache, prepaid, sends_output_cap, max_output_tokens, .. } = self;
        Provider { name, filler, locality, host, base_path, login, codecs, requests_a_minute, cache, prepaid, sends_output_cap, max_output_tokens }
    }

    /// The name of the route a request of this provider leaves by: `model.route.<name>`, one per provider row (the
    /// row is keyed by its name). None when the row's name forms no name (a put refuses such a row).
    pub fn route_name(&self) -> Option<Name> {
        Name::parse(&format!("{ROUTE_NAME_PREFIX}{}", self.name)).ok()
    }

    /// The rule's level: a row WITH a host (a third party's or an own server: no host is attested by the Gate) PRIVATE;
    /// a row with NO host (a model on this machine) RESTRICTED. Never SEALED.
    pub fn leave_level_by_rule(&self) -> u8 {
        if self.host.is_some() { level::PRIVATE } else { level::RESTRICTED }
    }

    /// The default leave level of this row's route: the Owner's, else the rule's. A stored level that is no band
    /// (a put refuses one) falls to the staying side, PUBLIC.
    pub fn default_leave_level_or_rule(&self) -> u8 {
        match self.default_leave_level {
            Some(set) if set <= level::RESTRICTED => set,
            Some(_) => level::PUBLIC,
            None => self.leave_level_by_rule(),
        }
    }
}

/// The price of each unit of a model, in [`crate::UNIT_MICRO_USD`] for a million tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prices {
    pub input: u64,
    pub output: u64,
    /// Cached tokens at their own price.
    pub cache_read: u64,
    pub cache_write: u64,
    /// For one image made, one second of audio in and one second of audio out.
    pub image: u64,
    pub audio_in_second: u64,
    pub audio_out_second: u64,
}

/// One score of a model, with where it comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scored {
    pub name: String,
    /// The score in thousandths.
    pub milli: i64,
    pub source: String,
    /// The day it was measured, `YYYY-MM-DD`.
    pub date: String,
}

/// A row of `model.model`, keyed by `id` and the place that wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    /// `family/name` or `family/name@revision`.
    pub id: String,
    pub kinds: Vec<CallKind>,
    /// It reads images, and it reads audio.
    pub takes_images: bool,
    pub takes_audio: bool,
    pub context_tokens: u64,
    pub max_output_tokens: u64,
    pub prices: Prices,
    /// Its description in four ranks, the shortest first: routing is by description.
    pub descriptions: [String; 4],
    pub scores: Vec<Scored>,
    /// The moment it retires; none when no day is known.
    pub retires_at: Option<Moment>,
    /// What it can do beside the kinds of call: a filler is handed them as [`ModelLimits`].
    pub abilities: Vec<ModelAbility>,
}

/// One thing a model can do, as its row says (the old capabilities of a catalogue entry).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ModelAbility {
    Streaming,
    ToolCalling,
    ToolResults,
    JsonResponse,
    Reasoning,
    /// It continues a trailing assistant message as its own answer (old `LlmCapability::AssistantPrefill`).
    Prefill,
    /// It reads an assistant message's reasoning back as a field of its own, apart from the content (old
    /// `LlmCapability::ReasoningContentHistory`): how history is sent, never a request to reason.
    ReasoningHistory,
}

/// An offer, keyed by `name` and the place that wrote it: the six fields other packs write in full. A row of
/// `model.offer` is an [`OfferRow`], whose bytes are these when the offer is not marked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub name: String,
    /// The id of its `model.model` row.
    pub model: String,
    /// The name of its `model.provider` row.
    pub provider: String,
    /// The provider's own name for the model.
    pub wire_model: String,
    pub kinds: Vec<CallKind>,
    pub paid: PaidBy,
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
        Offer { name: self.name, model: self.model, provider: self.provider, wire_model: self.wire_model, kinds: self.kinds, paid: self.paid }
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

/// The input of `model.heal.report`: one reply of a model that a caller's loop healed. Counts alone: the report
/// has no field for a word of the reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealReport {
    /// The id of a `model.model` row in force for the caller.
    pub model: String,
    /// How many repairs this one reply took: at least 1.
    pub repairs: u32,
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

/// Why an offer rests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CooldownWhy {
    /// A rate window: until the reset the provider named, or by the strikes when it named none.
    RateWindow,
    /// A plan's usage window is spent: until its reset.
    SpentWindow,
    /// Prepaid credit is spent: until an Owner clears it.
    SpentCredit,
    /// It failed and rests before one probe.
    Unhealthy,
    /// An Owner put the offer back at `until`: no rest, and every rest of the offer written at this row's place or
    /// inside it up to that moment counts no more. A row of its own key beside the place's rest row: it is put,
    /// never deleted, so it travels.
    Cleared,
    /// The offer was stable again at `until` after a health rest: every health rest of the offer written at this
    /// row's place, above it or inside it up to that moment counts no more. A row of its own key, put and never
    /// deleted: another machine reads the same recovery from the same rows.
    Recovered,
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
