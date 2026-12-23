//! Historical refusal-word helpers retained strictly for decoding old `gate.opening_required`
//! refusals (live body probing and closed-write denial transport are retired; uncovered calls
//! enter Check-in directly via `held::power::hold_for_power`).

use crate::words::OPENING_REQUIRED;
use core_base::register::{Name, Refusal};
use core_decls::grant::owner_open_key;

/// Historical `K` decoded from an old `gate.opening_required` refusal for `called`.
/// `None` for any other word.
pub fn opening_key(refusal: &Refusal, called: &Name) -> Option<Name> {
    if refusal.word != OPENING_REQUIRED {
        return None;
    }
    owner_open_key(called.as_str())
}

/// Retold refusal helper preserving canonical wording for an old stored `gate.opening_required`
/// refusal.
pub(crate) fn retold(verb: &Name, told: Refusal) -> Refusal {
    if told.word != OPENING_REQUIRED {
        return told;
    }
    owner_open_key(verb.as_str())
        .map(|key| {
            Refusal::new(
                OPENING_REQUIRED,
                format!("An Owner opening is required for {key}."),
            )
        })
        .unwrap_or(told)
}
