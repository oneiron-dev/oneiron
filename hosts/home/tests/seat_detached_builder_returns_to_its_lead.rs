//! End-to-end integration tests for `seat-detached-builder-returns-to-its-lead`:
//! connects J1 offer planning (`host_node::detached::prepare` + `oneiron --as FOLDER job authorize`),
//! H2 bound authorization and redemption (`gpu.order.authorize` / `gpu.order.place_bound`),
//! H8 bounded local CPU execution and home admission (`LocalScope` + `gpu.loop.place` / `gpu.loop.serve`),
//! and H7 verified output return, cost observation, and single `talk.turn.job_end` delivery.

use core_gate::core_body::part_a::scope as core_scope;
use core_gate::core_body::part_b::line::{LineArgs, LineSeen};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::meter::Stage as MeterStage;
use core_gate::types::Times;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value as SettingValue};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, ContentHash, CoreCalls, FarAnswer, FormWalker, HookOutcome,
    HookPoint, Pin, TestRun, WorkTry,
};
use host_home as _;
use host_job_unit::{Backend, Cause, End as UnitEnd, Error as UnitError, Observation, Plan};
use host_node::detached::{
    Completion, Dispatch, Error as DetachedError, Exclusion, Product, Selection,
};
use host_node::outside::local_scope::{self, LocalScope, UNIT, UnitSpec};
use host_node::program::Linked;
use host_node::{Host, Opening, door};
use pack_budget_presets::policy::{
    Change as PolicyChange, Class as PolicyClass, Kind as PolicyKind, Limit as PolicyLimit,
    LineKey, Scope as PolicyScope,
};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys as gpu_keys, verbs as gpu_verbs, words as gpu_words};
use pack_model_routing::forms::{
    CacheWindows, CallKind, Locality, LoginHandle, Model, OfferAble, OfferRoute, OfferRow,
    OffersShownOnRoutes, PaidBy, PassedOver, Provider, RowsChanged, Unable, route_name_of,
};
use pack_model_routing::{keys as model_keys, verbs as model_verbs};
use pack_model_wire::Wire;
use pack_notes::forms as note_forms;
use pack_talk::forms::{
    End as TalkEnd, PartArgs, PostArgs, ReadRoomArgs, ReadTurnArgs, RoomPage, TurnMark,
    TurnPlacing, TurnRead,
};
use pack_talk::verbs as talk_verbs;
use pack_tasks::forms as task_forms;
use proofs_host::{Machine, output_of};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const WORKER_ACCOUNT: &str = "worker-acct";

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("test.detached_builder"), &[label.as_bytes()])
}

fn make_protected_dir(path: &Path) {
    fs::create_dir_all(path).expect("create protected dir");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("chmod 0700");
}

fn decode_selection(rule: &str) -> Selection {
    let hex_str = rule
        .strip_prefix("plan-v1:")
        .expect("ticket rule must start with plan-v1:");
    assert!(
        hex_str
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "rule hex must be lowercase"
    );
    let bytes = hex::decode_vec(hex_str).expect("valid hex");
    let (choice, rest) = postcard::take_from_bytes::<Selection>(&bytes).expect("valid Selection");
    assert!(rest.is_empty(), "no trailing bytes in Selection");
    assert_eq!(
        postcard::to_allocvec(&choice).unwrap(),
        bytes,
        "canonical postcard bytes"
    );
    choice
}

/// Deterministic test backend standing in for systemd while exercising the real `LocalScope`,
/// `JobControl`, `Journal`, issuer metering, and `gpu.loop.place`/`gpu.loop.serve` loops.
#[derive(Default)]
struct ControlledBackend {
    plans: Mutex<BTreeMap<Id, Vec<Plan>>>,
    observations: Mutex<BTreeMap<Id, Observation>>,
}

impl ControlledBackend {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn exec_count(&self, key: Id) -> usize {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .map_or(0, Vec::len)
    }

    fn last_plan(&self, key: Id) -> Option<Plan> {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .and_then(|v| v.last())
            .cloned()
    }

    fn finish_exited(&self, key: Id, exit_code: i32, measured_ms: u64) -> UnitEnd {
        let plan = self
            .last_plan(key)
            .expect("unit must have executed before finishing");
        let empty = Moment(plan.start.0.saturating_add(measured_ms));
        let end = UnitEnd {
            key,
            unit: plan.unit.clone(),
            cause: Cause::Exited,
            exit: Some(exit_code),
            start: plan.start,
            empty,
            release: Id::of(
                Purpose::new("test.detached.unit.release"),
                &[key.as_bytes(), &empty.0.to_be_bytes()],
            ),
        };
        self.observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, Observation::Empty(end.clone()));
        end
    }
}

impl Backend for ControlledBackend {
    fn isolate(&self, _plan: &Plan) -> Result<(), UnitError> {
        Ok(())
    }

    fn arm(&self, _plan: &Plan, _journal: &Path) -> Result<(), UnitError> {
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), UnitError> {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(plan.request.key)
            .or_default()
            .push(plan.clone());
        self.observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(plan.request.key)
            .or_insert(Observation::Live);
        Ok(())
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, UnitError> {
        Ok(self
            .observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&plan.request.key)
            .cloned()
            .unwrap_or(Observation::Live))
    }

    fn stop(&self, _plan: &Plan) -> Result<(), UnitError> {
        Ok(())
    }
}

fn budget_forms(_: &mut host_node::forms::Forms) {}

fn linked_home_packs() -> Linked {
    let mut home = Linked::default()
        .pack(
            pack_talk::declaration(),
            pack_talk::body(),
            pack_talk::forms,
        )
        .pack(
            pack_notes::declaration(),
            pack_notes::body(),
            pack_notes::forms,
        )
        .pack(
            pack_tasks::declaration(),
            pack_tasks::body(),
            pack_tasks::forms,
        )
        .pack(
            pack_model_routing::declaration(),
            pack_model_routing::body(),
            pack_model_routing::forms,
        )
        .pack(
            pack_model_wire::declaration(Wire::Chat),
            pack_model_wire::body(Wire::Chat),
            pack_model_wire::forms,
        )
        .pack(
            pack_budget_presets::declaration(),
            pack_budget_presets::BudgetBody::new(),
            budget_forms,
        )
        .pack(
            pack_gpu_jobs::declaration(),
            pack_gpu_jobs::body(),
            pack_gpu_jobs::forms,
        )
        .pack(
            pack_linux_scope::declaration(),
            pack_linux_scope::body(),
            pack_linux_scope::forms,
        );
    home.forms.push(|forms| {
        pack_budget_presets::forms(forms);
        forms.form::<WorkTry>(pack_budget_presets::forms::names::TELL_ARGS);
    });
    home
}

struct Seat {
    person: Id,
    holder: Value,
    folder: PathBuf,
    key: door::OwnKey,
}

impl Seat {
    fn call_raw_cli(
        &self,
        door_sock: &Path,
        place: Place,
        verb: &str,
        args_bytes: &[u8],
        call_name: Option<&str>,
    ) -> Output {
        let mut cmd = Command::new(PROGRAM);
        cmd.env("ONEIRON_DOOR", door_sock)
            .arg("--as")
            .arg(&self.folder)
            .arg("call")
            .arg(verb)
            .arg("--place")
            .arg(serde_json::to_string(&place).unwrap())
            .arg("--args-raw")
            .arg(hex::encode(args_bytes));
        if let Some(name) = call_name {
            cmd.arg("--call").arg(name);
        }
        output_of(&mut cmd)
    }

    fn cli_done<T: DeserializeOwned>(
        &self,
        door_sock: &Path,
        place: Place,
        verb: &str,
        args: &impl Serialize,
        call_name: Option<&str>,
    ) -> T {
        let raw = postcard::to_allocvec(args).unwrap();
        self.cli_done_raw(door_sock, place, verb, &raw, call_name)
    }

    fn cli_done_raw<T: DeserializeOwned>(
        &self,
        door_sock: &Path,
        place: Place,
        verb: &str,
        args_bytes: &[u8],
        call_name: Option<&str>,
    ) -> T {
        let out = self.call_raw_cli(door_sock, place, verb, args_bytes, call_name);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "oneiron call {verb} failed ({:?}): stdout={stdout} stderr={stderr}",
            out.status.code()
        );
        let reply: Value = serde_json::from_str(&stdout).expect("JSON reply from oneiron");
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        let hex_out = reply["output_raw"].as_str().expect("output_raw hex");
        let bytes = hex::decode_vec(hex_out).expect("hex decode output_raw");
        let (val, rest) = postcard::take_from_bytes::<T>(&bytes)
            .unwrap_or_else(|e| panic!("decode {verb} output: {e}"));
        assert!(rest.is_empty(), "no trailing bytes for {verb}");
        val
    }

    fn cli_refused_raw(
        &self,
        door_sock: &Path,
        place: Place,
        verb: &str,
        args_bytes: &[u8],
        call_name: Option<&str>,
    ) -> String {
        let out = self.call_raw_cli(door_sock, place, verb, args_bytes, call_name);
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected refusal exit 1 for {verb}: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let reply: Value = serde_json::from_slice(&out.stdout).expect("refusal JSON");
        reply["data"]["word"]
            .as_str()
            .unwrap_or_else(|| panic!("expected data.word for {verb}, got {reply}"))
            .to_owned()
    }

    fn cli_refused(
        &self,
        door_sock: &Path,
        place: Place,
        verb: &str,
        args: &impl Serialize,
    ) -> String {
        let raw = postcard::to_allocvec(args).unwrap();
        self.cli_refused_raw(door_sock, place, verb, &raw, None)
    }

    fn job_authorize_cli(&self, door_sock: &Path, place: Place, stdin_bytes: &[u8]) -> Output {
        let mut child = Command::new(PROGRAM)
            .env("ONEIRON_DOOR", door_sock)
            .arg("--as")
            .arg(&self.folder)
            .arg("job")
            .arg("authorize")
            .arg("--place")
            .arg(serde_json::to_string(&place).unwrap())
            .arg("--args-stdin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn oneiron job authorize");
        {
            let mut stdin = child.stdin.take().expect("stdin piped");
            stdin.write_all(stdin_bytes).expect("write stdin");
        }
        child
            .wait_with_output()
            .expect("wait oneiron job authorize")
    }

    fn job_authorize_ok(&self, door_sock: &Path, place: Place, dispatch: &Dispatch) -> JobTicket {
        let body = serde_json::to_vec(dispatch).unwrap();
        let out = self.job_authorize_cli(door_sock, place, &body);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            out.status.code(),
            Some(0),
            "job authorize expected exit 0: stdout={stdout} stderr={stderr}"
        );
        assert!(stdout.ends_with('\n'), "stdout must end with LF");
        serde_json::from_str::<JobTicket>(stdout.trim_end_matches('\n'))
            .expect("stdout must be one JSON JobTicket")
    }

    fn job_authorize_err(
        &self,
        door_sock: &Path,
        place: Place,
        dispatch: &Dispatch,
    ) -> DetachedError {
        let body = serde_json::to_vec(dispatch).unwrap();
        let out = self.job_authorize_cli(door_sock, place, &body);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            out.status.code(),
            Some(1),
            "job authorize expected exit 1: stdout={stdout} stderr={stderr}"
        );
        assert!(stdout.ends_with('\n'), "stdout must end with LF");
        serde_json::from_str::<DetachedError>(stdout.trim_end_matches('\n'))
            .expect("stdout must be one JSON Error")
    }

    fn done<T: DeserializeOwned>(
        &self,
        seats_sock: &Path,
        place: Place,
        verb: &str,
        args: Value,
    ) -> T {
        let req = json!({"verb": verb, "place": place, "args": args});
        let (mut reply, _) = door::call_as(seats_sock, &self.key, &req.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        assert_eq!(
            reply["result"]["receipt"]["actor"], self.holder,
            "{verb}: {reply}"
        );
        serde_json::from_value(reply["result"]["output"].take()).expect("typed seat output")
    }
}

struct DoorClient<'a> {
    owner: &'a Path,
    seats: &'a Path,
    machine: &'a Machine,
}

impl<'a> DoorClient<'a> {
    fn ask(&self, method: &str, params: Value) -> Value {
        door::ask(self.owner, method, &params).unwrap()
    }

    fn owner_call(&self, verb: &str, place: Option<Place>, args: Value) -> Value {
        let mut params = json!({"verb": verb, "args": args});
        if let Some(p) = place {
            params["place"] = json!(p);
        }
        self.ask("call", params)
    }

    fn owner_done<T: DeserializeOwned>(&self, verb: &str, place: Option<Place>, args: Value) -> T {
        let mut reply = self.owner_call(verb, place, args.clone());
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < Duration::from_secs(15),
                    "timeout approving {verb}"
                );
                thread::sleep(Duration::from_millis(20));
                reply = self.owner_call(verb, place, args.clone());
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        serde_json::from_value(reply["result"]["output"].take()).expect("typed owner output")
    }

    fn owner_done_with_receipt(&self, verb: &str, place: Option<Place>, args: Value) -> Value {
        let mut reply = self.owner_call(verb, place, args.clone());
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < Duration::from_secs(15),
                    "timeout approving {verb}"
                );
                thread::sleep(Duration::from_millis(20));
                reply = self.owner_call(verb, place, args.clone());
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply
    }

    fn owner_done_raw<T: DeserializeOwned>(
        &self,
        verb: &str,
        place: Option<Place>,
        args: &impl Serialize,
    ) -> T {
        let raw = hex::encode(&postcard::to_allocvec(args).unwrap());
        let mut params = json!({"verb": verb, "args_raw": raw});
        if let Some(p) = place {
            params["place"] = json!(p);
        }
        let reply = self.ask("call", params);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        let hex_out = reply["result"]["output_raw"].as_str().expect("output_raw");
        let bytes = hex::decode_vec(hex_out).expect("hex");
        let (val, rest) = postcard::take_from_bytes::<T>(&bytes).expect("decode");
        assert!(rest.is_empty());
        val
    }

    fn approve_all_open_asks(&self) {
        let reply = self.owner_call("checkin.open_asks", None, Value::Null);
        assert_eq!(reply["result"]["answer"], "done", "open_asks: {reply}");
        for ask in reply["result"]["output"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let ans = self.owner_call(
                "checkin.answer",
                None,
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                }),
            );
            assert_eq!(ans["result"]["answer"], "done", "checkin.answer: {ans}");
        }
    }

    fn install_pack(&self, pack: &str) {
        let linked = self.ask("linked", json!({}));
        let decl_raw = linked["result"]["packs"]
            .as_array()
            .expect("linked packs")
            .iter()
            .find(|p| p["name"].as_str() == Some(pack))
            .and_then(|p| p["declaration_raw"].as_str())
            .unwrap_or_else(|| panic!("pack {pack} not linked"));
        let reply = self.ask(
            "call",
            json!({"verb": "pack.install", "args_raw": decl_raw}),
        );
        assert_eq!(
            reply["result"]["answer"], "done",
            "pack.install {pack}: {reply}"
        );
    }

    fn set_setting(&self, key: Name, place: SettingPlace, value: SettingValue) -> Id {
        let reply = self.owner_done_with_receipt(
            "setting.set",
            None,
            json!(SlotValue { key, place, value }),
        );
        let acts = reply["result"]["receipt"]["acts"]
            .as_array()
            .expect("setting.set receipt acts");
        assert_eq!(acts.len(), 1, "one signed setting.set act: {reply}");
        serde_json::from_value(acts[0].clone()).expect("act Id")
    }

    fn enrol_seat(&self, label: &str, base: &Path) -> Seat {
        let invited: Value = self.owner_done(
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
        let person_val = invited["person"].clone();
        let person: Id = serde_json::from_value(person_val.clone()).unwrap();
        let _: Value = self.owner_done(
            "people.accept",
            None,
            json!({"invitation": invited["invitation"]}),
        );
        let status = self.ask("status", json!({}));
        let _: Value = self.owner_done(
            "machine.name_agent",
            None,
            json!({
                "agent": person_val,
                "machine": status["result"]["machine"],
                "moved_from": null,
            }),
        );
        let key_dir = base.join(format!("key-{label}"));
        let key = door::OwnKey::make(&key_dir).unwrap();
        let enrol_args = key.enrol_args(
            serde_json::from_value(status["result"]["vault"].clone()).unwrap(),
            serde_json::from_value(person_val.clone()).unwrap(),
        );
        let call_name = format!("enrol-{label}");
        let mut reply = self.ask(
            "call",
            json!({"verb": "people.enrol_key", "args": enrol_args, "call": call_name}),
        );
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < Duration::from_secs(15),
                    "enrol {label}: {reply}"
                );
                self.machine.later(50);
                thread::sleep(Duration::from_millis(15));
                reply = self.ask(
                    "call",
                    json!({"verb": "people.enrol_key", "args": enrol_args, "call": call_name}),
                );
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "enrol {label}: {reply}");
        Seat {
            person,
            holder: json!({"kind": "Person", "id": person_val}),
            folder: key_dir,
            key,
        }
    }

    fn give_grant(
        &self,
        holder: Value,
        powers_list: &[Name],
        reach: Value,
        line_maxima: BTreeMap<Id, u64>,
    ) -> Id {
        let maxima: serde_json::Map<String, Value> = line_maxima
            .into_iter()
            .map(|(k, v)| (k.to_hex(), json!(v)))
            .collect();
        let args = json!({
            "holder": holder,
            "role": null,
            "powers": powers_list,
            "reach": reach,
            "kind": "Ordinary",
            "line_maxima": Value::Object(maxima),
            "widens": null,
        });
        let call_name = format!("give-{}", test_id(&args.to_string()).to_hex());
        let mut reply = self.ask(
            "call",
            json!({"verb": "grant.give", "args": args, "call": call_name}),
        );
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < Duration::from_secs(15),
                    "grant.give: {reply}"
                );
                self.machine.later(50);
                thread::sleep(Duration::from_millis(15));
                reply = self.ask(
                    "call",
                    json!({"verb": "grant.give", "args": args, "call": call_name}),
                );
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "grant.give: {reply}");
        let shown: Value = self.owner_done("grant.show", None, Value::Null);
        shown["grants"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|pair| pair[0]["holder"] == holder && pair[1] == "Standing")
            .map(|pair| serde_json::from_value(pair[0]["id"].clone()).unwrap())
            .expect("newly granted id present in grant.show")
    }

    fn wake_pause_note(&self, place: Place, state: &str) {
        let _: note_forms::Created = self.owner_done(
            pack_notes::verbs::CREATE.as_str(),
            Some(place),
            json!(note_forms::CreateArgs {
                kind: "observation".into(),
                title: state.into(),
                text: format!("wake control decision: {state}"),
                tags: vec!["wake-pause".into()],
                about: vec![],
                overrides: Default::default(),
                source: Source::UserStated,
                written_from: vec![],
                origin: None,
            }),
        );
    }

    fn post_limits(&self, place: Place, source: &str, revision: u64, limits: Vec<PolicyLimit>) {
        let change = PolicyChange {
            source: source.into(),
            place,
            revision,
            replaces: None,
            words: format!("Signed local scope policy revision {revision}"),
            spoken_at: Moment(self.machine.now()),
            limits,
        };
        let _: Value = self.owner_done(
            pack_budget_presets::verbs::LIMITS_CHANGE.as_str(),
            Some(place),
            json!(change),
        );
    }

    fn read_line(&self, line: LineId) -> LineSeen {
        self.owner_done("line.read", None, json!(LineArgs { line }))
    }

    fn step_loops(&self, rounds: usize, step_ms: u64) {
        for _ in 0..rounds {
            self.machine.later(step_ms);
            let _ = self.ask("status", json!({}));
            thread::sleep(Duration::from_millis(60));
        }
    }
}

struct MirrorFixture {
    mirror: PathBuf,
    state: PathBuf,
    scratch: PathBuf,
    entry_rel: String,
    entry_hash: ContentHash,
    input_rel: String,
    input_hash: ContentHash,
    input_file_hash: [u8; 32],
}

impl MirrorFixture {
    fn create(root: &Path) -> Self {
        let mirror = root.join("mirror");
        let state = root.join("local-state");
        let scratch = root.join("local-scratch");
        make_protected_dir(&mirror);
        make_protected_dir(&state);
        make_protected_dir(&scratch);
        fs::create_dir_all(mirror.join("bin")).unwrap();
        fs::create_dir_all(mirror.join("data")).unwrap();

        let entry_bytes = b"#!/bin/sh\nexit 0\n";
        let input_bytes = b"pinned detached input payload\n";
        fs::write(mirror.join("bin/worker"), entry_bytes).unwrap();
        fs::write(mirror.join("data/in.txt"), input_bytes).unwrap();

        Self {
            mirror,
            state,
            scratch,
            entry_rel: "bin/worker".into(),
            entry_hash: ContentHash::of(entry_bytes),
            input_rel: "data/in.txt".into(),
            input_hash: ContentHash::of(input_bytes),
            input_file_hash: file_hash(input_bytes),
        }
    }

    fn unit_spec(&self, grace_ms: u64) -> UnitSpec {
        UnitSpec {
            entry: self.entry_rel.clone(),
            pin: self.entry_hash,
            inputs: vec![(self.input_rel.clone(), self.input_hash)],
            tasks: 16,
            grace_ms,
        }
    }

    fn workload_pin(&self, deliverable: &str, grace_ms: u64) -> WorkloadPin {
        let spec = self.unit_spec(grace_ms);
        WorkloadPin {
            scope_form: UNIT,
            spec: postcard::to_allocvec(&spec).unwrap(),
            args: vec![
                self.entry_rel.clone(),
                self.input_rel.clone(),
                hex::encode(&self.input_file_hash),
            ],
            outputs: vec![
                deliverable.to_string(),
                "VERDICT".to_string(),
                "COMPLETE".to_string(),
            ],
            network: NETWORK_NONE,
            require: vec![],
            request: Request {
                threads: 2,
                memory_mib: 64,
                disk_mib: 128,
                devices: vec![],
                tools: vec![],
                whole_machine: false,
            },
            retry_safe: false,
            resumable: false,
        }
    }
}

struct HomeEnv {
    machine: Machine,
    fixture: MirrorFixture,
    backend: Arc<ControlledBackend>,
    place: Place,
    owner_sock: PathBuf,
    seats_sock: PathBuf,
    vault_id: Id,
    machine_id: Id,
    owner_person: Id,
    room: Id,
    line: LineId,
    lead: Seat,
    bystander: Seat,
    carrier: Seat,
    lead_grant: Id,
    acct_alpha: Id,
    acct_beta: Id,
    initial_rule_rev: Id,
}

impl HomeEnv {
    fn build_opening(&self, scope: Option<LocalScope>) -> Opening {
        let mut opening = self.machine.opening();
        let packs = linked_home_packs();
        opening.compiled = packs.compiled;
        opening.bodies = packs.bodies;
        opening.forms = packs.forms;
        if let Some(s) = scope {
            local_scope::install(&mut opening, s, self.backend.clone())
                .expect("local_scope::install succeeds");
        }
        opening
    }

    fn scope(&self) -> LocalScope {
        LocalScope {
            machine: self.machine_id,
            place: self.place,
            room: self.room,
            lead: self.lead.person,
            mirror: self.fixture.mirror.clone(),
            state: self.fixture.state.clone(),
            scratch: self.fixture.scratch.clone(),
            account: WORKER_ACCOUNT.into(),
            line: self.line.0,
            unit: Name::new("second"),
        }
    }

    fn authority_limit(&self, person: Option<Id>, cap: u64) -> PolicyLimit {
        PolicyLimit {
            scope: PolicyScope {
                line: LineKey {
                    provider: "linux-scope".into(),
                    payer: self.owner_person,
                    class: PolicyClass::ComputeSeconds,
                    unit: Name::new("second"),
                },
                place: self.place,
                account: None,
                person,
                tree: None,
                project: None,
                purpose: None,
            },
            aliases: vec![],
            owner: self.owner_person,
            kind: PolicyKind::Authority,
            from: Moment(0),
            until: Moment(1_000_000_000),
            zone: "UTC".into(),
            windows: vec![],
            cap,
            max_price: None,
            slots: None,
            permission: test_id("limit-permission"),
        }
    }

    fn open_bound(&self) -> Host {
        proofs_host::open(self.build_opening(Some(self.scope())))
    }

    fn setup() -> Self {
        let machine = Machine::new();
        machine.at(10_000);
        let fixture = MirrorFixture::create(machine.folder());
        let backend = ControlledBackend::new();
        let place = Place::whole_world(test_id("world-home"));
        let owner_sock = machine.folder().join("owner.door");
        let seats_sock = machine.folder().join("seats.door");

        let (machine_id, owner_person) = {
            let mut opening = machine.opening();
            let packs = linked_home_packs();
            opening.compiled = packs.compiled;
            opening.bodies = packs.bodies;
            opening.forms = packs.forms;
            let host = proofs_host::open(opening);
            let m = host.gate().machine();
            let p = host.gate().first_person().expect("first person").0;
            host.close();
            (m, p)
        };

        let mut opening = machine.opening();
        let packs = linked_home_packs();
        opening.compiled = packs.compiled;
        opening.bodies = packs.bodies;
        opening.forms = packs.forms;
        let mut host = proofs_host::open(opening);

        let acct_alpha = test_id("account-alpha");
        let acct_beta = test_id("account-beta");

        let (vault_id, room, line, lead, bystander, carrier, lead_grant, initial_rule_rev) =
            run_serving(&mut host, &owner_sock, &seats_sock, &machine, |door| {
                let status = door.ask("status", json!({}));
                let vault_hex = status["result"]["vault"].as_str().expect("vault id");
                let vault_id = Id::from_stored(&hex::decode_vec(vault_hex).unwrap()).unwrap();

                for pack in [
                    "talk",
                    "notes",
                    "tasks",
                    "model",
                    "wire_chat",
                    "budget",
                    "linux-scope",
                    "gpu",
                ] {
                    door.install_pack(pack);
                }

                // Allow reversible work without manual check-in prompts in automated loops.
                let _: Value = door.owner_done(
                    "checkin.write_mode_row",
                    None,
                    json!({
                        "Put": {
                            "id": test_id("mode-reversible-work"),
                            "about": {"Class": "checkin.class.reversible_work"},
                            "at": "Vault",
                            "whom": "Everyone",
                            "mode": "NeverAsk",
                            "author": {"PolicyHolder": owner_person},
                        }
                    }),
                );

                // Fast loop cadences for deterministic test execution.
                let fast_every = core_pack_api::decls::schedule::Trigger::Every {
                    period_ms: 50,
                    first: None,
                }
                .to_value();
                door.set_setting(
                    gpu_keys::LOOP_PLACE_EVERY,
                    SettingPlace::Vault,
                    fast_every.clone(),
                );
                door.set_setting(gpu_keys::LOOP_SERVE_EVERY, SettingPlace::Vault, fast_every);

                // Populate model catalogue via standard Gate verbs.
                let mk_provider =
                    |name: &str, host_name: &str, login: Option<LoginHandle>| Provider {
                        name: name.into(),
                        filler: Name::new("wire_chat"),
                        locality: Locality::ThirdParty,
                        host: Some(host_name.into()),
                        base_path: "/v1".into(),
                        login,
                        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".into())]),
                        requests_a_minute: 0,
                        cache: CacheWindows::default(),
                        prepaid: false,
                        sends_output_cap: false,
                        max_output_tokens: 0,
                    };
                for prov in [
                    mk_provider("prov-use", "use.invalid", None),
                    mk_provider("prov-noacct", "noacct.invalid", None),
                    mk_provider(
                        "prov-alpha",
                        "alpha.invalid",
                        Some(LoginHandle {
                            login: test_id("login-alpha"),
                            account: acct_alpha,
                        }),
                    ),
                    mk_provider(
                        "prov-beta",
                        "beta.invalid",
                        Some(LoginHandle {
                            login: test_id("login-beta"),
                            account: acct_beta,
                        }),
                    ),
                ] {
                    let changed: RowsChanged =
                        door.owner_done_raw(model_verbs::PROVIDER_PUT.as_str(), Some(place), &prov);
                    assert_eq!(changed.put, 1);
                }

                for (model_id, offer_name, provider_name, paid, outside_agent) in [
                    ("fam/use-1", "offer-use", "prov-use", PaidBy::Use, false),
                    (
                        "fam/outside-1",
                        "offer-outside",
                        "prov-alpha",
                        PaidBy::Plan,
                        true,
                    ),
                    (
                        "fam/noacct-1",
                        "offer-noacct",
                        "prov-noacct",
                        PaidBy::Plan,
                        false,
                    ),
                    (
                        "fam/alpha-1",
                        "offer-alpha",
                        "prov-alpha",
                        PaidBy::Plan,
                        false,
                    ),
                    ("fam/beta-2", "offer-beta", "prov-beta", PaidBy::Plan, false),
                ] {
                    let model = Model {
                        id: model_id.into(),
                        kinds: vec![CallKind::Generate],
                        takes_images: false,
                        takes_audio: false,
                        context_tokens: 32_768,
                        max_output_tokens: 4_096,
                        prices: Default::default(),
                        descriptions: [
                            model_id.into(),
                            String::new(),
                            String::new(),
                            String::new(),
                        ],
                        scores: vec![],
                        retires_at: None,
                        abilities: vec![],
                    };
                    let changed: RowsChanged =
                        door.owner_done_raw(model_verbs::MODEL_PUT.as_str(), Some(place), &model);
                    assert_eq!(changed.put, 1);

                    let offer = OfferRow {
                        name: offer_name.into(),
                        model: model_id.into(),
                        provider: provider_name.into(),
                        wire_model: offer_name.into(),
                        kinds: vec![CallKind::Generate],
                        paid,
                        outside_agent,
                    };
                    let changed: RowsChanged =
                        door.owner_done_raw(model_verbs::OFFER_PUT.as_str(), Some(place), &offer);
                    assert_eq!(changed.put, 1);
                }

                let list = |names: &[&str]| {
                    SettingValue::List(
                        names
                            .iter()
                            .map(|n| SettingValue::Text((*n).into()))
                            .collect(),
                    )
                };
                let initial_rule_rev = door.set_setting(
                    model_keys::ROLES,
                    SettingPlace::Vault,
                    SettingValue::Map(BTreeMap::from([
                        (
                            "build.hard".into(),
                            list(&[
                                "offer-use",
                                "offer-outside",
                                "offer-noacct",
                                "offer-alpha",
                                "offer-beta",
                            ]),
                        ),
                        (
                            "review.medium".into(),
                            list(&["offer-use", "offer-alpha", "offer-beta"]),
                        ),
                    ])),
                );

                let lead = door.enrol_seat("lead", machine.folder());
                let bystander = door.enrol_seat("bystander", machine.folder());
                let carrier = door.enrol_seat("carrier", machine.folder());

                let room: Id = door.owner_done("scope.make_room", Some(place), Value::Null);
                for who in [lead.person, carrier.person] {
                    let add = core_scope::RoomAdd {
                        room,
                        who,
                        history: core_scope::History::Full,
                        role: None,
                    };
                    let _: Value = door.owner_done("scope.add_to_room", Some(place), json!(add));
                }

                let wake_map = SettingValue::Map(BTreeMap::from([(
                    place.world.to_hex(),
                    SettingValue::Map(BTreeMap::from([
                        ("gap_s".into(), SettingValue::Int(1)),
                        ("per_hour".into(), SettingValue::Int(60)),
                        ("deadline_s".into(), SettingValue::Int(300)),
                    ])),
                )]));
                door.set_setting(Name::new("talk.wake.clock"), SettingPlace::Vault, wake_map);
                door.wake_pause_note(place, "resumed");

                let line: LineId = door.owner_done(
                    "line.open",
                    None,
                    json!(LineSpec {
                        payer: owner_person,
                        unit: Unit {
                            class: UnitClass::ComputeSeconds,
                            name: Name::new("second"),
                        },
                        place,
                        issuer: None,
                    }),
                );
                door.set_setting(
                    Name::new("line.cap"),
                    SettingPlace::Item(line.0),
                    SettingValue::Int(200),
                );

                // Grants per public contract §5:
                // 1. Pack `gpu`
                door.give_grant(
                    json!(pack_holder(&pack_gpu_jobs::PACK)),
                    &[
                        pack_tasks::verbs::GET,
                        pack_tasks::verbs::BRIEF,
                        powers::READ,
                        model_verbs::OFFERS,
                    ],
                    json!({"At": place}),
                    BTreeMap::new(),
                );
                // 2. Local issuer machine (`Holder::machine(machine_id)`)
                door.give_grant(
                    json!(Holder::machine(machine_id)),
                    &[gpu_verbs::RESULT_OBSERVE, gpu_verbs::RESULT_FINISH],
                    json!({"At": place}),
                    BTreeMap::new(),
                );
                // 3. Lead seat (scoped ordinary Grant with ComputeSeconds line maximum)
                let lead_powers = [
                    powers::READ,
                    model_verbs::OFFERS,
                    pack_tasks::verbs::GET,
                    pack_tasks::verbs::BRIEF,
                    pack_tasks::verbs::DISPATCH,
                    pack_notes::verbs::CREATE,
                    gpu_verbs::WORKLOAD_PIN,
                    gpu_verbs::ORDER_AUTHORIZE,
                    gpu_verbs::ORDER_READ,
                    gpu_verbs::ORDER_BY_KEY,
                    gpu_verbs::ORDER_BOUND,
                    gpu_verbs::ORDER_FOR_TICKET,
                    gpu_verbs::ORDER_CANCEL,
                    gpu_verbs::OUTPUT_READ,
                    gpu_verbs::RESULT_READ,
                    talk_verbs::TURN_POST,
                    talk_verbs::READ_ROOM,
                    talk_verbs::READ_TURN,
                ];
                let lead_maxima = BTreeMap::from([(line.0, 200)]);
                let lead_grant = door.give_grant(
                    lead.holder.clone(),
                    &lead_powers,
                    json!({"At": place}),
                    lead_maxima,
                );
                // 4. Bystander seat (read powers, NOT lead of this job)
                door.give_grant(
                    bystander.holder.clone(),
                    &[
                        powers::READ,
                        gpu_verbs::ORDER_READ,
                        gpu_verbs::RESULT_READ,
                        gpu_verbs::OUTPUT_READ,
                    ],
                    json!({"At": place}),
                    BTreeMap::new(),
                );
                // 5. Narrow carrier seat (NO authorize, NO place, NO pin, NO line maximum)
                let carrier_powers = [
                    powers::READ,
                    pack_tasks::verbs::GET,
                    pack_tasks::verbs::BRIEF,
                    gpu_verbs::ORDER_BY_KEY,
                    gpu_verbs::ORDER_PLACE_BOUND,
                    gpu_verbs::RESULT_DELIVERY,
                    gpu_verbs::RESULT_RECONCILE,
                    talk_verbs::TURN_JOB_END,
                    talk_verbs::WAKE_READ,
                    talk_verbs::WAKE_TAKE,
                    talk_verbs::READ_PLACE_ASKS,
                    talk_verbs::TURN_CARRY_ANSWER,
                ];
                door.give_grant(
                    carrier.holder.clone(),
                    &carrier_powers,
                    json!({"At": place}),
                    BTreeMap::new(),
                );

                // Enable local-scope execution on this machine.
                door.set_setting(
                    gpu_keys::SCOPE_FILLED_BY,
                    SettingPlace::Machine(machine_id),
                    SettingValue::Text("linux-scope".into()),
                );
                door.set_setting(
                    gpu_keys::MACHINE_EXECUTION,
                    SettingPlace::Machine(machine_id),
                    SettingValue::Name(Name::new("on")),
                );

                (
                    vault_id,
                    room,
                    line,
                    lead,
                    bystander,
                    carrier,
                    lead_grant,
                    initial_rule_rev,
                )
            });
        host.close();

        Self {
            machine,
            fixture,
            backend,
            place,
            owner_sock,
            seats_sock,
            vault_id,
            machine_id,
            owner_person,
            room,
            line,
            lead,
            bystander,
            carrier,
            lead_grant,
            acct_alpha,
            acct_beta,
            initial_rule_rev,
        }
    }

    fn install_default_limits(&self, door: &DoorClient<'_>) {
        door.post_limits(
            self.place,
            "home-policy",
            1,
            vec![
                self.authority_limit(None, 120),
                self.authority_limit(Some(self.lead.person), 120),
            ],
        );
    }

    /// Creates a task, dispatches it, writes the lead request note `ticket:<hex>`, pins the CPU
    /// `WorkloadPin`, and returns a ready `Dispatch` + `task_id`.
    #[allow(clippy::too_many_arguments)]
    fn build_dispatch(
        &self,
        door: &DoorClient<'_>,
        tag: &str,
        role: &str,
        difficulty: Difficulty,
        effort: Option<&str>,
        offer: Option<&str>,
        product: Product,
        cutoff_ms: u64,
        grace_ms: u64,
    ) -> (Dispatch, Id) {
        let title = format!("Detached task {tag}");
        let mut create = task_forms::CreateArgs::line(&title);
        create.brief.objective = format!("Complete detached step {tag}");
        let created_task: task_forms::Created = door.owner_done(
            pack_tasks::verbs::CREATE.as_str(),
            Some(self.place),
            json!(create),
        );

        let _: Value = self.lead.done(
            door.seats,
            self.place,
            pack_tasks::verbs::DISPATCH.as_str(),
            json!(task_forms::DispatchArgs {
                gives: vec![task_forms::AssignArgs {
                    task: created_task.task,
                    to: self.carrier.person,
                }],
            }),
        );

        let query = DispatchQuery {
            task: created_task.task,
            dispatch_view: true,
        };
        let get_out = self.lead.call_raw_cli(
            door.seats,
            self.place,
            pack_tasks::verbs::GET.as_str(),
            &postcard::to_allocvec(&query).unwrap(),
            None,
        );
        assert!(get_out.status.success());
        let get_json: Value = serde_json::from_slice(&get_out.stdout).unwrap();
        let get_bytes = hex::decode_vec(get_json["output_raw"].as_str().unwrap()).unwrap();
        let (body, len_bytes) = get_bytes.split_last_chunk::<4>().unwrap();
        let start = body.len() - u32::from_le_bytes(*len_bytes) as usize;
        let assignment: DispatchSeen = postcard::from_bytes::<Option<DispatchSeen>>(&body[start..])
            .unwrap()
            .expect("dispatch projection present");

        let ticket_id = test_id(&format!("ticket-{tag}"));
        let note_text = format!("ticket:{}", ticket_id.to_hex());
        let note_created: note_forms::Created = self.lead.done(
            door.seats,
            self.place,
            pack_notes::verbs::CREATE.as_str(),
            json!(note_forms::CreateArgs {
                kind: "observation".into(),
                title: format!("request job: {note_text}"),
                text: note_text,
                tags: vec!["request".into(), "request-job".into()],
                about: vec![],
                overrides: Default::default(),
                source: Source::Generated,
                written_from: vec![],
                origin: None,
            }),
        );

        let deliverable = match product {
            Product::Result => "RESULT",
            Product::Review => "REVIEW",
            Product::Ideas => "IDEAS",
        };
        let pin = self.fixture.workload_pin(deliverable, grace_ms);
        let workload: WorkloadRef = self.lead.done(
            door.seats,
            self.place,
            gpu_verbs::WORKLOAD_PIN.as_str(),
            json!(pin),
        );

        let now = self.machine.now();
        let place_args = PlaceArgs {
            workload: workload.workload,
            request: None,
            cutoff_ms: Some(cutoff_ms),
            limits: Limits {
                machines: vec![self.machine_id],
                ..Limits::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Until(Moment(now.saturating_add(cutoff_ms).saturating_add(60_000))),
            retry_on: vec![],
            rent_from: None,
            after: None,
            output_to: Some(note_created.note),
        };

        let dispatch = Dispatch {
            ticket: ticket_id,
            target: ReturnPath {
                place: self.place,
                lead: self.lead.person,
                carrier: self.carrier.person,
                room: self.room,
                request: note_created.note,
                task: assignment.task,
                dispatch: assignment.given,
                attempt: assignment.attempt,
                grant: self.lead_grant,
            },
            assignment,
            role: role.into(),
            need: "source".into(),
            prompt: format!("execute detached step {tag}"),
            difficulty,
            effort: effort.map(str::to_string),
            offer: offer.map(str::to_string),
            product,
            entry: self.fixture.entry_rel.clone(),
            inputs: vec![(self.fixture.input_rel.clone(), self.fixture.input_file_hash)],
            order: place_args,
            deadline: Moment(now.saturating_add(cutoff_ms).saturating_add(120_000)),
            unit: "second".into(),
        };

        (dispatch, created_task.task)
    }

    fn write_worker_outputs(
        &self,
        attempt_key: Id,
        ticket_id: Id,
        product: Product,
        product_text: &str,
        verdict_text: &str,
        reported_model: &str,
    ) {
        let deliverable = match product {
            Product::Result => "RESULT",
            Product::Review => "REVIEW",
            Product::Ideas => "IDEAS",
        };
        let scratch = self.fixture.scratch.join(attempt_key.to_hex());
        fs::write(scratch.join(deliverable), product_text.as_bytes()).unwrap();
        fs::write(scratch.join("VERDICT"), verdict_text.as_bytes()).unwrap();
        let comp = Completion {
            ticket: ticket_id,
            product,
            digest: file_hash(product_text.as_bytes()),
            reported_model: reported_model.to_string(),
        };
        fs::write(scratch.join("COMPLETE"), serde_json::to_vec(&comp).unwrap()).unwrap();
    }

    fn wait_for_running(&self, door: &DoorClient<'_>, order: Id, attempt_key: Id) -> OrderSeen {
        for _ in 0..30 {
            door.step_loops(1, 100);
            if self.backend.exec_count(attempt_key) >= 1 {
                let seen: OrderSeen = self.lead.cli_done(
                    door.seats,
                    self.place,
                    gpu_verbs::ORDER_READ.as_str(),
                    &OrderRef { order },
                    None,
                );
                if seen
                    .attempts
                    .iter()
                    .any(|(_, a)| a.phase == AttemptPhase::Running)
                {
                    return seen;
                }
            }
        }
        let seen: OrderSeen = self.lead.cli_done(
            door.seats,
            self.place,
            gpu_verbs::ORDER_READ.as_str(),
            &OrderRef { order },
            None,
        );
        let asks = door.owner_call("checkin.open_asks", None, Value::Null);
        panic!(
            "timed out waiting for attempt {attempt_key:?} to reach Running; exec_count={} asks={asks} seen={seen:?}",
            self.backend.exec_count(attempt_key)
        );
    }

    fn wait_for_result(&self, door: &DoorClient<'_>, order: Id) -> ResultSeen {
        for _ in 0..40 {
            door.step_loops(1, 100);
            let seen: ResultSeen = self.lead.cli_done(
                door.seats,
                self.place,
                gpu_verbs::RESULT_READ.as_str(),
                &OrderRef { order },
                None,
            );
            if seen.result.is_some() && seen.report.is_some() {
                return seen;
            }
        }
        let order_seen: OrderSeen = self.lead.cli_done(
            door.seats,
            self.place,
            gpu_verbs::ORDER_READ.as_str(),
            &OrderRef { order },
            None,
        );
        let res_seen: ResultSeen = self.lead.cli_done(
            door.seats,
            self.place,
            gpu_verbs::RESULT_READ.as_str(),
            &OrderRef { order },
            None,
        );
        panic!(
            "timed out waiting for published ResultRecord on order {order:?}; order_seen={order_seen:?}; res_seen={res_seen:?}"
        );
    }

    fn deliver_and_reconcile(&self, door: &DoorClient<'_>, order: Id) -> (Report, Delivery) {
        let report_opt: Option<Report> = self.carrier.cli_done(
            door.seats,
            self.place,
            gpu_verbs::RESULT_DELIVERY.as_str(),
            &OrderRef { order },
            None,
        );
        let report = report_opt.expect("published delivery report");
        let expected_call = format!("job-end/{}/{}", self.vault_id.to_hex(), order.to_hex());
        assert_eq!(report.call, expected_call);
        assert_eq!(report.status, Delivery::Due);

        let out = self.carrier.call_raw_cli(
            door.seats,
            self.place,
            talk_verbs::TURN_JOB_END.as_str(),
            &report.args,
            Some(&report.call),
        );
        assert!(
            out.status.success(),
            "talk.turn.job_end failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );

        let delivered: Delivery = self.carrier.cli_done(
            door.seats,
            self.place,
            gpu_verbs::RESULT_RECONCILE.as_str(),
            &OrderRef { order },
            None,
        );
        assert!(
            matches!(delivered, Delivery::Applied { .. }),
            "expected Delivery::Applied, got {delivered:?}"
        );
        (report, delivered)
    }
}

fn run_serving<F, R>(
    host: &mut Host,
    owner_sock: &Path,
    seats_sock: &Path,
    machine: &Machine,
    f: F,
) -> R
where
    F: FnOnce(&DoorClient<'_>) -> R,
{
    let _ = fs::remove_file(owner_sock);
    let _ = fs::remove_file(seats_sock);
    thread::scope(|s| {
        let server = s.spawn(|| {
            host.serve_with_seats(owner_sock, Some(seats_sock))
                .expect("serve_with_seats succeeds");
        });
        let start = Instant::now();
        while UnixStream::connect(owner_sock).is_err() || UnixStream::connect(seats_sock).is_err() {
            assert!(
                !server.is_finished(),
                "host server exited before binding sockets"
            );
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "timeout binding sockets"
            );
            thread::sleep(Duration::from_millis(10));
        }
        let client = DoorClient {
            owner: owner_sock,
            seats: seats_sock,
            machine,
        };
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&client)));
        let stop_res = door::ask(owner_sock, "stop", &json!({}));
        if let Ok(reply) = stop_res {
            assert_eq!(reply["result"]["stopping"], true, "stop reply: {reply}");
        }
        server.join().expect("server thread joined cleanly");
        match out {
            Ok(v) => v,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    })
}

fn now_times(machine: &Machine) -> Times {
    let m = Moment(machine.now());
    Times {
        recording: m,
        authority: m,
    }
}

#[test]
fn selection_record_names_offer_route_effort_account_maximum() {
    let env = HomeEnv::setup();
    let mut host = env.open_bound();

    run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            let (dispatch, _task) = env.build_dispatch(
                door,
                "selection-record",
                "build",
                Difficulty::Hard,
                Some("high"),
                None,
                Product::Result,
                8_000,
                1_000,
            );

            // 1. Authorized ticket via production `oneiron --as <lead> job authorize`
            let ticket = env.lead.job_authorize_ok(door.seats, env.place, &dispatch);
            assert_eq!(ticket.ticket, dispatch.ticket);
            assert_eq!(ticket.deliverable, "RESULT");
            assert_eq!(ticket.verdict_file, "VERDICT");
            assert_eq!(ticket.budget, 8);
            assert_eq!(ticket.model, "fam/alpha-1");
            assert_eq!(ticket.recipient, env.lead.person);

            let choice = decode_selection(&ticket.rule);
            assert_eq!(choice.role, "build");
            assert_eq!(choice.person, env.lead.person);
            assert_eq!(choice.rule_revision, env.initial_rule_rev);
            assert_eq!(choice.revision.to_hex(), ticket.revision);
            assert_eq!(choice.selected.offer, "offer-alpha");
            assert_eq!(choice.selected.model, "fam/alpha-1");
            assert_eq!(choice.selected.provider, "prov-alpha");
            assert_eq!(choice.selected.paid, PaidBy::Plan);
            assert_eq!(choice.route.offer, "offer-alpha");
            assert_eq!(choice.route.route_name, "model.route.offer-alpha");
            assert_eq!(choice.route.host.as_deref(), Some("alpha.invalid"));
            assert_eq!(choice.auto, "offer-alpha");
            assert_eq!(choice.requested, None);
            assert_eq!(choice.effort.as_deref(), Some("high"));
            assert_eq!(choice.account, env.acct_alpha.to_hex());
            assert_eq!(choice.maximum_ms, 8_000);
            assert_eq!(
                choice.skips,
                vec![
                    (
                        "offer-use".into(),
                        Exclusion::Catalogue(PassedOver {
                            offer: "offer-use".into(),
                            why: Unable::PaidNotCarried,
                        })
                    ),
                    (
                        "offer-outside".into(),
                        Exclusion::Catalogue(PassedOver {
                            offer: "offer-outside".into(),
                            why: Unable::OutsideAgent,
                        })
                    ),
                    ("offer-noacct".into(), Exclusion::Account),
                ]
            );

            // 2. Identical retry reconciles under `job-authorize/<ticket hex>` and returns the same ticket.
            env.machine.later(500);
            let retried = env.lead.job_authorize_ok(door.seats, env.place, &dispatch);
            assert_eq!(retried, ticket);

            // 3. Differing content on same ticket returns Conflict (exit 1).
            let mut altered_choice = dispatch.clone();
            altered_choice.offer = Some("offer-alpha".into());
            assert_eq!(
                env.lead
                    .job_authorize_err(door.seats, env.place, &altered_choice),
                DetachedError::Conflict
            );

            // 4. Domain refusals: invalid effort, wrong place, ineligible offers.
            let (mut bad_effort, _) = env.build_dispatch(
                door,
                "bad-effort",
                "build",
                Difficulty::Hard,
                Some("high"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            bad_effort.effort = Some("bogus".into());
            assert_eq!(
                env.lead
                    .job_authorize_err(door.seats, env.place, &bad_effort),
                DetachedError::Invalid
            );

            let (wrong_place_d, _) = env.build_dispatch(
                door,
                "wrong-place",
                "build",
                Difficulty::Hard,
                None,
                None,
                Product::Result,
                8_000,
                1_000,
            );
            let other_place = Place::whole_world(test_id("other-world"));
            assert_eq!(
                env.lead
                    .job_authorize_err(door.seats, other_place, &wrong_place_d),
                DetachedError::Denied
            );

            let (ineligible_d, _) = env.build_dispatch(
                door,
                "ineligible-noacct",
                "build",
                Difficulty::Hard,
                None,
                Some("offer-noacct"),
                Product::Result,
                8_000,
                1_000,
            );
            assert_eq!(
                env.lead
                    .job_authorize_err(door.seats, env.place, &ineligible_d),
                DetachedError::Ineligible
            );

            // 5. Malformed stdin / extra trailing JSON / missing ONEIRON_DOOR -> exit 2, empty stdout.
            let bad_json = env
                .lead
                .job_authorize_cli(door.seats, env.place, b"{\"ticket\":");
            assert_eq!(bad_json.status.code(), Some(2));
            assert!(bad_json.stdout.is_empty());
            assert!(!bad_json.stderr.is_empty());

            let mut extra = serde_json::to_vec(&dispatch).unwrap();
            extra.extend_from_slice(b" {}");
            let extra_out = env.lead.job_authorize_cli(door.seats, env.place, &extra);
            assert_eq!(extra_out.status.code(), Some(2));
            assert!(extra_out.stdout.is_empty());

            let missing_door = output_of(
                Command::new(PROGRAM)
                    .env_remove("ONEIRON_DOOR")
                    .arg("--as")
                    .arg(&env.lead.folder)
                    .args(["job", "authorize", "--place"])
                    .arg(serde_json::to_string(&env.place).unwrap())
                    .arg("--args-stdin")
                    .stdin(Stdio::null()),
            );
            assert_eq!(missing_door.status.code(), Some(2));
            assert!(missing_door.stdout.is_empty());

            // 6. Direct submission of forged/altered `plan-v1:` ticket to `gpu.order.authorize` is refused.
            let (forged_d, _) = env.build_dispatch(
                door,
                "forged-plan",
                "build",
                Difficulty::Hard,
                Some("high"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            let mut forged_choice = choice.clone();
            forged_choice.account = "forged-account".into();
            let forged_ticket = JobTicket {
                ticket: forged_d.ticket,
                target: forged_d.target.clone(),
                assignment: forged_d.assignment.clone(),
                order: forged_d.order.clone(),
                rule: format!(
                    "plan-v1:{}",
                    hex::encode(&postcard::to_allocvec(&forged_choice).unwrap())
                ),
                ..ticket.clone()
            };
            assert_eq!(
                env.lead.cli_refused(
                    door.seats,
                    env.place,
                    gpu_verbs::ORDER_AUTHORIZE.as_str(),
                    &forged_ticket,
                ),
                gpu_words::INVALID_BINDING.as_str()
            );
        },
    );
    host.close();
}

#[test]
fn later_house_order_change_keeps_dispatched_choice() {
    let env = HomeEnv::setup();
    let mut host = env.open_bound();

    run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            let (d1, _) = env.build_dispatch(
                door,
                "order-1",
                "build",
                Difficulty::Hard,
                Some("medium"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            let t1 = env.lead.job_authorize_ok(door.seats, env.place, &d1);
            let choice1 = decode_selection(&t1.rule);
            assert_eq!(choice1.selected.offer, "offer-alpha");
            assert_eq!(choice1.rule_revision, env.initial_rule_rev);

            // Reorder house ladder: offer-beta is now ahead of offer-alpha.
            let list = |names: &[&str]| {
                SettingValue::List(
                    names
                        .iter()
                        .map(|n| SettingValue::Text((*n).into()))
                        .collect(),
                )
            };
            let new_rule_rev = door.set_setting(
                model_keys::ROLES,
                SettingPlace::Vault,
                SettingValue::Map(BTreeMap::from([(
                    "build.hard".into(),
                    list(&[
                        "offer-use",
                        "offer-outside",
                        "offer-noacct",
                        "offer-beta",
                        "offer-alpha",
                    ]),
                )])),
            );
            assert_ne!(new_rule_rev, env.initial_rule_rev);

            // Fresh ticket takes the new house choice (offer-beta, new_rule_rev).
            let (d2, _) = env.build_dispatch(
                door,
                "order-2",
                "build",
                Difficulty::Hard,
                Some("medium"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            let t2 = env.lead.job_authorize_ok(door.seats, env.place, &d2);
            let choice2 = decode_selection(&t2.rule);
            assert_eq!(choice2.selected.offer, "offer-beta");
            assert_eq!(choice2.selected.model, "fam/beta-2");
            assert_eq!(choice2.account, env.acct_beta.to_hex());
            assert_eq!(choice2.rule_revision, new_rule_rev);

            // Retrying d1 still returns t1 with offer-alpha (not replanned to offer-beta).
            let t1_retry = env.lead.job_authorize_ok(door.seats, env.place, &d1);
            assert_eq!(t1_retry, t1);

            // Narrow carrier redeems t1 after house reorder; t1 keeps its frozen choice.
            let redeemed: OrderOutcome = env.carrier.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_PLACE_BOUND.as_str(),
                &Redemption {
                    ticket: t1.ticket,
                    request: t1.target.request,
                    expected: Some(t1.clone()),
                },
                None,
            );
            let bound: BoundOrder = env.lead.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_BOUND.as_str(),
                &OrderRef {
                    order: redeemed.order,
                },
                None,
            );
            let bound_choice = decode_selection(&bound.ticket.rule);
            assert_eq!(bound_choice.selected.offer, "offer-alpha");
            assert_eq!(bound_choice.rule_revision, env.initial_rule_rev);
            assert_eq!(bound.ticket, t1);

            // Removing offer-beta from model.roles before redeeming t2 refuses without substituting.
            let _ = door.set_setting(
                model_keys::ROLES,
                SettingPlace::Vault,
                SettingValue::Map(BTreeMap::from([(
                    "build.hard".into(),
                    list(&["offer-alpha"]),
                )])),
            );
            assert_eq!(
                env.carrier.cli_refused(
                    door.seats,
                    env.place,
                    gpu_verbs::ORDER_PLACE_BOUND.as_str(),
                    &Redemption {
                        ticket: t2.ticket,
                        request: t2.target.request,
                        expected: None,
                    },
                ),
                gpu_words::INVALID_BINDING.as_str()
            );
        },
    );
    host.close();
}

#[test]
fn builder_runs_boxed_after_parent_turn_ends() {
    let env = HomeEnv::setup();
    let mut host = env.open_bound();

    run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            env.install_default_limits(door);

            let (dispatch, _) = env.build_dispatch(
                door,
                "boxed-cpu",
                "build",
                Difficulty::Hard,
                Some("xhigh"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            let ticket = env.lead.job_authorize_ok(door.seats, env.place, &dispatch);

            // End the parent turn explicitly before redemption and execution.
            let _: Value = env.lead.done(
                door.seats,
                env.place,
                talk_verbs::TURN_POST.as_str(),
                json!(PostArgs {
                    placing: TurnPlacing {
                        room: env.room,
                        thread: None,
                        head: None,
                        answers: None,
                        addressed: vec![],
                        once_for: None,
                        continues: None,
                        regenerates: None,
                        started_session: None,
                    },
                    parts: vec![PartArgs {
                        text: "Dispatched detached builder; ending parent turn.".into(),
                        quote: None,
                    }],
                    end: TalkEnd::Complete,
                    level: None,
                }),
            );

            // Narrow carrier lacks authorize/place power.
            assert_eq!(
                env.carrier.cli_refused(
                    door.seats,
                    env.place,
                    gpu_verbs::ORDER_AUTHORIZE.as_str(),
                    &ticket,
                ),
                "grant.missing_power"
            );
            assert_eq!(
                env.carrier.cli_refused(
                    door.seats,
                    env.place,
                    gpu_verbs::ORDER_PLACE.as_str(),
                    &ticket.order,
                ),
                "grant.missing_power"
            );

            // Mismatched `expected` ticket on redemption is refused.
            let mut wrong_ticket = ticket.clone();
            wrong_ticket.prompt = "altered".into();
            assert_eq!(
                env.carrier.cli_refused(
                    door.seats,
                    env.place,
                    gpu_verbs::ORDER_PLACE_BOUND.as_str(),
                    &Redemption {
                        ticket: ticket.ticket,
                        request: ticket.target.request,
                        expected: Some(wrong_ticket),
                    },
                ),
                gpu_words::INVALID_BINDING.as_str()
            );

            // Carrier redeems bound ticket after parent turn ends.
            let redeemed: OrderOutcome = env.carrier.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_PLACE_BOUND.as_str(),
                &Redemption {
                    ticket: ticket.ticket,
                    request: ticket.target.request,
                    expected: Some(ticket.clone()),
                },
                None,
            );
            let order = redeemed.order;
            let attempt_key = Id::of(
                pack_gpu_jobs::purposes::ATTEMPT_KEY,
                &[order.as_bytes(), &1u16.to_be_bytes()],
            );

            // Loops place and launch one boxed CPU unit.
            let seen = env.wait_for_running(door, order, attempt_key);
            assert_eq!(env.backend.exec_count(attempt_key), 1);
            assert!(seen.row.request.devices.is_empty());
            assert!(seen.row.request.tools.is_empty());

            let plan = env
                .backend
                .last_plan(attempt_key)
                .expect("executed unit plan");
            assert_eq!(plan.request.bounds.device, None, "CPU-only, no GPU claim");
            assert_eq!(plan.request.entry, PathBuf::from("bin/worker"));
            assert_eq!(plan.request.pin, env.fixture.entry_hash);
            assert_eq!(
                plan.request.scratch,
                env.fixture.scratch.join(attempt_key.to_hex())
            );
            assert!(plan.file_wall, "worker-only file wall");
            assert!(!plan.network, "no network / no new raw model route");
            assert_eq!(plan.request.account, WORKER_ACCOUNT);
            assert_eq!(plan.request.bounds.memory_bytes, 64 * 1_048_576);
            assert_eq!(plan.request.bounds.disk_bytes, 128 * 1_048_576);
            assert_eq!(plan.request.bounds.tasks, 16);
            assert!(
                plan.request.bounds.maximum_ms > 0 && plan.request.bounds.maximum_ms <= 8_000,
                "maximum_ms bounded by cutoff_ms: {}",
                plan.request.bounds.maximum_ms
            );
            assert_eq!(plan.request.bounds.grace_ms, 1_000);
            assert_eq!(
                plan.request.outputs,
                vec![
                    PathBuf::from("RESULT"),
                    PathBuf::from("VERDICT"),
                    PathBuf::from("COMPLETE"),
                ]
            );

            // Writing COMPLETE while the unit is still live is NOT evidence of exit or tree empty.
            env.write_worker_outputs(
                attempt_key,
                ticket.ticket,
                Product::Result,
                "result payload\n",
                "built cleanly",
                "fam/alpha-1@rev-live",
            );
            door.step_loops(3, 100);
            let still_live: OrderSeen = env.lead.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_READ.as_str(),
                &OrderRef { order },
                None,
            );
            assert_eq!(still_live.attempts[0].1.phase, AttemptPhase::Running);

            // Corrupt COMPLETE digest before exit 0 -> host scan fails as `gpu.output_mismatch`.
            let scratch = env.fixture.scratch.join(attempt_key.to_hex());
            let bad_comp = Completion {
                ticket: ticket.ticket,
                product: Product::Result,
                digest: [0xAB; 32],
                reported_model: "fam/alpha-1@rev-live".into(),
            };
            fs::write(
                scratch.join("COMPLETE"),
                serde_json::to_vec(&bad_comp).unwrap(),
            )
            .unwrap();

            let end = env.backend.finish_exited(attempt_key, 0, 1_800);
            env.machine.at(end.empty.0.saturating_add(100));
            let res = env.wait_for_result(door, order);
            let record = res.result.expect("terminal failure published");
            assert_eq!(
                record.state,
                OrderState::GivenUp {
                    why: gpu_words::OUTPUT_MISMATCH
                }
            );
            assert_eq!(record.verdict, gpu_words::OUTPUT_MISMATCH.as_str());
        },
    );
    host.close();
}

#[test]
fn fresh_session_reads_verified_bounded_result() {
    let env = HomeEnv::setup();
    let mut host = env.open_bound();

    let product_text = "Verified bounded RESULT artifact text.\n";
    let verdict_text = "build passed all checks\n";
    let reported_model = "fam/alpha-1@verified-2026-12";

    let (order, caller_key) = run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            env.install_default_limits(door);
            let (dispatch, _) = env.build_dispatch(
                door,
                "fresh-read",
                "build",
                Difficulty::Hard,
                Some("high"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            let ticket = env.lead.job_authorize_ok(door.seats, env.place, &dispatch);
            let redeemed: OrderOutcome = env.carrier.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_PLACE_BOUND.as_str(),
                &Redemption {
                    ticket: ticket.ticket,
                    request: ticket.target.request,
                    expected: None,
                },
                None,
            );
            let order = redeemed.order;
            let attempt_key = Id::of(
                pack_gpu_jobs::purposes::ATTEMPT_KEY,
                &[order.as_bytes(), &1u16.to_be_bytes()],
            );
            env.wait_for_running(door, order, attempt_key);

            env.write_worker_outputs(
                attempt_key,
                ticket.ticket,
                Product::Result,
                product_text,
                verdict_text,
                reported_model,
            );
            let end = env.backend.finish_exited(attempt_key, 0, 2_400);
            env.machine.at(end.empty.0.saturating_add(100));
            let res = env.wait_for_result(door, order);
            assert_eq!(res.result.as_ref().unwrap().state, OrderState::Done);

            let caller_key: CallerKey = ticket.target.request.to_stored().to_vec();
            (order, caller_key)
        },
    );
    host.close();

    // Fresh session after closing and reopening the host.
    let mut fresh_host = env.open_bound();
    run_serving(
        &mut fresh_host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            let found: OrderFound = env.lead.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_BY_KEY.as_str(),
                &caller_key,
                None,
            );
            let seen_by_key = found.expect("lead finds order by request key");
            assert_eq!(seen_by_key.order, order);

            let order_seen: OrderSeen = env.lead.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_READ.as_str(),
                &OrderRef { order },
                None,
            );
            assert_eq!(order_seen.state.state, OrderState::Done);
            assert_eq!(order_seen.attempts.len(), 1);
            let att_end = order_seen.attempts[0].1.end.as_ref().unwrap();
            assert_eq!(att_end.exit, Some(0));
            assert_eq!(att_end.cause, gpu_words::EXITED);

            let result_seen: ResultSeen = env.lead.cli_done(
                door.seats,
                env.place,
                gpu_verbs::RESULT_READ.as_str(),
                &OrderRef { order },
                None,
            );
            let record = result_seen.result.expect("ResultRecord present");
            assert_eq!(record.order, order);
            assert_eq!(record.state, OrderState::Done);
            assert_eq!(record.verdict, "build passed all checks");
            assert_eq!(result_seen.costs.len(), 1);
            assert_eq!(result_seen.costs[0].observed.evaluated_model, "fam/alpha-1");
            assert_eq!(
                result_seen.costs[0].observed.worker_model.as_deref(),
                Some(reported_model)
            );
            assert_eq!(result_seen.costs[0].seconds, 3);
            assert_eq!(result_seen.costs[0].cash, 0);

            let expected_hash = BlobHash(file_hash(product_text.as_bytes()));
            let prod_row = record
                .outputs
                .iter()
                .find(|(_, name, _)| name == "RESULT")
                .expect("RESULT in outputs");
            assert_eq!(prod_row.2.hash, expected_hash);
            assert_eq!(prod_row.2.bytes, product_text.len() as u64);

            let fetched: OutputsSeen = env.lead.cli_done(
                door.seats,
                env.place,
                gpu_verbs::OUTPUT_READ.as_str(),
                &OutputAsk {
                    order,
                    n: 1,
                    name: Some("RESULT".into()),
                    from: 0,
                    len: product_text.len() as u64,
                },
                None,
            );
            assert_eq!(fetched.bytes, product_text.as_bytes());
            assert_eq!(BlobHash(file_hash(&fetched.bytes)), expected_hash);

            // Bystander and carrier cannot read lead's result.
            assert_eq!(
                env.bystander.cli_refused(
                    door.seats,
                    env.place,
                    gpu_verbs::RESULT_READ.as_str(),
                    &OrderRef { order },
                ),
                gpu_words::RESULT_DENIED.as_str()
            );
            assert_eq!(
                env.carrier.cli_refused(
                    door.seats,
                    env.place,
                    gpu_verbs::RESULT_READ.as_str(),
                    &OrderRef { order },
                ),
                "grant.missing_power"
            );
        },
    );
    fresh_host.close();
}

#[test]
fn one_final_job_end_with_one_cost_per_resource() {
    let env = HomeEnv::setup();
    let mut host = env.open_bound();

    let (order, attempt_key) = run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            env.install_default_limits(door);
            let (dispatch, task_id) = env.build_dispatch(
                door,
                "one-end-one-cost",
                "build",
                Difficulty::Hard,
                Some("high"),
                None,
                Product::Ideas,
                8_000,
                1_000,
            );
            let ticket = env.lead.job_authorize_ok(door.seats, env.place, &dispatch);
            assert_eq!(ticket.deliverable, "IDEAS");

            let redeemed: OrderOutcome = env.carrier.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_PLACE_BOUND.as_str(),
                &Redemption {
                    ticket: ticket.ticket,
                    request: ticket.target.request,
                    expected: Some(ticket.clone()),
                },
                None,
            );
            let order = redeemed.order;
            let attempt_key = Id::of(
                pack_gpu_jobs::purposes::ATTEMPT_KEY,
                &[order.as_bytes(), &1u16.to_be_bytes()],
            );
            env.wait_for_running(door, order, attempt_key);

            env.write_worker_outputs(
                attempt_key,
                ticket.ticket,
                Product::Ideas,
                "Three bounded ideas.\n",
                "three ideas ready",
                "fam/alpha-1@ideas-rev",
            );
            let end = env.backend.finish_exited(attempt_key, 0, 1_100);
            env.machine.at(end.empty.0.saturating_add(100));
            let res_before_delivery = env.wait_for_result(door, order);
            assert_eq!(res_before_delivery.costs.len(), 1);
            assert_eq!(res_before_delivery.costs[0].seconds, 2);
            assert_eq!(res_before_delivery.costs[0].cash, 0);
            let charge = res_before_delivery.costs[0]
                .observed
                .charge
                .as_ref()
                .expect("home ChargeRef present");
            assert_eq!(charge.effect, attempt_key);
            assert_eq!(charge.line, env.line.0);
            assert_eq!(charge.unit, "second");

            let line_seen = door.read_line(env.line);
            assert_eq!((line_seen.held, line_seen.spent), (0, 2));

            // Deliver once via carrier and reconcile.
            let (report, delivery) = env.deliver_and_reconcile(door, order);
            let Delivery::Applied { turn: end_turn, .. } = delivery else {
                panic!("expected Applied");
            };

            // Replaying the exact named `talk.turn.job_end` creates no second turn.
            let replay = env.carrier.call_raw_cli(
                door.seats,
                env.place,
                talk_verbs::TURN_JOB_END.as_str(),
                &report.args,
                Some(&report.call),
            );
            assert!(replay.status.success());

            let page: RoomPage = env.lead.done(
                door.seats,
                env.place,
                talk_verbs::READ_ROOM.as_str(),
                json!(ReadRoomArgs {
                    room: env.room,
                    after: None,
                    rows: Some(20),
                    order: None,
                    limit: None,
                }),
            );
            let job_ends: Vec<_> = page
                .turns
                .iter()
                .filter(|t| t.row.mark == Some(TurnMark::JobEnd))
                .collect();
            assert_eq!(job_ends.len(), 1, "exactly one final JobEnd turn");
            assert_eq!(job_ends[0].turn, end_turn);
            assert_eq!(job_ends[0].end, TalkEnd::Complete);
            assert_eq!(job_ends[0].row.author, env.carrier.person);
            assert_eq!(job_ends[0].row.addressed_to, vec![env.lead.person]);
            assert!(!job_ends[0].row.addressed_to.contains(&env.owner_person));

            // Task was NOT finished or auto-landed by the builder or carrier.
            let task_seen: task_forms::TaskSeen = env.lead.done(
                door.seats,
                env.place,
                pack_tasks::verbs::GET.as_str(),
                json!(task_forms::TaskRef { task: task_id }),
            );
            assert!(
                !matches!(task_seen.state, task_forms::TaskState::Done),
                "detached builder must not finish the task"
            );

            // Owner sees the order via `gpu.order.list` and `gpu.order.read`.
            let listed: Vec<OrderListed> =
                door.owner_done_raw(gpu_verbs::ORDER_LIST.as_str(), Some(env.place), &());
            assert!(
                listed
                    .iter()
                    .any(|o| o.order == order && o.state == OrderState::Done)
            );

            (order, attempt_key)
        },
    );

    let meter = host
        .gate()
        .read_metered(attempt_key, now_times(&env.machine))
        .expect("read_metered")
        .expect("meter present");
    assert_eq!(meter.stage, MeterStage::Settled);
    assert_eq!(meter.hold.charged, 2);
    assert_eq!(meter.cash, None);
    let _ = order;
    host.close();
}

#[test]
fn review_wake_summary_lists_only_must_fix() {
    let env = HomeEnv::setup();
    let mut host = env.open_bound();

    run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            env.install_default_limits(door);

            // Case 1: Review with both must-fix findings and non-blocking nits.
            let (d_fix, _) = env.build_dispatch(
                door,
                "review-must-fix",
                "review",
                Difficulty::Medium,
                Some("medium"),
                None,
                Product::Review,
                8_000,
                1_000,
            );
            let t_fix = env.lead.job_authorize_ok(door.seats, env.place, &d_fix);
            assert_eq!(t_fix.deliverable, "REVIEW");

            let r_fix: OrderOutcome = env.carrier.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_PLACE_BOUND.as_str(),
                &Redemption {
                    ticket: t_fix.ticket,
                    request: t_fix.target.request,
                    expected: None,
                },
                None,
            );
            let ak_fix = Id::of(
                pack_gpu_jobs::purposes::ATTEMPT_KEY,
                &[r_fix.order.as_bytes(), &1u16.to_be_bytes()],
            );
            env.wait_for_running(door, r_fix.order, ak_fix);

            let full_review = "Must-fix: reject empty slice in parser.\nNit: rename helper variable.\nNice: clear module layout.\n";
            let must_fix_only = "must-fix: reject empty slice in parser";
            env.write_worker_outputs(
                ak_fix,
                t_fix.ticket,
                Product::Review,
                full_review,
                must_fix_only,
                "fam/alpha-1@review-rev",
            );
            let end_fix = env.backend.finish_exited(ak_fix, 0, 1_200);
            env.machine.at(end_fix.empty.0.saturating_add(100));
            let res_fix = env.wait_for_result(door, r_fix.order);
            let rec_fix = res_fix.result.expect("review ResultRecord");
            assert_eq!(rec_fix.verdict, must_fix_only);

            let (_, del_fix) = env.deliver_and_reconcile(door, r_fix.order);
            let Delivery::Applied { turn: turn_fix, .. } = del_fix else {
                panic!("expected Applied");
            };
            let read_fix: TurnRead = env.lead.cli_done(
                door.seats,
                env.place,
                talk_verbs::READ_TURN.as_str(),
                &ReadTurnArgs {
                    room: env.room,
                    turn: turn_fix,
                },
                None,
            );
            let text_fix = read_fix.turn.expect("turn present").messages[0]
                .text
                .clone()
                .expect("message text");
            assert!(text_fix.ends_with(must_fix_only), "wake text: {text_fix}");
            assert!(
                !text_fix.contains("Nit:"),
                "non-must-fix nit must not appear in wake summary: {text_fix}"
            );
            assert!(
                !text_fix.contains("Nice:"),
                "non-must-fix praise must not appear in wake summary: {text_fix}"
            );

            // Case 2: Clean review with no must-fix issues -> wake summary is `no must-fix`.
            let (d_clean, _) = env.build_dispatch(
                door,
                "review-clean",
                "review",
                Difficulty::Medium,
                Some("light"),
                None,
                Product::Review,
                8_000,
                1_000,
            );
            let t_clean = env.lead.job_authorize_ok(door.seats, env.place, &d_clean);
            let r_clean: OrderOutcome = env.carrier.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_PLACE_BOUND.as_str(),
                &Redemption {
                    ticket: t_clean.ticket,
                    request: t_clean.target.request,
                    expected: None,
                },
                None,
            );
            let ak_clean = Id::of(
                pack_gpu_jobs::purposes::ATTEMPT_KEY,
                &[r_clean.order.as_bytes(), &1u16.to_be_bytes()],
            );
            env.wait_for_running(door, r_clean.order, ak_clean);

            let clean_review = "Nit: could shorten one comment.\nAll invariants hold.\n";
            env.write_worker_outputs(
                ak_clean,
                t_clean.ticket,
                Product::Review,
                clean_review,
                "no must-fix\n",
                "fam/alpha-1@review-rev",
            );
            let end_clean = env.backend.finish_exited(ak_clean, 0, 900);
            env.machine.at(end_clean.empty.0.saturating_add(100));
            let res_clean = env.wait_for_result(door, r_clean.order);
            assert_eq!(res_clean.result.unwrap().verdict, "no must-fix");

            let (_, del_clean) = env.deliver_and_reconcile(door, r_clean.order);
            let Delivery::Applied {
                turn: turn_clean, ..
            } = del_clean
            else {
                panic!("expected Applied");
            };
            let read_clean: TurnRead = env.lead.cli_done(
                door.seats,
                env.place,
                talk_verbs::READ_TURN.as_str(),
                &ReadTurnArgs {
                    room: env.room,
                    turn: turn_clean,
                },
                None,
            );
            let text_clean = read_clean.turn.expect("clean turn").messages[0]
                .text
                .clone()
                .expect("clean message text");
            assert!(
                text_clean.ends_with("\nno must-fix"),
                "clean wake summary: {text_clean}"
            );
            assert!(!text_clean.contains("Nit:"));
        },
    );
    host.close();
}

struct CarriedUseModelBody {
    inner: pack_model_routing::ModelBody,
    carried_offer: String,
    model_id: String,
    provider_name: String,
    host: Option<String>,
}

impl CompiledBody for CarriedUseModelBody {
    fn pin(&self) -> Pin {
        self.inner.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut ans = self.inner.call(name, cx, view, input, core)?;
        if name == &model_verbs::OFFERS {
            let mut shown: OffersShownOnRoutes =
                postcard::from_bytes(&ans.output).expect("decode OffersShownOnRoutes");
            let before = shown.offers.unable.len();
            shown
                .offers
                .unable
                .retain(|p| !(p.offer == self.carried_offer && p.why == Unable::PaidNotCarried));
            if shown.offers.unable.len() < before {
                shown.offers.able.insert(
                    0,
                    OfferAble {
                        offer: self.carried_offer.clone(),
                        model: self.model_id.clone(),
                        provider: self.provider_name.clone(),
                        locality: Locality::ThirdParty,
                        paid: PaidBy::Use,
                    },
                );
                shown.routes.insert(
                    0,
                    OfferRoute {
                        offer: self.carried_offer.clone(),
                        route_name: route_name_of(&self.carried_offer),
                        host: self.host.clone(),
                    },
                );
                ans.output = postcard::to_allocvec(&shown).expect("encode OffersShownOnRoutes");
            }
        }
        Ok(ans)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.inner.hook(hook, cx, view, point)
    }

    fn budget_progress(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.inner.budget_progress(hook, cx, view, point)
    }

    fn test_run(&self) -> TestRun {
        self.inner.test_run()
    }
}

fn linked_home_packs_with_carried_use() -> Linked {
    let mut home = Linked::default()
        .pack(
            pack_talk::declaration(),
            pack_talk::body(),
            pack_talk::forms,
        )
        .pack(
            pack_notes::declaration(),
            pack_notes::body(),
            pack_notes::forms,
        )
        .pack(
            pack_tasks::declaration(),
            pack_tasks::body(),
            pack_tasks::forms,
        )
        .pack(
            pack_model_routing::declaration(),
            CarriedUseModelBody {
                inner: pack_model_routing::body(),
                carried_offer: "offer-use".into(),
                model_id: "fam/use-1".into(),
                provider_name: "prov-use".into(),
                host: Some("use.invalid".into()),
            },
            pack_model_routing::forms,
        )
        .pack(
            pack_model_wire::declaration(Wire::Chat),
            pack_model_wire::body(Wire::Chat),
            pack_model_wire::forms,
        )
        .pack(
            pack_budget_presets::declaration(),
            pack_budget_presets::BudgetBody::new(),
            budget_forms,
        )
        .pack(
            pack_gpu_jobs::declaration(),
            pack_gpu_jobs::body(),
            pack_gpu_jobs::forms,
        )
        .pack(
            pack_linux_scope::declaration(),
            pack_linux_scope::body(),
            pack_linux_scope::forms,
        );
    home.forms.push(|forms| {
        pack_budget_presets::forms(forms);
        forms.form::<WorkTry>(pack_budget_presets::forms::names::TELL_ARGS);
    });
    home
}

#[test]
fn carried_paid_by_use_offer_skips_with_cost_and_rejects_forged_plan() {
    let env = HomeEnv::setup();
    let mut opening = env.machine.opening();
    let packs = linked_home_packs_with_carried_use();
    opening.compiled = packs.compiled;
    opening.bodies = packs.bodies;
    opening.forms = packs.forms;
    local_scope::install(&mut opening, env.scope(), env.backend.clone())
        .expect("local_scope::install succeeds");
    let mut host = proofs_host::open(opening);

    run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            let (dispatch, _) = env.build_dispatch(
                door,
                "carried-use-ok",
                "build",
                Difficulty::Hard,
                Some("high"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            let ticket = env.lead.job_authorize_ok(door.seats, env.place, &dispatch);
            let choice = decode_selection(&ticket.rule);
            assert_eq!(choice.auto, "offer-alpha");
            assert_eq!(choice.selected.offer, "offer-alpha");
            assert_eq!(
                choice.skips,
                vec![
                    ("offer-use".into(), Exclusion::Cost),
                    (
                        "offer-outside".into(),
                        Exclusion::Catalogue(PassedOver {
                            offer: "offer-outside".into(),
                            why: Unable::OutsideAgent,
                        })
                    ),
                    ("offer-noacct".into(), Exclusion::Account),
                ]
            );

            // Forged ticket omitting (offer-use, Cost) and claiming auto = offer-use is refused.
            let (forged_auto_d, _) = env.build_dispatch(
                door,
                "forged-auto-use",
                "build",
                Difficulty::Hard,
                Some("high"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            let mut forged_auto_choice = choice.clone();
            forged_auto_choice
                .skips
                .retain(|(name, _)| name != "offer-use");
            forged_auto_choice.auto = "offer-use".into();
            forged_auto_choice.requested = Some("offer-alpha".into());
            let forged_auto_ticket = JobTicket {
                ticket: forged_auto_d.ticket,
                target: forged_auto_d.target.clone(),
                assignment: forged_auto_d.assignment.clone(),
                order: forged_auto_d.order.clone(),
                rule: format!(
                    "plan-v1:{}",
                    hex::encode(&postcard::to_allocvec(&forged_auto_choice).unwrap())
                ),
                ..ticket.clone()
            };
            assert_eq!(
                env.lead.cli_refused(
                    door.seats,
                    env.place,
                    gpu_verbs::ORDER_AUTHORIZE.as_str(),
                    &forged_auto_ticket,
                ),
                gpu_words::INVALID_BINDING.as_str()
            );

            // Forged ticket omitting (offer-use, Cost) while keeping auto = offer-alpha is refused.
            let (forged_skip_d, _) = env.build_dispatch(
                door,
                "forged-omit-cost-skip",
                "build",
                Difficulty::Hard,
                Some("high"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            let mut forged_skip_choice = choice.clone();
            forged_skip_choice
                .skips
                .retain(|(name, _)| name != "offer-use");
            let forged_skip_ticket = JobTicket {
                ticket: forged_skip_d.ticket,
                target: forged_skip_d.target.clone(),
                assignment: forged_skip_d.assignment.clone(),
                order: forged_skip_d.order.clone(),
                rule: format!(
                    "plan-v1:{}",
                    hex::encode(&postcard::to_allocvec(&forged_skip_choice).unwrap())
                ),
                ..ticket.clone()
            };
            assert_eq!(
                env.lead.cli_refused(
                    door.seats,
                    env.place,
                    gpu_verbs::ORDER_AUTHORIZE.as_str(),
                    &forged_skip_ticket,
                ),
                gpu_words::INVALID_BINDING.as_str()
            );
        },
    );
    host.close();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
enum LegacyStoredCause {
    Exited,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct LegacyObservedEnd {
    key: Id,
    unit: String,
    start: Moment,
    empty: Moment,
    cause: LegacyStoredCause,
    exit: Option<i32>,
    release: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct LegacyAttemptMetaV1 {
    order: Id,
    attempt: u16,
    cutoff_at: Moment,
    outputs: Vec<String>,
    observed_end: Option<LegacyObservedEnd>,
    settlement_receipt: Option<Id>,
    forgotten: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct LegacyDurableStateV1 {
    version: u32,
    receipts: BTreeMap<(Id, String, Id), Vec<u8>>,
    by_request: BTreeMap<(Id, u32), Vec<u8>>,
    attempts: BTreeMap<Id, LegacyAttemptMetaV1>,
}

fn scope_send<Req: Serialize, Resp: DeserializeOwned>(
    port: &dyn OutsidePort,
    act: Id,
    path: &str,
    payload: &Req,
) -> Resp {
    let wire = WireRequest {
        act,
        number: 1,
        destination: "linux-scope.host".into(),
        method: "POST".into(),
        path: path.into(),
        query: vec![],
        headers: vec![],
        header: None,
        payload: postcard::to_allocvec(payload).expect("encode payload"),
        is_look_up: false,
        within_ms: None,
    };
    let raw = postcard::to_allocvec(&wire).expect("encode wire");
    match port.send(act, &raw) {
        SendOutcome::Sent { answer } => {
            let far = FarAnswer::read(&answer).expect("decode FarAnswer");
            assert_eq!(far.status, 200);
            postcard::from_bytes(&far.body).expect("decode response")
        }
        other => panic!("unexpected SendOutcome for {path}: {other:?}"),
    }
}

#[test]
fn legacy_seven_field_receipts_bin_opens_and_round_trips_with_detached() {
    let env = HomeEnv::setup();
    let legacy_key_ended = test_id("legacy-ended-attempt");
    let legacy_key_forgotten = test_id("legacy-forgotten-attempt");
    let legacy_act = test_id("legacy-act");
    let legacy_receipt = FarAnswer {
        status: 200,
        body: b"legacy-receipt-body".to_vec(),
        headers: vec![],
    }
    .encode();
    let legacy_req_answer = FarAnswer {
        status: 200,
        body: b"legacy-by-request-body".to_vec(),
        headers: vec![],
    }
    .encode();
    let legacy_state = LegacyDurableStateV1 {
        version: 1,
        receipts: BTreeMap::from([(
            (legacy_key_ended, "launch".into(), legacy_act),
            legacy_receipt.clone(),
        )]),
        by_request: BTreeMap::from([((legacy_act, 1), legacy_req_answer.clone())]),
        attempts: BTreeMap::from([
            (
                legacy_key_ended,
                LegacyAttemptMetaV1 {
                    order: test_id("legacy-order-1"),
                    attempt: 1,
                    cutoff_at: Moment(15_000),
                    outputs: vec!["OUT".into()],
                    observed_end: Some(LegacyObservedEnd {
                        key: legacy_key_ended,
                        unit: "legacy-unit-1".into(),
                        start: Moment(1_000),
                        empty: Moment(4_200),
                        cause: LegacyStoredCause::Exited,
                        exit: Some(0),
                        release: test_id("legacy-release-1"),
                    }),
                    settlement_receipt: Some(test_id("legacy-settle-1")),
                    forgotten: false,
                },
            ),
            (
                legacy_key_forgotten,
                LegacyAttemptMetaV1 {
                    order: test_id("legacy-order-2"),
                    attempt: 1,
                    cutoff_at: Moment(12_000),
                    outputs: vec![],
                    observed_end: Some(LegacyObservedEnd {
                        key: legacy_key_forgotten,
                        unit: "legacy-unit-2".into(),
                        start: Moment(500),
                        empty: Moment(900),
                        cause: LegacyStoredCause::Exited,
                        exit: Some(0),
                        release: test_id("legacy-release-2"),
                    }),
                    settlement_receipt: Some(test_id("legacy-settle-2")),
                    forgotten: true,
                },
            ),
        ]),
    };
    let legacy_body = postcard::to_allocvec(&legacy_state).expect("encode legacy state");
    let mut legacy_file = Vec::with_capacity(32 + legacy_body.len());
    legacy_file.extend_from_slice(&ContentHash::of(&legacy_body).0);
    legacy_file.extend_from_slice(&legacy_body);
    fs::write(env.fixture.state.join("receipts.bin"), &legacy_file)
        .expect("write legacy receipts.bin");

    let assert_legacy_present = |port: &dyn OutsidePort| {
        let probe_act = test_id("probe-act");
        let facts: ScopeFacts = scope_send(port, probe_act, "/scope/describe", &());
        assert!(facts.ended.contains(&legacy_key_ended));
        assert!(!facts.ended.contains(&legacy_key_forgotten));

        let looked: ScopeState = scope_send(
            port,
            probe_act,
            "/scope/look_up",
            &ScopeKey {
                key: legacy_key_ended,
            },
        );
        match looked {
            ScopeState::Ended { end, .. } => {
                assert_eq!(end.cause, gpu_words::EXITED);
                assert_eq!(end.occupied_ms, 3_200);
                assert_eq!(end.exit, Some(0));
            }
            other => panic!("expected Ended for legacy attempt, got {other:?}"),
        }

        let receipt_wire = WireRequest {
            act: legacy_act,
            number: 1,
            destination: "linux-scope.host".into(),
            method: "GET".into(),
            path: "/scope/receipt".into(),
            query: vec![
                ("key".into(), legacy_key_ended.to_hex()),
                ("op".into(), "launch".into()),
                ("act".into(), legacy_act.to_hex()),
            ],
            headers: vec![],
            header: None,
            payload: vec![],
            is_look_up: true,
            within_ms: None,
        };
        assert_eq!(
            port.look_up(
                legacy_act,
                &postcard::to_allocvec(&receipt_wire).expect("encode receipt wire"),
            ),
            LookUp::Answered {
                answer: legacy_receipt.clone(),
            }
        );

        let by_req_wire = WireRequest {
            act: legacy_act,
            number: 1,
            destination: "linux-scope.host".into(),
            method: "POST".into(),
            path: "/scope/launch".into(),
            query: vec![],
            headers: vec![],
            header: None,
            payload: vec![],
            is_look_up: false,
            within_ms: None,
        };
        assert_eq!(
            port.look_up(
                legacy_act,
                &postcard::to_allocvec(&by_req_wire).expect("encode by_req wire"),
            ),
            LookUp::Sent {
                answer: legacy_req_answer.clone(),
            }
        );
    };

    let assert_legacy_receipts_present = |port: &dyn OutsidePort| {
        let receipt_wire = WireRequest {
            act: legacy_act,
            number: 1,
            destination: "linux-scope.host".into(),
            method: "GET".into(),
            path: "/scope/receipt".into(),
            query: vec![
                ("key".into(), legacy_key_ended.to_hex()),
                ("op".into(), "launch".into()),
                ("act".into(), legacy_act.to_hex()),
            ],
            headers: vec![],
            header: None,
            payload: vec![],
            is_look_up: true,
            within_ms: None,
        };
        assert_eq!(
            port.look_up(
                legacy_act,
                &postcard::to_allocvec(&receipt_wire).expect("encode receipt wire"),
            ),
            LookUp::Answered {
                answer: legacy_receipt.clone(),
            }
        );

        let by_req_wire = WireRequest {
            act: legacy_act,
            number: 1,
            destination: "linux-scope.host".into(),
            method: "POST".into(),
            path: "/scope/launch".into(),
            query: vec![],
            headers: vec![],
            header: None,
            payload: vec![],
            is_look_up: false,
            within_ms: None,
        };
        assert_eq!(
            port.look_up(
                legacy_act,
                &postcard::to_allocvec(&by_req_wire).expect("encode by_req wire"),
            ),
            LookUp::Sent {
                answer: legacy_req_answer.clone(),
            }
        );
    };

    // 1. Open Host on legacy 7-field receipts.bin; verify every legacy attempt & receipt loaded cleanly.
    //    `POST /scope/look_up` persists the upgraded state so closing and reopening checks pure legacy round-trip.
    let opening1 = env.build_opening(Some(env.scope()));
    let port1 = opening1
        .ports
        .outside
        .get(&Name::new("linux-scope.host"))
        .expect("linux-scope.host installed")
        .clone();
    let host1 = proofs_host::open(opening1);
    assert_legacy_present(port1.as_ref());
    host1.close();

    // 2. Reopen Host after legacy upgrade save; verify all legacy records survived and start a new detached job.
    let opening_mid = env.build_opening(Some(env.scope()));
    let port_mid = opening_mid
        .ports
        .outside
        .get(&Name::new("linux-scope.host"))
        .expect("linux-scope.host installed")
        .clone();
    let mut host_mid = proofs_host::open(opening_mid);
    assert_legacy_present(port_mid.as_ref());

    let (order_id, ticket_id, new_attempt_key) = run_serving(
        &mut host_mid,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            env.install_default_limits(door);
            let (dispatch, _) = env.build_dispatch(
                door,
                "after-legacy-upgrade",
                "build",
                Difficulty::Hard,
                Some("high"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            let ticket = env.lead.job_authorize_ok(door.seats, env.place, &dispatch);
            let outcome: OrderOutcome = env.carrier.cli_done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_PLACE_BOUND.as_str(),
                &Redemption {
                    ticket: ticket.ticket,
                    request: ticket.target.request,
                    expected: None,
                },
                None,
            );
            let ak = Id::of(
                pack_gpu_jobs::purposes::ATTEMPT_KEY,
                &[outcome.order.as_bytes(), &1u16.to_be_bytes()],
            );
            env.wait_for_running(door, outcome.order, ak);
            (outcome.order, ticket.ticket, ak)
        },
    );
    host_mid.close();

    // 3. Reopen Host again; verify legacy receipts AND the persisted 9-field detached attempt survived
    //    and completes verification cleanly from reloaded DetachedExpectation.
    let opening2 = env.build_opening(Some(env.scope()));
    let port2 = opening2
        .ports
        .outside
        .get(&Name::new("linux-scope.host"))
        .expect("linux-scope.host installed")
        .clone();
    let mut host2 = proofs_host::open(opening2);
    assert_legacy_receipts_present(port2.as_ref());

    let facts2: ScopeFacts = scope_send(port2.as_ref(), test_id("probe-2"), "/scope/describe", &());
    assert!(facts2.running.iter().any(|r| r.key == new_attempt_key));

    run_serving(
        &mut host2,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            env.write_worker_outputs(
                new_attempt_key,
                ticket_id,
                Product::Result,
                "upgraded result\n",
                "passed\n",
                "fam/alpha-1@rev",
            );
            let ended = env.backend.finish_exited(new_attempt_key, 0, 1_100);
            env.machine.at(ended.empty.0.saturating_add(100));
            let res = env.wait_for_result(door, order_id);
            assert_eq!(res.result.expect("verified result").verdict, "passed");
        },
    );
    host2.close();
}

#[test]
fn prepare_and_job_authorize_reject_non_canonical_paths_as_invalid() {
    let env = HomeEnv::setup();
    let mut host = env.open_bound();

    run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            let (base_dispatch, _) = env.build_dispatch(
                door,
                "non-canonical-paths",
                "build",
                Difficulty::Hard,
                Some("high"),
                None,
                Product::Result,
                8_000,
                1_000,
            );
            for bad in [
                "bin/worker/",
                "data/./in.txt",
                "data//in.txt",
                "data\\in.txt",
                "/abs",
                "../up",
                "",
            ] {
                let mut bad_entry = base_dispatch.clone();
                bad_entry.entry = bad.into();
                assert_eq!(
                    env.lead
                        .job_authorize_err(door.seats, env.place, &bad_entry),
                    DetachedError::Invalid,
                    "entry {bad:?} must fail with Error::Invalid"
                );

                let mut bad_input = base_dispatch.clone();
                bad_input.inputs = vec![(bad.into(), file_hash(b"input"))];
                assert_eq!(
                    env.lead
                        .job_authorize_err(door.seats, env.place, &bad_input),
                    DetachedError::Invalid,
                    "input {bad:?} must fail with Error::Invalid"
                );
            }
        },
    );
    host.close();
}
