//! `machine.set_name` is the Owner's: beside the openings themselves (proved in proofs-host's `openings_of_the_core`),
//! the fold judges each signed name again on what its signer knew.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_b::machine::{MachineArgs, NameArgs, REMOVE, SET_NAME};
use core_gate::core_body::part_b::words;
use core_gate::open::vault_place;
use core_gate::receive::exchange_until_quiet;
use core_machine::MachineId;
use core_machine::acts::KIND_NAME_SET;
use core_machine::words::NOT_AN_OWNER;
use core_vault::{Verdict, log};
use laboratory::*;

fn name(machine: MachineId, name: &str) -> NameArgs {
    NameArgs {
        machine,
        name: name.into(),
    }
}

/// A signed name counts only when the opening stood in what its signer knew; what was named while it was open stays
/// named after it closes, after a reopen, and on another machine.
#[test]
fn owner_key_machine() {
    let mut lab = Lab::rooted();
    let mut peer = lab.pair();
    let phone = MachineId(peer.machine());
    let mina = lab.let_in("Mina", &[SET_NAME]);
    let scout = lab.let_in_agent("Scout", &[SET_NAME]);
    lab.give_role(scout.holder(), core_decls::grant::roles::MEMBER);

    let before = log::heads(&lab.rows());
    let opening = lab.open_to(&mina, &SET_NAME);
    let payload = encode(&name(phone, "Early"));
    let early = lab.sign(&mina, KIND_NAME_SET, payload.clone(), Some(before));
    assert_eq!(
        lab.receive(early),
        Verdict::CountsForNothing(NOT_AN_OWNER),
        "signed before the opening was known"
    );
    let known = lab.sign(&mina, KIND_NAME_SET, payload, None);
    assert_eq!(lab.receive(known), Verdict::Counted);

    done(lab.call(&mina, SET_NAME, &name(phone, "  Desk  ")));
    for bad in [" \t ", "a\nb", &"x".repeat(65)] {
        let refusal = refused(lab.call(&mina, SET_NAME, &name(phone, bad)));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    }
    let unknown = name(MachineId(id("nowhere")), "Desk");
    let refusal = refused(lab.call(&mina, SET_NAME, &unknown));
    assert_eq!(refusal.word, words::MACHINE_NOT_IN);

    lab.open_to_all(&SET_NAME, true);
    let home = lab.machine();
    done(lab.call(&scout, SET_NAME, &name(home, "Studio")));
    lab.open_to_all(&SET_NAME, false);
    lab.take_back(opening);

    let mut lab = lab.reopen();
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut peer, t, 8).quiet);
    for gate in [&lab.gate, &peer] {
        let names = [phone, home].map(|m| gate.folded.machine.display_name(&m));
        assert_eq!(names, [Some("Desk"), Some("Studio")]);
    }
    lab.owner(REMOVE, &MachineArgs { machine: phone });
    let gone = refused(lab.call(OWNER, SET_NAME, &name(phone, "Gone")));
    assert_eq!(gone.word, words::MACHINE_NOT_IN);
}

#[test]
fn opening_signal_machine() {
    let mut lab = Lab::rooted();
    let home = lab.machine();
    let nowhere = MachineId(id("nowhere"));
    let calls = [
        name(home, "Desk"),
        name(nowhere, "Desk"),
        name(home, " \t "),
    ];
    lab.is_refused_before_it_waits(&SET_NAME, &SET_NAME, vault_place(), &calls);

    let mut unrooted = Lab::unrooted();
    let args = name(unrooted.machine(), "Desk");
    let refusal = refused(unrooted.call(OWNER, SET_NAME, &args));
    assert_eq!(refusal.word, words::NEEDS_ROOT);
}
