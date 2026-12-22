//! Core proposal write `checkin.request_opening`: registered forms, typed refusal words, and
//! declaration. The Gate intercepts live calls in `core_gate::call::opening` to hold one
//! reservation and tagged opening ask, and completes key-only or attached writes on resume.

use super::{effects, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::register::{Name, Refusal};
use core_checkin::classes;
use core_decls::grant::GrantId;
pub use core_gate_read::opening::{
    GrantBeneficiary, GrantChangeTarget, LegacyOpeningChoice, OfferedAnswer, OpeningChoice,
    OpeningPreview, OpeningRequest, OpeningSource, OpeningTarget, ProposedGrantTerms,
    REQUEST_OPENING, answer_consequence, decode_legacy_preview, engine_warning,
};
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

/// Typed refusal words returned by `checkin.request_opening`, declared in `core_checkin::words`.
pub mod words {
    use core_base::register::Name;
    pub use core_checkin::words::{
        OPENING_ALREADY_OPEN, OPENING_ASKED_TOO_SOON, OPENING_CALLER_INELIGIBLE,
        OPENING_INVALID_TARGET, OPENING_KEY_INVALID, OPENING_REQUEST_WAITS,
    };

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
