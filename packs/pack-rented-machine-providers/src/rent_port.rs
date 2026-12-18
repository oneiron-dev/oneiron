//! The port `gpu.rent` that this crate's packs fill. NAMES[gpu-jobs]: every name and form below is spelled again
//! from gpu-jobs' published names (its sixth issue): a pack's crate names no other pack's crate. Every form is
//! postcard, fields in the order written.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

pub mod nebius;

/// The port, its four operations and their forms.
pub const PORT: Name = Name::new("gpu.rent");
pub const QUOTE: Name = Name::new("gpu.rent.quote");
pub const UP: Name = Name::new("gpu.rent.up");
pub const DOWN: Name = Name::new("gpu.rent.down");
pub const LOOK_UP: Name = Name::new("gpu.rent.look_up");
pub const FORM_QUOTE_ASK: Name = Name::new("gpu.form.rent_quote_ask");
pub const FORM_TERMS: Name = Name::new("gpu.form.rent_terms");
pub const FORM_UP: Name = Name::new("gpu.form.rent_up");
pub const FORM_DOWN: Name = Name::new("gpu.form.rent_down");
pub const FORM_LOOK_UP: Name = Name::new("gpu.form.rent_look_up");
pub const FORM_STATE: Name = Name::new("gpu.form.rent_state");
/// The fifth operation, which the pack `gpu` fills ITSELF and a provider calls from its create's outcome entry
/// (gpu-jobs' eleventh issue).
pub const OFFERER: Name = Name::new("gpu");
pub const UP_TOLD: Name = Name::new("gpu.rent.up_told");
pub const FORM_UP_TOLD: Name = Name::new("gpu.form.up_told");
/// The sixth operation, which the pack `gpu` fills ITSELF and a provider calls from its sweep job (gpu-jobs'
/// thirteenth issue): the boxes the provider shows under the vault's label at one account.
pub const REPORT: Name = Name::new("gpu.rent.report");
pub const FORM_REPORT: Name = Name::new("gpu.form.rent_report");
pub const FORM_NOTHING: Name = Name::new("gpu.form.nothing");

/// `gpu.rent.report`'s request. `whole: false`: a page failed or was cut, so the report proves no absence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentReport {
    pub account: Id,
    pub whole: bool,
    pub boxes: Vec<ReportedBox>,
}

/// One box the sweep shows: the provider's name of it (what `RentDown.resource` takes), the port's `key_label` it
/// carries, exactly as written, and the provider's own word of its state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedBox {
    pub resource: String,
    pub key_label: String,
    pub status: String,
}

/// `gpu.rent.up_told`'s request: what the core told of the create of the box of `key`. `sent`: GCE took the create
/// (an operation it accepted); `sent: false` alone: proof that no box was or will be made; `not_confirmed`: nobody
/// can say (a delete may be owed); `word`: why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpTold {
    pub key: Id,
    pub sent: bool,
    pub word: String,
    /// NAMES[gpu-jobs] (the lead's ruling of 3 Dec 00:56, at the END, left out of the bytes when false).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_confirmed: bool,
}

impl UpTold {
    /// The bytes of the form, with or without `not_confirmed`.
    pub fn read(bytes: &[u8]) -> Option<UpTold> {
        let ((key, sent, word), not_confirmed) = with_tail::<(Id, bool, String), bool>(&with_some(bytes)?)?;
        Some(UpTold { key, sent, word, not_confirmed: not_confirmed.unwrap_or(false) })
    }
}

/// A last field written as a bare value (not as an `Option`) is read by [`with_tail`] as `Some` of it.
fn with_some(bytes: &[u8]) -> Option<Vec<u8>> {
    let (_, rest) = postcard::take_from_bytes::<(Id, bool, String)>(bytes).ok()?;
    let head = &bytes[..bytes.len() - rest.len()];
    Some(match rest {
        [] => head.to_vec(),
        [value] => [head, &[1, *value]].concat(),
        _ => return None,
    })
}

/// The word a provider answers with when it cannot end a box by itself at `ends_at`: gpu-jobs' word.
pub const BOX_HAS_NO_END: Name = Name::new("gpu.box_has_no_end");
/// The port's word (gpu-jobs' tenth issue): the filler's price list no longer gives the handed terms; no box is made.
pub const TERMS_CHANGED: Name = Name::new("gpu.rent_terms_changed");
/// NAMES[gpu-jobs] (fifteenth issue): a look-up's word for a box still held whose LAST delete sent failed; the offerer
/// sends one more `gpu.rent.down` in the pass that reads it.
pub const DELETE_FAILED: Name = Name::new("gpu.rent_delete_failed");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sharing {
    Exclusive,
    Shared,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceClaim {
    pub kind: Name,
    pub count: u32,
    pub memory_mib: u64,
    pub features: Vec<String>,
    pub sharing: Sharing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub version: String,
}

/// An order's typed request.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub threads: u32,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub devices: Vec<DeviceClaim>,
    pub tools: Vec<Tool>,
    pub whole_machine: bool,
}

/// `gpu.rent.quote`'s request. `class` or `region` empty: the provider picks, among those the vault rents, the
/// cheapest that meets `request`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentQuoteAsk {
    pub account: Id,
    pub request: Request,
    pub class: String,
    pub region: String,
}

/// `gpu.rent.quote`'s answer. `rate` is per second, in the unit of the payer's line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentTerms {
    pub class: String,
    pub region: String,
    pub rate: u64,
    pub startup_ms: u64,
    pub teardown_ms: u64,
    pub rounding_ms: u64,
    pub provider_ends_box: bool,
    pub quoted_at: Moment,
    /// NAMES[gpu-jobs] (the lead's ruling of 3 Dec, at the END, left out of the bytes when absent): the rate per
    /// second of the disk a stop keeps (CHOICE[GQ-4]): it bills at the provider until the vault lets it go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_disk_rate: Option<u64>,
}

/// Reads a form whose LAST field is an `Option` left out of the bytes when absent (postcard is positional): the head
/// is read as its tuple, then the rest, if any, as the `Option`.
fn with_tail<H: serde::de::DeserializeOwned, T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<(H, Option<T>)> {
    let (head, rest) = postcard::take_from_bytes::<H>(bytes).ok()?;
    let tail = if rest.is_empty() { None } else { postcard::from_bytes::<Option<T>>(rest).ok()? };
    Some((head, tail))
}

impl RentTerms {
    /// The bytes of the form, with or without `kept_disk_rate`.
    pub fn read(bytes: &[u8]) -> Option<RentTerms> {
        let ((class, region, rate, startup_ms, teardown_ms, rounding_ms, provider_ends_box, quoted_at), kept_disk_rate) = with_tail::<(String, String, u64, u64, u64, u64, bool, Moment), u64>(bytes)?;
        Some(RentTerms { class, region, rate, startup_ms, teardown_ms, rounding_ms, provider_ends_box, quoted_at, kept_disk_rate })
    }
}

/// `gpu.rent.up`'s request: one key makes at most one box.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentUp {
    pub key: Id,
    pub account: Id,
    pub class: String,
    pub region: String,
    pub ends_at: Moment,
    pub link: Vec<u8>,
    /// NAMES[gpu-jobs] (the lead's ruling of 3 Dec, at the END, left out of the bytes when absent): the terms the
    /// quote answered. Up rents by them; without them it refuses `rented.gce.terms_not_handed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms: Option<RentTerms>,
}

impl RentUp {
    /// The bytes of the form, with or without `terms` (and the terms with or without their own last field).
    pub fn read(bytes: &[u8]) -> Option<RentUp> {
        let (head, rest) = postcard::take_from_bytes::<(Id, Id, String, String, Moment, Vec<u8>)>(bytes).ok()?;
        let (key, account, class, region, ends_at, link) = head;
        let terms = match rest {
            [] => None,
            [0] => None,
            [1, terms @ ..] => Some(RentTerms::read(terms)?),
            _ => return None,
        };
        Some(RentUp { key, account, class, region, ends_at, link, terms })
    }
}

/// `gpu.rent.down`'s request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentDown {
    pub key: Id,
    pub account: Id,
    pub resource: Option<String>,
    /// NAMES[gpu-jobs] (eleventh issue, at the END, left out of the bytes when absent): the offerer's word that the
    /// core told the create's outcome: `Some(false)` not sent, `Some(true)` sent, absent not told yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_told: Option<bool>,
}

impl RentDown {
    pub fn read(bytes: &[u8]) -> Option<RentDown> {
        let ((key, account, resource), up_told) = with_tail::<(Id, Id, Option<String>), bool>(bytes)?;
        Some(RentDown { key, account, resource, up_told })
    }
}

/// `gpu.rent.look_up`'s request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentLookUp {
    pub key: Id,
    pub account: Id,
    /// As `RentDown.up_told`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_told: Option<bool>,
}

impl RentLookUp {
    pub fn read(bytes: &[u8]) -> Option<RentLookUp> {
        let ((key, account), up_told) = with_tail::<(Id, Id), bool>(bytes)?;
        Some(RentLookUp { key, account, up_told })
    }
}

/// What `up`, `down` and `look_up` answer. `NotThere` only where the provider gives it as proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RentState {
    NotThere,
    Asked,
    Up { resource: String, rate: u64, machine: Option<Id> },
    Gone { billed_ms: Option<u64> },
    Refused { word: Name },
    TakenAway,
    CannotTell,
}
