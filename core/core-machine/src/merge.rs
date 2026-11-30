// PORTED FROM crates/oneiron/src/authority/machine_profile/merge.rs @ fc850abbb26
//! How the answers about one machine merge, in any order (table 1.9; MA-3).
//!
//! The rule that is kept: an answer is replaced only by an answer written after it; two answers
//! made apart that say otherwise are a conflict "whatever their numeric revisions: the higher
//! number never wins them"; a removal is final (it is the record's standing, not an answer). What
//! is not brought: the chains per admitter, the stored poison mark and the merge of two folded
//! states. The state here is DERIVED from the set of answers and what each saw ("poison is derived,
//! never stored"), so it is the same in every order of folding, and no merge of states exists.

use crate::{MachineClass, MachineState};
use core_people::PersonId;
use core_vault::ActId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// What proves an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnswerProof {
    /// Signed by a key that speaks for an Owner.
    Owner,
    /// Signed by the root key in the rooting commit.
    Root,
    /// Carried: signed by the machine itself or by our host's key. "A carried answer that marks a
    /// machine yours stands only when a key the vault already trusts as the owner's also signed it.
    /// Unproven, the machine stays held until an owner device confirms it" (identity hub
    /// `#machine-profile-built`, CARRIER-SELF-ANSWER).
    Carried,
}

/// One answer about a machine, as the part keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub act: ActId,
    pub revision: u64,
    pub owner: PersonId,
    pub class: MachineClass,
    pub proof: AnswerProof,
    pub confirmed_by: Option<ActId>,
    pub dropped_by: Option<ActId>,
    /// The answers about the same machine this act was written after. Its ancestors are folded
    /// before it, so this set is complete when it is folded.
    pub saw: BTreeSet<ActId>,
}

impl Answer {
    fn proved(&self) -> bool {
        self.proof != AnswerProof::Carried || self.confirmed_by.is_some()
    }
    fn says(&self) -> (PersonId, MachineClass) {
        (self.owner, self.class)
    }
    /// Made apart: neither was written after the other.
    fn apart_from(&self, other: &Answer) -> bool {
        self.act != other.act && !self.saw.contains(&other.act) && !other.saw.contains(&self.act)
    }
}

/// The state the answers give, and the answer in force. A function of the set of answers and of
/// what each saw, so the same in every order of folding (MA-3).
///
/// Two answers made apart that say otherwise are a conflict, whatever their revisions, and the
/// machine has no role until a later answer that saw both. With no open conflict the answers no
/// other was written after all say the same: one of them proved, the machine is answered; none
/// proved, held.
pub(crate) fn derive(answers: &[Answer]) -> (MachineState, Option<&Answer>) {
    let live: Vec<&Answer> = answers.iter().filter(|a| a.dropped_by.is_none()).collect();
    let settled = |a: &Answer, b: &Answer| live.iter().any(|c| c.saw.contains(&a.act) && c.saw.contains(&b.act));
    let open_conflict = live
        .iter()
        .enumerate()
        .any(|(i, a)| live[i + 1..].iter().any(|b| a.apart_from(b) && a.says() != b.says() && !settled(a, b)));
    if open_conflict {
        return (MachineState::Conflict, None);
    }
    let heads = || live.iter().copied().filter(|a| !live.iter().any(|b| b.saw.contains(&a.act)));
    match heads().filter(|a| a.proved()).min_by_key(|a| a.act) {
        Some(a) => (MachineState::Answered, Some(a)),
        None => match heads().min_by_key(|a| a.act) {
            Some(a) => (MachineState::Held, Some(a)),
            None => (MachineState::Paired, None),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(n: usize) -> ActId {
        ActId::of(&[&[n as u8]])
    }

    /// Every history of four answers: each written after any set of the earlier ones (closed, as
    /// ancestors are), each saying one of two things, with revisions that only obey "higher than
    /// every answer it saw". MA5 of the old engine's fixes, held in full for this size.
    /// Old-fix property MA5, MA10 (brief 12): no role until a later answer saw both; what an answer acknowledges is every answer among its ancestors.
    #[test]
    fn answers_made_apart_that_say_otherwise_leave_no_role_until_one_saw_both_whatever_their_revisions() {
        let classes = [MachineClass::Work, MachineClass::Yours];
        let owner = PersonId::of(&[b"owner"]);
        let mut cases = 0;
        for parents in 0..64u32 {
            // Bits 0, 1-2 and 3-5: which earlier answers the second, third and fourth were written after.
            let direct = [0u32, parents & 1, (parents >> 1) & 3, (parents >> 3) & 7];
            let mut saw = [0u32; 4];
            for i in 0..4 {
                saw[i] = (0..i).filter(|j| direct[i] >> j & 1 == 1).fold(direct[i], |all, j| all | saw[j]);
            }
            for says in 0..16usize {
                let answers: Vec<Answer> = (0..4)
                    .map(|i| Answer {
                        act: act(i),
                        revision: 1 + (0..i).filter(|j| saw[i] >> j & 1 == 1).count() as u64 * 3 + (i as u64 % 2),
                        owner,
                        class: classes[says >> i & 1],
                        proof: AnswerProof::Owner,
                        confirmed_by: None,
                        dropped_by: None,
                        saw: (0..i).filter(|j| saw[i] >> j & 1 == 1).map(act).collect(),
                    })
                    .collect();
                let open = (0..4).any(|i| {
                    (i + 1..4).any(|j| {
                        saw[j] >> i & 1 == 0
                            && answers[i].class != answers[j].class
                            && !(j + 1..4).any(|k| saw[k] >> i & 1 == 1 && saw[k] >> j & 1 == 1)
                    })
                });
                let (state, in_force) = derive(&answers);
                assert_eq!(state == MachineState::Conflict, open, "parents {parents} says {says}");
                assert_eq!(in_force.is_none(), open);
                // The same in every order the answers are folded in.
                let mut turned = answers.clone();
                turned.reverse();
                turned.swap(1, 2);
                let (again, force_again) = derive(&turned);
                assert_eq!((state, in_force.map(|a| a.act)), (again, force_again.map(|a| a.act)));
                cases += 1;
            }
        }
        assert_eq!(cases, 1024);
    }
}
