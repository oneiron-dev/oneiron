// PORTED FROM crates/oneiron/src/edit_distance/proposal_text/receipts.rs @ fc850abbb26
//! How a change of a fork's text was made, over plain values: the class a writer's own change is of (a person
//! states, any other writer concludes). Which change's record of its making is admitted when a fork's history is
//! read (old lines 71 to 150, FIX 9810, FIX 10930) has no caller until the core gives the writer of each
//! operation (need DOCED-WRITER): its port left the crate with `change_attribution` and `earliest_opening`, by the
//! same rule, and comes back with that need.

/// How a text was made (old `MadeByClass`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessClass {
    /// A person's own statement.
    Stated,
    /// What any other writer made.
    Concluded,
}

/// The class of a change its writer wrote itself (old lines 217 to 221): a person states, any other writer
/// concludes.
pub fn class_of_writer(writer_is_a_person: bool) -> ProcessClass {
    if writer_is_a_person { ProcessClass::Stated } else { ProcessClass::Concluded }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_states_and_any_other_writer_concludes() {
        assert_eq!((class_of_writer(true), class_of_writer(false)), (ProcessClass::Stated, ProcessClass::Concluded));
    }
}
