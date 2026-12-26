//! Reusable real-Gate test support for Objective 28 seat/window integration rows.
//!
//! Wires the real `host-home` linked declarations/bodies, a real compiled `model.slot` scripted
//! filler (`answer_not_kept = true`), real `oneiron` CLI calls over the seats unix door, and
//! simulated time advancement without production shortcuts or sleeps for simulated waits.

#![allow(dead_code)]

pub use host_home::linked;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Reach;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use host_node::{Host, Opening, door};
use pack_agent_dispatch::forms::{Advance, WakeArgs};
use pack_agent_loop::body::carry::LocalStepSource;
use pack_agent_loop::outside as loop_outside;
use pack_model_routing::forms::{
    CacheWindows, CallKind, Finish, Locality, Model, ModelHere, OfferRow, PaidBy, Part, Prices,
    Provider, Role, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal,
};
use pack_tasks::facts::Fact as TaskFact;
use pack_tasks::forms::{
    AssignArgs, Brief, CreateArgs, Created, FactRow, Moved, Role as TaskRole, TaskRef,
};
use proofs_host::Machine;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const ONEIRON_BIN: &str = env!("CARGO_BIN_EXE_oneiron");
pub const SCRIPTED_SLOT_PACK: &str = "scripted_slot";
pub const SCRIPTED_SLOT_CALLS: Name = Name::new("scripted_slot.calls");
pub const SCRIPTED_OFFER: &str = "offer-scripted-slot";
pub const SCRIPTED_WIRE_MODEL: &str = "scripted-wire-model";
const SOCKET_WAIT: Duration = Duration::from_secs(30);
const SETTLE_WAIT: Duration = Duration::from_secs(15);

pub fn test_id(tag: &str) -> Id {
    Id::of(Purpose::new("seat.window.support"), &[tag.as_bytes()])
}

/// One message captured at the `model.slot` boundary: ordered role plus length-delimited part
/// bytes (`u32::to_le_bytes(part.len()) || part_bytes` concatenated for every part).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedMessage {
    pub role: Role,
    pub length_delimited_parts: Vec<u8>,
}

impl CapturedMessage {
    /// Decodes the length-delimited part byte frames back into individual byte slices.
    pub fn parts(&self) -> Vec<&[u8]> {
        let mut out = Vec::new();
        let mut rest = self.length_delimited_parts.as_slice();
        while !rest.is_empty() {
            assert!(rest.len() >= 4, "truncated part length prefix");
            let len = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
            rest = &rest[4..];
            assert!(rest.len() >= len, "truncated part payload");
            out.push(&rest[..len]);
            rest = &rest[len..];
        }
        out
    }

    pub fn text_joined(&self) -> String {
        self.parts()
            .into_iter()
            .filter_map(|p| std::str::from_utf8(p).ok())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Full capture of a single `model.slot.serve` request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedSlotRequest {
    pub messages: Vec<CapturedMessage>,
}

impl CapturedSlotRequest {
    pub fn ordered_roles(&self) -> Vec<Role> {
        self.messages.iter().map(|m| m.role).collect()
    }

    pub fn all_text(&self) -> String {
        self.messages
            .iter()
            .map(CapturedMessage::text_joined)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Shared handle for scripting replies and inspecting captured requests of the real compiled
/// `model.slot` filler.
#[derive(Clone, Default)]
pub struct ScriptedSlot {
    state: Arc<Mutex<ScriptedSlotState>>,
}

#[derive(Default)]
struct ScriptedSlotState {
    replies: VecDeque<SlotAnswer>,
    captured: Vec<CapturedSlotRequest>,
}

impl ScriptedSlot {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_reply(&self, answer: SlotAnswer) {
        self.state
            .lock()
            .expect("slot lock")
            .replies
            .push_back(answer);
    }

    pub fn push_text_reply(&self, text: &str) {
        self.push_reply(SlotAnswer::Served {
            parts: vec![Part::Text {
                text: text.to_owned(),
                signature: None,
            }],
            terminal: Terminal {
                finish: Finish::Stop,
                usage: None,
                model_answered: None,
                partial: None,
            },
        });
    }

    pub fn captured(&self) -> Vec<CapturedSlotRequest> {
        self.state.lock().expect("slot lock").captured.clone()
    }

    pub fn call_count(&self) -> usize {
        self.state.lock().expect("slot lock").captured.len()
    }
}

pub fn scripted_slot_declaration() -> Declaration {
    let mut d = Declaration::new(Name::new(SCRIPTED_SLOT_PACK), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(
        SCRIPTED_SLOT_CALLS,
        SCRIPTED_SLOT_CALLS,
        Shape::Table,
    )];
    d.effects = vec![EffectDecl {
        name: Name::new("scripted_slot.call_rows"),
        guarded: false,
    }];
    let describe = VerbDecl::read(
        Name::new("scripted_slot.describe"),
        pack_model_routing::forms::names::NOTHING,
        pack_model_routing::forms::names::SLOT_DESCRIBED,
    )
    .filling(
        pack_model_routing::port::SLOT,
        pack_model_routing::port::DESCRIBE,
    );
    let mut serve = VerbDecl::write(
        Name::new("scripted_slot.serve"),
        pack_model_routing::forms::names::SLOT_REQUEST,
        pack_model_routing::forms::names::SLOT_ANSWER,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[Name::new("scripted_slot.call_rows")],
    )
    .filling(
        pack_model_routing::port::SLOT,
        pack_model_routing::port::SERVE,
    );
    serve.answer_not_kept = true;
    d.verbs = vec![describe, serve];
    d.ports_filled = vec![pack_model_routing::port::SLOT];
    d.grant_asked.powers = [
        Name::new("scripted_slot.describe"),
        Name::new("scripted_slot.serve"),
    ]
    .into_iter()
    .collect();
    d.words.error_words = vec![Name::new("scripted_slot.unreadable")];
    d
}

pub struct ScriptedSlotBody {
    decl: Declaration,
    slot: ScriptedSlot,
}

impl ScriptedSlotBody {
    pub fn new(slot: ScriptedSlot) -> Self {
        Self {
            decl: scripted_slot_declaration(),
            slot,
        }
    }
}

fn encode_length_delimited_parts(parts: &[Part]) -> Vec<u8> {
    let mut buf = Vec::new();
    for part in parts {
        let bytes = match part {
            Part::Text { text, .. } => text.as_bytes().to_vec(),
            other => postcard::to_allocvec(other).expect("part encodes"),
        };
        let len = u32::try_from(bytes.len()).expect("part length fits u32");
        buf.extend_from_slice(&len.to_le_bytes());
        buf.extend_from_slice(&bytes);
    }
    buf
}

impl CompiledBody for ScriptedSlotBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || {
            Refusal::new(
                Name::new("scripted_slot.unreadable"),
                "scripted_slot input does not decode",
            )
        };
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| bad())?
            .args;
        if name.as_str() == "scripted_slot.describe" {
            let described = SlotDescribed {
                models: vec![ModelHere {
                    model: SCRIPTED_WIRE_MODEL.to_owned(),
                    ready: true,
                    kinds: vec![CallKind::Generate],
                }],
                serve_keeps_no_answer: true,
            };
            return Ok(Answer {
                output: postcard::to_allocvec(&described).expect("described encodes"),
                ..Answer::default()
            });
        }
        let req = postcard::from_bytes::<SlotRequest>(&args).map_err(|_| bad())?;
        let captured = CapturedSlotRequest {
            messages: req
                .messages
                .iter()
                .map(|m| CapturedMessage {
                    role: m.role,
                    length_delimited_parts: encode_length_delimited_parts(&m.parts),
                })
                .collect(),
        };
        let reply = {
            let mut guard = self.slot.state.lock().expect("slot lock");
            guard.captured.push(captured);
            guard.replies.pop_front().unwrap_or(SlotAnswer::Served {
                parts: vec![Part::Text {
                    text: "```not-a-bare-program```".to_owned(),
                    signature: None,
                }],
                terminal: Terminal {
                    finish: Finish::Stop,
                    usage: None,
                    model_answered: None,
                    partial: None,
                },
            })
        };
        let key = RowKey::new(
            SCRIPTED_SLOT_CALLS,
            postcard::to_allocvec(&cx.place).expect("place encodes"),
        );
        let prev = view.get(&key);
        let next_count = prev.as_ref().and_then(|r| r.read::<u64>()).unwrap_or(0) + 1;
        let expected = prev.map_or(Expected::Absent, |r| Expected::Version(r.version()));
        let batch = Batch::new().expect(key.clone(), expected).put(Draft::of(
            key,
            SCRIPTED_SLOT_CALLS,
            cx.place,
            &next_count,
        ));
        Ok(Answer {
            output: postcard::to_allocvec(&reply).expect("slot answer encodes"),
            batch,
            ..Answer::default()
        })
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

/// The rows that lead a run of the loop to the scripted filler: its provider, one model, the offer of that model, and
/// the season that gives the loop's role to the offer.
pub fn scripted_catalogue() -> (Provider, Model, OfferRow, Season) {
    let provider = Provider {
        name: SCRIPTED_SLOT_PACK.to_owned(),
        filler: Name::new(SCRIPTED_SLOT_PACK),
        locality: Locality::ThirdParty,
        host: Some("scripted.invalid".to_owned()),
        base_path: "/v1".to_owned(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_owned())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model {
        id: "family/scripted".to_owned(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 100_000,
        max_output_tokens: 1_000,
        prices: Prices::default(),
        descriptions: [
            "scripted test model".to_owned(),
            String::new(),
            String::new(),
            String::new(),
        ],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offer = OfferRow {
        name: SCRIPTED_OFFER.to_owned(),
        model: model.id.clone(),
        provider: SCRIPTED_SLOT_PACK.to_owned(),
        wire_model: SCRIPTED_WIRE_MODEL.to_owned(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
        outside_agent: false,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    };
    let season = Season {
        name: "latest".to_owned(),
        roles: BTreeMap::from([(
            loop_outside::MODEL_ROLE.to_owned(),
            vec![SCRIPTED_OFFER.to_owned()],
        )]),
        replaced: None,
    };
    (provider, model, offer, season)
}

/// Enrolled agent seat with its key folder for `oneiron --as <key_folder>`.
#[derive(Clone, Debug)]
pub struct AgentSeat {
    pub person: Id,
    pub key_folder: PathBuf,
}

/// Captured output of a real `oneiron` binary invocation.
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

#[test]
fn a_panic_is_not_a_cli_refusal() {
    let reply = CliReply {
        status_code: Some(101),
        stdout: String::new(),
        stderr: String::new(),
        json: Some(json!({"data": {"word": "checkin.opening_asked_too_soon"}})),
    };
    assert!(!reply.is_refused());
}

/// Fresh rooted scratch vault configured with real `host-home` linked packs and a scripted
/// `model.slot` compiled filler.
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
        let slot = ScriptedSlot::new();

        let (machine_id, owner_person) = {
            let mut opening = machine.opening();
            let packs = linked::linked();
            opening.compiled = packs.compiled;
            opening.bodies = packs.bodies;
            opening.forms = packs.forms;
            let host = proofs_host::open(opening);
            let m = host.gate().machine();
            let p = host.gate().first_person().expect("first person").0;
            host.close();
            (m, p)
        };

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

    pub fn build_opening(&self) -> Opening {
        let mut opening = self.machine.opening();
        let packs = linked::linked();
        opening.compiled = packs.compiled;
        opening.bodies = packs.bodies;
        opening.forms = packs.forms;
        opening.compiled.push(scripted_slot_declaration());
        opening
            .bodies
            .push(Arc::new(ScriptedSlotBody::new(self.slot.clone())));
        opening
    }

    pub fn build_opening_with_local_loop(
        &self,
        local_steps: impl LocalStepSource + 'static,
    ) -> Opening {
        let mut opening = self.build_opening();
        let old_pins: Vec<Pin> = opening
            .compiled
            .iter()
            .filter(|d| d.name == pack_agent_loop::PACK)
            .map(Declaration::pin)
            .collect();
        opening.compiled.retain(|d| d.name != pack_agent_loop::PACK);
        opening.bodies.retain(|b| !old_pins.contains(&b.pin()));
        opening.compiled.push(pack_agent_loop::declaration());
        opening
            .bodies
            .push(Arc::new(pack_agent_loop::body::body_with_local_steps(
                local_steps,
            )));
        opening
    }

    pub fn open(&self) -> Host {
        proofs_host::open(self.build_opening())
    }

    pub fn open_with_local_loop(&self, local_steps: impl LocalStepSource + 'static) -> Host {
        proofs_host::open(self.build_opening_with_local_loop(local_steps))
    }

    /// Serves both owner and seats unix doors on `host`, runs `f`, and cleanly stops the door.
    pub fn serve<T>(&self, host: &mut Host, f: impl FnOnce(&DoorSession<'_>) -> T) -> T {
        let _ = fs::remove_file(&self.owner_sock);
        let _ = fs::remove_file(&self.seats_sock);
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                host.serve_with_seats(&self.owner_sock, Some(&self.seats_sock))
                    .expect("serve_with_seats exits cleanly");
            });
            let start = Instant::now();
            while UnixStream::connect(&self.owner_sock).is_err()
                || UnixStream::connect(&self.seats_sock).is_err()
            {
                assert!(
                    !server.is_finished(),
                    "host server exited before binding sockets"
                );
                assert!(start.elapsed() < SOCKET_WAIT, "timed out waiting for door");
                thread::sleep(Duration::from_millis(10));
            }
            let session = DoorSession {
                owner_sock: &self.owner_sock,
                seats_sock: &self.seats_sock,
                machine: &self.machine,
                machine_id: self.machine_id,
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&session)));
            let _ = door::ask(&self.owner_sock, "stop", &json!({}));
            server.join().expect("door server thread joined");
            match result {
                Ok(val) => val,
                Err(payload) => std::panic::resume_unwind(payload),
            }
        })
    }
}

/// Active door client session against a live `Host::serve_with_seats`.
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

    pub fn owner_call_raw(&self, verb: &str, place: Option<Place>, args: Value) -> Value {
        let mut params = json!({"verb": verb, "args": args});
        if let Some(p) = place {
            params["place"] = json!(p);
        }
        self.owner_rpc("call", params)
    }

    pub fn owner_call_named(
        &self,
        verb: &str,
        place: Option<Place>,
        args: Value,
        call_name: &str,
    ) -> Value {
        let mut params = json!({"verb": verb, "args": args, "call": call_name});
        if let Some(p) = place {
            params["place"] = json!(p);
        }
        self.owner_rpc("call", params)
    }

    /// Calls a verb as the Owner, approving any held ask automatically until `done`.
    pub fn owner_call_done(&self, verb: &str, place: Option<Place>, args: Value) -> Value {
        let call_name = format!(
            "owner-{verb}-{}",
            test_id(&format!("{verb}:{place:?}:{args}:{}", self.machine.now())).to_hex()
        );
        let mut reply = self.owner_call_named(verb, place, args.clone(), &call_name);
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < SETTLE_WAIT,
                    "timed out settling held owner call {verb}: {reply}"
                );
                let _ = self.owner_rpc("status", json!({}));
                self.approve_all_open_asks();
                thread::sleep(Duration::from_millis(70));
                reply = self.owner_call_named(verb, place, args.clone(), &call_name);
            }
        }
        assert_eq!(
            reply["result"]["answer"], "done",
            "expected done for owner {verb}: {reply}"
        );
        reply["result"].clone()
    }

    pub fn install_pack(&self, pack: &str) {
        let linked = self.owner_rpc("linked", json!({}));
        let packs = linked["result"]["packs"]
            .as_array()
            .expect("linked packs array");
        let decl_hex = packs
            .iter()
            .find(|p| p["name"] == pack)
            .and_then(|p| p["declaration_raw"].as_str())
            .unwrap_or_else(|| panic!("pack {pack} not linked"));
        let call_name = format!("install-{pack}");
        let mut reply = self.owner_rpc(
            "call",
            json!({
                "verb": "pack.install",
                "args_raw": decl_hex,
                "call": call_name,
            }),
        );
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < SETTLE_WAIT,
                    "timed out settling pack.install {pack}: {reply}"
                );
                let _ = self.owner_rpc("status", json!({}));
                self.approve_all_open_asks();
                thread::sleep(Duration::from_millis(70));
                reply = self.owner_rpc(
                    "call",
                    json!({
                        "verb": "pack.install",
                        "args_raw": decl_hex,
                        "call": call_name,
                    }),
                );
            }
        }
        assert_eq!(
            reply["result"]["answer"], "done",
            "pack.install {pack} failed: {reply}"
        );
    }

    pub fn install_objective_28_packs(&self) {
        for pack in [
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
        ] {
            self.install_pack(pack);
        }
    }

    pub fn configure_scripted_model(&self, place: Place) {
        let (provider, model, offer, season) = scripted_catalogue();
        self.owner_call_done(
            pack_model_routing::verbs::PROVIDER_PUT.as_str(),
            Some(place),
            json!(provider),
        );
        self.owner_call_done(
            pack_model_routing::verbs::MODEL_PUT.as_str(),
            Some(place),
            json!(model),
        );
        self.owner_call_done(
            pack_model_routing::verbs::OFFER_PUT.as_str(),
            Some(place),
            json!(offer),
        );
        self.owner_call_done(
            pack_model_routing::verbs::SEASON_PUT.as_str(),
            Some(place),
            json!(season),
        );
        self.owner_call_done(
            pack_model_routing::verbs::HERE_REPORT.as_str(),
            Some(place),
            Value::Null,
        );
    }

    /// Invites, accepts, grants (`roles::MEMBER` + `extra_powers` at `Reach::At(place)`), names on
    /// this machine, and enrols a real CLI key folder for an agent person.
    pub fn enrol_agent(&self, label: &str, place: Place, extra_powers: &[Name]) -> AgentSeat {
        let invited = self.owner_call_done(
            "people.invite",
            None,
            json!({
                "kind": "Agent",
                "label": label,
                "lasts": 86_400_000,
                "by_link": false,
                "asks_account": false,
            }),
        );
        let person: Id =
            serde_json::from_value(invited["output"]["person"].clone()).expect("person id");
        let invitation = invited["output"]["invitation"].clone();
        self.owner_call_done("people.accept", None, json!({"invitation": invitation}));

        let reach = serde_json::to_value(Reach::At(place)).expect("reach json");
        self.owner_call_done(
            "grant.give",
            None,
            json!({
                "holder": {"kind": "Person", "id": person},
                "role": "member",
                "powers": extra_powers,
                "reach": reach,
                "kind": "Ordinary",
                "line_maxima": {},
                "widens": null,
            }),
        );
        self.owner_call_done(
            "machine.name_agent",
            None,
            json!({
                "agent": person,
                "machine": self.machine_id,
                "moved_from": null,
            }),
        );

        let key_folder = self.machine.folder().join(format!("key-{label}"));
        let key_new = run_oneiron_cli(
            self.owner_sock,
            &[
                "key",
                "new",
                key_folder.to_str().expect("utf8 key folder"),
                "--person",
                &person.to_hex(),
            ],
            b"",
        );
        assert_eq!(key_new.status_code, Some(0), "key new failed: {key_new:?}");
        let enrol_raw = key_new
            .json
            .as_ref()
            .and_then(|v| v.get("args_raw"))
            .and_then(|v| v.as_str())
            .expect("key new args_raw")
            .to_owned();
        let enrol_call = format!("enrol-{label}-{}", person.to_hex());
        let mut reply = self.owner_rpc(
            "call",
            json!({
                "verb": "people.enrol_key",
                "args_raw": enrol_raw,
                "call": enrol_call,
            }),
        );
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < SETTLE_WAIT,
                    "enrol_key stayed held: {reply}"
                );
                let _ = self.owner_rpc("status", json!({}));
                self.approve_all_open_asks();
                thread::sleep(Duration::from_millis(70));
                reply = self.owner_rpc(
                    "call",
                    json!({
                        "verb": "people.enrol_key",
                        "args_raw": enrol_raw,
                        "call": enrol_call,
                    }),
                );
            }
        }
        assert_eq!(
            reply["result"]["answer"], "done",
            "people.enrol_key failed: {reply}"
        );
        AgentSeat { person, key_folder }
    }

    pub fn open_asks(&self) -> Vec<Value> {
        let out = self.owner_call_done("checkin.open_asks", None, Value::Null);
        out["output"]
            .as_array()
            .cloned()
            .expect("checkin.open_asks returns array")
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

    /// Advances simulated time cleanly without wall-clock sleeps.
    pub fn advance_time_ms(&self, ms: u64) {
        self.machine.later(ms);
    }

    /// Runs the real `oneiron --as <key_folder>` binary against the seats unix socket.
    pub fn cli_as_agent(&self, agent: &AgentSeat, args: &[&str], stdin_bytes: &[u8]) -> CliReply {
        let key = agent.key_folder.to_str().expect("utf8 key folder");
        let mut full = Vec::with_capacity(args.len() + 2);
        full.push("--as");
        full.push(key);
        full.extend_from_slice(args);
        run_oneiron_cli(self.seats_sock, &full, stdin_bytes)
    }

    /// Calls `dispatch.wake` via `oneiron --as <key_folder> call dispatch.wake --place <place> --args-raw <hex>`.
    pub fn cli_wake_raw(&self, agent: &AgentSeat, place: Place, args: &WakeArgs) -> CliReply {
        let place_json = serde_json::to_string(&place).expect("place json");
        let raw_hex = hex::encode(&postcard::to_allocvec(args).expect("WakeArgs encodes"));
        self.cli_as_agent(
            agent,
            &[
                "call",
                "dispatch.wake",
                "--place",
                &place_json,
                "--args-raw",
                &raw_hex,
            ],
            b"",
        )
    }

    /// Calls `dispatch.advance` via `oneiron --as <key_folder> call dispatch.advance --place <place> --args-stdin [--call <name>]`.
    pub fn cli_advance_stdin(
        &self,
        agent: &AgentSeat,
        place: Place,
        args: &Advance,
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

    /// Calls a verb as an agent via `oneiron --as <key_folder> call <verb> --place <place> --args-raw <hex>`.
    pub fn cli_call_raw<T: Serialize>(
        &self,
        agent: &AgentSeat,
        verb: &str,
        place: Place,
        args: &T,
    ) -> CliReply {
        let place_json = serde_json::to_string(&place).expect("place json");
        let raw_hex = hex::encode(&postcard::to_allocvec(args).expect("args encode"));
        self.cli_as_agent(
            agent,
            &["call", verb, "--place", &place_json, "--args-raw", &raw_hex],
            b"",
        )
    }

    /// Drives a held named `dispatch.advance` call to `done` by approving open asks and polling
    /// the real door until the Gate resumes and commits the waiting act.
    pub fn approve_and_finish_advance(
        &self,
        agent: &AgentSeat,
        place: Place,
        args: &Advance,
        call_name: &str,
    ) -> CliReply {
        let start = Instant::now();
        loop {
            self.approve_all_open_asks();
            let _ = self.owner_rpc("status", json!({}));
            let reply = self.cli_advance_stdin(agent, place, args, Some(call_name));
            if !reply.is_held() {
                return reply;
            }
            assert!(
                start.elapsed() < SETTLE_WAIT,
                "held dispatch.advance did not settle: {reply:?}"
            );
            thread::sleep(Duration::from_millis(70));
        }
    }

    pub fn create_and_assign_task(
        &self,
        place: Place,
        line: &str,
        objective: &str,
        assignee: Id,
    ) -> Id {
        let mut create = CreateArgs::line(line);
        create.role = TaskRole::Task;
        create.brief = Brief {
            objective: objective.to_owned(),
            intent: "Deliver through the real loop seat.".to_owned(),
            limits: vec!["Keep cursor rows content-free.".to_owned()],
            read_first: Vec::new(),
            done_means: vec!["Scripted model slot heard the brief once.".to_owned()],
            ask_when: Vec::new(),
        };
        let created_val = self.owner_call_done("tasks.create", Some(place), json!(create));
        let created: Created =
            serde_json::from_value(created_val["output"].clone()).expect("Created decodes");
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
    let mut child = Command::new(ONEIRON_BIN)
        .args(args)
        .env(door::DOOR_VAR, door_sock)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn oneiron cli");
    if !stdin_bytes.is_empty() {
        child
            .stdin
            .as_mut()
            .expect("piped stdin")
            .write_all(stdin_bytes)
            .expect("write stdin");
    }
    let out = child.wait_with_output().expect("wait oneiron cli");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let json = serde_json::from_slice::<Value>(&out.stdout).ok();
    CliReply {
        status_code: out.status.code(),
        stdout,
        stderr,
        json,
    }
}

/// Scans every row of `table` directly from the Gate's store snapshot.
pub fn scan_table(host: &Host, table: &Name) -> Vec<(Vec<u8>, Row)> {
    host.gate().store_snapshot().scan(table, &[])
}

/// Returns the number of rows standing in `table`.
pub fn count_table(host: &Host, table: &Name) -> usize {
    scan_table(host, table).len()
}

/// Finds the exact `tasks.fact` `RowKey` for `(task, attempt)` from the real store snapshot.
pub fn accepted_fact_key(host: &Host, task: Id, attempt: Id) -> RowKey {
    let prefix = [task.to_stored().as_slice(), b"/"].concat();
    let table = Name::new("tasks.fact");
    let matches: Vec<RowKey> = host
        .gate()
        .store_snapshot()
        .scan(&table, &prefix)
        .into_iter()
        .filter_map(|(key, row)| {
            let fact_row: FactRow = row.read_in_form().ok()?;
            match fact_row.fact {
                TaskFact::Accepted { attempt: a, .. } if fact_row.task == task && a == attempt => {
                    Some(RowKey::new(table.clone(), key))
                }
                _ => None,
            }
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "expected exactly one Accepted fact for attempt"
    );
    matches.into_iter().next().expect("accepted fact key")
}
