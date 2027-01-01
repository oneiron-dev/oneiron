//! Pairing and identity across replay, removal and hosted sign-in (T26, T2, T23).

use crate::acts::*;
use crate::pairing::*;
use crate::tests::{World, word};
use crate::*;
use core_grant::Reach;
use core_people::ActDraft;
use core_secret::ReceivingKey;

fn receiving_key() -> ReceivingKey {
    core_secret::Keystore::in_memory().receiving_key().unwrap()
}

fn removal(machine: MachineId, reason: RemovalReason) -> ActDraft {
    ActDraft::of(KIND_REMOVED, &Removal { machine, reason })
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
    let act = w.owner_act(ActDraft::of(KIND_PAIRED, &paired));
    assert_eq!(word(w.fold(&act)), words::BAD_POSSESSION);
    assert_eq!(w.part.state(&MachineId::of_key(&reply.key)), MachineState::New);
}

/// Old-fix property MA12 (brief 12): a hosted root cannot demote or remove an Owner's machine.
#[test]
fn our_hosts_key_cannot_demote_or_remove_a_machine_the_owner_answered_for() {
    let (mut w, host) = World::hosted();
    let hosted = first_machine_draft(&w.ks, &w.home_key, w.vault, w.owner, MachineClass::Hosted).unwrap();
    w.submit(&host, hosted).unwrap();
    w.grant_home();
    let (laptop, _, _) = w.pair(4, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours }), None);
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Yours));
    let demote = w.sign_next(&host, World::profile(laptop, w.owner, MachineClass::Rented, 2));
    assert_eq!(word(w.fold(&demote)), words::CARRIED_OVER_ANSWER);
    for reason in [RemovalReason::ByOwner, RemovalReason::GaveUp] {
        assert_eq!(word(w.submit(&host, removal(laptop, reason))), words::NOT_AN_OWNER);
    }
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Yours));
    assert!(w.part.is_in(&laptop) && w.part.ends_held(&laptop).next().is_none());
}

#[test]
fn a_machine_never_replaces_its_stated_receiving_key() {
    let (mut w, laptop, laptop_key) = World::paired();
    let key = receiving_key();
    w.submit(&laptop_key, receiving_key_draft(laptop, key.clone())).unwrap();
    assert_eq!(w.part.receiving_key(&laptop), Some(&key));
    assert_eq!(word(w.submit(&laptop_key, receiving_key_draft(laptop, receiving_key()))), words::KNOWN_KEY);
    assert_eq!(w.part.receiving_key(&laptop), Some(&key));
}
