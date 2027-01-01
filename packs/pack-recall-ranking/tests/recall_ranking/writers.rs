use crate::memory::{claim_input, entity, record_input};
use crate::set_up::*;
use core_gate::core_body::part_a::memory::{
    PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput, STATE_CLAIM, StateClaimInput,
};
use core_memory::contact::KIND_CONTACT;
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_pack_api::base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{Source, WriterClass};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::arms;
use pack_recall_ranking::forms::{ArmRow, ArmRows, AskArgs, Clock, Reply, Step, TimeWindow};
use proofs_host::linking_pack::{KIND_NODE, PUT, WALK};
use proofs_host::{Reach, Steps, Vault};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const KINDS: [Name; 4] = [KIND_RECORD, KIND_CONTACT, KIND_CLAIM, KIND_NODE];
const QUESTION: &str = "heron count";

const OCCURRED: Moment = Moment(1_546_300_800_000);

struct Wrote {
    record: RowKey,
    contact: RowKey,
    claim: RowKey,
    node: RowKey,
    note: RowKey,
}

impl Wrote {
    fn rows(&self) -> BTreeSet<RowKey> {
        let rows = [&self.record, &self.contact, &self.claim, &self.node];
        rows.into_iter().cloned().collect()
    }
}

// Both writers credit the other in text and fields. Only the Gate knows who wrote what.
fn written(steps: &Steps) -> (Vault, [Wrote; 2]) {
    let mut vault = opened_with_links_behind(steps);
    let agent = vault.let_in_agent("Scribe", Some(home()));
    vault.name_agent(agent.person);
    vault.give(
        Holder::person(agent.person),
        None,
        &[PUT],
        Reach::At(home()),
    );
    let (owner, scribe) = ("the Owner", "the agent");
    let both = [
        (None, Source::UserStated, owner, scribe, "facts.counts"),
        (
            Some(agent.key),
            Source::Generated,
            scribe,
            owner,
            "facts.recounts",
        ),
    ];
    let mut about = None;
    let wrote = both.map(|(who, source, by, other, predicate)| {
        let text = format!("a heron count that {other} wrote");
        let origin = |what: &str| format!("the {what} by {by}");
        let fields = BTreeMap::from([("writer".to_owned(), other.to_owned())]);
        let level = level::PRIVATE;
        let record = PutRecordInput {
            fields: fields.clone(),
            source,
            occurred: Some(OCCURRED),
            ..record_input(origin("record"), &text)
        };
        let record = at_home(&mut vault, who, PUT_RECORD, &record);
        let contact = PutEntityInput {
            fields,
            level,
            ..entity(KIND_CONTACT, origin("contact"), &text)
        };
        let contact: RowKey = at_home(&mut vault, who, PUT_ENTITY, &contact);
        let id = Id::from_stored(&contact.key).expect("an entity's key is its id");
        let subject = *about.get_or_insert(id);
        let claim = StateClaimInput {
            source,
            ..claim_input(subject, predicate, &text, origin("claim"))
        };
        let claim = at_home(&mut vault, who, STATE_CLAIM, &claim);
        let (of_node, near) = (origin("node"), embedded([1.0, 0.0]));
        let named = (of_node.as_str(), text.as_str());
        let node = node_with_vector(&mut vault, steps, who, named, (home(), level), &near);
        let from = format!("from the record by {by}");
        let note = derived(&mut vault, &from, "a note", &record);
        Wrote {
            record,
            contact,
            claim,
            node,
            note,
        }
    });
    (vault, wrote)
}

fn hands_in(steps: &Steps, rows: &BTreeSet<RowKey>) {
    let found = rows.iter().map(|key| ArmRow {
        key: key.clone(),
        score: 1.0,
    });
    let found = ArmRows {
        rows: found.collect(),
        stopped_at_limit: false,
    };
    return_walk(steps, &found);
}

fn keys(reply: &Reply) -> Vec<RowKey> {
    reply.rows.iter().map(|row| row.key.clone()).collect()
}

#[test]
fn every_read_serves_the_rows_of_the_writers_asked_for_and_no_other() {
    let steps = Steps::default();
    let (mut vault, [owner, agent]) = written(&steps);
    let notes = [owner.note.clone(), agent.note.clone()];
    let mut by_the_owner = owner.rows();
    by_the_owner.extend(notes.clone());
    let everything = &by_the_owner | &agent.rows();
    let whole = [by_the_owner, agent.rows()];
    let one = |row: &RowKey| BTreeSet::from([row.clone()]);

    let leg = |leg: Value| by_leg(QUESTION, leg);
    let near = embedded([1.0, 0.0]);
    let by_vector = AskArgs {
        vector: Some(near.vector),
        vector_space: Some(near.space),
        ..leg(json!({ "read": arms::VECTOR }))
    };
    let window = TimeWindow {
        clock: Clock::Learned,
        ..TimeWindow::default()
    };
    let occurred = TimeWindow {
        from_ms: Some(OCCURRED.0),
        until_ms: Some(OCCURRED.0 + 1),
        clock: Clock::Occurred,
    };
    let about = [&owner.contact];
    let records = [one(&owner.record), one(&agent.record)];
    let claims = [one(&owner.claim), one(&agent.claim)];
    let by_time = |window| leg(json!({ "read": arms::TIME, "window": window }));
    let reads = [
        (
            leg(json!({ "read": arms::WORDS })),
            [owner.rows(), agent.rows()],
        ),
        (by_vector, [one(&owner.node), one(&agent.node)]),
        (by_time(window), whole.clone()),
        (by_time(occurred), records.clone()),
        (leg(json!({ "read": arms::WALK, "seeds": about })), claims),
        (
            leg(json!({ "read": arms::SOURCES, "seeds": notes })),
            records,
        ),
        (leg(json!({ "read": arms::RANKED })), whole.clone()),
        (leg(json!({ "read": WALK })), whole.clone()),
        (light(QUESTION), whole.clone()),
        (light(""), whole),
    ];
    for (asked, [by_human, by_agent]) in reads {
        let mut served = |classes: Option<Vec<WriterClass>>, rows: Option<u32>| {
            hands_in(&steps, &everything);
            let asked = AskArgs {
                kinds: KINDS.to_vec(),
                writer_classes: classes,
                rows,
                ..asked.clone()
            };
            BTreeSet::from_iter(keys(&ask(&mut vault, &asked)))
        };
        let (question, plan) = (&asked.question, &asked.plan);
        let either = &by_human | &by_agent;
        let both = [WriterClass::Human, WriterClass::Agent];
        for classes in [None, Some(Vec::new()), Some(both.to_vec())] {
            let rows = served(classes.clone(), None);
            assert_eq!(rows, either, "{classes:?} {question:?} {plan:?}");
        }
        for (class, theirs) in both.into_iter().zip([by_human, by_agent]) {
            let rows = served(Some(vec![class]), None);
            assert_eq!(rows, theirs, "{class:?} {question:?} {plan:?}");
            let first = served(Some(vec![class]), Some(1));
            assert!(
                first.len() == 1 && first.is_subset(&theirs),
                "{class:?} {question:?} {plan:?}: {first:?}"
            );
        }
    }
}

#[test]
fn a_step_holds_to_the_writers_of_the_ask_it_goes_on_from() {
    let (mut vault, [owner, agent]) = written(&Steps::default());
    let asked = AskArgs {
        kinds: KINDS.to_vec(),
        writer_classes: Some(vec![WriterClass::Agent]),
        rows: Some(1),
        ..by_leg(QUESTION, json!({ "read": arms::WORDS }))
    };
    let mut reply = step(&mut vault, None, Step::Search(asked));
    let mut served = keys(&reply);
    for _ in 0..5 {
        reply = step(&mut vault, reply.handle, Step::Continue);
        served.extend(keys(&reply));
    }
    served.sort();
    assert_eq!(served, Vec::from_iter(agent.rows()), "each once");

    let behind = |note: &RowKey| Step::Drill { row: note.clone() };
    for (next, rows) in [
        (behind(&agent.note), vec![agent.record.clone()]),
        (behind(&owner.note), Vec::new()),
        (expand(&agent.record), vec![agent.record]),
        (expand(&owner.record), Vec::new()),
    ] {
        let told = format!("{next:?}");
        let reply = step(&mut vault, reply.handle.clone(), next);
        assert_eq!(keys(&reply), rows, "{told}");
    }
}
