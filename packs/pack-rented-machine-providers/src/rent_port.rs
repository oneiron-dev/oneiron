//! The port `gpu.rent` that this crate's packs fill. NAMES[gpu-jobs]: every name below is spelled again from
//! gpu-jobs' published names (its sixth issue): a pack's crate names no other pack's crate. The forms are not: they
//! are the crate `forms-gpu`'s, which gpu-jobs publishes. Every form is postcard, fields in the order written.

use core_pack_api::base::register::Name;
pub use forms_gpu::{
    DeviceClaim, RentDown, RentLookUp, RentQuoteAsk, RentReport, RentState, RentTerms, RentUp,
    ReportedBox, Request, Sharing, Tool, UpTold,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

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

/// The word a provider answers with when it cannot end a box by itself at `ends_at`: gpu-jobs' word.
pub const BOX_HAS_NO_END: Name = Name::new("gpu.box_has_no_end");
/// The port's word (gpu-jobs' tenth issue): the filler's price list no longer gives the handed terms; no box is made.
pub const TERMS_CHANGED: Name = Name::new("gpu.rent_terms_changed");
/// NAMES[gpu-jobs] (fifteenth issue): a look-up's word for a box still held whose LAST delete sent failed; the offerer
/// sends one more `gpu.rent.down` in the pass that reads it.
pub const DELETE_FAILED: Name = Name::new("gpu.rent_delete_failed");

/// Reads a whole form of the port whose LAST field may be left out of the bytes (`RentTerms`, `RentUp`, `RentDown`,
/// `RentLookUp`, `UpTold`). The bytes are what the form writes, or that and one zero byte: the last field, said to be
/// absent. The form's own reader takes a last field that does not read for an absent one; here such bytes are no form.
pub fn read_whole<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let (form, []) = postcard::take_from_bytes::<T>(bytes).ok()? else {
        return None;
    };
    let written = postcard::to_allocvec(&form).ok()?;
    matches!(bytes.strip_prefix(written.as_slice()), Some([] | [0])).then_some(form)
}
