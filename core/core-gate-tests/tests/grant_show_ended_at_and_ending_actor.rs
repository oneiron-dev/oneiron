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
use core_decls::grant::{EndChoice, Holder, powers};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof, read_held};
use core_gate::core_body::part_b::checkin::AnswerArgs;
use core_gate::core_body::part_b::grant::{GIVE, GrantEndSeen, MAKE_OWNER, SHOW, Shown, TAKE_BACK};
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_grant::fold::{Give, TakeBack};
use core_grant::{EndCause, GrantId, GrantKind, GrantState, Reach};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_secret::{KeyHandle, Keystore};
use core_vault::SignedAct;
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

/// The Owner's own act: done, or held for his one confirm (card T10), which he gives by hand
/// through `checkin.answer`; ticks of one step each then resume the act.
fn done_or_confirmed(gate: &mut Gate, answer: CallAnswer, ms: u64) {
    let held = match answer {
        CallAnswer::Done { .. } => return,
        CallAnswer::Held { held, .. } => held,
        other => panic!("expected done or held: {other:?}"),
    };
    let (row, _) = read_held(&gate.store.snapshot(), &held).unwrap();
    let yes = AnswerArgs {
        ask: row.ask,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
        effect: row.effect,
    };
    done(owner(gate, "yes", ANSWER, &yes, ms));
    for n in 1..=8 {
        let report = gate.tick(at(ms + n), TickBudget { max_steps: 1 });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        if read_held(&gate.store.snapshot(), &held).is_none() {
            return;
        }
    }
    panic!("eight ticks did not resume the confirmed act");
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

/// A person's own act through "sign this first" (card T23): the Gate keeps the frame the key on the
/// caller's device must sign and answers `gate.sign_this_first`; the device signs exactly that
/// frame and hands it in, and the same call told again lands it.
fn call_signing(
    gate: &mut Gate,
    device: &Device,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    ms: u64,
) -> CallAnswer {
    let (id, t, place) = (call_id(name, ms), at(ms), vault_place());
    match call(
        gate,
        Who::Person(device),
        name,
        verb.clone(),
        args,
        place,
        ms,
    ) {
        CallAnswer::Refused {
            refusal,
            receipt: None,
        } if refusal.word == core_gate::words::SIGN_THIS_FIRST => {}
        other => panic!("the device is asked to sign first: {other:?}"),
    }
    let frames = gate.acts_to_sign(id, &device.proof(gate, id, t), t);
    assert_eq!(frames.len(), 1, "one act for the device to sign");
    let sign = |frame| SignedAct::sign(frame, &device.keys, &device.key).unwrap();
    gate.hand_signed_acts(id, frames.into_iter().map(sign).collect());
    call(gate, Who::Person(device), name, verb, args, place, ms)
}

/// A second Owner takes back a Grant the first Owner gave, on her own device: the end is hers, at
/// the authority clock of her act, and neither the first Owner's nor the giver's.
#[test]
fn a_second_owners_take_back_names_her_and_its_moment() {
    let mut gate = open_gate();
    let owner_1 = gate.folded.people.first_person().unwrap();
    let (owner_2, device) = let_in(&mut gate, "second owner", 1_100);
    let her = Holder::person(owner_2);
    let made = owner(&mut gate, "owner", MAKE_OWNER, &her, 1_200);
    done_or_confirmed(&mut gate, made, 1_210);
    let (member, _) = let_in(&mut gate, "member", 1_300);
    let grant = give(&mut gate, member, Reach::Vault, GrantKind::Ordinary, 1_400);
    let given = show(&mut gate, Who::Owner, vault_place(), 1_450);
    assert!(given.ends.is_empty(), "nothing has ended yet");

    let t = 1_500;
    let back = TakeBack { grant };
    match call_signing(&mut gate, &device, "take back", TAKE_BACK, &back, t) {
        CallAnswer::Done { receipt, .. } => assert_eq!(receipt.actor, her, "the act is hers"),
        other => panic!("her take-back lands: {other:?}"),
    }

    let shown = show(&mut gate, Who::Owner, vault_place(), 1_600);
    let ended = |(g, s): &(core_grant::Grant, GrantState)| g.id == grant && *s == GrantState::Ended;
    assert!(shown.grants.iter().any(ended), "the list shows it ended");
    let end = GrantEndSeen {
        grant,
        cause: EndCause::TakenBack,
        ended_at: Some(Moment(t)),
        ended_by: Some(owner_2),
    };
    assert_eq!(shown.ends, vec![end]);
    assert_ne!(owner_1, owner_2, "not the first Owner, who gave it");
}

/// A standing Grant has no end. A Grant that ran out by its own end was taken by nobody: its lapse
/// is the core's own upkeep, signed at the tick with the key this machine signs with, the first
/// Owner's, and still names no one.
#[test]
fn a_standing_grant_shows_no_end_and_one_that_ran_out_names_nobody() {
    let mut gate = open_gate();
    let first_owner = gate.folded.people.first_person().unwrap();
    let (stays, _) = let_in(&mut gate, "stays", 1_100);
    let (lapses, _) = let_in(&mut gate, "lapses", 1_200);
    let standing = give(&mut gate, stays, Reach::Vault, GrantKind::Ordinary, 1_300);
    let ending = GrantKind::OrdinaryEnding {
        end: EndChoice::At(Moment(2_000)),
    };
    let ran_out = give(&mut gate, lapses, Reach::Vault, ending, 1_400);
    let report = gate.tick(at(2_100), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);

    let shown = show(&mut gate, Who::Owner, vault_place(), 2_200);
    let state = |id| {
        shown
            .grants
            .iter()
            .find(|(g, _)| g.id == id)
            .map(|(_, s)| *s)
    };
    assert_eq!(state(standing), Some(GrantState::Standing));
    assert_eq!(state(ran_out), Some(GrantState::Ended));
    assert!(
        shown.ends.iter().all(|e| e.grant != standing),
        "a standing Grant has no end"
    );
    let end = GrantEndSeen {
        grant: ran_out,
        cause: EndCause::RanOut,
        ended_at: Some(Moment(2_100)),
        ended_by: None,
    };
    assert_eq!(shown.ends, vec![end]);

    // The lapse's signer is the key that speaks for the first Owner: no taker is made of it.
    let lapse = gate.folded.grant.end_of(&ran_out).unwrap().by.unwrap();
    let signer = core_vault::log::act(&gate.store.snapshot(), &lapse)
        .unwrap()
        .body
        .signer;
    assert_eq!(gate.folded.people.person_of_key(&signer), Some(first_owner));
}

/// A Grant ended out of a reader's reach leaves nothing in the reader's answer, neither the Grant
/// nor its end; one ended within reach is shown with its end. The Owner's answer holds both.
#[test]
fn a_grant_ended_out_of_the_readers_reach_leaves_no_end() {
    let mut gate = open_gate();
    let first_owner = gate.folded.people.first_person().unwrap();
    let (here, there) = (world("the reader's world"), world("a world out of reach"));
    let (reader, device) = let_in(&mut gate, "reader", 1_100);
    let (member, _) = let_in(&mut gate, "member", 1_200);
    give(
        &mut gate,
        reader,
        Reach::At(here),
        GrantKind::Ordinary,
        1_300,
    );
    let seen = give(
        &mut gate,
        member,
        Reach::At(here),
        GrantKind::Ordinary,
        1_400,
    );
    let hidden = give(
        &mut gate,
        member,
        Reach::At(there),
        GrantKind::Ordinary,
        1_500,
    );
    for (grant, ms) in [(seen, 1_600), (hidden, 1_700)] {
        let back = TakeBack { grant };
        done(owner(&mut gate, "take back", TAKE_BACK, &back, ms));
    }

    let read = show(&mut gate, Who::Person(&device), here, 1_800);
    assert!(
        read.grants.iter().all(|(g, _)| g.id != hidden),
        "the Grant is not shown"
    );
    assert!(
        read.ends.iter().all(|e| e.grant != hidden),
        "nor is its end"
    );
    let end = GrantEndSeen {
        grant: seen,
        cause: EndCause::TakenBack,
        ended_at: Some(Moment(1_600)),
        ended_by: Some(first_owner),
    };
    assert_eq!(read.ends, vec![end]);

    let all = show(&mut gate, Who::Owner, vault_place(), 1_900);
    let ended: Vec<GrantId> = all.ends.iter().map(|e| e.grant).collect();
    assert!(
        ended.contains(&seen) && ended.contains(&hidden),
        "the Owner's Grant reaches both"
    );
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
