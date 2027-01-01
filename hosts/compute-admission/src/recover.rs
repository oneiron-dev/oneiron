//! What a stop left open: every hold, request and attempt is matched before anything new is admitted.

use crate::Prove;
use core_base::fingerprint::Id;
use core_gate::Gate;
use core_gate::types::Times;
use core_rows::scope::Place;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recovered {
    /// Everything that was open was matched. Until then nothing new is admitted.
    pub whole: bool,
    pub closed: Vec<Id>,
    /// What nobody can tell yet: the hold stays.
    pub in_doubt: Vec<Id>,
}

/// Not built: it says that nothing was matched, so nothing is admitted after it.
pub fn recover(_gate: &mut Gate, _place: Place, _times: Times, _prove: Prove) -> Recovered {
    Recovered::default()
}
