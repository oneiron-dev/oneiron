//! Everybody who is in may ask the Owner for an opening, in their own name, with no Grant: the ask stands on the person
//! alone. That standing is no power for anything else.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::words::{OPENING_CALLER_INELIGIBLE, OPENING_KEY_INVALID, OPENING_REQUEST_WAITS};
use core_decls::grant::powers;
use core_gate::core_body::part_a::pack::{LIST_VERBS, Nothing, VerbListed};
use core_gate::core_body::part_b::grant::TAKE_BACK;
use core_gate::open::vault_place;
use core_gate_read::opening::{OpeningRequest, REQUEST_OPENING};
use core_grant::fold::TakeBack;
use core_grant::words::MISSING_POWER;
use core_people::PersonKind;
use laboratory::*;

fn vault() -> Lab {
    let mut door = door_declaration();
    door.keys.push(core_decls::setting::KeyDecl::new(
        Name::new("door.owner_open.normal"),
        core_decls::setting::Value::Bool(false),
        core_decls::setting::Value::Bool(false),
        core_decls::setting::CompareRule::FalseIsStricter,
    ));
    let pack = pack_of(door, |_| Ok(Default::default()));
    Lab::with_packs(vec![pack, probe()])
}

#[test]
fn opening_proposal_standing() {
    let mut lab = vault();
    let bob = lab.let_in("Bob", &[]);
    // An agent that no machine is named for proposes too.
    let (invited, secret) = lab.invite("Scribe", PersonKind::Agent);
    let scribe = lab.join("Scribe", &invited, secret);
    for who in [&bob, &scribe] {
        let (_, waits) = lab.asks_opening(who, &WRITE, None);
        let act = core_gate::call::read_held(&lab.rows(), &waits).unwrap().0;
        assert!(act.under.is_empty(), "no Grant gives it");
        lab.give(who.holder(), &[powers::READ]);
        let verbs: Vec<VerbListed> = lab.read(who, LIST_VERBS, &Nothing);
        let granted = |name: &Name| verbs.iter().find(|v| v.name == *name).unwrap().granted;
        assert!(granted(&REQUEST_OPENING) && !granted(&WRITE) && !granted(&RELAY));
        // Direct call to an act-power verb without power enters the power-ask path and hits the
        // already-waiting opening slot rather than executing.
        assert_eq!(
            refused(lab.call(who, WRITE, &"x")).word,
            OPENING_REQUEST_WAITS
        );
        // Proposal standing confers zero power for any ordinary verb.
        assert_eq!(
            refused(lab.call(who, RELAY, &(WRITE.as_str().to_string(), Vec::<u8>::new()))).word,
            MISSING_POWER
        );
    }

    // For another, from a pack, from the machine: no standing.
    let request = |key: Name| OpeningRequest {
        key,
        requester_reason: String::new(),
        target: None,
    };
    let second = request(opening_of(&SECOND).0);
    refused(lab.call_for(&bob, scribe.holder(), REQUEST_OPENING, &second));
    lab.give(bob.holder(), &[RELAY]);
    let through = lab.through_a_pack(&bob, REQUEST_OPENING, &second);
    assert_eq!(through, Inner::Refused(OPENING_CALLER_INELIGIBLE));
    let mut from_machine = lab.opening_request(&SECOND, None, vault_place());
    let t = lab.next();
    from_machine.presented = lab.gate.present_machine_key(from_machine.call, t).unwrap();
    refused(lab.gate.call(from_machine, t));
    // A key that is no opening of the Owner's.
    for key in [
        "door.owner_open.normal",
        "door.nothing",
        "people.sign_in_changes_risky_settings",
    ] {
        let asked = lab.call(&bob, REQUEST_OPENING, &request(Name::new(key)));
        assert_eq!(refused(asked).word, OPENING_KEY_INVALID, "{key}");
    }
}

/// The other act that stands on the person alone: to give up a Grant of one's own, never another's.
#[test]
fn a_person_gives_up_their_own_grant_with_no_power_for_it() {
    let mut lab = vault();
    let [bob, carol] = ["Bob", "Carol"].map(|name| lab.let_in(name, &[]));
    let [own, hers] = [&bob, &carol].map(|who| lab.give(who.holder(), &[powers::READ]));
    refused(lab.call(&bob, TAKE_BACK, &TakeBack { grant: hers }));
    done(lab.call(&bob, TAKE_BACK, &TakeBack { grant: own }));
    let standing = |who: &Device| lab.gate.folded.grant.standing_of(&who.holder()).len();
    assert_eq!((standing(&bob), standing(&carol)), (0, 1));
}
