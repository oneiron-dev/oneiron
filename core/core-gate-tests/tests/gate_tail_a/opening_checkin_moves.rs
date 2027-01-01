use crate::laboratory::{id, world};
use core_checkin::ask::opening::{self, Evidence, settle};
use core_checkin::words::*;
use core_checkin::*;
use core_grant::Reach;
use core_people::{PersonId, PersonKind, Strength};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Change, Stamp, words::STALE};
use core_store::Store;

fn person(label: &str) -> PersonId {
    PersonId(id(label))
}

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
    let here = Here {
        machine: id("machine"),
        copy: id("copy"),
        now: Moment(10),
    };
    let (store, mut writer) = Store::open_in_memory();
    writer.keep_index(ASKS_BY_PERSON);
    let mut apply = |batch: Batch| {
        let stamp = Stamp {
            who: id("gate"),
            when: here.now,
            basis: id("call"),
            machine: here.machine,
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
        run: Some(person("run").0),
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    let owners = ["ann", "bot", "asker", "run", "fork", "parent"].map(person);
    let opened = opening::open(&store.snapshot(), &act, &asker, &owners, false, &here);
    let (row, batch) = opened.unwrap();
    apply(batch).unwrap();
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
    let refusal = |given: &AnswerGiven, facts: &Evidence, at: &Here| {
        settle(&view, given, facts, at).unwrap_err().word
    };
    for by in ["asker", "run", "parent", "fork", "stranger"] {
        let mut now = evidence(person(by));
        now.live_owners.insert(person(by), PersonKind::Human);
        let expected = if by == "stranger" {
            NOT_ON_RUNG
        } else {
            OWN_ASK
        };
        assert_eq!(refusal(&given(by, key), &now, &here), expected, "{by}");
    }
    let by_ann = evidence(person("ann"));
    let by_bot = evidence(person("bot"));
    let elsewhere = Here {
        machine: id("another machine"),
        ..here
    };
    assert_eq!(refusal(&ann, &by_ann, &elsewhere), WRONG_MACHINE);
    let other = AnswerGiven {
        effect: id("other"),
        ..ann.clone()
    };
    assert_eq!(refusal(&other, &by_ann, &here), OTHER_EFFECT);
    assert_eq!(refusal(&ann, &by_bot, &here), PROOF_NOT_ACCEPTED);
    assert_eq!(
        refusal(&given("bot", hand), &by_bot, &here),
        PROOF_NOT_ACCEPTED
    );
    let mut no_owner = by_ann.clone();
    no_owner.live_owners.remove(&ann.by);
    assert_eq!(refusal(&ann, &no_owner, &here), NOT_AN_OWNER);
    let any_right = AnswererNow {
        may_answer: true,
        live_holders: Default::default(),
    };
    assert_eq!(
        answer(&view, &ann, &any_right, &here).unwrap_err().word,
        PROOF_NOT_ACCEPTED
    );

    let first = settle(&view, &ann, &by_ann, &here).unwrap().0;
    let second = settle(&view, &given("bot", key), &by_bot, &here).unwrap().0;
    apply(first).unwrap();
    assert_eq!(apply(second), Err(STALE));
    let settled = store.snapshot();
    let again = settle(&settled, &ann, &by_ann, &here).unwrap();
    assert_eq!(again, (Batch::new(), false));
    assert!(open_asks(&settled, person("ann")).is_empty());
    assert_eq!(settled.markers(&WORK_SETTLED).len(), 1);
}
