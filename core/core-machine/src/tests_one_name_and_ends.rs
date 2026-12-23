//! Tests of the core wave: the one name of a machine (card T26, MA-6), a removal as an end that
//! reaches every act it had not seen (card T2, VA-11, RP-14), People's one answer of whom a signer
//! proves (card T23), the two rows in the stored form, and the two Settings' marks.

use crate::acts::*;
use crate::pairing::*;
use crate::rows::*;
use crate::settings::*;
use crate::tests::{PLAIN, World, place, word};
use crate::*;
use core_grant::Reach;
use core_people::ActDraft;
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use core_secret::ReceivingKey;
use core_vault::{Ancestry, SignedAct};
use std::collections::BTreeSet;

/// A receiving key of a keystore of its own: each call gives another machine's.
fn receiving_key() -> ReceivingKey {
    core_secret::Keystore::in_memory().receiving_key().unwrap()
}

fn removal(machine: MachineId, reason: RemovalReason) -> ActDraft {
    ActDraft::of(KIND_REMOVED, &Removal { machine, reason })
}

/// Folds Machine's acts of the world's log again from nothing, then `more`, with these ends held
/// as proved from the start (the Gate's second pass of card T2). Gives the part and how many acts
/// counted for nothing.
fn fold_again(w: &World, held: &[(MachineId, &SignedAct)], more: &[&SignedAct]) -> (MachinePart, usize) {
    let all = Ancestry::of(w.acts.iter().chain(more.iter().copied()));
    let h = Handed::new(w.rooting, &w.people, &w.grants, &all);
    let mut part = MachinePart::default();
    for (machine, end) in held {
        part.hold_end(*machine, end.id());
    }
    let machines = w.acts.iter().chain(more.iter().copied()).filter(|a| ACT_KINDS.contains(&a.body.kind));
    let refused = machines.filter(|a| fold_act(&mut part, a, &h).is_err()).count();
    (part, refused)
}

/// Old-fix property MA4 (brief 12): its half that still holds: a fresh proof over this redemption.
#[test]
fn a_pairing_proof_holds_for_one_redemption_only() {
    let mut w = World::start_a();
    let first = w.show(1, Reach::Vault, None, None);
    let second = w.show(2, Reach::Vault, None, None);
    let key = w.ks.generate();
    let reply = answer_pin(&w.ks, &key, &first.offer()).unwrap();
    // Replayed onto another link at the showing machine's door.
    let replayed = PairingAnswer { link: second.id, ..reply.clone() };
    assert_eq!(word(redeem(&w.store.snapshot(), w.home, &replayed)), words::BAD_POSSESSION);
    // Replayed inside a signed act, at every machine's fold: the Owner's yes does not mend it.
    let offer = second.offer();
    let paired = Paired {
        key: reply.key,
        link: second.id,
        challenge: second.challenge,
        pin_print: offer.print(),
        possession: reply.possession.clone(),
        admitted_on: w.home,
        temporary: None,
        device: DeviceClass::Computer,
    };
    let act = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_PAIRED, &paired));
    assert_eq!(word(w.fold(&act, PLAIN)), words::BAD_POSSESSION);
    assert_eq!(w.part.state(&MachineId::of_key(&reply.key)), MachineState::New);
}

/// Old-fix property MA12 (brief 12): a hosted root cannot demote or remove an Owner's machine.
#[test]
fn our_hosts_key_cannot_demote_or_remove_a_machine_the_owner_answered_for() {
    let mut ks = core_secret::Keystore::in_memory();
    let owner_key = ks.generate();
    let host = ks.generate();
    let host_pub = ks.public(&host).unwrap();
    let mut w = World::with(ks, owner_key, core_people::Rooting::Hosted { host: host_pub }, MachineClass::Hosted);
    let hosted = first_machine_draft(&w.ks, &w.home_key, w.vault, w.owner, MachineClass::Hosted).unwrap();
    let a = w.sign_next(&host, hosted);
    w.fold(&a, PLAIN).unwrap();
    let give = ActDraft::of(core_grant::fold::act_kinds::GIVE, &pairing_give(w.home, Reach::Vault, None));
    let g = w.sign_next(&w.owner_key.clone(), give);
    w.fold_grant(&g).unwrap();
    // The Owner's own laptop: paired and answered for with the Owner's key.
    let (laptop, _, _) = w.pair(4, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours }), None);
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Yours));
    // Our host's key: no new answer over the Owner's, and no removal under either reason.
    let demote = w.sign_next(&host, World::profile(laptop, w.owner, MachineClass::Rented, 2));
    assert_eq!(word(w.fold(&demote, PLAIN)), words::CARRIED_OVER_ANSWER);
    for reason in [RemovalReason::ByOwner, RemovalReason::GaveUp] {
        let remove = w.sign_next(&host, removal(laptop, reason));
        assert_eq!(word(w.fold(&remove, PLAIN)), words::NOT_AN_OWNER);
    }
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Yours));
    assert!(w.part.is_in(&laptop) && w.part.ends_held(&laptop).next().is_none());
}

// A second statement must not leave two generation-1 records that conflict.
#[test]
fn a_machine_never_replaces_its_stated_receiving_key() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let key = receiving_key();
    let stated_key = w.sign_next(&laptop_key, receiving_key_draft(laptop, key.clone()));
    w.fold(&stated_key, PLAIN).unwrap();
    assert_eq!(w.part.receiving_key(&laptop), Some(&key));
    let other = w.sign_next(&laptop_key, receiving_key_draft(laptop, receiving_key()));
    assert_eq!(word(w.fold(&other, PLAIN)), words::KNOWN_KEY);
    assert_eq!(w.part.receiving_key(&laptop), Some(&key));
}
