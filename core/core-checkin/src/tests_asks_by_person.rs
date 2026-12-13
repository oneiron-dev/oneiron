//! Row m3-go-open-asks-read-by-person: a person's open asks read through Check-in's index of the
//! waiting asks by person ([`ASKS_BY_PERSON`], kept in memory by the store) are the asks the scan
//! of every ask kept before, at every moment as the asks change and from a snapshot taken at any
//! of them; and the rows read are the person's own asks, however many asks the vault holds.

use super::*;
use core_base::register::Name;
use core_rows::store::{Row, RowIndex, RowKey};
use std::cell::Cell;

/// A view of one snapshot that counts the rows it hands out; `by_index: false` reads as every
/// view did before the row, with no index (each ask scanned).
struct Read<'a> {
    view: &'a dyn View,
    by_index: bool,
    rows: Cell<usize>,
}

impl<'a> Read<'a> {
    fn new(view: &'a dyn View, by_index: bool) -> Read<'a> {
        Read {
            view,
            by_index,
            rows: Cell::new(0),
        }
    }
    fn counted<T>(&self, rows: Vec<T>) -> Vec<T> {
        self.rows.set(self.rows.get() + rows.len());
        rows
    }
}

impl View for Read<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.counted(self.view.get(key).into_iter().collect()).pop()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.counted(self.view.scan(table, prefix))
    }
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        let rows = self.view.indexed(index, key).filter(|_| self.by_index)?;
        Some(self.counted(rows))
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

const PEOPLE: [&str; 6] = ["holder1", "holder2", "owner1", "owner2", "agent", "nobody"];

fn with_index() -> Vault {
    let mut v = Vault::new();
    v.handle.keep_index(ASKS_BY_PERSON);
    v
}

/// Each person's list at this moment, read by the index; the same as the scan of every ask reads.
fn lists_at(view: &Snapshot) -> Vec<Vec<OpenAsk>> {
    let mut lists = Vec::new();
    for name in PEOPLE {
        let who = person(name);
        assert!(
            view.indexed(&ASKS_BY_PERSON, &who.0.to_stored()).is_some(),
            "the store keeps the index"
        );
        let by_index = open_asks(&Read::new(view, true), who);
        assert_eq!(
            by_index,
            open_asks(&Read::new(view, false), who),
            "{name} at commit {}",
            view.seq()
        );
        lists.push(by_index);
    }
    lists
}

fn ids(list: &[OpenAsk]) -> Vec<(AskId, AskState, bool)> {
    list.iter().map(|a| (a.id, a.state, a.may_object)).collect()
}

fn erase_by(owner: &str) -> (Act, Asker) {
    (
        act(classes::ERASE, &[effects::ERASE], Undo::OneWay),
        Asker {
            kind: PersonKind::Human,
            ..asker(owner)
        },
    )
}

/// An Owner's erase with two Owners: the actor confirms, the other may object inside the window.
fn own_proof(v: &mut Vault, held: &str) -> AskId {
    let (a, by) = erase_by("owner1");
    let owner1 = actor("owner1", PersonKind::Human, roles::OWNER);
    let Decision::Ask(mut plan) =
        decide_for(&a, &owner1, &yes(), &mode_in(Mode::NeverAsk), None, 2)
    else {
        panic!("an Owner's erase with two Owners is held")
    };
    plan.proof.window_ms = Some(5_000);
    let none = BTreeMap::new();
    let values = LadderValues {
        spawn_parent: None,
        companion_of: None,
        seats: None,
        pays: None,
        holders: Vec::new(),
        owners: vec![person("owner1"), person("owner2")],
        affected: Vec::new(),
        candidates: &none,
    };
    let rows = ModeRows::default();
    let chain = chain_of("p1", None);
    let l = ladder(
        plan.to,
        &values,
        &a,
        &by.never_answers(),
        &rows,
        &shipped_role_defaults(),
        &chain,
        1_000,
    );
    v.open(
        &plan,
        &Act {
            held_act: id(held),
            ..a
        },
        &by,
        l,
        0,
    )
}

#[test]
fn the_index_lists_what_the_scan_of_every_ask_lists_as_the_asks_change() {
    let mut v = with_index();
    let mut seen: Vec<(Snapshot, Vec<Vec<OpenAsk>>)> = Vec::new();
    let mut at = |v: &Vault| {
        let now = v.view();
        let lists = lists_at(&now);
        seen.push((now, lists.clone()));
        lists
    };
    at(&v);
    let plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    let held = |n: &str| Act {
        held_act: id(n),
        ..act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent)
    };
    let a = v.open(&plan, &held("a"), &asker("agent"), two_rungs(), 0);
    let b = v.open(&plan, &held("b"), &asker("agent"), two_rungs(), 0);
    let lists = at(&v);
    let mut both = vec![(a, AskState::Open, false), (b, AskState::Open, false)];
    both.sort_by_key(|(id, ..)| *id);
    assert_eq!(ids(&lists[0]), both, "in ask-id order");
    assert!(lists[2].is_empty(), "the Owners' rung is not reached yet");
    let c = own_proof(&mut v, "c");
    let lists = at(&v);
    assert_eq!(
        ids(&lists[3]),
        vec![(c, AskState::Open, true)],
        "the other Owner may object"
    );
    // The wait of the first rung ends with no answer: the ask climbs to the Owners.
    v.apply(on_due(&v.view(), a, &here(1_000)).unwrap())
        .unwrap();
    let lists = at(&v);
    assert!(
        ids(&lists[2]).contains(&(a, AskState::Open, false)),
        "the Owners' rung is reached"
    );
    // An answer settles one; the others stay.
    v.apply(
        answer(
            &v.view(),
            &given(b, "holder1", Reply::ApproveOnce),
            &live(),
            &here(1_100),
        )
        .unwrap()
        .batch,
    )
    .unwrap();
    let lists = at(&v);
    assert!(
        !ids(&lists[0]).iter().any(|(id, ..)| *id == b),
        "an answered ask is no one's to answer"
    );
    // His confirm inside the window, the other Owner's objection, the window's end: held by it.
    let confirmed = answer(
        &v.view(),
        &given(c, "owner1", Reply::ApproveOnce),
        &live(),
        &here(10),
    )
    .unwrap();
    v.apply(confirmed.batch).unwrap();
    at(&v);
    v.apply(object(&v.view(), c, person("owner2"), true, &here(20)).unwrap())
        .unwrap();
    at(&v);
    v.apply(on_due(&v.view(), c, &here(5_000)).unwrap())
        .unwrap();
    let lists = at(&v);
    assert_eq!(v.ask(c).state, AskState::HeldByObjection);
    assert!(
        ids(&lists[2])
            .iter()
            .any(|(id, state, _)| *id == c && *state == AskState::HeldByObjection)
    );
    // The ladder used up in silence: held, every rung reached.
    v.apply(on_due(&v.view(), a, &here(2_000)).unwrap())
        .unwrap();
    let lists = at(&v);
    assert!(ids(&lists[1]).contains(&(a, AskState::Held, false)));
    v.apply(
        end_objection(
            &v.view(),
            c,
            &ObjectionEnd::TakenBack {
                by: person("owner2"),
            },
            &here(6_000),
        )
        .unwrap(),
    )
    .unwrap();
    at(&v);
    // A new ask; a person erased leaves every ask they were on; then a withdraw and a deny.
    let d = v.open(&plan, &held("d"), &asker("agent"), two_rungs(), 7_000);
    at(&v);
    v.apply(erase_person(&v.view(), person("holder2"))).unwrap();
    let lists = at(&v);
    assert!(lists[1].is_empty(), "the erased holder is on no ask");
    v.apply(withdraw(&v.view(), a, WithdrawReason::RunCancelled, &here(7_100)).unwrap())
        .unwrap();
    at(&v);
    v.apply(
        answer(
            &v.view(),
            &given(d, "holder1", Reply::Deny),
            &live(),
            &here(7_200),
        )
        .unwrap()
        .batch,
    )
    .unwrap();
    let lists = at(&v);
    assert!(
        lists.iter().all(Vec::is_empty),
        "every ask is closed: {lists:?}"
    );
    // Each snapshot still reads its own moment, by the index, as it did then.
    for (then, kept) in &seen {
        assert_eq!(
            &lists_at(then),
            kept,
            "the snapshot of commit {}",
            then.seq()
        );
    }
}

/// The rows a person's list reads are that person's waiting asks: the same as more asks of other
/// people open and close, where the scan reads every ask the vault holds.
#[test]
fn a_persons_list_reads_their_own_asks_and_not_every_ask() {
    let mut v = with_index();
    let plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    let held = |n: String| Act {
        held_act: id(&n),
        ..act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent)
    };
    for n in 0..3 {
        v.open(
            &plan,
            &held(format!("own {n}")),
            &asker("agent"),
            two_rungs(),
            0,
        );
    }
    let reads = |v: &Vault, by_index: bool| {
        let now = v.view();
        let read = Read::new(&now, by_index);
        let listed = open_asks(&read, person("holder1")).len();
        (listed, read.rows.get())
    };
    assert_eq!(reads(&v, true), (3, 3));
    for seat in 0..30 {
        let rung = Rung {
            kind: RungKind::Holders,
            people: vec![person(&format!("seat {seat}"))],
            waits_ms: Some(1_000),
        };
        let ladder = Ladder {
            rungs: vec![rung],
            skipped: Vec::new(),
        };
        let ask = v.open(
            &plan,
            &held(format!("seat {seat}")),
            &asker("agent"),
            ladder,
            0,
        );
        if seat % 2 == 0 {
            let yes = given(ask, &format!("seat {seat}"), Reply::ApproveOnce);
            v.apply(answer(&v.view(), &yes, &live(), &here(10)).unwrap().batch)
                .unwrap();
        }
        assert_eq!(reads(&v, true), (3, 3), "after seat {seat}");
        assert_eq!(
            reads(&v, false),
            (3, 3 + seat + 1),
            "the scan reads every ask, after seat {seat}"
        );
    }
    // One of the person's own answered: it is filed under them no more, and read no more.
    let own = open_asks(&v.view(), person("holder1"))[0].id;
    let yes = given(own, "holder1", Reply::ApproveOnce);
    v.apply(answer(&v.view(), &yes, &live(), &here(20)).unwrap().batch)
        .unwrap();
    assert_eq!(reads(&v, true), (2, 2));
}
