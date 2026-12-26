//! An ask for an opening among Check-in's asks: only its own answer settles it, by an Owner it reached, on the machine
//! that decides it, for exactly what was asked; of two answers from one snapshot one counts.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_checkin::ask::opening::{self, Evidence, settle};
use core_checkin::*;
use core_grant::Reach;
use core_people::{PersonId, PersonKind, Strength};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Change, Stamp, View, words::STALE};
use core_store::Store;
use laboratory::{id, world};

fn person(label: &str) -> PersonId {
    PersonId(id(label))
}

fn here() -> Here {
    Here {
        machine: id("machine"),
        copy: id("copy"),
        now: Moment(10),
    }
}

/// What the Gate proved of who answers: two Owners live, a person and an agent.
fn evidence(by: PersonId) -> Evidence {
    let owners = [("ann", PersonKind::Human), ("bot", PersonKind::Agent)];
    Evidence {
        verified: Some(by),
        live_owners: owners.map(|(name, kind)| (person(name), kind)).into(),
        frozen_write: true,
        grant_decision: false,
    }
}

#[test]
fn opening_checkin_moves() {
    let (store, mut writer) = Store::open_in_memory();
    writer.keep_index(ASKS_BY_PERSON);
    let mut apply = |batch: Batch| {
        let stamp = Stamp {
            who: id("gate"),
            when: here().now,
            basis: id("call"),
            machine: here().machine,
        };
        let applied = writer.apply(Change::from_batch(batch, &stamp));
        applied.map(|_| ()).map_err(|refusal| refusal.word)
    };
    let act = Act {
        held_act: id("held"),
        effect: id("effect"),
        class: classes::REVERSIBLE_WORK,
        reaches: Default::default(),
        undo: Undo::Undoable,
        reach: Reach::Vault,
        place: world("here"),
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    };
    let asker = Asker {
        person: person("asker"),
        kind: PersonKind::Agent,
        lineage: [person("parent").0].into(),
        fork: Some(person("fork").0),
        run: None,
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    let owners = ["ann", "bot", "fork", "parent"].map(person);
    let opened = opening::open(&store.snapshot(), &act, &asker, &owners, false, &here());
    let (row, batch) = opened.unwrap();
    apply(batch).unwrap();
    // It reaches the Owners who are not the asker's own, and waits for them without end.
    let mut reached = vec![person("ann"), person("bot")];
    reached.sort();
    assert_eq!((row.reached(), row.silence), (reached, Silence::Hold));

    let given = |by: &str, proof| AnswerGiven {
        ask: row.id,
        effect: act.effect,
        by: person(by),
        reply: Reply::ApproveOnce,
        proof,
        strength: Strength::Key,
    };
    let view = store.snapshot();
    let (hand, key) = (ProofKind::ConfirmByHand, ProofKind::HolderKey);
    let ann = given("ann", hand);
    let refused = |given: &AnswerGiven, evidence: &Evidence, here: &Here| {
        settle(&view, given, evidence, here).is_err()
    };
    for by in ["parent", "fork", "stranger"] {
        let mut now = evidence(person(by));
        now.live_owners.insert(person(by), PersonKind::Human);
        assert!(
            refused(&given(by, key), &now, &here()),
            "{by} was not asked"
        );
    }
    let by_ann = evidence(person("ann"));
    let elsewhere = Here {
        machine: id("another machine"),
        ..here()
    };
    assert!(refused(&ann, &by_ann, &elsewhere));
    assert!(refused(&ann, &evidence(person("bot")), &here()));
    assert!(refused(
        &given("bot", hand),
        &evidence(person("bot")),
        &here()
    ));
    let mut no_owner = by_ann.clone();
    no_owner.live_owners.remove(&person("ann"));
    assert!(refused(&ann, &no_owner, &here()));
    let any_right = AnswererNow {
        may_answer: true,
        live_holders: Default::default(),
    };
    assert!(
        answer(&view, &ann, &any_right, &here()).is_err(),
        "no ordinary answer"
    );

    let first = settle(&view, &ann, &by_ann, &here()).unwrap().0;
    let second = settle(&view, &given("bot", key), &evidence(person("bot")), &here());
    apply(first).unwrap();
    assert_eq!(apply(second.unwrap().0), Err(STALE));
    let settled = store.snapshot();
    let again = settle(&settled, &ann, &by_ann, &here()).unwrap();
    assert_eq!(again, (Batch::new(), false));
    assert!(open_asks(&settled, person("ann")).is_empty());
    assert_eq!(settled.markers(&WORK_SETTLED).len(), 1);
}
