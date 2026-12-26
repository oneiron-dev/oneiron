//! End-to-end integration tests for MCP `io.modelcontextprotocol/tasks` wrapping a proved lead's
//! bound builder authorization (`gpu.order.authorize`) against the real linked `oneiron` binary
//! and Gate door in disposable homes.

use core_gate::core_body::part_a::scope;
use core_gate::core_body::part_b::{grant, people};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach, pack_holder, powers};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SettingPlace, Value as SettingValue};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{BlobHash, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use host_node::door::{self, OwnKey};
use host_node::hook;
use pack_gpu_jobs::{
    self as gpu, forms as gpu_forms, jobs as gpu_jobs, keys as gpu_keys, ports as gpu_ports,
    scope_bounds, verbs as gpu_verbs, words as gpu_words,
};
use pack_notes as notes;
use pack_talk::{self as talk, powers as talk_powers};
use pack_tasks::{self as tasks, forms as task_forms, verbs as task_verbs};
use proofs_host::{Build, Machine, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const REVISION: &str = "2026-07-28";
const TASKS_EXT: &str = "io.modelcontextprotocol/tasks";
const SCOPE_PACK: Name = Name::new("testscope");

fn tid(tag: &str) -> Id {
    Id::of(Purpose::new("mcp.builder_task.test"), &[tag.as_bytes()])
}

fn work_place() -> Place {
    Place {
        relationship: Axis::One(tid("work-rel")),
        ..Place::whole_world(tid("work-world"))
    }
}

fn other_place() -> Place {
    Place {
        relationship: Axis::One(tid("other-rel")),
        ..Place::whole_world(tid("other-world"))
    }
}

fn postcard_bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

// ---- Deterministic in-memory CPU scope filler (same publication fixture as seat_one_result_and_home_cost) ----

#[derive(Clone)]
struct ScopeStateMap {
    machine: Option<Id>,
    ready: bool,
    entries: BTreeMap<Id, Entry>,
}

impl Default for ScopeStateMap {
    fn default() -> Self {
        Self {
            machine: None,
            ready: true,
            entries: BTreeMap::new(),
        }
    }
}

#[derive(Clone)]
enum Entry {
    Running {
        cutoff_at: Option<Moment>,
    },
    Ended {
        end: gpu_forms::End,
        outputs: Vec<gpu_forms::ScopeOutput>,
        payloads: BTreeMap<String, Vec<u8>>,
    },
}

#[derive(Clone, Default)]
struct FakeScope {
    shared: Arc<Mutex<ScopeStateMap>>,
}

impl FakeScope {
    fn set_machine(&self, machine: Id) {
        self.shared.lock().unwrap().machine = Some(machine);
    }

    fn set_ready(&self, ready: bool) {
        self.shared.lock().unwrap().ready = ready;
    }

    fn drop_entry(&self, key: Id) {
        self.shared.lock().unwrap().entries.remove(&key);
    }

    fn finish_with(
        &self,
        key: Id,
        end: gpu_forms::End,
        outputs: Vec<(String, Vec<u8>)>,
    ) -> Vec<gpu_forms::ScopeOutput> {
        let mut meta = Vec::new();
        let mut payloads = BTreeMap::new();
        for (name, data) in outputs {
            meta.push(gpu_forms::ScopeOutput {
                name: name.clone(),
                hash: BlobHash(file_hash(&data)),
                bytes: data.len() as u64,
            });
            payloads.insert(name, data);
        }
        self.shared.lock().unwrap().entries.insert(
            key,
            Entry::Ended {
                end,
                outputs: meta.clone(),
                payloads,
            },
        );
        meta
    }

    fn declaration() -> Declaration {
        let entry = |op: &str| Name::parse(&format!("testscope.{op}")).unwrap();
        let fx = Name::new("testscope.run");
        let mut d = Declaration::new(SCOPE_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: fx.clone(),
            guarded: false,
        }];
        d.ports_filled = vec![gpu_ports::SCOPE];
        d.verbs = vec![
            VerbDecl::read(
                entry("describe"),
                gpu_forms::names::NOTHING,
                gpu_forms::names::SCOPE_FACTS,
            )
            .filling(gpu_ports::SCOPE, gpu_ports::SCOPE_DESCRIBE),
            VerbDecl::write(
                entry("launch"),
                gpu_forms::names::SCOPE_LAUNCH,
                gpu_forms::names::SCOPE_STATE,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[fx.clone()],
            )
            .filling(gpu_ports::SCOPE, gpu_ports::SCOPE_LAUNCH),
            VerbDecl::write(
                entry("stop"),
                gpu_forms::names::SCOPE_KEY,
                gpu_forms::names::SCOPE_STATE,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[fx.clone()],
            )
            .filling(gpu_ports::SCOPE, gpu_ports::SCOPE_STOP),
            VerbDecl::read(
                entry("look_up"),
                gpu_forms::names::SCOPE_KEY,
                gpu_forms::names::SCOPE_STATE,
            )
            .filling(gpu_ports::SCOPE, gpu_ports::SCOPE_LOOK_UP),
            VerbDecl::read(
                entry("output"),
                gpu_forms::names::SCOPE_OUTPUT_ASK,
                gpu_forms::names::SCOPE_OUTPUT_BYTES,
            )
            .filling(gpu_ports::SCOPE, gpu_ports::SCOPE_OUTPUT),
            VerbDecl::write(
                entry("signal"),
                gpu_forms::names::SCOPE_SIGNAL,
                gpu_forms::names::SCOPE_STATE,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[fx.clone()],
            )
            .filling(gpu_ports::SCOPE, gpu_ports::SCOPE_SIGNAL),
            VerbDecl::write(
                entry("forget"),
                gpu_forms::names::SCOPE_KEY,
                gpu_forms::names::SCOPE_STATE,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[fx],
            )
            .filling(gpu_ports::SCOPE, gpu_ports::SCOPE_FORGET),
        ];
        d.grant_asked.powers = [
            "describe", "launch", "stop", "look_up", "output", "signal", "forget",
        ]
        .into_iter()
        .map(entry)
        .collect();
        d
    }
}

impl CompiledBody for FakeScope {
    fn pin(&self) -> Pin {
        Self::declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(gpu_words::INPUT_UNREADABLE, "bad scope frame"))?;
        let mut guard = self.shared.lock().unwrap();
        let out = match name.as_str() {
            "testscope.describe" => {
                let mut running = Vec::new();
                let mut ended = Vec::new();
                for (key, entry) in &guard.entries {
                    match entry {
                        Entry::Running { cutoff_at } => running.push(gpu_forms::RunningHere {
                            key: *key,
                            cutoff_at: *cutoff_at,
                        }),
                        Entry::Ended { .. } => ended.push(*key),
                    }
                }
                let facts = gpu_forms::ScopeFacts {
                    machine: guard.machine.unwrap_or_else(|| tid("machine")),
                    scopes: vec![Name::new("test.cpu")],
                    bounds: gpu_forms::REQUIRE_DEFAULT
                        .iter()
                        .chain(scope_bounds::MINIMUM_CONTRACT)
                        .cloned()
                        .collect(),
                    tools: Vec::new(),
                    warm: Vec::new(),
                    devices: vec![gpu_forms::DeviceFacts {
                        id: "SECRET_GPU_DEVICE_0".into(),
                        kind: Name::new("gpu"),
                        memory_mib: 24_576,
                        features: Vec::new(),
                        held_by: None,
                        busy_until: None,
                    }],
                    threads_total: 8,
                    threads_free: 8,
                    memory_total_mib: 16_384,
                    memory_free_mib: 16_384,
                    disk_free_mib: 65_536,
                    running,
                    ended,
                    ready: guard.ready,
                    drained_since: None,
                };
                postcard_bytes(&facts)
            }
            "testscope.launch" => {
                let launch: gpu_forms::ScopeLaunch = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(gpu_words::INPUT_UNREADABLE, "bad launch"))?;
                guard.entries.insert(
                    launch.key,
                    Entry::Running {
                        cutoff_at: launch.cutoff_at,
                    },
                );
                postcard_bytes(&gpu_forms::ScopeState::Running {
                    cutoff_at: launch.cutoff_at,
                })
            }
            "testscope.stop" => {
                let gpu_forms::ScopeKey { key } = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(gpu_words::INPUT_UNREADABLE, "bad stop"))?;
                let state = match guard.entries.get_mut(&key) {
                    Some(Entry::Ended { end, outputs, .. }) => gpu_forms::ScopeState::Ended {
                        end: end.clone(),
                        outputs: outputs.clone(),
                    },
                    Some(slot @ Entry::Running { .. }) => {
                        let end = gpu_forms::End {
                            cause: gpu_words::STOPPED,
                            occupied_ms: 1_500,
                            exit: None,
                            checkpoint: None,
                        };
                        *slot = Entry::Ended {
                            end: end.clone(),
                            outputs: Vec::new(),
                            payloads: BTreeMap::new(),
                        };
                        gpu_forms::ScopeState::Ended {
                            end,
                            outputs: Vec::new(),
                        }
                    }
                    None => gpu_forms::ScopeState::NotKnown,
                };
                postcard_bytes(&state)
            }
            "testscope.look_up" => {
                let gpu_forms::ScopeKey { key } = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(gpu_words::INPUT_UNREADABLE, "bad look_up"))?;
                let state = match guard.entries.get(&key) {
                    Some(Entry::Running { cutoff_at }) => gpu_forms::ScopeState::Running {
                        cutoff_at: *cutoff_at,
                    },
                    Some(Entry::Ended { end, outputs, .. }) => gpu_forms::ScopeState::Ended {
                        end: end.clone(),
                        outputs: outputs.clone(),
                    },
                    None => gpu_forms::ScopeState::NotKnown,
                };
                postcard_bytes(&state)
            }
            "testscope.output" => {
                let ask: gpu_forms::ScopeOutputAsk = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(gpu_words::INPUT_UNREADABLE, "bad output ask"))?;
                let data = match guard.entries.get(&ask.key) {
                    Some(Entry::Ended { payloads, .. }) => payloads.get(&ask.name).cloned(),
                    _ => None,
                };
                match data {
                    Some(bytes) => {
                        let start = ask.from as usize;
                        let end = (ask.from + ask.len) as usize;
                        if end <= bytes.len() {
                            bytes[start..end].to_vec()
                        } else {
                            return Err(Refusal::new(gpu_words::OUTPUT_GONE, "short output"));
                        }
                    }
                    None => return Err(Refusal::new(gpu_words::OUTPUT_GONE, "output gone")),
                }
            }
            "testscope.signal" => {
                let gpu_forms::ScopeSignal { key, .. } = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(gpu_words::INPUT_UNREADABLE, "bad signal"))?;
                let state = match guard.entries.get(&key) {
                    Some(Entry::Running { cutoff_at }) => gpu_forms::ScopeState::Running {
                        cutoff_at: *cutoff_at,
                    },
                    Some(Entry::Ended { end, outputs, .. }) => gpu_forms::ScopeState::Ended {
                        end: end.clone(),
                        outputs: outputs.clone(),
                    },
                    None => gpu_forms::ScopeState::NotKnown,
                };
                postcard_bytes(&state)
            }
            "testscope.forget" => postcard_bytes(&gpu_forms::ScopeState::NotKnown),
            _ => {
                return Err(Refusal::new(
                    gpu_words::NO_SUCH_ENTRY,
                    "unknown scope entry",
                ));
            }
        };
        Ok(Answer {
            output: out,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn pack_build(scope: &FakeScope) -> Build {
    Build::default()
        .with_pack(talk::declaration(), talk::body())
        .with_pack(tasks::declaration(), tasks::body())
        .with_pack(notes::declaration(), notes::body())
        .with_pack(gpu::declaration(), gpu::body())
        .with_pack(FakeScope::declaration(), scope.clone())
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

fn owner_move<T: Serialize>(v: &mut Vault, verb: Name, args: &T, place: Place) -> Vec<u8> {
    let input = ActInput {
        place: Some(place),
        args: postcard_bytes(args),
        ..Default::default()
    };
    done(v.owner_frame(verb.clone(), input, place), &verb).0
}

fn make_room(v: &mut Vault, place: Place, members: &[Id]) -> Id {
    let room: Id = decode(&owner_move(v, scope::MAKE_ROOM, &scope::Nothing, place));
    for &who in members {
        let add = scope::RoomAdd {
            room,
            who,
            history: scope::History::Full,
            role: None,
        };
        owner_move(v, scope::ADD_TO_ROOM, &add, place);
    }
    room
}

fn grant_id_of(v: &mut Vault, person: Id, power: Name, place: Place) -> Id {
    let shown: grant::Shown = v.owner(grant::SHOW, &(), place);
    shown
        .grants
        .into_iter()
        .find(|(g, _)| {
            g.holder == Holder::person(person)
                && g.reach == Reach::At(place)
                && g.powers.contains(&power)
        })
        .expect("grant exists")
        .0
        .id
        .0
}

struct McpPipe {
    child: Child,
    out: BufReader<ChildStdout>,
}

impl McpPipe {
    fn start(socket: &Path, key_folder: Option<&Path>, place: &Place, home: &Path) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        if let Some(folder) = key_folder {
            cmd.arg("--as").arg(folder);
        }
        cmd.args(["mcp", "--door"])
            .arg(socket)
            .arg("--place")
            .arg(json!(place).to_string())
            .env("HOME", home)
            .env_remove(hook::AS_VAR)
            .env_remove(hook::PLACE_VAR)
            .env_remove(hook::SESSION_VAR)
            .env_remove(hook::ROOM_VAR)
            .env_remove(hook::TABLE_VAR)
            .env_remove(door::DOOR_VAR)
            .env_remove(host_mcp::BUDGET_VAR)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().expect("spawn oneiron mcp");
        let out = BufReader::new(child.stdout.take().unwrap());
        Self { child, out }
    }

    fn ask(&mut self, request: &Value) -> Value {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        let n = self.out.read_line(&mut line).unwrap();
        assert!(
            n > 0,
            "oneiron mcp closed stdout before answering {request}"
        );
        serde_json::from_str(line.trim_end()).unwrap_or_else(|e| panic!("invalid JSON {e}: {line}"))
    }
}

impl Drop for McpPipe {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

fn july(id: u64, method: &str, mut params: Value, with_tasks: bool) -> Value {
    let caps = if with_tasks {
        json!({"extensions": {TASKS_EXT: {}}})
    } else {
        json!({})
    };
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": REVISION,
        "io.modelcontextprotocol/clientCapabilities": caps,
    });
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn door_as_raw<A: Serialize, O: DeserializeOwned>(
    socket: &Path,
    key: &OwnKey,
    place: &Place,
    verb: &str,
    args: &A,
) -> O {
    let raw = postcard_bytes(args);
    let params = json!({
        "verb": verb,
        "place": place,
        "args_raw": hex::encode(&raw),
    });
    let (reply, _) = door::call_as(socket, key, &params.to_string()).unwrap();
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    let out_raw = reply["result"]["output_raw"].as_str().unwrap();
    decode(&hex::decode_vec(out_raw).unwrap())
}

fn door_owner_raw<A: Serialize, O: DeserializeOwned>(
    socket: &Path,
    place: &Place,
    verb: &str,
    args: &A,
) -> O {
    let raw = postcard_bytes(args);
    let params = json!({
        "verb": verb,
        "place": place,
        "args_raw": hex::encode(&raw),
    });
    let reply = door::ask_raw(socket, "call", &params.to_string()).unwrap();
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    let out_raw = reply["result"]["output_raw"].as_str().unwrap();
    decode(&hex::decode_vec(out_raw).unwrap())
}

fn door_owner_json(socket: &Path, place: Option<&Place>, verb: &str, args: Value) -> Value {
    let mut params = json!({"verb": verb, "args": args});
    if let Some(p) = place {
        params["place"] = json!(p);
    }
    let reply = door::ask_raw(socket, "call", &params.to_string()).unwrap();
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    reply["result"]["output"].clone()
}

struct Lab<'a> {
    socket: PathBuf,
    place: Place,
    other_place: Place,
    machine: &'a Machine,
    machine_id: Id,
    machine_key: OwnKey,
    scope: FakeScope,
    room: Id,
    lead: Seat,
    lead_auth_grant: Id,
    lead_for_ticket_grant: Id,
    lead_bound_grant: Id,
    lead_result_grant: Id,
    lead_no_cancel: Seat,
    lead_no_cancel_grant: Id,
    lead_missing_result_read: Seat,
    lead_missing_result_grant: Id,
    lead_missing_bound_read: Seat,
    lead_missing_bound_grant: Id,
    lead_missing_ticket_read: Seat,
    lead_missing_ticket_grant: Id,
    carrier: Seat,
    other_lead: Seat,
}

impl Lab<'_> {
    fn build_ticket(
        &self,
        lead: &Seat,
        lead_grant: Id,
        label: &str,
        wait_ms: Option<u64>,
        outputs: Vec<String>,
    ) -> gpu_forms::JobTicket {
        let now = self.machine.now();
        let wait = match wait_ms {
            Some(ms) => gpu_forms::Wait::Until(Moment(now + ms)),
            None => gpu_forms::Wait::No,
        };
        let deadline = Moment(now + wait_ms.unwrap_or(0) + 3_600_000);
        let mut create = task_forms::CreateArgs::line(&format!("Builder work {label}"));
        create.brief.objective = format!("SECRET_OBJECTIVE_{label}");
        let created: task_forms::Created = door_owner_raw(
            &self.socket,
            &self.place,
            task_verbs::CREATE.as_str(),
            &create,
        );
        let _: task_forms::Dispatched = door_as_raw(
            &self.socket,
            &lead.key,
            &self.place,
            task_verbs::DISPATCH.as_str(),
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
        let params = json!({
            "verb": task_verbs::GET.as_str(),
            "place": self.place,
            "args_raw": hex::encode(&postcard_bytes(&query)),
        });
        let (get_reply, _) = door::call_as(&self.socket, &lead.key, &params.to_string()).unwrap();
        assert_eq!(get_reply["result"]["answer"], "done", "{get_reply}");
        let get_bytes =
            hex::decode_vec(get_reply["result"]["output_raw"].as_str().unwrap()).unwrap();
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
            outputs,
            retry_safe: false,
            resumable: false,
        };
        let gpu_forms::WorkloadRef { workload } = door_as_raw(
            &self.socket,
            &lead.key,
            &self.place,
            gpu_verbs::WORKLOAD_PIN.as_str(),
            &pin,
        );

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
        let notes::forms::Created { note: request, .. } = door_as_raw(
            &self.socket,
            &lead.key,
            &self.place,
            notes::verbs::CREATE.as_str(),
            &note_args,
        );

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
        let outcome: gpu_forms::OrderOutcome = door_as_raw(
            &self.socket,
            &self.carrier.key,
            &self.place,
            gpu_verbs::ORDER_PLACE_BOUND.as_str(),
            &gpu_forms::Redemption {
                ticket: ticket.ticket,
                request: ticket.target.request,
                expected: Some(ticket.clone()),
            },
        );
        outcome.order
    }

    fn serve_pass(&self) {
        let _: gpu_forms::PassReport = door_owner_raw(
            &self.socket,
            &self.place,
            gpu_jobs::LOOP_SERVE.as_str(),
            &(),
        );
    }

    fn place_pass(&self) {
        let _: gpu_forms::PassReport = door_owner_raw(
            &self.socket,
            &self.place,
            gpu_jobs::LOOP_PLACE.as_str(),
            &(),
        );
    }

    fn owner_read_order(&self, order: Id) -> gpu_forms::OrderSeen {
        door_owner_raw(
            &self.socket,
            &self.place,
            gpu_verbs::ORDER_READ.as_str(),
            &gpu_forms::OrderRef { order },
        )
    }

    fn owner_order_count(&self) -> usize {
        let list: Vec<gpu_forms::OrderRef> = door_owner_raw(
            &self.socket,
            &self.place,
            gpu_verbs::ORDER_LIST.as_str(),
            &(),
        );
        list.len()
    }

    fn observe_attempt(
        &self,
        order: Id,
        ticket: &gpu_forms::JobTicket,
        n: u16,
        outputs: Vec<gpu_forms::ScopeOutput>,
        evidence_tag: &str,
    ) -> gpu_forms::Cost {
        let seen = self.owner_read_order(order);
        let pl = seen
            .placements
            .iter()
            .find(|(m, _)| *m == n)
            .expect("placement")
            .1
            .clone();
        let att = seen
            .attempts
            .iter()
            .find(|(m, _)| *m == n)
            .expect("attempt")
            .1
            .clone();
        let end = att.end.clone().expect("ended attempt");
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
        door_as_raw(
            &self.socket,
            &self.machine_key,
            &self.place,
            gpu_verbs::RESULT_OBSERVE.as_str(),
            &ev,
        )
    }

    fn finish_order(&self, order: Id, last: Option<u16>, verdict: &str) -> gpu_forms::ResultRecord {
        door_as_raw(
            &self.socket,
            &self.machine_key,
            &self.place,
            gpu_verbs::RESULT_FINISH.as_str(),
            &gpu_forms::Finish {
                order,
                last,
                verdict: verdict.into(),
            },
        )
    }
}

fn with_lab(test: impl FnOnce(&Lab<'_>)) {
    let scope = FakeScope::default();
    let mut v = Vault::open(pack_build(&scope));
    v.install(&talk::declaration());
    v.install(&tasks::declaration());
    v.install(&notes::declaration());
    v.install(&gpu::declaration());
    v.install(&FakeScope::declaration());
    v.never_ask_for_reversible_work();

    let machine_id = v.this_machine().id;
    scope.set_machine(machine_id);

    done(
        v.set_signed_at(
            None,
            gpu_keys::SCOPE_FILLED_BY,
            SettingPlace::Machine(machine_id),
            SettingValue::Text(SCOPE_PACK.as_str().into()),
        ),
        &Name::new("setting.set"),
    );
    done(
        v.set_signed_at(
            None,
            gpu_keys::MACHINE_EXECUTION,
            SettingPlace::Machine(machine_id),
            SettingValue::Name(Name::new("on")),
        ),
        &Name::new("setting.set"),
    );
    // Keep GPU scheduling loops strictly under test control so background door ticks never race
    // state transitions or create `gpu.offer` at the vault log place.
    let manual_cadence = Trigger::Every {
        period_ms: gpu::declaration::defaults::LOOP_EVERY_MS,
        first: Some(Moment(1_000_000_000_000)),
    }
    .to_value();
    for key in [gpu_keys::LOOP_PLACE_EVERY, gpu_keys::LOOP_SERVE_EVERY] {
        done(
            v.set_signed_at(None, key, SettingPlace::Vault, manual_cadence.clone()),
            &Name::new("setting.set"),
        );
    }

    let place = work_place();
    let other = other_place();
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

    let root = v.machine.folder().to_path_buf();
    let lead = invite_and_enrol(&mut v, root.join("lead"), "Lead", place);
    let lead_no_cancel = invite_and_enrol(&mut v, root.join("lead-nc"), "LeadNoCancel", place);
    let lead_missing_result_read =
        invite_and_enrol(&mut v, root.join("lead-no-res"), "LeadNoResultRead", place);
    let lead_missing_bound_read =
        invite_and_enrol(&mut v, root.join("lead-no-bnd"), "LeadNoBoundRead", place);
    let lead_missing_ticket_read =
        invite_and_enrol(&mut v, root.join("lead-no-tkt"), "LeadNoTicketRead", place);
    let carrier = invite_and_enrol(&mut v, root.join("carrier"), "Carrier", place);
    let other_lead = invite_and_enrol(&mut v, root.join("other-lead"), "OtherLead", place);

    let room = make_room(
        &mut v,
        place,
        &[
            lead.person,
            lead_no_cancel.person,
            lead_missing_result_read.person,
            lead_missing_bound_read.person,
            lead_missing_ticket_read.person,
            carrier.person,
            other_lead.person,
        ],
    );

    // Lead: separate grants for the three reads so each can be individually revoked in security tests.
    let lead_base = [
        powers::READ,
        task_verbs::GET,
        task_verbs::BRIEF,
        task_verbs::DISPATCH,
        notes::verbs::CREATE,
        gpu_verbs::WORKLOAD_PIN,
        gpu_verbs::ORDER_AUTHORIZE,
        gpu_verbs::ORDER_CANCEL,
        gpu_verbs::ORDER_LIST,
        gpu_verbs::ORDER_READ,
        gpu_verbs::ORDER_BY_KEY,
        gpu_verbs::ORDER_STATUS,
        talk_powers::READ,
    ];
    v.give(Holder::person(lead.person), None, &lead_base, reach.clone());
    v.give(
        Holder::person(lead.person),
        None,
        &[gpu_verbs::ORDER_FOR_TICKET],
        reach.clone(),
    );
    v.give(
        Holder::person(lead.person),
        None,
        &[gpu_verbs::ORDER_BOUND],
        reach.clone(),
    );
    v.give(
        Holder::person(lead.person),
        None,
        &[gpu_verbs::RESULT_READ],
        reach.clone(),
    );
    // Also grant Lead read powers at other_place so wrong-place calls exercise MCP binding, not missing pack.list_verbs.
    v.give(
        Holder::person(lead.person),
        None,
        &[
            powers::READ,
            gpu_verbs::ORDER_AUTHORIZE,
            gpu_verbs::ORDER_FOR_TICKET,
            gpu_verbs::ORDER_BOUND,
            gpu_verbs::RESULT_READ,
            gpu_verbs::ORDER_CANCEL,
        ],
        Reach::At(other),
    );

    // Lead without gpu.order.cancel (still has all three reads -> task mode works, cancel denied).
    v.give(
        Holder::person(lead_no_cancel.person),
        None,
        &[
            powers::READ,
            task_verbs::GET,
            task_verbs::BRIEF,
            task_verbs::DISPATCH,
            notes::verbs::CREATE,
            gpu_verbs::WORKLOAD_PIN,
            gpu_verbs::ORDER_AUTHORIZE,
            gpu_verbs::ORDER_FOR_TICKET,
            gpu_verbs::ORDER_BOUND,
            gpu_verbs::RESULT_READ,
        ],
        reach.clone(),
    );

    // Leads each missing ONE required read -> must stay ordinary tools/call reply, not task mode.
    let partial_base = [
        powers::READ,
        task_verbs::GET,
        task_verbs::BRIEF,
        task_verbs::DISPATCH,
        notes::verbs::CREATE,
        gpu_verbs::WORKLOAD_PIN,
        gpu_verbs::ORDER_AUTHORIZE,
        gpu_verbs::ORDER_LIST,
        gpu_verbs::ORDER_READ,
        gpu_verbs::ORDER_BY_KEY,
        gpu_verbs::ORDER_STATUS,
    ];
    v.give(
        Holder::person(lead_missing_result_read.person),
        None,
        &partial_base,
        reach.clone(),
    );
    v.give(
        Holder::person(lead_missing_result_read.person),
        None,
        &[gpu_verbs::ORDER_FOR_TICKET, gpu_verbs::ORDER_BOUND],
        reach.clone(),
    );

    v.give(
        Holder::person(lead_missing_bound_read.person),
        None,
        &partial_base,
        reach.clone(),
    );
    v.give(
        Holder::person(lead_missing_bound_read.person),
        None,
        &[gpu_verbs::ORDER_FOR_TICKET, gpu_verbs::RESULT_READ],
        reach.clone(),
    );

    v.give(
        Holder::person(lead_missing_ticket_read.person),
        None,
        &partial_base,
        reach.clone(),
    );
    v.give(
        Holder::person(lead_missing_ticket_read.person),
        None,
        &[gpu_verbs::ORDER_BOUND, gpu_verbs::RESULT_READ],
        reach.clone(),
    );

    // Carrier holds place_bound AND all read/cancel powers to prove the door & MCP reject cross-seat polls/stops.
    v.give(
        Holder::person(carrier.person),
        None,
        &[
            powers::READ,
            task_verbs::GET,
            task_verbs::BRIEF,
            gpu_verbs::ORDER_PLACE_BOUND,
            gpu_verbs::ORDER_FOR_TICKET,
            gpu_verbs::ORDER_BOUND,
            gpu_verbs::RESULT_READ,
            gpu_verbs::ORDER_CANCEL,
        ],
        reach.clone(),
    );

    // Other lead holds every GPU power at the same place, proving cross-lead isolation.
    v.give(
        Holder::person(other_lead.person),
        None,
        &[
            powers::READ,
            gpu_verbs::ORDER_AUTHORIZE,
            gpu_verbs::ORDER_FOR_TICKET,
            gpu_verbs::ORDER_BOUND,
            gpu_verbs::RESULT_READ,
            gpu_verbs::ORDER_CANCEL,
            gpu_verbs::ORDER_LIST,
        ],
        reach,
    );

    let lead_auth_grant = grant_id_of(&mut v, lead.person, gpu_verbs::ORDER_AUTHORIZE, place);
    let lead_for_ticket_grant =
        grant_id_of(&mut v, lead.person, gpu_verbs::ORDER_FOR_TICKET, place);
    let lead_bound_grant = grant_id_of(&mut v, lead.person, gpu_verbs::ORDER_BOUND, place);
    let lead_result_grant = grant_id_of(&mut v, lead.person, gpu_verbs::RESULT_READ, place);
    let lead_no_cancel_grant = grant_id_of(
        &mut v,
        lead_no_cancel.person,
        gpu_verbs::ORDER_AUTHORIZE,
        place,
    );
    let lead_missing_result_grant = grant_id_of(
        &mut v,
        lead_missing_result_read.person,
        gpu_verbs::ORDER_AUTHORIZE,
        place,
    );
    let lead_missing_bound_grant = grant_id_of(
        &mut v,
        lead_missing_bound_read.person,
        gpu_verbs::ORDER_AUTHORIZE,
        place,
    );
    let lead_missing_ticket_grant = grant_id_of(
        &mut v,
        lead_missing_ticket_read.person,
        gpu_verbs::ORDER_AUTHORIZE,
        place,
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
            lead_auth_grant,
            lead_for_ticket_grant,
            lead_bound_grant,
            lead_result_grant,
            lead_no_cancel,
            lead_no_cancel_grant,
            lead_missing_result_read,
            lead_missing_result_grant,
            lead_missing_bound_read,
            lead_missing_bound_grant,
            lead_missing_ticket_read,
            lead_missing_ticket_grant,
            carrier,
            other_lead,
        };
        test(&lab);
    });
}

fn assert_working_no_result(reply: &Value, context: &str) {
    let task = &reply["result"];
    assert_eq!(task["resultType"], "complete", "{context}: {reply}");
    assert_eq!(task["status"], "working", "{context}: {reply}");
    for forbidden in [
        "result",
        "error",
        "content",
        "structuredContent",
        "isError",
        "outcome",
    ] {
        assert!(
            task.get(forbidden).is_none(),
            "{context}: working answer must not carry {forbidden}: {reply}"
        );
    }
}

fn assert_no_leaks(value: &Value, label: &str, machine_id: Id, extra_canaries: &[&str]) {
    let text = value.to_string();
    let machine_hex = machine_id.to_hex();
    let mut forbidden = vec![
        "SECRET_BUILDER_PROMPT_",
        "SECRET_TICKET_NEED_",
        "SECRET_WORKLOAD_SPEC_",
        "SECRET_OBJECTIVE_",
        "SECRET_COMPUTE_CREDITS",
        "SECRET_GPU_DEVICE_0",
        "SECRET_WORKER_MODEL_NAME",
        "777777",
        "job-end/",
        machine_hex.as_str(),
    ];
    forbidden.extend_from_slice(extra_canaries);
    for canary in forbidden {
        assert!(
            !text.contains(canary),
            "{label}: leaked canary {canary:?} in {text}"
        );
    }
}

fn assert_timestamps(reply: &Value, status: &str, created: &str, updated: &str, context: &str) {
    let task = &reply["result"];
    assert_eq!(task["status"], status, "{context}: {reply}");
    assert_eq!(task["createdAt"], created, "{context}: {reply}");
    assert_eq!(task["lastUpdatedAt"], updated, "{context}: {reply}");
}

#[test]
fn ticket_until_verified_return() {
    with_lab(|lab| {
        let home = tempfile::tempdir().unwrap();
        let mut lead = McpPipe::start(&lab.socket, Some(&lab.lead.folder), &lab.place, home.path());
        let mut carrier = McpPipe::start(
            &lab.socket,
            Some(&lab.carrier.folder),
            &lab.place,
            home.path(),
        );

        // ---- 1. Full happy path: authorize -> unplaced working -> replay -> stalled -> placed ->
        // running -> awaiting publication (Done, then Cost observed) -> published settlement completed ----
        let ticket = lab.build_ticket(
            &lab.lead,
            lab.lead_auth_grant,
            "happy",
            Some(600_000),
            vec!["verdict.txt".into(), "deliverable.md".into()],
        );
        let auth_params = json!({
            "name": "gpu_order_authorize",
            "arguments": {
                "args": ticket,
                "call": "auth-happy-1",
            },
        });
        let created = lead.ask(&july(1, "tools/call", auth_params.clone(), true));
        assert_working_no_result(&created, "initial authorize");
        assert_no_leaks(&created, "initial authorize", lab.machine_id, &[]);
        let task_id = created["result"]["taskId"].as_str().unwrap().to_string();
        assert!(task_id.starts_with("v1.gpu-builder."), "{created}");
        assert_eq!(created["result"]["pollIntervalMs"], 5_000, "{created}");
        assert_eq!(created["result"]["ttlMs"], Value::Null, "{created}");
        let created_at = created["result"]["createdAt"].as_str().unwrap().to_string();
        let initial_updated = created["result"]["lastUpdatedAt"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(created_at, initial_updated, "{created}");

        // Before placement: advancing clock & restarting MCP keeps working (not missing) and exact immutable createdAt.
        lab.machine.later(5_000);
        let pre_poll = lead.ask(&july(2, "tasks/get", json!({"taskId": task_id}), true));
        assert_working_no_result(&pre_poll, "pre-placement poll");
        assert_timestamps(
            &pre_poll,
            "working",
            &created_at,
            &initial_updated,
            "pre-poll",
        );

        drop(lead);
        let mut lead = McpPipe::start(&lab.socket, Some(&lab.lead.folder), &lab.place, home.path());
        lab.machine.later(7_000);
        let after_restart = lead.ask(&july(3, "tasks/get", json!({"taskId": task_id}), true));
        assert_working_no_result(&after_restart, "pre-placement after restart");
        assert_timestamps(
            &after_restart,
            "working",
            &created_at,
            &initial_updated,
            "pre-placement restart",
        );

        // Keyed replay returns the exact same taskId and immutable authorization time without creating a second order.
        let replayed = lead.ask(&july(4, "tools/call", auth_params, true));
        assert_working_no_result(&replayed, "keyed replay");
        assert_eq!(replayed["result"]["taskId"], task_id, "{replayed}");
        assert_timestamps(
            &replayed,
            "working",
            &created_at,
            &initial_updated,
            "keyed replay",
        );
        assert_eq!(lab.owner_order_count(), 0);

        // Owner updates talk.lead.defaults mcp.poll_ms -> live pollIntervalMs honors it.
        let mut defaults = door_owner_json(
            &lab.socket,
            Some(&lab.place),
            "setting.read",
            json!("talk.lead.defaults"),
        )["value"]
            .clone();
        defaults["Map"]["mcp"]["Map"]["poll_ms"] = json!({"Int": 2_500});
        door_owner_json(
            &lab.socket,
            None,
            "setting.set",
            json!({"key": "talk.lead.defaults", "place": "Vault", "value": defaults}),
        );

        // Carrier's gpu.order.place_bound over MCP with tasks add-on stays an ordinary reply (NOT a task).
        let carrier_place = carrier.ask(&july(
            10,
            "tools/call",
            json!({
                "name": "gpu_order_place_bound",
                "arguments": {
                    "args": gpu_forms::Redemption {
                        ticket: ticket.ticket,
                        request: ticket.target.request,
                        expected: Some(ticket.clone()),
                    },
                },
            }),
            true,
        ));
        assert!(
            carrier_place["result"].get("taskId").is_none(),
            "carrier place_bound must not become a task: {carrier_place}"
        );
        assert_eq!(carrier_place["result"]["isError"], false, "{carrier_place}");
        let order_hex = carrier_place["result"]["structuredContent"]["output"]["order"]
            .as_str()
            .unwrap()
            .to_string();
        let order_id: Id = serde_json::from_value(json!(order_hex)).unwrap();
        assert_eq!(lab.owner_order_count(), 1);

        // Keyed replay AFTER placement still returns the exact same taskId and immutable createdAt with no second order.
        let replayed_placed = lead.ask(&july(
            101,
            "tools/call",
            json!({
                "name": "gpu_order_authorize",
                "arguments": {"args": ticket, "call": "auth-happy-1"},
            }),
            true,
        ));
        assert_working_no_result(&replayed_placed, "keyed replay after placement");
        assert_eq!(
            replayed_placed["result"]["taskId"], task_id,
            "{replayed_placed}"
        );
        assert_eq!(
            replayed_placed["result"]["createdAt"], created_at,
            "{replayed_placed}"
        );
        assert_eq!(lab.owner_order_count(), 1);

        // Stalled (Open with blocker because scope is not ready) -> working, safe status, no leaks.
        lab.scope.set_ready(false);
        lab.serve_pass();
        lab.place_pass();
        let seen = lab.owner_read_order(order_id);
        let gpu_forms::OrderState::Open { blocked, .. } = &seen.state.state else {
            panic!("expected an open order, got {:?}", seen.state.state);
        };
        assert!(
            blocked.iter().any(|b| {
                b.word == gpu_words::MACHINE_NOT_READY && b.machine == Some(lab.machine_id)
            }),
            "expected the unready machine to block placement: {blocked:?}"
        );
        assert!(
            seen.placements.is_empty(),
            "placed while scope was not ready"
        );
        let stalled = lead.ask(&july(11, "tasks/get", json!({"taskId": task_id}), true));
        assert_working_no_result(&stalled, "stalled");
        assert_eq!(stalled["result"]["pollIntervalMs"], 2_500, "{stalled}");
        assert_eq!(stalled["result"]["createdAt"], created_at, "{stalled}");
        assert_no_leaks(&stalled, "stalled", lab.machine_id, &[]);

        // Placed (attempt not yet launched) -> working.
        lab.scope.set_ready(true);
        lab.machine.later(2_000);
        lab.serve_pass();
        lab.place_pass();
        let placed = lead.ask(&july(12, "tasks/get", json!({"taskId": task_id}), true));
        assert_working_no_result(&placed, "placed");
        assert_eq!(placed["result"]["createdAt"], created_at, "{placed}");
        let placed_updated = placed["result"]["lastUpdatedAt"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(placed_updated.as_str() >= created_at.as_str(), "{placed}");
        assert_no_leaks(&placed, "placed", lab.machine_id, &[]);

        // Running -> working.
        lab.machine.later(2_000);
        lab.serve_pass();
        let running = lead.ask(&july(13, "tasks/get", json!({"taskId": task_id}), true));
        assert_working_no_result(&running, "running");
        assert_eq!(running["result"]["createdAt"], created_at, "{running}");
        assert_no_leaks(&running, "running", lab.machine_id, &[]);

        // Attempt finishes with exit 0 + verdict + secret raw deliverable body -> OrderState::Done BEFORE publication.
        let seen_running = lab.owner_read_order(order_id);
        let attempt_key = seen_running.placements[0].1.key;
        let raw_deliverable = b"SECRET_RAW_DELIVERABLE_BODY_CANARY\nline2";
        let scope_outputs = lab.scope.finish_with(
            attempt_key,
            gpu_forms::End {
                cause: gpu_words::EXITED,
                occupied_ms: 4_500,
                exit: Some(0),
                checkpoint: None,
            },
            vec![
                ("verdict.txt".into(), b"PASS verified return\n".to_vec()),
                ("deliverable.md".into(), raw_deliverable.to_vec()),
            ],
        );
        lab.machine.later(5_000);
        lab.serve_pass();
        lab.place_pass();
        assert_eq!(
            lab.owner_read_order(order_id).state.state,
            gpu_forms::OrderState::Done
        );

        // Awaiting publication (Done, no ResultRecord yet) -> MUST stay working, NOT fabricate completed!
        let awaiting_1 = lead.ask(&july(14, "tasks/get", json!({"taskId": task_id}), true));
        assert_working_no_result(&awaiting_1, "done awaiting publication");
        assert_eq!(
            awaiting_1["result"]["createdAt"], created_at,
            "{awaiting_1}"
        );
        assert_no_leaks(
            &awaiting_1,
            "done awaiting publication",
            lab.machine_id,
            &["SECRET_RAW_DELIVERABLE_BODY_CANARY"],
        );

        // Home machine observes Cost (still BEFORE gpu.result.finish) -> STILL working, NO cost leak!
        let _cost = lab.observe_attempt(order_id, &ticket, 1, scope_outputs, "ev-happy-1");
        let awaiting_2 = lead.ask(&july(15, "tasks/get", json!({"taskId": task_id}), true));
        assert_working_no_result(&awaiting_2, "cost observed awaiting publication");
        assert_no_leaks(
            &awaiting_2,
            "cost observed awaiting publication",
            lab.machine_id,
            &["SECRET_RAW_DELIVERABLE_BODY_CANARY"],
        );

        // Home machine publishes settlement via gpu.result.finish -> completed with verified result/report refs!
        let published = lab.finish_order(order_id, Some(1), "PASS verified return");
        let completed = lead.ask(&july(16, "tasks/get", json!({"taskId": task_id}), true));
        assert_eq!(completed["result"]["resultType"], "complete", "{completed}");
        assert_eq!(completed["result"]["status"], "completed", "{completed}");
        assert!(completed["result"].get("error").is_none(), "{completed}");
        assert_eq!(completed["result"]["createdAt"], created_at, "{completed}");
        let completed_updated = completed["result"]["lastUpdatedAt"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(
            completed["result"]["result"]["isError"], false,
            "{completed}"
        );
        let sc = &completed["result"]["result"]["structuredContent"];
        assert_eq!(sc["ticket"], ticket.ticket.to_hex(), "{completed}");
        assert_eq!(sc["order"], order_hex, "{completed}");
        assert_eq!(sc["result"], published.handle.to_hex(), "{completed}");
        assert_eq!(sc["report"], published.report.to_hex(), "{completed}");
        assert_eq!(sc["state"], "Done", "{completed}");
        assert_eq!(sc["verdict"], "PASS verified return", "{completed}");
        assert_eq!(sc["passed"], true, "{completed}");
        assert_eq!(sc["partial"], false, "{completed}");
        assert_eq!(sc["exit"], 0, "{completed}");
        assert_eq!(sc["delivery"], "due", "{completed}");
        assert_eq!(sc["unread"], true, "{completed}");
        assert_eq!(sc["outputs"].as_array().unwrap().len(), 2, "{completed}");
        assert_no_leaks(
            &completed,
            "completed happy",
            lab.machine_id,
            &["SECRET_RAW_DELIVERABLE_BODY_CANARY"],
        );

        // Timestamps stay frozen across clock progression and MCP process restart; zero side effects!
        lab.machine.later(30_000);
        drop(lead);
        let mut lead = McpPipe::start(&lab.socket, Some(&lab.lead.folder), &lab.place, home.path());
        let after_done_restart = lead.ask(&july(17, "tasks/get", json!({"taskId": task_id}), true));
        assert_timestamps(
            &after_done_restart,
            "completed",
            &created_at,
            &completed_updated,
            "completed after restart",
        );

        // Verify NO report intake/ack, NO extra post, NO job retry, NO direct launch, NO second charge!
        let live_result: gpu_forms::ResultSeen = door_as_raw(
            &lab.socket,
            &lab.lead.key,
            &lab.place,
            gpu_verbs::RESULT_READ.as_str(),
            &gpu_forms::OrderRef { order: order_id },
        );
        assert!(
            live_result.unread,
            "polling must never intake or ack the report"
        );
        assert_eq!(live_result.costs.len(), 1, "no second charge");
        assert_eq!(
            live_result.order.attempts.len(),
            1,
            "no job retry or extra launch"
        );
        let room_page = door_as_raw::<_, talk::forms::RoomPage>(
            &lab.socket,
            &lab.lead.key,
            &lab.place,
            talk::verbs::READ_ROOM.as_str(),
            &talk::forms::ReadRoomArgs {
                room: lab.room,
                after: None,
                rows: Some(16),
                order: None,
                limit: None,
            },
        );
        assert!(
            room_page.turns.is_empty(),
            "polling must never post to the room"
        );

        // ---- 2. Nonzero exit with partial output -> awaiting publication working -> completed (isError: true, partial: true) ----
        let nz_ticket = lab.build_ticket(
            &lab.lead,
            lab.lead_auth_grant,
            "nonzero",
            Some(600_000),
            vec!["verdict.txt".into(), "partial.out".into()],
        );
        let nz_created = lead.ask(&july(
            20,
            "tools/call",
            json!({"name": "gpu.order.authorize", "arguments": {"args": nz_ticket, "call": "auth-nz-1"}}),
            true,
        ));
        assert_working_no_result(&nz_created, "nonzero authorize");
        let nz_tid = nz_created["result"]["taskId"].as_str().unwrap().to_string();
        let nz_order = lab.place_bound(&nz_ticket);
        lab.serve_pass();
        lab.place_pass();
        lab.serve_pass();
        let nz_seen = lab.owner_read_order(nz_order);
        let nz_key = nz_seen.placements[0].1.key;
        let nz_outputs = lab.scope.finish_with(
            nz_key,
            gpu_forms::End {
                cause: gpu_words::EXITED,
                occupied_ms: 2_000,
                exit: Some(7),
                checkpoint: None,
            },
            vec![("partial.out".into(), b"SECRET_PARTIAL_RAW_BYTES".to_vec())],
        );
        lab.serve_pass();
        lab.place_pass();

        // Before gpu.result.finish: awaiting publication -> working (NOT premature failed, NOT fabricated completed).
        let nz_awaiting = lead.ask(&july(21, "tasks/get", json!({"taskId": nz_tid}), true));
        assert_working_no_result(&nz_awaiting, "nonzero awaiting publication");

        let _nz_cost = lab.observe_attempt(nz_order, &nz_ticket, 1, nz_outputs, "ev-nz-1");
        let nz_published = lab.finish_order(nz_order, Some(1), gpu_words::EXITED.as_str());
        let nz_done = lead.ask(&july(22, "tasks/get", json!({"taskId": nz_tid}), true));
        assert_eq!(nz_done["result"]["status"], "completed", "{nz_done}");
        assert!(nz_done["result"].get("error").is_none(), "{nz_done}");
        assert_eq!(nz_done["result"]["result"]["isError"], true, "{nz_done}");
        let nz_sc = &nz_done["result"]["result"]["structuredContent"];
        assert_eq!(nz_sc["result"], nz_published.handle.to_hex(), "{nz_done}");
        assert_eq!(nz_sc["report"], nz_published.report.to_hex(), "{nz_done}");
        assert_eq!(nz_sc["state"], "GivenUp", "{nz_done}");
        assert_eq!(nz_sc["why"], "gpu.exited", "{nz_done}");
        assert_eq!(nz_sc["verdict"], "gpu.exited", "{nz_done}");
        assert_eq!(nz_sc["passed"], false, "{nz_done}");
        assert_eq!(nz_sc["partial"], true, "{nz_done}");
        assert_eq!(nz_sc["exit"], 7, "{nz_done}");
        assert_eq!(nz_sc["outputs"][0]["name"], "partial.out", "{nz_done}");
        assert_no_leaks(
            &nz_done,
            "nonzero published",
            lab.machine_id,
            &["SECRET_PARTIAL_RAW_BYTES"],
        );

        // ---- 3. Definitive failure without a tool result (Wait::No with no ready machine) -> failed ----
        let fail_ticket = lab.build_ticket(
            &lab.lead,
            lab.lead_auth_grant,
            "no-machine",
            None,
            vec!["verdict.txt".into()],
        );
        let fail_created = lead.ask(&july(
            30,
            "tools/call",
            json!({"name": "gpu_order_authorize", "arguments": {"args": fail_ticket}}),
            true,
        ));
        assert_working_no_result(&fail_created, "fail authorize");
        let fail_tid = fail_created["result"]["taskId"]
            .as_str()
            .unwrap()
            .to_string();
        let _fail_order = lab.place_bound(&fail_ticket);
        lab.scope.set_ready(false);
        lab.serve_pass();
        lab.place_pass();
        let failed = lead.ask(&july(31, "tasks/get", json!({"taskId": fail_tid}), true));
        assert_eq!(failed["result"]["status"], "failed", "{failed}");
        assert!(failed["result"].get("result").is_none(), "{failed}");
        assert_eq!(failed["result"]["error"]["code"], -32603, "{failed}");
        assert_no_leaks(&failed, "definitive failure", lab.machine_id, &[]);

        // ---- 4. Unconfirmed attempt -> working, then Owner write-off -> failed ----
        lab.scope.set_ready(true);
        let unc_ticket = lab.build_ticket(
            &lab.lead,
            lab.lead_auth_grant,
            "unconfirmed",
            Some(600_000),
            vec!["verdict.txt".into()],
        );
        let unc_created = lead.ask(&july(
            40,
            "tools/call",
            json!({"name": "gpu_order_authorize", "arguments": {"args": unc_ticket}}),
            true,
        ));
        let unc_tid = unc_created["result"]["taskId"]
            .as_str()
            .unwrap()
            .to_string();
        let unc_order = lab.place_bound(&unc_ticket);
        lab.serve_pass();
        lab.place_pass();
        lab.serve_pass();
        let unc_key = lab.owner_read_order(unc_order).placements[0].1.key;
        lab.scope.drop_entry(unc_key);
        lab.serve_pass();
        let unconfirmed = lead.ask(&july(41, "tasks/get", json!({"taskId": unc_tid}), true));
        assert_working_no_result(&unconfirmed, "unconfirmed attempt");
        assert_no_leaks(&unconfirmed, "unconfirmed", lab.machine_id, &[]);

        lab.machine
            .later(gpu::declaration::defaults::WRITE_OFF_WAIT_MS as u64 + 5_000);
        let _: gpu_forms::OrderOutcome = door_owner_raw(
            &lab.socket,
            &lab.place,
            gpu_verbs::ATTEMPT_WRITE_OFF.as_str(),
            &gpu_forms::AttemptRef {
                order: unc_order,
                n: 1,
            },
        );
        let written_off = lead.ask(&july(42, "tasks/get", json!({"taskId": unc_tid}), true));
        assert_eq!(written_off["result"]["status"], "failed", "{written_off}");
        assert!(
            written_off["result"].get("result").is_none(),
            "{written_off}"
        );
        assert_eq!(
            written_off["result"]["error"]["code"], -32603,
            "{written_off}"
        );
    });
}

#[test]
fn only_the_lead_can_poll_or_stop() {
    with_lab(|lab| {
        let home = tempfile::tempdir().unwrap();
        let mut lead = McpPipe::start(&lab.socket, Some(&lab.lead.folder), &lab.place, home.path());
        let mut lead_wrong_place = McpPipe::start(
            &lab.socket,
            Some(&lab.lead.folder),
            &lab.other_place,
            home.path(),
        );
        let mut lead_nc = McpPipe::start(
            &lab.socket,
            Some(&lab.lead_no_cancel.folder),
            &lab.place,
            home.path(),
        );
        let mut carrier = McpPipe::start(
            &lab.socket,
            Some(&lab.carrier.folder),
            &lab.place,
            home.path(),
        );
        let mut other_lead = McpPipe::start(
            &lab.socket,
            Some(&lab.other_lead.folder),
            &lab.place,
            home.path(),
        );
        let mut unkeyed_owner = McpPipe::start(&lab.socket, None, &lab.place, home.path());

        // ---- 1. Eligibility gates: missing ANY ONE of the three required reads keeps ordinary reply ----
        for (idx, (seat, grant, label)) in [
            (
                &lab.lead_missing_result_read,
                lab.lead_missing_result_grant,
                "missing-res",
            ),
            (
                &lab.lead_missing_bound_read,
                lab.lead_missing_bound_grant,
                "missing-bnd",
            ),
            (
                &lab.lead_missing_ticket_read,
                lab.lead_missing_ticket_grant,
                "missing-tkt",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mut pipe = McpPipe::start(&lab.socket, Some(&seat.folder), &lab.place, home.path());
            let ticket = lab.build_ticket(
                seat,
                grant,
                label,
                Some(600_000),
                vec!["verdict.txt".into()],
            );
            let reply = pipe.ask(&july(
                1 + idx as u64,
                "tools/call",
                json!({"name": "gpu_order_authorize", "arguments": {"args": ticket}}),
                true,
            ));
            assert!(
                reply["result"].get("taskId").is_none(),
                "{label} must not enter task mode: {reply}"
            );
            assert_eq!(reply["result"]["isError"], false, "{label}: {reply}");
            assert_eq!(
                reply["result"]["structuredContent"]["output"],
                ticket.ticket.to_hex(),
                "{label}: {reply}"
            );
        }

        // Authorize without declaring tasks extension stays an ordinary reply (no taskId).
        let ordinary_ticket = lab.build_ticket(
            &lab.lead,
            lab.lead_auth_grant,
            "no-ext",
            Some(600_000),
            vec!["verdict.txt".into()],
        );
        let ordinary_reply = lead.ask(&july(
            8,
            "tools/call",
            json!({"name": "gpu_order_authorize", "arguments": {"args": ordinary_ticket}}),
            false,
        ));
        assert!(
            ordinary_reply["result"].get("taskId").is_none(),
            "non-declaring authorize must stay ordinary: {ordinary_reply}"
        );
        assert_eq!(
            ordinary_reply["result"]["isError"], false,
            "{ordinary_reply}"
        );

        // Refused authorize (uncommitted ticket) stays an ordinary error reply and never creates a task.
        let mut bad_ticket = ordinary_ticket.clone();
        bad_ticket.prompt = "CONFLICTING_PROMPT".into();
        let refused_auth = lead.ask(&july(
            9,
            "tools/call",
            json!({"name": "gpu_order_authorize", "arguments": {"args": bad_ticket}}),
            true,
        ));
        assert!(
            refused_auth["result"].get("taskId").is_none(),
            "refused authorize must never become a task: {refused_auth}"
        );
        assert_eq!(refused_auth["result"]["isError"], true, "{refused_auth}");

        // Overriding place in tools/call arguments does not enter task mode at the fixed place.
        let override_ticket = lab.build_ticket(
            &lab.lead,
            lab.lead_auth_grant,
            "override-place",
            Some(600_000),
            vec!["verdict.txt".into()],
        );
        let overridden = lead_wrong_place.ask(&july(
            10,
            "tools/call",
            json!({
                "name": "gpu_order_authorize",
                "arguments": {"args": override_ticket, "place": lab.place},
            }),
            true,
        ));
        assert!(
            overridden["result"].get("taskId").is_none(),
            "place override must not enter task mode: {overridden}"
        );

        // ---- 2. Authorize one unplaced ticket under lead; verify uniform refusals & unplaced cancel ----
        let ticket_open = lab.build_ticket(
            &lab.lead,
            lab.lead_auth_grant,
            "stop-open",
            Some(600_000),
            vec!["verdict.txt".into()],
        );
        let auth_open = lead.ask(&july(
            20,
            "tools/call",
            json!({"name": "gpu_order_authorize", "arguments": {"args": ticket_open, "call": "stop-open-1"}}),
            true,
        ));
        assert_working_no_result(&auth_open, "stop-open authorize");
        let tid_open = auth_open["result"]["taskId"].as_str().unwrap().to_string();

        // Missing tasks extension -> identical -32021 for real and bogus task ids.
        for (method, extra) in [
            ("tasks/get", json!({})),
            (
                "tasks/update",
                json!({"inputResponses": {"a": {"action": "accept"}}}),
            ),
            ("tasks/cancel", json!({})),
        ] {
            let mut p_real = extra.clone();
            p_real["taskId"] = json!(tid_open);
            let mut p_bogus = extra.clone();
            p_bogus["taskId"] = json!("not-a-task-id");
            let r_real = lead.ask(&july(21, method, p_real, false));
            let r_bogus = lead.ask(&july(22, method, p_bogus, false));
            assert_eq!(r_real["error"]["code"], -32021, "{method}: {r_real}");
            assert_eq!(
                r_real["error"], r_bogus["error"],
                "{method}: must be identical"
            );
        }

        // Canonical missing-task error from a bogus task id.
        let bogus_err =
            lead.ask(&july(23, "tasks/get", json!({"taskId": "bogus"}), true))["error"].clone();
        assert_eq!(bogus_err["code"], -32602, "{bogus_err}");

        // Lead cancelling an UNPLACED ticket is refused and NEVER creates an order.
        let orders_before = lab.owner_order_count();
        let cancel_unplaced =
            lead.ask(&july(24, "tasks/cancel", json!({"taskId": tid_open}), true));
        assert_eq!(
            cancel_unplaced["error"]["code"], -32602,
            "{cancel_unplaced}"
        );
        assert_eq!(lab.owner_order_count(), orders_before);

        // Non-lead callers (carrier, other lead, owner/unkeyed, wrong place) get identical Task not found BEFORE placement.
        for (who, pipe) in [
            ("carrier-pre", &mut carrier),
            ("other-lead-pre", &mut other_lead),
            ("owner-pre", &mut unkeyed_owner),
            ("wrong-place-pre", &mut lead_wrong_place),
        ] {
            for (method, extra) in [
                ("tasks/get", json!({})),
                (
                    "tasks/update",
                    json!({"inputResponses": {"k": {"action": "accept"}}}),
                ),
                ("tasks/cancel", json!({})),
            ] {
                let mut params = extra;
                params["taskId"] = json!(tid_open);
                let reply = pipe.ask(&july(25, method, params, true));
                assert_eq!(reply["error"], bogus_err, "{who} {method}: {reply}");
            }
        }

        // Now carrier places the order (Open, not yet placed on a machine).
        let order_open = lab.place_bound(&ticket_open);
        assert_eq!(lab.owner_order_count(), orders_before + 1);

        // Non-lead callers STILL get identical Task not found AFTER placement and NEVER stop the order!
        for (who, pipe) in [
            ("carrier-post", &mut carrier),
            ("other-lead-post", &mut other_lead),
            ("owner-post", &mut unkeyed_owner),
            ("wrong-place-post", &mut lead_wrong_place),
        ] {
            for (method, extra) in [
                ("tasks/get", json!({})),
                (
                    "tasks/update",
                    json!({"inputResponses": {"k": {"action": "accept"}}}),
                ),
                ("tasks/cancel", json!({})),
            ] {
                let mut params = extra;
                params["taskId"] = json!(tid_open);
                let reply = pipe.ask(&july(26, method, params, true));
                assert_eq!(reply["error"], bogus_err, "{who} {method}: {reply}");
            }
        }
        assert!(
            matches!(
                lab.owner_read_order(order_open).state.state,
                gpu_forms::OrderState::Open { .. }
            ),
            "non-lead cancel attempts must leave the order untouched"
        );

        // Tampered taskId variants get identical Task not found.
        let mut tampered = tid_open.clone();
        let last = tampered.pop().unwrap();
        tampered.push(if last == '0' { '1' } else { '0' });
        assert_eq!(
            lead.ask(&july(27, "tasks/get", json!({"taskId": tampered}), true))["error"],
            bogus_err
        );

        // Lead calling tasks/update on its own live task gets unsolicited input rejection (distinct from Task not found).
        let unsolicited = lead.ask(&july(
            28,
            "tasks/update",
            json!({"taskId": tid_open, "inputResponses": {"k": {"action": "accept"}}}),
            true,
        ));
        assert_eq!(unsolicited["error"]["code"], -32602, "{unsolicited}");
        assert_ne!(unsolicited["error"], bogus_err, "{unsolicited}");

        // Lead stops its own live Open order via tasks/cancel -> confirmed cancelled; repeat cancel refused; no new order!
        let stopped_open = lead.ask(&july(29, "tasks/cancel", json!({"taskId": tid_open}), true));
        assert_eq!(
            stopped_open["result"],
            json!({"resultType": "complete"}),
            "{stopped_open}"
        );
        let after_stop = lead.ask(&july(30, "tasks/get", json!({"taskId": tid_open}), true));
        assert_eq!(after_stop["result"]["status"], "cancelled", "{after_stop}");
        assert!(after_stop["result"].get("result").is_none(), "{after_stop}");
        assert!(after_stop["result"].get("error").is_none(), "{after_stop}");

        let repeat_cancel = lead.ask(&july(31, "tasks/cancel", json!({"taskId": tid_open}), true));
        assert_eq!(repeat_cancel["error"]["code"], -32602, "{repeat_cancel}");
        assert_eq!(lab.owner_order_count(), orders_before + 1);

        // ---- 3. Stop requested on a RUNNING attempt stays working until confirmed cancelled ----
        let ticket_run = lab.build_ticket(
            &lab.lead,
            lab.lead_auth_grant,
            "stop-running",
            Some(600_000),
            vec!["verdict.txt".into()],
        );
        let auth_run = lead.ask(&july(
            40,
            "tools/call",
            json!({"name": "gpu_order_authorize", "arguments": {"args": ticket_run}}),
            true,
        ));
        let tid_run = auth_run["result"]["taskId"].as_str().unwrap().to_string();
        let order_run = lab.place_bound(&ticket_run);
        lab.serve_pass();
        lab.place_pass();
        lab.serve_pass();

        let req_stop = lead.ask(&july(41, "tasks/cancel", json!({"taskId": tid_run}), true));
        assert_eq!(
            req_stop["result"],
            json!({"resultType": "complete"}),
            "{req_stop}"
        );
        // Attempt is still running -> MUST be working (stop requested), NOT pretend cancelled!
        let stop_pending = lead.ask(&july(42, "tasks/get", json!({"taskId": tid_run}), true));
        assert_working_no_result(&stop_pending, "stop requested on running attempt");

        // Serving loop first transitions the attempt to Stopping (still working), then confirms Ended,
        // and placing loop closes the order as confirmed Cancelled!
        lab.serve_pass();
        let stopping = lead.ask(&july(42_1, "tasks/get", json!({"taskId": tid_run}), true));
        assert_working_no_result(&stopping, "stopping attempt before confirmation");
        lab.serve_pass();
        lab.place_pass();
        assert_eq!(
            lab.owner_read_order(order_run).state.state,
            gpu_forms::OrderState::Cancelled
        );
        let confirmed_cancel = lead.ask(&july(43, "tasks/get", json!({"taskId": tid_run}), true));
        assert_eq!(
            confirmed_cancel["result"]["status"], "cancelled",
            "{confirmed_cancel}"
        );
        assert!(confirmed_cancel["result"].get("result").is_none());
        assert!(confirmed_cancel["result"].get("error").is_none());

        // ---- 4. Separate cancel authorization: lead without gpu.order.cancel can poll, cannot stop ----
        let ticket_nc = lab.build_ticket(
            &lab.lead_no_cancel,
            lab.lead_no_cancel_grant,
            "no-cancel-grant",
            Some(600_000),
            vec!["verdict.txt".into()],
        );
        let auth_nc = lead_nc.ask(&july(
            50,
            "tools/call",
            json!({"name": "gpu_order_authorize", "arguments": {"args": ticket_nc}}),
            true,
        ));
        assert_working_no_result(&auth_nc, "no-cancel lead enters task mode");
        let tid_nc = auth_nc["result"]["taskId"].as_str().unwrap().to_string();
        let order_nc = lab.place_bound(&ticket_nc);
        let poll_nc = lead_nc.ask(&july(51, "tasks/get", json!({"taskId": tid_nc}), true));
        assert_working_no_result(&poll_nc, "no-cancel lead polls");

        let denied_cancel = lead_nc.ask(&july(52, "tasks/cancel", json!({"taskId": tid_nc}), true));
        assert_eq!(denied_cancel["error"]["code"], -32602, "{denied_cancel}");
        assert!(
            matches!(
                lab.owner_read_order(order_nc).state.state,
                gpu_forms::OrderState::Open { .. }
            ),
            "ungranted cancel must leave order live"
        );

        // ---- 5. Live grant revocation cuts off release immediately with identical Task not found (no fallback) ----
        let ticket_rev = lab.build_ticket(
            &lab.lead,
            lab.lead_auth_grant,
            "revoke-reads",
            Some(600_000),
            vec!["verdict.txt".into()],
        );
        let auth_rev = lead.ask(&july(
            60,
            "tools/call",
            json!({"name": "gpu_order_authorize", "arguments": {"args": ticket_rev}}),
            true,
        ));
        let tid_rev = auth_rev["result"]["taskId"].as_str().unwrap().to_string();
        let _order_rev = lab.place_bound(&ticket_rev);
        assert_working_no_result(
            &lead.ask(&july(61, "tasks/get", json!({"taskId": tid_rev}), true)),
            "before revoke",
        );

        // Revoke gpu.result.read alone (for_ticket and bound remain granted) -> immediately uniform Task not found!
        door_owner_json(
            &lab.socket,
            None,
            "grant.take_back",
            json!({"grant": lab.lead_result_grant.to_hex()}),
        );
        assert_eq!(
            lead.ask(&july(62, "tasks/get", json!({"taskId": tid_rev}), true))["error"],
            bogus_err,
            "revoking gpu.result.read must cut off live release with no fallback"
        );
        assert_eq!(
            lead.ask(&july(63, "tasks/cancel", json!({"taskId": tid_rev}), true))["error"],
            bogus_err
        );

        // Revoke gpu.order.bound and gpu.order.for_ticket too -> still uniform Task not found.
        door_owner_json(
            &lab.socket,
            None,
            "grant.take_back",
            json!({"grant": lab.lead_bound_grant.to_hex()}),
        );
        door_owner_json(
            &lab.socket,
            None,
            "grant.take_back",
            json!({"grant": lab.lead_for_ticket_grant.to_hex()}),
        );
        assert_eq!(
            lead.ask(&july(64, "tasks/get", json!({"taskId": tid_rev}), true))["error"],
            bogus_err
        );
    });
}
