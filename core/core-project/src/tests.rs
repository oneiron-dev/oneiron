//! Project's tests, through stores in memory as the Gate would apply the batches: one per invariant
//! testable here (PJ-1 to PJ-7), the graph, and the trial points.

use crate::fold::Handed;
use crate::graph::{Link, Links, chain_from_links, check_no_cycle};
use crate::moves::*;
use crate::read::*;
use crate::revision::*;
use crate::*;
use core_base::fingerprint::{Id, Purpose};
use core_grant::{GrantPart, RoleTable};
use core_rows::memory::{EntityId, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_base::register::{Name, Refusal, RegisterBuilder};
use core_rows::scope::{Axis, Moment, Place};
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore};
use core_rows::store::{Batch, Change, Draft, RowKey, Stamp};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::{BTreeMap, BTreeSet};

mod fold_unfolded;
mod slice_order;

const P: Purpose = Purpose::new("test.project");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn person(s: &str) -> PersonId {
    PersonId::of(&[s.as_bytes()])
}
fn people_of(names: &[&str]) -> Vec<PersonId> {
    let mut v: Vec<PersonId> = names.iter().map(|n| person(n)).collect();
    v.sort();
    v
}
fn world() -> Id {
    id("world")
}
fn vault_place() -> Place {
    Place::whole_world(world())
}

/// One machine: a store in memory and its one write handle, as the Gate holds them.
struct Machine {
    store: Store,
    handle: WriteHandle,
    name: &'static str,
}

impl Machine {
    fn new(name: &'static str) -> Machine {
        let (store, handle) = Store::open_in_memory();
        Machine { store, handle, name }
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn stamp(&self) -> Stamp {
        Stamp { who: id("gate"), when: Moment(1), basis: id("receipt"), machine: id(self.name) }
    }
    fn apply(&mut self, batch: Batch) {
        let stamp = self.stamp();
        self.apply_stamped(batch, &stamp);
    }
    fn apply_stamped(&mut self, batch: Batch, stamp: &Stamp) {
        self.handle.apply(Change::from_batch(batch, stamp)).expect("the batch applies");
    }
}

/// One commit on the first machine, and the same rows, stamp and all, on the others: what the
/// others would hold after Replica carried them.
fn apply_all(machines: &mut [&mut Machine], batch: Batch) {
    let stamp = machines[0].stamp();
    for m in machines.iter_mut() {
        m.apply_stamped(batch.clone(), &stamp);
    }
}

/// The people of the tests, each with a key bound, and Grant's part with ann as the one Owner.
struct Vault {
    keys: Keystore,
    handles: BTreeMap<PersonId, KeyHandle>,
    people: PeoplePart,
    grant: GrantPart,
    roles: Result<RoleTable, Refusal>,
}

impl Vault {
    fn new() -> Vault {
        let mut keys = Keystore::in_memory();
        let mut handles = BTreeMap::new();
        let mut people = PeoplePart::default();
        let all = [("ann", PersonKind::Human), ("bob", PersonKind::Human), ("cat", PersonKind::Human), ("mia", PersonKind::Human),
            ("nia", PersonKind::Human), ("dan", PersonKind::Human), ("eve", PersonKind::Human), ("lou", PersonKind::Agent)];
        for (name, kind) in all {
            let p = person(name);
            people.admit(p, kind);
            let h = keys.generate();
            people.bind_key(p, keys.public(&h).expect("the key was just made"));
            handles.insert(p, h);
        }
        let (grant, _) = core_grant::rows::first_commit(person("ann"), Vec::new(), [0; 32], &vault_place(), id("first"), &people)
            .expect("the first Grants");
        let roles = RoleTable::read(&core_grant::default_role_table());
        Vault { keys, handles, people, grant, roles }
    }
    fn handed(&self) -> Handed<'_> {
        Handed::from_grant(&self.people, &self.grant, true)
    }
    fn sign(&self, body: Revision, who: &str) -> SignedRevision {
        let p = person(who);
        SignedRevision::sign(body, p, &self.keys, &self.handles[&p]).expect("the keystore holds the key")
    }
    fn start_values(&self) -> StartValues<'_> {
        StartValues { grant: &self.grant, role_table: self.roles.as_ref(), now: Moment(4) }
    }
}

/// A rooted vault: the first commit, then the rooting's seal of the root project by ann.
fn rooted(v: &Vault, machines: &mut [&mut Machine]) -> ProjectId {
    let (root, batch) = first_commit(&machines[0].view(), person("ann"), PersonKind::Human, vault_place(), Moment(1)).expect("the first commit");
    apply_all(machines, batch);
    let body = draft_seal(&machines[0].view(), root, Moment(2), &v.handed()).expect("a seal's draft");
    let batch = seal(&machines[0].view(), &v.sign(body, "ann"), &v.handed()).expect("the rooting seals the root");
    apply_all(machines, batch);
    root
}

fn plan(name: &str, parents: &[ProjectId], lead: Option<&str>, board: &[&str], members: &[&str]) -> NewCard {
    NewCard {
        name: name.to_string(),
        goal: None,
        lead: lead.map(person),
        board: people_of(board),
        members: people_of(members),
        parents: parents.to_vec(),
        world: world(),
        slice: Slice::whole(),
    }
}

/// Ann proposes a card for herself and confirms it.
fn start(v: &Vault, machines: &mut [&mut Machine], card_plan: NewCard) -> ProjectId {
    let (card_id, batch) = propose(&machines[0].view(), card_plan, person("ann"), person("ann"), false, &v.people, Moment(3)).expect("ann proposes");
    apply_all(machines, batch);
    let view = machines[0].view();
    let birth = v.sign(birth_of(&card(&view, card_id).expect("the card")), "ann");
    let done = confirm(&view, card_id, &birth, &v.start_values(), &v.handed()).expect("ann confirms");
    apply_all(machines, done.batch);
    done.project
}

/// A change drafted on `m` from the revision in force, edited, signed by `who`.
fn change(v: &Vault, m: &Machine, project: ProjectId, who: &str, edit: impl FnOnce(&mut Revision)) -> SignedRevision {
    let mut body = draft_change(&m.view(), project, Moment(10)).expect("a change's draft");
    edit(&mut body);
    body.seats = normalized(&body.seats);
    v.sign(body, who)
}

fn powers_slice(powers: &[Name]) -> Slice {
    Slice { places: None, powers: Some(powers.iter().cloned().collect()) }
}

// ---------------------------------------------------------------------------------------------

#[test]
fn the_table_invariants_words_kinds_and_purposes_are_declared_once() {
    assert!(PROJECT_LIFE.faults(INVARIANTS).is_empty());
    let kept: BTreeSet<&str> = PROJECT_LIFE.rows.iter().flat_map(|r| r.keeps.iter().copied()).collect();
    for i in INVARIANTS {
        assert!(kept.contains(i.id), "{} is kept by a row of the table", i.id);
    }
    let project = Name::new("project");
    let mut w = RegisterBuilder::new("word");
    for word in words() {
        assert!(word.is_under(&project));
        w.declare(&project, word, ()).expect("each word once");
    }
    let mut k = RegisterBuilder::new("kind");
    for d in kinds() {
        assert!(d.name.is_under(&project));
        assert!(d.table.is_under(&project) || d.table == core_rows::memory::TABLE_ENTITY);
        k.declare(&project, d.name, ()).expect("each kind once");
    }
    let mut all: Vec<(&str, Purpose)> = purposes().into_iter().map(|p| ("project", p)).collect();
    all.extend(core_secret::purposes().into_iter().map(|p| ("secret", p)));
    all.extend([("people", PersonId::PURPOSE), ("memory", EntityId::PURPOSE)]);
    core_base::fingerprint::check_purposes_distinct(&all).expect("no purpose declared twice");
}

#[test]
fn pj_6_the_vault_is_the_root_project_from_its_first_commit() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let (root, batch) = first_commit(&m.view(), person("ann"), PersonKind::Human, vault_place(), Moment(1)).expect("the first commit");
    m.apply(batch.and(core_people::person::first_person(person("ann"), PersonKind::Human, "ann", vault_place())));
    assert_eq!(root_project(&m.view()), Some(root));
    let seats = read_seats(&m.view(), &root).expect("the root is in force from the first commit");
    assert_eq!(seats, Seats { lead: None, board: vec![person("ann")], members: vec![person("ann")], parents: Vec::new() });
    assert_eq!(parent_chain(&m.view(), root).expect("the root's chain"), ParentChain::alone(vault_place()));
    assert_eq!(roster(&m.view(), root).expect("a roster").of, home_room_of(root));
    // The first commit cannot be written twice.
    let (_, again) = first_commit(&m.view(), person("ann"), PersonKind::Human, vault_place(), Moment(5)).expect("a batch");
    let stamp = m.stamp();
    assert!(m.handle.apply(Change::from_batch(again, &stamp)).is_err());

    // The birth is unsigned: it counts with no root, and not once the vault is rooted, until the
    // rooting's seal brings the history in.
    let from_rows = core_people::person::part_from_rows(&m.view());
    let unrooted = Handed::new(&from_rows, [person("ann")], false);
    m.apply(refresh(&m.view(), root, &unrooted).expect("a refresh"));
    assert_eq!(read_seats(&m.view(), &root), Some(seats.clone()), "with no root, the rows of this one machine stand in");
    m.apply(refresh(&m.view(), root, &v.handed()).expect("a refresh"));
    assert_eq!(read_seats(&m.view(), &root), None, "an unsigned history counts only with no root");
    let body = draft_seal(&m.view(), root, Moment(2), &v.handed()).expect("drafted from the unsigned history");
    let sealed = v.sign(body, "ann");
    assert_eq!(seal(&m.view(), &v.sign(draft_seal(&m.view(), root, Moment(2), &v.handed()).unwrap(), "bob"), &v.handed()).unwrap_err().word, words::SEAL_OWNER_ONLY);
    m.apply(seal(&m.view(), &sealed, &v.handed()).expect("an Owner seals"));
    let f = read_in_force(&m.view(), root).expect("in force again");
    assert_eq!(f.head, Some(sealed.id()));
    assert_eq!(f.seats, seats);
}

#[test]
fn pj_1_a_project_has_one_lead_or_nobody_yet() {
    let v = Vault::new();
    let mut a = Machine::new("a");
    let root = rooted(&v, &mut [&mut a]);
    assert_eq!(read_seats(&a.view(), &root).expect("the root").lead, None, "on a bare node the lead is empty until one is named");
    let name_lead = change(&v, &a, root, "ann", |r| r.seats.lead = Some(person("lou")));
    a.apply(revise(&a.view(), &name_lead, &v.handed()).expect("the board names a lead"));
    assert_eq!(read_seats(&a.view(), &root).expect("the root").lead, Some(person("lou")));

    // Two board revisions that did not see each other name two leads: the meet keeps one or none.
    let x = start(&v, &mut [&mut a], plan("x", &[root], Some("lou"), &["bob", "cat"], &["mia"]));
    let to_eve = change(&v, &a, x, "bob", |r| r.seats.lead = Some(person("eve")));
    let to_dan = change(&v, &a, x, "cat", |r| r.seats.lead = Some(person("dan")));
    for r in [&to_eve, &to_dan] {
        let b = receive(&a.view(), r, &v.handed()).expect("it arrives");
        a.apply(b);
    }
    let f = read_in_force(&a.view(), x).expect("in force");
    assert_eq!(f.state, ProjectState::Forked);
    assert_eq!(f.seats.lead, None, "never two leads: a tie of leads leaves nobody until the board resolves");
}

#[test]
fn pj_2_only_the_board_adds_a_member() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let x = start(&v, &mut [&mut m], plan("x", &[root], Some("lou"), &["bob"], &["mia", "nia"]));

    let add_by_lead = change(&v, &m, x, "lou", |r| r.seats.members.push(person("dan")));
    assert_eq!(revise(&m.view(), &add_by_lead, &v.handed()).unwrap_err().word, words::ONLY_BOARD_ADDS);
    // The same revision arriving from another machine is kept and does not count.
    let b = receive(&m.view(), &add_by_lead, &v.handed()).expect("it arrives");
    m.apply(b);
    let f = read_in_force(&m.view(), x).expect("in force");
    assert!(!f.seats.members.contains(&person("dan")));
    assert!(f.quarantined.contains(&(add_by_lead.id(), words::ONLY_BOARD_ADDS)));

    let remove_by_lead = change(&v, &m, x, "lou", |r| r.seats.members.retain(|p| *p != person("nia")));
    m.apply(revise(&m.view(), &remove_by_lead, &v.handed()).expect("the lead may remove a member, as a narrowing"));
    let board_seat_by_lead = change(&v, &m, x, "lou", |r| r.seats.board.push(person("lou")));
    assert_eq!(revise(&m.view(), &board_seat_by_lead, &v.handed()).unwrap_err().word, words::LEAD_MAY_ONLY_REMOVE);
    let add_by_board = change(&v, &m, x, "bob", |r| r.seats.members.push(person("dan")));
    m.apply(revise(&m.view(), &add_by_board, &v.handed()).expect("the board adds"));
    assert_eq!(read_seats(&m.view(), &x).expect("in force").members, people_of(&["dan", "mia"]));
    let by_nobody = change(&v, &m, x, "eve", |r| r.seats.members.push(person("eve")));
    assert_eq!(revise(&m.view(), &by_nobody, &v.handed()).unwrap_err().word, words::HOLDS_NO_SEAT);
}

#[test]
fn pj_3_a_sub_projects_slice_of_authority_is_no_wider_than_each_parents() {
    use core_decls::grant::powers::{READ, WORK};
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let a = start(&v, &mut [&mut m], NewCard { slice: powers_slice(&[READ, WORK]), ..plan("a", &[root], None, &["bob"], &[]) });
    let b = start(&v, &mut [&mut m], NewCard { slice: powers_slice(&[READ]), ..plan("b", &[root], None, &["cat"], &[]) });

    // A child of both may not hold WORK: b does not.
    let wide = NewCard { slice: powers_slice(&[READ, WORK]), ..plan("wide", &[a, b], None, &["bob"], &[]) };
    let (card_id, batch) = propose(&m.view(), wide, person("ann"), person("ann"), false, &v.people, Moment(3)).expect("a card gives nothing");
    m.apply(batch);
    let birth = v.sign(birth_of(&card(&m.view(), card_id).expect("the card")), "ann");
    assert_eq!(confirm(&m.view(), card_id, &birth, &v.start_values(), &v.handed()).unwrap_err().word, words::SLICE_WIDER);
    let c = start(&v, &mut [&mut m], NewCard { slice: powers_slice(&[READ]), ..plan("c", &[a, b], None, &["bob"], &[]) });
    assert_eq!(effective_slice(&m.view(), c).expect("c's slice").powers, Some([READ].into_iter().collect()));

    // The child cannot widen itself past a parent.
    let widen = change(&v, &m, c, "bob", |r| r.slice = powers_slice(&[READ, WORK]));
    assert_eq!(revise(&m.view(), &widen, &v.handed()).unwrap_err().word, words::SLICE_WIDER);
    // A parent's narrowing removes the child's authority and never widens it.
    let narrow = change(&v, &m, b, "cat", |r| r.slice = powers_slice(&[]));
    m.apply(revise(&m.view(), &narrow, &v.handed()).expect("a parent narrows"));
    assert!(effective_slice(&m.view(), c).expect("c's slice").is_empty());
    assert_eq!(read_in_force(&m.view(), c).expect("c").slice, powers_slice(&[READ]), "the child's own slice is unchanged");
}

#[test]
fn pj_4_the_boards_revision_outranks_the_leads_and_a_tie_widens_nothing() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let x = start(&v, &mut [&mut m], plan("x", &[root], Some("lou"), &["bob", "cat"], &["mia", "nia"]));
    let anchor = read_in_force(&m.view(), x).expect("in force").head.expect("a head");
    // Three revisions of the same state, none seeing the others.
    let by_lead = change(&v, &m, x, "lou", |r| r.seats.members.retain(|p| *p != person("mia")));
    let by_bob = change(&v, &m, x, "bob", |r| r.seats.members.push(person("dan")));
    let by_cat = change(&v, &m, x, "cat", |r| {
        r.seats.members.retain(|p| *p != person("nia"));
        r.seats.members.push(person("eve"));
    });
    for r in [&by_lead, &by_bob] {
        let b = receive(&m.view(), r, &v.handed()).expect("it arrives");
        m.apply(b);
    }
    let f = read_in_force(&m.view(), x).expect("in force");
    assert_eq!((f.state, f.head), (ProjectState::Started, Some(by_bob.id())), "the board's revision outranks the lead's");
    assert_eq!(f.seats.members, people_of(&["dan", "mia", "nia"]));

    let b = receive(&m.view(), &by_cat, &v.handed()).expect("it arrives");
    m.apply(b);
    let f = read_in_force(&m.view(), x).expect("in force");
    assert_eq!((f.state, f.head), (ProjectState::Forked, None), "two board revisions tie");
    assert!(f.seats.members.is_empty(), "the meet keeps only the shared seats: no add installs, every removal holds");
    assert_eq!(f.seats.board, people_of(&["bob", "cat"]));
    assert_eq!(f.fork.as_ref().expect("a fork").anchor, Some(anchor));
    assert_eq!(revise(&m.view(), &by_bob, &v.handed()).unwrap_err().word, words::FORKED, "a forked project takes no change");

    // The board resolves: it names the anchor and every branch, and its state is in force.
    let fork = f.fork.clone().expect("a fork");
    let body = Revision {
        project: x,
        kind: RevisionKind::Resolution { seen: fork.branches.iter().copied().collect() },
        follows: fork.anchor,
        seats: Seats { members: people_of(&["dan", "mia"]), ..f.seats },
        goal: f.goal,
        home_room: f.home_room,
        place: f.place,
        slice: f.slice,
        at: Moment(11),
    };
    let resolution = v.sign(body.clone(), "bob");
    let mut partial = body.clone();
    partial.kind = RevisionKind::Resolution { seen: [by_bob.id()].into_iter().collect() };
    assert_eq!(resolve(&m.view(), &v.sign(partial, "bob"), &v.handed()).unwrap_err().word, words::RESOLUTION_MUST_SEE_EVERY_BRANCH);
    assert_eq!(resolve(&m.view(), &v.sign(body.clone(), "lou"), &v.handed()).unwrap_err().word, words::RESOLUTION_BOARD_ONLY);
    let other = v.sign(Revision { seats: Seats { members: people_of(&["eve"]), ..body.seats.clone() }, ..body.clone() }, "cat");
    m.apply(resolve(&m.view(), &resolution, &v.handed()).expect("the board resolves"));
    let f = read_in_force(&m.view(), x).expect("in force");
    assert_eq!((f.state, f.head), (ProjectState::Started, Some(resolution.id())));
    assert_eq!(f.seats.members, people_of(&["dan", "mia"]));

    // A second resolution that did not see the first: the two settle nothing.
    let b = receive(&m.view(), &other, &v.handed()).expect("it arrives");
    m.apply(b);
    assert_eq!(read_in_force(&m.view(), x).expect("in force").state, ProjectState::Forked);
    // An Owner's seal settles it.
    let sealed = v.sign(draft_seal(&m.view(), x, Moment(12), &v.handed()).expect("a seal's draft"), "ann");
    m.apply(seal(&m.view(), &sealed, &v.handed()).expect("the Owner seals"));
    assert_eq!(read_in_force(&m.view(), x).expect("in force").head, Some(sealed.id()));
}

#[test]
fn pj_4_two_revisions_made_at_once_on_two_machines_give_the_same_revision_in_force_on_both() {
    let v = Vault::new();
    let mut a = Machine::new("a");
    let mut b = Machine::new("b");
    let root = rooted(&v, &mut [&mut a, &mut b]);
    let x = start(&v, &mut [&mut a, &mut b], plan("x", &[root], Some("lou"), &["bob", "cat"], &["mia", "nia"]));
    let y = start(&v, &mut [&mut a, &mut b], plan("y", &[root], Some("lou"), &["bob"], &["mia", "nia"]));
    assert_eq!(read_in_force(&a.view(), x), read_in_force(&b.view(), x));

    // x: two board revisions at once. y: the lead's on one machine, the board's on the other.
    let x_on_a = change(&v, &a, x, "bob", |r| r.seats.members.push(person("dan")));
    let x_on_b = change(&v, &b, x, "cat", |r| {
        r.seats.members.retain(|p| *p != person("nia"));
        r.seats.lead = Some(person("eve"));
    });
    let y_on_a = change(&v, &a, y, "lou", |r| r.seats.members.retain(|p| *p != person("mia")));
    let y_on_b = change(&v, &b, y, "bob", |r| r.seats.members.push(person("dan")));
    for r in [&x_on_a, &y_on_a] {
        let batch = revise(&a.view(), r, &v.handed()).expect("a revises");
        a.apply(batch);
    }
    for r in [&x_on_b, &y_on_b] {
        let batch = revise(&b.view(), r, &v.handed()).expect("b revises");
        b.apply(batch);
    }
    // Each machine takes in the other's, in the other order.
    for r in [&y_on_b, &x_on_b] {
        let batch = receive(&a.view(), r, &v.handed()).expect("it arrives at a");
        a.apply(batch);
    }
    for r in [&x_on_a, &y_on_a] {
        let batch = receive(&b.view(), r, &v.handed()).expect("it arrives at b");
        b.apply(batch);
    }
    let (xa, xb) = (read_in_force(&a.view(), x).expect("x on a"), read_in_force(&b.view(), x).expect("x on b"));
    assert_eq!(xa, xb, "whichever arrives first, the same state in force");
    assert_eq!((xa.state, xa.head, xa.seats.lead), (ProjectState::Forked, None, None));
    assert_eq!(xa.seats.members, people_of(&["mia"]));
    let (ya, yb) = (read_in_force(&a.view(), y).expect("y on a"), read_in_force(&b.view(), y).expect("y on b"));
    assert_eq!(ya, yb);
    assert_eq!(ya.head, Some(y_on_b.id()), "the board's revision is in force on both");
    assert_eq!(ya.seats.members, people_of(&["dan", "mia", "nia"]));
}

#[test]
fn pj_5_no_tap_no_project_and_a_confirm_sent_twice_makes_one_project() {
    let v = Vault::new();
    let mut a = Machine::new("a");
    let mut b = Machine::new("b");
    let root = rooted(&v, &mut [&mut a, &mut b]);
    let (card_id, batch) = propose(&a.view(), plan("x", &[root], None, &["ann"], &["mia"]), person("ann"), person("ann"), false, &v.people, Moment(3))
        .expect("ann proposes");
    apply_all(&mut [&mut a, &mut b], batch);
    let project = project_of_card(card_id);
    assert_eq!(read_seats(&a.view(), &project), None, "no tap, no project");
    assert!(!links(&a.view()).contains_key(&project));

    let not_asked = propose(&a.view(), plan("y", &[root], None, &["ann"], &[]), person("ann"), person("lou"), false, &v.people, Moment(3));
    assert_eq!(not_asked.unwrap_err().word, words::PROPOSER_NOT_ASKED);
    let c = card(&a.view(), card_id).expect("the card");
    let by_bob = v.sign(birth_of(&c), "bob");
    assert_eq!(confirm(&a.view(), card_id, &by_bob, &v.start_values(), &v.handed()).unwrap_err().word, words::NOT_SHOWN_TO);

    // The same confirm on two machines at once: the same bytes, one revision, one project.
    let birth = v.sign(birth_of(&c), "ann");
    assert_eq!(birth, v.sign(birth_of(&c), "ann"), "the birth is made from the card alone and signed the same way");
    let on_a = confirm(&a.view(), card_id, &birth, &v.start_values(), &v.handed()).expect("confirmed on a");
    let on_b = confirm(&b.view(), card_id, &birth, &v.start_values(), &v.handed()).expect("confirmed on b");
    assert_eq!((on_a.project, on_b.project), (project, project));
    a.apply(on_a.batch);
    b.apply(on_b.batch);
    let again = confirm(&a.view(), card_id, &birth, &v.start_values(), &v.handed()).expect("sent again");
    assert_eq!(again.project, project);
    assert!(again.batch.is_empty(), "a confirm sent again writes nothing");
    assert!(receive(&a.view(), &birth, &v.handed()).expect("it arrives").is_empty());
    let f = read_in_force(&a.view(), project).expect("started");
    assert_eq!((f.state, f.head), (ProjectState::Started, Some(birth.id())));
    assert_eq!(read_in_force(&b.view(), project), Some(f));

    // Starting a project is Grant's judgement: bob holds no Grant to start one.
    let (bobs, batch) = propose(&a.view(), plan("z", &[root], None, &["bob"], &[]), person("bob"), person("bob"), false, &v.people, Moment(3))
        .expect("bob proposes for himself");
    a.apply(batch);
    let birth = v.sign(birth_of(&card(&a.view(), bobs).expect("the card")), "bob");
    assert_eq!(confirm(&a.view(), bobs, &birth, &v.start_values(), &v.handed()).unwrap_err().word, core_grant::words::MISSING_POWER);
}

// Guards against a resolution installing unchecked parents or a wider slice.
#[test]
fn a_resolution_cannot_widen_past_a_parent_or_move_to_an_unknown_parent() {
    use core_decls::grant::powers::{READ, WORK};
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let a = start(&v, &mut [&mut m], NewCard { slice: powers_slice(&[READ]), ..plan("a", &[root], None, &["ann"], &[]) });
    let x = start(&v, &mut [&mut m], NewCard { slice: powers_slice(&[READ]), ..plan("x", &[a], Some("lou"), &["bob", "cat"], &["mia", "nia"]) });
    let by_bob = change(&v, &m, x, "bob", |r| r.seats.members.push(person("dan")));
    let by_cat = change(&v, &m, x, "cat", |r| {
        r.seats.members.retain(|p| *p != person("nia"));
        r.seats.members.push(person("eve"));
    });
    for r in [&by_bob, &by_cat] {
        let b = receive(&m.view(), r, &v.handed()).expect("it arrives");
        m.apply(b);
    }
    let f = read_in_force(&m.view(), x).expect("in force");
    assert_eq!(f.state, ProjectState::Forked);
    let fork = f.fork.clone().expect("a fork");
    let body = Revision {
        project: x,
        kind: RevisionKind::Resolution { seen: fork.branches.iter().copied().collect() },
        follows: fork.anchor,
        seats: f.seats.clone(),
        goal: f.goal.clone(),
        home_room: f.home_room,
        place: f.place,
        slice: powers_slice(&[READ, WORK]),
        at: Moment(11),
    };
    assert_eq!(resolve(&m.view(), &v.sign(body.clone(), "bob"), &v.handed()).unwrap_err().word, words::SLICE_WIDER);
    let mut moved = body;
    moved.slice = f.slice.clone();
    moved.seats.parents = vec![ProjectId::of(&[b"no such parent"])];
    assert_eq!(resolve(&m.view(), &v.sign(moved, "bob"), &v.handed()).unwrap_err().word, words::UNKNOWN_PROJECT);
}

#[test]
fn pj_7_a_projects_signed_history_outlives_its_row() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let x = start(&v, &mut [&mut m], plan("x", &[root], Some("lou"), &["bob"], &["mia"]));
    let r = change(&v, &m, x, "bob", |r| r.seats.members.push(person("dan")));
    m.apply(revise(&m.view(), &r, &v.handed()).expect("the board adds"));
    let held = history(&m.view(), x).len();
    let cx = WriteContext { writer: Writer { id: person("ann").0, class: WriterClass::Human }, at: Moment(20) };
    // Torn down: Memory's delete of the project's row, with this machine's state in force.
    let row = RowKey::by_id(TABLE_ENTITY, x.0);
    let gone = core_memory::delete(&m.view(), &cx, &row, core_memory::DeleteCause::Asked);
    m.apply(gone.expect("torn down").delete(in_force_key(x)));
    assert!(core_rows::memory::read_entity(&m.view(), &EntityId(x.0)).is_none(), "the row is gone");
    assert_eq!(history(&m.view(), x).len(), held, "the signed history is kept");
    assert_eq!(read_seats(&m.view(), &x), None);
    // A revision that arrives later is kept with the history and gives the torn-down project nothing.
    let late = v.sign(Revision { follows: Some(r.id()), seats: Seats { members: people_of(&["dan", "eve", "mia"]), ..r.body.seats.clone() }, ..r.body.clone() }, "bob");
    m.apply(receive(&m.view(), &late, &v.handed()).expect("it arrives"));
    assert_eq!(history(&m.view(), x).len(), held + 1);
    assert_eq!(read_seats(&m.view(), &x), None);
}

// Guards against a restore rolling back live signed revision rows.
#[test]
fn a_restore_keeps_live_project_revisions_over_an_images_rows() {
    let revision = kinds().into_iter().find(|k| k.name == KIND_REVISION).expect("the revision kind");
    assert_eq!(revision.over_live, core_rows::store::OverLive::Live);
}

#[test]
fn the_chain_of_parents_holds_every_ancestor_once_at_its_shortest_distance() {
    let p = |s: &str| ProjectId::of(&[s.as_bytes()]);
    let link = |s: &str, parents: &[&str]| (p(s), Link { place: place_of(p(s), world()), parents: parents.iter().map(|q| p(q)).collect() });
    let links: Links = [link("r", &[]), link("a", &["r"]), link("b", &["r"]), link("c", &["a", "b"]), link("d", &["c", "a"])].into_iter().collect();
    let chain = chain_from_links(p("d"), &links).expect("a chain");
    let at = |s: &str| chain.ancestors.iter().find(|(_, pl)| *pl == place_of(p(s), world())).map(|(d, _)| *d);
    assert_eq!(chain.ancestors.len(), 5, "each ancestor once");
    assert_eq!((at("d"), at("a"), at("c"), at("b"), at("r")), (Some(0), Some(1), Some(1), Some(2), Some(2)));
    let mut sorted = chain.ancestors.clone();
    sorted.sort();
    assert_eq!(chain.ancestors, sorted, "ordered by distance, then by place: the same on every machine");
    let reordered: Links = [link("r", &[]), link("a", &["r"]), link("b", &["r"]), link("c", &["b", "a"]), link("d", &["a", "c"])].into_iter().collect();
    assert_eq!(chain_from_links(p("d"), &reordered).expect("a chain"), chain);

    assert_eq!(check_no_cycle(&links, p("a"), &[p("d")]).unwrap_err().word, words::CYCLE);
    assert_eq!(check_no_cycle(&links, p("a"), &[p("a")]).unwrap_err().word, words::CYCLE);
    assert!(check_no_cycle(&links, p("d"), &[p("b")]).is_ok());
    let mut cyclic = links.clone();
    cyclic.insert(p("a"), Link { place: place_of(p("a"), world()), parents: vec![p("d")] });
    assert_eq!(chain_from_links(p("d"), &cyclic).unwrap_err().word, words::CYCLE, "a cycle in force serves no authority");
}

#[test]
fn a_new_link_that_makes_a_cycle_is_refused_and_a_parents_lead_sits_on_the_childs_board() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let a = start(&v, &mut [&mut m], plan("a", &[root], Some("lou"), &["bob"], &[]));
    let c = start(&v, &mut [&mut m], plan("c", &[a], None, &["cat"], &["mia"]));
    let loop_back = change(&v, &m, a, "bob", |r| r.seats.parents = vec![c]);
    assert_eq!(revise(&m.view(), &loop_back, &v.handed()).unwrap_err().word, words::CYCLE);
    let orphan = change(&v, &m, a, "bob", |r| r.seats.parents.clear());
    assert_eq!(revise(&m.view(), &orphan, &v.handed()).unwrap_err().word, words::NO_PARENT);

    // lou leads a and holds no seat of c, yet sits on c's board through its parent.
    let add_by_parents_lead = change(&v, &m, c, "lou", |r| r.seats.members.push(person("dan")));
    m.apply(revise(&m.view(), &add_by_parents_lead, &v.handed()).expect("a parent's lead ranks Board"));
    assert!(read_seats(&m.view(), &c).expect("c").members.contains(&person("dan")));
    assert_eq!(descendants(&m.view(), a), vec![c]);
    let chain = parent_chain(&m.view(), c).expect("c's chain");
    assert_eq!(chain.nearest_first(), vec![place_of(c, world()), place_of(a, world()), vault_place()]);
}

#[test]
fn a_sub_project_is_inside_its_parent_only_along_the_chain() {
    let p = |s: &str| ProjectId::of(&[s.as_bytes()]);
    let in_c = Place { facet: Axis::One(id("f1")), ..place_of(p("c"), world()) };
    let a = place_of(p("a"), world());
    let chain = ParentChain { ancestors: vec![(0, place_of(p("c"), world())), (1, a)] };
    assert!(!in_c.is_inside(&a), "Scope's place alone cannot say it");
    // Through Project's boundary, `Slice::fits_under`, which asks Scope along the chain.
    let slice = |places: &[Place]| Slice { places: Some(places.iter().copied().collect()), powers: None };
    assert!(slice(&[in_c]).fits_under(&slice(&[a]), &chain));
    assert!(!slice(&[in_c]).fits_under(&slice(&[place_of(p("other"), world())]), &chain));
    assert!(!slice(&[in_c]).fits_under(&slice(&[Place { facet: Axis::One(id("f2")), ..a }]), &chain));
}

/// Card T6 at the slice boundary: a chain proves the descent of its own project and of no other. A
/// slice of an unrelated project does not fit under a parent's along a child's chain, and meets
/// the parent's slice in no place; the child's own slice does.
#[test]
fn t6_an_unrelated_project_cannot_borrow_a_chain() {
    let p = |s: &str| ProjectId::of(&[s.as_bytes()]);
    let slice = |proj: &str| Slice { places: Some([place_of(p(proj), world())].into_iter().collect()), powers: None };
    let chain = ParentChain { ancestors: vec![(0, place_of(p("c"), world())), (1, place_of(p("a"), world()))] };
    let parent = slice("a");
    assert!(slice("c").fits_under(&parent, &chain), "the chain's own project is inside its parent");
    assert!(!slice("stranger").fits_under(&parent, &chain), "an unrelated project borrows nothing");
    assert!(!slice("c").meet(&parent, &chain).is_empty());
    assert!(slice("stranger").meet(&parent, &chain).is_empty());
    assert!(parent.meet(&slice("stranger"), &chain).is_empty());
}

/// The chain's refusals keep the base's order and words (the second reader of run 2): the projects
/// reached are checked by id, and the first that fails refuses, a cycle or a missing link record.
#[test]
fn the_chain_refuses_nearest_first_a_cycle_before_a_missing_parent() {
    let p = |s: &str| ProjectId::of(&[s.as_bytes()]);
    let link = |s: &str, parents: &[&str]| (p(s), Link { place: place_of(p(s), world()), parents: parents.iter().map(|q| p(q)).collect() });
    let first_by_id = |cycle: &str, missing: &str| if p(cycle) < p(missing) { words::CYCLE } else { words::UNKNOWN_PROJECT };
    let self_linked: Links = [link("d", &["missing", "d"])].into_iter().collect();
    assert_eq!(chain_from_links(p("d"), &self_linked).unwrap_err().word, first_by_id("d", "missing"));
    // The reader's mixed case: P -> A, A -> [P, missing].
    let mixed: Links = [link("pp", &["aa"]), link("aa", &["pp", "missing"])].into_iter().collect();
    assert_eq!(chain_from_links(p("pp"), &mixed).unwrap_err().word, first_by_id("aa", "missing"));
    let missing: Links = [link("d", &["missing"])].into_iter().collect();
    assert_eq!(chain_from_links(p("d"), &missing).unwrap_err().why, "a project on the chain has no link record");
    assert_eq!(chain_from_links(p("nobody"), &missing).unwrap_err().why, "a project on the chain has no link record");
}

mod slice_meet_properties {
    use super::*;
    use proptest::prelude::*;

    fn project(n: u8) -> ProjectId {
        ProjectId::of(&[b"slice-meet", &[n]])
    }
    /// A place in the world of the tests: on the project axis one of the projects 0 to 4 (0 is the
    /// chain's own, 1 to 3 its ancestors, 4 a stranger) or the whole; one of two facets or the whole.
    fn place(project_axis: Option<u8>, facet: Option<u8>) -> Place {
        let mut at = Place::whole_world(world());
        at.project = project_axis.map_or(Axis::Whole, |n| Axis::One(project(n).0));
        at.facet = facet.map_or(Axis::Whole, |f| Axis::One(id(if f == 0 { "f1" } else { "f2" })));
        at
    }
    fn chain() -> ParentChain {
        ParentChain { ancestors: (0..4u8).map(|n| (u32::from(n.min(2)), place(Some(n), None))).collect() }
    }
    fn power(n: u8) -> Name {
        [Name::new("project.power_a"), Name::new("project.power_b"), Name::new("project.power_c")][usize::from(n % 3)].clone()
    }
    /// A slice whose places sit on one of `projects` or on the whole project axis.
    fn slice_at(projects: Vec<u8>) -> impl Strategy<Value = Slice> {
        let at = (proptest::sample::select(projects).prop_map(Some).boxed().prop_union(Just(None).boxed()), proptest::option::of(0u8..2));
        let places = proptest::option::of(proptest::collection::btree_set(at.prop_map(|(p, f)| place(p, f)), 0..3));
        let powers = proptest::option::of(proptest::collection::btree_set((0u8..3).prop_map(power), 0..3));
        (places, powers).prop_map(|(places, powers)| Slice { places, powers })
    }

    proptest! {
        // The case that broke the order (own at a parent, one ancestor at the chain's own project,
        // another apart) is rare among these slices: 4,096 draws find it.
        #![proptest_config(ProptestConfig::with_cases(4096))]

        /// The slice in force (`effective_slice`: the project's own, met with each ancestor's) is
        /// the same whatever order the ancestors are met in, so a child of two parents has one
        /// effective axis on every machine.
        #[test]
        fn t6_the_slice_in_force_is_the_same_whatever_order_the_ancestors_are_met_in(
            own in slice_at(vec![0, 1, 2, 3]),
            (ancestors, shuffled) in (slice_at(vec![0, 1]), slice_at(vec![0, 2]), slice_at(vec![0, 3])).prop_flat_map(|(x, y, z)| {
                let all = vec![x, y, z];
                (Just(all.clone()), Just(all).prop_shuffle())
            }),
        ) {
            // `read::effective_slice` is this call on the slices in force; its own slice may name an
            // ancestor, and an ancestor's may name the chain's own project (the second reader's case).
            prop_assert_eq!(own.meet_in_force(&ancestors, &chain()), own.meet_in_force(&shuffled, &chain()));
        }
    }
}

#[test]
fn two_parents_in_different_places_leave_the_child_no_place_that_fits_both() {
    let p = |s: &str| ProjectId::of(&[s.as_bytes()]);
    let at = |proj: &str, facet: &str| Place { facet: Axis::One(id(facet)), ..place_of(p(proj), world()) };
    let slice = |places: &[Place]| Slice { places: Some(places.iter().copied().collect()), powers: None };
    let chain = ParentChain { ancestors: vec![(0, place_of(p("c"), world())), (1, place_of(p("a"), world())), (1, place_of(p("b"), world()))] };
    let (under_a, under_b) = (slice(&[at("a", "f1")]), slice(&[at("b", "f2")]));
    let child = slice(&[at("c", "f1")]);
    assert!(child.fits_under(&under_a, &chain) && !child.fits_under(&under_b, &chain));
    let whole_child = slice(&[place_of(p("c"), world())]);
    assert!(!whole_child.fits_under(&under_a, &chain) && !whole_child.fits_under(&under_b, &chain));
    assert!(under_a.meet(&under_b, &chain).is_empty(), "the meet of the two parents reaches nothing");
    let both = slice(&[at("c", "f1"), at("c", "f2")]);
    assert!(!both.fits_under(&under_a, &chain), "no wider than EACH parent: a place under one parent is wider than the other");
    assert!(slice(&[]).fits_under(&under_a, &chain) && slice(&[]).fits_under(&under_b, &chain));
}

#[test]
fn a_revision_held_but_not_folded_serves_no_authority() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let x = start(&v, &mut [&mut m], plan("x", &[root], None, &["bob"], &["mia"]));
    let r = change(&v, &m, x, "bob", |r| r.seats.members.push(person("dan")));
    m.apply(Batch::new().put(Draft::of(revision_key(x, r.id()), KIND_REVISION, r.body.place, &r)));
    assert_eq!(read_seats(&m.view(), &x), None, "a machine that is behind decides nothing");
    m.apply(refresh(&m.view(), x, &v.handed()).expect("folded again"));
    assert!(read_seats(&m.view(), &x).expect("in force").members.contains(&person("dan")));
}

#[test]
fn a_forged_revision_is_refused_and_one_signed_by_another_key_does_not_count() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let x = start(&v, &mut [&mut m], plan("x", &[root], None, &["bob"], &["mia"]));
    let mut forged = change(&v, &m, x, "bob", |r| r.seats.members.push(person("dan")));
    forged.body.seats.members = people_of(&["dan", "eve", "mia"]);
    assert_eq!(receive(&m.view(), &forged, &v.handed()).unwrap_err().word, words::BAD_SIGNATURE);
    let mut body = draft_change(&m.view(), x, Moment(10)).expect("a draft");
    body.seats.members = people_of(&["eve", "mia"]);
    let misnamed = SignedRevision::sign(body, person("bob"), &v.keys, &v.handles[&person("dan")]).expect("dan's key signs");
    m.apply(receive(&m.view(), &misnamed, &v.handed()).expect("its form holds"));
    let f = read_in_force(&m.view(), x).expect("in force");
    assert!(f.quarantined.contains(&(misnamed.id(), words::KEY_NOT_SIGNERS)));
    assert_eq!(f.seats.members, people_of(&["mia"]));
}

#[test]
fn the_home_rooms_roster_is_the_projects_seats() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let x = start(&v, &mut [&mut m], plan("x", &[root], Some("lou"), &["bob"], &["lou", "mia"]));
    let r = roster(&m.view(), x).expect("a roster");
    assert_eq!(r.of, home_room_of(x));
    assert_eq!(r.members.len(), 3, "each person once");
    let role = |s: &str| r.member(&person(s).0).and_then(|mm| mm.role.clone());
    assert_eq!((role("lou"), role("bob"), role("mia"), role("dan")), (Some(roles::LEAD), Some(roles::BOARD), Some(roles::MEMBER), None));
}

/// The door of start B's rooting (the trial points project-2 and gate-g6-16, `CHOICE[rooting-proof]`):
/// the key that signed People's first admission seals the root project for the person it
/// admitted, who holds no key yet, once, at the rooting; the same key does not seal
/// for anyone else, seals no second time, and makes no other revision count.
#[test]
fn start_b_the_vaults_root_key_seals_the_root_project_for_an_owner_who_holds_no_key() {
    let mut v = Vault::new();
    let ann = person("ann");
    let ann_key = v.keys.public(&v.handles[&ann]).expect("ann's key");
    v.people.unbind_key(&ann_key);
    // Our host's key: a fixture key, unbound from its person, so it speaks for nobody.
    let host = v.handles[&person("nia")].clone();
    let host_key = v.keys.public(&host).expect("our host's key");
    v.people.unbind_key(&host_key);
    let first = core_people::FirstAdmission { act: core_vault::ActId::of(&[b"the rooting"]), root: host_key, person: ann };
    let mut m = Machine::new("one");
    let (root, batch) = first_commit(&m.view(), ann, PersonKind::Human, vault_place(), Moment(1)).expect("the first commit");
    m.apply(batch);

    let body = draft_seal(&m.view(), root, Moment(2), &v.handed()).expect("a seal's draft");
    let by_root = SignedRevision::sign(body.clone(), ann, &v.keys, &host).expect("our host's key signs");
    let refused = seal(&m.view(), &by_root, &v.handed()).expect_err("without the first admission handed in, the key speaks for nobody");
    assert_eq!(refused.word, words::KEY_NOT_SIGNERS);
    let for_bob = SignedRevision::sign(body, person("bob"), &v.keys, &host).expect("signed");
    let handed = v.handed().with_rooting(core_people::Rooting::Hosted { host: host_key }, Some(first));
    assert_eq!(seal(&m.view(), &for_bob, &handed).expect_err("bob is no Owner").word, words::KEY_NOT_SIGNERS);
    let mut for_another_owner = v.handed().with_rooting(core_people::Rooting::Hosted { host: host_key }, Some(first));
    for_another_owner.owners.persons.insert(person("bob"));
    assert_eq!(seal(&m.view(), &for_bob, &for_another_owner).expect_err("bob is an Owner the rooting does not name").word, words::KEY_NOT_SIGNERS);

    m.apply(seal(&m.view(), &by_root, &handed).expect("the root seals for the Owner"));
    let f = read_in_force(&m.view(), root).expect("the root project stands");
    assert!(f.seats.board.contains(&ann) && f.seats.parents.is_empty());
    m.apply(refresh(&m.view(), root, &handed).expect("folded again"));
    assert!(read_in_force(&m.view(), root).is_some(), "a later fold handed the same root keeps it");
    let again = draft_seal(&m.view(), root, Moment(3), &handed).expect("a second seal's draft");
    assert!(matches!(&again.kind, RevisionKind::Seal { seen } if seen.contains(&by_root.id())));
    let second = SignedRevision::sign(again, ann, &v.keys, &host).expect("signed");
    assert_eq!(seal(&m.view(), &second, &handed).expect_err("the root seals once, at the rooting").word, words::KEY_NOT_SIGNERS);

    let mut next = draft_change(&m.view(), root, Moment(3)).expect("a change's draft");
    next.seats.members.push(person("bob"));
    next.seats = normalized(&next.seats);
    let change = SignedRevision::sign(next, ann, &v.keys, &host).expect("signed");
    assert_eq!(crate::fold::signer_of(&change, &handed).expect_err("the root seals, nothing more").word, words::KEY_NOT_SIGNERS);
}

/// Property PJ4 (H2): a record cannot remain live once the person it depends on is out; it stays
/// as history. A board member's revision counts while they are in; once they are put out the fold
/// drops it and what it changed, and its row is still held.
#[test]
fn pj4_a_revision_stops_counting_once_its_signer_is_put_out_and_stays_as_history() {
    let mut v = Vault::new();
    let mut a = Machine::new("a");
    let root = rooted(&v, &mut [&mut a]);
    let x = start(&v, &mut [&mut a], plan("x", &[root], Some("lou"), &["bob", "cat"], &["mia"]));
    let add_eve = change(&v, &a, x, "bob", |r| r.seats.members.push(person("eve")));
    a.apply(revise(&a.view(), &add_eve, &v.handed()).expect("the board adds a member"));
    assert!(read_seats(&a.view(), &x).expect("in force").members.contains(&person("eve")));

    v.people.put_out(&person("bob"));
    a.apply(refresh(&a.view(), x, &v.handed()).expect("folded again"));
    let f = read_in_force(&a.view(), x).expect("in force");
    assert!(!f.seats.members.contains(&person("eve")), "what the put-out signer changed falls with them");
    assert!(f.quarantined.iter().any(|(id, _)| *id == add_eve.id()), "the revision is listed with its word");
    assert!(history(&a.view(), x).iter().any(|r| r.id() == add_eve.id()), "the row stays as history");
}

/// Property PJ4 (H2), the card's side (old fixes 4229 and 4977): a proposal cannot become live once
/// a person it names is out. The confirm is refused with the word that names it, and the card stays
/// as it was, open, as history.
#[test]
fn pj4_a_card_that_names_a_person_put_out_cannot_become_a_project() {
    let mut v = Vault::new();
    let mut a = Machine::new("a");
    let root = rooted(&v, &mut [&mut a]);
    let (card_id, batch) = propose(&a.view(), plan("x", &[root], None, &["ann"], &["mia"]), person("ann"), person("ann"), false, &v.people, Moment(3))
        .expect("ann proposes");
    a.apply(batch);
    v.people.put_out(&person("mia"));
    let birth = v.sign(birth_of(&card(&a.view(), card_id).expect("the card")), "ann");
    let refused = confirm(&a.view(), card_id, &birth, &v.start_values(), &v.handed()).expect_err("mia is out");
    assert_eq!(refused.word, words::NOT_IN_VAULT);
    assert_eq!(read_seats(&a.view(), &project_of_card(card_id)), None, "no project");
    assert!(card(&a.view(), card_id).is_some(), "the card stays as history");
}

// A mere member of a parent must not rank Board on its child.
#[test]
fn only_a_parents_lead_and_board_not_its_mere_members_sit_on_a_childs_board_through_it() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let a = start(&v, &mut [&mut m], plan("a", &[root], Some("lou"), &["bob"], &["mia"]));
    let c = start(&v, &mut [&mut m], plan("c", &[a], None, &["cat"], &[]));
    let seated = through_parent(&m.view(), [a]);
    let through_a = &seated[&a];
    assert!(through_a.contains(&person("lou")) && through_a.contains(&person("bob")), "the parent's lead and board sit on the child");
    assert!(!through_a.contains(&person("mia")), "a mere member of the parent does not");
    let by_mere_member = change(&v, &m, c, "mia", |r| r.seats.members.push(person("dan")));
    assert_eq!(revise(&m.view(), &by_mere_member, &v.handed()).unwrap_err().word, words::HOLDS_NO_SEAT);
}

/// Property PJ9 (H8, old fix 11122): parents are settled before their descendants, and a child's
/// fold reads their settled state in force; it folds no parent again. Who sits on the child's board
/// through a parent follows the parent's revision in force: its new lead ranks Board on the child,
/// its old lead no longer does.
#[test]
fn pj9_a_childs_fold_reads_its_parents_settled_state_in_force() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let a = start(&v, &mut [&mut m], plan("a", &[root], Some("lou"), &["bob"], &[]));
    let c = start(&v, &mut [&mut m], plan("c", &[a], None, &["cat"], &["mia"]));
    let new_lead = change(&v, &m, a, "bob", |r| r.seats.lead = Some(person("dan")));
    m.apply(revise(&m.view(), &new_lead, &v.handed()).expect("a's board names a new lead"));
    let by_old_lead = change(&v, &m, c, "lou", |r| r.seats.members.push(person("eve")));
    assert_eq!(revise(&m.view(), &by_old_lead, &v.handed()).unwrap_err().word, words::HOLDS_NO_SEAT);
    let by_new_lead = change(&v, &m, c, "dan", |r| r.seats.members.push(person("eve")));
    m.apply(revise(&m.view(), &by_new_lead, &v.handed()).expect("a's lead in force ranks Board on c"));
    assert!(read_seats(&m.view(), &c).expect("c").members.contains(&person("eve")));
    // The settled row of a, made to differ from a fresh fold of a's history (no revision of a names
    // eve its lead): the child reads the row, so eve ranks Board on c and dan does not.
    let mut settled = read_in_force(&m.view(), a).expect("a in force");
    settled.seats.lead = Some(person("eve"));
    m.apply(Batch::new().put(Draft::of(crate::read::in_force_key(a), crate::KIND_IN_FORCE, settled.place, &settled)));
    let by_dan = change(&v, &m, c, "dan", |r| r.seats.members.push(person("lou")));
    assert_eq!(revise(&m.view(), &by_dan, &v.handed()).unwrap_err().word, words::HOLDS_NO_SEAT);
    let by_eve = change(&v, &m, c, "eve", |r| r.seats.members.push(person("lou")));
    m.apply(revise(&m.view(), &by_eve, &v.handed()).expect("the lead in a's settled row ranks Board on c"));
}

/// Property PJ6 (runtime): a chain with a missing link is reported, never accepted. A revision
/// whose predecessor is not held is set aside and changes nothing; once the link arrives, both count.
#[test]
fn pj6_a_revision_whose_link_is_missing_is_set_aside_until_the_link_arrives() {
    let v = Vault::new();
    let (mut a, mut b) = (Machine::new("a"), Machine::new("b"));
    let root = rooted(&v, &mut [&mut a, &mut b]);
    let x = start(&v, &mut [&mut a, &mut b], plan("x", &[root], None, &["bob"], &["mia"]));
    let first = change(&v, &a, x, "bob", |r| r.seats.members.push(person("dan")));
    a.apply(revise(&a.view(), &first, &v.handed()).expect("the board adds dan"));
    let second = change(&v, &a, x, "bob", |r| r.seats.members.push(person("eve")));
    a.apply(revise(&a.view(), &second, &v.handed()).expect("the board adds eve"));

    b.apply(receive(&b.view(), &second, &v.handed()).expect("its form holds"));
    let f = read_in_force(&b.view(), x).expect("in force");
    assert_eq!(f.held_aside, vec![second.id()], "the missing link is reported");
    assert_eq!(f.seats.members, people_of(&["mia"]), "the incomplete chain is not accepted");
    b.apply(receive(&b.view(), &first, &v.handed()).expect("the link arrives"));
    assert_eq!(read_seats(&b.view(), &x).expect("in force").members, people_of(&["dan", "eve", "mia"]));
}

/// Property PJ1 (table): the automatic root setup may leave the lead vacant but never replaces a
/// lead the board chose. A lead named before the rooting is the lead after the rooting's seal.
#[test]
fn pj1_the_rootings_seal_keeps_the_lead_the_board_named() {
    let v = Vault::new();
    let mut m = Machine::new("one");
    let ann = person("ann");
    let (root, batch) = first_commit(&m.view(), ann, PersonKind::Human, vault_place(), Moment(1)).expect("the first commit");
    m.apply(batch);
    let unrooted = Handed::new(&v.people, [ann], false);
    let name_lead = change(&v, &m, root, "ann", |r| r.seats.lead = Some(person("lou")));
    m.apply(revise(&m.view(), &name_lead, &unrooted).expect("the board names a lead before the rooting"));
    let body = draft_seal(&m.view(), root, Moment(2), &v.handed()).expect("a seal's draft");
    m.apply(seal(&m.view(), &v.sign(body, "ann"), &v.handed()).expect("the rooting seals the root"));
    assert_eq!(read_seats(&m.view(), &root).expect("the root").lead, Some(person("lou")));
}

// Guards against one branch in a tie moving a project under a new parent.
#[test]
fn a_tie_keeps_the_anchor_parents_when_branches_disagree() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let q = start(&v, &mut [&mut m], plan("q", &[root], None, &["bob"], &[]));
    let x = start(&v, &mut [&mut m], plan("x", &[root], None, &["bob", "cat"], &["mia"]));
    let keeper = change(&v, &m, x, "cat", |r| r.seats.members.push(person("eve")));
    let mut attacker = change(&v, &m, x, "bob", |r| r.seats.parents = vec![q]);
    for n in 0..64 {
        if attacker.id() < keeper.id() {
            break;
        }
        let at = Moment(100 + n);
        attacker = change(&v, &m, x, "bob", |r| {
            r.seats.parents = vec![q];
            r.at = at;
        });
    }
    assert!(attacker.id() < keeper.id(), "the moving branch is first by revision id");
    m.apply(revise(&m.view(), &keeper, &v.handed()).expect("the board keeps x at the root"));
    m.apply(receive(&m.view(), &attacker, &v.handed()).expect("the other branch arrives"));
    let f = read_in_force(&m.view(), x).expect("in force");
    assert_eq!(f.state, ProjectState::Forked, "the two board branches tie");
    assert_eq!(f.seats.parents, vec![root], "a tie keeps the anchor parents");
}

// Guards against a change moving a project into another project's home room.
#[test]
fn a_change_cannot_move_the_projects_home_room() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let x = start(&v, &mut [&mut m], plan("x", &[root], None, &["bob"], &["mia"]));
    let room = read_in_force(&m.view(), x).expect("in force").home_room;
    let moved = change(&v, &m, x, "bob", |r| {
        r.seats.members.push(person("eve"));
        r.home_room = id("another room");
    });
    let refused = revise(&m.view(), &moved, &v.handed()).unwrap_err();
    assert_eq!(refused.word, words::HOME_ROOM_FIXED);
    assert_eq!(read_in_force(&m.view(), x).expect("in force").home_room, room);
}

// Guards against a revision seating someone who is put out of the vault.
#[test]
fn a_revision_cannot_seat_a_person_put_out_of_the_vault() {
    let mut v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let x = start(&v, &mut [&mut m], plan("x", &[root], None, &["bob"], &["mia"]));
    v.people.put_out(&person("eve"));
    let seating = change(&v, &m, x, "bob", |r| r.seats.members.push(person("eve")));
    let refused = revise(&m.view(), &seating, &v.handed()).unwrap_err();
    assert_eq!(refused.word, words::NOT_IN_VAULT);
    assert_eq!(read_seats(&m.view(), &x).expect("in force").members, people_of(&["mia"]));
}

// Guards against a non-owner seal arriving by receive and replacing the project's history.
#[test]
fn a_seal_from_a_non_owner_arriving_by_receive_does_not_reroot_the_project() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let x = start(&v, &mut [&mut m], plan("x", &[root], Some("lou"), &["bob"], &["mia"]));
    let before = read_in_force(&m.view(), x).expect("in force");
    let mut body = draft_seal(&m.view(), x, Moment(12), &v.handed()).expect("a seal's draft");
    body.seats.members.push(person("eve"));
    body.seats = normalized(&body.seats);
    let forged_seal = v.sign(body, "bob");
    let batch = receive(&m.view(), &forged_seal, &v.handed()).expect("the seal arrives and is held");
    m.apply(batch);
    let after = read_in_force(&m.view(), x).expect("in force after the arrival");
    assert_eq!(after.head, before.head, "the project's head is unchanged by a non-owner seal");
    assert_eq!(after.seats, before.seats, "the seats in force do not take the seal's seats");
    assert!(after.quarantined.contains(&(forged_seal.id(), words::SEAL_OWNER_ONLY)), "the seal is set aside as not an Owner's");
}

#[test]
fn rename_refuses_unreadable_stale_forked_and_put_out_states_and_keeps_older_entity_rows() {
    let mut v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let parent = start(
        &v,
        &mut [&mut m],
        plan("parent", &[root], Some("cat"), &["bob"], &["mia"]),
    );
    let child = start(
        &v,
        &mut [&mut m],
        plan("child", &[parent], Some("lou"), &["nia"], &["mia"]),
    );
    let label_of = |m: &Machine, p: ProjectId| {
        core_rows::memory::read_entity(&m.view(), &EntityId(p.0)).map(|(_, b)| b.label)
    };

    // Unknown project: refused, nothing written.
    let unknown = ProjectId::of(&[b"missing project"]);
    let err = rename(&m.view(), unknown, "nope", person("ann"), &v.handed(), Moment(20))
        .unwrap_err();
    assert_eq!(err.word, words::UNKNOWN_PROJECT);

    // Put-out person (still listed as lead): refused, nothing written.
    let mut put_out_vault = Vault::new();
    put_out_vault.people.put_out(&person("lou"));
    let err = rename(
        &m.view(),
        child,
        "after put out",
        person("lou"),
        &put_out_vault.handed(),
        Moment(21),
    )
    .unwrap_err();
    assert_eq!(err.word, words::NOT_IN_VAULT);
    assert_eq!(label_of(&m, child).as_deref(), Some("child"));

    // Parent lead sits on child board through parent; if parent state in force is stale,
    // parent lead does NOT gain rank through the unreadable parent.
    let mut stale_parent = Machine::new("stale");
    let sr = rooted(&v, &mut [&mut stale_parent]);
    let sp = start(
        &v,
        &mut [&mut stale_parent],
        plan("parent", &[sr], Some("cat"), &["bob"], &["mia"]),
    );
    let sc = start(
        &v,
        &mut [&mut stale_parent],
        plan("child", &[sp], Some("lou"), &["nia"], &["mia"]),
    );
    let extra_parent_rev = change(&v, &stale_parent, sp, "bob", |r| {
        r.seats.members.push(person("dan"));
    });
    let stale_key = revision_key(sp, extra_parent_rev.id());
    stale_parent.apply(Batch::new().put(Draft::of(
        stale_key,
        KIND_REVISION,
        extra_parent_rev.body.place,
        &extra_parent_rev,
    )));
    assert_eq!(read_in_force(&stale_parent.view(), sp), None);
    let err = rename(
        &stale_parent.view(),
        sc,
        "through stale parent",
        person("cat"),
        &v.handed(),
        Moment(22),
    )
    .unwrap_err();
    assert_eq!(err.word, words::RENAME_LEAD_OR_BOARD_ONLY);
    assert_eq!(label_of(&stale_parent, sc).as_deref(), Some("child"));

    // Project with stale state in force: refused, nothing written.
    let err = rename(
        &stale_parent.view(),
        sp,
        "stale own",
        person("cat"),
        &v.handed(),
        Moment(23),
    )
    .unwrap_err();
    assert_eq!(err.word, words::UNKNOWN_PROJECT);
    assert_eq!(label_of(&stale_parent, sp).as_deref(), Some("parent"));

    // Forked project: refused, nothing written.
    let f1 = change(&v, &m, child, "nia", |r| r.seats.members.push(person("dan")));
    let f2 = change(&v, &m, child, "bob", |r| r.seats.members.push(person("eve")));
    m.apply(revise(&m.view(), &f1, &v.handed()).expect("first branch"));
    m.apply(receive(&m.view(), &f2, &v.handed()).expect("second branch forks"));
    assert_eq!(
        read_in_force(&m.view(), child).expect("forked").state,
        ProjectState::Forked
    );
    let err = rename(&m.view(), child, "on fork", person("ann"), &v.handed(), Moment(24))
        .unwrap_err();
    assert_eq!(err.word, words::FORKED);
    assert_eq!(label_of(&m, child).as_deref(), Some("child"));

    // Older-program entity row (positional bytes without trailing text_version, with extra
    // fields and level) is renamed with no migration, preserving fields, level and place.
    #[derive(serde::Serialize)]
    struct OldEntityBody {
        kind: Name,
        label: String,
        fields: BTreeMap<String, String>,
        level: u8,
    }
    let old_entity = OldEntityBody {
        kind: KIND_PROJECT,
        label: "Legacy Name".to_string(),
        fields: BTreeMap::from([("note".to_string(), "kept".to_string())]),
        level: 2,
    };
    let parent_place = read_in_force(&m.view(), parent).expect("parent").place;
    let entity_key = RowKey::by_id(TABLE_ENTITY, parent.0);
    m.apply(Batch::new().put(Draft::of(
        entity_key.clone(),
        KIND_PROJECT,
        parent_place,
        &old_entity,
    )));
    let before_in_force = read_in_force(&m.view(), parent).expect("parent in force");
    let before_history = history(&m.view(), parent);
    let batch = rename(
        &m.view(),
        parent,
        "Migrated Free",
        person("cat"),
        &v.handed(),
        Moment(25),
    )
    .expect("lead renames legacy project entity");
    m.apply(batch);
    let (after_row, after_body) =
        core_rows::memory::read_entity(&m.view(), &EntityId(parent.0)).expect("entity");
    assert_eq!(after_row.place, parent_place);
    assert_eq!(after_body.kind, KIND_PROJECT);
    assert_eq!(after_body.label, "Migrated Free");
    assert_eq!(after_body.fields, old_entity.fields);
    assert_eq!(after_body.level, 2);
    assert_eq!(read_in_force(&m.view(), parent), Some(before_in_force));
    assert_eq!(history(&m.view(), parent), before_history);
    assert_eq!(
        children(&m.view(), root)
            .into_iter()
            .find(|c| c.project == parent)
            .and_then(|c| c.name),
        Some("Migrated Free".to_string())
    );
}

mod rename_law_properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        /// Laws R1, R2, R3 across arbitrary actor seatings and names: `moves::rename` admits
        /// an actor iff they are in the vault and stand as lead or at board rank (own board,
        /// Owner, or seated through a readable ancestor); on admission only `EntityBody::label`
        /// changes and every read still finds the project with the new label.
        #[test]
        fn rename_admits_iff_lead_or_board_rank_and_changes_only_label(
            is_in in any::<bool>(),
            is_owner in any::<bool>(),
            parent_lead in any::<bool>(),
            parent_board in any::<bool>(),
            own_lead in any::<bool>(),
            own_board in any::<bool>(),
            own_member in any::<bool>(),
            new_name in ".{0,48}",
        ) {
            let mut m = Machine::new("p");
            let mut people = PeoplePart::default();
            let founder = person("founder");
            let actor = person("actor");
            let other = person("other");
            people.admit(founder, PersonKind::Human);
            people.admit(other, PersonKind::Human);
            if is_in {
                people.admit(actor, PersonKind::Agent);
            }
            let (root, batch) =
                first_commit(&m.view(), founder, PersonKind::Human, vault_place(), Moment(1))
                    .expect("first commit");
            m.apply(batch);
            let mut owners = vec![founder];
            if is_owner && is_in {
                owners.push(actor);
            }
            let handed = Handed::new(&people, owners.iter().copied(), false);
            let p_id = ProjectId::of(&[b"prop-parent"]);
            let c_id = ProjectId::of(&[b"prop-child"]);
            let make_proj = |m: &mut Machine, pid: ProjectId, label: &str, seats: Seats| {
                let place = place_of(pid, world());
                let body = Revision {
                    project: pid,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: normalized(&seats),
                    goal: Some(GoalRecord { goal: "g".into(), why: None }),
                    home_room: home_room_of(pid),
                    place,
                    slice: Slice::whole(),
                    at: Moment(2),
                };
                let birth = SignedRevision::unsigned(body, founder);
                let cx = WriteContext {
                    writer: Writer { id: founder.0, class: WriterClass::Human },
                    at: Moment(2),
                };
                let ent = core_memory::put_entity(
                    &m.view(),
                    &project_kind(),
                    &cx,
                    EntityId(pid.0),
                    place,
                    &core_rows::memory::EntityBody::new(KIND_PROJECT, label),
                    &[],
                )
                .expect("put entity");
                let rev_key = revision_key(pid, birth.id());
                m.apply(
                    ent.put(Draft::of(rev_key, KIND_REVISION, place, &birth)),
                );
                let folded = fold_unfolded(&m.view(), &handed);
                m.apply(folded);
            };
            make_proj(
                &mut m,
                p_id,
                "Parent",
                Seats {
                    lead: Some(if parent_lead { actor } else { other }),
                    board: if parent_board { vec![founder, actor] } else { vec![founder] },
                    members: vec![founder],
                    parents: vec![root],
                },
            );
            make_proj(
                &mut m,
                c_id,
                "Original",
                Seats {
                    lead: Some(if own_lead { actor } else { other }),
                    board: if own_board { vec![other, actor] } else { vec![other] },
                    members: if own_member { vec![other, actor] } else { vec![other] },
                    parents: vec![p_id],
                },
            );
            let before_in_force = read_in_force(&m.view(), c_id).expect("in force");
            let before_history = history(&m.view(), c_id);
            let before_roster = roster(&m.view(), c_id);
            let before_chain = parent_chain(&m.view(), c_id).expect("chain");
            let (before_row, before_body) =
                core_rows::memory::read_entity(&m.view(), &EntityId(c_id.0)).expect("entity");

            let allowed = is_in
                && (is_owner || parent_lead || parent_board || own_lead || own_board);
            let res = rename(&m.view(), c_id, new_name.clone(), actor, &handed, Moment(5));
            if allowed {
                let batch = res.expect("lead or board rank renames");
                m.apply(batch);
                let (after_row, after_body) =
                    core_rows::memory::read_entity(&m.view(), &EntityId(c_id.0))
                        .expect("entity after");
                prop_assert_eq!(after_body.label, new_name.clone());
                prop_assert_eq!(after_body.kind, before_body.kind);
                prop_assert_eq!(after_body.fields, before_body.fields);
                prop_assert_eq!(after_body.level, before_body.level);
                prop_assert_eq!(after_row.place, before_row.place);
                prop_assert_eq!(read_in_force(&m.view(), c_id), Some(before_in_force));
                prop_assert_eq!(history(&m.view(), c_id), before_history);
                prop_assert_eq!(roster(&m.view(), c_id), before_roster);
                prop_assert_eq!(parent_chain(&m.view(), c_id).expect("chain"), before_chain);
                let kids = children(&m.view(), p_id);
                let seen = kids.iter().find(|k| k.project == c_id).expect("found in children");
                prop_assert_eq!(seen.name.as_deref(), Some(new_name.as_str()));
            } else {
                let err = res.expect_err("must be refused");
                let expected = if !is_in {
                    words::NOT_IN_VAULT
                } else {
                    words::RENAME_LEAD_OR_BOARD_ONLY
                };
                prop_assert_eq!(err.word, expected);
            }
        }
    }
}

mod status_law_properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        /// Laws A1 and A3 across arbitrary actor seatings and transitions: `moves::archive` and
        /// `moves::restore` admit an actor iff `moves::rename` admits them (refusing anyone else
        /// with the exact same word, even when the target status already stands). On admission
        /// only `EntityBody::fields["status"]` changes; an already-standing status writes nothing,
        /// no Memory archive mark is written, and parent/child statuses stay independent.
        #[test]
        fn archive_and_restore_match_rename_authority_and_change_only_status(
            is_in in any::<bool>(),
            is_owner in any::<bool>(),
            parent_lead in any::<bool>(),
            parent_board in any::<bool>(),
            own_lead in any::<bool>(),
            own_board in any::<bool>(),
            own_member in any::<bool>(),
            initially_archived in any::<bool>(),
            target_archived in any::<bool>(),
        ) {
            let mut m = Machine::new("p");
            let mut people = PeoplePart::default();
            let founder = person("founder");
            let actor = person("actor");
            let other = person("other");
            people.admit(founder, PersonKind::Human);
            people.admit(other, PersonKind::Human);
            if is_in {
                people.admit(actor, PersonKind::Agent);
            }
            let (root, batch) =
                first_commit(&m.view(), founder, PersonKind::Human, vault_place(), Moment(1))
                    .expect("first commit");
            m.apply(batch);
            let mut owners = vec![founder];
            if is_owner && is_in {
                owners.push(actor);
            }
            let handed = Handed::new(&people, owners.iter().copied(), false);
            let p_id = ProjectId::of(&[b"status-parent"]);
            let c_id = ProjectId::of(&[b"status-child"]);
            let make_proj = |m: &mut Machine, pid: ProjectId, label: &str, seats: Seats| {
                let place = place_of(pid, world());
                let body = Revision {
                    project: pid,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: normalized(&seats),
                    goal: Some(GoalRecord { goal: "g".into(), why: None }),
                    home_room: home_room_of(pid),
                    place,
                    slice: Slice::whole(),
                    at: Moment(2),
                };
                let birth = SignedRevision::unsigned(body, founder);
                let cx = WriteContext {
                    writer: Writer { id: founder.0, class: WriterClass::Human },
                    at: Moment(2),
                };
                let mut entity = core_rows::memory::EntityBody::new(KIND_PROJECT, label);
                entity.fields.insert("custom".into(), "kept".into());
                let ent = core_memory::put_entity(
                    &m.view(),
                    &project_kind(),
                    &cx,
                    EntityId(pid.0),
                    place,
                    &entity,
                    &[],
                )
                .expect("put entity");
                let rev_key = revision_key(pid, birth.id());
                m.apply(ent.put(Draft::of(rev_key, KIND_REVISION, place, &birth)));
                let folded = fold_unfolded(&m.view(), &handed);
                m.apply(folded);
            };
            make_proj(
                &mut m,
                p_id,
                "Parent",
                Seats {
                    lead: Some(if parent_lead { actor } else { other }),
                    board: if parent_board { vec![founder, actor] } else { vec![founder] },
                    members: vec![founder],
                    parents: vec![root],
                },
            );
            make_proj(
                &mut m,
                c_id,
                "Child",
                Seats {
                    lead: Some(if own_lead { actor } else { other }),
                    board: if own_board { vec![other, actor] } else { vec![other] },
                    members: if own_member { vec![other, actor] } else { vec![other] },
                    parents: vec![p_id],
                },
            );
            if initially_archived {
                let init = archive(&m.view(), c_id, founder, &handed, Moment(3))
                    .expect("founder archives initially");
                m.apply(init);
            }
            let before_in_force = read_in_force(&m.view(), c_id).expect("in force");
            let before_history = history(&m.view(), c_id);
            let before_roster = roster(&m.view(), c_id);
            let before_chain = parent_chain(&m.view(), c_id).expect("chain");
            let (before_row, before_body) =
                core_rows::memory::read_entity(&m.view(), &EntityId(c_id.0)).expect("entity");

            let allowed = is_in
                && (is_owner || parent_lead || parent_board || own_lead || own_board);
            let res = if target_archived {
                archive(&m.view(), c_id, actor, &handed, Moment(5))
            } else {
                restore(&m.view(), c_id, actor, &handed, Moment(5))
            };
            if allowed {
                let batch = res.expect("lead or board rank sets status");
                let expected_status = if target_archived {
                    ProjectStatus::Archived
                } else {
                    ProjectStatus::Active
                };
                prop_assert_eq!(batch.is_empty(), initially_archived == target_archived);
                m.apply(batch);
                let (after_row, after_body) =
                    core_rows::memory::read_entity(&m.view(), &EntityId(c_id.0))
                        .expect("entity after");
                prop_assert_eq!(after_body.label, before_body.label);
                prop_assert_eq!(after_body.kind, before_body.kind);
                prop_assert_eq!(after_body.level, before_body.level);
                prop_assert_eq!(after_body.fields.get("custom").map(String::as_str), Some("kept"));
                prop_assert_eq!(ProjectStatus::from_fields(&after_body.fields), expected_status);
                prop_assert_eq!(after_row.place, before_row.place);
                prop_assert_eq!(read_in_force(&m.view(), c_id), Some(before_in_force));
                prop_assert_eq!(history(&m.view(), c_id), before_history);
                prop_assert_eq!(roster(&m.view(), c_id), before_roster);
                prop_assert_eq!(parent_chain(&m.view(), c_id).expect("chain"), before_chain);
                prop_assert!(!core_memory::is_archived(
                    &m.view(),
                    &RowKey::by_id(core_rows::memory::TABLE_ENTITY, c_id.0),
                ));
                let seen_one = read_project(&m.view(), c_id).expect("read_project");
                prop_assert_eq!(seen_one.status, expected_status);
                let kids = children(&m.view(), p_id);
                let seen_child = kids.iter().find(|k| k.project == c_id).expect("in children");
                prop_assert_eq!(seen_child.status, expected_status);
                prop_assert_eq!(
                    read_project(&m.view(), p_id).expect("parent").status,
                    ProjectStatus::Active
                );
            } else {
                let err = res.expect_err("must be refused");
                let expected = if !is_in {
                    words::NOT_IN_VAULT
                } else {
                    words::RENAME_LEAD_OR_BOARD_ONLY
                };
                prop_assert_eq!(err.word, expected);
            }
        }
    }
}

#[test]
fn unreadable_face_field_hands_none_and_unreadable_entity_row_refuses_writes() {
    let v = Vault::new();
    let mut m = Machine::new("root");
    let p = rooted(&v, &mut [&mut m]);
    let id = EntityId(p.0);
    let (row, body) = core_rows::memory::read_entity(&m.view(), &id).unwrap();
    let malformed = body.with(FIELD_FACE, "file:bad:1");
    m.apply(Batch::new().put(core_rows::memory::entity_draft(id, row.place, &malformed)));
    let seen = read_project_with_face(&m.view(), p, &|_| panic!("not a face")).unwrap();
    assert_eq!(seen.face, None);
    assert_eq!(seen.name, Some(malformed.label));

    let key = RowKey::by_id(TABLE_ENTITY, p.0);
    m.apply(Batch::new().put(Draft::new(key, KIND_PROJECT, row.place, vec![0xff])));
    let view = m.view();
    let who = person("ann");
    let handed = v.handed();
    let at = Moment(20);
    let symbol = set_symbol(&view, p, None, who, &handed, at, || Ok(64));
    let face = set_face(&view, p, None, who, &handed, at, |_, _| unreachable!());
    assert_eq!(symbol.unwrap_err().word, words::ROW_UNREADABLE);
    assert_eq!(face.unwrap_err().word, words::ROW_UNREADABLE);
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(32))]

    // Even for an unsuitable value, a caller without rename authority learns nothing about
    // the file or the bound. Include a board seat inherited through the parent and an agent.
    #[test]
    fn the_rename_decision_precedes_both_value_checks(
        actor in proptest::sample::select(vec!["ann", "lou", "bob", "mia", "nia", "cat", "out"]),
        n in 1u64..,
        symbol in ".{1,16}",
    ) {
        use proptest::prop_assert_eq;
        let v = Vault::new();
        let mut m = Machine::new("p");
        let root = rooted(&v, &mut [&mut m]);
        let above = plan("hill", &[root], Some("cat"), &["bob"], &[]);
        let parent = start(&v, &mut [&mut m], above);
        let card = plan("tree", &[parent], Some("lou"), &["nia"], &["mia"]);
        let p = start(&v, &mut [&mut m], card);
        let view = m.view();
        let by = person(actor);
        let at = Moment(20);
        let handed = v.handed();
        let decision = rename(&view, p, "grove", by, &handed, at).err();
        let picture = Face::File { file: id("tile"), version: n };
        let face = set_face(&view, p, Some(picture), by, &handed, at, |_, _| {
            assert!(decision.is_none(), "no probe before admission");
            Ok(Batch::new())
        });
        let text = set_symbol(&view, p, Some(symbol), by, &handed, at, || {
            assert!(decision.is_none(), "no setting read before admission");
            Ok(0)
        });
        let refused = decision.map(|r| r.word);
        prop_assert_eq!(face.err().map(|r| r.word), refused.clone());
        prop_assert_eq!(text.unwrap_err().word, refused.unwrap_or(words::SYMBOL_TOO_LONG));
    }
}

fn goal_draft() -> GoalSpecDraft {
    GoalSpecDraft {
        summary: " Improve predictions ".into(),
        why: Some(" Reduce mistakes ".into()),
        axes: vec![
            GoalAxisSpec {
                name: " Accuracy ".into(),
                kind: GoalAxisKind::Primary,
                unit: Some(" % ".into()),
                target: Some(" >= 95 ".into()),
            },
            GoalAxisSpec {
                name: "Latency".into(),
                kind: GoalAxisKind::Cost,
                unit: Some("ms".into()),
                target: None,
            },
        ],
        preferences: vec![GoalPreference {
            prefer: " Accuracy".into(),
            over: "Latency ".into(),
            when: Some(" offline ".into()),
            note: Some(" No deadline ".into()),
        }],
    }
}

#[test]
fn b10_goal_spec_board_sets_and_advances_monotonic_revision_while_lead_and_member_are_refused() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let parent = plan("parent", &[root], Some("cat"), &["bob"], &[]);
    let parent = start(&v, &mut [&mut m], parent);
    let child = plan("child", &[parent], Some("lou"), &["nia"], &["mia"]);
    let p = start(&v, &mut [&mut m], child);
    let set = |m: &Machine, who, expected| {
        set_goal_spec(
            &m.view(),
            p,
            goal_draft(),
            expected,
            person(who),
            &v.handed(),
            Moment(8),
        )
    };
    let before = read_project(&m.view(), p);
    let signed = history(&m.view(), p);
    assert_eq!(read_goal_spec(&m.view(), p), None);
    for who in ["lou", "mia"] {
        assert_eq!(
            set(&m, who, None).unwrap_err().word,
            words::GOAL_SPEC_BOARD_ONLY
        );
    }
    // Even identical content advances the revision. The parent lead and board rank as board.
    for (previous, who) in [(0, "nia"), (1, "cat"), (2, "bob"), (3, "ann")] {
        let (seen, batch) = set(&m, who, Some(previous)).unwrap();
        m.apply(batch);
        assert_eq!(seen.revision, previous + 1);
        assert_eq!(seen.updated_by, person(who));
        assert_eq!(seen.updated_at, Moment(8));
        assert_eq!(read_goal_spec(&m.view(), p), Some(seen));
        let stale = set(&m, who, Some(previous)).unwrap_err();
        assert_eq!(stale.word, words::GOAL_SPEC_REVISION_MISMATCH);
    }
    assert_eq!(read_project(&m.view(), p), before);
    assert_eq!(history(&m.view(), p), signed);

    let a = change(&v, &m, p, "nia", |r| r.seats.members.push(person("dan")));
    let b = change(&v, &m, p, "bob", |r| r.seats.members.push(person("eve")));
    m.apply(revise(&m.view(), &a, &v.handed()).unwrap());
    m.apply(receive(&m.view(), &b, &v.handed()).unwrap());
    assert_eq!(set(&m, "ann", None).unwrap_err().word, words::FORKED);
}

#[test]
fn b10_goal_spec_validation_rejects_empty_missing_primary_duplicate_axes_and_bad_preferences() {
    let draft = goal_draft().normalize_and_validate().unwrap();
    assert_eq!(draft.summary, "Improve predictions");
    assert_eq!(draft.why.as_deref(), Some("Reduce mistakes"));
    assert_eq!(draft.axes[0].name, "Accuracy");
    assert_eq!(draft.axes[0].unit.as_deref(), Some("%"));
    assert_eq!(draft.axes[0].target.as_deref(), Some(">= 95"));
    let pref = &draft.preferences[0];
    assert_eq!(pref.prefer, "Accuracy");
    assert_eq!(pref.over, "Latency");
    assert_eq!(pref.when.as_deref(), Some("offline"));
    assert_eq!(pref.note.as_deref(), Some("No deadline"));

    let reject = |edit: fn(&mut GoalSpecDraft)| {
        let mut bad = goal_draft();
        edit(&mut bad);
        let refusal = bad.normalize_and_validate().unwrap_err();
        assert_eq!(refusal.word, words::GOAL_SPEC_INVALID);
    };
    reject(|d| d.summary = "  ".into());
    reject(|d| d.summary = "é".repeat(2049));
    reject(|d| d.why = Some(String::new()));
    reject(|d| d.why = Some("x".repeat(4097)));
    reject(|d| d.axes.clear());
    reject(|d| d.axes[0].kind = GoalAxisKind::Floor);
    reject(|d| {
        d.axes.push(GoalAxisSpec {
            name: " ".into(),
            ..d.axes[1].clone()
        })
    });
    reject(|d| d.axes[0].unit = Some(" ".into()));
    reject(|d| d.axes[0].target = Some("x".repeat(257)));
    reject(|d| d.axes.push(d.axes[0].clone()));
    reject(|d| {
        d.axes.push(GoalAxisSpec {
            name: "accuracy".into(),
            ..d.axes[0].clone()
        })
    });
    reject(|d| d.preferences[0].prefer = "accuracy".into());
    reject(|d| d.preferences[0].over = "unknown".into());
    reject(|d| d.preferences[0].over = "Accuracy".into());
    reject(|d| d.preferences[0].when = Some(" ".into()));
    reject(|d| d.preferences[0].note = Some("x".repeat(513)));
    reject(|d| {
        d.preferences.push(GoalPreference {
            when: Some("offline".into()),
            note: None,
            ..d.preferences[0].clone()
        });
    });
    reject(|d| {
        for i in 2..65 {
            d.axes.push(GoalAxisSpec {
                name: i.to_string(),
                ..d.axes[1].clone()
            });
        }
    });
    reject(|d| {
        for i in 1..65 {
            d.preferences.push(GoalPreference {
                when: Some(i.to_string()),
                ..d.preferences[0].clone()
            });
        }
    });
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(16))]

    #[test]
    fn b10_goal_spec_only_advances_from_an_intact_local_revision(previous in 1u64..u64::MAX) {
        use core_rows::memory::{entity_draft, read_entity};
        let v = Vault::new();
        let mut m = Machine::new("root");
        let p = rooted(&v, &mut [&mut m]);
        let id = EntityId(p.0);
        let (row, body) = read_entity(&m.view(), &id).unwrap();
        let install = |m: &mut Machine, raw: String| {
            let stored = body.clone().with(FIELD_GOAL_SPEC, raw);
            m.apply(Batch::new().put(entity_draft(id, row.place, &stored)));
        };
        let set = |m: &Machine| {
            set_goal_spec(&m.view(), p, goal_draft(), None, person("ann"), &v.handed(), Moment(8))
        };
        let (mut seen, _) = set(&m).unwrap();
        seen.revision = previous;
        let raw = seen.to_field().unwrap();
        install(&mut m, raw.clone());
        proptest::prop_assert_eq!(set(&m).unwrap().0.revision, previous + 1);
        seen.revision = u64::MAX;
        install(&mut m, seen.to_field().unwrap());
        proptest::prop_assert_eq!(set(&m).unwrap_err().word, words::GOAL_SPEC_INVALID);

        seen.project = ProjectId::of(&[b"other"]);
        for bad in ["gg".into(), "ff".into(), format!("{raw}0"), format!("{raw}00"),
                    seen.to_field().unwrap()] {
            install(&mut m, bad);
            proptest::prop_assert_eq!(read_goal_spec(&m.view(), p), None);
            proptest::prop_assert_eq!(set(&m).unwrap_err().word, words::ROW_UNREADABLE);
        }
    }
}

#[test]
fn default_workspace_and_corpus_role_have_identical_project_seen_bytes() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let p = rooted(&v, &mut [&mut m]);
    let bytes = |m: &Machine| postcard::to_allocvec(&read_project(&m.view(), p).unwrap()).unwrap();
    let before = bytes(&m);
    let signed = history(&m.view(), p);
    assert_eq!(
        read_project_role(&m.view(), p),
        Some(ProjectRole::Workspace)
    );
    m.apply(
        set_project_role(
            &m.view(),
            p,
            ProjectRole::Corpus,
            person("ann"),
            &v.handed(),
            Moment(3),
        )
        .unwrap(),
    );
    assert_eq!(read_project_role(&m.view(), p), Some(ProjectRole::Corpus));
    assert_eq!(bytes(&m), before);
    assert_eq!(history(&m.view(), p), signed);
}

#[test]
fn board_role_round_trip_keeps_each_snapshot() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let p = start(
        &v,
        &mut [&mut m],
        plan("Math", &[root], None, &["bob"], &[]),
    );
    let set = |view: &Snapshot, role, at| {
        set_project_role(view, p, role, person("bob"), &v.handed(), Moment(at)).unwrap()
    };
    let first = m.view();
    m.apply(set(&first, ProjectRole::Corpus, 5));
    let corpus = m.view();
    assert!(set(&corpus, ProjectRole::Corpus, 6).is_empty());
    m.apply(set(&corpus, ProjectRole::Workspace, 7));
    assert_eq!(read_project_role(&first, p), Some(ProjectRole::Workspace));
    assert_eq!(read_project_role(&corpus, p), Some(ProjectRole::Corpus));
    assert_eq!(
        read_project_role(&m.view(), p),
        Some(ProjectRole::Workspace)
    );
}

#[test]
fn role_edit_refuses_non_board_and_missing_project_without_writes() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let root = rooted(&v, &mut [&mut m]);
    let card = plan("Math", &[root], Some("bob"), &["cat"], &["mia"]);
    let p = start(&v, &mut [&mut m], card);
    let missing = ProjectId::of(&[b"missing"]);
    let set = |project, by, role| {
        set_project_role(&m.view(), project, role, person(by), &v.handed(), Moment(5))
    };
    let body = || {
        core_rows::memory::read_entity(&m.view(), &EntityId(p.0))
            .unwrap()
            .1
    };
    let before = body();
    for by in ["bob", "mia", "eve"] {
        assert!(set(p, by, ProjectRole::Corpus).is_err());
        assert!(set(p, by, ProjectRole::Workspace).is_err());
    }
    let err = set(missing, "ann", ProjectRole::Corpus).unwrap_err();
    assert_eq!(err.word, words::UNKNOWN_PROJECT);
    assert_eq!(read_project_role(&m.view(), missing), None);
    assert_eq!(body(), before);
}

#[test]
fn corpus_role_survives_archive_and_restore() {
    let v = Vault::new();
    let mut m = Machine::new("a");
    let p = rooted(&v, &mut [&mut m]);
    let by = person("ann");
    let h = v.handed();
    m.apply(set_project_role(&m.view(), p, ProjectRole::Corpus, by, &h, Moment(3)).unwrap());
    m.apply(archive(&m.view(), p, by, &h, Moment(4)).unwrap());
    assert_eq!(
        read_project(&m.view(), p).unwrap().status,
        ProjectStatus::Archived
    );
    assert_eq!(read_project_role(&m.view(), p), Some(ProjectRole::Corpus));
    m.apply(restore(&m.view(), p, by, &h, Moment(5)).unwrap());
    assert_eq!(
        read_project(&m.view(), p).unwrap().status,
        ProjectStatus::Active
    );
    assert_eq!(read_project_role(&m.view(), p), Some(ProjectRole::Corpus));
}
