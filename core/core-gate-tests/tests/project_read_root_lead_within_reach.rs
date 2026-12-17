//! `project.read_root_lead` through a real Gate (row project-read-root-lead-within-reach): the
//! standing lead of the vault's root project, read by a caller who holds no `ProjectId`. Within
//! the caller's reach it is the root's own lead: never a sub-project's, and never the Owner, a
//! board member or a member standing in for a lead that is not named. Beyond the caller's reach
//! it is `None`, the very bytes of a root with no lead.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, powers};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::part_a::project::{
    CardProposal, DRAFT_REVISION, Nothing, PROPOSE, READ_ROOT_LEAD, REVISE, Revised, START,
    StartInput, Started,
};
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_grant::{GrantKind, Reach, fold::Give};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind, Presented};
use core_project::moves::NewCard;
use core_project::{CardId, ProjectId, Revision, SignedRevision, Slice};
use core_rows::scope::{Moment, Place};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;

const P: Purpose = Purpose::new("test.project_read_root_lead");

fn id(what: &str) -> Id {
    Id::of(P, &[what.as_bytes()])
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

/// A person of the vault besides the Owner, who proves each call with their own device's key.
struct Member {
    id: PersonId,
    device: Keystore,
    key: KeyHandle,
}

/// Who calls: the Owner on this machine's key, or a member on their own device's key.
#[derive(Clone, Copy)]
enum By<'a> {
    Owner,
    Member(&'a Member),
}

/// A vault of start A: the Owner's own machine with the Owner's key, its root newly born.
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

fn owner_of(gate: &Gate) -> PersonId {
    gate.folded.people.first_person().expect("the first person")
}

fn root_of(gate: &Gate) -> ProjectId {
    core_project::read::root_project(&gate.store.snapshot()).expect("the root project")
}

/// The lead a project's standing seats name, read from the store with no reach applied.
fn lead_of(gate: &Gate, project: ProjectId) -> Option<PersonId> {
    core_project::read_seats(&gate.store.snapshot(), &project).and_then(|seats| seats.lead)
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("the bytes of the form")
}

/// The output of an act that was done; any other answer fails the test.
fn done(answer: CallAnswer) -> Vec<u8> {
    let CallAnswer::Done { output, .. } = answer else {
        panic!("expected done: {answer:?}")
    };
    output
}

/// `verb` called with `args` at `place` at the time `ms`, proved by `by`.
fn call(
    gate: &mut Gate,
    by: By,
    ms: u64,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallAnswer {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let from = gate
        .tables
        .verbs
        .get(&verb)
        .expect("a verb of the Gate")
        .decl
        .place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let presented = match by {
        By::Owner => gate
            .present_signing_key(call, at(ms))
            .expect("the Owner's key"),
        By::Member(member) => {
            let message = gate.challenge_for(call, at(ms)).message();
            let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
            let signature = member.device.sign(&member.key, purpose, &message).unwrap();
            let key = member.device.public(&member.key).unwrap();
            Presented::Key { key, signature }
        }
    };
    let req = CallReq {
        call,
        verb,
        input,
        presented,
        for_whom: None,
        place,
    };
    gate.call(req, at(ms))
}

/// A person invited by link who joins on their own device's key. They hold no Grant yet.
fn member(gate: &mut Gate, label: &str, ms: u64) -> Member {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let out = done(call(
        gate,
        By::Owner,
        ms,
        Name::new("people.invite"),
        &invite,
        vault_place(),
    ));
    let handed: HandedValue = decode(&out);
    let invited: Invited = decode(&handed.answer);
    let secret = handed
        .value
        .as_slice()
        .try_into()
        .expect("the invitation's secret");
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let join = format!("{label} joins");
    let joined = accept_on_own_proof(
        gate,
        &device,
        &key,
        invited.invitation,
        secret,
        &join,
        vault_place(),
        at(ms + 10),
    );
    done(joined.expect("the invitation is accepted"));
    Member {
        id: invited.person,
        device,
        key,
    }
}

/// The Owner gives `member` the power the core's reads stand on, at `place` and nothing wider.
fn give_read_at(gate: &mut Gate, member: &Member, place: Place, ms: u64) {
    let give = Give {
        holder: Holder::person(member.id),
        role: None,
        powers: [powers::READ].into_iter().collect(),
        reach: Reach::At(place),
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(
        gate,
        By::Owner,
        ms,
        Name::new("grant.give"),
        &give,
        vault_place(),
    ));
}

/// The Owner, on the root's board, names `lead` the root's lead: the next revision of the root's
/// seats, signed on the device that holds the Owner's key (a rooted vault counts no unsigned one).
fn name_root_lead(gate: &mut Gate, lead: PersonId, ms: u64) {
    let root = root_of(gate);
    let mut next: Revision = decode(&done(call(
        gate,
        By::Owner,
        ms,
        DRAFT_REVISION,
        &root,
        vault_place(),
    )));
    next.seats.lead = Some(lead);
    let place = next.place;
    let key = gate.signing_key.expect("the Owner's key");
    let signed = SignedRevision::sign(next, owner_of(gate), &gate.keystore, &key).expect("signed");
    done(call(
        gate,
        By::Owner,
        ms + 10,
        REVISE,
        &Revised::Signed(signed),
        place,
    ));
}

/// The Owner starts a project in the root with `lead` as its lead, its birth signed on the device
/// that holds the Owner's key.
fn start_child(gate: &mut Gate, name: &str, lead: PersonId, ms: u64) -> ProjectId {
    let owner = owner_of(gate);
    let card = NewCard {
        name: name.into(),
        goal: None,
        lead: Some(lead),
        board: vec![owner],
        members: vec![lead],
        parents: vec![root_of(gate)],
        world: id("home world"),
        slice: Slice::default(),
    };
    let proposal = CardProposal {
        card,
        shown_to: owner,
    };
    let card: CardId = decode(&done(call(
        gate,
        By::Owner,
        ms,
        PROPOSE,
        &proposal,
        vault_place(),
    )));
    let row = core_project::moves::card(&gate.store.snapshot(), card).expect("the card");
    let key = gate.signing_key.expect("the Owner's key");
    let birth = core_project::moves::birth_of(&row);
    let signed = SignedRevision::sign(birth, owner, &gate.keystore, &key).expect("signed");
    let start = StartInput {
        card,
        signed: Some(signed),
    };
    let started: Started = decode(&done(call(
        gate,
        By::Owner,
        ms + 10,
        START,
        &start,
        vault_place(),
    )));
    started.project
}

/// `project.read_root_lead` with `Nothing` at `place`: the answer's bytes and the lead they hold.
fn read_root_lead(gate: &mut Gate, by: By, ms: u64, place: Place) -> (Vec<u8>, Option<PersonId>) {
    let bytes = done(call(gate, by, ms, READ_ROOT_LEAD, &Nothing, place));
    let lead = decode(&bytes);
    (bytes, lead)
}

/// 1. The root's lead is Bob and a project in the root is led by Carol: a fresh reader whose reach
/// covers the root, holding no `ProjectId`, reads Bob; never Carol, never the Owner.
#[test]
fn a_reader_in_reach_reads_the_roots_own_lead_never_a_child_projects() {
    let mut gate = open_gate();
    let owner = owner_of(&gate);
    let bob = member(&mut gate, "Bob", 2_000);
    let carol = member(&mut gate, "Carol", 2_100);
    let reader = member(&mut gate, "Reader", 2_200);
    give_read_at(&mut gate, &reader, vault_place(), 2_300);
    name_root_lead(&mut gate, bob.id, 3_000);
    let garden = start_child(&mut gate, "garden", carol.id, 3_100);
    assert_eq!(
        lead_of(&gate, root_of(&gate)),
        Some(bob.id),
        "the root's standing lead"
    );
    assert_eq!(
        lead_of(&gate, garden),
        Some(carol.id),
        "the child project's standing lead"
    );
    let (_, lead) = read_root_lead(&mut gate, By::Member(&reader), 4_000, vault_place());
    assert_eq!(
        lead,
        Some(bob.id),
        "the root's own lead, read with no ProjectId"
    );
    assert_ne!(lead, Some(carol.id), "never the child project's lead");
    assert_ne!(lead, Some(owner), "never the Owner");
    let (_, by_the_owner) = read_root_lead(&mut gate, By::Owner, 4_100, vault_place());
    assert_eq!(by_the_owner, Some(bob.id), "the Owner reads the same lead");
}

/// 2. A newly born root names no lead though the Owner sits on its board and in it, and a project
/// in the root has a lead: the read is `None` for the Owner and for a reader in reach.
#[test]
fn a_root_with_no_standing_lead_reads_none_never_the_owner_or_a_board_member() {
    let mut gate = open_gate();
    let owner = owner_of(&gate);
    let bob = member(&mut gate, "Bob", 2_000);
    let reader = member(&mut gate, "Reader", 2_100);
    give_read_at(&mut gate, &reader, vault_place(), 2_200);
    let garden = start_child(&mut gate, "garden", bob.id, 3_000);
    assert_eq!(
        lead_of(&gate, garden),
        Some(bob.id),
        "a project in the root has a lead"
    );
    let root = root_of(&gate);
    let seats = core_project::read_seats(&gate.store.snapshot(), &root).expect("the root's seats");
    assert_eq!(seats.lead, None, "the newly born root has no lead");
    assert!(
        seats.board.contains(&owner),
        "the Owner sits on the root's board"
    );
    assert!(
        seats.members.contains(&owner),
        "the Owner is a member of the root"
    );
    let no_lead = postcard::to_allocvec(&None::<PersonId>).unwrap();
    for (ms, by) in [(4_000, By::Owner), (4_100, By::Member(&reader))] {
        let (bytes, lead) = read_root_lead(&mut gate, by, ms, vault_place());
        assert_eq!(
            lead, None,
            "no Owner, board member or child project's lead stands in"
        );
        assert_eq!(bytes, no_lead, "the bytes of no lead");
    }
}

/// 3. A reader whose reach does not cover the root's place reads `None` though the root has a
/// lead: the very bytes of a root with no lead, the same before and after the lead is named.
#[test]
fn a_reader_beyond_reach_reads_none_with_the_very_bytes_of_no_lead() {
    let mut gate = open_gate();
    let bob = member(&mut gate, "Bob", 2_000);
    let reader = member(&mut gate, "Reader", 2_100);
    let outsider = member(&mut gate, "Outsider", 2_200);
    let elsewhere = Place::whole_world(id("another world"));
    give_read_at(&mut gate, &reader, vault_place(), 2_300);
    give_read_at(&mut gate, &outsider, elsewhere, 2_400);
    let (no_lead, lead) = read_root_lead(&mut gate, By::Member(&reader), 2_500, vault_place());
    assert_eq!(lead, None, "the newly born root has no lead");
    let (before, _) = read_root_lead(&mut gate, By::Member(&outsider), 2_600, elsewhere);
    name_root_lead(&mut gate, bob.id, 3_000);
    let (within, lead) = read_root_lead(&mut gate, By::Member(&reader), 4_000, vault_place());
    assert_eq!(lead, Some(bob.id), "within reach the root's lead is read");
    let (beyond, lead) = read_root_lead(&mut gate, By::Member(&outsider), 4_100, elsewhere);
    assert_eq!(lead, None, "beyond reach no lead is read");
    assert_eq!(beyond, no_lead, "the very bytes of a root with no lead");
    assert_eq!(
        beyond, before,
        "naming the lead changed nothing the outsider reads"
    );
    assert_ne!(beyond, within, "within reach the answer differs");
}

/// 4. Every form a core verb names is walked once and no other, the verb's two among them as the
/// types its body reads and answers; its answer goes through postcard and back unchanged.
#[test]
fn the_forms_are_walked_once_and_the_root_lead_round_trips() {
    let verbs = core_gate_bodies::core_body::all();
    let named: BTreeSet<Name> = verbs
        .iter()
        .flat_map(|v| [v.decl.input.clone(), v.decl.output.clone()])
        .collect();
    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    assert_eq!(
        walked.twice(),
        Vec::<Name>::new(),
        "no form is walked twice"
    );
    assert_eq!(
        walked.names(),
        named,
        "every form a core verb names is walked, and no other"
    );
    let decl = &verbs
        .iter()
        .find(|v| v.decl.name == READ_ROOT_LEAD)
        .expect("declared")
        .decl;
    assert_eq!(decl.input, Name::new("project.nothing"));
    assert_eq!(decl.output, Name::new("project.root_lead"));
    assert_eq!(decl.power, powers::READ, "the power of project.read_seats");
    assert!(!decl.is_write(), "a read");
    let form = |name: &Name| {
        walked
            .0
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, how)| how.clone())
    };
    assert_eq!(
        form(&decl.input),
        Some(Walked::Form(std::any::type_name::<Nothing>()))
    );
    let lead_form = Walked::Form(std::any::type_name::<Option<PersonId>>());
    assert_eq!(form(&decl.output), Some(lead_form));
    assert_eq!(
        postcard::to_allocvec(&Nothing).unwrap(),
        Vec::<u8>::new(),
        "only the frame"
    );
    for lead in [None, Some(PersonId(id("a lead")))] {
        let bytes = postcard::to_allocvec(&lead).unwrap();
        assert_eq!(
            decode::<Option<PersonId>>(&bytes),
            lead,
            "{lead:?} goes and comes back"
        );
    }
}
