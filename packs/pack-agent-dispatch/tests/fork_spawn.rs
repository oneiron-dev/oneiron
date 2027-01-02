//! Gate behavior of unnamed, role and one-shot forks.

#[path = "fork_spawn/bench.rs"]
mod bench;
#[path = "fork_spawn/bounds.rs"]
mod bounds;
#[path = "fork_spawn/context.rs"]
mod context;
#[path = "fork_spawn/definitions.rs"]
mod definitions;
#[path = "fork_spawn/kagebunshin.rs"]
mod kagebunshin;
#[path = "fork_spawn/saved_apart.rs"]
mod saved_apart;
#[path = "runs/seat.rs"]
pub mod seat;
#[path = "fork_spawn/substitution.rs"]
mod substitution;
#[path = "fork_spawn/wire.rs"]
mod wire;

use bench::*;
use core_gate::types::ReceiptEnd;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
use definitions::{Patch, Resolved, bytes};
use pack_agent_definitions::forms::{
    Definition, DialValue, MadeFromArgs, MadeSeen, SwitchArgs, VersionRef,
};
use pack_agent_definitions::{verbs as saved, words as refusals};
use pack_agent_dispatch::verbs::SPAWN;
use pack_agent_dispatch::{kinds, words};
use pack_notes::verbs::{ARCHIVE, CREATE};
use pack_tasks::keys::FORK_TEMPLATE;
use seat::{Receipts, create_note, definition_fields, step};

const APPLIED: (ReceiptEnd, Option<String>) = (ReceiptEnd::Applied, None);
const NARROWED: &str = "gate.run_narrowed";

#[test]
fn a_fork_of_its_own_is_the_callers_exact_resident() {
    let mut bench = Bench::today(lead(&[CREATE]));
    let (place, child) = (bench.place, bench.child("again"));
    let does = vec![note("Said by the fork", place)];
    bench.script.script_child(child, does);
    let own = bench.fork(("solo", None, None), "again");
    let role = bench.fork(("reviewer", Some("critic"), None), "role");
    bench.go(vec![own, role]);

    let first = bench.tries(child).swap_remove(0);
    let start = first
        .child
        .expect("a child is told what it was started from");
    assert_eq!(first.agent, bench.agent);
    assert_eq!(start.parent, Some(bench.run));
    assert_eq!(start.definition, bench.lead.definition);
    assert_eq!(start.version, bench.lead.version);
    assert!(bench.titles().contains(&"Said by the fork".to_owned()));
    assert_eq!(bench.ends(&CREATE), [APPLIED]);

    assert!(bench.tries(bench.child("role")).is_empty());
    let unsaved = refusals::NO_SUCH_DEFINITION;
    assert_eq!(bench.refused(&SPAWN, unsaved.as_str()), 1);
    assert_eq!(bench.ends(&SPAWN).len(), 2);

    let definition = bench.lead.definition;
    let args = MadeFromArgs { definition };
    let made: Vec<MadeSeen> = bench.vault.owner(saved::MADE_FROM, &args, place);
    assert_eq!(made.len(), 1, "one resident, admitted once: {made:?}");
    assert!(bench.vault.open_asks().is_empty());
    let effects = Receipts::read(&bench.vault.stored_rows());
    let admissions = effects.get(&saved::ADMIT);
    let admitted = admissions.iter().filter(|r| r.end == ReceiptEnd::Applied);
    assert_eq!(admitted.count(), 1);
}

#[test]
fn a_role_and_a_change_start_with_less_power_and_leave_a_trace() {
    let mut bench = Bench::under(lead(&[CREATE, ARCHIVE]), None);
    let place = bench.place;
    // The lead was never given the power of `agentdef.set_off`.
    let critic = bench.save("critic", &[saved::GET, CREATE, saved::SET_OFF]);
    let less = Patch {
        verbs: Some(vec![saved::GET, CREATE]),
        ..added(WORDS)
    };
    let launches: [(&str, Choice<'_>); 3] = [
        ("own", ("solo", None, None)),
        ("role", ("reviewer", Some("critic"), None)),
        ("change", ("solo", None, Some(less.clone()))),
    ];
    let (mut steps, mut children) = (Vec::new(), Vec::new());
    for (key, choice) in launches {
        let child = bench.child(key);
        let old = create_note(&mut bench.vault, &format!("Old {key}"), "to go", place);
        let definition = bench.lead.definition;
        let does = vec![
            note(&format!("Said by {key}"), place),
            archive(&old, place),
            step(saved::SET_OFF, bytes(&SwitchArgs { definition }), place),
            trace(child, place),
        ];
        bench.script.script_child(child, does);
        steps.push(bench.fork(choice, key));
        children.push((key, child, old));
    }
    bench.go(steps);

    let titles = bench.titles();
    for (key, child, old) in &children {
        let first = bench.tries(*child).swap_remove(0);
        assert_eq!(first.agent, bench.agent, "{key}");
        let start = first.child.expect("a child's start");
        let from = VersionRef {
            definition: start.definition,
            version: start.version,
        };
        assert_eq!((start.parent, from), (Some(bench.run), bench.lead), "{key}");
        assert!(titles.contains(&format!("Said by {key}")), "{titles:?}");
        assert_eq!(bench.is_archived(old), *key == "own", "{key}");
    }
    assert_eq!(bench.refused(&ARCHIVE, NARROWED), 2);
    assert_eq!(bench.refused(&saved::SET_OFF, NARROWED), 3);

    let chosen = bench.desk.chosen();
    let [own, role, change] = chosen.as_slice() else {
        panic!("three launches: {chosen:?}")
    };
    let told = |resolved: &Resolved| resolved.fields.instructions.clone();
    assert_eq!(own.chain, [bench.lead]);
    assert_eq!(told(own), "instructions for lead");
    assert_eq!(role.chain, [critic]);
    assert_eq!(told(role), "instructions for critic");
    assert_eq!(change.chain, [bench.lead]);
    assert!(told(change).starts_with("instructions for lead"));
    assert!(told(change).ends_with(WORDS));
    assert_eq!(change.delta, Some(less));

    // The words of the change stand once, in the Gate's own row.
    assert_eq!(bench.holding_the_words(), ["gate.run_fork (gate.run_fork)"]);

    // The role moves on. What was launched does not.
    let moved = Definition {
        instructions: "another role altogether".into(),
        ..definition_fields("critic", vec![CREATE], None)
    };
    bench.save_after(Some(critic), moved);
    bench.vault.reopen();
    let again = |(_, child, _): &(&str, Id, RowKey)| trace(*child, place);
    bench.go(children.iter().map(again).collect());
    for ((key, child, _), chosen) in children.iter().zip([own, role, change]) {
        let twice = [chosen.clone(), chosen.clone()];
        assert_eq!(bench.desk.traces(*child), twice, "{key}");
    }
    assert_eq!(bench.desk.chosen().len(), 3, "a trace chooses nothing");
}

#[test]
fn the_first_choice_that_is_there_is_taken() {
    let dial = DialValue {
        key: FORK_TEMPLATE,
        value: map(&[
            ("reviewer", "scribe"),
            ("editor", "scribe"),
            ("singer", "scribe"),
            ("dancer", "nobody"),
        ]),
    };
    let fields = Definition {
        dials: vec![dial],
        ..lead(&[CREATE])
    };
    let steering = proofs_host::Steps::default();
    let dispatch = proofs_host::Steered::new(pack_agent_dispatch::body(), steering.clone());
    let mut bench = Bench::with_dispatch(dispatch, proofs_host::Build::default(), fields, None);
    for name in ["critic", "scribe", "poet"] {
        bench.save(name, &[CREATE]);
    }
    bench.set(&[("reviewer", "critic"), ("singer", "nobody")]);
    let change = added(WORDS);
    let cases: [(Choice<'_>, Option<&str>); 7] = [
        (("reviewer", Some("poet"), Some(change)), None),
        (("reviewer", Some("poet"), None), Some("poet")),
        (("reviewer", None, None), Some("critic")),
        (("editor", None, None), Some("scribe")),
        (("singer", None, None), None),
        (("dancer", None, None), None),
        (("solo", None, None), None),
    ];
    let (mut steps, mut expected, mut keys) = (Vec::new(), Vec::new(), Vec::new());
    for (choice, template) in cases {
        let key = format!("{} {}", keys.len(), choice.0);
        expected.push((template.map(str::to_owned), choice.2.clone()));
        steps.push(bench.fork(choice, &key));
        keys.push(key);
    }
    let named = unnamed(("reviewer", None, None), &bench.prompt, "named");
    let anchor = (bench.lead.definition, Some(bench.lead.version));
    steps.push(bench.spawn(anchored(anchor, &named)));
    expected.push((None, None));
    keys.push("named".into());
    steps.push(bench.fork(("solo", Some("nobody"), None), "nobody"));
    bench.go(steps);

    assert_eq!(bench.desk.choices(), expected);
    let ends = bench.ends(&SPAWN);
    let applied = ends.iter().filter(|end| **end == APPLIED).count();
    assert_eq!(applied, keys.len(), "{ends:?}");
    let unsaved = refusals::NO_SUCH_DEFINITION;
    assert_eq!(bench.refused(&SPAWN, unsaved.as_str()), 1);
    assert_eq!(ends.len(), keys.len() + 1, "{ends:?}");
    for key in keys {
        let first = bench.tries(bench.child(&key)).swap_remove(0);
        assert_eq!(first.agent, bench.agent, "{key}");
    }
    assert!(bench.tries(bench.child("nobody")).is_empty());

    // Give Dispatch a conflicted Setting. The Gate still sees the dial's "scribe".
    steering.next(SPAWN, |call| {
        let mut cx = call.cx.clone();
        cx.settings.insert(FORK_TEMPLATE, map(&[("editor", "")]));
        let mut call = call;
        call.cx = &cx;
        call.answer()
    });
    bench.go(vec![bench.fork(("editor", None, None), "conflict")]);
    expected.push((None, None));
    assert_eq!(bench.desk.choices(), expected);
    assert_eq!(bench.desk.chosen().last().unwrap().chain, [bench.lead]);
    assert_eq!(bench.refused(&SPAWN, NARROWED), 1);
    assert!(bench.tries(bench.child("conflict")).is_empty());
}

#[test]
fn a_repeat_takes_the_choice_that_was_recorded() {
    let mut bench = Bench::under(lead(&[CREATE]), None);
    let critic = bench.save("critic", &[saved::GET, CREATE]);
    bench.save("scribe", &[saved::GET, CREATE]);
    bench.set(&[("reviewer", "critic")]);
    let (place, child) = (bench.place, bench.child("once"));
    bench
        .script
        .script_child(child, vec![note("Said once", place)]);
    let same = bench.fork(("reviewer", None, None), "once");
    bench.go(vec![same.clone()]);
    let tries = bench.tries(child).len();
    assert!(tries > 0);
    let recorded = |bench: &mut Bench| {
        let mut rows = bench.table(kinds::CHILD.as_str());
        rows.extend(bench.table("gate.run_cut"));
        rows
    };
    let before = recorded(&mut bench);

    bench.set(&[("reviewer", "scribe")]);
    let moved = definition_fields("critic", vec![CREATE], None);
    bench.save_after(Some(critic), moved);
    bench.vault.reopen();
    let other = bench.fork(("reviewer", None, Some(added(WORDS))), "once");
    bench.go(vec![same, other, trace(child, place)]);

    assert_eq!(bench.desk.choices().len(), 1, "a repeat asks for no choice");
    assert_eq!(bench.tries(child).len(), tries, "nothing was queued again");
    assert_eq!(recorded(&mut bench), before);
    assert!(bench.holding_the_words().is_empty());
    let traced = bench.desk.traces(child);
    assert_eq!(traced, bench.desk.chosen());
    assert_eq!(traced[0].chain, [critic]);
    let ends = bench.ends(&SPAWN);
    let applied = ends.iter().filter(|end| **end == APPLIED);
    assert_eq!(applied.count(), 2, "{ends:?}");
    let conflict = words::SPAWN_CONFLICT;
    assert_eq!(bench.refused(&SPAWN, conflict.as_str()), 1, "{ends:?}");
}
