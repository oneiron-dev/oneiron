//! The rows of the pack's tables: the catalogue (also the inputs of the `put` verbs), a rest and a filler's report.

use super::{CallKind, Locality, LoginHandle, ModelHere};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
pub use forms_model_call::{
    CooldownWhy, HealReport, Model, ModelAbility, Offer, PaidBy, Prices, Scored,
};
use serde::de::value::MapAccessDeserializer;
use serde::de::{Error as _, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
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
/// its mark, its two prefixes and its two sets of body fields. A row that states none of these has the bytes of its
/// `Offer`, stored and in a put, so a caller that writes an `Offer` puts a row that states none.
///
/// Postcard reads by place, so there the row has exactly one of four lengths: its `Offer`; its `Offer` and the mark;
/// its `Offer`, the mark and BOTH prefixes; all eleven fields, BOTH sets among them. It is read to the end of its
/// bytes, so nothing can stand after it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct OfferRow {
    pub name: String,
    pub model: String,
    pub provider: String,
    pub wire_model: String,
    pub kinds: Vec<CallKind>,
    pub paid: PaidBy,
    /// An agent outside this engine answers at this offer (a seat at an endpoint). Every walk passes it over with
    /// [`super::Unable::OutsideAgent`]; only an attempt that names it is served by it. Left out of the bytes when
    /// neither it nor a field behind it is set, so a row and a put written before the field read as not marked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside_agent: bool,
    /// What the vault's embedder at home puts before the words of a question, for a model that was trained to tell a
    /// question from a document by such words (`query: `, `passage: `) on a wire with no word of its own for it
    /// (`openai.embed`, `infinity.embed`). Empty, the default: the words go as they are. Both prefixes are part of the
    /// space of the vectors. A call of `model.embed` says neither question nor document and goes without them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub question_prefix: String,
    /// The same before a row's text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub document_prefix: String,
    /// What the body of a question's request holds beside the wire's own fields, on the same wires, for a model that
    /// marks a question by a token of its own: a tokenizer splits that token where a text spells it, so the server
    /// reads the role from a field (`input_type`, `task`). Each value is JSON text, as in the `params` of a
    /// [`super::SlotRequest`]: the text `query` is `"query"`, with its quotes. Empty, the default: none. An offer may
    /// state prefixes and fields at once. Both sets are part of the space of the vectors, and a call of `model.embed`
    /// goes without them as it goes without the prefixes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub question_fields: BTreeMap<String, String>,
    /// The same in a request for the texts of rows.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub document_fields: BTreeMap<String, String>,
}

impl OfferRow {
    /// The offer of this row: its first six fields.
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

    /// The row whose Postcard bytes these are, whole: one of its four lengths and no byte more.
    fn by_place(bytes: &[u8]) -> Option<OfferRow> {
        let (offer, after) = postcard::take_from_bytes::<Offer>(bytes).ok()?;
        let ((outside_agent, question_prefix, document_prefix), rest) = match after {
            [] => (Default::default(), after),
            [_] => {
                let (mark, rest) = postcard::take_from_bytes(after).ok()?;
                ((mark, String::new(), String::new()), rest)
            }
            _ => postcard::take_from_bytes(after).ok()?,
        };
        let ((question_fields, document_fields), rest) = match rest {
            [] => (Default::default(), rest),
            _ => postcard::take_from_bytes(rest).ok()?,
        };
        rest.is_empty().then_some(OfferRow {
            name: offer.name,
            model: offer.model,
            provider: offer.provider,
            wire_model: offer.wire_model,
            kinds: offer.kinds,
            paid: offer.paid,
            outside_agent,
            question_prefix,
            document_prefix,
            question_fields,
            document_fields,
        })
    }
}

impl Serialize for OfferRow {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let prefixed = !(self.question_prefix.is_empty() && self.document_prefix.is_empty());
        let fielded = !(self.question_fields.is_empty() && self.document_fields.is_empty());
        if to.is_human_readable() || !(prefixed || fielded) {
            return Self::serialize(self, to);
        }
        // A reader by place finds a prefix only behind the mark and beside the other one, and a set of body fields only
        // behind both prefixes and beside the other set. A binary writer does not say whether it writes by place or by
        // name: both write every field up to the last pair with one set.
        let OfferRow {
            name,
            model,
            provider,
            wire_model,
            kinds,
            paid,
            outside_agent,
            question_prefix,
            document_prefix,
            question_fields,
            document_fields,
        } = self;
        let mut row = to.serialize_struct("OfferRow", if fielded { 11 } else { 9 })?;
        row.serialize_field("name", name)?;
        row.serialize_field("model", model)?;
        row.serialize_field("provider", provider)?;
        row.serialize_field("wire_model", wire_model)?;
        row.serialize_field("kinds", kinds)?;
        row.serialize_field("paid", paid)?;
        row.serialize_field("outside_agent", outside_agent)?;
        row.serialize_field("question_prefix", question_prefix)?;
        row.serialize_field("document_prefix", document_prefix)?;
        if fielded {
            row.serialize_field("question_fields", question_fields)?;
            row.serialize_field("document_fields", document_fields)?;
        }
        row.end()
    }
}

impl<'de> Deserialize<'de> for OfferRow {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<OfferRow, D::Error> {
        if from.is_human_readable() {
            return Self::deserialize(from);
        }
        // The stored form names its fields and hands a map, whatever is asked for. Postcard hands as many elements as
        // it is asked for: every byte that is left, since the length is what says which fields are there.
        from.deserialize_tuple(usize::MAX, BinaryRow)
    }
}

struct BinaryRow;

impl<'de> Visitor<'de> for BinaryRow {
    type Value = OfferRow;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a row of model.offer")
    }

    fn visit_map<A: MapAccess<'de>>(self, fields: A) -> Result<OfferRow, A::Error> {
        OfferRow::deserialize(MapAccessDeserializer::new(fields))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut left: A) -> Result<OfferRow, A::Error> {
        let mut bytes = Vec::new();
        // Any byte is a `u8`: the one fault of this read is the end of the bytes.
        while let Ok(Some(byte)) = left.next_element::<u8>() {
            bytes.push(byte);
        }
        OfferRow::by_place(&bytes)
            .ok_or_else(|| A::Error::custom("no offer's row in one of its four lengths"))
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
