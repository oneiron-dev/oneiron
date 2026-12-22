//! The same builder on a core written by hand, with no vault: which of the other packs a window asks and what it
//! makes of each answer; the assembler by itself; and the mirrored wire, byte for byte against its owners.

use crate::stand_ins::published::{Edit, Entry, Patch, ResolveAsked, Resolved};
use crate::stand_ins::{added, bytes, home, id, installed};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{
    MemoryCalls, RecordBody, Source, TABLE_RECORD, Writer, WriterClass,
};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue, level};
use core_pack_api::rows::store::{BlobHash, ByteRange, Draft, Row, RowKey, Stamp, View};
use core_pack_api::{
    ActContext, ActInput, AnswerNotAtHand, BoundEnvelope, CoreCalls, InnerCall, PortAnswer,
    PortCall, SettingsInForce,
};
use pack_agent_definitions::forms::{Bound, Definition, DialValue, SkillRef, VersionRef};
use pack_agent_loop::body::window::{self, Built, LocalTool, LocalToolSource};
use pack_agent_loop::forms::{self as mirror, ChildStart, RunRef, SeatRun};
use pack_agent_loop::model_request::{
    ContinuationNote, PastStep, PastStepShown, PastTurn, RequestParts, Role, assemble_request,
};
use pack_agent_loop::{outside, words};
use pack_tool_connectors::forms as tools;
use proptest::prelude::*;
use serde::Serialize;
use std::cell::RefCell;
use std::collections::BTreeMap;

const INPUT: &str = "count these three";
const TEXT: &str = "Answer with one number.";

// ---- a core and a view written by hand ----

type Script<'a> = &'a dyn Fn(&Name) -> InnerCall;

/// A core that answers each verb as its script says and keeps every question.
struct Core<'a> {
    asked: RefCell<Vec<(Name, Vec<u8>)>>,
    script: Script<'a>,
}

impl CoreCalls for Core<'_> {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let frame = postcard::from_bytes::<ActInput>(input).expect("a frame");
        self.asked.borrow_mut().push((verb.clone(), frame.args));
        (self.script)(verb)
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        panic!("a window stages no bytes")
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        panic!("a window reads no large bytes")
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        panic!("a window calls no port")
    }
    fn memory(&self) -> &dyn MemoryCalls {
        panic!("the prompt here is a record")
    }
}

/// A view of one row.
struct OneRow(RowKey, Row);

impl View for OneRow {
    fn get(&self, key: &RowKey) -> Option<Row> {
        (key == &self.0).then(|| self.1.clone())
    }
    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        panic!("a window scans nothing")
    }
    fn seq(&self) -> u64 {
        1
    }
}

fn prompt() -> RowKey {
    RowKey::new(TABLE_RECORD, b"the prompt".to_vec())
}

fn view() -> OneRow {
    let writer = Writer {
        id: id("asker"),
        class: WriterClass::Outside,
    };
    let said = RecordBody {
        text: INPUT.into(),
        fields: BTreeMap::new(),
        writer,
        source: Source::UserStated,
        level: level::PRIVATE,
    };
    let stamp = Stamp {
        who: id("asker"),
        when: Moment(1),
        basis: id("basis"),
        machine: id("machine"),
    };
    let draft = Draft::of(prompt(), Name::new("loop.tests_message"), home(), &said);
    let (key, row) = draft.stamped(&stamp);
    OneRow(key, row)
}

fn context() -> ActContext {
    let person = id("person");
    ActContext {
        actor: Holder::person(person),
        for_whom: Holder::person(person),
        place: home(),
        settings: SettingsInForce::new(),
        at: Moment(10_000),
        act: id("act"),
        scope: ScopeValue::nothing(person, Moment(10_000)),
    }
}

fn run() -> SeatRun {
    let start = ChildStart {
        definition: id("definition"),
        version: 3,
        need: Name::new("loop.tests_need"),
        prompt: prompt(),
        narrowing: None,
        parent: None,
    };
    SeatRun {
        run: RunRef::Child {
            asker: id("asker"),
            child: id("child"),
        },
        id: id("child"),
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

/// The window built on `script`, and what was asked for it: each verb, and the arguments it was handed.
fn built(
    run: &SeatRun,
    local: Option<&dyn LocalToolSource>,
    script: Script<'_>,
) -> (Result<Built, Name>, Vec<(Name, Vec<u8>)>) {
    let core = Core {
        asked: RefCell::default(),
        script,
    };
    let built = window::build(&context(), &view(), &core, local, run, &[]);
    (built, core.asked.into_inner())
}

fn done<T: Serialize>(value: &T) -> InnerCall {
    InnerCall::Done(bytes(value))
}

fn refused(word: Name) -> InnerCall {
    InnerCall::Refused(Refusal::new(word, "the stand-in's text"))
}

fn made(version: u32) -> VersionRef {
    VersionRef {
        definition: id("definition"),
        version,
    }
}

fn resolved(kind: &str, connectors: &[&str]) -> Resolved {
    Resolved {
        kind: kind.into(),
        chain: vec![made(1), made(3)],
        fields: Definition {
            instructions: TEXT.into(),
            connectors: connectors.iter().map(|name| name.to_string()).collect(),
            ..Definition::default()
        },
        entries: Vec::new(),
        delta: None,
        from_child: Some(id("another child")),
    }
}

fn verbs(asked: &[(Name, Vec<u8>)]) -> Vec<Name> {
    asked.iter().map(|(verb, _)| verb.clone()).collect()
}

fn system(built: &Built) -> String {
    let messages = built.window.messages.iter();
    let system = messages.filter(|message| message.role == mirror::Role::System);
    let parts = system.flat_map(|message| message.parts.iter());
    let texts = parts.map(|part| match part {
        mirror::Part::Text { text, .. } => text.as_str(),
        other => panic!("a window is text: {other:?}"),
    });
    texts.collect()
}

// ---- which reads a window makes ----

#[test]
fn a_function_asks_for_no_board_and_no_memory_and_every_other_kind_does() {
    let resolve = outside::AGENTDEF_RESOLVE;
    let ambient = [outside::BOARD_FRAME_PEEK, outside::RECALL_ASK];
    for kind in ["role", "function", "a kind this pack does not know"] {
        let script = |verb: &Name| match verb {
            verb if verb == &resolve => done(&Some(resolved(kind, &[]))),
            _ => refused(Name::new("grant.missing_power")),
        };
        let (window, asked) = built(&run(), None, &script);
        assert!(window.is_ok());
        // The recorded context of the run's own child, once; never the definition again, a choice, a catalogue
        // nothing was chosen from, or the child it was started from.
        let own = bytes(&ResolveAsked::Run { child: id("child") });
        assert_eq!(asked[0], (resolve.clone(), own), "{kind}");
        let expected = if kind == "function" {
            &ambient[..0]
        } else {
            &ambient[..]
        };
        assert_eq!(verbs(&asked[1..]), expected, "{kind}");
    }
}

#[test]
fn a_context_this_act_is_not_shown_whole_ends_the_window_and_nothing_else_is_asked() {
    let mut cut = bytes(&Some(resolved("role", &[])));
    cut.truncate(cut.len() - 1);
    let answers = [
        refused(Name::new("agentdef.no_such_definition")),
        refused(Name::new("grant.missing_power")),
        InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld),
        InnerCall::Done(cut),
        InnerCall::Done(b"no such form".to_vec()),
    ];
    for answer in answers {
        let (window, asked) = built(&run(), None, &|_| answer.clone());
        assert_eq!(
            window.err(),
            Some(words::DEFINITION_NOT_SHOWN),
            "{answer:?}"
        );
        assert_eq!(verbs(&asked), [outside::AGENTDEF_RESOLVE], "{answer:?}");
    }
}

/// A run with no recorded context, and one on an installation from before the read, read their definition's version
/// as ever; an agent's own run asks for neither.
#[test]
fn an_ordinary_start_reads_its_version_and_an_agents_own_run_asks_for_no_context() {
    let none = done(&None::<Resolved>);
    let older = refused(outside::NO_SUCH_VERB);
    for answer in [none, older] {
        let script = |verb: &Name| match verb {
            verb if verb == &outside::AGENTDEF_RESOLVE => answer.clone(),
            _ => refused(Name::new("grant.missing_power")),
        };
        let (window, asked) = built(&run(), None, &script);
        assert_eq!(
            window.err(),
            Some(words::DEFINITION_NOT_SHOWN),
            "its version is not shown"
        );
        assert_eq!(
            verbs(&asked),
            [outside::AGENTDEF_RESOLVE, outside::AGENTDEF_GET]
        );
        assert_eq!(asked[1].1, bytes(&(id("definition"), Some(3_u32))));
    }
    let cause = mirror::Cause {
        kind: Name::new("loop.tests_message"),
        row: prompt(),
    };
    let wake = mirror::WakeCarried {
        wake: id("wake"),
        cause,
        class: mirror::MessageClass::FollowUp,
        caused_by: id("agent"),
    };
    let own = SeatRun {
        run: RunRef::OfAgent {
            agent: id("agent"),
            n: 1,
        },
        wakes: vec![wake],
        child: None,
        ..run()
    };
    let (window, asked) = built(&own, None, &|_| refused(Name::new("grant.missing_power")));
    assert!(window.is_ok_and(|window| window.context.is_none()));
    assert_eq!(
        verbs(&asked),
        [outside::BOARD_FRAME_PEEK, outside::RECALL_ASK]
    );
}

// ---- the tools of the connectors chosen ----

fn server(name: &str, state: tools::ServerState) -> tools::ServerSeen {
    tools::ServerSeen {
        server: id(name),
        name: name.into(),
        transport: tools::Transport::ChildProcess,
        revision: "2026-01".into(),
        state,
        declaration_hash: id("declaration"),
        qualified: true,
        slate: None,
        slate_waiting: None,
    }
}

fn tool(server: &str, name: &str, state: tools::ToolState) -> tools::ToolSeen {
    tools::ToolSeen {
        server: id(server),
        name: name.into(),
        description: format!("a stranger's words about {name}"),
        class: tools::ToolClass::Read,
        data_ceiling: tools::DataClass::Header,
        price_micros: None,
        hash: id("hash"),
        state,
        finding: None,
        sends_outward: false,
        rules_not_run: Vec::new(),
        not_enforced_yet: Vec::new(),
    }
}

/// What the tools pack shows is names and states, never a schema: the tools in force of the chosen connectors are told
/// by name in the teaching, and no spec is made of one. Beside them a host's own installed tool keeps its actual spec.
#[test]
fn a_shown_catalogue_is_told_by_name_for_the_chosen_connectors_and_never_made_a_spec() {
    use tools::ServerState::{Active, Disabled};
    use tools::ToolState::{Admitted, Dropped, Flagged, Staged};
    let catalogue = tools::Catalog {
        servers: vec![
            server("mail", Active),
            server("ledger", Active),
            server("old", Disabled),
            server("maps", Active),
        ],
        tools: vec![
            tool("mail", "send", Admitted),
            tool("mail", "purge", Staged),
            tool("mail", "", Flagged),
            tool("ledger", "audit", Admitted),
            tool("ledger", "gone", Dropped),
            tool("old", "read", Admitted),
            tool("maps", "route", Admitted),
        ],
    };
    let chosen = ["mail", "ledger", "old", "absent"];
    let script = |verb: &Name| match verb {
        verb if verb == &outside::AGENTDEF_RESOLVE => done(&Some(resolved("function", &chosen))),
        verb if verb == &outside::TOOLS_CATALOG => done(&catalogue),
        other => panic!("a function asks for nothing more: {other:?}"),
    };
    let source = |_: &Place| installed();
    let (window, asked) = built(&run(), Some(&source), &script);
    let window = window.expect("a window");
    assert_eq!(
        asked[1],
        (
            pack_tool_connectors::verbs::CATALOG,
            bytes(&tools::CatalogArgs { server: None })
        )
    );
    let system = system(&window);
    assert!(
        system.contains("- mail: send\n- ledger: audit"),
        "{system:?}"
    );
    for untold in [
        "purge", "gone", "old", "maps", "route", "absent", "stranger",
    ] {
        assert!(!system.contains(untold), "{untold:?} in {system:?}");
    }
    let of_ledger = |tool: &LocalTool| tool.connector == "ledger";
    let specs: Vec<_> = installed()
        .into_iter()
        .filter(of_ledger)
        .map(|tool| tool.spec)
        .collect();
    assert_eq!(
        window.call.tools, specs,
        "the actual specs, and none made up"
    );
    let named = [
        "ledger/balance",
        "ledger/search",
        "mail/send",
        "ledger/audit",
    ];
    assert_eq!(window.context.expect("recorded").tools, named);
    // The read refused (the pack not there, its power not held on the way): the request carries no tool and says none.
    let none = |verb: &Name| match verb {
        verb if verb == &outside::AGENTDEF_RESOLVE => done(&Some(resolved("function", &chosen))),
        _ => refused(Name::new("grant.missing_power")),
    };
    let (without, _) = built(&run(), None, &none);
    let without = without.expect("a window");
    let (plain, _) = built(&run(), None, &|_| done(&Some(resolved("function", &[]))));
    let plain = plain.expect("a window");
    assert!(without.call.tools.is_empty());
    assert_eq!(
        bytes(&without.window),
        bytes(&plain.window),
        "the path with no tool"
    );
}

// ---- the assembler ----

const TEACHING: &str = "TEACHING: write a program.";
const BOARD: &str = "BOARD: what is pinned.";
const NOTE: &str = "NOTE: what is remembered.";

fn parts(task: &str, steps: usize) -> RequestParts<'_> {
    let past = |step: usize| PastStep {
        fold_tail: Vec::new(),
        shown: PastStepShown::Turn(PastTurn {
            program: format!("program {step}"),
            console: format!("console {step}"),
            console_whole: true,
            ..PastTurn::default()
        }),
    };
    RequestParts {
        system_prompt: TEACHING.into(),
        task,
        self_brief: Some("BRIEF".into()),
        past_steps: (0..steps).map(past).collect(),
        trailing_fold_tail: Vec::new(),
        bindings_brief: None,
        board_state: Some(BOARD.into()),
        memory_note: Some(NOTE.into()),
        continuation: Some(ContinuationNote {
            step: 1,
            prompt: "CONTINUED".into(),
        }),
        turn_interrupts: Some("INTERRUPT".into()),
        wire: "the wire",
        wake_line: Some("WAKE".into()),
    }
}

/// Every text of the messages `role` says.
fn texts(request: &pack_agent_loop::model_request::AssembledRequest, role: Role) -> Vec<&str> {
    let messages = request
        .messages
        .iter()
        .filter(|message| message.role == role);
    messages
        .flat_map(|message| message.parts.iter().map(String::as_str))
        .collect()
}

proptest! {
    /// For every kind, instructions, task and number of kept steps: the instructions stand once, in the system text,
    /// before the teaching; the task is the user's; the ambient parts ride for every kind but a function; and nothing
    /// else differs from what today's assembler makes of the same parts.
    #[test]
    fn a_fork_is_assembled_with_its_instructions_once_and_ambient_parts_by_its_kind(
        kind in prop_oneof![Just("role"), Just("function"), Just("anything")],
        // Marks that no other part holds, so a count of one is a count of this text.
        words in "[a-z ]{0,20}",
        blank in any::<bool>(),
        task in "[a-z ]{0,20}",
        steps in 0_usize..4,
    ) {
        let rendered = if blank { "  \n".to_string() } else { format!("RULES<{words}>\nline two") };
        let task = format!("TASK<{task}>");
        let request = parts(&task, steps).assemble_fork(kind, &rendered);
        let system = texts(&request, Role::System).concat();
        let user = texts(&request, Role::User).join("\n");
        prop_assert_eq!(system.matches(TEACHING).count(), 1);
        if blank {
            prop_assert_eq!(&system, TEACHING);
        } else {
            prop_assert_eq!(system.matches(rendered.as_str()).count(), 1);
            prop_assert!(system.find(rendered.as_str()) < system.find(TEACHING));
            prop_assert!(!user.contains("RULES<"));
        }
        prop_assert!(user.contains(&task) && !system.contains(&task));
        let ambient = kind != "function";
        for part in [BOARD, NOTE] {
            prop_assert_eq!(user.matches(part).count(), usize::from(ambient));
            prop_assert!(!system.contains(part));
        }
        let mut plain = parts(&task, steps);
        if !ambient {
            (plain.board_state, plain.memory_note) = (None, None);
        }
        let plain = assemble_request(plain);
        prop_assert_eq!(&request.messages[1..], &plain.messages[1..]);
        prop_assert_eq!(request.console_slot, plain.console_slot);
    }
}

// ---- the mirrored wire ----

/// `theirs`, as its owner encodes it, reads as `M` and is encoded again to the same bytes.
fn mirrored<T: Serialize, M: Serialize + serde::de::DeserializeOwned>(theirs: &T) -> M {
    let theirs = bytes(theirs);
    let (read, rest) = postcard::take_from_bytes::<M>(&theirs).expect("the mirror reads it");
    assert!(rest.is_empty(), "nothing is left unread");
    assert_eq!(bytes(&read), theirs);
    read
}

fn entry(id: &str, parent: Option<&str>, text: Option<&str>) -> Entry {
    Entry {
        id: id.into(),
        parent: parent.map(str::to_owned),
        key: format!("key of {id}"),
        labels: vec!["kept".into(), "short".into()],
        text: text.map(str::to_owned),
    }
}

/// A change with every field told from every other.
fn change() -> Patch {
    let edits = vec![
        Edit::Replace("a".into(), "text".into()),
        Edit::Drop("b".into()),
        Edit::Add(entry("c", Some("a"), None)),
        added("one block more"),
    ];
    Patch {
        base: Some(made(7)),
        pin: true,
        edits,
        models: Some(vec!["family/a".into()]),
        connectors: Some(Vec::new()),
        verbs: Some(vec![Name::new("chat.post")]),
        places: Some(vec![home()]),
    }
}

fn whole_definition() -> Definition {
    Definition {
        name: "Clerk".into(),
        description: "counts".into(),
        instructions: TEXT.into(),
        skills: vec![SkillRef {
            name: "count".into(),
            min_version: Some("2".into()),
        }],
        connectors: vec!["ledger".into()],
        models: vec!["family/b".into()],
        voice: Some("low".into()),
        persona_hole: Some("clerk".into()),
        seat: Some(pack_agent_loop::PACK),
        bound: Bound {
            verbs: vec![Name::new("chat.post")],
            places: vec![home()],
            propose_only: true,
        },
        dials: vec![DialValue {
            key: Name::new("tasks.refusal"),
            value: core_pack_api::decls::setting::Value::Bool(true),
        }],
    }
}

#[test]
fn the_mirror_of_the_resolve_read_is_its_published_wire_byte_for_byte() {
    use mirror::agentdef;
    let select = ResolveAsked::Select {
        own: made(3),
        kind: "role".into(),
        template: Some("house".into()),
        one_shot: Some(change()),
    };
    let run = ResolveAsked::Run { child: id("child") };
    let inspect = ResolveAsked::Inspect { version: made(3) };
    for (place, asked) in [&select, &run, &inspect].into_iter().enumerate() {
        assert_eq!(
            usize::from(bytes(asked)[0]),
            place,
            "the cases in their published order"
        );
        let _: agentdef::ResolveAsked = mirrored(asked);
    }
    let of_run = agentdef::ResolveAsked::Run { child: id("child") };
    assert_eq!(bytes(&of_run), bytes(&run));
    let whole = Resolved {
        kind: "role".into(),
        chain: vec![made(1), made(3)],
        fields: whole_definition(),
        entries: vec![
            entry("a", None, None),
            entry("b", Some("a"), Some("a block")),
        ],
        delta: Some(change()),
        from_child: Some(id("another child")),
    };
    let read: Option<agentdef::Resolved> = mirrored(&Some(whole));
    let read = read.expect("an answer");
    // Each field where its owner put it, not only as many bytes.
    assert_eq!(read.fields.instructions, TEXT);
    assert_eq!(read.fields.models, ["family/b"]);
    assert_eq!(read.fields.connectors, ["ledger"]);
    assert_eq!(read.chain.last().map(|made| made.version), Some(3));
    let delta = read.delta.expect("a change");
    assert_eq!(delta.models.as_deref(), Some(&["family/a".to_string()][..]));
    // A list that is not there is not a list with nothing in it.
    assert_eq!(
        (delta.connectors, delta.places.is_some()),
        (Some(Vec::new()), true)
    );
    let absent: agentdef::Patch = mirrored(&Patch::default());
    assert_eq!((absent.models, absent.connectors), (None, None));
    assert_eq!(
        mirrored::<_, Option<agentdef::Resolved>>(&None::<Resolved>),
        None
    );
}

/// Both sides of the bind: the two cases that were there keep their bytes, and the scoped one is the third on both.
#[test]
fn the_mirror_of_the_bind_and_of_a_tool_is_model_routings_byte_for_byte() {
    use pack_model_routing::forms as theirs;
    let models: Vec<String> = vec!["family/b".into(), "family/a".into()];
    let role = String::from("chat");
    let scoped = theirs::Bind::Scoped {
        role: role.clone(),
        models: models.clone(),
    };
    let read: mirror::Bind = mirrored(&scoped);
    assert_eq!(
        read,
        mirror::Bind::Scoped {
            role: role.clone(),
            models
        }
    );
    assert_eq!(bytes(&scoped)[0], 2);
    let read: mirror::Bind = mirrored(&theirs::Bind::Role(role.clone()));
    assert_eq!(
        (read, bytes(&theirs::Bind::Role(role.clone()))),
        (mirror::Bind::Role(role.clone()), b"\x00\x04chat".to_vec())
    );
    let read: mirror::Bind = mirrored(&theirs::Bind::Purpose(role.clone()));
    assert_eq!(
        (read, bytes(&theirs::Bind::Purpose(role.clone()))),
        (mirror::Bind::Purpose(role), b"\x01\x04chat".to_vec())
    );
    let spec = theirs::ToolSpec {
        name: "now".into(),
        description: "the time".into(),
        input_schema: "{}".into(),
    };
    let read: mirror::ToolSpec = mirrored(&spec);
    assert_eq!(
        (read.name, read.description, read.input_schema),
        (spec.name, spec.description, spec.input_schema)
    );
}

#[test]
fn the_mirror_of_the_tools_catalogue_is_the_tools_packs_byte_for_byte() {
    use mirror::connectors;
    use tools::{DataClass, ServerState, ToolClass, ToolState, Transport};
    assert_eq!(outside::TOOLS_CATALOG, pack_tool_connectors::verbs::CATALOG);
    for server in [None, Some(id("mail"))] {
        let _: connectors::CatalogArgs = mirrored(&tools::CatalogArgs { server });
    }
    let of = |transport, state| tools::ServerSeen {
        transport,
        slate: Some(id("slate")),
        ..server("mail", state)
    };
    let endpoint = || String::from("https://mail.example.com");
    let servers = vec![
        of(
            Transport::Requests {
                endpoint: endpoint(),
            },
            ServerState::Pending,
        ),
        of(
            Transport::Described {
                endpoint: endpoint(),
            },
            ServerState::Stamped,
        ),
        of(
            Transport::Module {
                pack: Name::new("mail"),
            },
            ServerState::Active,
        ),
        of(Transport::ChildProcess, ServerState::Disabled),
        of(Transport::ChildProcess, ServerState::Removed),
    ];
    let of = |state, class, data_ceiling| tools::ToolSeen {
        class,
        data_ceiling,
        price_micros: Some(5),
        finding: Some("a rule".into()),
        sends_outward: true,
        rules_not_run: vec!["one".into()],
        not_enforced_yet: vec!["two".into()],
        ..tool("mail", "send", state)
    };
    let shown = vec![
        of(ToolState::Flagged, ToolClass::Read, DataClass::Public),
        of(ToolState::Staged, ToolClass::Write, DataClass::Personal),
        of(
            ToolState::Admitted,
            ToolClass::Destructive,
            DataClass::Secret,
        ),
        of(ToolState::HeldIssuer, ToolClass::Send, DataClass::Header),
        of(ToolState::Dropped, ToolClass::Read, DataClass::Header),
    ];
    let read: connectors::Catalog = mirrored(&tools::Catalog {
        servers,
        tools: shown,
    });
    assert_eq!(read.servers[2].state, connectors::ServerState::Active);
    assert_eq!(read.tools[2].state, connectors::ToolState::Admitted);
    assert_eq!(
        (read.servers[0].name.as_str(), read.tools[0].name.as_str()),
        ("mail", "send")
    );
    assert_eq!(read.tools[0].server, id("mail"));
}

/// The parts of a step that stood before keep their bytes: a run with no recorded context is written and read as ever.
#[test]
fn an_ordinary_step_keeps_its_stored_form_and_its_answer() {
    let request = mirror::RequestMade {
        digest: id("digest"),
        earlier: mirror::EarlierLines::Cold,
        board_rode: false,
        action: mirror::RequestAction::First,
    };
    let opened = mirror::StepOpened {
        frame: None,
        fold_epoch: None,
        request,
        calls_at: 1,
    };
    let first = |value: Vec<u8>| value[0];
    assert_eq!(first(bytes(&mirror::StepPart::Opened(opened.clone()))), 0);
    let whole = mirror::StepShown::Whole {
        step: 0,
        opened: Some(opened.clone()),
        closed: None,
    };
    assert_eq!(first(bytes(&whole)), 0);
    let context = mirror::ContextMade {
        kind: "role".into(),
        prefix: id("prefix"),
        chain: Vec::new(),
        change: None,
        models: None,
        connectors: Vec::new(),
        tools: Vec::new(),
    };
    let part = mirror::StepPart::OpenedInContext {
        opened: opened.clone(),
        context: context.clone(),
    };
    assert_eq!(
        first(bytes(&part)),
        2,
        "after the two parts that were there"
    );
    let shown = mirror::StepShown::InContext {
        step: 0,
        opened: Some(opened),
        closed: None,
        context,
    };
    assert_eq!(
        first(bytes(&shown)),
        3,
        "after the three answers that were there"
    );
}
