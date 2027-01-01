//! End-to-end integration tests for MCP `io.modelcontextprotocol/tasks` wrapping a proved lead's
//! bound builder authorization (`gpu.order.authorize`) against the real linked `oneiron` binary
//! and Gate door in disposable homes.

#[allow(dead_code)]
#[path = "../../../packs/pack-gpu-jobs/tests/laboratory/scope.rs"]
mod laboratory;

use crate::mcp_wire::current_msg_with_caps;
use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, pack_holder, powers};
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SettingPlace, Value as SettingValue};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use host_node::door::{self, OwnKey};
use host_node::hook;
use laboratory::Scope;
use pack_gpu_jobs::{
    self as gpu, forms as gpu_forms, jobs as gpu_jobs, keys as gpu_keys, verbs as gpu_verbs,
    words as gpu_words,
};
use pack_notes as notes;
use pack_talk::{self as talk, powers as talk_powers};
use pack_tasks::{self as tasks, forms as task_forms, verbs as task_verbs};
use proofs_host::program::{Staying, said, text, with};
use proofs_host::{Build, Machine, Vault, decode, done, shows};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

const TASKS_EXT: &str = "io.modelcontextprotocol/tasks";
const SCOPE_PACK: Name = Name::new("testscope");

fn tid(tag: &str) -> Id {
    Id::of(Purpose::new("mcp.builder_task.test"), &[tag.as_bytes()])
}

fn place(label: &str) -> Place {
    Place {
        relationship: Axis::One(tid(&format!("{label}-rel"))),
        ..Place::whole_world(tid(&format!("{label}-world")))
    }
}

fn pack_build(scope: &Scope) -> Build {
    let operations = [
        "describe", "look_up", "output", "launch", "signal", "stop", "forget",
    ];
    let (decl, body) = laboratory::named(SCOPE_PACK, scope.clone(), &operations, &[]);
    Build::default()
        .with_pack(talk::declaration(), talk::body())
        .with_pack(tasks::declaration(), tasks::body())
        .with_pack(notes::declaration(), notes::body())
        .with_pack(gpu::declaration(), gpu::body())
        .with_pack(decl, body)
}

struct Seat {
    person: Id,
    folder: PathBuf,
    key: OwnKey,
}

fn invite_and_enrol(v: &mut Vault, folder: PathBuf, label: &str, place: Place) -> Seat {
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, place);
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    done(
        v.owner_answer(people::ACCEPT, &accept, place),
        &people::ACCEPT,
    );
    let vault = v.host().gate().open_report().unwrap().vault;
    let key = OwnKey::make(&folder).unwrap();
    let args = key.enrol_args(vault, invited.person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    Seat {
        person: invited.person.0,
        folder,
        key,
    }
}

struct McpPipe(Staying);

impl McpPipe {
    fn ask(&mut self, id: i64, method: &str, params: Value, tasks: bool) -> Value {
        let caps = if tasks {
            json!({"extensions":{(TASKS_EXT):{}}})
        } else {
            json!({})
        };
        self.0
            .tell(&current_msg_with_caps(id, method, params, caps));
        self.0.hear()
    }

    fn get(&mut self, id: i64, task: &str) -> Value {
        self.ask(id, "tasks/get", json!({"taskId":task}), true)
    }

    fn cancel(&mut self, id: i64, task: &str) -> Value {
        self.ask(id, "tasks/cancel", json!({"taskId":task}), true)
    }

    fn authorize(&mut self, id: i64, ticket: &gpu_forms::JobTicket) -> String {
        let params = json!({"name":"gpu_order_authorize", "arguments":{"args":ticket}});
        let reply = self.ask(id, "tools/call", params, true);
        working(&reply);
        text(&reply["result"]["taskId"]).to_owned()
    }

    fn close(mut self) {
        self.0.let_go();
        said(self.0.ended());
    }
}

struct Lead {
    seat: Seat,
    auth: Id,
}

struct Lab<'a> {
    socket: PathBuf,
    place: Place,
    other_place: Place,
    machine: &'a Machine,
    machine_id: Id,
    machine_key: OwnKey,
    scope: Scope,
    room: Id,
    lead: Lead,
    read_grants: [Id; 3],
    no_cancel: Lead,
    partial: [(Lead, &'static str); 3],
    carrier: Seat,
    other_lead: Seat,
    home: tempfile::TempDir,
}

impl Lab<'_> {
    fn open(&self, seat: Option<&Seat>, place: Place) -> McpPipe {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        if let Some(seat) = seat {
            cmd.arg("--as").arg(&seat.folder);
        }
        cmd.args(["mcp", "--door"])
            .arg(&self.socket)
            .arg("--place")
            .arg(json!(place).to_string())
            .env("HOME", self.home.path());
        for name in [
            hook::AS_VAR,
            hook::PLACE_VAR,
            hook::SESSION_VAR,
            hook::ROOM_VAR,
            hook::TABLE_VAR,
            door::DOOR_VAR,
            host_mcp::BUDGET_VAR,
        ] {
            cmd.env_remove(name);
        }
        McpPipe(Staying::started(&mut cmd))
    }

    fn as_seat(&self, seat: &Seat) -> McpPipe {
        self.open(Some(seat), self.place)
    }

    fn raw<O: DeserializeOwned>(
        &self,
        key: Option<&OwnKey>,
        verb: Name,
        args: &impl Serialize,
    ) -> O {
        decode(&self.call_bytes(key, verb, args))
    }

    fn call_bytes(&self, key: Option<&OwnKey>, verb: Name, args: &impl Serialize) -> Vec<u8> {
        let params = json!({
            "verb":verb.as_str(), "place":self.place, "args_raw":hex::encode(&laboratory::bytes(args)),
        })
        .to_string();
        let reply = match key {
            Some(key) => door::call_as(&self.socket, key, &params).unwrap().0,
            None => door::ask_raw(&self.socket, "call", &params).unwrap(),
        };
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        hex::decode_vec(text(&reply["result"]["output_raw"])).unwrap()
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb,"args":args});
        let reply = door::ask(&self.socket, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn ticket(&self, lead: &Lead, label: &str) -> gpu_forms::JobTicket {
        self.build_ticket(lead, label, Some(600_000), &["verdict.txt"])
    }

    fn build_ticket(
        &self,
        lead: &Lead,
        label: &str,
        wait_ms: Option<u64>,
        outputs: &[&str],
    ) -> gpu_forms::JobTicket {
        let lead_grant = lead.auth;
        let lead = &lead.seat;
        let now = self.machine.now();
        let wait = match wait_ms {
            Some(ms) => gpu_forms::Wait::Until(Moment(now + ms)),
            None => gpu_forms::Wait::No,
        };
        let deadline = Moment(now + wait_ms.unwrap_or(0) + 3_600_000);
        let mut create = task_forms::CreateArgs::line(&format!("Builder work {label}"));
        create.brief.objective = format!("SECRET_OBJECTIVE_{label}");
        let created: task_forms::Created = self.raw(None, task_verbs::CREATE, &create);
        let _: task_forms::Dispatched = self.raw(
            Some(&lead.key),
            task_verbs::DISPATCH,
            &task_forms::DispatchArgs {
                gives: vec![task_forms::AssignArgs {
                    task: created.task,
                    to: self.carrier.person,
                }],
            },
        );
        let query = gpu_forms::DispatchQuery {
            task: created.task,
            dispatch_view: true,
        };
        let get_bytes = self.call_bytes(Some(&lead.key), task_verbs::GET, &query);
        let (prefix, len) = get_bytes.split_last_chunk::<4>().unwrap();
        let (_, tail) = prefix.split_at(prefix.len() - u32::from_le_bytes(*len) as usize);
        let assignment: gpu_forms::DispatchSeen =
            decode::<Option<gpu_forms::DispatchSeen>>(tail).unwrap();

        let input_hash = file_hash(format!("dataset-{label}").as_bytes());
        let pin = gpu_forms::WorkloadPin {
            spec: format!("SECRET_WORKLOAD_SPEC_{label}").into_bytes(),
            scope_form: Name::new("test.cpu"),
            args: vec![
                "run_eval".into(),
                "model-alpha".into(),
                "rev-1".into(),
                "exact".into(),
                "data.bin".into(),
                hex::encode(&input_hash),
            ],
            request: gpu_forms::Request {
                threads: 1,
                memory_mib: 512,
                disk_mib: 256,
                devices: Vec::new(),
                tools: Vec::new(),
                whole_machine: false,
            },
            network: gpu_forms::NETWORK_NONE,
            require: gpu_forms::REQUIRE_DEFAULT.to_vec(),
            outputs: outputs.iter().map(|s| s.to_string()).collect(),
            retry_safe: false,
            resumable: false,
        };
        let gpu_forms::WorkloadRef { workload } =
            self.raw(Some(&lead.key), gpu_verbs::WORKLOAD_PIN, &pin);

        let ticket_id = tid(&format!("ticket-{label}"));
        let reference = format!("ticket:{}", ticket_id.to_hex());
        let note_args = notes::forms::CreateArgs {
            kind: "observation".into(),
            title: format!("request job: {reference}"),
            text: reference,
            tags: vec!["request".into(), "request-job".into()],
            about: Vec::new(),
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: Vec::new(),
            origin: None,
        };
        let notes::forms::Created { note: request, .. } =
            self.raw(Some(&lead.key), notes::verbs::CREATE, &note_args);

        gpu_forms::JobTicket {
            ticket: ticket_id,
            target: gpu_forms::ReturnPath {
                place: self.place,
                lead: lead.person,
                carrier: self.carrier.person,
                room: self.room,
                request,
                task: created.task,
                dispatch: assignment.given,
                attempt: None,
                grant: lead_grant,
            },
            assignment,
            need: format!("SECRET_TICKET_NEED_{label}"),
            prompt: format!("SECRET_BUILDER_PROMPT_{label}"),
            difficulty: gpu_forms::Difficulty::Hardest,
            deliverable: "deliverable.md".into(),
            budget: 777_777,
            unit: "SECRET_COMPUTE_CREDITS".into(),
            deadline,
            entry: "run_eval".into(),
            inputs: vec![("data.bin".into(), input_hash)],
            model: "model-alpha".into(),
            revision: "rev-1".into(),
            rule: "exact".into(),
            verdict_file: "verdict.txt".into(),
            recipient: lead.person,
            order: gpu_forms::PlaceArgs {
                workload,
                request: None,
                cutoff_ms: Some(60_000),
                limits: gpu_forms::Limits::default(),
                wishes: gpu_forms::Wishes::default(),
                class: gpu_forms::OrderClass::Normal,
                wait,
                retry_on: Vec::new(),
                rent_from: None,
                after: None,
                output_to: Some(request),
            },
        }
    }

    fn place_bound(&self, ticket: &gpu_forms::JobTicket) -> Id {
        let outcome: gpu_forms::OrderOutcome = self.raw(
            Some(&self.carrier.key),
            gpu_verbs::ORDER_PLACE_BOUND,
            &gpu_forms::Redemption {
                ticket: ticket.ticket,
                request: ticket.target.request,
                expected: Some(ticket.clone()),
            },
        );
        outcome.order
    }

    fn schedule(&self) {
        self.serve_pass();
        let _: gpu_forms::PassReport = self.raw(None, gpu_jobs::LOOP_PLACE, &());
    }

    fn launch(&self, ticket: &gpu_forms::JobTicket) -> Id {
        let order = self.place_bound(ticket);
        self.schedule();
        self.serve_pass();
        order
    }

    fn serve_pass(&self) {
        let _: gpu_forms::PassReport = self.raw(None, gpu_jobs::LOOP_SERVE, &());
    }

    fn owner_read_order(&self, order: Id) -> gpu_forms::OrderSeen {
        self.raw(None, gpu_verbs::ORDER_READ, &gpu_forms::OrderRef { order })
    }

    fn owner_order_count(&self) -> usize {
        let list: Vec<gpu_forms::OrderRef> = self.raw(None, gpu_verbs::ORDER_LIST, &());
        list.len()
    }

    fn observe_attempt(
        &self,
        order: Id,
        ticket: &gpu_forms::JobTicket,
        outputs: Vec<gpu_forms::ScopeOutput>,
        evidence_tag: &str,
    ) -> gpu_forms::Cost {
        let seen = self.owner_read_order(order);
        let n = 1;
        let (_, pl) = seen.placements.into_iter().find(|(m, _)| *m == n).unwrap();
        let (_, att) = seen.attempts.into_iter().find(|(m, _)| *m == n).unwrap();
        let end = att.end.expect("ended attempt");
        let ev = gpu_forms::EndEvidence {
            attempt: gpu_forms::AttemptRef { order, n },
            key: pl.key,
            machine: pl.machine,
            devices: pl.devices,
            start: att.started_at,
            empty: Moment(att.started_at.0 + end.occupied_ms),
            end,
            evidence: tid(evidence_tag),
            evaluated_model: ticket.model.clone(),
            worker_model: Some("SECRET_WORKER_MODEL_NAME".into()),
            outputs,
            charge: None,
        };
        self.raw(Some(&self.machine_key), gpu_verbs::RESULT_OBSERVE, &ev)
    }

    fn finish_order(&self, order: Id, verdict: &str) -> gpu_forms::ResultRecord {
        self.raw(
            Some(&self.machine_key),
            gpu_verbs::RESULT_FINISH,
            &gpu_forms::Finish {
                order,
                last: Some(1),
                verdict: verdict.into(),
            },
        )
    }
}

fn with_lab(test: impl FnOnce(&Lab<'_>)) {
    let scope = Scope::default();
    let mut v = Vault::open(pack_build(&scope));
    for pack in v.build.compiled.clone() {
        v.install(&pack);
    }
    v.never_ask_for_reversible_work();

    let machine_id = v.this_machine().id;
    scope.known().home = Some(machine_id);
    scope.tell(machine_id, |facts| {
        facts.scopes = vec![Name::new("test.cpu")];
        facts.devices = vec![gpu_forms::DeviceFacts {
            memory_mib: 24_576,
            ..laboratory::card("SECRET_GPU_DEVICE_0", None)
        }];
        facts.threads_total = 8;
        facts.threads_free = 8;
        facts.memory_total_mib = 16_384;
        facts.memory_free_mib = 16_384;
        facts.disk_free_mib = 65_536;
    });

    let machine = SettingPlace::Machine(machine_id);
    v.put_setting_at(
        gpu_keys::SCOPE_FILLED_BY,
        machine.clone(),
        SettingValue::Text(SCOPE_PACK.as_str().into()),
    );
    v.put_setting_at(
        gpu_keys::MACHINE_EXECUTION,
        machine,
        SettingValue::Name(Name::new("on")),
    );
    // A background scheduler would race the manual passes and publish an offer at the wrong place.
    let manual_cadence = Trigger::Every {
        period_ms: gpu::declaration::defaults::LOOP_EVERY_MS,
        first: Some(Moment(1_000_000_000_000)),
    }
    .to_value();
    for key in [gpu_keys::LOOP_PLACE_EVERY, gpu_keys::LOOP_SERVE_EVERY] {
        v.put_setting(key, manual_cadence.clone());
    }

    let other = place("other");
    let place = place("work");
    let reach = Reach::At(place);

    v.give(
        pack_holder(&gpu::PACK),
        None,
        &[task_verbs::GET, task_verbs::BRIEF, powers::READ],
        reach.clone(),
    );
    let this_machine = v.this_machine();
    v.give(
        this_machine,
        None,
        &[gpu_verbs::RESULT_OBSERVE, gpu_verbs::RESULT_FINISH],
        reach.clone(),
    );

    let root = v.machine.folder().to_owned();
    let mut seat = |dir: &str, name: &str| invite_and_enrol(&mut v, root.join(dir), name, place);
    let lead = seat("lead", "Lead");
    let no_cancel = seat("lead-nc", "LeadNoCancel");
    let partial = [
        (
            seat("lead-no-res", "LeadNoResultRead"),
            gpu_verbs::RESULT_READ,
            "missing-res",
        ),
        (
            seat("lead-no-bnd", "LeadNoBoundRead"),
            gpu_verbs::ORDER_BOUND,
            "missing-bnd",
        ),
        (
            seat("lead-no-tkt", "LeadNoTicketRead"),
            gpu_verbs::ORDER_FOR_TICKET,
            "missing-tkt",
        ),
    ];
    let carrier = seat("carrier", "Carrier");
    let other_lead = seat("other-lead", "OtherLead");
    let members: Vec<_> = [&lead, &no_cancel]
        .into_iter()
        .chain(partial.iter().map(|(seat, _, _)| seat))
        .chain([&carrier, &other_lead])
        .map(|seat| PersonId(seat.person))
        .collect();
    let room = v.make_room(place, &members);

    let base = [
        powers::READ,
        task_verbs::GET,
        task_verbs::BRIEF,
        task_verbs::DISPATCH,
        notes::verbs::CREATE,
        gpu_verbs::WORKLOAD_PIN,
        gpu_verbs::ORDER_AUTHORIZE,
    ];
    let inspect = [
        gpu_verbs::ORDER_LIST,
        gpu_verbs::ORDER_READ,
        gpu_verbs::ORDER_BY_KEY,
        gpu_verbs::ORDER_STATUS,
    ];
    let reads = [
        gpu_verbs::ORDER_FOR_TICKET,
        gpu_verbs::ORDER_BOUND,
        gpu_verbs::RESULT_READ,
    ];
    let mut grant = |seat: &Seat, groups: &[&[Name]]| {
        let powers = groups.concat();
        v.grant(Holder::person(seat.person), None, &powers, reach.clone())
            .0
    };
    let auth = grant(
        &lead,
        &[
            &base,
            &inspect,
            &[gpu_verbs::ORDER_CANCEL, talk_powers::READ],
        ],
    );
    // Independent grants let a single missing read cut off a live task.
    let read_grants = reads.clone().map(|power| grant(&lead, &[&[power]]));
    let lead = Lead { seat: lead, auth };
    let no_cancel = Lead {
        auth: grant(&no_cancel, &[&base, &reads]),
        seat: no_cancel,
    };
    let partial = partial.map(|(seat, missing, label)| {
        let auth = grant(&seat, &[&base, &inspect]);
        let kept: Vec<_> = reads.iter().filter(|p| **p != missing).cloned().collect();
        grant(&seat, &[&kept]);
        (Lead { seat, auth }, label)
    });
    // The carrier and other lead have every read and cancel power at this place.
    grant(
        &carrier,
        &[
            &[
                powers::READ,
                task_verbs::GET,
                task_verbs::BRIEF,
                gpu_verbs::ORDER_PLACE_BOUND,
            ],
            &reads,
            &[gpu_verbs::ORDER_CANCEL],
        ],
    );
    grant(
        &other_lead,
        &[
            &[powers::READ, gpu_verbs::ORDER_AUTHORIZE],
            &reads,
            &[gpu_verbs::ORDER_CANCEL, gpu_verbs::ORDER_LIST],
        ],
    );
    // The authorized lead even holds those powers at the wrong place.
    let mut other_powers = reads.to_vec();
    other_powers.extend([
        powers::READ,
        gpu_verbs::ORDER_AUTHORIZE,
        gpu_verbs::ORDER_CANCEL,
    ]);
    v.give(
        Holder::person(lead.seat.person),
        None,
        &other_powers,
        Reach::At(other),
    );
    let peer_pub = v.host().gate().peer_signer().expect("peer signer").public();
    v.close();
    let machine = v.machine;
    std::fs::write(
        machine.keys().join(door::OWN_KEY_FILE),
        serde_json::to_vec(&peer_pub).unwrap(),
    )
    .unwrap();
    let machine_key = OwnKey::open(&machine.keys()).expect("open home machine key");
    let socket = machine.folder().join("door");
    let server_socket = socket.clone();
    let scope_for_server = scope.clone();

    thread::scope(|s| {
        let server = s.spawn(|| {
            let mut opening = machine.opening();
            let b = pack_build(&scope_for_server);
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = vec![talk::forms, tasks::forms, notes::forms, gpu::forms];
            proofs_host::open(opening).serve(&server_socket).unwrap();
        });
        let started = Instant::now();
        while UnixStream::connect(&socket).is_err() {
            assert!(!server.is_finished() && started.elapsed() < Duration::from_secs(20));
            thread::sleep(Duration::from_millis(10));
        }
        struct StopDoor(PathBuf);
        impl Drop for StopDoor {
            fn drop(&mut self) {
                let _ = door::ask(&self.0, "stop", &json!({}));
            }
        }
        let _stop = StopDoor(socket.clone());

        let lab = Lab {
            socket,
            place,
            other_place: other,
            machine: &machine,
            machine_id,
            machine_key,
            scope,
            room,
            lead,
            read_grants,
            no_cancel,
            partial,
            home: tempfile::tempdir().unwrap(),
            carrier,
            other_lead,
        };
        test(&lab);
    });
}

#[track_caller]
fn working(reply: &Value) {
    let task = &reply["result"];
    assert_eq!(task["resultType"], "complete", "{reply}");
    assert_eq!(task["status"], "working", "{reply}");
    for key in [
        "result",
        "error",
        "content",
        "structuredContent",
        "isError",
        "outcome",
    ] {
        assert!(
            task.get(key).is_none(),
            "working task exposed {key}: {reply}"
        );
    }
}

#[track_caller]
fn private(reply: &Value, machine: Id) {
    let raw = reply.to_string();
    for canary in [
        "SECRET_BUILDER_PROMPT_",
        "SECRET_TICKET_NEED_",
        "SECRET_WORKLOAD_SPEC_",
        "SECRET_OBJECTIVE_",
        "SECRET_COMPUTE_CREDITS",
        "SECRET_GPU_DEVICE_0",
        "SECRET_WORKER_MODEL_NAME",
        "SECRET_RAW_DELIVERABLE_BODY_CANARY",
        "SECRET_PARTIAL_RAW_BYTES",
        "777777",
        "job-end/",
        &machine.to_hex(),
    ] {
        assert!(!raw.contains(canary), "leaked {canary}: {reply}");
    }
}

#[track_caller]
fn ordinary(reply: &Value, is_error: bool) {
    assert!(reply["result"].get("taskId").is_none(), "{reply}");
    assert_eq!(reply["result"]["isError"], is_error, "{reply}");
}

#[track_caller]
fn cancelled(reply: Value) {
    let result = &reply["result"];
    assert_eq!(result["status"], "cancelled", "{reply}");
    assert!(result.get("result").is_none());
    assert!(result.get("error").is_none());
}

#[test]
fn ticket_until_verified_return() {
    with_lab(|lab| {
        let mut lead = lab.as_seat(&lab.lead.seat);
        let mut carrier = lab.as_seat(&lab.carrier);
        let ticket = lab.build_ticket(
            &lab.lead,
            "happy",
            Some(600_000),
            &["verdict.txt", "deliverable.md"],
        );
        let authorize = json!({"name":"gpu_order_authorize", "arguments":{"args":ticket,"call":"auth-happy-1"}});
        let start = lead.ask(1, "tools/call", authorize.clone(), true);
        working(&start);
        private(&start, lab.machine_id);
        let initial = &start["result"];
        let task = text(&initial["taskId"]);
        let created = text(&initial["createdAt"]);
        assert!(task.starts_with("v1.gpu-builder."));
        assert_eq!(initial["pollIntervalMs"], 5_000);
        assert_eq!(initial["ttlMs"], Value::Null);
        assert_eq!(initial["lastUpdatedAt"], created);

        let in_progress = |reply: &Value| {
            working(reply);
            private(reply, lab.machine_id);
            assert_eq!(reply["result"]["createdAt"], created, "{reply}");
        };
        let unplaced = |reply: Value| {
            in_progress(&reply);
            assert_eq!(reply["result"]["lastUpdatedAt"], created, "{reply}");
        };
        lab.machine.later(5_000);
        unplaced(lead.get(2, task));
        lead.close();
        let mut lead = lab.as_seat(&lab.lead.seat);
        lab.machine.later(7_000);
        unplaced(lead.get(3, task));
        let replay = lead.ask(4, "tools/call", authorize.clone(), true);
        assert_eq!(replay["result"]["taskId"], task);
        unplaced(replay);
        assert_eq!(lab.owner_order_count(), 0);

        let params = json!({"place":lab.place,"verb":"setting.read","args":"talk.lead.defaults"});
        let settings = door::ask(&lab.socket, "call", &params).unwrap();
        assert_eq!(settings["result"]["answer"], "done");
        let mut defaults = settings["result"]["output"]["value"].clone();
        defaults["Map"]["mcp"]["Map"]["poll_ms"] = json!({"Int":2_500});
        lab.owner(
            "setting.set",
            json!({"key":"talk.lead.defaults","place":"Vault","value":defaults}),
        );

        let redemption = gpu_forms::Redemption {
            ticket: ticket.ticket,
            request: ticket.target.request,
            expected: Some(ticket.clone()),
        };
        let place = json!({"name":"gpu_order_place_bound","arguments":{"args":redemption}});
        let placed = carrier.ask(10, "tools/call", place, true);
        ordinary(&placed, false);
        let order_hex = text(&placed["result"]["structuredContent"]["output"]["order"]);
        let order =
            proofs_host::program::read(&placed["result"]["structuredContent"]["output"]["order"]);
        assert_eq!(lab.owner_order_count(), 1);
        let replay = lead.ask(101, "tools/call", authorize, true);
        in_progress(&replay);
        assert_eq!(replay["result"]["taskId"], task);
        assert_eq!(lab.owner_order_count(), 1);

        lab.scope.tell(lab.machine_id, |facts| facts.ready = false);
        lab.schedule();
        let seen = lab.owner_read_order(order);
        let gpu_forms::OrderState::Open { blocked, .. } = &seen.state.state else {
            panic!("expected an open order, got {:?}", seen.state.state);
        };
        assert!(
            blocked.iter().any(
                |b| b.word == gpu_words::MACHINE_NOT_READY && b.machine == Some(lab.machine_id)
            )
        );
        assert!(seen.placements.is_empty());
        let stalled = lead.get(11, task);
        in_progress(&stalled);
        assert_eq!(stalled["result"]["pollIntervalMs"], 2_500);

        lab.scope.tell(lab.machine_id, |facts| facts.ready = true);
        lab.machine.later(2_000);
        lab.schedule();
        let placed = lead.get(12, task);
        in_progress(&placed);
        assert!(text(&placed["result"]["lastUpdatedAt"]) >= created);
        lab.machine.later(2_000);
        lab.serve_pass();
        in_progress(&lead.get(13, task));
        let attempt = lab.owner_read_order(order).placements[0].1.key;
        let outputs = lab.scope.ended(
            lab.machine_id,
            attempt,
            laboratory::end(gpu_words::EXITED, Some(0), 4_500),
            &[
                ("verdict.txt", b"PASS verified return\n"),
                (
                    "deliverable.md",
                    b"SECRET_RAW_DELIVERABLE_BODY_CANARY\nline2",
                ),
            ],
        );
        lab.machine.later(5_000);
        lab.schedule();
        assert_eq!(
            lab.owner_read_order(order).state.state,
            gpu_forms::OrderState::Done
        );

        // A finished attempt and an observed cost are both short of a published result.
        in_progress(&lead.get(14, task));
        lab.observe_attempt(order, &ticket, outputs, "ev-happy-1");
        in_progress(&lead.get(15, task));
        let published = lab.finish_order(order, "PASS verified return");
        let completed = lead.get(16, task);
        private(&completed, lab.machine_id);
        let result = &completed["result"];
        assert!(result.get("error").is_none());
        let updated = text(&result["lastUpdatedAt"]);
        shows!(result, {
            "resultType": "complete", "status": "completed", "createdAt": created,
            "result": {"isError": false}
        });
        let content = &result["result"]["structuredContent"];
        shows!(content, {
            "ticket": ticket.ticket.to_hex(), "order": order_hex,
            "result": published.handle.to_hex(), "report": published.report.to_hex(),
            "state": "Done", "verdict": "PASS verified return", "passed": true, "partial": false,
            "exit": 0, "delivery": "due", "unread": true
        });
        assert_eq!(content["outputs"].as_array().unwrap().len(), 2);

        lab.machine.later(30_000);
        lead.close();
        let mut lead = lab.as_seat(&lab.lead.seat);
        let restarted = lead.get(17, task);
        assert_eq!(restarted["result"]["status"], "completed");
        assert_eq!(restarted["result"]["createdAt"], created);
        assert_eq!(restarted["result"]["lastUpdatedAt"], updated);
        let key = Some(&lab.lead.seat.key);
        let live: gpu_forms::ResultSeen =
            lab.raw(key, gpu_verbs::RESULT_READ, &gpu_forms::OrderRef { order });
        assert!(live.unread, "polling acknowledged the report");
        assert_eq!(live.costs.len(), 1);
        assert_eq!(live.order.attempts.len(), 1);
        let room: talk::forms::RoomPage = lab.raw(
            key,
            talk::verbs::READ_ROOM,
            &talk::forms::ReadRoomArgs {
                room: lab.room,
                after: None,
                rows: Some(16),
                order: None,
                limit: None,
            },
        );
        assert!(room.turns.is_empty(), "polling posted to the room");

        let ticket = lab.build_ticket(
            &lab.lead,
            "nonzero",
            Some(600_000),
            &["verdict.txt", "partial.out"],
        );
        let request =
            json!({"name":"gpu.order.authorize","arguments":{"args":ticket,"call":"auth-nz-1"}});
        let created = lead.ask(20, "tools/call", request, true);
        working(&created);
        let task = text(&created["result"]["taskId"]);
        let order = lab.launch(&ticket);
        let attempt = lab.owner_read_order(order).placements[0].1.key;
        let outputs = lab.scope.ended(
            lab.machine_id,
            attempt,
            laboratory::end(gpu_words::EXITED, Some(7), 2_000),
            &[("partial.out", b"SECRET_PARTIAL_RAW_BYTES")],
        );
        lab.schedule();
        working(&lead.get(21, task));
        lab.observe_attempt(order, &ticket, outputs, "ev-nz-1");
        let record = lab.finish_order(order, gpu_words::EXITED.as_str());
        let completed = lead.get(22, task);
        private(&completed, lab.machine_id);
        let result = &completed["result"];
        assert!(result.get("error").is_none());
        shows!(result, {"status":"completed", "result":{"isError":true}});
        let content = &result["result"]["structuredContent"];
        shows!(content, {
            "result": record.handle.to_hex(), "report": record.report.to_hex(),
            "state": "GivenUp", "why": "gpu.exited", "verdict": "gpu.exited",
            "passed": false, "partial": true, "exit": 7
        });
        assert_eq!(content["outputs"][0]["name"], "partial.out");

        let failed = |reply: Value| {
            private(&reply, lab.machine_id);
            let result = &reply["result"];
            assert_eq!(result["status"], "failed");
            assert!(result.get("result").is_none());
            assert_eq!(result["error"]["code"], -32603);
        };
        let ticket = lab.build_ticket(&lab.lead, "no-machine", None, &["verdict.txt"]);
        let task = lead.authorize(30, &ticket);
        lab.place_bound(&ticket);
        lab.scope.tell(lab.machine_id, |facts| facts.ready = false);
        lab.schedule();
        failed(lead.get(31, &task));

        lab.scope.tell(lab.machine_id, |facts| facts.ready = true);
        let ticket = lab.ticket(&lab.lead, "unconfirmed");
        let task = lead.authorize(40, &ticket);
        let order = lab.launch(&ticket);
        let key = lab.owner_read_order(order).placements[0].1.key;
        lab.scope
            .known()
            .runs
            .remove(&(lab.machine_id, key))
            .unwrap();
        lab.serve_pass();
        let unknown = lead.get(41, &task);
        working(&unknown);
        private(&unknown, lab.machine_id);

        lab.machine
            .later(gpu::declaration::defaults::WRITE_OFF_WAIT_MS as u64 + 5_000);
        let _: gpu_forms::OrderOutcome = lab.raw(
            None,
            gpu_verbs::ATTEMPT_WRITE_OFF,
            &gpu_forms::AttemptRef { order, n: 1 },
        );
        failed(lead.get(42, &task));
    });
}

#[test]
fn only_the_lead_can_poll_or_stop() {
    with_lab(|lab| {
        let mut lead = lab.as_seat(&lab.lead.seat);
        let mut wrong_place = lab.open(Some(&lab.lead.seat), lab.other_place);
        let mut no_cancel = lab.as_seat(&lab.no_cancel.seat);
        let mut carrier = lab.as_seat(&lab.carrier);
        let mut other = lab.as_seat(&lab.other_lead);
        let mut owner = lab.open(None, lab.place);

        let authorize = |args: Value| json!({"name":"gpu_order_authorize","arguments":args});
        for (i, (partial, label)) in lab.partial.iter().enumerate() {
            let ticket = lab.ticket(partial, label);
            let mut pipe = lab.as_seat(&partial.seat);
            let reply = pipe.ask(
                i as i64 + 1,
                "tools/call",
                authorize(json!({"args":ticket})),
                true,
            );
            ordinary(&reply, false);
            assert_eq!(
                reply["result"]["structuredContent"]["output"],
                ticket.ticket.to_hex()
            );
        }

        let mut ticket = lab.ticket(&lab.lead, "no-ext");
        ordinary(
            &lead.ask(8, "tools/call", authorize(json!({"args":ticket})), false),
            false,
        );
        ticket.prompt = "CONFLICTING_PROMPT".into();
        ordinary(
            &lead.ask(9, "tools/call", authorize(json!({"args":ticket})), true),
            true,
        );
        let ticket = lab.ticket(&lab.lead, "override-place");
        let params = authorize(json!({"args":ticket,"place":lab.place}));
        let overridden = wrong_place.ask(10, "tools/call", params, true);
        assert!(overridden["result"].get("taskId").is_none());

        let ticket = lab.ticket(&lab.lead, "stop-open");
        let params = authorize(json!({"args":ticket,"call":"stop-open-1"}));
        let reply = lead.ask(20, "tools/call", params, true);
        working(&reply);
        let task = text(&reply["result"]["taskId"]);

        let methods = |key: &str| {
            [
                ("tasks/get", json!({})),
                (
                    "tasks/update",
                    json!({"inputResponses":{(key):{"action":"accept"}}}),
                ),
                ("tasks/cancel", json!({})),
            ]
        };
        for (method, extra) in methods("a") {
            let real = lead.ask(21, method, with(&extra, json!({"taskId":task})), false);
            let bogus = lead.ask(
                22,
                method,
                with(&extra, json!({"taskId":"not-a-task-id"})),
                false,
            );
            assert_eq!(real["error"]["code"], -32021, "{method}: {real}");
            assert_eq!(real["error"], bogus["error"], "{method}");
        }
        let missing = lead.get(23, "bogus")["error"].take();
        assert_eq!(missing["code"], -32602);
        let count = lab.owner_order_count();
        assert_eq!(lead.cancel(24, task)["error"]["code"], -32602);
        assert_eq!(lab.owner_order_count(), count);

        let mut isolated = |id| {
            for (who, pipe) in [
                ("carrier", &mut carrier),
                ("other lead", &mut other),
                ("unkeyed owner", &mut owner),
                ("wrong place", &mut wrong_place),
            ] {
                for (method, extra) in methods("k") {
                    let params = with(&extra, json!({"taskId":task}));
                    let reply = pipe.ask(id, method, params, true);
                    assert_eq!(reply["error"], missing, "{who} {method}: {reply}");
                }
            }
        };
        isolated(25);
        let order = lab.place_bound(&ticket);
        assert_eq!(lab.owner_order_count(), count + 1);
        isolated(26);
        assert!(matches!(
            lab.owner_read_order(order).state.state,
            gpu_forms::OrderState::Open { .. }
        ));

        let mut tampered = task.to_owned();
        let last = tampered.pop().unwrap();
        tampered.push(if last == '0' { '1' } else { '0' });
        assert_eq!(lead.get(27, &tampered)["error"], missing);
        let input = json!({"taskId":task, "inputResponses":{"k":{"action":"accept"}}});
        let unsolicited = lead.ask(28, "tasks/update", input, true);
        assert_eq!(unsolicited["error"]["code"], -32602);
        assert_ne!(unsolicited["error"], missing);

        assert_eq!(
            lead.cancel(29, task)["result"],
            json!({"resultType":"complete"})
        );
        cancelled(lead.get(30, task));
        assert_eq!(lead.cancel(31, task)["error"]["code"], -32602);
        assert_eq!(lab.owner_order_count(), count + 1);

        // Stopping a running attempt is not cancellation until the scope confirms the end.
        let ticket = lab.ticket(&lab.lead, "stop-running");
        let task = lead.authorize(40, &ticket);
        let order = lab.launch(&ticket);
        assert_eq!(
            lead.cancel(41, &task)["result"],
            json!({"resultType":"complete"})
        );
        working(&lead.get(42, &task));
        lab.serve_pass();
        working(&lead.get(421, &task));
        lab.schedule();
        assert_eq!(
            lab.owner_read_order(order).state.state,
            gpu_forms::OrderState::Cancelled
        );
        cancelled(lead.get(43, &task));

        let ticket = lab.ticket(&lab.no_cancel, "no-cancel-grant");
        let task = no_cancel.authorize(50, &ticket);
        let order = lab.place_bound(&ticket);
        working(&no_cancel.get(51, &task));
        assert_eq!(no_cancel.cancel(52, &task)["error"]["code"], -32602);
        assert!(matches!(
            lab.owner_read_order(order).state.state,
            gpu_forms::OrderState::Open { .. }
        ));

        let ticket = lab.ticket(&lab.lead, "revoke-reads");
        let task = lead.authorize(60, &ticket);
        lab.place_bound(&ticket);
        working(&lead.get(61, &task));
        let [for_ticket, bound, result] = lab.read_grants;
        let revoke = |id: Id| lab.owner("grant.take_back", json!({"grant":id.to_hex()}));
        revoke(result);
        assert_eq!(lead.get(62, &task)["error"], missing);
        assert_eq!(lead.cancel(63, &task)["error"], missing);
        revoke(bound);
        revoke(for_ticket);
        assert_eq!(lead.get(64, &task)["error"], missing);
    });
}
