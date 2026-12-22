//! The table's cut names every task of one place, and the evidence `tasks.steer` `Carry` brings from another table is
//! kept in its source's own order and words, beside the native history and never in its place.
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
use host_home::linked::linked;
use host_node::forms::Forms;
use proofs_host::program::{Home, read, with, word, world};
use proofs_host::seats::{Served, id};
use proofs_host::{holds, refuses, shows};
use serde_json::{Value, json};

/// Numbers no float keeps, and words in an order of their own.
const DETAIL: &str =
    r#"{"steps":9007199254740993,"position":0.0000000000000000000210,"aliases":[{"name":"old"}]}"#;

fn event(seq: u64, action: &str) -> Value {
    json!({"seq": seq, "at": 1_730_000_000_000_u64 + seq, "action": action, "by": id("somebody"), "detail": DETAIL})
}

fn cut(home: &Home) -> Value {
    home.owner("tasks.list", json!({"stamp_only": true}))["cut"].take()
}

fn carry(task: &Value, expected: &Value, events: &[Value]) -> Value {
    let source = id(&format!("the source of {task}"));
    json!({"Carry": {"task": task, "expected": expected, "source": source, "events": events}})
}

fn tries(home: &Home, args: Value) -> Value {
    home.owner("tasks.tries", args)
}

/// The door shows a schema of what goes in and what comes out of every verb it takes words for.
#[test]
fn every_linked_verb_has_the_schema_of_its_forms() {
    let packs = linked();
    let forms = Forms::of(
        &core_gate::tables::core_decl().unwrap(),
        &packs.compiled,
        &packs.forms,
    );
    let mut taken = 0;
    for verb in packs.compiled.iter().flat_map(|pack| &pack.verbs) {
        if forms.rpc_binding(&verb.name).is_some() {
            taken += 1;
            assert!(
                forms.schema(&verb.input).is_some() && forms.schema(&verb.output).is_some(),
                "{}",
                verb.name
            );
        }
    }
    assert!(taken > 300, "{taken}");
}

#[test]
fn table_evidence() {
    let mut home = Served::with(linked, "tasks");
    home.never_ask();
    let empty = cut(&home);
    let task = &home.open_task("keep the table");
    let steer = |change: Value| home.owner("tasks.steer", change);
    let refused = |change: Value, word: &str| {
        let before = cut(&home);
        assert_eq!(home.owner_refused("tasks.steer", change), word);
        assert_eq!(cut(&home), before);
    };
    // Each act of the table moves its stamp; a read does not, and a page beside a cut is the ordinary page.
    let mut last = cut(&home);
    assert_ne!(last["stamp"], empty["stamp"]);
    let mut moves = |what: &str| {
        let now = cut(&home);
        assert_ne!(now["stamp"], last["stamp"], "{what}");
        last = now;
    };
    let question = json!({"objective": "Keep the old route?", "intent": "", "limits": [], "read_first": [], "done_means": ["hold"], "ask_when": []});
    let question = home.task(&home.place, "q41", None, json!({"brief": question}));
    moves("a question of the old kind");
    let answer = json!({"task": question, "expected_revision": 1, "answer": "take the new one"});
    steer(json!({"AnswerLegacyQuestion": answer}));
    moves("its answer");
    let brief = home.owner("tasks.brief", json!({"task": question, "revision": 0}));
    shows!(brief, {"brief": {"done_means": ["hold", "take the new one"]}});
    let mut seen = Vec::new();
    let mut after = Value::Null;
    while seen.len() < 2 {
        let args = json!({"cut": true, "count": 1, "after": after});
        let page = home.owner("tasks.list", args);
        assert_eq!(page["cut"], last);
        seen.push(page["tasks"][0][1]["task"].clone());
        after = page["next"].clone();
    }
    assert!(after.is_null() && seen.contains(task) && seen.contains(&question));

    // The first segment, the same again, and one that goes on from it.
    let (one, two, three) = (event(1, "accepted"), event(2, "result"), event(3, "answer"));
    let segment = carry(task, &last, &[one.clone(), two.clone()]);
    steer(segment.clone());
    refused(segment, "tasks.moved_since_read");
    let now = cut(&home);
    assert_eq!(now["through"], 2);
    steer(carry(task, &now, &[one.clone(), two.clone()]));
    assert_eq!(cut(&home), now);
    steer(carry(task, &now, &[two.clone(), three.clone()]));
    let kept = json!([one, two, three]);
    let history = tries(&home, json!({"task": task}));
    shows!(history, {"entries": kept, "tries": [], "results": [], "state": "Open"});
    let page = |after: Value| {
        let args = json!({"task": task, "page": {"after": after, "count": 2}});
        tries(&home, args)
    };
    let first = page(Value::Null);
    shows!(first, {"entries": [one, two]});
    shows!(page(first["next"].clone()), {"entries": [three], "next": null});

    let now = &cut(&home);
    let other = &home.open_task("another");
    let current = &cut(&home);
    let changed = with(&three, json!({"detail": "{}"}));
    let four = event(4, "noted");
    let large = with(&four, json!({"detail": "x".repeat(16_385)}));
    let mut elsewhere = carry(task, current, std::slice::from_ref(&four));
    elsewhere["Carry"]["source"] = json!(id("another source"));
    let mut taken = carry(other, current, &[event(1, "accepted")]);
    taken["Carry"]["source"] = carry(task, current, &[])["Carry"]["source"].clone();
    let nobody = carry(&json!(id("no task")), current, &[event(1, "accepted")]);
    let segment = |events: &[Value]| carry(task, current, events);
    let same = std::slice::from_ref(&four);
    refused(carry(task, now, same), "tasks.moved_since_read");
    refused(segment(&[large]), "tasks.input_too_large");
    refused(nobody, "tasks.no_such_task");
    // Nothing, another word for an event kept, one twice, a gap, another source, another task's source.
    let twice = [four.clone(), four.clone()];
    let unread = [
        &[][..],
        &[changed, four.clone()],
        &twice,
        &[event(5, "noted")],
    ]
    .map(segment);
    for change in unread.into_iter().chain([elsewhere, taken]) {
        refused(change, "tasks.input_unreadable");
    }

    // A source that ends in a pause is taken only by a task that is paused, and resumes nothing.
    let attempt = home.owner("tasks.take", json!({"task": other}))["attempt"].take();
    home.owner("tasks.pause", json!({"task": other, "attempt": attempt, "reason": "blocked", "head": "ab".repeat(20), "session": "build", "session_id": "one", "via": "kit/pause", "hand_in_seq": null}));
    let open = json!({"detail": r#"{"admission":"open_to_take"}"#});
    let resumed = with(&event(0, "resumed"), open);
    let alone = carry(other, &cut(&home), std::slice::from_ref(&resumed));
    refused(alone, "tasks.not_in_that_state");
    steer(carry(other, &cut(&home), &[resumed, event(1, "paused")]));
    let paused = tries(&home, json!({"task": other}));
    shows!(paused, {"entries": [{"seq": 0}, {"seq": 1}], "pauses": [{"reason": "blocked"}]});
    home.owner_refused("tasks.take", json!({"task": other}));

    // The native history goes on beside the evidence.
    let attempt = home.owner("tasks.take", json!({"task": task}))["attempt"].take();
    home.owner("tasks.finish", json!({"task": task, "attempt": attempt, "result": "a native result", "behind": null, "judged": null}));
    steer(json!({"Reopen": {"task": task, "left": "another route"}}));
    let history = tries(&home, json!({"task": task}));
    shows!(history, {"entries": kept, "results": [{"text": "a native result", "attempt": attempt, "closes": false}]});
    let result = &history["results"][0]["result"];
    assert_eq!(&history["prior_check"]["result"], result);
    let away =
        json!({"verb": "tasks.steer", "place": world(), "args": carry(task, &cut(&home), &[four])});
    refuses!(word(&home.ask("call", away)) => "tasks.no_such_task");
    let member = home.seat("member");
    home.member(&member);
    refuses!(home.refused(&member, "tasks.list", json!({"cut": true})) => "tasks.not_owner");

    // A hole in the evidence is never read over.
    home.close();
    let of_task = read::<Id>(task).to_stored();
    let entry = |key: &&RowKey| key.table.as_str() == "tasks.entry" && holds(&key.key, &of_task);
    let rows = home.machine.stored_rows();
    let hole = json!(rows.iter().map(|(key, _)| key).find(entry).unwrap());
    home.open();
    home.owner("memory.erase", hole);
    let unread = |verb: &str, args: Value| {
        let there =
            || (home.owner_refused(verb, args.clone()) == "tasks.row_unreadable").then_some(());
        home.until("the erase", there);
    };
    unread("tasks.list", json!({"cut": true}));
    unread("tasks.tries", json!({"task": task}));
}
