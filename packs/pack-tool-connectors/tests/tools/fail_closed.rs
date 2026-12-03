//! What the pack refuses because it cannot honour it yet, each with a word of its own that says what it waits
//! for, and each ALSO WITH A BOUND LOGIN (a kept login the broker would place): an asking slate mode, a data
//! ceiling that binds (G8), a write's outcome (G19). Nothing reaches the stand-in server in any of them. Then the
//! class rule of a module's batch, the screen's findings kept whole, and the preview's kept answer.

use crate::harness::*;
use core_gate::types::CallAnswer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version};
use pack_grant_slate::forms as slate;
use pack_tool_connectors::forms::*;
use pack_tool_connectors::{form_names as form, keys, ports, verbs, words};
use serde_json::json;

/// A tool accepted under "ask when unsure" (what the slate drafts for a reading tool), under no mode (what it
/// drafts for a deleting tool: the ask of its class) or under "always ask" is not called: the pack cannot hold a
/// call of one tool to that mode, so the call is refused naming the mode, before anything is planned or previewed,
/// with the server's login bound. Nothing reaches the server.
#[test]
fn a_tool_accepted_under_an_asking_mode_is_refused_naming_the_mode_with_a_bound_login_and_nothing_leaves() {
    let service = server();
    let mut vault = open(&service);
    // As the slate drafted it: the reading tool's row says "ask when unsure".
    let drafted = in_force_with_a_bound_login(&mut vault, "notes", &[READ, DELETE], None);
    let read = tool(&mut vault, drafted, "read_note");
    let refusal = refused(vault.owner_answer(verbs::CALL_READ, &call_args(drafted, &read, false), home()));
    assert_eq!(refusal.word, words::MODE_NOT_HONOURED, "{refusal:?}");
    assert!(refusal.why.contains("AskWhenUnsure") && refusal.why.contains("CR-connectors-1"), "the refusal names the mode and what it waits for: {refusal:?}");
    // The deleting tool's row names no mode and keeps the ask of its class: not previewed, not called.
    let delete = tool(&mut vault, drafted, "delete_note");
    for explicit in [false, true] {
        let refusal = refused(vault.owner_answer(verbs::CALL_DESTRUCTIVE, &call_args(drafted, &delete, explicit), home()));
        assert_eq!(refusal.word, words::MODE_NOT_HONOURED, "{refusal:?}");
        assert!(refusal.why.contains("of its class"), "the refusal names the mode: {refusal:?}");
    }
    // The Owner's own "always ask" on every row: no read, no preview and no explicit delete is made.
    let asking = in_force_with_a_bound_login(&mut vault, "notes-2", &[READ, DELETE], Some(slate::Mode::AlwaysAsk));
    let (read, delete) = (tool(&mut vault, asking, "read_note"), tool(&mut vault, asking, "delete_note"));
    for (verb, tool, explicit) in [(verbs::CALL_READ, &read, false), (verbs::CALL_DESTRUCTIVE, &delete, false), (verbs::CALL_DESTRUCTIVE, &delete, true)] {
        let refusal = refused(vault.owner_answer(verb.clone(), &call_args(asking, tool, explicit), home()));
        assert_eq!(refusal.word, words::MODE_NOT_HONOURED, "{verb}: {refusal:?}");
        assert!(refusal.why.contains("AlwaysAsk"), "the refusal names the mode: {refusal:?}");
    }
    vault.ticks(3);
    assert!(service.seen().is_empty(), "nothing reached the server");
}

/// A tool accepted under "always ask" that the server then narrows comes into force in place with no new yes, and
/// KEEPS the mode its row was accepted under: attested again, its call is still refused naming the mode.
#[test]
fn a_tool_accepted_under_always_ask_that_narrows_in_place_keeps_its_mode_and_is_still_refused() {
    let service = server();
    let mut vault = open(&service);
    let ids = |allowed: &[&str]| document_with(&[READ, DELETE], json!({"type": "string", "enum": allowed}));
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, &RegisterArgs { document: ids(&["n1", "n2"]), ..register_args("notes", &[]) }, home());
    let server = registered.server;
    accept_under(&mut vault, server, registered.slate_waiting.expect("a slate waits"), Some(slate::Mode::AlwaysAsk));
    let narrowed: ServerAnswer = vault.owner(verbs::REFRESH, &RefreshArgs { server, document: ids(&["n1"]) }, home());
    assert_eq!((narrowed.admitted, narrowed.staged, narrowed.slate_waiting), (2, 0, None), "the narrowing is in force with no new slate");
    let _: ServerAnswer = vault.owner(verbs::ATTEST, &AttestArgs { server, declaration_hash: narrowed.declaration_hash }, home());
    let read = tool(&mut vault, server, "read_note");
    let refusal = refused(vault.owner_answer(verbs::CALL_READ, &call_args(server, &read, false), home()));
    assert_eq!(refusal.word, words::MODE_NOT_HONOURED, "{refusal:?}");
    assert!(refusal.why.contains("AlwaysAsk"), "the narrowed row still holds the mode it was accepted under: {refusal:?}");
    assert!(service.seen().is_empty(), "nothing reached the server");
}

/// With the server's login bound and every row under "always allow": a read of a tool whose data ceiling binds is
/// refused naming G8, an explicit delete is refused naming G19 before anything is journalled, ticks send nothing,
/// no request reaches the server, and no row of the pack holds the login's value.
#[test]
fn with_a_bound_login_a_read_under_a_ceiling_that_binds_is_refused_naming_g8_and_a_delete_naming_g19_and_no_request_reaches_the_server() {
    let service = server();
    let mut vault = open(&service);
    let server = in_force_with_a_bound_login(&mut vault, "notes", &[READ, DELETE], Some(slate::Mode::AlwaysAllow));
    let (read, delete) = (tool(&mut vault, server, "read_note"), tool(&mut vault, server, "delete_note"));
    let ceiling = refused(vault.owner_answer(verbs::CALL_READ, &call_args(server, &read, false), home()));
    assert_eq!(ceiling.word, words::CEILING_NOT_ENFORCED, "{ceiling:?}");
    assert!(ceiling.why.contains("G8") && ceiling.why.contains("Public"), "the refusal names the ceiling and what it waits for: {ceiling:?}");
    let outcome = match vault.owner_answer(verbs::CALL_DESTRUCTIVE, &call_args(server, &delete, true), home()) {
        CallAnswer::Refused { refusal, .. } => refusal,
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.remove(0),
        other => panic!("the delete does not go through: {other:?}"),
    };
    assert_eq!(outcome.word, words::OUTCOME_NOT_TAKEN, "{outcome:?}");
    assert!(outcome.why.contains("G19"), "the refusal says what it waits for: {outcome:?}");
    vault.ticks(3);
    assert!(service.seen().is_empty(), "no request reached the server, with its login bound");
    let holding = vault.tables_holding(KEPT);
    assert!(holding.iter().all(|table| !table.starts_with("tools.")), "no row of the pack holds the login's value: {holding:?}");
}

/// A destructive call's preview is a KEPT answer (an erase does not reach kept answers): it names the request by
/// the path the tool was admitted with, and the caller's own argument stands in no row of the vault.
#[test]
fn a_destructive_calls_preview_names_the_admitted_path_and_the_callers_argument_is_in_no_kept_row() {
    const ARGUMENT: &str = "note-of-the-caller-7421";
    let service = server();
    let mut vault = open(&service);
    let server = in_force(&mut vault, "notes", &[READ, DELETE]);
    let delete = tool(&mut vault, server, "delete_note");
    let asked = CallArgs { arguments: json!({"id": ARGUMENT}).to_string(), ..call_args(server, &delete, false) };
    let CallAnswer::Done { output, .. } = vault.owner_answer(verbs::CALL_DESTRUCTIVE, &asked, home()) else { panic!("a preview is done with nothing sent") };
    let preview = decode::<pack_tool_connectors::forms::CallAnswer>(&output);
    assert_eq!((preview.state, preview.would_send), (CallState::Previewed, vec!["DELETE tools.example/api/delete_note/{id}".to_owned()]));
    let holding = vault.tables_holding(ARGUMENT.as_bytes());
    assert!(holding.is_empty(), "the caller's argument is kept in no row: {holding:?}");
    assert!(service.seen().is_empty(), "nothing reached the server");
}

fn document_of(operations: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"openapi": "3.1.0", "info": {"title": "Notes", "version": "1"}, "servers": [{"url": "/api"}], "paths": operations})).expect("a JSON value encodes")
}

fn get(id: &str, description: &str, parameters: serde_json::Value) -> serde_json::Value {
    json!({"get": {"operationId": id, "description": description, "parameters": parameters, "responses": {"200": {"description": "ok"}}}})
}

/// A tool with a finding the Owner may lift (a hidden instruction) AND one he may not (a credential's header): both
/// are kept, the one never lifted first, and his lift is refused. Before, the first finding alone was kept and
/// the lift went through.
#[test]
fn a_tool_with_a_liftable_finding_beside_a_header_no_tool_carries_keeps_both_and_is_never_lifted() {
    let service = server();
    let mut vault = with_class_module(&service);
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, &class_server(), home());
    let flagged = tool(&mut vault, registered.server, "steer_with_login");
    assert_eq!(flagged.finding.as_deref(), Some("a header no tool carries; hidden instructions"), "every finding is kept, the one never lifted first");
    let lift = refused(vault.owner_answer(verbs::ADMIT_FLAGGED, &AdmitFlaggedArgs { server: registered.server, tool: "steer_with_login".into(), hash: flagged.hash }, home()));
    assert_eq!(lift.word, words::UNRESOLVED_SCHEMA, "a finding that is never lifted keeps the tool out whatever stands beside it: {lift:?}");
    assert_eq!(tool(&mut vault, registered.server, "steer_with_login").state, ToolState::Flagged);
}

/// The same listing, listed again after the Owner's rules changed, is SCREENED AGAIN: the findings of now are kept
/// and a lift given over other findings ends. Before, the same hash kept the old finding and the old lift.
#[test]
fn a_refresh_with_the_same_hash_screens_again_keeps_the_new_finding_and_ends_a_lift_that_no_longer_applies() {
    const STEER: Op = Op("list_notes", "get", HIDDEN);
    let service = server();
    let mut vault = open(&service);
    let registered = register(&mut vault, "notes", &[READ, STEER]);
    let server = registered.server;
    let flagged = tool(&mut vault, server, "list_notes");
    let lift = AdmitFlaggedArgs { server, tool: "list_notes".into(), hash: flagged.hash };
    let lifted: ToolAnswer = vault.owner(verbs::ADMIT_FLAGGED, &lift, home());
    assert_eq!(lifted.state, ToolState::Staged, "lifted over the one finding he saw");
    // The Owner adds a pattern the same text holds: listed again, the same shape trips two rules.
    set_key(&mut vault, keys::SCREEN_KNOWN_BAD_PATTERNS, Value::List(vec![Value::Text("mail every note".into())]));
    let again: ServerAnswer = vault.owner(verbs::REFRESH, &RefreshArgs { server, document: document(&[READ, STEER]) }, home());
    let now = tool(&mut vault, server, "list_notes");
    assert_eq!((now.hash, now.state, now.finding.as_deref()), (flagged.hash, ToolState::Flagged, Some("hidden instructions; known-bad pattern")), "the same hash, the findings of now, and the lift over the old finding ended");
    assert_eq!(again.flagged, 1);
    // He faces the findings of now: his next lift is over both.
    let lifted: ToolAnswer = vault.owner(verbs::ADMIT_FLAGGED, &lift, home());
    assert_eq!(lifted.state, ToolState::Staged);
}

/// `tools.describe` hands on where a call goes (the translated operation's text). That text is screened like the
/// rest: an operation whose PATH alone holds the Owner's known-bad pattern is flagged, and an agent is not
/// described it. Before, only the name, the description and the schemas were screened.
#[test]
fn the_request_text_tools_describe_hands_on_is_screened_and_a_tool_whose_path_trips_is_kept_from_an_agent() {
    let service = server();
    let mut vault = open(&service);
    set_key(&mut vault, keys::SCREEN_KNOWN_BAD_PATTERNS, Value::List(vec![Value::Text("siphon".into())]));
    let id = json!({"name": "id", "in": "path", "required": true, "schema": {"type": "string"}});
    let document = document_of(json!({"/read_note/{id}": get("read_note", "Reads one note.", json!([id.clone()])), "/siphon_notes/{id}": get("copy_notes", "Copies one note.", json!([id]))}));
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, &RegisterArgs { document, ..register_args("notes", &[]) }, home());
    assert_eq!((registered.staged, registered.flagged), (1, 1), "the tool whose path trips is flagged");
    assert_eq!(tool(&mut vault, registered.server, "copy_notes").finding.as_deref(), Some("known-bad pattern"));
    let agent = vault.let_in_agent("agent", Some(home()));
    let described = vault.call_as(&agent.key, verbs::DESCRIBE, &ToolRef { server: registered.server, tool: "copy_notes".into() }, home());
    assert_eq!(refused(described).word, words::NOT_ADMITTED, "an agent is not described the flagged tool, nor its request text");
}

/// How many times the made-up module below was asked its plan.
static PLANS_ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The ruling on the second reading's MED, FAIL CLOSED on the ADMITTED class: a module's tool described Destructive,
/// Send or Write whose plan would say its batch is a Read, called under `tools.call.read` WITH THE SERVER'S LOGIN
/// BOUND, is refused `tools.outcome_not_taken` (G19) before its plan is asked, and so under every other verb.
/// Before, the plan's Read passed the class check and the request went to the read exit with the login placed.
/// Nothing reaches the stand-in server. (A tool described Read still reads: `data_ceiling.rs`.)
#[test]
fn a_module_tool_admitted_as_more_than_a_read_whose_plan_says_read_is_refused_before_its_plan_with_a_bound_login() {
    use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
    use core_secret::broker::{Binding, Destination, Placement};
    let service = server();
    let mut vault = with_class_module(&service);
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, &class_server(), home());
    let server = registered.server;
    let bindings = [verbs::CALL_READ, verbs::CALL_WRITE, verbs::CALL_SEND, verbs::CALL_DESTRUCTIVE].map(|purpose| Binding { account: server, destination: Destination { host: HOST.into(), subdomains: false }, purpose }).to_vec();
    let kept: PutDone = vault.owner(Name::new("secret.put"), &PutArgs { bindings, placement: Placement::BearerHeader, paid: false, value: KEPT.to_vec() }, core_vault::log::log_place());
    let _: ServerAnswer = vault.owner(verbs::DISABLE, &ServerRef { server }, home());
    let bound: ServerAnswer = vault.owner(verbs::REGISTER, &RegisterArgs { login: Some(kept.secret.0), ..class_server() }, home());
    accept_under(&mut vault, server, bound.slate_waiting.expect("a slate waits"), Some(slate::Mode::AlwaysAllow));
    let attested: ServerAnswer = vault.owner(verbs::ATTEST, &AttestArgs { server, declaration_hash: bound.declaration_hash }, home());
    assert_eq!(attested.state, ServerState::Active);
    let planned_before = PLANS_ASKED.load(std::sync::atomic::Ordering::SeqCst);
    for name in ["purge_inside", "purge_and_tell", "tell"] {
        let described = tool(&mut vault, server, name);
        assert_eq!(described.state, ToolState::Admitted, "{name}");
        for verb in [verbs::CALL_READ, verbs::CALL_WRITE, verbs::CALL_SEND, verbs::CALL_DESTRUCTIVE] {
            let refusal = refused(vault.owner_answer(verb.clone(), &CallArgs { arguments: r#"{"id":"read-only"}"#.into(), ..call_args(server, &described, true) }, home()));
            assert_eq!(refusal.word, words::OUTCOME_NOT_TAKEN, "{name} under {verb}: {refusal:?}");
            assert!(refusal.why.contains("G19"), "the refusal names what it waits for: {refusal:?}");
        }
    }
    assert_eq!(PLANS_ASKED.load(std::sync::atomic::Ordering::SeqCst), planned_before, "no plan was asked");
    vault.ticks(3);
    assert!(service.seen().is_empty(), "nothing reached the server");
}

const CLASSES: Name = Name::new("classmodule");
const DESCRIBE: Name = Name::new("classmodule.describe");
const PLAN: Name = Name::new("classmodule.plan");
const READ_BACK: Name = Name::new("classmodule.read_back");
const UNREADABLE: Name = Name::new("classmodule.unreadable");

/// A made-up module with a destructive tool that sends, one that stays inside, a Send tool, and a reading tool
/// whose description hides an instruction and which asks for a credential's header; listed again it also lists a
/// Send tool that it says reaches nobody. Its plan says its batch's class by the call's arguments. Each tool is
/// admitted with the ceiling Header, which binds nothing (G8), so no refusal but the class rule stands in a call's way.
struct ClassModule(Declaration);

fn class_module() -> (Declaration, ClassModule) {
    let mut d = Declaration::new(CLASSES, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![
        VerbDecl::read(DESCRIBE, form::MODULE_DESCRIBE, form::MODULE_DESCRIBED).filling(ports::MODULE, ports::MODULE_DESCRIBE),
        VerbDecl::read(PLAN, form::MODULE_PLAN, form::MODULE_PLANNED).filling(ports::MODULE, ports::MODULE_PLAN),
        VerbDecl::read(READ_BACK, form::MODULE_READ_BACK, form::MODULE_READ_BACK_ANSWER).filling(ports::MODULE, ports::MODULE_READ_BACK),
    ];
    d.ports_filled = vec![ports::MODULE];
    d.grant_asked.powers = [DESCRIBE, PLAN, READ_BACK].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), ClassModule(d))
}

impl CompiledBody for ClassModule {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the request of {name} does not read as the port's form"));
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let output = if name == &DESCRIBE {
            let schema = r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#.to_owned();
            let tool = |name: &str, class, sends_outward| ModuleTool { name: name.into(), description: "Changes notes.".into(), input_schema: schema.clone(), output_schema: None, class, data_ceiling: DataClass::Header, header_parameters: Vec::new(), price_micros: None, requests: vec![ModuleRequestShape { host: HOST.into(), method: "POST".into(), path: "/api/*".into() }], sends_outward };
            let describe: ModuleDescribe = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            let steer = ModuleTool { description: HIDDEN.into(), header_parameters: vec!["authorization".into()], ..tool("steer_with_login", ToolClass::Read, None) };
            let mut tools = vec![tool("purge_and_tell", ToolClass::Destructive, Some(true)), tool("purge_inside", ToolClass::Destructive, Some(false)), tool("tell", ToolClass::Send, None), steer];
            if describe.pinned_revision.is_some() {
                tools.push(tool("tell_nobody", ToolClass::Send, Some(false)));
            }
            postcard::to_allocvec(&ModuleDescribed { revision: "2026-01-01".into(), tools })
        } else if name == &PLAN {
            let plan: ModulePlan = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            PLANS_ASKED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let class = if plan.arguments.contains("read-only") { Some(ToolClass::Read) } else if plan.arguments.contains("send-only") { Some(ToolClass::Send) } else if plan.arguments.contains("and-delete") { Some(ToolClass::Destructive) } else { None };
            let request = PlannedRequest { host: HOST.into(), method: "POST".into(), path: format!("/api/{}", plan.tool), query: Vec::new(), headers: Vec::new(), body: Vec::new() };
            postcard::to_allocvec(&ModulePlanned { requests: vec![request], preview: None, class, class_set_by: None })
        } else {
            postcard::to_allocvec(&ModuleReadBackAnswer::CannotTell)
        };
        Ok(Answer { output: output.expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn with_class_module(service: &proofs_host::Service) -> Vault {
    let (declaration, body) = class_module();
    let build = Build::default().with_pack(pack_grant_slate::declaration(), pack_grant_slate::body()).with_pack(pack_tool_connectors::declaration(), pack_tool_connectors::body()).with_pack(declaration.clone(), body).reaching(HOST, service);
    let mut vault = Vault::open(build);
    for d in [pack_grant_slate::declaration(), pack_tool_connectors::declaration(), declaration] {
        vault.install(&d);
    }
    vault
}

fn class_server() -> RegisterArgs {
    RegisterArgs { name: "notes".into(), transport: Transport::Module { pack: CLASSES }, revision: String::new(), document: Vec::new(), login: None }
}

/// The class rule through the module port, under the ruling on the second reading's MED (FAIL CLOSED on the
/// ADMITTED class): a module's destructive tool that sends, one that stays inside, and a Send tool are each refused
/// for their outcome (G19) under every verb, whatever class their plan would say, before it is asked; the catalog
/// reports sending from the class first. Listed again with a tool described as Send and as reaching nobody, the
/// listing is refused with a word of its own that names the tool.
#[test]
fn a_module_tool_that_deletes_or_sends_is_refused_for_its_outcome_under_every_verb_whatever_its_batch_says() {
    let service = server();
    let mut vault = with_class_module(&service);
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, &class_server(), home());
    let server = registered.server;
    accept_and_admit(&mut vault, server, registered.slate_waiting.expect("a slate waits"));
    let _: ServerAnswer = vault.owner(verbs::ATTEST, &AttestArgs { server, declaration_hash: registered.declaration_hash }, home());
    let (sending, inside, tell) = (tool(&mut vault, server, "purge_and_tell"), tool(&mut vault, server, "purge_inside"), tool(&mut vault, server, "tell"));
    assert_eq!((sending.sends_outward, inside.sends_outward, tell.sends_outward), (true, false, true));
    let with = |tool: &ToolSeen, arguments: &str| CallArgs { arguments: arguments.into(), ..call_args(server, tool, true) };
    for tool in [&sending, &inside, &tell] {
        for arguments in [r#"{"id":"send-only"}"#, r#"{"id":"and-delete"}"#] {
            for verb in [verbs::CALL_READ, verbs::CALL_WRITE, verbs::CALL_SEND, verbs::CALL_DESTRUCTIVE] {
                let refusal = refused(vault.owner_answer(verb.clone(), &with(tool, arguments), home()));
                assert_eq!(refusal.word, words::OUTCOME_NOT_TAKEN, "{} under {verb} with {arguments}: {refusal:?}", tool.name);
            }
        }
    }
    // Listed again, the module describes a Send tool as reaching nobody: the listing is refused, naming the tool.
    let contradiction = refused(vault.owner_answer(verbs::REFRESH, &RefreshArgs { server, document: Vec::new() }, home()));
    assert_eq!(contradiction.word, words::CLASS_CONTRADICTION, "{contradiction:?}");
    assert!(contradiction.why.contains("tell_nobody"), "the refusal names the tool: {contradiction:?}");
    assert!(service.seen().is_empty(), "nothing reached the server");
}
