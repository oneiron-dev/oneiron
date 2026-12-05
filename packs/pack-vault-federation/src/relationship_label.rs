// PORTED FROM crates/oneiron/src/federation/relationships.rs @ fc850abbb26 (lines 26 to 91, and the label grammar of 333 to 339)
//! The label of who the other party is: the binding of a member to a person, and the label of that
//! person in the Owner's own words. Deterministic and the same for every reader of the same rows:
//! the person binding wins by (learned, claim id), latest first; the label prefers an approved claim
//! over an automatic one REGARDLESS OF AGE, then (learned, claim id), latest first. A proposed,
//! rejected, retracted or malformed claim enters neither contest. The label grants nothing: the old
//! table from label to trust class, tier and bands (lines 99 to 150) is not carried.

/// The most bytes a label holds.
pub const LABEL_MAX_BYTES: usize = 64;

/// Whether `label` is a label: 1 to 64 bytes of `a-z` and `_`.
#[must_use]
pub fn is_label(label: &str) -> bool {
    !label.is_empty() && label.len() <= LABEL_MAX_BYTES && label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// How a claim was approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    Approved,
    Auto,
    Proposed,
    Rejected,
}

/// One claim in a contest: its value (`None` when it does not read), its id, whether it is live,
/// its approval and when it was learned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate<T, C> {
    pub value: Option<T>,
    pub claim: C,
    pub active: bool,
    pub approval: Approval,
    pub learned_at: u64,
}

/// What a member's binding resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemberRelationship<P, C> {
    /// No person is bound, or the bound person is not shown to this read.
    Unbound,
    /// A person is bound and carries no label.
    Unlabeled { person: P },
    /// A person is bound and labelled.
    Labeled { person: P, label: String, label_claim: C },
}

/// The candidates that enter a contest: live, approved or automatic, with a value that reads; each
/// with whether it is approved.
fn entrants<T: Clone, C: Clone>(candidates: &[Candidate<T, C>]) -> impl Iterator<Item = (bool, u64, C, T)> + '_ {
    candidates.iter().filter(|c| c.active).filter_map(|c| {
        let approved = match c.approval {
            Approval::Approved => true,
            Approval::Auto => false,
            Approval::Proposed | Approval::Rejected => return None,
        };
        Some((approved, c.learned_at, c.claim.clone(), c.value.clone()?))
    })
}

/// The relationship a member's binding carries. `person_claims` are the binding claims on the
/// member; `label_claims(person)` gives the label claims on the bound person, `None` when that
/// person is not shown to this read.
pub fn resolve_member<P: Clone, C: Ord + Clone>(
    person_claims: &[Candidate<P, C>],
    label_claims: impl Fn(&P) -> Option<Vec<Candidate<String, C>>>,
) -> MemberRelationship<P, C> {
    let Some((_, _, _, person)) = entrants(person_claims).max_by(|a, b| (a.1, &a.2).cmp(&(b.1, &b.2))) else {
        return MemberRelationship::Unbound;
    };
    let Some(labels) = label_claims(&person) else { return MemberRelationship::Unbound };
    let label = entrants(&labels)
        .filter(|(_, _, _, label)| is_label(label))
        .max_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    match label {
        Some((_, _, label_claim, label)) => MemberRelationship::Labeled { person, label, label_claim },
        None => MemberRelationship::Unlabeled { person },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate<T>(value: T, claim: u32, approval: Approval, learned_at: u64) -> Candidate<T, u32> {
        Candidate { value: Some(value), claim, active: true, approval, learned_at }
    }

    #[test]
    fn the_latest_binding_wins_and_an_approved_label_beats_a_newer_automatic_one() {
        let people = [candidate(7u8, 1, Approval::Auto, 10), candidate(8u8, 2, Approval::Approved, 20), candidate(9u8, 3, Approval::Proposed, 30)];
        let labels = |_: &u8| Some(vec![candidate("sister".to_owned(), 4, Approval::Approved, 1), candidate("boss".to_owned(), 5, Approval::Auto, 99)]);
        assert_eq!(resolve_member(&people, labels), MemberRelationship::Labeled { person: 8, label: "sister".into(), label_claim: 4 });
    }

    #[test]
    fn a_rejected_retracted_or_malformed_claim_enters_no_contest() {
        let people = [Candidate { value: None, claim: 1, active: true, approval: Approval::Approved, learned_at: 50 }, candidate(8u8, 2, Approval::Auto, 20)];
        let labels = |_: &u8| {
            Some(vec![
                candidate("Not A Label".to_owned(), 4, Approval::Approved, 1),
                Candidate { active: false, ..candidate("friend".to_owned(), 5, Approval::Approved, 2) },
                candidate("friend".to_owned(), 6, Approval::Rejected, 3),
            ])
        };
        assert_eq!(resolve_member(&people, labels), MemberRelationship::Unlabeled { person: 8 });
        assert_eq!(resolve_member(&people, |_: &u8| None), MemberRelationship::Unbound, "a person not shown");
        assert_eq!(resolve_member::<u8, u32>(&[], |_| Some(vec![])), MemberRelationship::Unbound);
    }

    #[test]
    fn a_tie_in_time_goes_to_the_larger_claim_id() {
        let people = [candidate(1u8, 5, Approval::Auto, 10), candidate(2u8, 6, Approval::Auto, 10)];
        assert_eq!(resolve_member(&people, |_: &u8| Some(vec![])), MemberRelationship::Unlabeled { person: 2 });
        assert!(is_label(&"a".repeat(64)) && !is_label(&"a".repeat(65)) && !is_label("") && !is_label("a1"));
    }
}
