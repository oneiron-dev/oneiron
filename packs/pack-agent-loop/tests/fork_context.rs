//! The context a child was started with, at the model: what `loop.window` builds and what the model is sent for a run
//! whose start recorded one; and the wires this pack mirrors, byte for byte against their owners.

mod laboratory;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use laboratory::*;
use pack_agent_definitions::forms::{Definition, SaveArgs, Saved, VersionRef};
use pack_agent_loop::body::run::WIRE_TEACHING;
use pack_agent_loop::body::window::WAKE_GRAMMAR;
use pack_agent_loop::declaration::LANGUAGE_DEFAULT;
use pack_agent_loop::forms::{self as mirror, ChildStart, RunRef, SeatRun, WindowPartName};
use pack_agent_loop::model_request::system_prompt;
use pack_model_routing::forms::{self as routing, Failure, FailureClass, PaidBy, SlotAnswer};
use pack_tool_connectors::forms as tools;
use serde::{Deserialize, Serialize};

const INPUT: &str = "where are the invoices of account 7731";
const OWN: &str = "Answer only for the invoices of the spring.";

/// `agentdef.resolve` as it is published, written from its text and not from this pack's mirror of it.
mod published {
    use super::*;
    use core_pack_api::rows::scope::Place;

    #[derive(Clone, Serialize)]
    pub enum Asked {
        Select {
            own: VersionRef,
            kind: String,
            template: Option<String>,
            one_shot: Option<Patch>,
        },
        Run {
            child: Id,
        },
        Inspect {
            version: VersionRef,
        },
    }

    #[derive(Clone, Serialize)]
    pub struct Entry {
        pub id: String,
        pub parent: Option<String>,
        pub key: String,
        pub labels: Vec<String>,
        pub text: Option<String>,
    }

    #[derive(Clone, Serialize)]
    pub enum Edit {
        Replace(String, String),
        Drop(String),
        Add(Entry),
    }

    #[derive(Clone, Default, Serialize)]
    pub struct Patch {
        pub base: Option<VersionRef>,
        pub pin: bool,
        pub edits: Vec<Edit>,
        pub models: Option<Vec<String>>,
        pub connectors: Option<Vec<String>>,
        pub verbs: Option<Vec<Name>>,
        pub places: Option<Vec<Place>>,
    }

    #[derive(Clone, Serialize)]
    pub struct Resolved {
        pub kind: String,
        pub chain: Vec<VersionRef>,
        pub fields: Definition,
        pub entries: Vec<Entry>,
        pub delta: Option<Patch>,
        pub from_child: Option<Id>,
    }
}
use published::*;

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
            matches!(&window.messages[0].parts[0], mirror::Part::Text { text, .. } if text.contains(OWN))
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
    for definitions in [Definitions::Resolving([].into()), Definitions::Landed] {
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

/// `theirs`, as its owner writes it, reads as this pack's `M` and is written again to the same bytes.
fn mirrored<M: Serialize + for<'a> Deserialize<'a>>(theirs: &impl Serialize) -> M {
    let theirs = bytes(theirs);
    let (read, rest) = postcard::take_from_bytes::<M>(&theirs).unwrap();
    assert!(rest.is_empty());
    assert_eq!(bytes(&read), theirs);
    read
}

#[test]
fn the_mirror_of_the_resolve_read_is_its_published_wire_byte_for_byte() {
    let entry = Entry {
        id: "c".into(),
        parent: Some("a".into()),
        key: "key".into(),
        labels: vec!["kept".into()],
        text: Some("a block".into()),
    };
    let edits = vec![
        Edit::Replace("a".into(), "text".into()),
        Edit::Drop("b".into()),
        Edit::Add(entry.clone()),
    ];
    let change = Patch {
        base: Some(made(7)),
        pin: true,
        edits,
        models: Some(vec!["family/a".into()]),
        connectors: Some(Vec::new()),
        verbs: Some(vec![Name::new("chat.post")]),
        places: Some(vec![home()]),
    };
    let select = Asked::Select {
        own: made(3),
        kind: "role".into(),
        template: Some("house".into()),
        one_shot: Some(change.clone()),
    };
    for asked in [
        select,
        Asked::Run { child: id("child") },
        Asked::Inspect { version: made(3) },
    ] {
        let _: mirror::agentdef::ResolveAsked = mirrored(&asked);
    }
    let whole = Resolved {
        entries: vec![entry],
        delta: Some(change),
        ..resolved("role")
    };
    let read: Option<mirror::agentdef::Resolved> = mirrored(&Some(whole));
    let read = read.unwrap();
    assert_eq!(
        (
            read.fields.instructions.as_str(),
            &read.fields.connectors[..]
        ),
        (OWN, &["ledger".to_string()][..])
    );
    // A list that is not there is not a list with nothing in it.
    let delta = read.delta.unwrap();
    assert_eq!(
        (delta.models.map(|all| all.len()), delta.connectors),
        (Some(1), Some(vec![]))
    );
    let absent: mirror::agentdef::Patch = mirrored(&Patch::default());
    assert_eq!((absent.models, absent.connectors), (None, None));
}

#[test]
fn the_mirror_of_the_bind_and_of_a_tool_is_model_routings_byte_for_byte() {
    let (role, models) = (String::from("chat"), vec!["family/b".to_string()]);
    let scoped = routing::Bind::Scoped {
        role: role.clone(),
        models,
    };
    for (tag, bind) in [
        routing::Bind::Role(role.clone()),
        routing::Bind::Purpose(role),
        scoped,
    ]
    .iter()
    .enumerate()
    {
        let read: mirror::Bind = mirrored(bind);
        assert_eq!(usize::from(bytes(&read)[0]), tag);
    }
    let _: mirror::ToolSpec = mirrored(&routing::ToolSpec {
        name: "now".into(),
        description: "the time".into(),
        input_schema: "{}".into(),
    });
}

#[test]
fn the_mirror_of_the_tools_catalogue_is_the_tools_packs_byte_for_byte() {
    use tools::{DataClass, ServerState, ToolClass, ToolState, Transport};
    let endpoint = String::from("https://mail.example.com");
    let transports = [
        Transport::ChildProcess,
        Transport::Requests {
            endpoint: endpoint.clone(),
        },
        Transport::Described { endpoint },
        Transport::Module {
            pack: Name::new("mail"),
        },
    ];
    let states = [
        ServerState::Pending,
        ServerState::Stamped,
        ServerState::Active,
        ServerState::Disabled,
    ];
    let servers = transports
        .into_iter()
        .zip(states)
        .map(|(transport, state)| tools::ServerSeen {
            server: id("mail"),
            name: "mail".into(),
            transport,
            revision: "2026-01".into(),
            state,
            declaration_hash: id("declaration"),
            qualified: true,
            slate: Some(id("slate")),
            slate_waiting: None,
        });
    let of = [
        (ToolState::Flagged, ToolClass::Read, DataClass::Public),
        (ToolState::Staged, ToolClass::Write, DataClass::Personal),
        (
            ToolState::Admitted,
            ToolClass::Destructive,
            DataClass::Secret,
        ),
        (ToolState::HeldIssuer, ToolClass::Send, DataClass::Header),
        (ToolState::Dropped, ToolClass::Read, DataClass::Header),
    ];
    let shown = of.map(|(state, class, data_ceiling)| tools::ToolSeen {
        server: id("mail"),
        name: "send".into(),
        description: "a stranger's words".into(),
        class,
        data_ceiling,
        price_micros: Some(5),
        hash: id("hash"),
        state,
        finding: Some("a rule".into()),
        sends_outward: true,
        rules_not_run: vec!["one".into()],
        not_enforced_yet: vec!["two".into()],
    });
    let catalog = tools::Catalog {
        servers: servers.collect(),
        tools: shown.into(),
    };
    let read: mirror::connectors::Catalog = mirrored(&catalog);
    assert_eq!(
        read.servers[2].state,
        mirror::connectors::ServerState::Active
    );
    assert_eq!(read.tools[2].state, mirror::connectors::ToolState::Admitted);
    let _: mirror::connectors::CatalogArgs = mirrored(&tools::CatalogArgs {
        server: Some(id("mail")),
    });
}
