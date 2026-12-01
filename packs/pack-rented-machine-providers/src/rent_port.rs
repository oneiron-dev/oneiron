//! The port `gpu.rent` that this crate's packs fill. NAMES[gpu-jobs]: every name and form below is spelled again
//! from gpu-jobs' published names (its sixth issue): a pack's crate names no other pack's crate. Every form is
//! postcard, fields in the order written.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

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

/// The word a provider answers with when it cannot end a box by itself at `ends_at`: gpu-jobs' word.
pub const BOX_HAS_NO_END: Name = Name::new("gpu.box_has_no_end");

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
}

/// `gpu.rent.down`'s request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentDown {
    pub key: Id,
    pub account: Id,
    pub resource: Option<String>,
}

/// `gpu.rent.look_up`'s request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentLookUp {
    pub key: Id,
    pub account: Id,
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
