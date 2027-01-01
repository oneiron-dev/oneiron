//! The context a child was started with, at the model: what `loop.window` builds and what the model is sent for a run
//! whose start recorded one.

pub mod laboratory;

use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use forms_agentdef::Resolved;
use laboratory::*;
use pack_agent_definitions::forms::{Definition, SaveArgs, Saved, VersionRef};
use pack_agent_loop::body::run::WIRE_TEACHING;
use pack_agent_loop::body::window::WAKE_GRAMMAR;
use pack_agent_loop::declaration::LANGUAGE_DEFAULT;
use pack_agent_loop::forms::{ChildStart, Part, RunRef, SeatRun, WindowPartName};
use pack_agent_loop::model_request::system_prompt;
use pack_model_routing::forms::{self as routing, Failure, FailureClass, PaidBy, SlotAnswer};

const INPUT: &str = "where are the invoices of account 7731";
const OWN: &str = "Answer only for the invoices of the spring.";

fn clerk() -> Definition {
    Definition {
        name: "Clerk".into(),
        instructions: OWN.into(),
        models: ["family/c", "family/b"].map(String::from).into(),
        connectors: vec!["ledger".into()],
        ..Definition::default()
    }
}

fn made(version: u32) -> VersionRef {
    let definition = id("definition");
    VersionRef {
        definition,
        version,
    }
}

fn resolved(kind: &str) -> Resolved {
    Resolved {
        kind: kind.into(),
        chain: vec![made(1), made(3)],
        fields: clerk(),
        entries: Vec::new(),
        delta: None,
        from_child: Some(id("another child")),
    }
}

/// The run of the child `name`, started from `own` with this explicit input.
fn child(name: &str, own: VersionRef, input: &RowKey) -> SeatRun {
    let start = ChildStart {
        definition: own.definition,
        version: own.version,
        need: Name::new("loop.tests_need"),
        prompt: input.clone(),
        narrowing: None,
        parent: None,
        fork_spec: None,
    };
    SeatRun {
        run: RunRef::Child {
            asker: id("asker"),
            child: id(name),
        },
        id: id(name),
        child: Some(start),
        wakes: Vec::new(),
        ..woken_by(input)
    }
}

/// A child's recorded kind says what surrounds it: a function is told of no board and no memory. The offers it is
/// walked along are those its definition names, in its order, and no other of the house.
#[test]
fn the_configured_order_is_walked_and_an_offer_outside_it_is_never_tried() {
    let down = |_: &_| {
        SlotAnswer::Failed(Failure {
            class: FailureClass::ServerError,
            retry_after_secs: None,
            resets_at: Vec::new(),
            spent: None,
            detail: "stand-in".into(),
        })
    };
    let recorded = ["role", "function"].map(|kind| (id(kind), bytes(&resolved(kind))));
    let definitions = Definitions::Resolving(recorded.into());
    let mut l = Loop::of(Box::new(down), PaidBy::Free, definitions);
    l.message(
        "known",
        "the invoices of account 7731 are kept in the blue folder",
    );
    let input = l.message("input", INPUT);
    for (kind, remembers) in [("role", true), ("function", false)] {
        let window = l.window(&child(kind, made(3), &input));
        let told = window
            .parts
            .iter()
            .any(|part| part.part == WindowPartName::Memories);
        assert_eq!(told, remembers, "{kind}");
        assert!(
            matches!(&window.messages[0].parts[0], Part::Text { text, .. } if text.contains(OWN))
        );
    }
    l.drive(&mut child("role", made(3), &input));
    let tried: Vec<String> = l.sent().into_iter().map(|request| request.model).collect();
    assert_eq!(tried, ["wire-c", "wire-b", "wire-b-spare"]);
}

/// A start from before contexts were recorded is sent as it always was, with and without the read: its definition's
/// instructions before the teaching, its own order of models and tools narrowing nothing.
#[test]
fn a_child_with_no_recorded_start_is_sent_as_before_with_and_without_the_new_read() {
    for definitions in [Definitions::Before, Definitions::Landed] {
        let ends = Box::new(|_: &_| replies("const answer = 4271;"));
        let mut l = Loop::of(ends, PaidBy::Free, definitions);
        let save = SaveArgs {
            definition: None,
            after: None,
            fields: clerk(),
        };
        let save_verb = pack_agent_definitions::verbs::SAVE;
        let own: Saved = l.v.owner(save_verb, &save, home());
        let input = l.message("input", INPUT);
        let mut run = child("unnamed", own.made, &input);
        let window = l.window(&run);
        assert_eq!(
            window.parts[0].rows,
            [pack_agent_definitions::version_key(&own.made)]
        );
        l.drive(&mut run);
        let [request] = &l.sent()[..] else {
            panic!("one request")
        };
        assert_eq!(bytes(&window.messages), bytes(&request.messages));
        let teaching = format!("{WIRE_TEACHING} Write the program in {LANGUAGE_DEFAULT}.");
        let teaching = system_prompt(&teaching, WAKE_GRAMMAR, "", "");
        let system = format!("The instructions of this agent:\n{OWN}\n\n{teaching}");
        let routing::Part::Text { text, .. } = &request.messages[0].parts[0] else {
            panic!()
        };
        assert_eq!(
            (text, request.model.as_str(), request.tools.len()),
            (&system, "wire-a", 0)
        );
    }
}
