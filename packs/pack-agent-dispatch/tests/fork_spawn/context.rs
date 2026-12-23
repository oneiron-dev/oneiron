//! A start that changes the view its child is given: where the words of the change stand, what a repeat of the start is,
//! and when a definition has them.

use crate::APPLIED;
use crate::bench::*;
use crate::definitions::bytes;
use crate::seat::create_note;
use core_pack_api::definition::{ContextPatch, FieldValue, Sparse};
use pack_agent_definitions::definition_forms::{ResolveAnswer, ResolveInput, SaveInput};
use pack_agent_definitions::forms::{DefinitionListed, ListArgs};
use pack_agent_definitions::verbs as saved;
use pack_agent_dispatch::verbs::SPAWN;
use pack_agent_dispatch::{kinds, words};
use pack_notes::verbs::CREATE;

/// The Gate's row of a run that has what its start said itself.
const HELD: &str = "gate.run_fork (gate.run_fork)";

/// A change of the words of one block.
fn saying(text: &str) -> ContextPatch {
    let says = Sparse::default().saying("aim", FieldValue::Text(text.into()));
    ContextPatch {
        said: says.said,
        ..ContextPatch::default()
    }
}

/// An unnamed start with `context` behind it.
fn in_context(launch: &Unnamed, context: &ContextPatch) -> Vec<u8> {
    [&[4], &bytes(launch)[1..], &bytes(context)].concat()
}

/// What a call changes of the view is kept once, with the run it opened. The same call after the vault was opened again
/// names the same child, and nothing is queued or written for it; with another change, or with none, it is another start
/// under a key that is taken. An erase of what the child was asked takes the change too.
#[test]
fn a_change_in_the_call_is_kept_once_and_a_repeat_on_other_terms_is_refused() {
    let mut bench = Bench::today(lead(&[CREATE]));
    let (place, child) = (bench.place, bench.child("once"));
    let input = create_note(&mut bench.vault, "Input", "count these", place);
    let launch = unnamed(("solo", None, None), &input, "once");
    let does = vec![note("Said once", place)];
    bench.script.script_child(child, does);
    let same = bench.spawn(in_context(&launch, &saying(WORDS)));
    bench.go(vec![same.clone()]);
    let tries = bench.tries(child).len();
    assert!(tries > 0);
    assert_eq!(bench.holding_the_words(), [HELD]);
    let recorded = |bench: &mut Bench| {
        let children = bench.table(kinds::CHILD.as_str());
        (children, bench.table("gate.run_cut"))
    };
    let before = recorded(&mut bench);

    let other = in_context(&launch, &saying("Count the geese once."));
    let (other, none) = (bench.spawn(other), bench.spawn(bytes(&launch)));
    bench.go(vec![same, other, none]);
    assert_eq!(bench.tries(child).len(), tries, "nothing was queued again");
    assert_eq!(recorded(&mut bench), before);
    let ends = bench.ends(&SPAWN);
    let applied = ends.iter().filter(|end| **end == APPLIED);
    assert_eq!(applied.count(), 2, "{ends:?}");
    let taken = words::SPAWN_CONFLICT;
    assert_eq!(bench.refused(&SPAWN, taken.as_str()), 2);

    bench.vault.erase(&input, place);
    assert!(bench.holding_the_words().is_empty());
}

/// The change of one start is in no definition until whoever made that start saves it under a name. From then on the
/// definition has it, and a start by that name copies no word of it into a row of its run.
#[test]
fn a_change_of_one_start_is_saved_only_when_asked_and_then_read_where_it_is_saved() {
    let mut bench = Bench::today(lead(&[CREATE, saved::SAVE]));
    let (place, context) = (bench.place, saying(WORDS));
    let launch = unnamed(("solo", None, None), &bench.prompt, "once");
    bench.go(vec![bench.spawn(in_context(&launch, &context))]);
    assert_eq!(bench.holding_the_words(), [HELD], "in no definition");

    let from_child = bench.child("once");
    let promote = SaveInput::Promote {
        name: "counter".into(),
        from_child,
    };
    bench.go(vec![step(saved::SAVE, bytes(&promote), place)]);
    let all = ListArgs::default();
    let listed: Vec<DefinitionListed> = bench.vault.owner(saved::LIST, &all, place);
    let kept = listed.iter().find(|listed| listed.name == "counter");
    let version = kept.expect("it is saved").newest;
    let asked = ResolveInput::Inspect { version };
    let ResolveAnswer::InContext(read) = bench.vault.owner(saved::RESOLVE, &asked, place) else {
        panic!("it keeps the change")
    };
    let kept = read.context.kept.iter();
    let says: Vec<&ContextPatch> = kept.flat_map(|kept| &kept.says).collect();
    let made_from = read.resolved.from_child;
    assert_eq!((says, made_from), (vec![&context], Some(from_child)));

    let held = bench.holding_the_words();
    bench.go(vec![bench.fork(("solo", Some("counter"), None), "by name")]);
    assert!(!bench.tries(bench.child("by name")).is_empty());
    assert_eq!(bench.holding_the_words(), held);
}
