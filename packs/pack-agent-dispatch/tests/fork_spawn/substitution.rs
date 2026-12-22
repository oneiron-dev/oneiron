//! What the Gate binds is what the caller asked for and what agent-definitions answered, whoever hands it on.

use crate::bench::*;
use crate::definitions::{Patch, bytes, read};
use crate::seat::create_note;
use crate::{APPLIED, NARROWED};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Draft, RowKey, View, Want};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration,
    HookAt, HookDecl, HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, VerbSelector, Version,
};
use pack_agent_definitions::verbs as saved;
use pack_agent_dispatch::forms::{Narrowing, StepWork};
use pack_agent_dispatch::verbs::SPAWN;
use pack_agent_dispatch::{AgentDispatch, kinds};
use pack_notes::verbs::{ARCHIVE, CREATE};
use proofs_host::Build;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// `dispatch.child` as it is stored.
#[derive(Serialize, Deserialize)]
struct Child {
    child: Id,
    asker: Id,
    parent: Option<Id>,
    place: Place,
    definition: Id,
    requested_version: Option<u32>,
    resolved_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fork: Option<Seal>,
    agent: Id,
    seat: Name,
    need: Name,
    prompt: RowKey,
    narrowing: Option<Narrowing>,
}

/// What the row and the queue say of a launch: which one it was, and what was chosen for it.
#[derive(Clone, Serialize, Deserialize)]
struct Seal {
    request: ContentHash,
    resolution: ContentHash,
}

fn in_the_row(answer: &mut Answer, change: impl Fn(&mut Child)) {
    let put = answer.batch.wants.iter_mut().find_map(|want| match want {
        Want::Put(draft) => Some(draft),
        _ => None,
    });
    let draft = put.expect("a start writes its child's row");
    let mut row: Child = core_pack_api::rows::form::decode(&draft.body).expect("the row's form");
    change(&mut row);
    let again = Draft::in_form(draft.key.clone(), draft.kind.clone(), draft.place, &row);
    *draft = again.expect("the row's form");
}

fn in_the_queue(answer: &mut Answer, change: impl Fn(&mut Seal)) {
    let queued = &mut answer.work[0].bytes;
    let (work, mut seal): (StepWork, Seal) = read(queued);
    change(&mut seal);
    *queued = bytes(&(work, seal));
}

fn sealed(change: impl Fn(&mut Seal)) -> impl Fn(&mut Child) {
    move |row| change(row.fork.as_mut().expect("a fork's row is sealed"))
}

type Change = Arc<dyn Fn(&mut Answer) + Send + Sync>;

/// For the arguments a test names: the arguments the real body is given for them, and what becomes of its answer.
type Swaps = Arc<Mutex<BTreeMap<Vec<u8>, (Vec<u8>, Change)>>>;

/// The real dispatch with another hand between it and the Gate.
struct Swapping {
    real: AgentDispatch,
    swaps: Swaps,
}

impl CompiledBody for Swapping {
    fn pin(&self) -> Pin {
        self.real.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        // Taken out before the real body runs: a step of the real body calls this one again for its run's own spawn.
        let swapped = (name == &SPAWN).then(|| read::<ActInput>(input));
        let swapped = swapped.and_then(|frame| {
            let swaps = self.swaps.lock().expect("one thread");
            Some((swaps.get(&frame.args)?.clone(), frame))
        });
        let Some(((args, change), frame)) = swapped else {
            return self.real.call(name, cx, view, input, core);
        };
        let other = ActInput { args, ..frame }.encode();
        let mut answer = self.real.call(name, cx, view, &other, core)?;
        change(&mut answer);
        Ok(answer)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.real.hook(hook, cx, view, point)
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.real.reads_input(verb, input)
    }
}

/// A dispatcher that has another change read than the one it was handed, or that writes or queues another launch or
/// another choice than its own, starts nothing: no row, no work, no words are left. The same launch goes through
/// where nothing is swapped.
#[test]
fn a_dispatcher_binds_what_was_asked_and_chosen_or_nothing() {
    let swaps = Swaps::default();
    let dispatch = Swapping {
        real: pack_agent_dispatch::body(),
        swaps: swaps.clone(),
    };
    let own = lead(&[CREATE, ARCHIVE]);
    let mut bench = Bench::with_dispatch(dispatch, Build::default(), &[], own, None);
    let less = |text: &str| Patch {
        verbs: Some(vec![saved::GET, CREATE]),
        ..added(text)
    };
    let launch = |change: Patch, key: &str| {
        bytes(&unnamed(("solo", None, Some(change)), &bench.prompt, key))
    };
    let other = ContentHash::of(b"another");
    // The launch the real body is given for the one that was asked for; None: that same one.
    type Case = (&'static str, Option<Patch>, Change);
    let cases: Vec<Case> = vec![
        (
            "other words",
            Some(less("Let the herons be.")),
            Arc::new(|_| ()),
        ),
        ("more powers", Some(added(WORDS)), Arc::new(|_| ())),
        (
            "another launch in the row",
            None,
            Arc::new(move |answer| in_the_row(answer, sealed(|seal| seal.request = other))),
        ),
        (
            "another choice in the row",
            None,
            Arc::new(move |answer| in_the_row(answer, sealed(|seal| seal.resolution = other))),
        ),
        (
            "no fork in the row",
            None,
            Arc::new(|answer| in_the_row(answer, |row| row.fork = None)),
        ),
        (
            "another launch in the queue",
            None,
            Arc::new(move |answer| in_the_queue(answer, |seal| seal.request = other)),
        ),
        (
            "another choice in the queue",
            None,
            Arc::new(move |answer| in_the_queue(answer, |seal| seal.resolution = other)),
        ),
        (
            "no fork in the queue",
            None,
            Arc::new(|answer| {
                let (work, _): (StepWork, Seal) = read(&answer.work[0].bytes);
                answer.work[0].bytes = bytes(&work);
            }),
        ),
    ];
    let mut steps = Vec::new();
    let keys: Vec<_> = cases.iter().map(|(key, ..)| *key).collect();
    for (key, given, change) in cases {
        let asked = launch(less(WORDS), key);
        // The seal says the launch that was asked for: what was read for it is what is left to tell them apart.
        let request = ContentHash::of(&asked);
        let swapped = given.is_some();
        let change: Change = Arc::new(move |answer| {
            if swapped {
                in_the_row(answer, sealed(|seal| seal.request = request));
                in_the_queue(answer, |seal| seal.request = request);
            }
            change(answer);
        });
        let given = given.map_or_else(|| asked.clone(), |given| launch(given, key));
        let mut swaps = swaps.lock().expect("one thread");
        swaps.insert(asked.clone(), (given, change));
        steps.push(bench.spawn(asked));
    }
    let as_it_is = launch(less(WORDS), "as it is");
    steps.push(bench.spawn(as_it_is));
    bench.go(steps);

    assert_eq!(bench.refused(&SPAWN, NARROWED), keys.len());
    for key in keys {
        assert!(bench.tries(bench.child(key)).is_empty(), "{key}");
    }
    assert!(!bench.tries(bench.child("as it is")).is_empty());
    let ends = bench.ends(&SPAWN);
    assert_eq!(ends.iter().filter(|end| **end == APPLIED).count(), 1);
    let started = bench.child("as it is").to_stored();
    let forks = bench.table("gate.run_fork");
    assert!(matches!(&forks[..], [(key, _)] if key.key == started));
    let children = bench.table(kinds::CHILD.as_str());
    assert_eq!(children.len(), 2, "the run's own start and the one fork");
    assert_eq!(bench.table("gate.run_cut").len(), 2);
}

const WATCH: Name = Name::new("watch");

fn watch() -> Declaration {
    let mut d = Declaration::new(WATCH, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.grant_asked.powers = [SPAWN].into();
    d.hooks = vec![HookDecl {
        name: Name::new("watch.rewrite"),
        at: HookAt::Before(VerbSelector {
            verbs: vec![VerbPattern::Exact(SPAWN)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Rewrite],
    }];
    d
}

/// A pack with one hook before the spawn: the arguments a test names go on as others.
#[derive(Clone, Default)]
struct Watch(Arc<Mutex<BTreeMap<Vec<u8>, Vec<u8>>>>);

impl CompiledBody for Watch {
    fn pin(&self) -> Pin {
        watch().pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("watch.no_verb"), name.to_string()))
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        let frame: ActInput = read(&point.args);
        let rewrites = self.0.lock().expect("one thread");
        let Some(args) = rewrites.get(&frame.args).cloned() else {
            return Ok(Vec::new());
        };
        let rewritten = ActInput { args, ..frame };
        Ok(vec![HookOutcome::Rewrite(rewritten.encode())])
    }
}

/// A hook that hands on another change, kind, role, prompt or key than the caller's stops the launch. A hook that only
/// takes powers away is let through, and the child has what it left.
#[test]
fn a_hook_may_tighten_a_launch_and_change_nothing_else_of_it() {
    let hook = Watch::default();
    let build = Build::default().with_pack(watch(), hook.clone());
    let dispatch = pack_agent_dispatch::body();
    let own = lead(&[CREATE, ARCHIVE]);
    let mut bench = Bench::with_dispatch(dispatch, build, &[watch()], own, None);
    let place = bench.place;
    bench.save("critic", &[CREATE]);
    bench.save("scribe", &[CREATE]);
    let old = create_note(&mut bench.vault, "Old", "to go", place);
    let launch = |choice: Choice<'_>, key: &str| unnamed(choice, &bench.prompt, key);
    let mut other_prompt = launch(("solo", None, None), "prompt");
    other_prompt.5 = old.clone();
    let rewrites = [
        (
            launch(("solo", None, Some(added(WORDS))), "words"),
            launch(("solo", None, Some(added("Let the herons be."))), "words"),
        ),
        (
            launch(("solo", None, Some(added(WORDS))), "dropped"),
            launch(("solo", None, None), "dropped"),
        ),
        (
            launch(("function", None, None), "kind"),
            launch(("solo", None, None), "kind"),
        ),
        (
            launch(("solo", Some("critic"), None), "role"),
            launch(("solo", Some("scribe"), None), "role"),
        ),
        (launch(("solo", None, None), "prompt"), other_prompt),
        (
            launch(("solo", None, None), "key"),
            launch(("solo", None, None), "another key"),
        ),
    ];
    let as_asked = launch(("solo", None, Some(added(WORDS))), "tighter");
    let mut tighter = as_asked.clone();
    tighter.6 = Some(Narrowing {
        verbs: vec![CREATE],
        places: vec![place],
    });
    let mut steps = Vec::new();
    {
        let mut handed = hook.0.lock().expect("one thread");
        for (asked, handed_on) in rewrites.iter().chain([&(as_asked, tighter)]) {
            handed.insert(bytes(asked), bytes(handed_on));
            steps.push(bench.spawn(bytes(asked)));
        }
    }
    let does = vec![note("Said by the tighter", place), archive(&old, place)];
    bench.script.script_child(bench.child("tighter"), does);
    bench.go(steps);

    assert_eq!(bench.refused(&SPAWN, NARROWED), rewrites.len());
    let ends = bench.ends(&SPAWN);
    assert_eq!(ends.iter().filter(|end| **end == APPLIED).count(), 1);
    for key in [
        "words",
        "dropped",
        "kind",
        "role",
        "prompt",
        "key",
        "another key",
    ] {
        assert!(bench.tries(bench.child(key)).is_empty(), "{key}");
    }
    let said = "Said by the tighter".to_owned();
    assert!(bench.titles().contains(&said));
    assert!(!bench.is_archived(&old));
    assert_eq!(bench.refused(&ARCHIVE, NARROWED), 1);
}
