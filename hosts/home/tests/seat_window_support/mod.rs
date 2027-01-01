//! Serve the linked packs over both Unix doors, capturing the routed requests at the model slot.

pub use host_home::linked;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Reach;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use host_node::{Host, Opening, door, forms::Forms};
use pack_agent_dispatch::forms::{Advance, Advanced, Cause, WakeArgs, Woken};
use pack_agent_loop::outside::MODEL_ROLE;
use pack_model_routing::{
    forms::{
        CallKind, Failure, FailureClass, Finish, Locality, Message, Model, ModelHere, OfferRow,
        PaidBy, Part, Provider, ROUTE_NAME_PREFIX, Role, Season, SlotAnswer, SlotDescribed,
        SlotRequestOnRoute, Terminal, names,
    },
    port, verbs,
};
use pack_tasks::facts::Fact as TaskFact;
use pack_tasks::forms::{AssignArgs, Brief, CreateArgs, Created, FactRow, Moved, TaskRef};
use proofs_host::Machine;
use proofs_host::program::{fed, read, text, wait_within};
use proofs_host::seats::raw;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const ONEIRON_BIN: &str = env!("CARGO_BIN_EXE_oneiron");
pub const SCRIPTED_SLOT_PACK: &str = "scripted_slot";
pub const SCRIPTED_OFFER: &str = "offer-scripted-slot";
pub const SCRIPTED_WIRE_MODEL: &str = "scripted-wire-model";
pub const SEAT_PACKS: [&str; 11] = [
    "notes",
    "talk",
    "tasks",
    "model",
    "agentdef",
    "board",
    "recall",
    "loop",
    "dispatch",
    "fold",
    SCRIPTED_SLOT_PACK,
];
const SOCKET_WAIT: Duration = Duration::from_secs(30);
const SETTLE_WAIT: Duration = Duration::from_secs(15);

pub fn verified_forms(packs: &[Name]) -> Forms {
    let linked = linked::linked();
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &linked.compiled, &linked.forms);
    for name in packs {
        let mut matches = linked.compiled.iter().filter(|d| d.name == *name);
        let pack = matches.next().unwrap_or_else(|| panic!("{name} missing"));
        assert!(matches.next().is_none(), "{name} linked twice");
        assert_eq!(core_pack::validate(pack), Ok(()));
        for verb in &pack.verbs {
            for form in [&verb.input, &verb.output] {
                assert!(forms.schema(form).is_some(), "{form} of {}", verb.name);
            }
        }
    }
    forms
}

pub fn test_id(tag: &str) -> Id {
    Id::of(Purpose::new("seat.window.support"), &[tag.as_bytes()])
}

pub fn text_joined(message: &Message) -> String {
    message
        .parts
        .iter()
        .map(|part| {
            let Part::Text { text, .. } = part else {
                panic!("expected a text-only request, got {part:?}");
            };
            text.as_str()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapturedSlotRequest {
    pub messages: Vec<Message>,
}

impl CapturedSlotRequest {
    pub fn ordered_roles(&self) -> Vec<Role> {
        self.messages.iter().map(|m| m.role).collect()
    }

    pub fn all_text(&self) -> String {
        self.messages
            .iter()
            .map(text_joined)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Default)]
pub struct ScriptedSlot(Arc<Mutex<Script>>);

#[derive(Default)]
struct Script {
    replies: VecDeque<String>,
    captured: Vec<CapturedSlotRequest>,
    heard: Vec<(String, u64)>,
    failures: BTreeMap<String, FailureClass>,
    offline: Option<String>,
}

impl ScriptedSlot {
    pub fn push_text_reply(&self, text: &str) {
        self.0.lock().unwrap().replies.push_back(text.to_owned());
    }

    pub fn captured(&self) -> Vec<CapturedSlotRequest> {
        self.captured_since(0)
    }

    pub fn captured_since(&self, start: usize) -> Vec<CapturedSlotRequest> {
        self.0.lock().unwrap().captured[start..].to_vec()
    }

    pub fn call_count(&self) -> usize {
        self.0.lock().unwrap().captured.len()
    }

    pub fn offline(&self, model: &str) {
        self.0.lock().unwrap().offline = Some(model.to_owned());
    }

    pub fn fails_at(&self, offers: &[(&str, FailureClass)]) {
        self.0.lock().unwrap().failures = offers
            .iter()
            .map(|(offer, why)| (offer.to_string(), *why))
            .collect();
    }

    pub fn take_heard(&self) -> Vec<(String, u64)> {
        std::mem::take(&mut self.0.lock().unwrap().heard)
    }
}

const DESCRIBE: Name = Name::new("scripted_slot.describe");
const SERVE: Name = Name::new("scripted_slot.serve");
const HEARD: Name = Name::new("scripted_slot.request_heard");
const UNREADABLE: Name = Name::new("scripted_slot.unreadable");

pub fn scripted_slot_declaration() -> Declaration {
    let mut d = Declaration::new(Name::new(SCRIPTED_SLOT_PACK), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: HEARD,
        guarded: false,
    }];
    let describe = VerbDecl::read(DESCRIBE, names::NOTHING, names::SLOT_DESCRIBED)
        .filling(port::SLOT, port::DESCRIBE);
    let mut serve = VerbDecl::write(
        SERVE,
        names::SLOT_REQUEST,
        names::SLOT_ANSWER,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[HEARD],
    )
    .filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![describe, serve];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [DESCRIBE, SERVE].into();
    d.words.error_words = vec![UNREADABLE];
    d
}

fn answered(value: &impl Serialize) -> Answer {
    Answer {
        output: postcard::to_allocvec(value).unwrap(),
        ..Answer::default()
    }
}

impl CompiledBody for ScriptedSlot {
    fn pin(&self) -> Pin {
        scripted_slot_declaration().pin()
    }
    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = |_| Refusal::new(UNREADABLE, "scripted_slot input does not decode");
        let args = postcard::from_bytes::<ActInput>(input).map_err(bad)?.args;
        let mut script = self.0.lock().unwrap();
        if name == &DESCRIBE {
            let here = ModelHere {
                ready: script.offline.is_none(),
                model: script
                    .offline
                    .clone()
                    .unwrap_or_else(|| SCRIPTED_WIRE_MODEL.to_owned()),
                kinds: vec![CallKind::Generate],
            };
            return Ok(answered(&SlotDescribed {
                models: vec![here],
                serve_keeps_no_answer: true,
            }));
        }
        let SlotRequestOnRoute {
            request,
            route_name,
        } = postcard::from_bytes(&args).map_err(bad)?;
        let offer = route_name
            .strip_prefix(ROUTE_NAME_PREFIX)
            .expect("route names its offer");
        script
            .heard
            .push((offer.to_owned(), request.limits.context_tokens));
        script.captured.push(CapturedSlotRequest {
            messages: request.messages,
        });
        if let Some(why) = script.failures.get(offer) {
            return Ok(answered(&SlotAnswer::Failed(Failure::of(*why))));
        }
        let text = script
            .replies
            .pop_front()
            .unwrap_or_else(|| "```not-a-bare-program```".to_owned());
        Ok(answered(&SlotAnswer::Served {
            parts: vec![Part::Text {
                text,
                signature: None,
            }],
            terminal: Terminal {
                finish: Finish::Stop,
                usage: None,
                model_answered: None,
                partial: None,
            },
        }))
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

pub fn scripted_catalogue() -> (Provider, Model, OfferRow, Season) {
    let provider = Provider {
        filler: Name::new(SCRIPTED_SLOT_PACK),
        locality: Locality::ThirdParty,
        sends_output_cap: false,
        ..chat::provider(SCRIPTED_SLOT_PACK, "scripted.invalid", None)
    };
    let model = Model {
        context_tokens: 100_000,
        max_output_tokens: 1_000,
        ..chat::model("family/scripted", "scripted test model")
    };
    let offer = chat::offer(
        SCRIPTED_OFFER,
        &model.id,
        SCRIPTED_SLOT_PACK,
        SCRIPTED_WIRE_MODEL,
        PaidBy::Free,
    );
    let season = Season {
        name: "latest".to_owned(),
        roles: BTreeMap::from([(MODEL_ROLE.to_owned(), vec![SCRIPTED_OFFER.to_owned()])]),
        replaced: None,
    };
    (provider, model, offer, season)
}

#[derive(Clone, Debug)]
pub struct AgentSeat {
    pub person: Id,
    pub key_folder: PathBuf,
}

#[derive(Clone, Debug)]
pub struct CliReply {
    pub status_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub json: Option<Value>,
}

impl CliReply {
    pub fn answer(&self) -> Option<&str> {
        self.json.as_ref()?.get("answer")?.as_str()
    }

    pub fn is_done(&self) -> bool {
        self.status_code == Some(0) && self.answer() == Some("done")
    }

    pub fn is_held(&self) -> bool {
        self.status_code == Some(0) && self.answer() == Some("held")
    }

    pub fn is_refused(&self) -> bool {
        self.status_code == Some(1)
            && self
                .json
                .as_ref()
                .is_some_and(|error| error["data"]["word"].is_string())
    }

    pub fn output_raw_bytes(&self) -> Vec<u8> {
        let hex_str = self
            .json
            .as_ref()
            .and_then(|v| v.get("output_raw"))
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| panic!("expected output_raw in reply: {self:?}"));
        hex::decode_vec(hex_str).expect("valid hex output_raw")
    }

    pub fn decode_output<T: DeserializeOwned>(&self) -> T {
        let bytes = self.output_raw_bytes();
        postcard::from_bytes(&bytes).expect("postcard output decodes")
    }
}

pub struct SeatWindowVault {
    pub machine: Machine,
    pub place: Place,
    pub owner_sock: PathBuf,
    pub seats_sock: PathBuf,
    pub slot: ScriptedSlot,
    pub machine_id: Id,
    pub owner_person: Id,
}

impl SeatWindowVault {
    pub fn new(world_tag: &str, start_ms: u64) -> Self {
        let machine = Machine::new();
        machine.at(start_ms);
        let place = Place::whole_world(test_id(world_tag));
        let owner_sock = machine.folder().join("owner.door");
        let seats_sock = machine.folder().join("seats.door");
        let slot = ScriptedSlot::default();

        let host = proofs_host::open(Self::linked(&machine));
        let machine_id = host.gate().machine();
        let owner_person = host.gate().first_person().unwrap().0;
        host.close();
        Self {
            machine,
            place,
            owner_sock,
            seats_sock,
            slot,
            machine_id,
            owner_person,
        }
    }

    fn linked(machine: &Machine) -> Opening {
        let packs = linked::linked();
        Opening {
            compiled: packs.compiled,
            bodies: packs.bodies,
            forms: packs.forms,
            ..machine.opening()
        }
    }

    pub fn build_opening(&self) -> Opening {
        let mut opening = Self::linked(&self.machine);
        opening.compiled.push(scripted_slot_declaration());
        opening.bodies.push(Arc::new(self.slot.clone()));
        opening
    }

    pub fn open(&self) -> Host {
        proofs_host::open(self.build_opening())
    }

    pub fn wake_task(
        &self,
        host: &mut Host,
        agent: &AgentSeat,
        place: Place,
        task: Id,
        attempt: Id,
    ) -> Cause {
        let cause = Cause {
            kind: pack_tasks::kinds::FACT,
            row: accepted_fact_key(host, task, attempt),
        };
        let args = WakeArgs {
            agent: agent.person,
            cause: cause.clone(),
            line: None,
            class: None,
            job: None,
            from: None,
        };
        self.serve(host, |door| {
            let reply = door.cli_call_raw(agent, "dispatch.wake", place, &args);
            assert!(reply.is_done(), "dispatch.wake: {reply:?}");
            let _: Woken = reply.decode_output();
        });
        cause
    }

    pub fn serve<T>(&self, host: &mut Host, f: impl FnOnce(&DoorSession<'_>) -> T) -> T {
        for socket in [&self.owner_sock, &self.seats_sock] {
            if let Err(error) = fs::remove_file(socket) {
                assert_eq!(
                    error.kind(),
                    std::io::ErrorKind::NotFound,
                    "{socket:?}: {error}"
                );
            }
        }
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                host.serve_with_seats(&self.owner_sock, Some(&self.seats_sock))
                    .expect("serve_with_seats exits cleanly");
            });

            wait_within(SOCKET_WAIT, "both doors to open", || {
                assert!(!server.is_finished(), "host stopped before binding sockets");
                UnixStream::connect(&self.owner_sock).ok()?;
                UnixStream::connect(&self.seats_sock).ok()?;
                Some(())
            });
            let session = DoorSession {
                owner_sock: &self.owner_sock,
                seats_sock: &self.seats_sock,
                machine: &self.machine,
                machine_id: self.machine_id,
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&session)));
            let stopped = door::ask(&self.owner_sock, "stop", &json!({}));
            server.join().expect("door server thread joined");
            let value = result.unwrap_or_else(|payload| std::panic::resume_unwind(payload));
            stopped.expect("the Owner can stop the doors");
            value
        })
    }
}

pub struct DoorSession<'a> {
    pub owner_sock: &'a Path,
    pub seats_sock: &'a Path,
    pub machine: &'a Machine,
    pub machine_id: Id,
}

impl DoorSession<'_> {
    pub fn owner_rpc(&self, method: &str, params: Value) -> Value {
        door::ask(self.owner_sock, method, &params).expect("owner door rpc succeeds")
    }

    fn params(verb: &str, place: Option<Place>, args: Value) -> Value {
        let mut params = json!({"verb": verb, "args": args});
        if let Some(p) = place {
            params["place"] = json!(p);
        }
        params
    }

    pub fn owner_call_raw(&self, verb: &str, place: Option<Place>, args: Value) -> Value {
        self.owner_rpc("call", Self::params(verb, place, args))
    }

    pub fn owner_call_named(
        &self,
        verb: &str,
        place: Option<Place>,
        args: Value,
        call_name: &str,
    ) -> Value {
        let mut params = Self::params(verb, place, args);
        params["call"] = json!(call_name);
        self.owner_rpc("call", params)
    }

    pub(crate) fn done(&self, params: Value) -> Value {
        wait_within(SETTLE_WAIT, text(&params["verb"]), || {
            let mut reply = self.owner_rpc("call", params.clone());
            if reply["result"]["answer"] == "held" {
                self.approve_all_open_asks();
                self.owner_rpc("status", json!({}));
                return None;
            }
            assert_eq!(reply["result"]["answer"], "done", "{params}: {reply}");
            Some(reply["result"].take())
        })
    }

    pub fn owner_call_done(&self, verb: &str, place: Option<Place>, args: Value) -> Value {
        let mut params = Self::params(verb, place, args);
        params["call"] = json!(door::fresh_name());
        self.done(params)
    }

    pub fn install<'a>(&self, names: impl IntoIterator<Item = &'a str>) {
        let linked = self.owner_rpc("linked", json!({}));
        let packs = linked["result"]["packs"].as_array().expect("linked packs");
        for name in names {
            let pack = packs
                .iter()
                .find(|p| p["name"] == name)
                .unwrap_or_else(|| panic!("pack {name} not linked"));
            let declaration = text(&pack["declaration_raw"]);
            self.done(json!({
                "verb":"pack.install", "args_raw":declaration, "call":format!("install-{name}")
            }));
        }
    }

    pub fn configure_scripted_model(&self, place: Place) {
        let (provider, model, offer, season) = scripted_catalogue();
        for (verb, row) in [
            (verbs::PROVIDER_PUT, json!(provider)),
            (verbs::MODEL_PUT, json!(model)),
            (verbs::OFFER_PUT, json!(offer)),
            (verbs::SEASON_PUT, json!(season)),
            (verbs::HERE_REPORT, Value::Null),
        ] {
            self.owner_call_done(verb.as_str(), Some(place), row);
        }
    }

    pub fn enrol_agent(&self, label: &str, place: Place, extra_powers: &[Name]) -> AgentSeat {
        let invite = json!({
            "kind": "Agent", "label": label, "lasts": 86_400_000,
            "by_link": false, "asks_account": false,
        });
        let invited = self.owner_call_done("people.invite", None, invite);
        let person: Id = read(&invited["output"]["person"]);
        self.owner_call_done(
            "people.accept",
            None,
            json!({"invitation":invited["output"]["invitation"]}),
        );
        self.owner_call_done(
            "grant.give",
            None,
            json!({
                "holder":{"kind":"Person","id":person}, "role":"member","powers":extra_powers,
                "reach":Reach::At(place),"kind":"Ordinary","line_maxima":{},"widens":null,
            }),
        );
        self.owner_call_done(
            "machine.name_agent",
            None,
            json!({
                "agent":person,"machine":self.machine_id,"moved_from":null,
            }),
        );
        let key_folder = self.machine.folder().join(format!("key-{label}"));
        let key = key_folder.to_str().unwrap();
        let made = run_oneiron_cli(
            self.owner_sock,
            &["key", "new", key, "--person", &person.to_hex()],
            b"",
        );
        assert_eq!(made.status_code, Some(0), "{made:?}");
        self.done(json!({
            "verb":"people.enrol_key","args_raw":text(&made.json.unwrap()["args_raw"]),
            "call":format!("enrol-{label}-{}",person.to_hex()),
        }));
        AgentSeat { person, key_folder }
    }

    pub fn open_asks(&self) -> Vec<Value> {
        read(&self.owner_call_done("checkin.open_asks", None, Value::Null)["output"])
    }

    pub fn approve_all_open_asks(&self) -> usize {
        let asks = self.open_asks();
        let count = asks.len();
        for ask in asks {
            self.owner_call_done(
                "checkin.answer",
                None,
                json!({
                    "ask": ask["ask"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                    "effect": ask["effect"],
                }),
            );
        }
        count
    }

    pub fn advance_time_ms(&self, ms: u64) {
        self.machine.later(ms);
    }

    pub fn cli_as_agent(&self, agent: &AgentSeat, args: &[&str], input: &[u8]) -> CliReply {
        let mut full = vec!["--as", agent.key_folder.to_str().unwrap()];
        full.extend_from_slice(args);
        run_oneiron_cli(self.seats_sock, &full, input)
    }

    pub fn advance_task(
        &self,
        agent: &AgentSeat,
        place: Place,
        cause: &Cause,
        expected: u64,
        call: &str,
    ) -> Advanced {
        let args = Advance {
            cause: cause.clone(),
            expected,
        };
        let reply = self.cli_advance_stdin(agent, place, &args, Some(call));
        assert!(reply.is_done(), "{call}: {reply:?}");
        reply.decode_output()
    }

    pub fn cli_advance_stdin(
        &self,
        agent: &AgentSeat,
        place: Place,
        args: &impl Serialize,
        call_name: Option<&str>,
    ) -> CliReply {
        let place_json = serde_json::to_string(&place).expect("place json");
        let stdin_json = serde_json::to_vec(args).expect("Advance json");
        let mut cli_args = vec![
            "call",
            "dispatch.advance",
            "--place",
            &place_json,
            "--args-stdin",
        ];
        if let Some(name) = call_name {
            cli_args.push("--call");
            cli_args.push(name);
        }
        self.cli_as_agent(agent, &cli_args, &stdin_json)
    }

    pub fn cli_call_raw<T: Serialize>(
        &self,
        agent: &AgentSeat,
        verb: &str,
        place: Place,
        args: &T,
    ) -> CliReply {
        let place = serde_json::to_string(&place).unwrap();
        self.cli_as_agent(
            agent,
            &["call", verb, "--place", &place, "--args-raw", &raw(args)],
            b"",
        )
    }

    pub fn approve_and_finish_advance(
        &self,
        agent: &AgentSeat,
        place: Place,
        args: &impl Serialize,
        call_name: &str,
    ) -> CliReply {
        wait_within(SETTLE_WAIT, "dispatch.advance", || {
            self.approve_all_open_asks();
            self.owner_rpc("status", json!({}));
            let reply = self.cli_advance_stdin(agent, place, args, Some(call_name));
            (!reply.is_held()).then_some(reply)
        })
    }

    pub fn create_and_assign_task(
        &self,
        place: Place,
        line: &str,
        objective: &str,
        assignee: Id,
    ) -> Id {
        let mut create = CreateArgs::line(line);
        create.brief = Brief {
            objective: objective.to_owned(),
            intent: "Deliver through the real loop seat.".to_owned(),
            limits: vec!["Keep cursor rows content-free.".to_owned()],
            read_first: Vec::new(),
            done_means: vec!["Scripted model slot heard the brief once.".to_owned()],
            ask_when: Vec::new(),
        };
        let created_val = self.owner_call_done("tasks.create", Some(place), json!(create));

        let created: Created = read(&created_val["output"]);
        let assign = AssignArgs {
            task: created.task,
            to: assignee,
        };
        self.owner_call_done("tasks.assign", Some(place), json!(assign));
        created.task
    }

    pub fn agent_take_task(&self, agent: &AgentSeat, place: Place, task: Id) -> Moved {
        let reply = self.cli_call_raw(agent, "tasks.take", place, &TaskRef { task });
        assert!(reply.is_done(), "tasks.take failed: {reply:?}");
        reply.decode_output::<Moved>()
    }
}

pub fn run_oneiron_cli(door_sock: &Path, args: &[&str], stdin_bytes: &[u8]) -> CliReply {
    let out = fed(
        Command::new(ONEIRON_BIN)
            .args(args)
            .env(door::DOOR_VAR, door_sock),
        stdin_bytes,
    );
    let stdout = String::from_utf8(out.stdout).expect("CLI output is UTF-8");
    let stderr = String::from_utf8(out.stderr).expect("CLI errors are UTF-8");
    let json = serde_json::from_str(&stdout).ok();
    CliReply {
        status_code: out.status.code(),
        stdout,
        stderr,
        json,
    }
}

pub fn scan_table(host: &Host, table: &Name) -> Vec<(Vec<u8>, Row)> {
    host.gate().store_snapshot().scan(table, &[])
}

pub fn count_table(host: &Host, table: &Name) -> usize {
    scan_table(host, table).len()
}

pub fn accepted_fact_key(host: &Host, task: Id, attempt: Id) -> RowKey {
    let prefix = [task.to_stored().as_slice(), b"/"].concat();
    let rows = host
        .gate()
        .store_snapshot()
        .scan(&pack_tasks::kinds::FACT, &prefix);
    let mut accepted = rows.into_iter().filter_map(|(key, row)| {
        let fact: FactRow = row
            .read_in_form()
            .expect("each task fact has the declared form");
        assert_eq!(fact.task, task);
        matches!(fact.fact, TaskFact::Accepted {attempt: seen, ..} if seen == attempt)
            .then(|| RowKey::new(pack_tasks::kinds::FACT, key))
    });
    let found = accepted.next().expect("the attempt was accepted");
    assert!(
        accepted.next().is_none(),
        "multiple acceptances for one attempt"
    );
    found
}

pub mod carried;
#[path = "../chat_fixture/mod.rs"]
pub mod chat;
pub mod room;
pub mod start;
