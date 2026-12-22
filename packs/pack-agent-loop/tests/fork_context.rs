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
    ChildStart, ContextMade, Projection, RunRef, SeatRun, StepClosed, StepPart, StepShown,
    StepsAsked, StepsShown, Window, WindowAsked, WindowPartName,
};
use pack_agent_loop::{model_request, verbs};
use pack_context_board::forms::{PinArgs, Pinned};
use pack_model_routing::forms::{Part, Role, SlotRequest};
use proofs_host::Vault;
use stand_ins::published::Patch;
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
