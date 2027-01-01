use crate as project;
use crate::fold::Handed;
use crate::graph::{Link, Links, chain_from_links, check_no_cycle};
use crate::moves::*;
use crate::read::*;
use crate::revision::*;
use crate::*;
use core_base::fingerprint::Purpose;
use core_rows::memory::{EntityId, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_people::{PersonId, PersonKind};
use core_base::register::{Name, RegisterBuilder};
use core_rows::scope::{Axis, Moment, Place};
use core_scope::ParentChain;
use core_rows::store::{Batch, Change, Draft, RowKey};
use std::collections::{BTreeMap, BTreeSet};

mod fold_unfolded;
mod slice_order;

mod fixture;
use fixture::*;

fn paired() -> (Vault, Machine, Machine, ProjectId) {
    let v = Vault::new();
    let (mut a, mut b) = (Machine::new("a"), Machine::new("b"));
    let root = rooted(&v, &mut [&mut a, &mut b]);
    (v, a, b, root)
}

impl Machine {
    fn edit(&mut self, v: &Vault, project: ProjectId, who: &str, edit: impl FnOnce(&mut Revision)) -> SignedRevision {
        let signed = change(v, self, project, who, edit);
        self.apply(revise(&self.view(), &signed, &v.handed()).unwrap());
        signed
    }

    fn import(&mut self, vault: &Vault, revisions: &[&SignedRevision]) {
        for revision in revisions {
            self.apply(receive(&self.view(), revision, &vault.handed()).unwrap());
        }
    }
}

fn change(v: &Vault, m: &Machine, project: ProjectId, who: &str, edit: impl FnOnce(&mut Revision)) -> SignedRevision {
    let mut body = draft_change(&m.view(), project, Moment(10)).expect("a change's draft");
    edit(&mut body);
    body.seats = normalized(&body.seats);
    v.sign(body, who)
}

fn powers_slice(powers: &[Name]) -> Slice {
    Slice { places: None, powers: Some(powers.iter().cloned().collect()) }
}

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
    let (v, mut a, root) = single();
    assert_eq!(read_seats(&a.view(), &root).expect("the root").lead, None, "on a bare node the lead is empty until one is named");
    a.edit(&v, root, "ann", |r| r.seats.lead = Some(person("lou")));
    assert_eq!(read_seats(&a.view(), &root).expect("the root").lead, Some(person("lou")));

    let x = start(&v, &mut [&mut a], plan("x", &[root], Some("lou"), &["bob", "cat"], &["mia"]));
    let to_eve = change(&v, &a, x, "bob", |r| r.seats.lead = Some(person("eve")));
    let to_dan = change(&v, &a, x, "cat", |r| r.seats.lead = Some(person("dan")));
    a.import(&v, &[&to_eve, &to_dan]);
    let f = read_in_force(&a.view(), x).expect("in force");
    assert_eq!(f.state, ProjectState::Forked);
    assert_eq!(f.seats.lead, None, "never two leads: a tie of leads leaves nobody until the board resolves");
}

#[test]
fn pj_2_only_the_board_adds_a_member() {
    let (v, mut m, root) = single();
    let x = start(&v, &mut [&mut m], plan("x", &[root], Some("lou"), &["bob"], &["mia", "nia"]));

    let add_by_lead = change(&v, &m, x, "lou", |r| r.seats.members.push(person("dan")));
    assert_eq!(revise(&m.view(), &add_by_lead, &v.handed()).unwrap_err().word, words::ONLY_BOARD_ADDS);
    m.import(&v, &[&add_by_lead]);
    let f = read_in_force(&m.view(), x).expect("in force");
    assert!(!f.seats.members.contains(&person("dan")));
    assert!(f.quarantined.contains(&(add_by_lead.id(), words::ONLY_BOARD_ADDS)));

    m.edit(&v, x, "lou", |r| r.seats.members.retain(|p| *p != person("nia")));
    let board_seat_by_lead = change(&v, &m, x, "lou", |r| r.seats.board.push(person("lou")));
    assert_eq!(revise(&m.view(), &board_seat_by_lead, &v.handed()).unwrap_err().word, words::LEAD_MAY_ONLY_REMOVE);
    m.edit(&v, x, "bob", |r| r.seats.members.push(person("dan")));
    assert_eq!(read_seats(&m.view(), &x).expect("in force").members, people_of(&["dan", "mia"]));
    let by_nobody = change(&v, &m, x, "eve", |r| r.seats.members.push(person("eve")));
    assert_eq!(revise(&m.view(), &by_nobody, &v.handed()).unwrap_err().word, words::HOLDS_NO_SEAT);
}

#[test]
fn pj_3_a_sub_projects_slice_of_authority_is_no_wider_than_each_parents() {
    use core_decls::grant::powers::{READ, WORK};
    let (v, mut m, root) = single();
    let a = start(&v, &mut [&mut m], NewCard { slice: powers_slice(&[READ, WORK]), ..plan("a", &[root], None, &["bob"], &[]) });
    let b = start(&v, &mut [&mut m], NewCard { slice: powers_slice(&[READ]), ..plan("b", &[root], None, &["cat"], &[]) });

    let wide = NewCard { slice: powers_slice(&[READ, WORK]), ..plan("wide", &[a, b], None, &["bob"], &[]) };
    let (card_id, batch) = propose(&m.view(), wide, person("ann"), person("ann"), false, &v.people, Moment(3)).expect("a card gives nothing");
    m.apply(batch);
    let birth = v.sign(birth_of(&card(&m.view(), card_id).expect("the card")), "ann");
    assert_eq!(confirm(&m.view(), card_id, &birth, &v.start_values(), &v.handed()).unwrap_err().word, words::SLICE_WIDER);
    let c = start(&v, &mut [&mut m], NewCard { slice: powers_slice(&[READ]), ..plan("c", &[a, b], None, &["bob"], &[]) });
    assert_eq!(effective_slice(&m.view(), c).expect("c's slice").powers, Some([READ].into_iter().collect()));

    let widen = change(&v, &m, c, "bob", |r| r.slice = powers_slice(&[READ, WORK]));
    assert_eq!(revise(&m.view(), &widen, &v.handed()).unwrap_err().word, words::SLICE_WIDER);
    // A parent's narrowing removes the child's authority and never widens it.
    m.edit(&v, b, "cat", |r| r.slice = powers_slice(&[]));
    assert!(effective_slice(&m.view(), c).expect("c's slice").is_empty());
    assert_eq!(read_in_force(&m.view(), c).expect("c").slice, powers_slice(&[READ]), "the child's own slice is unchanged");
}

#[test]
fn pj_4_the_boards_revision_outranks_the_leads_and_a_tie_widens_nothing() {
    let (v, mut m, root) = single();
    let x = start(&v, &mut [&mut m], plan("x", &[root], Some("lou"), &["bob", "cat"], &["mia", "nia"]));
    let anchor = read_in_force(&m.view(), x).expect("in force").head.expect("a head");
    let by_lead = change(&v, &m, x, "lou", |r| r.seats.members.retain(|p| *p != person("mia")));
    let by_bob = change(&v, &m, x, "bob", |r| r.seats.members.push(person("dan")));
    let by_cat = change(&v, &m, x, "cat", |r| {
        r.seats.members.retain(|p| *p != person("nia"));
        r.seats.members.push(person("eve"));
    });
    m.import(&v, &[&by_lead, &by_bob]);
    let f = read_in_force(&m.view(), x).expect("in force");
    assert_eq!((f.state, f.head), (ProjectState::Started, Some(by_bob.id())), "the board's revision outranks the lead's");
    assert_eq!(f.seats.members, people_of(&["dan", "mia", "nia"]));

    m.import(&v, &[&by_cat]);
    let f = read_in_force(&m.view(), x).expect("in force");
    assert_eq!((f.state, f.head), (ProjectState::Forked, None), "two board revisions tie");
    assert!(f.seats.members.is_empty(), "the meet keeps only the shared seats: no add installs, every removal holds");
    assert_eq!(f.seats.board, people_of(&["bob", "cat"]));
    assert_eq!(f.fork.as_ref().expect("a fork").anchor, Some(anchor));
    assert_eq!(revise(&m.view(), &by_bob, &v.handed()).unwrap_err().word, words::FORKED, "a forked project takes no change");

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

    m.import(&v, &[&other]);
    assert_eq!(read_in_force(&m.view(), x).expect("in force").state, ProjectState::Forked);
    let sealed = v.sign(draft_seal(&m.view(), x, Moment(12), &v.handed()).expect("a seal's draft"), "ann");
    m.apply(seal(&m.view(), &sealed, &v.handed()).expect("the Owner seals"));
    assert_eq!(read_in_force(&m.view(), x).expect("in force").head, Some(sealed.id()));
}

#[test]
fn pj_4_two_revisions_made_at_once_on_two_machines_give_the_same_revision_in_force_on_both() {
    let (v, mut a, mut b, root) = paired();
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
    for (m, local) in [(&mut a, [&x_on_a, &y_on_a]), (&mut b, [&x_on_b, &y_on_b])] {
        for revision in local {
            m.apply(revise(&m.view(), revision, &v.handed()).unwrap());
        }
    }
    a.import(&v, &[&y_on_b, &x_on_b]);
    b.import(&v, &[&x_on_a, &y_on_a]);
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
    let (v, mut a, mut b, root) = paired();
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

    let (bobs, batch) = propose(&a.view(), plan("z", &[root], None, &["bob"], &[]), person("bob"), person("bob"), false, &v.people, Moment(3))
        .expect("bob proposes for himself");
    a.apply(batch);
    let birth = v.sign(birth_of(&card(&a.view(), bobs).expect("the card")), "bob");
    assert_eq!(confirm(&a.view(), bobs, &birth, &v.start_values(), &v.handed()).unwrap_err().word, core_grant::words::MISSING_POWER);
}

#[test]
fn a_resolution_cannot_widen_past_a_parent_or_move_to_an_unknown_parent() {
    use core_decls::grant::powers::{READ, WORK};
    let (v, mut m, root) = single();
    let a = start(&v, &mut [&mut m], NewCard { slice: powers_slice(&[READ]), ..plan("a", &[root], None, &["ann"], &[]) });
    let x = start(&v, &mut [&mut m], NewCard { slice: powers_slice(&[READ]), ..plan("x", &[a], Some("lou"), &["bob", "cat"], &["mia", "nia"]) });
    let by_bob = change(&v, &m, x, "bob", |r| r.seats.members.push(person("dan")));
    let by_cat = change(&v, &m, x, "cat", |r| {
        r.seats.members.retain(|p| *p != person("nia"));
        r.seats.members.push(person("eve"));
    });
    m.import(&v, &[&by_bob, &by_cat]);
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
    let (v, mut m, root) = single();
    let x = start(&v, &mut [&mut m], plan("x", &[root], Some("lou"), &["bob"], &["mia"]));
    let r = m.edit(&v, x, "bob", |r| r.seats.members.push(person("dan")));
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
    m.import(&v, &[&late]);
    assert_eq!(history(&m.view(), x).len(), held + 1);
    assert_eq!(read_seats(&m.view(), &x), None);
}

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
    let (v, mut m, root) = single();
    let a = start(&v, &mut [&mut m], plan("a", &[root], Some("lou"), &["bob"], &[]));
    let c = start(&v, &mut [&mut m], plan("c", &[a], None, &["cat"], &["mia"]));
    let loop_back = change(&v, &m, a, "bob", |r| r.seats.parents = vec![c]);
    assert_eq!(revise(&m.view(), &loop_back, &v.handed()).unwrap_err().word, words::CYCLE);
    let orphan = change(&v, &m, a, "bob", |r| r.seats.parents.clear());
    assert_eq!(revise(&m.view(), &orphan, &v.handed()).unwrap_err().word, words::NO_PARENT);

    m.edit(&v, c, "lou", |r| r.seats.members.push(person("dan")));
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
    let slice = |places: &[Place]| Slice { places: Some(places.iter().copied().collect()), powers: None };
    assert!(slice(&[in_c]).fits_under(&slice(&[a]), &chain));
    assert!(!slice(&[in_c]).fits_under(&slice(&[place_of(p("other"), world())]), &chain));
    assert!(!slice(&[in_c]).fits_under(&slice(&[Place { facet: Axis::One(id("f2")), ..a }]), &chain));
}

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

/// At the same distance, id order decides which broken link to report.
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
    let (v, mut m, root) = single();
    let x = start(&v, &mut [&mut m], plan("x", &[root], None, &["bob"], &["mia"]));
    let r = change(&v, &m, x, "bob", |r| r.seats.members.push(person("dan")));
    m.apply(Batch::new().put(Draft::of(revision_key(x, r.id()), KIND_REVISION, r.body.place, &r)));
    assert_eq!(read_seats(&m.view(), &x), None, "a machine that is behind decides nothing");
    m.apply(refresh(&m.view(), x, &v.handed()).expect("folded again"));
    assert!(read_seats(&m.view(), &x).expect("in force").members.contains(&person("dan")));
}

#[test]
fn a_forged_revision_is_refused_and_one_signed_by_another_key_does_not_count() {
    let (v, mut m, root) = single();
    let x = start(&v, &mut [&mut m], plan("x", &[root], None, &["bob"], &["mia"]));
    let mut forged = change(&v, &m, x, "bob", |r| r.seats.members.push(person("dan")));
    forged.body.seats.members = people_of(&["dan", "eve", "mia"]);
    assert_eq!(receive(&m.view(), &forged, &v.handed()).unwrap_err().word, words::BAD_SIGNATURE);
    let mut body = draft_change(&m.view(), x, Moment(10)).expect("a draft");
    body.seats.members = people_of(&["eve", "mia"]);
    let misnamed = SignedRevision::sign(body, person("bob"), &v.keys, &v.handles[&person("dan")]).expect("dan's key signs");
    m.import(&v, &[&misnamed]);
    let f = read_in_force(&m.view(), x).expect("in force");
    assert!(f.quarantined.contains(&(misnamed.id(), words::KEY_NOT_SIGNERS)));
    assert_eq!(f.seats.members, people_of(&["mia"]));
}

#[test]
fn the_home_rooms_roster_is_the_projects_seats() {
    let (v, mut m, root) = single();
    let x = start(&v, &mut [&mut m], plan("x", &[root], Some("lou"), &["bob"], &["lou", "mia"]));
    let r = roster(&m.view(), x).expect("a roster");
    assert_eq!(r.of, home_room_of(x));
    assert_eq!(r.members.len(), 3, "each person once");
    let role = |s: &str| r.member(&person(s).0).and_then(|mm| mm.role.clone());
    assert_eq!((role("lou"), role("bob"), role("mia"), role("dan")), (Some(roles::LEAD), Some(roles::BOARD), Some(roles::MEMBER), None));
}

/// Hosted root signatures only count for the first owner (project-2, gate-g6-16, `CHOICE[rooting-proof]`).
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

/// PJ4 (H2) keeps history after the signer loses standing.
#[test]
fn pj4_a_revision_stops_counting_once_its_signer_is_put_out_and_stays_as_history() {
    let (mut v, mut a, root) = single();
    let x = start(&v, &mut [&mut a], plan("x", &[root], Some("lou"), &["bob", "cat"], &["mia"]));
    let add_eve = a.edit(&v, x, "bob", |r| r.seats.members.push(person("eve")));
    assert!(read_seats(&a.view(), &x).expect("in force").members.contains(&person("eve")));

    v.people.put_out(&person("bob"));
    a.apply(refresh(&a.view(), x, &v.handed()).expect("folded again"));
    let f = read_in_force(&a.view(), x).expect("in force");
    assert!(!f.seats.members.contains(&person("eve")), "what the put-out signer changed falls with them");
    assert!(f.quarantined.iter().any(|(id, _)| *id == add_eve.id()), "the revision is listed with its word");
    assert!(history(&a.view(), x).iter().any(|r| r.id() == add_eve.id()), "the row stays as history");
}

/// PJ4 (H2, fixes 4229 and 4977) keeps the unconfirmed card open.
#[test]
fn pj4_a_card_that_names_a_person_put_out_cannot_become_a_project() {
    let (mut v, mut a, root) = single();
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

#[test]
fn only_a_parents_lead_and_board_not_its_mere_members_sit_on_a_childs_board_through_it() {
    let (v, mut m, root) = single();
    let a = start(&v, &mut [&mut m], plan("a", &[root], Some("lou"), &["bob"], &["mia"]));
    let c = start(&v, &mut [&mut m], plan("c", &[a], None, &["cat"], &[]));
    let seated = through_parent(&m.view(), [a]);
    let through_a = &seated[&a];
    assert!(through_a.contains(&person("lou")) && through_a.contains(&person("bob")), "the parent's lead and board sit on the child");
    assert!(!through_a.contains(&person("mia")), "a mere member of the parent does not");
    let by_mere_member = change(&v, &m, c, "mia", |r| r.seats.members.push(person("dan")));
    assert_eq!(revise(&m.view(), &by_mere_member, &v.handed()).unwrap_err().word, words::HOLDS_NO_SEAT);
}

/// PJ9 (H8, fix 11122) requires descendants to use their settled parent rows.
#[test]
fn pj9_a_childs_fold_reads_its_parents_settled_state_in_force() {
    let (v, mut m, root) = single();
    let a = start(&v, &mut [&mut m], plan("a", &[root], Some("lou"), &["bob"], &[]));
    let c = start(&v, &mut [&mut m], plan("c", &[a], None, &["cat"], &["mia"]));
    m.edit(&v, a, "bob", |r| r.seats.lead = Some(person("dan")));
    let by_old_lead = change(&v, &m, c, "lou", |r| r.seats.members.push(person("eve")));
    assert_eq!(revise(&m.view(), &by_old_lead, &v.handed()).unwrap_err().word, words::HOLDS_NO_SEAT);
    m.edit(&v, c, "dan", |r| r.seats.members.push(person("eve")));
    assert!(read_seats(&m.view(), &c).expect("c").members.contains(&person("eve")));
    // Deliberately give the parent a settled lead absent from its history.
    let mut settled = read_in_force(&m.view(), a).expect("a in force");
    settled.seats.lead = Some(person("eve"));
    m.apply(Batch::new().put(Draft::of(crate::read::in_force_key(a), crate::KIND_IN_FORCE, settled.place, &settled)));
    let by_dan = change(&v, &m, c, "dan", |r| r.seats.members.push(person("lou")));
    assert_eq!(revise(&m.view(), &by_dan, &v.handed()).unwrap_err().word, words::HOLDS_NO_SEAT);
    m.edit(&v, c, "eve", |r| r.seats.members.push(person("lou")));
}

/// PJ6 quarantines a revision until its predecessor arrives.
#[test]
fn pj6_a_revision_whose_link_is_missing_is_set_aside_until_the_link_arrives() {
    let (v, mut a, mut b, root) = paired();
    let x = start(&v, &mut [&mut a, &mut b], plan("x", &[root], None, &["bob"], &["mia"]));
    let first = a.edit(&v, x, "bob", |r| r.seats.members.push(person("dan")));
    let second = a.edit(&v, x, "bob", |r| r.seats.members.push(person("eve")));

    b.import(&v, &[&second]);
    let f = read_in_force(&b.view(), x).expect("in force");
    assert_eq!(f.held_aside, vec![second.id()], "the missing link is reported");
    assert_eq!(f.seats.members, people_of(&["mia"]), "the incomplete chain is not accepted");
    b.import(&v, &[&first]);
    assert_eq!(read_seats(&b.view(), &x).expect("in force").members, people_of(&["dan", "eve", "mia"]));
}

/// PJ1 preserves a board-appointed lead through rooting.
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

#[test]
fn a_tie_keeps_the_anchor_parents_when_branches_disagree() {
    let (v, mut m, root) = single();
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
    m.import(&v, &[&attacker]);
    let f = read_in_force(&m.view(), x).expect("in force");
    assert_eq!(f.state, ProjectState::Forked, "the two board branches tie");
    assert_eq!(f.seats.parents, vec![root], "a tie keeps the anchor parents");
}

#[test]
fn a_change_cannot_move_the_projects_home_room() {
    let (v, mut m, root) = single();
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

#[test]
fn a_revision_cannot_seat_a_person_put_out_of_the_vault() {
    let (mut v, mut m, root) = single();
    let x = start(&v, &mut [&mut m], plan("x", &[root], None, &["bob"], &["mia"]));
    v.people.put_out(&person("eve"));
    let seating = change(&v, &m, x, "bob", |r| r.seats.members.push(person("eve")));
    let refused = revise(&m.view(), &seating, &v.handed()).unwrap_err();
    assert_eq!(refused.word, words::NOT_IN_VAULT);
    assert_eq!(read_seats(&m.view(), &x).expect("in force").members, people_of(&["mia"]));
}

#[test]
fn a_seal_from_a_non_owner_arriving_by_receive_does_not_reroot_the_project() {
    let (v, mut m, root) = single();
    let x = start(&v, &mut [&mut m], plan("x", &[root], Some("lou"), &["bob"], &["mia"]));
    let before = read_in_force(&m.view(), x).expect("in force");
    let mut body = draft_seal(&m.view(), x, Moment(12), &v.handed()).expect("a seal's draft");
    body.seats.members.push(person("eve"));
    body.seats = normalized(&body.seats);
    let forged_seal = v.sign(body, "bob");
    m.import(&v, &[&forged_seal]);
    let after = read_in_force(&m.view(), x).expect("in force after the arrival");
    assert_eq!(after.head, before.head, "the project's head is unchanged by a non-owner seal");
    assert_eq!(after.seats, before.seats, "the seats in force do not take the seal's seats");
    assert!(after.quarantined.contains(&(forged_seal.id(), words::SEAL_OWNER_ONLY)), "the seal is set aside as not an Owner's");
}

/// Lead Lou, board member Nia and member Mia inherit Cat and Bob's parent board.
fn family(v: &Vault, machines: &mut [&mut Machine]) -> (ProjectId, ProjectId, ProjectId) {
    let root = rooted(v, machines);
    let parent = start(v, machines, plan("parent", &[root], Some("cat"), &["bob"], &["mia"]));
    let child = start(v, machines, plan("child", &[parent], Some("lou"), &["nia"], &["mia"]));
    (root, parent, child)
}

fn fork(v: &Vault, m: &mut Machine, child: ProjectId) {
    let a = change(v, m, child, "nia", |r| r.seats.members.push(person("dan")));
    let b = change(v, m, child, "bob", |r| r.seats.members.push(person("eve")));
    m.apply(revise(&m.view(), &a, &v.handed()).unwrap());
    m.import(v, &[&b]);
    assert_eq!(read_in_force(&m.view(), child).unwrap().state, ProjectState::Forked);
}

#[test]
fn rename_refuses_unreadable_stale_forked_and_put_out_states_and_keeps_older_entity_rows() {
    let v = Vault::new();
    let (mut m, mut stale) = (Machine::new("a"), Machine::new("stale"));
    let (root, parent, child) = family(&v, &mut [&mut m, &mut stale]);
    let refused = |machine: &Machine, project, who, handed: Handed, word| {
        let view = machine.view();
        let result = rename(&view, project, "no", person(who), &handed, Moment(20));
        assert_eq!(result.unwrap_err().word, word);
    };
    let missing = ProjectId::of(&[b"missing project"]);
    refused(&m, missing, "ann", v.handed(), words::UNKNOWN_PROJECT);
    let mut absent = v.people.clone();
    absent.put_out(&person("lou"));
    let removed = Handed::new(&absent, [person("ann")], true);
    refused(&m, child, "lou", removed, words::NOT_IN_VAULT);

    // An unreadable parent grants no rank in its child.
    let rev = change(&v, &stale, parent, "bob", |r| r.seats.members.push(person("dan")));
    let key = revision_key(parent, rev.id());
    stale.apply(Batch::new().put(Draft::of(key, KIND_REVISION, rev.body.place, &rev)));
    assert_eq!(read_in_force(&stale.view(), parent), None);
    refused(&stale, child, "cat", v.handed(), words::RENAME_LEAD_OR_BOARD_ONLY);
    refused(&stale, parent, "cat", v.handed(), words::UNKNOWN_PROJECT);
    fork(&v, &mut m, child);
    refused(&m, child, "ann", v.handed(), words::FORKED);
    for machine in [&m, &stale] {
        for (project, label) in [(parent, "parent"), (child, "child")] {
            let (_, row) = core_rows::memory::read_entity(&machine.view(), &EntityId(project.0)).unwrap();
            assert_eq!(row.label, label);
        }
    }

    // Pre-text_version positional bytes.
    let fields = BTreeMap::from([("note".to_string(), "kept".to_string())]);
    let old_entity = (KIND_PROJECT, "Legacy Name", &fields, 2u8);
    let parent_place = read_in_force(&m.view(), parent).expect("parent").place;
    let key = RowKey::by_id(TABLE_ENTITY, parent.0);
    m.apply(Batch::new().put(Draft::of(key, KIND_PROJECT, parent_place, &old_entity)));
    let before = m.view();
    let edit = rename(&before, parent, "Migrated Free", person("cat"), &v.handed(), Moment(25));
    m.apply(edit.unwrap());
    let (after_row, after_body) = core_rows::memory::read_entity(&m.view(), &EntityId(parent.0)).unwrap();
    assert_eq!(after_row.place, parent_place);
    assert_eq!(after_body.kind, KIND_PROJECT);
    assert_eq!(after_body.label, "Migrated Free");
    assert_eq!(after_body.fields, fields);
    assert_eq!(after_body.level, 2);
    assert_eq!(read_in_force(&m.view(), parent), read_in_force(&before, parent));
    assert_eq!(history(&m.view(), parent), history(&before, parent));
    let shown = children(&m.view(), root).into_iter().find(|c| c.project == parent).unwrap();
    assert_eq!(shown.name.as_deref(), Some("Migrated Free"));
}

#[test]
fn unreadable_face_field_hands_none_and_unreadable_entity_row_refuses_writes() {
    let (v, mut m, p) = single();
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
    let (_, _, p) = family(&v, &mut [&mut m]);
    let set = |m: &Machine, who, expected| {
        set_goal_spec(&m.view(), p, goal_draft(), expected, person(who), &v.handed(), Moment(8))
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

    fork(&v, &mut m, p);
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

    fn extra_axis(d: &mut GoalSpecDraft, like: usize, name: impl Into<String>) {
        d.axes.push(GoalAxisSpec { name: name.into(), ..d.axes[like].clone() });
    }
    fn extra_preference(d: &mut GoalSpecDraft, when: String) {
        d.preferences.push(GoalPreference { when: Some(when), ..d.preferences[0].clone() });
    }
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
    reject(|d| extra_axis(d, 1, " "));
    reject(|d| d.axes[0].unit = Some(" ".into()));
    reject(|d| d.axes[0].target = Some("x".repeat(257)));
    reject(|d| d.axes.push(d.axes[0].clone()));
    reject(|d| extra_axis(d, 0, "accuracy"));
    reject(|d| d.preferences[0].prefer = "accuracy".into());
    reject(|d| d.preferences[0].over = "unknown".into());
    reject(|d| d.preferences[0].over = "Accuracy".into());
    reject(|d| d.preferences[0].when = Some(" ".into()));
    reject(|d| d.preferences[0].note = Some("x".repeat(513)));
    reject(|d| {
        extra_preference(d, "offline".into());
        d.preferences[1].note = None;
    });
    reject(|d| {
        for i in 2..65 {
            extra_axis(d, 1, i.to_string());
        }
    });
    reject(|d| {
        for i in 1..65 {
            extra_preference(d, i.to_string());
        }
    });
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(16))]

    #[test]
    fn b10_goal_spec_only_advances_from_an_intact_local_revision(previous in 1u64..u64::MAX) {
        use core_rows::memory::{entity_draft, read_entity};
        let (v, mut m, p) = single();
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
