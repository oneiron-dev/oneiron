//! What a fork never has: more than its admission or its caller, a row it was not given, or a new way to be refused.

use crate::bench::*;
use crate::definitions::{Asked, Patch, RESOLVE, Resolved, bytes, read};
use crate::seat::{create_note, definition_fields, elsewhere, home, start_child};
use crate::{APPLIED, NARROWED};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_agent_definitions::forms::{Bound, Definition, DefinitionSeen, GetArgs, SwitchArgs};
use pack_agent_definitions::{verbs as saved, words as refusals};
use pack_agent_dispatch::forms::{Narrowing, SpawnArgs, Spawned};
use pack_agent_dispatch::verbs::SPAWN;
use pack_agent_dispatch::{child_id, words};
use pack_notes::verbs::{ARCHIVE, CREATE};
use proofs_host::{decode, done, refused};

/// The caller has only its role in the project. The named resident has its own, independent admission.
fn spawn_by_role(bench: &mut Bench, role: Name, narrowing: Option<Narrowing>) -> Id {
    let place = bench.place;
    let caller = bench.vault.let_in_agent(role.as_str(), None);
    let holder = Holder::person(caller.person);
    bench.vault.give(holder, Some(role), &[], Reach::At(place));
    bench.vault.name_agent(caller.person);
    let key = id("by role");
    let args = SpawnArgs {
        definition: bench.lead.definition,
        version: Some(bench.lead.version),
        need: NEED,
        prompt: bench.prompt.clone(),
        narrowing,
        id: Some(key),
    };
    let started = start_child(&mut bench.vault, Some(caller), &args, place);
    assert_eq!(started.child, child_id(&caller.person.0, &key));
    started.child
}

#[test]
fn default_spawn_b14_delegate_agent_spawns_within_own_grant_without_extra_grant() {
    let fields = definition_fields("worker", vec![CREATE], Some(pack_agent_loop::PACK));
    let mut bench = Bench::today(fields);
    for role in [roles::DELEGATE, roles::MEMBER] {
        let title = format!("Started by {role}");
        let child = spawn_by_role(&mut bench, role, None);
        bench
            .script
            .script_child(child, vec![note(&title, bench.place)]);
        bench.vault.tick_reports(4);
        assert!(bench.titles().contains(&title), "{title}");
    }
}

/// The resident was admitted with `agentdef.set_on`, but its launcher was not. Asking for that
/// power and the whole world still leaves the child only the shared power in the project.
#[test]
fn default_spawn_b14_spawned_child_cannot_exceed_parent_grant() {
    let verbs = vec![CREATE, saved::SET_ON];
    let fields = definition_fields("worker", verbs.clone(), Some(pack_agent_loop::PACK));
    let mut bench = Bench::today(fields);
    let wide = Narrowing {
        verbs,
        places: vec![home()],
    };
    let child = spawn_by_role(&mut bench, roles::DELEGATE, Some(wide));
    let switch = SwitchArgs {
        definition: bench.lead.definition,
    };
    let steps = vec![
        note("Inside", bench.place),
        step(saved::SET_ON, bytes(&switch), bench.place),
        note("Outside", home()),
    ];
    bench.script.script_child(child, steps);
    bench.vault.tick_reports(6);

    let titles = bench.titles();
    assert!(titles.contains(&"Inside".to_owned()));
    assert!(!titles.contains(&"Outside".to_owned()));
    assert_eq!(bench.refused(&saved::SET_ON, NARROWED), 1);
    assert_eq!(bench.refused(&CREATE, NARROWED), 1);
}

/// A child of the kind `function` is given its prompt and its definition, and no other row of Memory: it archives the
/// note it was handed, and the note beside it is not there for it, nor for a run under it. Any other fork reads as its
/// caller does.
#[test]
fn a_function_reads_its_inputs_and_nothing_else() {
    let mut bench = Bench::today(lead(&[CREATE, ARCHIVE]));
    let place = bench.place;
    let beside = create_note(&mut bench.vault, "Beside", "not an input", place);
    let input = create_note(&mut bench.vault, "Input", "count these", place);
    let (function, under) = (bench.child("function"), bench.child("under"));
    let does = vec![
        note("Said by the function", place),
        archive(&beside, place),
        bench.spawn(bytes(&unnamed(("solo", None, None), &input, "under"))),
        wait(),
        archive(&input, place),
    ];
    bench.script.script_child(function, does);
    let does = vec![note("Said under it", place), archive(&beside, place)];
    bench.script.script_child(under, does);
    let asked = unnamed(("function", None, None), &input, "function");
    bench.go(vec![bench.spawn(bytes(&asked))]);

    let titles = bench.titles();
    for title in ["Said by the function", "Said under it"] {
        assert!(titles.contains(&title.to_owned()), "{titles:?}");
    }
    let start = bench.tries(under).swap_remove(0).child;
    assert_eq!(start.and_then(|start| start.parent), Some(function));
    assert!(!bench.is_archived(&beside));
    assert!(!bench.is_archived(&input));

    let solo = bench.child("solo");
    bench
        .script
        .script_child(solo, vec![archive(&beside, place)]);
    bench.go(vec![bench.fork(("solo", None, None), "solo")]);
    assert!(bench.is_archived(&input), "an input is read");
    assert!(
        bench.is_archived(&beside),
        "any other fork reads as its caller"
    );
}

/// Four launches that ask for more than their caller has. The base is followed to a newer version that nobody admitted
/// (its words, not its powers), pinned to the older one, or stronger than the admission; an empty list of powers is
/// none. The child is the admitted resident every time, and it does what the admission, the caller's own cut and the
/// change all leave.
#[test]
fn a_fork_is_no_stronger_than_its_admission_its_caller_or_its_change() {
    let own = [CREATE, ARCHIVE];
    let only = [
        SPAWN,
        saved::GET,
        saved::MADE_FROM,
        saved::SEAT_OF,
        RESOLVE,
        CREATE,
        saved::SET_OFF,
    ];
    let mut bench = Bench::under(lead(&own), Some(only.to_vec()));
    let place = bench.place;
    let strong = [CREATE, ARCHIVE, saved::SET_OFF];
    let newer = Definition {
        instructions: "the newer words".into(),
        ..lead(&strong)
    };
    let newer = bench.save_after(Some(bench.lead), newer);
    let base = bench.save("strong", &strong);
    let wide = Patch {
        verbs: Some(strong.to_vec()),
        places: Some(vec![home()]),
        connectors: Some(vec!["a calendar".into()]),
        ..Patch::default()
    };
    let pinned = Patch {
        base: Some(bench.lead),
        pin: true,
        ..wide.clone()
    };
    let based = Patch {
        base: Some(base),
        ..wide.clone()
    };
    let none = Patch {
        verbs: Some(Vec::new()),
        ..Patch::default()
    };
    let launches = [
        ("follows", wide, newer, true),
        ("pinned", pinned, bench.lead, true),
        ("based", based, base, true),
        ("none", none, newer, false),
    ];
    let old = create_note(&mut bench.vault, "Old", "to go", place);
    let definition = bench.lead.definition;
    let mut steps = Vec::new();
    for (key, change, ..) in &launches {
        let does = vec![
            note(&format!("Said by {key}"), place),
            archive(&old, place),
            step(saved::SET_OFF, bytes(&SwitchArgs { definition }), place),
        ];
        bench.script.script_child(bench.child(key), does);
        steps.push(bench.fork(("solo", None, Some(change.clone())), key));
    }
    bench.go(steps);

    assert_eq!(bench.ends(&SPAWN), vec![APPLIED; launches.len()]);
    let titles = bench.titles();
    let chosen = bench.desk.chosen();
    for ((key, _, from, writes), chosen) in launches.iter().zip(&chosen) {
        let first = bench.tries(bench.child(key)).swap_remove(0);
        let start = first.child.expect("a child's start");
        let admitted = (bench.agent, bench.lead.version);
        assert_eq!((first.agent, start.version), admitted, "{key}");
        assert_eq!(chosen.chain, [*from], "{key}");
        let wrote = titles.contains(&format!("Said by {key}"));
        assert_eq!(wrote, *writes, "{key}: {titles:?}");
    }
    assert_eq!(chosen[0].fields.instructions, "the newer words");
    assert!(
        !bench.is_archived(&old),
        "the caller's own cut leaves it out"
    );
    assert_eq!(bench.refused(&ARCHIVE, NARROWED), 4);
    assert_eq!(bench.refused(&saved::SET_OFF, NARROWED), 4);
}

/// Today's refusals stand, in their own words: a definition that is off, a newest version nobody admitted, a
/// definition that only proposes. A run whose definition has a newer version still starts itself, as the version it was
/// admitted as; the old start by name is what it was.
#[test]
fn todays_refusals_stand_and_a_newer_version_adds_none() {
    let mut bench = Bench::with_the_read(lead(&[CREATE]));
    let named = |version, prompt: &RowKey, key| SpawnArgs {
        definition: bench.lead.definition,
        version,
        need: NEED,
        prompt: prompt.clone(),
        narrowing: None,
        id: Some(id(key)),
    };
    let newest = named(None, &bench.prompt, "newest");
    let exact = named(Some(1), &bench.prompt, "exact");

    bench.switch(saved::SET_OFF);
    bench.go(vec![bench.fork(("solo", None, None), "off")]);
    assert_eq!(bench.refused(&SPAWN, refusals::OFF.as_str()), 1);
    let off = refused(bench.owner_spawns(bytes(&exact)));
    assert_eq!(off.word, refusals::OFF);
    bench.switch(saved::SET_ON);

    let proposes = Definition {
        bound: Bound {
            verbs: vec![CREATE],
            places: Vec::new(),
            propose_only: true,
        },
        ..definition_fields("proposer", Vec::new(), None)
    };
    bench.save_after(None, proposes);
    let newer = Definition {
        instructions: "the newer words".into(),
        ..lead(&[CREATE])
    };
    bench.save_after(Some(bench.lead), newer);
    bench.go(vec![
        bench.fork(("solo", None, None), "off"),
        bench.fork(("solo", Some("proposer"), None), "proposer"),
    ]);
    assert_eq!(bench.refused(&SPAWN, words::NOT_BUILT.as_str()), 1);
    let first = bench.tries(bench.child("off")).swap_remove(0);
    assert_eq!(first.child.expect("a child's start").version, 1);
    assert!(bench.tries(bench.child("proposer")).is_empty());

    let forked = unnamed(("solo", None, None), &bench.prompt, "newest");
    let of_the_newest = anchored((bench.lead.definition, None), &forked);
    for asked in [bytes(&newest), of_the_newest] {
        let unadmitted = refused(bench.owner_spawns(asked));
        assert_eq!(unadmitted.word, words::NO_SUCH_AGENT);
    }
    let started = bench.owner_spawns(bytes(&exact));
    let started: Spawned = decode(&done(started, &SPAWN).0);
    let owner = bench.vault.owner_person().0;
    assert_eq!(started.child, child_id(&owner, &id("exact")));
    bench.vault.tick_reports(4);
    let first = bench.tries(started.child).swap_remove(0);
    assert_eq!(first.agent, bench.agent);
    assert_eq!(bench.table("gate.run_fork"), []);
}

/// A trace is for the child and for whoever launched it, where the launch was or around it. The Owner launches the
/// lead's definition by name with one change: he reads what it was started with there and in the world around the
/// project, not elsewhere, and what the run launched is not his to read. A start from before there was anything to
/// record says so.
#[test]
fn a_trace_is_for_its_launcher_and_where_the_launch_was() {
    let mut bench = Bench::with_the_read(lead(&[CREATE]));
    let place = bench.place;
    let launch = unnamed(("solo", None, Some(added(WORDS))), &bench.prompt, "his");
    let anchor = (bench.lead.definition, Some(bench.lead.version));
    let started = bench.owner_spawns(anchored(anchor, &launch));
    let his: Spawned = decode(&done(started, &SPAWN).0);
    bench.go(vec![bench.fork(("solo", None, None), "its")]);
    let chosen = bench.desk.chosen();
    assert_eq!(chosen.len(), 2);

    let mut asks = |child: Id, at: Place| {
        let args = Asked::Run { child };
        bench.vault.owner_answer(RESOLVE, &args, at)
    };
    let traced = |answer: CallAnswer| -> Option<Resolved> { read(&done(answer, &RESOLVE).0) };
    for at in [place, home()] {
        assert_eq!(traced(asks(his.child, at)).as_ref(), Some(&chosen[0]));
    }
    assert_eq!(
        refused(asks(his.child, elsewhere())).word.as_str(),
        NARROWED
    );
    let (its, run) = (child_id(&bench.agent, &id("its")), bench.run);
    let mut asks = |child: Id, at: Place| {
        let args = Asked::Run { child };
        bench.vault.owner_answer(RESOLVE, &args, at)
    };
    assert_eq!(refused(asks(its, place)).word.as_str(), NARROWED);
    assert_eq!(traced(asks(run, place)), None);
}

/// The one copy of a change goes with a row it was made from: with the prompt of its launch, or with the version it
/// changed. The launch beside it keeps its own.
#[test]
fn a_change_is_erased_with_what_it_was_made_from() {
    let mut bench = Bench::with_the_read(lead(&[CREATE]));
    let place = bench.place;
    let critic = bench.save("critic", &[CREATE]);
    let input = create_note(&mut bench.vault, "Input", "count these", place);
    let based = Patch {
        base: Some(critic),
        ..added(WORDS)
    };
    let of_the_input = unnamed(("solo", None, Some(added(WORDS))), &input, "input");
    bench.go(vec![
        bench.fork(("solo", None, Some(based)), "critic"),
        bench.spawn(bytes(&of_the_input)),
    ]);
    let held = "gate.run_fork (gate.run_fork)";
    assert_eq!(bench.holding_the_words(), [held; 2]);

    bench.vault.erase(&input, place);
    assert_eq!(bench.holding_the_words(), [held]);
    let args = GetArgs {
        definition: critic.definition,
        version: Some(critic.version),
    };
    let seen: DefinitionSeen = bench.vault.owner(saved::GET, &args, place);
    let version = RowKey::by_id(TABLE_ENTITY, seen.version_id);
    bench.vault.erase(&version, place);
    assert!(bench.holding_the_words().is_empty());

    let traced = bench.desk.traces(bench.child("input")).len();
    bench.go(vec![trace(bench.child("input"), place)]);
    assert_eq!(bench.desk.traces(bench.child("input")).len(), traced);
}
