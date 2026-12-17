//! `grant.show` for an ended Grant whose end has no act (`by == None`):
//! on one machine with no root, a Grant that ran out by an unsigned lapse
//! and a Grant taken back by an unsigned one-machine move both show an
//! end with no moment and nobody, never an invented end time or actor.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{EndChoice, Holder, powers};
use core_gate::core_body::part_b::grant::{GIVE, GrantEndSeen, SHOW, Shown, TAKE_BACK};
use core_gate::core_body::part_b::people::{ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::{CoreCommit, land};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_grant::fold::{Give, Lapse, TakeBack};
use core_grant::{EndCause, Ended, GrantId, GrantKind, GrantState, Reach};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::Moment;
use core_scope::ParentChain;
use core_secret::Keystore;
use serde::Serialize;

const P: Purpose = Purpose::new("test.grant_show_unsigned_end");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn open_gate() -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::NoRootYet,
        first_person: "Owner".into(),
        times: at(1_000),
    })
    .unwrap()
}

/// One call through `Gate::call` on one machine, at the vault place.
fn call(gate: &mut Gate, name: &str, verb: Name, args: &impl Serialize, ms: u64) -> CallAnswer {
    let place = vault_place();
    let id = CallId::of(&[name.as_bytes(), &ms.to_le_bytes()]);
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let req = CallReq {
        call: id,
        verb,
        input,
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    };
    gate.call(req, at(ms))
}

fn done(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected done: {other:?}"),
    }
}

/// A member invited and accepted on one machine with no root.
fn let_in(gate: &mut Gate, label: &str, ms: u64) -> PersonId {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let name = format!("invite {label}");
    let out = done(call(gate, &name, INVITE, &invite, ms));
    let invited: Invited = postcard::from_bytes(&out).unwrap();
    let accept = InvitationArgs {
        invitation: invited.invitation,
    };
    let name = format!("accept {label}");
    done(call(gate, &name, ACCEPT, &accept, ms + 1));
    invited.person
}

fn show(gate: &mut Gate, ms: u64) -> Shown {
    postcard::from_bytes(&done(call(gate, "show", SHOW, &(), ms))).unwrap()
}

/// The Owner gives `holder` the read power at the vault: its id, as shown.
fn give(gate: &mut Gate, holder: PersonId, kind: GrantKind, ms: u64) -> GrantId {
    let give = Give {
        holder: Holder::person(holder),
        role: None,
        powers: [powers::READ].into_iter().collect(),
        reach: Reach::Vault,
        kind,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(gate, "give", GIVE, &give, ms));
    let shown = show(gate, ms + 1);
    let given = shown
        .grants
        .iter()
        .find(|(g, _)| g.holder == Holder::person(holder) && g.reach == Reach::Vault);
    given.expect("the Grant just given is shown").0.id
}

/// Ends `ran_out` by an unsigned lapse on this one machine at 2,100: Grant's
/// one-machine rule makes the next part and its rows, the rows land in the
/// Gate's store as one core commit, and the folded part becomes that part.
fn lapse_unsigned(gate: &mut Gate, ran_out: GrantId) {
    let view = gate.store.snapshot();
    let payload = core_grant::fold::payload(&Lapse { grant: ran_out });
    let receipt = Id::of(P, &[b"unsigned lapse"]);
    let place = vault_place();
    let chain = ParentChain::alone(place);
    let (next, batch) = core_grant::rows::apply_on_one_machine(
        &view,
        &gate.folded.grant,
        None,
        &core_grant::act_kinds::LAPSE,
        &payload,
        receipt,
        Moment(2_100),
        &gate.folded.people,
        gate.folded.role_value(),
        &chain,
        &place,
    )
    .expect("the unsigned lapse applies on one machine");
    let lapse = core_grant::act_kinds::LAPSE;
    let commit = CoreCommit::new(gate, lapse, &ran_out.0.to_stored()).batch(batch);
    land(gate, commit, at(2_100)).expect("the lapse rows land in the Gate's store");
    gate.folded.grant = next;
}

/// A Grant that ran out by its own end, ended by an unsigned lapse, is shown
/// ended with its cause and with no moment and nobody. A standing Grant in
/// the same Gate is shown standing and has no end.
#[test]
fn unsigned_ran_out_grant_shows_no_moment_and_nobody() {
    let mut gate = open_gate();
    let stays = let_in(&mut gate, "stays", 1_100);
    let lapses = let_in(&mut gate, "lapses", 1_200);
    let standing = give(&mut gate, stays, GrantKind::Ordinary, 1_300);
    let ending = GrantKind::OrdinaryEnding {
        end: EndChoice::At(Moment(2_000)),
    };
    let ran_out = give(&mut gate, lapses, ending, 1_400);

    lapse_unsigned(&mut gate, ran_out);

    assert!(gate.folded.grant.end_of(&ran_out).unwrap().by.is_none());
    assert_eq!(
        gate.folded.grant.end_of(&ran_out).unwrap().cause,
        EndCause::RanOut
    );
    assert_eq!(
        gate.folded.grant.end_of(&ran_out),
        Some(Ended {
            by: None,
            cause: EndCause::RanOut,
        })
    );

    let shown = show(&mut gate, 2_200);
    let (grant, _) = gate.folded.grant.grant(&ran_out).unwrap();
    let grant = grant.clone();
    assert!(shown.grants.contains(&(grant, GrantState::Ended)));
    let end = GrantEndSeen {
        grant: ran_out,
        cause: EndCause::RanOut,
        ended_at: None,
        ended_by: None,
    };
    assert!(shown.ends.contains(&end));

    let state = shown
        .grants
        .iter()
        .find(|(g, _)| g.id == standing)
        .map(|(_, s)| *s);
    assert_eq!(state, Some(GrantState::Standing));
    assert!(
        shown.ends.iter().all(|e| e.grant != standing),
        "a standing Grant has no end"
    );
}

/// A Grant taken back on one machine with no root has no signing key, so
/// its end has no act: it is shown taken back, with no moment and nobody.
#[test]
fn unsigned_taken_back_grant_shows_no_moment_and_nobody() {
    let mut gate = open_gate();
    let member = let_in(&mut gate, "member", 1_100);
    let taken = give(&mut gate, member, GrantKind::Ordinary, 1_200);
    let back = TakeBack { grant: taken };
    done(call(&mut gate, "take back", TAKE_BACK, &back, 1_300));

    assert!(gate.folded.grant.end_of(&taken).unwrap().by.is_none());
    assert_eq!(
        gate.folded.grant.end_of(&taken).unwrap().cause,
        EndCause::TakenBack
    );

    let shown = show(&mut gate, 1_400);
    let state = shown
        .grants
        .iter()
        .find(|(g, _)| g.id == taken)
        .map(|(_, s)| *s);
    assert_eq!(state, Some(GrantState::Ended));
    let end = GrantEndSeen {
        grant: taken,
        cause: EndCause::TakenBack,
        ended_at: None,
        ended_by: None,
    };
    assert!(shown.ends.contains(&end));
}
