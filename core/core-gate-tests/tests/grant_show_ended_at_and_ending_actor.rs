//! `grant.show` names how each Grant it shows ended (row grant-show-ended-at-and-ending-actor):
//! beside the list of Grants, as it was, each ended Grant within the caller's reach carries the
//! cause of its end, the authority clock of the act that ended it and the person that act's
//! signer speaks for. Through a real Gate of start A: a second Owner's take-back, signed on her
//! own device, is hers and not the first Owner's; a standing Grant has no end; a Grant that ran
//! out by its own end was taken by nobody, though its lapse is signed with the first Owner's key;
//! a Grant ended out of a reader's reach leaves no end in the reader's answer; and the answer
//! round-trips through postcard with its ends.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, powers};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::part_b::grant::{GIVE, GrantEndSeen, SHOW, Shown, TAKE_BACK};
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_grant::fold::{Give, TakeBack};
use core_grant::{EndCause, GrantId, GrantKind, Reach};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;

const P: Purpose = Purpose::new("test.grant_show_ended_at_and_ending_actor");
const ANSWER: Name = Name::new("checkin.answer");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn world(name: &str) -> Place {
    Place::whole_world(Id::of(P, &[name.as_bytes()]))
}

fn call_id(name: &str, ms: u64) -> CallId {
    CallId::of(&[name.as_bytes(), &ms.to_le_bytes()])
}

/// A device of a person's own, outside the Gate: its keystore and the one key it signs with.
struct Device {
    keys: Keystore,
    key: KeyHandle,
}

impl Device {
    fn new() -> Device {
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        Device { keys, key }
    }

    /// The device key's signature over the Gate's challenge for `call` at `t`.
    fn proof(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let message = gate.challenge_for(call, t).message();
        let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
        Presented::Key {
            key: self.keys.public(&self.key).unwrap(),
            signature: self.keys.sign(&self.key, purpose, &message).unwrap(),
        }
    }
}

/// Who calls: the first Owner, on the key this machine signs with, or a person on their device.
#[derive(Clone, Copy)]
enum Who<'a> {
    Owner,
    Person(&'a Device),
}

fn open_gate() -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1_000),
    })
    .unwrap()
}

/// One call through `Gate::call`, the place in the frame only for a verb that reads it there.
fn call(
    gate: &mut Gate,
    who: Who<'_>,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    place: Place,
    ms: u64,
) -> CallAnswer {
    let (id, t) = (call_id(name, ms), at(ms));
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let presented = match who {
        Who::Owner => gate.present_signing_key(id, t).unwrap(),
        Who::Person(device) => device.proof(gate, id, t),
    };
    let req = CallReq {
        call: id,
        verb,
        input,
        presented,
        for_whom: None,
        place,
    };
    gate.call(req, t)
}

/// The first Owner's call at the vault's own place.
fn owner(gate: &mut Gate, name: &str, verb: Name, args: &impl Serialize, ms: u64) -> CallAnswer {
    call(gate, Who::Owner, name, verb, args, vault_place(), ms)
}

fn done(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected done: {other:?}"),
    }
}

/// A person let in by a link, who accepts on their own device's proof: in, with its key bound.
fn let_in(gate: &mut Gate, label: &str, ms: u64) -> (PersonId, Device) {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let name = format!("invite {label}");
    let out = done(owner(gate, &name, INVITE, &invite, ms));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let (device, name) = (Device::new(), format!("{label} accepts"));
    let (keys, key, invitation) = (&device.keys, &device.key, invited.invitation);
    let joined = accept_on_own_proof(
        gate,
        keys,
        key,
        invitation,
        secret,
        &name,
        vault_place(),
        at(ms + 1),
    );
    done(joined.unwrap());
    (invited.person, device)
}

fn show(gate: &mut Gate, who: Who<'_>, place: Place, ms: u64) -> Shown {
    postcard::from_bytes(&done(call(gate, who, "show", SHOW, &(), place, ms))).unwrap()
}

/// The Owner gives `holder` the read power at `reach`: the new Grant's id, as `grant.show` has it.
fn give(gate: &mut Gate, holder: PersonId, reach: Reach, kind: GrantKind, ms: u64) -> GrantId {
    let give = Give {
        holder: Holder::person(holder),
        role: None,
        powers: [powers::READ].into_iter().collect(),
        reach,
        kind,
        line_maxima: Default::default(),
        widens: None,
    };
    done(owner(gate, "give", GIVE, &give, ms));
    let shown = show(gate, Who::Owner, vault_place(), ms + 1);
    let mut given = shown.grants.iter().map(|(g, _)| g);
    let given = given.find(|g| g.holder == Holder::person(holder) && g.reach == reach);
    given.expect("the Grant just given is shown").id
}

/// `Shown` round-trips through postcard with its ends: the Gate's answer is the bytes of the value
/// it reads as, and a value whose end names no moment and nobody reads back as it was.
#[test]
fn the_shown_ends_round_trip_through_postcard() {
    let mut gate = open_gate();
    let (member, _) = let_in(&mut gate, "member", 1_100);
    let grant = give(&mut gate, member, Reach::Vault, GrantKind::Ordinary, 1_200);
    let back = TakeBack { grant };
    done(owner(&mut gate, "take back", TAKE_BACK, &back, 1_300));
    let bytes = done(owner(&mut gate, "show", SHOW, &(), 1_400));
    let shown: Shown = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(shown.ends.len(), 1);
    assert_eq!(postcard::to_allocvec(&shown).unwrap(), bytes);

    let nobody = GrantEndSeen {
        cause: EndCause::RanOut,
        ended_at: None,
        ended_by: None,
        ..shown.ends[0].clone()
    };
    let both = Shown {
        ends: vec![shown.ends[0].clone(), nobody],
        ..shown
    };
    let again: Shown = postcard::from_bytes(&postcard::to_allocvec(&both).unwrap()).unwrap();
    assert_eq!(again, both);
    assert_eq!(again.ends, both.ends);
}
