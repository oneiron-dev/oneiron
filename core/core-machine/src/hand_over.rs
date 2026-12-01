//! Machine's half of the hand-over of the home (card T26; step 3, 1.13, the rows "hand over to B"
//! and "adopt"): "B must still be in, with its profile unchanged, at the send and at the adopt of
//! a hand-over." Values in, a verdict out, for Replica and the Gate. Whether B's copy is full is
//! Replica's; what is sealed and under which key is Secret's.

use crate::acts::live_machine;
use crate::{MachineClass, MachineId, MachinePart, MachineState, merge, words};
use core_base::register::Refusal;
use core_people::PersonId;
use core_secret::{PublicKey, ReceivingKey};
use core_vault::ActId;
use serde::{Deserialize, Serialize};

/// The next home's profile as the old home read it when it sealed the image: what the hand-over
/// was sealed for. The old home keeps it with the record of the hand-over and sends it with the
/// image, so both ends judge against the same value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextHome {
    pub machine: MachineId,
    /// Its signing key: its name is this key's fingerprint.
    pub key: PublicKey,
    /// The key the image's key is wrapped for.
    pub receives: ReceivingKey,
    pub owner: PersonId,
    pub class: MachineClass,
    /// The answer in force: the act that says whose machine it is and what it is for.
    pub answered_by: ActId,
}

impl MachinePart {
    /// B's profile, read where the old home seals: B is in with no proved end held, an Owner has
    /// answered whose it is, and B has stated its receiving key.
    pub fn next_home(&self, b: &MachineId) -> Result<NextHome, Refusal> {
        live_machine(self, b)?;
        if self.ends_held(b).next().is_some() {
            return Err(Refusal::new(words::REMOVED, "this machine was removed, for good"));
        }
        let record = self.record(b).ok_or_else(|| Refusal::new(words::UNKNOWN_MACHINE, "no such machine in the vault"))?;
        let answer = match self.facts(b).map(|f| merge::derive(&f.answers)) {
            Some((MachineState::Answered, Some(answer))) => answer,
            _ => return Err(Refusal::new(words::NO_CLASS, "only a machine an Owner has answered for becomes the home machine")),
        };
        // Until the hand-over seals to the key records, a machine whose key was replaced by them
        // does not become the home, and the refusal says so.
        let receives = self.receiving_key_or_refusal(b)?;
        Ok(NextHome { machine: *b, key: record.key, receives: receives.clone(), owner: answer.owner, class: answer.class, answered_by: answer.act })
    }

    /// The judgement at the send (on the old home) and at the adopt (on B), each against its own
    /// part as it is then: B is still in, and its profile is the one the image was sealed for. A
    /// changed profile is not a dead end: the old home reads [`MachinePart::next_home`] again and
    /// seals again.
    pub fn next_home_unchanged(&self, sealed_for: &NextHome) -> Result<(), Refusal> {
        if self.next_home(&sealed_for.machine)? == *sealed_for {
            return Ok(());
        }
        Err(Refusal::new(words::PROFILE_CHANGED, "the next home's profile is not the one this hand-over was sealed for: seal it again for the profile as it is now"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acts::{KIND_REMOVED, Removal, RemovalReason};
    use crate::pairing::{LinkAnswer, receiving_key_draft};
    use crate::tests::{PLAIN, World, word};
    use core_grant::Reach;
    use core_people::ActDraft;

    /// Card T26: B must still be in, with its profile unchanged, at the send and at the adopt.
    #[test]
    fn the_next_home_is_still_in_with_its_profile_unchanged_at_the_send_and_at_the_adopt() {
        let mut w = World::start_a();
        let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
        let (b, b_key, _) = w.pair(1, Reach::Vault, yours, None);
        // Nothing can be sealed for a machine that has stated no receiving key.
        assert_eq!(word(w.part.next_home(&b)), words::NO_RECEIVING_KEY);
        let receives = core_secret::Keystore::in_memory().receiving_key().unwrap();
        let stated = w.sign_next(&b_key, receiving_key_draft(b, receives.clone()));
        w.fold(&stated, PLAIN).unwrap();
        let sealed_for = w.part.next_home(&b).unwrap();
        assert_eq!((sealed_for.machine, sealed_for.key, &sealed_for.receives), (b, w.public(&b_key), &receives));
        assert_eq!((sealed_for.owner, sealed_for.class), (w.owner, MachineClass::Yours));
        // At the send: unchanged.
        w.part.next_home_unchanged(&sealed_for).unwrap();
        // The Owner changes what B is for: the image was sealed for another profile.
        let owner_key = w.owner_key.clone();
        let changed = w.sign_next(&owner_key, World::profile(b, w.owner, MachineClass::Work, 2));
        w.fold(&changed, PLAIN).unwrap();
        assert_eq!(word(w.part.next_home_unchanged(&sealed_for)), words::PROFILE_CHANGED);
        // Sealed again for the profile as it is now, it holds; then B is removed before the adopt.
        let again = w.part.next_home(&b).unwrap();
        w.part.next_home_unchanged(&again).unwrap();
        let end = w.sign_next(&owner_key, ActDraft::of(KIND_REMOVED, &Removal { machine: b, reason: RemovalReason::ByOwner }));
        w.fold(&end, PLAIN).unwrap();
        assert_eq!(word(w.part.next_home_unchanged(&again)), words::REMOVED);
        // A machine with no answer of an Owner's is not handed the home.
        let (c, _, _) = w.pair(2, Reach::Vault, None, None);
        assert_eq!(word(w.part.next_home(&c)), words::NO_CLASS);
    }

    /// A proved end that the fold has not reached yet already ends the hand-over (card T2).
    #[test]
    fn a_proved_end_held_before_the_fold_reaches_it_stops_the_hand_over() {
        let mut w = World::start_a();
        let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
        let (b, b_key, _) = w.pair(1, Reach::Vault, yours, None);
        let receives = core_secret::Keystore::in_memory().receiving_key().unwrap();
        let stated = w.sign_next(&b_key, receiving_key_draft(b, receives));
        w.fold(&stated, PLAIN).unwrap();
        let sealed_for = w.part.next_home(&b).unwrap();
        w.part.hold_end(b, stated.id());
        assert_eq!(word(w.part.next_home_unchanged(&sealed_for)), words::REMOVED);
    }
}
