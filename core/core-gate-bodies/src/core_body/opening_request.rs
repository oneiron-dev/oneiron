//! Core proposal write `checkin.request_opening`: registered forms, typed refusal words, and
//! declaration. The Gate intercepts live calls in `core_gate::call::opening` to hold one
//! reservation and tagged opening ask, and completes key-only or attached writes on resume.

use super::{effects, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::register::{Name, Refusal};
use core_checkin::classes;
use core_decls::grant::GrantId;
pub use core_gate_read::opening::REQUEST_OPENING;
use core_grant::Reach;
use core_pack_api::{ActContext, Undo};
use core_rows::store::View;
use serde::{Deserialize, Serialize};

pub const FORM_REQUEST: &str = "checkin.opening_request";
pub const FORM_OUTCOME: &str = "checkin.opening_outcome";

/// Registered output form of `checkin.request_opening`.
///
/// A completed key-only proposal returns its outcome and the actual `GrantId` reference (never
/// target bytes); a completed attached write identifies the actual target verb and output form
/// and carries only the answer bytes the original caller may receive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningOutcome {
    KeyOpened {
        key: Name,
        reach: Reach,
        grant: GrantId,
    },
    TargetDone {
        verb: Name,
        output_form: Name,
        output: Vec<u8>,
        grant: Option<GrantId>,
    },
}

/// Typed refusal words returned by `checkin.request_opening` (joined into `part_b::words()`).
pub mod words {
    use core_base::register::Name;

    /// A request of this person for this key and reach is already waiting.
    pub const OPENING_REQUEST_WAITS: Name = Name::new("checkin.opening_request_waits");
    /// A new request arrived before `checkin.opening_reask_ms` elapsed since the last denial.
    pub const OPENING_ASKED_TOO_SOON: Name = Name::new("checkin.opening_asked_too_soon");
    /// The requested Owner-access key is already open for this caller at this reach.
    pub const OPENING_ALREADY_OPEN: Name = Name::new("checkin.opening_already_open");
    /// The attached target act is absent, incompatible, or invalid.
    pub const OPENING_INVALID_TARGET: Name = Name::new("checkin.opening_invalid_target");
    /// The named key is not a registered vault-level risky Owner-access Setting key.
    pub const OPENING_KEY_INVALID: Name = Name::new("checkin.opening_key_invalid");
    /// The caller is not a direct live person acting for itself.
    pub const OPENING_CALLER_INELIGIBLE: Name = Name::new("checkin.opening_caller_ineligible");

    pub const ALL: &[Name] = &[
        OPENING_REQUEST_WAITS,
        OPENING_ASKED_TOO_SOON,
        OPENING_ALREADY_OPEN,
        OPENING_INVALID_TARGET,
        OPENING_KEY_INVALID,
        OPENING_CALLER_INELIGIBLE,
    ];
}

pub(crate) fn verbs() -> Vec<CoreVerb> {
    vec![CoreVerb {
        decl: write(
            REQUEST_OPENING,
            FORM_REQUEST,
            FORM_OUTCOME,
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[effects::ASKS],
            &[],
            REQUEST_OPENING,
        ),
        run: request_opening,
    }]
}

/// Only the Gate holds the reservation table, Check-in ask filing, and target preparation.
fn request_opening(
    _cx: &ActContext,
    _view: &dyn View,
    _input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    Err(super::needs_handle(
        &REQUEST_OPENING,
        "the Gate opening hold",
        "the Gate opening request path",
    ))
}

/// Walks the newly named proposal forms once each (called from `checkin::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<core_gate_read::opening::OpeningRequest>(Name::new(FORM_REQUEST));
    w.form::<OpeningOutcome>(Name::new(FORM_OUTCOME));
}
