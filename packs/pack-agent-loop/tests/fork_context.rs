//! The context a child was started with, at the model: what `loop.window` builds and what the model's filler is handed
//! for a run whose start recorded one, in a real rooted vault through the Gate. What a request asks the other packs
//! for, the assembler by itself and the mirrored wire are in `fork_context/pure.rs`, with no vault.

#[path = "fork_context/pure.rs"]
mod pure;
#[path = "fork_context/stand_ins.rs"]
mod stand_ins;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_agent_definitions::forms::{Definition, SaveArgs, Saved, VersionRef};
use pack_agent_definitions::version_key;
use pack_agent_loop::body::{run::WIRE_TEACHING, window::WAKE_GRAMMAR};
use pack_agent_loop::declaration::LANGUAGE_DEFAULT;
use pack_agent_loop::forms::{
    ChildStart, ContextMade, Projection, RunRef, SeatEnd, SeatRun, StepClosed, StepEnd, StepPart,
    StepShown, StepsAsked, StepsShown, Window, WindowAsked, WindowPartName,
};
use pack_agent_loop::{model_request, verbs, words};
use pack_context_board::forms::{PinArgs, Pinned};
use pack_model_routing::forms::{Part, Role, SlotRequest};
use proofs_host::Vault;
use stand_ins::published::{Patch, ResolveAsked};
use stand_ins::*;

const ROLE_BASE: &str = "Keep the books of this house tidy.";
const ROLE_OWN: &str = "Answer only for the invoices of the spring.";
const FUNCTION_BASE: &str = "Answer your caller with one number.";
const FUNCTION_OWN: &str = "Count the invoices that are handed to you.";
/// The explicit input of every child here.
const INPUT: &str = "where are the invoices of account 7731";
/// What the vault holds beside it: a row on the board, with the reason it is pinned for, and a row recall serves.
const PINNED: &str = "the quarterly close is on Friday";
const PINNED_FOR: &str = "the close";
const KEPT: &str = "the invoices of account 7731 are kept in the blue folder";

fn definition(name: &str, instructions: &str, models: &[&str], tools: &[&str]) -> Definition {
    let list = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
    Definition {
        name: name.into(),
        instructions: instructions.into(),
        models: list(models),
        connectors: list(tools),
        ..Definition::default()
    }
}

fn save(
    vault: &mut Vault,
    before: Option<VersionRef>,
    fields: Definition,
    place: Place,
) -> VersionRef {
    let asked = SaveArgs {
        definition: before.map(|made| made.definition),
        after: before.map(|made| made.version),
        fields,
    };
    let saved: Saved = vault.owner(pack_agent_definitions::verbs::SAVE, &asked, place);
    saved.made
}

fn child(name: &str, own: VersionRef, input: &RowKey) -> SeatRun {
    let start = ChildStart {
        definition: own.definition,
        version: own.version,
        need: Name::new("loop.tests_need"),
        prompt: input.clone(),
        narrowing: None,
        parent: None,
    };
    SeatRun {
        run: RunRef::Child {
            asker: id("asker"),
            child: id(name),
        },
        id: id(name),
        agent: id("agent"),
        landed: 0,
        wakes: Vec::new(),
        line: None,
        recipe: None,
        wrap_at: None,
        child: Some(start),
        left: None,
    }
}

/// One vault with a template dialled for each kind of context, a definition of a child's own for each, the child's
/// explicit input, and something on the board and something to recall for it.
struct House {
    vault: Vault,
    asked: Asked,
    input: RowKey,
    role_base: VersionRef,
    role: VersionRef,
    function_base: VersionRef,
    function: VersionRef,
}

fn house(script: Script) -> House {
    let (mut vault, asked) = vault(script);
    let mut kept = |name, text, models: &[&str], tools: &[&str]| {
        let fields = definition(name, text, models, tools);
        save(&mut vault, None, fields, home())
    };
    let role_base = kept("House role", ROLE_BASE, &[], &[]);
    let role = kept("Clerk", ROLE_OWN, &["family/c", "family/b"], &["ledger"]);
    let function_base = kept("House function", FUNCTION_BASE, &[], &[]);
    let function = kept("Counter", FUNCTION_OWN, &["family/b"], &["clock"]);
    dial(&mut vault, "role", role_base.definition);
    dial(&mut vault, "function", function_base.definition);
    let row = message(&mut vault, "message 1", PINNED);
    let reason = PINNED_FOR.to_owned();
    let pin = PinArgs { row, reason };
    let _: Pinned = vault.owner(pack_context_board::verbs::PIN_PUT, &pin, home());
    message(&mut vault, "message 2", KEPT);
    let input = message(&mut vault, "message 3", INPUT);
    House {
        vault,
        asked,
        input,
        role_base,
        role,
        function_base,
        function,
    }
}

impl House {
    /// Starts the child `name` as things stand now, from its anchor `own`.
    fn started(
        &mut self,
        name: &str,
        kind: &str,
        own: VersionRef,
        change: Option<Patch>,
    ) -> SeatRun {
        start(&mut self.vault, id(name), kind, own, change);
        child(name, own, &self.input)
    }

    fn window(&mut self, run: &SeatRun) -> Window {
        let asked = WindowAsked { run: run.clone() };
        self.vault.owner(verbs::WINDOW, &asked, home())
    }

    /// Runs the tries of `run` and gives the one request they sent.
    fn request(&mut self, run: &SeatRun) -> SlotRequest {
        let before = sent(&mut self.vault).len();
        let _ = drive(&mut self.vault, run.clone());
        let mut requests = sent(&mut self.vault);
        assert_eq!(requests.len(), before + 1, "one request of the run");
        requests.pop().expect("counted above")
    }

    /// What the kept steps of `run` say of its context, first step first.
    fn evidence(&mut self, run: &SeatRun) -> Vec<ContextMade> {
        let steps = steps(&mut self.vault, run).into_iter();
        let context = steps.map(|step| match step {
            StepShown::InContext { context, .. } => context,
            other => panic!("the step shows its context: {other:?}"),
        });
        context.collect()
    }
}

fn steps(vault: &mut Vault, run: &SeatRun) -> Vec<StepShown> {
    let asked = StepsAsked {
        run: run.id,
        from: 0,
        size: None,
        projection: Projection::Whole,
    };
    let shown: StepsShown = vault.owner(verbs::STEPS, &asked, home());
    shown.steps
}

/// The texts a request says in one role, in order.
fn said(request: &SlotRequest, role: Role) -> String {
    let messages = request
        .messages
        .iter()
        .filter(|message| message.role == role);
    let texts = messages.flat_map(|message| message.parts.iter());
    let texts = texts.map(|part| match part {
        Part::Text { text, .. } => text.as_str(),
        other => panic!("a request of the loop is text: {other:?}"),
    });
    texts.collect::<Vec<_>>().join("\n")
}

fn whole(request: &SlotRequest) -> String {
    [Role::System, Role::User, Role::Assistant]
        .map(|role| said(request, role))
        .join("\n")
}

fn tools(request: &SlotRequest) -> Vec<&str> {
    request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect()
}

fn part_names(window: &Window) -> Vec<WindowPartName> {
    window.parts.iter().map(|part| part.part).collect()
}

fn models(names: &[&str]) -> Option<Patch> {
    let names = names.iter().map(|name| name.to_string()).collect();
    Some(Patch {
        models: Some(names),
        ..Patch::default()
    })
}

fn connectors(names: &[&str]) -> Option<Patch> {
    let names = names.iter().map(|name| name.to_string()).collect();
    Some(Patch {
        connectors: Some(names),
        ..Patch::default()
    })
}

/// The system text holds the teaching and `mine`, each once and in this order, and the request repeats none of it;
/// the user's side holds the explicit input, once.
fn assert_told_once(request: &SlotRequest, mine: [&str; 2], others: [&str; 2]) {
    let (system, all) = (said(request, Role::System), whole(request));
    let at = |text: &str| {
        assert_eq!(all.matches(text).count(), 1, "{text:?} once in {all:?}");
        system
            .find(text)
            .unwrap_or_else(|| panic!("{text:?} in {system:?}"))
    };
    let [base, own] = mine.map(at);
    let teaching = at(WAKE_GRAMMAR);
    assert!(
        base < own && own < teaching,
        "root, leaf, teaching: {system:?}"
    );
    assert!(system.contains(WIRE_TEACHING), "{system:?}");
    for other in others {
        assert!(!all.contains(other), "{other:?} in {all:?}");
    }
    assert!(!system.contains(INPUT), "{system:?}");
    assert_eq!(said(request, Role::User).matches(INPUT).count(), 1);
}

/// The row's own sentence, at the model's side of the slot.
#[test]
fn a_role_and_a_function_are_each_sent_their_own_context_and_only_the_role_the_ambient_parts() {
    use WindowPartName::{Board, Memories, NewTurn, Prefix};
    let mut house = house(ends);
    let role = house.started("role", "role", house.role, None);
    let function = house.started("function", "function", house.function, None);
    let role_window = house.window(&role);
    let function_window = house.window(&function);
    let role_sent = house.request(&role);
    let function_sent = house.request(&function);

    // One builder: what `loop.window` answers is what is sent.
    for (window, request) in [
        (&role_window, &role_sent),
        (&function_window, &function_sent),
    ] {
        assert_eq!(bytes(&window.messages), bytes(&request.messages));
    }
    // Each its own effective instructions once, beside the teaching and its explicit input.
    assert_told_once(
        &role_sent,
        [ROLE_BASE, ROLE_OWN],
        [FUNCTION_BASE, FUNCTION_OWN],
    );
    assert_told_once(
        &function_sent,
        [FUNCTION_BASE, FUNCTION_OWN],
        [ROLE_BASE, ROLE_OWN],
    );
    let prefix = [version_key(&house.role_base), version_key(&house.role)];
    assert_eq!(
        role_window.parts[0].rows, prefix,
        "the versions in order, root first"
    );
    let prefix = [
        version_key(&house.function_base),
        version_key(&house.function),
    ];
    assert_eq!(function_window.parts[0].rows, prefix);
    // The board and recall for the role alone.
    assert_eq!(part_names(&role_window), [Prefix, NewTurn, Board, Memories]);
    assert_eq!(part_names(&function_window), [Prefix, NewTurn]);
    for ambient in ["part=\"state\"", PINNED_FOR, "Memories:", KEPT] {
        assert!(
            said(&role_sent, Role::User).contains(ambient),
            "{ambient:?} for the role"
        );
        assert!(
            !whole(&function_sent).contains(ambient),
            "{ambient:?} for the function"
        );
    }
    // The configured models, in their order, and the tools of the connectors chosen, as their host describes them.
    assert_eq!(
        (role_sent.model.as_str(), function_sent.model.as_str()),
        ("wire-c", "wire-b")
    );
    assert_eq!(tools(&role_sent), ["balance", "search"]);
    assert_eq!(tools(&function_sent), ["now"]);
    let of = |connector: &str| {
        let tools = installed()
            .into_iter()
            .filter(|tool| tool.connector == connector);
        tools.map(|tool| tool.spec).collect::<Vec<_>>()
    };
    assert_eq!(bytes(&role_sent.tools), bytes(&of("ledger")));
    assert_eq!(bytes(&function_sent.tools), bytes(&of("clock")));
}

/// A later step of a function is given no ambient part either: every window of its run is built the same way.
#[test]
fn every_later_step_of_a_function_keeps_its_context_its_steps_and_no_ambient_part() {
    let mut house = house(goes_on);
    let run = house.started("function", "function", house.function, None);
    let (_, run) = drive(&mut house.vault, run);
    let (_, run) = drive(&mut house.vault, run);
    let requests = sent(&mut house.vault);
    assert_eq!(requests.len(), 2, "one request a step");
    for request in &requests {
        assert_told_once(
            request,
            [FUNCTION_BASE, FUNCTION_OWN],
            [ROLE_BASE, ROLE_OWN],
        );
        for ambient in ["part=\"state\"", PINNED_FOR, "Memories:", KEPT] {
            assert!(
                !whole(request).contains(ambient),
                "{ambient:?}: {:?}",
                whole(request)
            );
        }
    }
    assert_eq!(
        said(&requests[0], Role::System),
        said(&requests[1], Role::System)
    );
    assert!(said(&requests[1], Role::User).contains("Console after durable step 0"));
    // A clean child has its own steps: one started from the same definitions is shown none of these.
    let clean = house.started("clean", "function", house.function, None);
    assert_eq!(
        part_names(&house.window(&clean)),
        [WindowPartName::Prefix, WindowPartName::NewTurn]
    );
    assert!(steps(&mut house.vault, &clean).is_empty());
    assert_eq!(steps(&mut house.vault, &run).len(), 2);
}

/// The recorded context is asked for by the child's id and answered from its exact versions: a base, an anchor or a
/// dial that moved changes what a NEW start is given, never a recorded one. The parts a query reads stay fresh.
#[test]
fn a_recorded_start_is_replayed_as_it_was_when_the_base_and_the_dial_move() {
    const TEMPLATE: &str = "Another template of the house.";
    let mut house = house(goes_on);
    let role = house.started("role", "role", house.role, None);
    let function = house.started("function", "function", house.function, None);
    let (role_before, function_before) = (house.window(&role), house.window(&function));
    // A step of each is opened from what stands now, and everything moves before its request leaves.
    let mut runs = [role.clone(), function.clone()];
    for run in &mut runs {
        let opened = one_try(&mut house.vault, run);
        assert!(
            matches!(opened, SeatEnd::Parked { after_ms: 0, .. }),
            "{opened:?}"
        );
    }
    for made in [
        house.role_base,
        house.role,
        house.function_base,
        house.function,
    ] {
        let moved = definition(
            "Moved",
            "The words as they were changed.",
            &["family/a"],
            &[],
        );
        save(&mut house.vault, Some(made), moved, home());
    }
    let other = definition("Another role", TEMPLATE, &[], &[]);
    let other = save(&mut house.vault, None, other, home());
    dial(&mut house.vault, "role", other.definition);
    dial(&mut house.vault, "function", other.definition);

    // A function's window is its context and its input: the same whole. A role's own ambient parts are read again.
    assert_eq!(house.window(&function), function_before);
    let role_after = house.window(&role);
    assert_eq!(role_after.messages[..2], role_before.messages[..2]);
    assert_eq!(role_after.parts[0], role_before.parts[0]);
    assert_ne!(
        role_after.parts[3], role_before.parts[3],
        "recall serves the vault as it stands"
    );
    for (run, first, offer) in [
        (
            runs[0].clone(),
            &role_before,
            ("wire-c", vec!["balance", "search"]),
        ),
        (runs[1].clone(), &function_before, ("wire-b", vec!["now"])),
    ] {
        let earlier = sent(&mut house.vault).len();
        let (_, run) = drive(&mut house.vault, run);
        let _ = drive(&mut house.vault, run);
        let requests = sent(&mut house.vault).split_off(earlier);
        assert_eq!(
            requests.len(),
            2,
            "the opened step was sent, and the next one"
        );
        for request in &requests {
            assert_eq!((request.model.as_str(), tools(request)), offer);
            assert_eq!(
                bytes(&request.messages[..2].to_vec()),
                bytes(&first.messages[..2].to_vec())
            );
        }
    }
    // The same launch made now is another one, so the move was real.
    let second = house.started("second", "function", house.function, None);
    let second = house.request(&second);
    assert!(
        said(&second, Role::System).contains(TEMPLATE) && !whole(&second).contains(FUNCTION_BASE)
    );
    // No choice was asked for: only the recorded context of each child, by its own id.
    let asked = house.asked.lock().expect("one thread").clone();
    let own = ["role", "function", "second"].map(|name| ResolveAsked::Run { child: id(name) });
    assert!(own.iter().all(|own| asked.contains(own)), "{asked:?}");
    assert!(asked.iter().all(|asked| own.contains(asked)), "{asked:?}");
}

#[test]
fn the_configured_order_is_walked_and_an_offer_outside_it_is_never_tried() {
    let mut house = house(all_down);
    let run = house.started("role", "role", house.role, None);
    let _ = drive(&mut house.vault, run);
    let requests = sent(&mut house.vault);
    let tried: Vec<&str> = requests
        .iter()
        .map(|request| request.model.as_str())
        .collect();
    // The house binds a, b, b's spare and c. Within one model its own order stands; `family/a` was not configured.
    assert_eq!(tried, ["wire-c", "wire-b", "wire-b-spare"]);
}

#[test]
fn a_choice_no_offer_meets_and_an_empty_one_are_not_the_houses_routing_and_no_choice_is() {
    let mut house = house(ends);
    for (name, choice) in [
        ("meets none", models(&["family/none"])),
        ("names none", models(&[])),
    ] {
        let run = house.started(name, "role", house.role, choice);
        let (end, _) = drive(&mut house.vault, run.clone());
        assert!(
            matches!(end, SeatEnd::Parked { after_ms: 1.., .. }),
            "{name}: {end:?}"
        );
        let on = Name::new("model.no_offer");
        match steps(&mut house.vault, &run).as_slice() {
            [
                StepShown::InContext {
                    closed: Some(closed),
                    ..
                },
            ] => {
                assert_eq!(closed.end, StepEnd::Waits { on }, "{name}");
            }
            other => panic!("{name}: one closed step: {other:?}"),
        }
    }
    assert!(
        sent(&mut house.vault).is_empty(),
        "no offer of the house's own order was tried"
    );
    // A context that names no model at all leaves the choice to the house, as an ordinary start does.
    let own = definition("Plain clerk", ROLE_OWN, &[], &[]);
    let own = save(&mut house.vault, None, own, home());
    let run = house.started("no choice", "role", own, None);
    let request = house.request(&run);
    assert_eq!(
        (request.model.as_str(), tools(&request)),
        ("wire-a", vec![])
    );
    assert_eq!(house.evidence(&run)[0].models, None);
}

/// A connector chosen that no host installed gives nothing, and nothing is made up for it; a described tool is no
/// Grant: this pack asks for no power over one.
#[test]
fn the_connectors_chosen_offer_their_installed_tools_and_an_absent_one_offers_none() {
    let mut house = house(ends);
    let cases = [
        ("inherited", None, vec!["balance", "search"]),
        (
            "one absent",
            connectors(&["ledger", "absent"]),
            vec!["balance", "search"],
        ),
        (
            "both",
            connectors(&["clock", "ledger"]),
            vec!["balance", "now", "search"],
        ),
        ("only an absent one", connectors(&["absent"]), vec![]),
        ("none", connectors(&[]), vec![]),
    ];
    for (name, choice, expected) in cases {
        let chosen = choice.as_ref().and_then(|change| change.connectors.clone());
        let run = house.started(name, "role", house.role, choice);
        let request = house.request(&run);
        assert_eq!(tools(&request), expected, "{name}");
        assert!(
            !whole(&request).contains("absent"),
            "{name}: no invented tool is told"
        );
        let evidence = house.evidence(&run).remove(0);
        assert_eq!(
            evidence.connectors,
            chosen.unwrap_or(vec!["ledger".into()]),
            "{name}"
        );
        let named: Vec<&str> = evidence
            .tools
            .iter()
            .filter_map(|tool| tool.split('/').nth(1))
            .collect();
        assert_eq!(named, expected, "{name}");
    }
    let asked = pack_agent_loop::declaration().grant_asked.powers;
    assert!(
        asked
            .iter()
            .all(|power| !power.as_str().starts_with("tools.")),
        "{asked:?}"
    );
}

/// An ordinary start is sent as it always was, byte for byte, with the digest it always had: one from before starts
/// were recorded, and any start on an installation from before the read. What its definition lists narrows nothing.
#[test]
fn a_child_with_no_recorded_start_is_sent_as_before_with_and_without_the_new_read() {
    let (with_the_read, asked) = vault(ends);
    for mut vault in [with_the_read, vault_before_the_read(ends)] {
        let own = definition("Clerk", ROLE_OWN, &["family/c"], &["ledger"]);
        let own = save(&mut vault, None, own, home());
        let input = message(&mut vault, "message 3", INPUT);
        let run = child("unnamed", own, &input);
        let asked = WindowAsked { run: run.clone() };
        let window: Window = vault.owner(verbs::WINDOW, &asked, home());
        assert_eq!(window.parts[0].rows, [version_key(&own)]);
        let _ = drive(&mut vault, run.clone());
        let requests = sent(&mut vault);
        let [request] = requests.as_slice() else {
            panic!("one request: {requests:?}");
        };
        assert_eq!(bytes(&window.messages), bytes(&request.messages));
        let teaching = format!("{WIRE_TEACHING} Write the program in {LANGUAGE_DEFAULT}.");
        let teaching = model_request::system_prompt(&teaching, WAKE_GRAMMAR, "", "");
        let system = format!("The instructions of this agent:\n{ROLE_OWN}\n\n{teaching}");
        assert_eq!(said(request, Role::System), system);
        assert_eq!((request.model.as_str(), tools(request)), ("wire-a", vec![]));
        let nothing: (Option<String>, Vec<(u64, StepClosed)>) = Default::default();
        let about = bytes(&(&input, INPUT, &system, &nothing));
        let digest = Id::of(Purpose::new("loop.request.digest"), &[&about]);
        let opened = step_rows(&mut vault)
            .into_iter()
            .find_map(|row| match row.part {
                StepPart::Opened(opened) => Some(opened.request.digest),
                _ => None,
            });
        assert_eq!(opened, Some(digest));
        assert!(matches!(
            steps(&mut vault, &run).as_slice(),
            [StepShown::Whole { .. }]
        ));
    }
    assert!(
        !asked.lock().expect("one thread").is_empty(),
        "the read was asked, and had none"
    );
}

/// A base the act is not shown is not another definition: nothing is sent, although the child's own anchor is shown
/// all along.
#[test]
fn a_base_this_step_is_not_shown_sends_nothing_and_no_other_definition_takes_its_place() {
    let mut house = house(ends);
    let word = words::DEFINITION_NOT_SHOWN;
    let far = definition("A base elsewhere", "Never told here.", &[], &[]);
    let far = save(&mut house.vault, None, far, elsewhere());
    let pinned = Patch {
        base: Some(far),
        pin: true,
        ..Patch::default()
    };
    let run = house.started("pinned elsewhere", "role", house.role, Some(pinned));
    let asked = WindowAsked { run: run.clone() };
    let refused = house.vault.owner_answer(verbs::WINDOW, &asked, home());
    assert_eq!(proofs_host::refused(refused).word, word);
    let (end, _) = drive(&mut house.vault, run.clone());
    assert_eq!(end, SeatEnd::Failed { word: word.clone() });
    assert!(
        steps(&mut house.vault, &run).is_empty(),
        "no step was opened"
    );

    // The base goes while the step stands open: the request it was opened for is not sent, and no other is.
    let mut run = house.started("erased", "role", house.role, None);
    let opened = one_try(&mut house.vault, &mut run);
    assert!(
        matches!(opened, SeatEnd::Parked { after_ms: 0, .. }),
        "{opened:?}"
    );
    let base = version_key(&house.role_base);
    house.vault.erase(&base, home());
    let end = one_try(&mut house.vault, &mut run);
    assert_eq!(end, SeatEnd::Failed { word });
    assert!(sent(&mut house.vault).is_empty());
}

/// The evidence is of what was sent: the versions in order, the fingerprints of the system text and of the change,
/// and the choices. No word of the instructions is kept in a step, so an erase of a version leaves none here.
#[test]
fn a_step_keeps_references_and_fingerprints_of_what_its_request_took() {
    const INLINE: &str = "Say it in one line, this once.";
    let mut house = house(ends);
    let plain = house.started("plain", "role", house.role, None);
    let inline = Patch {
        edits: vec![added(INLINE)],
        ..Patch::default()
    };
    let changed = house.started("changed", "role", house.role, Some(inline.clone()));
    let sent_plain = house.request(&plain);
    let sent_changed = house.request(&changed);
    assert!(!whole(&sent_plain).contains(INLINE));
    assert_eq!(said(&sent_changed, Role::System).matches(INLINE).count(), 1);
    let digest = |purpose, of: &[u8]| Id::of(Purpose::new(purpose), &[of]);
    let prefix = |request| digest("loop.prefix.digest", said(request, Role::System).as_bytes());
    let change = |change: &Patch| digest("loop.context_change.digest", &bytes(change));
    let chain =
        [house.role_base, house.role].map(|made| pack_agent_loop::forms::agentdef::VersionRef {
            definition: made.definition,
            version: made.version,
        });
    let expected = ContextMade {
        kind: "role".into(),
        prefix: prefix(&sent_plain),
        chain: chain.to_vec(),
        change: None,
        models: Some(vec!["family/c".into(), "family/b".into()]),
        connectors: vec!["ledger".into()],
        tools: vec!["ledger/balance".into(), "ledger/search".into()],
    };
    assert_eq!(house.evidence(&plain), [expected.clone()]);
    let expected = ContextMade {
        prefix: prefix(&sent_changed),
        change: Some(change(&inline)),
        ..expected
    };
    assert_eq!(house.evidence(&changed), [expected]);
    // A list that is not there is not a list with nothing in it.
    let empty = connectors(&[]).expect("a change");
    assert_ne!(change(&Patch::default()), change(&empty));
    for text in [ROLE_BASE, ROLE_OWN, INLINE] {
        let tables = house.vault.tables_holding(text.as_bytes());
        assert!(
            !tables.iter().any(|table| table.starts_with("loop.")),
            "{text:?}: {tables:?}"
        );
    }
}
