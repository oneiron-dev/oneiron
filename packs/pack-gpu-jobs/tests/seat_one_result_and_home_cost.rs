//! End-to-end integration tests for `seat-one-result-and-home-cost`:
//! measured home cost settlement, terminal result publication, narrow bound delivery,
//! durable reconciliation, and isolation on a disposable local home.

use core_gate::Gate;
use core_gate::core_body::part_a::scope;
use core_gate::core_body::part_b::{
    grant, line as line_verb, people as people_verb, vault as vault_verb,
};
use core_gate::meter::{
    Admission, End as MeterEnd, Mode as MeterMode, Quote as MeterQuote, Stage as MeterStage,
};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::types::{CallAnswer, CallId, CallReq, Receipt, ReceiptEnd, Times};
use core_grant::{GrantId, Reach};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, Unit, UnitClass, hold_key};
use core_machine::MachineId;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{BlobHash, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FormNames, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonKind, Presented};
use core_secret::{KeyHandle, Keystore};
use pack_gpu_jobs::{self as gpu, forms::*, jobs, keys, ports, scope_bounds, verbs, words};
use pack_notes as notes;
use pack_talk::{self as talk, forms as tform, kept_forms};
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const SCOPE_PACK: Name = Name::new("testscope");

fn tid(text: &str) -> Id {
    Id::of(Purpose::new("gpu.test_result_cost"), &[text.as_bytes()])
}

fn work_place() -> Place {
    Place {
        relationship: Axis::One(tid("work-relationship")),
        ..Place::whole_world(tid("work-world"))
    }
}

fn foreign_place() -> Place {
    Place {
        relationship: Axis::One(tid("other-relationship")),
        ..Place::whole_world(tid("other-world"))
    }
}

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain form encodes")
}

fn frame(args: Vec<u8>) -> ActInput {
    ActInput {
        args,
        ..Default::default()
    }
}

// ---- Isolated in-memory CPU scope filler ----

#[derive(Clone, Default)]
struct ScopeStateMap {
    machine: Option<Id>,
    entries: BTreeMap<Id, Entry>,
}

#[derive(Clone)]
enum Entry {
    Running {
        cutoff_at: Option<Moment>,
    },
    Ended {
        end: End,
        outputs: Vec<ScopeOutput>,
        payloads: BTreeMap<String, PayloadMode>,
    },
}

#[derive(Clone)]
enum PayloadMode {
    Ready(Vec<u8>),
    TransientError,
    Corrupt(Vec<u8>),
}

#[derive(Clone, Default)]
struct FakeScope {
    shared: Arc<Mutex<ScopeStateMap>>,
}

impl FakeScope {
    fn set_machine(&self, machine: Id) {
        self.shared.lock().unwrap().machine = Some(machine);
    }

    fn finish_with(
        &self,
        key: Id,
        end: End,
        outputs: Vec<(String, PayloadMode)>,
    ) -> Vec<ScopeOutput> {
        let mut meta = Vec::new();
        let mut payloads = BTreeMap::new();
        for (name, mode) in outputs {
            let (hash, len) = match &mode {
                PayloadMode::Ready(data) => (BlobHash(file_hash(data)), data.len() as u64),
                PayloadMode::TransientError => (
                    BlobHash(file_hash(b"pending-placeholder")),
                    b"pending-placeholder".len() as u64,
                ),
                PayloadMode::Corrupt(real) => (BlobHash(file_hash(real)), real.len() as u64),
            };
            meta.push(ScopeOutput {
                name: name.clone(),
                hash,
                bytes: len,
            });
            payloads.insert(name, mode);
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

    fn finish_pending_bytes(
        &self,
        key: Id,
        end: End,
        real_outputs: Vec<(String, Vec<u8>)>,
    ) -> Vec<ScopeOutput> {
        let mut meta = Vec::new();
        let mut payloads = BTreeMap::new();
        for (name, data) in real_outputs {
            meta.push(ScopeOutput {
                name: name.clone(),
                hash: BlobHash(file_hash(&data)),
                bytes: data.len() as u64,
            });
            payloads.insert(name, PayloadMode::TransientError);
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

    fn deliver_output(&self, key: Id, name: &str, data: Vec<u8>) {
        let mut guard = self.shared.lock().unwrap();
        if let Some(Entry::Ended { payloads, .. }) = guard.entries.get_mut(&key) {
            payloads.insert(name.to_string(), PayloadMode::Ready(data));
        }
    }

    fn finish_corrupt(
        &self,
        key: Id,
        end: End,
        name: &str,
        declared_bytes: &[u8],
        served_bytes: Vec<u8>,
    ) -> Vec<ScopeOutput> {
        let meta = vec![ScopeOutput {
            name: name.to_string(),
            hash: BlobHash(file_hash(declared_bytes)),
            bytes: declared_bytes.len() as u64,
        }];
        let mut payloads = BTreeMap::new();
        payloads.insert(name.to_string(), PayloadMode::Corrupt(served_bytes));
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
        d.ports_filled = vec![ports::SCOPE];
        d.verbs = vec![
            VerbDecl::read(entry("describe"), names::NOTHING, names::SCOPE_FACTS)
                .filling(ports::SCOPE, ports::SCOPE_DESCRIBE),
            VerbDecl::write(
                entry("launch"),
                names::SCOPE_LAUNCH,
                names::SCOPE_STATE,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[fx.clone()],
            )
            .filling(ports::SCOPE, ports::SCOPE_LAUNCH),
            VerbDecl::write(
                entry("stop"),
                names::SCOPE_KEY,
                names::SCOPE_STATE,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[fx.clone()],
            )
            .filling(ports::SCOPE, ports::SCOPE_STOP),
            VerbDecl::read(entry("look_up"), names::SCOPE_KEY, names::SCOPE_STATE)
                .filling(ports::SCOPE, ports::SCOPE_LOOK_UP),
            VerbDecl::read(
                entry("output"),
                names::SCOPE_OUTPUT_ASK,
                names::SCOPE_OUTPUT_BYTES,
            )
            .filling(ports::SCOPE, ports::SCOPE_OUTPUT),
            VerbDecl::write(
                entry("signal"),
                names::SCOPE_SIGNAL,
                names::SCOPE_STATE,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[fx.clone()],
            )
            .filling(ports::SCOPE, ports::SCOPE_SIGNAL),
            VerbDecl::write(
                entry("forget"),
                names::SCOPE_KEY,
                names::SCOPE_STATE,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[fx],
            )
            .filling(ports::SCOPE, ports::SCOPE_FORGET),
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
            .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "bad scope frame"))?;
        let mut guard = self.shared.lock().unwrap();
        let out = match name.as_str() {
            "testscope.describe" => {
                let mut running = Vec::new();
                let mut ended = Vec::new();
                for (key, entry) in &guard.entries {
                    match entry {
                        Entry::Running { cutoff_at } => running.push(RunningHere {
                            key: *key,
                            cutoff_at: *cutoff_at,
                        }),
                        Entry::Ended { .. } => ended.push(*key),
                    }
                }
                let facts = ScopeFacts {
                    machine: guard.machine.unwrap_or_else(|| tid("machine")),
                    scopes: vec![Name::new("test.cpu")],
                    bounds: REQUIRE_DEFAULT
                        .iter()
                        .chain(scope_bounds::MINIMUM_CONTRACT)
                        .cloned()
                        .collect(),
                    tools: Vec::new(),
                    warm: Vec::new(),
                    devices: Vec::new(),
                    threads_total: 8,
                    threads_free: 8,
                    memory_total_mib: 16_384,
                    memory_free_mib: 16_384,
                    disk_free_mib: 65_536,
                    running,
                    ended,
                    ready: true,
                    drained_since: None,
                };
                bytes(&facts)
            }
            "testscope.launch" => {
                let launch: ScopeLaunch = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "bad launch"))?;
                guard.entries.insert(
                    launch.key,
                    Entry::Running {
                        cutoff_at: launch.cutoff_at,
                    },
                );
                bytes(&ScopeState::Running {
                    cutoff_at: launch.cutoff_at,
                })
            }
            "testscope.stop" => {
                let ScopeKey { key } = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "bad stop"))?;
                let state = match guard.entries.get_mut(&key) {
                    Some(Entry::Ended { end, outputs, .. }) => ScopeState::Ended {
                        end: end.clone(),
                        outputs: outputs.clone(),
                    },
                    Some(slot @ Entry::Running { .. }) => {
                        let end = End {
                            cause: words::STOPPED,
                            occupied_ms: 1_500,
                            exit: None,
                            checkpoint: None,
                        };
                        *slot = Entry::Ended {
                            end: end.clone(),
                            outputs: Vec::new(),
                            payloads: BTreeMap::new(),
                        };
                        ScopeState::Ended {
                            end,
                            outputs: Vec::new(),
                        }
                    }
                    None => ScopeState::NotKnown,
                };
                bytes(&state)
            }
            "testscope.look_up" => {
                let ScopeKey { key } = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "bad look_up"))?;
                let state = match guard.entries.get(&key) {
                    Some(Entry::Running { cutoff_at }) => ScopeState::Running {
                        cutoff_at: *cutoff_at,
                    },
                    Some(Entry::Ended { end, outputs, .. }) => ScopeState::Ended {
                        end: end.clone(),
                        outputs: outputs.clone(),
                    },
                    None => ScopeState::NotKnown,
                };
                bytes(&state)
            }
            "testscope.output" => {
                let ask: ScopeOutputAsk = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "bad output ask"))?;
                let mode = match guard.entries.get(&ask.key) {
                    Some(Entry::Ended { payloads, .. }) => payloads.get(&ask.name).cloned(),
                    _ => None,
                };
                match mode {
                    Some(PayloadMode::Ready(data)) | Some(PayloadMode::Corrupt(data)) => {
                        let start = ask.from as usize;
                        let end = (ask.from + ask.len) as usize;
                        if end <= data.len() {
                            data[start..end].to_vec()
                        } else {
                            return Err(Refusal::new(words::OUTPUT_GONE, "short output"));
                        }
                    }
                    Some(PayloadMode::TransientError) => {
                        return Err(Refusal::new(
                            words::NO_SCOPE,
                            "output temporarily unavailable",
                        ));
                    }
                    None => {
                        return Err(Refusal::new(words::OUTPUT_GONE, "output gone"));
                    }
                }
            }
            "testscope.signal" => {
                let ScopeSignal { key, .. } = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "bad signal"))?;
                let state = match guard.entries.get(&key) {
                    Some(Entry::Running { cutoff_at }) => ScopeState::Running {
                        cutoff_at: *cutoff_at,
                    },
                    Some(Entry::Ended { end, outputs, .. }) => ScopeState::Ended {
                        end: end.clone(),
                        outputs: outputs.clone(),
                    },
                    None => ScopeState::NotKnown,
                };
                bytes(&state)
            }
            "testscope.forget" => bytes(&ScopeState::NotKnown),
            _ => return Err(Refusal::new(words::NO_SUCH_ENTRY, "unknown scope entry")),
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

// ---- Fixture wrapping Vault + real grants + narrow carrier + local issuer machine ----

struct Harness {
    v: Vault,
    scope: FakeScope,
    device: Keystore,
    lead: LetIn,
    carrier: LetIn,
    other_lead: LetIn,
    bystander: LetIn,
    room: Id,
    lead_grant: Id,
    intake_grant: GrantId,
    machine_id: Id,
    vault_id: Id,
    call_seq: u64,
}

struct PlacedJob {
    order: Id,
    ticket: JobTicket,
    task: Id,
    request: Id,
}

impl Harness {
    fn new() -> Self {
        let scope = FakeScope::default();
        let build = Build::default()
            .with_pack(tasks::declaration(), tasks::body())
            .with_pack(notes::declaration(), notes::body())
            .with_pack(talk::declaration(), talk::body())
            .with_pack(gpu::declaration(), gpu::body())
            .with_pack(FakeScope::declaration(), scope.clone());
        let mut v = Vault::open(build);
        v.install(&tasks::declaration());
        v.install(&notes::declaration());
        v.install(&talk::declaration());
        v.install(&gpu::declaration());
        v.install(&FakeScope::declaration());
        v.never_ask_for_reversible_work();

        let machine_id = v.this_machine().id;
        let vault_id = v
            .host()
            .gate()
            .open_report()
            .expect("open report")
            .vault
            .expect("vault id")
            .0;
        scope.set_machine(machine_id);

        done(
            v.set_signed_at(
                None,
                keys::SCOPE_FILLED_BY,
                SettingPlace::Machine(machine_id),
                Value::Text(SCOPE_PACK.as_str().into()),
            ),
            &Name::new("setting.set"),
        );
        done(
            v.set_signed_at(
                None,
                keys::MACHINE_EXECUTION,
                SettingPlace::Machine(machine_id),
                Value::Name(Name::new("on")),
            ),
            &Name::new("setting.set"),
        );

        let place = work_place();
        let reach = Reach::At(place);

        // GPU pack's Grant at work_place
        v.give(
            pack_holder(&gpu::PACK),
            None,
            &[tasks::verbs::GET, tasks::verbs::BRIEF, powers::READ],
            reach.clone(),
        );

        // Local issuer machine's Grant at work_place (ONLY observe + finish!)
        let this_machine = v.this_machine();
        v.give(
            this_machine,
            None,
            &[verbs::RESULT_OBSERVE, verbs::RESULT_FINISH],
            reach.clone(),
        );

        let mut device = Keystore::in_memory();
        let lead = Self::let_in_device(&mut v, &mut device, "Lead");
        let carrier = Self::let_in_device(&mut v, &mut device, "Carrier");
        let other_lead = Self::let_in_device(&mut v, &mut device, "OtherLead");
        let bystander = Self::let_in_device(&mut v, &mut device, "Bystander");

        // Lead's Grant at work_place
        v.give(
            Holder::person(lead.person),
            None,
            &[
                powers::READ,
                tasks::verbs::GET,
                tasks::verbs::BRIEF,
                tasks::verbs::DISPATCH,
                notes::verbs::CREATE,
                verbs::WORKLOAD_PIN,
                verbs::ORDER_AUTHORIZE,
                verbs::ORDER_READ,
                verbs::ORDER_BY_KEY,
                verbs::ORDER_BOUND,
                verbs::ORDER_CANCEL,
                verbs::OUTPUT_READ,
                talk::powers::POST,
                talk::powers::READ,
                verbs::RESULT_READ,
            ],
            reach.clone(),
        );

        // Carrier's delivery Grant at work_place (NO memory.read, NO roster/room read!)
        v.give(
            Holder::person(carrier.person),
            None,
            &[
                talk::powers::WAKE_READ,
                talk::powers::WAKE_TAKE,
                talk::powers::PLACE_ASKS,
                talk::powers::JOB_END,
                talk::powers::CARRY_ANSWER,
                verbs::RESULT_DELIVERY,
                verbs::RESULT_RECONCILE,
            ],
            reach.clone(),
        );

        // Carrier's separate intake Grant (revoked before delivery)
        v.give(
            Holder::person(carrier.person),
            None,
            &[
                verbs::ORDER_PLACE_BOUND,
                tasks::verbs::ACCEPT,
                tasks::verbs::GET,
                tasks::verbs::BRIEF,
                powers::READ,
            ],
            reach.clone(),
        );

        // Foreign lead at foreign_place AND same-place foreign lead checks
        v.give(
            Holder::person(other_lead.person),
            None,
            &[
                powers::READ,
                verbs::ORDER_READ,
                verbs::OUTPUT_READ,
                verbs::RESULT_READ,
                verbs::RESULT_DELIVERY,
            ],
            Reach::At(foreign_place()),
        );
        v.give(
            Holder::person(bystander.person),
            None,
            &[
                powers::READ,
                verbs::RESULT_READ,
                verbs::RESULT_DELIVERY,
                verbs::RESULT_RECONCILE,
                talk::powers::JOB_END,
            ],
            reach.clone(),
        );

        let shown: grant::Shown = v.owner(grant::SHOW, &(), core_vault::log::log_place());
        let lead_grant = shown
            .grants
            .iter()
            .find(|(g, _)| {
                g.holder == Holder::person(lead.person)
                    && g.powers.contains(&verbs::ORDER_AUTHORIZE)
            })
            .unwrap()
            .0
            .id
            .0;
        let intake_grant = shown
            .grants
            .iter()
            .find(|(g, _)| {
                g.holder == Holder::person(carrier.person)
                    && g.powers.contains(&verbs::ORDER_PLACE_BOUND)
            })
            .unwrap()
            .0
            .id;

        // Room at work_place with lead + carrier + bystander
        let room = Self::owner_make_room(&mut v, place);
        Self::owner_add_to_room(&mut v, place, room, lead.person.0);
        Self::owner_add_to_room(&mut v, place, room, carrier.person.0);
        Self::owner_add_to_room(&mut v, place, room, bystander.person.0);

        Self {
            v,
            scope,
            device,
            lead,
            carrier,
            other_lead,
            bystander,
            room,
            lead_grant,
            intake_grant,
            machine_id,
            vault_id,
            call_seq: 0,
        }
    }

    fn let_in_device(v: &mut Vault, device: &mut Keystore, label: &str) -> LetIn {
        let place = core_vault::log::log_place();
        let invited: people_verb::Invited = v.owner(
            people_verb::INVITE,
            &people_verb::InviteArgs {
                kind: PersonKind::Human,
                label: label.into(),
                lasts: 86_400_000,
                by_link: false,
                asks_account: false,
            },
            place,
        );
        done(
            v.owner_answer(
                people_verb::ACCEPT,
                &people_verb::InvitationArgs {
                    invitation: invited.invitation,
                },
                place,
            ),
            &people_verb::ACCEPT,
        );
        let vault = v.host().gate().open_report().expect("open report").vault;
        let key = device.generate();
        let public = device.public(&key).expect("device public key");
        let possession = device
            .sign(
                &key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(vault, invited.person, public, KeyClass::Device),
            )
            .expect("sign possession");
        let enrol = v.owner_answer(
            people_verb::ENROL_KEY,
            &people_verb::EnrolKeyArgs {
                person: invited.person,
                key: public,
                class: KeyClass::Device,
                possession: Some(possession),
            },
            place,
        );
        v.done_or_confirmed(enrol, &people_verb::ENROL_KEY);
        LetIn {
            person: invited.person,
            key,
        }
    }

    fn call_as<T: Serialize>(
        &mut self,
        who: KeyHandle,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        self.call_frame(who, verb, frame(bytes(args)), place)
    }

    fn call_frame(
        &mut self,
        who: KeyHandle,
        verb: Name,
        input: ActInput,
        place: Place,
    ) -> CallAnswer {
        self.v.machine.later(10);
        let call = self.next_call(verb.as_str());
        let challenge = self.v.host().challenge(call);
        let signer = self
            .device
            .signer_for(&who, core_people::proof::PURPOSE_CALLER_PROOF)
            .expect("person signer");
        let presented = Presented::Key {
            key: signer.public(),
            signature: signer.sign(&challenge.message()),
        };
        self.v.host().call(CallReq {
            call,
            verb,
            input: input.encode(),
            presented,
            for_whom: None,
            place,
        })
    }

    fn done_by<T: Serialize, O: DeserializeOwned>(
        &mut self,
        who: Option<KeyHandle>,
        verb: Name,
        args: &T,
        place: Place,
    ) -> O {
        let answer = match who {
            Some(key) => self.call_as(key, verb.clone(), args, place),
            None => self.v.owner_answer(verb.clone(), args, place),
        };
        decode(&done(answer, &verb).0)
    }

    fn owner_make_room(v: &mut Vault, place: Place) -> Id {
        let input = ActInput {
            place: Some(place),
            args: bytes(&scope::Nothing),
            ..Default::default()
        };
        decode(
            &done(
                v.owner_frame(scope::MAKE_ROOM, input, place),
                &scope::MAKE_ROOM,
            )
            .0,
        )
    }

    fn owner_add_to_room(v: &mut Vault, place: Place, room: Id, who: Id) {
        let add = scope::RoomAdd {
            room,
            who,
            history: scope::History::Full,
            role: None,
        };
        let input = ActInput {
            place: Some(place),
            args: bytes(&add),
            ..Default::default()
        };
        done(
            v.owner_frame(scope::ADD_TO_ROOM, input, place),
            &scope::ADD_TO_ROOM,
        );
    }

    fn owner_remove_from_room(&mut self, who: Id) {
        let place = work_place();
        let rem = scope::RoomMember {
            room: self.room,
            who,
        };
        let input = ActInput {
            place: Some(place),
            args: bytes(&rem),
            ..Default::default()
        };
        done(
            self.v.owner_frame(scope::REMOVE_FROM_ROOM, input, place),
            &scope::REMOVE_FROM_ROOM,
        );
    }

    fn revoke_carrier_intake(&mut self) {
        done(
            self.v.owner_answer(
                grant::TAKE_BACK,
                &core_grant::fold::TakeBack {
                    grant: self.intake_grant,
                },
                core_vault::log::log_place(),
            ),
            &grant::TAKE_BACK,
        );
    }

    fn next_call(&mut self, tag: &str) -> CallId {
        self.call_seq += 1;
        CallId::of(&[format!("test-call-{tag}-{}", self.call_seq).as_bytes()])
    }

    fn call_as_machine<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
        let call = self.next_call(verb.as_str());
        let challenge = self.v.host().challenge(call);
        let machine_pub = self
            .v
            .host()
            .gate()
            .peer_signer()
            .expect("machine peer signer")
            .public();
        let keys_dir = self.v.machine.keys();
        let ks = Keystore::read(&keys_dir).expect("read machine keystore");
        let signer = ks
            .signer_for(
                &KeyHandle(machine_pub.id()),
                core_people::proof::PURPOSE_CALLER_PROOF,
            )
            .expect("machine caller signer");
        let presented = Presented::Key {
            key: machine_pub,
            signature: signer.sign(&challenge.message()),
        };
        let req = CallReq {
            call,
            verb,
            input: frame(bytes(args)).encode(),
            presented,
            for_whom: None,
            place,
        };
        self.v.host().call(req)
    }

    fn call_as_person_named(
        &mut self,
        who: KeyHandle,
        call_name: &str,
        verb: Name,
        input: ActInput,
        place: Place,
    ) -> CallAnswer {
        let call = CallId::of(&[call_name.as_bytes()]);
        let challenge = self.v.host().challenge(call);
        let signer = self
            .device
            .signer_for(&who, core_people::proof::PURPOSE_CALLER_PROOF)
            .expect("person signer");
        let presented = Presented::Key {
            key: signer.public(),
            signature: signer.sign(&challenge.message()),
        };
        self.v.host().call(CallReq {
            call,
            verb,
            input: input.encode(),
            presented,
            for_whom: None,
            place,
        })
    }

    fn place_bound_job(&mut self, label: &str, accept_task: bool) -> PlacedJob {
        let place = work_place();
        let mut create = task::CreateArgs::line(&format!("Score {label}"));
        create.brief.objective = format!("Evaluate {label}");
        let created: task::Created = self.v.owner(tasks::verbs::CREATE, &create, place);
        let _dispatched: task::Dispatched = self.done_by(
            Some(self.lead.key),
            tasks::verbs::DISPATCH,
            &task::DispatchArgs {
                gives: vec![task::AssignArgs {
                    task: created.task,
                    to: self.carrier.person.0,
                }],
            },
            place,
        );
        let mut attempt = None;
        if accept_task {
            let moved: task::Moved = self.done_by(
                Some(self.carrier.key),
                tasks::verbs::ACCEPT,
                &task::TaskRef { task: created.task },
                place,
            );
            assert_eq!(moved.state, task::TaskState::Taken);
            attempt = moved.attempt;
        }
        let query = DispatchQuery {
            task: created.task,
            dispatch_view: true,
        };
        let get_bytes = done(
            self.call_frame(
                self.lead.key,
                tasks::verbs::GET,
                frame(bytes(&query)),
                place,
            ),
            &tasks::verbs::GET,
        )
        .0;
        let (prefix, len) = get_bytes.split_last_chunk::<4>().unwrap();
        let (_, tail) = prefix.split_at(prefix.len() - u32::from_le_bytes(*len) as usize);
        let assignment: DispatchSeen = decode::<Option<DispatchSeen>>(tail).unwrap();

        let input_hash = file_hash(format!("dataset-{label}").as_bytes());
        let pin = WorkloadPin {
            spec: format!("spec-{label}").into_bytes(),
            scope_form: Name::new("test.cpu"),
            args: vec![
                "run_eval".into(),
                "model-alpha".into(),
                "rev-1".into(),
                "exact".into(),
                "data.bin".into(),
                hex::encode(&input_hash),
            ],
            request: Request {
                threads: 1,
                memory_mib: 512,
                disk_mib: 256,
                devices: Vec::new(),
                tools: Vec::new(),
                whole_machine: false,
            },
            network: NETWORK_NONE,
            require: REQUIRE_DEFAULT.to_vec(),
            outputs: vec!["verdict.txt".into(), "metrics.json".into()],
            retry_safe: false,
            resumable: false,
        };
        let WorkloadRef { workload } =
            self.done_by(Some(self.lead.key), verbs::WORKLOAD_PIN, &pin, place);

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
            self.done_by(Some(self.lead.key), notes::verbs::CREATE, &note_args, place);

        let target = ReturnPath {
            place,
            lead: self.lead.person.0,
            carrier: self.carrier.person.0,
            room: self.room,
            request,
            task: created.task,
            dispatch: assignment.given,
            attempt,
            grant: self.lead_grant,
        };
        let ticket = JobTicket {
            ticket: ticket_id,
            target,
            assignment,
            need: format!("Need result for {label}"),
            prompt: format!("Run evaluation for {label}"),
            difficulty: Difficulty::Easy,
            deliverable: "verdict.txt".into(),
            budget: 60,
            unit: "gpu.compute_seconds".into(),
            deadline: Moment(self.v.now() + 600_000),
            entry: "run_eval".into(),
            inputs: vec![("data.bin".into(), input_hash)],
            model: "model-alpha".into(),
            revision: "rev-1".into(),
            rule: "exact".into(),
            verdict_file: "verdict.txt".into(),
            recipient: self.lead.person.0,
            order: PlaceArgs {
                workload,
                request: None,
                cutoff_ms: Some(60_000),
                limits: Limits::default(),
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Until(Moment(self.v.now() + 120_000)),
                retry_on: Vec::new(),
                rent_from: None,
                after: None,
                output_to: Some(request),
            },
        };
        let auth_id: Id = self.done_by(Some(self.lead.key), verbs::ORDER_AUTHORIZE, &ticket, place);
        assert_eq!(auth_id, ticket_id);

        let outcome: OrderOutcome = self.done_by(
            Some(self.carrier.key),
            verbs::ORDER_PLACE_BOUND,
            &Redemption {
                ticket: ticket_id,
                request,
                expected: Some(ticket.clone()),
            },
            place,
        );
        PlacedJob {
            order: outcome.order,
            ticket,
            task: created.task,
            request,
        }
    }

    fn serve_pass(&mut self) -> PassReport {
        self.v.owner(jobs::LOOP_SERVE, &(), work_place())
    }

    fn place_pass(&mut self) -> PassReport {
        self.v.owner(jobs::LOOP_PLACE, &(), work_place())
    }

    fn read_order(&mut self, order: Id) -> OrderSeen {
        self.done_by(
            Some(self.lead.key),
            verbs::ORDER_READ,
            &OrderRef { order },
            work_place(),
        )
    }

    fn with_closed_gate<R>(&mut self, f: impl FnOnce(&mut Gate) -> R) -> R {
        let now = self.v.now();
        let data = self.v.machine.data();
        let keys = self.v.machine.keys();
        let compiled = self.v.build.compiled.clone();
        let bodies = self.v.build.bodies.clone();
        self.v.close();
        let out = {
            let ks = Keystore::open(&keys).expect("open keystore");
            let times = Times {
                recording: Moment(now),
                authority: Moment(now),
            };
            let args = OpenArgs::new(StoreAt::Folder(data), ks, times)
                .compiled(compiled)
                .bodies(bodies)
                .start(Start::OwnersKey);
            let mut gate = Gate::open_existing(args.into()).expect("open existing gate");
            assert_eq!(gate.machine(), self.machine_id);
            assert_eq!(
                MachineId::of_key(&gate.peer_signer().expect("peer signer").public()).0,
                self.machine_id
            );
            f(&mut gate)
        };
        self.v.reopen();
        out
    }

    fn open_compute_line(&mut self, cap: i64) -> (LineId, Unit) {
        let unit = Unit::new(UnitClass::ComputeSeconds, Name::new("gpu.compute_seconds"));
        let line = self
            .v
            .open_line_with_cap(self.lead.person, unit.clone(), work_place(), cap);
        (line, unit)
    }

    fn reserve_and_start_meter(
        &mut self,
        line: LineId,
        unit: &Unit,
        effect: Id,
        order: Id,
        quote_seconds: u64,
        call_tag: &str,
    ) -> Admission {
        let lead = self.lead;
        let place = work_place();
        let now = self.v.now();
        let signer = self
            .device
            .signer_for(&self.lead.key, core_people::proof::PURPOSE_CALLER_PROOF)
            .expect("lead device signer");
        self.with_closed_gate(|gate| {
            let times = Times {
                recording: Moment(now),
                authority: Moment(now),
            };
            let call = CallId::of(&[call_tag.as_bytes()]);
            let challenge = gate.challenge_for(call, times);
            let meter_note = notes::forms::CreateArgs {
                kind: "observation".into(),
                title: format!("meter-start-{call_tag}"),
                text: format!("metered attempt for order {}", order.to_hex()),
                tags: vec!["meter-test".into()],
                about: Vec::new(),
                overrides: Default::default(),
                source: Source::UserStated,
                written_from: Vec::new(),
                origin: None,
            };
            let req = CallReq {
                call,
                verb: notes::verbs::CREATE,
                input: frame(bytes(&meter_note)).encode(),
                presented: Presented::Key {
                    key: signer.public(),
                    signature: signer.sign(&challenge.message()),
                },
                for_whom: None,
                place,
            };
            let quote = MeterQuote {
                request: IssuerRequest {
                    issuer: MachineId(gate.machine()),
                    generation: 1,
                    hold: HoldRequest {
                        line,
                        amount: quote_seconds,
                        unit: unit.clone(),
                        held_for: HeldFor::Act(call.0),
                    },
                },
                effect,
                client: MachineId(gate.machine()),
                person: lead.person.0,
                provider: "home".into(),
                account: "local".into(),
                parents: Vec::new(),
                mode: MeterMode::Measured,
                quantum_ms: 1_000,
                units: 1,
                restrictions: Vec::new(),
            };
            let admission = gate
                .reserve_metered(&req, &quote, times)
                .expect("reserve metered");
            assert_eq!(
                gate.read_metered(effect, times).unwrap().unwrap().stage,
                MeterStage::Held
            );
            done(
                gate.call_metered(req, &quote, &admission, times),
                &notes::verbs::CREATE,
            );
            assert_eq!(
                gate.read_metered(effect, times).unwrap().unwrap().stage,
                MeterStage::Accepted
            );
            admission
        })
    }

    fn settle_meter(
        &mut self,
        admission: &Admission,
        evidence: Id,
        start: Moment,
        empty: Moment,
    ) -> Receipt {
        let now = self.v.now();
        self.with_closed_gate(|gate| {
            let times = Times {
                recording: Moment(now),
                authority: Moment(now),
            };
            let end = MeterEnd::Measured {
                evidence,
                start,
                empty,
            };
            let receipt = gate
                .finish_metered(&admission.lease, &end, times)
                .expect("finish metered");
            assert!(receipt.changed.contains(&hold_key(&admission.lease.hold)));
            let replay = gate
                .finish_metered(&admission.lease, &end, times)
                .expect("idempotent finish replay");
            assert_eq!(replay, receipt);
            let conflict = MeterEnd::Measured {
                evidence: tid("conflicting-meter-ev"),
                start,
                empty: Moment(empty.0 + 1_000),
            };
            assert!(
                gate.finish_metered(&admission.lease, &conflict, times)
                    .is_err()
            );
            let reading = gate
                .read_metered(admission.lease.effect, times)
                .unwrap()
                .unwrap();
            assert_eq!(reading.stage, MeterStage::Settled);
            assert_eq!(reading.hold.charged, (empty.0 - start.0).div_ceil(1_000));
            assert_eq!(reading.count.held, 0);
            assert!(reading.receipts.iter().any(|r| r.id == receipt.id));
            receipt
        })
    }

    fn make_charge_ref(admission: &Admission, receipt: &Receipt, unit: &Unit) -> ChargeRef {
        ChargeRef {
            line: admission.lease.line.0,
            generation: admission.lease.generation,
            hold: admission.lease.hold.0,
            take: admission.lease.take,
            effect: admission.lease.effect,
            receipt: receipt.id.0,
            unit: unit.name.as_str().to_string(),
        }
    }
}

#[test]
fn cost_before_return() {
    let mut h = Harness::new();
    let (line, unit) = h.open_compute_line(100);
    let job = h.place_bound_job("cost-before-return", false);

    // Place attempt 1 and reserve metered hold before launch
    h.serve_pass();
    let placed = h.place_pass();
    assert_eq!(placed.placed, vec![(job.order, 1, h.machine_id)]);
    let seen = h.read_order(job.order);
    let placement = seen.placements[0].1.clone();
    let admission =
        h.reserve_and_start_meter(line, &unit, placement.key, job.order, 10, "meter-cbr-1");

    // Launch attempt 1
    let served = h.serve_pass();
    assert_eq!(served.launched, vec![(job.order, 1)]);
    let launched_seen = h.read_order(job.order);
    let start = launched_seen.attempts[0].1.started_at;

    // Advance 2500ms; scope finishes, but output fetch transiently fails (outputs owed)
    h.v.machine.later(2_500);
    let empty = Moment(start.0 + 2_500);
    let end = End {
        cause: words::EXITED,
        occupied_ms: 2_500,
        exit: Some(0),
        checkpoint: None,
    };
    let verdict_bytes = b"pass: delta=+0.15\n".to_vec();
    let metrics_bytes = b"{\"score\":0.92}".to_vec();
    let scope_outputs = h.scope.finish_pending_bytes(
        placement.key,
        end.clone(),
        vec![
            ("verdict.txt".into(), verdict_bytes.clone()),
            ("metrics.json".into(), metrics_bytes.clone()),
        ],
    );
    h.serve_pass();
    let owed_seen = h.read_order(job.order);
    assert!(owed_seen.attempts[0].1.end.is_none());
    assert!(owed_seen.attempts[0].1.output_owed_since.is_some());

    // Settle meter once (ceil(2500/1000) = 3 seconds; 7 returned)
    let ev_id = tid("ev-cbr-1");
    let receipt = h.settle_meter(&admission, ev_id, start, empty);
    let line_seen: line_verb::LineSeen =
        h.v.owner(line_verb::READ, &line_verb::LineArgs { line }, work_place());
    assert_eq!((line_seen.held, line_seen.spent), (0, 3));

    let evidence = EndEvidence {
        attempt: AttemptRef {
            order: job.order,
            n: 1,
        },
        key: placement.key,
        machine: placement.machine,
        devices: placement.devices.clone(),
        start,
        empty,
        end: end.clone(),
        evidence: ev_id,
        evaluated_model: job.ticket.model.clone(),
        worker_model: None,
        outputs: scope_outputs,
        charge: Some(Harness::make_charge_ref(&admission, &receipt, &unit)),
    };

    // Lead, carrier, and Owner cannot call gpu.result.observe or gpu.result.finish
    assert_eq!(
        refused(h.call_as(h.lead.key, verbs::RESULT_OBSERVE, &evidence, work_place()))
            .word
            .as_str(),
        "grant.missing_power"
    );
    assert_eq!(
        refused(h.call_as(
            h.carrier.key,
            verbs::RESULT_OBSERVE,
            &evidence,
            work_place()
        ))
        .word
        .as_str(),
        "grant.missing_power"
    );
    assert_eq!(
        refused(h.v.owner_answer(verbs::RESULT_OBSERVE, &evidence, work_place())).word,
        words::RESULT_DENIED
    );

    // Feed verified end TWICE as local issuer machine -> same Cost, no double booking
    let first_cost: Cost = decode(
        &done(
            h.call_as_machine(verbs::RESULT_OBSERVE, &evidence, work_place()),
            &verbs::RESULT_OBSERVE,
        )
        .0,
    );
    assert_eq!(first_cost.seconds, 3);
    assert_eq!(first_cost.cash, 0);
    assert_eq!(first_cost.observed, evidence);

    let replay_cost: Cost = decode(
        &done(
            h.call_as_machine(verbs::RESULT_OBSERVE, &evidence, work_place()),
            &verbs::RESULT_OBSERVE,
        )
        .0,
    );
    assert_eq!(replay_cost, first_cost);

    // Conflicting evidence on already observed metered attempt -> gpu.result_conflict
    let mut bad_ev = evidence.clone();
    bad_ev.evidence = tid("other-ev");
    assert_eq!(
        refused(h.call_as_machine(verbs::RESULT_OBSERVE, &bad_ev, work_place())).word,
        words::RESULT_CONFLICT
    );

    // Finish before outputs return -> gpu.result_pending, no publication
    let finish_req = Finish {
        order: job.order,
        last: Some(1),
        verdict: "pass: delta=+0.15".into(),
    };
    assert_eq!(
        refused(h.call_as_machine(verbs::RESULT_FINISH, &finish_req, work_place())).word,
        words::RESULT_PENDING
    );

    // Interrupt (reopen) before terminal commit: cost persists, result/report absent, unread false
    h.v.reopen();
    let pre: ResultSeen = h.done_by(
        Some(h.lead.key),
        verbs::RESULT_READ,
        &OrderRef { order: job.order },
        work_place(),
    );
    assert_eq!(pre.costs, vec![first_cost.clone()]);
    assert!(pre.result.is_none());
    assert!(pre.report.is_none());
    assert!(!pre.unread);
    let pre_delivery: Option<Report> = h.done_by(
        Some(h.carrier.key),
        verbs::RESULT_DELIVERY,
        &OrderRef { order: job.order },
        work_place(),
    );
    assert!(pre_delivery.is_none());

    // Now outputs arrive -> serve + place close order -> finish publishes atomically
    h.scope
        .deliver_output(placement.key, "verdict.txt", verdict_bytes);
    h.scope
        .deliver_output(placement.key, "metrics.json", metrics_bytes);
    h.serve_pass();
    h.place_pass();

    let published: ResultRecord = decode(
        &done(
            h.call_as_machine(verbs::RESULT_FINISH, &finish_req, work_place()),
            &verbs::RESULT_FINISH,
        )
        .0,
    );
    assert_eq!(published.order, job.order);
    assert_eq!(published.state, OrderState::Done);
    assert_eq!(published.verdict, "pass: delta=+0.15");
    assert_eq!(published.costs, vec![first_cost]);
    assert_eq!(published.outputs.len(), 2);

    // Reopen and verify full joined readback
    h.v.reopen();
    let after: ResultSeen = h.done_by(
        Some(h.lead.key),
        verbs::RESULT_READ,
        &OrderRef { order: job.order },
        work_place(),
    );
    assert_eq!(after.order, h.read_order(job.order));
    assert_eq!(after.result, Some(published.clone()));
    let rep = after.report.expect("report present");
    assert_eq!(rep.id, published.report);
    assert_eq!(rep.status, Delivery::Due);
    assert_eq!(
        rep.call,
        format!("job-end/{}/{}", h.vault_id.to_hex(), job.order.to_hex())
    );
    assert!(after.unread);
}

#[test]
fn one_terminal_result() {
    let mut h = Harness::new();

    // 1. Place two jobs and publish in REVERSE order (job2 before job1)
    let job1 = h.place_bound_job("reverse-1", false);
    let job2 = h.place_bound_job("reverse-2", false);
    h.serve_pass();
    h.place_pass();
    h.serve_pass();

    for (job, tag, verdict) in [(&job2, "rev2", "ok-second"), (&job1, "rev1", "ok-first")] {
        let seen = h.read_order(job.order);
        let pl = seen.placements[0].1.clone();
        let start = seen.attempts[0].1.started_at;
        h.v.machine.later(1_001);
        let empty = Moment(start.0 + 1_001);
        let end = End {
            cause: words::EXITED,
            occupied_ms: 1_001,
            exit: Some(0),
            checkpoint: None,
        };
        let outs = h.scope.finish_with(
            pl.key,
            end.clone(),
            vec![(
                "verdict.txt".into(),
                PayloadMode::Ready(format!("{verdict}\n").into_bytes()),
            )],
        );
        h.serve_pass();
        h.place_pass();

        let ev = EndEvidence {
            attempt: AttemptRef {
                order: job.order,
                n: 1,
            },
            key: pl.key,
            machine: pl.machine,
            devices: pl.devices,
            start,
            empty,
            end,
            evidence: tid(tag),
            evaluated_model: job.ticket.model.clone(),
            worker_model: None,
            outputs: outs,
            charge: None,
        };
        let cost: Cost = decode(
            &done(
                h.call_as_machine(verbs::RESULT_OBSERVE, &ev, work_place()),
                &verbs::RESULT_OBSERVE,
            )
            .0,
        );
        assert_eq!((cost.seconds, cost.cash), (2, 0));

        // Forged, multiline, and >256-byte verdicts refused with gpu.result_invalid
        for bad in [
            "forged-verdict".to_string(),
            format!("{verdict}\nextra"),
            "x".repeat(257),
            String::new(),
        ] {
            assert_eq!(
                refused(h.call_as_machine(
                    verbs::RESULT_FINISH,
                    &Finish {
                        order: job.order,
                        last: Some(1),
                        verdict: bad
                    },
                    work_place(),
                ))
                .word,
                words::RESULT_INVALID
            );
        }

        let finish_req = Finish {
            order: job.order,
            last: Some(1),
            verdict: verdict.into(),
        };
        let rec: ResultRecord = decode(
            &done(
                h.call_as_machine(verbs::RESULT_FINISH, &finish_req, work_place()),
                &verbs::RESULT_FINISH,
            )
            .0,
        );
        assert_eq!(rec.verdict, verdict);
        // Identical retry returns identical record
        let retry: ResultRecord = decode(
            &done(
                h.call_as_machine(verbs::RESULT_FINISH, &finish_req, work_place()),
                &verbs::RESULT_FINISH,
            )
            .0,
        );
        assert_eq!(retry, rec);
        // Changed verdict after publication is refused
        assert_eq!(
            refused(h.call_as_machine(
                verbs::RESULT_FINISH,
                &Finish {
                    order: job.order,
                    last: Some(1),
                    verdict: "changed".into()
                },
                work_place(),
            ))
            .word,
            words::RESULT_CONFLICT
        );
    }

    // 2. Corrupt output refused with gpu.result_invalid, no publication
    let job_corrupt = h.place_bound_job("corrupt-out", false);
    h.place_pass();
    h.serve_pass();
    let seen = h.read_order(job_corrupt.order);
    let pl = seen.placements[0].1.clone();
    let start = seen.attempts[0].1.started_at;
    let empty = Moment(start.0 + 500);
    let end = End {
        cause: words::EXITED,
        occupied_ms: 500,
        exit: Some(0),
        checkpoint: None,
    };
    let outs = h.scope.finish_corrupt(
        pl.key,
        end.clone(),
        "verdict.txt",
        b"good",
        b"evil".to_vec(),
    );
    h.serve_pass();
    h.place_pass();
    let ev = EndEvidence {
        attempt: AttemptRef {
            order: job_corrupt.order,
            n: 1,
        },
        key: pl.key,
        machine: pl.machine,
        devices: pl.devices,
        start,
        empty,
        end,
        evidence: tid("ev-corrupt"),
        evaluated_model: job_corrupt.ticket.model.clone(),
        worker_model: None,
        outputs: outs,
        charge: None,
    };
    done(
        h.call_as_machine(verbs::RESULT_OBSERVE, &ev, work_place()),
        &verbs::RESULT_OBSERVE,
    );
    assert_eq!(
        refused(h.call_as_machine(
            verbs::RESULT_FINISH,
            &Finish {
                order: job_corrupt.order,
                last: Some(1),
                verdict: "good".into()
            },
            work_place(),
        ))
        .word,
        words::RESULT_INVALID
    );

    // 3. Missing mandatory verdict at exit 0 -> gpu.result_invalid
    let job_missing = h.place_bound_job("missing-verdict", false);
    h.place_pass();
    h.serve_pass();
    let seen = h.read_order(job_missing.order);
    let pl = seen.placements[0].1.clone();
    let start = seen.attempts[0].1.started_at;
    let empty = Moment(start.0 + 500);
    let end = End {
        cause: words::EXITED,
        occupied_ms: 500,
        exit: Some(0),
        checkpoint: None,
    };
    let outs = h.scope.finish_with(pl.key, end.clone(), Vec::new());
    h.serve_pass();
    h.place_pass();
    let ev = EndEvidence {
        attempt: AttemptRef {
            order: job_missing.order,
            n: 1,
        },
        key: pl.key,
        machine: pl.machine,
        devices: pl.devices,
        start,
        empty,
        end,
        evidence: tid("ev-missing"),
        evaluated_model: job_missing.ticket.model.clone(),
        worker_model: None,
        outputs: outs,
        charge: None,
    };
    done(
        h.call_as_machine(verbs::RESULT_OBSERVE, &ev, work_place()),
        &verbs::RESULT_OBSERVE,
    );
    assert_eq!(
        refused(h.call_as_machine(
            verbs::RESULT_FINISH,
            &Finish {
                order: job_missing.order,
                last: Some(1),
                verdict: "ok".into()
            },
            work_place(),
        ))
        .word,
        words::RESULT_INVALID
    );

    // 4. Cancel-before-placement: gpu.cancelled with no attempts and zero cost; third spelling refused
    let job_cancel = h.place_bound_job("cancel-before", false);
    let cancelled: OrderOutcome = h.done_by(
        Some(h.lead.key),
        verbs::ORDER_CANCEL,
        &CancelArgs {
            order: job_cancel.order,
            why: words::CANCELLED,
            key: None,
        },
        work_place(),
    );
    assert_eq!(cancelled.state, OrderState::Cancelled);
    assert_eq!(
        refused(h.call_as_machine(
            verbs::RESULT_FINISH,
            &Finish {
                order: job_cancel.order,
                last: None,
                verdict: "aborted".into()
            },
            work_place(),
        ))
        .word,
        words::RESULT_INVALID
    );
    let cancel_rec: ResultRecord = decode(
        &done(
            h.call_as_machine(
                verbs::RESULT_FINISH,
                &Finish {
                    order: job_cancel.order,
                    last: None,
                    verdict: words::CANCELLED.as_str().into(),
                },
                work_place(),
            ),
            &verbs::RESULT_FINISH,
        )
        .0,
    );
    assert_eq!(cancel_rec.state, OrderState::Cancelled);
    assert!(cancel_rec.costs.is_empty());
    assert!(cancel_rec.outputs.is_empty());

    // 5. Stopped child after placement carries end cause or gpu.cancelled (not third spelling)
    let job_stop = h.place_bound_job("stopped-child", false);
    h.place_pass();
    h.serve_pass();
    let _: OrderOutcome = h.done_by(
        Some(h.lead.key),
        verbs::ORDER_CANCEL,
        &CancelArgs {
            order: job_stop.order,
            why: words::STOPPED,
            key: None,
        },
        work_place(),
    );
    // Stop evidence not collected yet -> cannot finish
    assert_eq!(
        refused(h.call_as_machine(
            verbs::RESULT_FINISH,
            &Finish {
                order: job_stop.order,
                last: Some(1),
                verdict: "gpu.stopped".into()
            },
            work_place(),
        ))
        .word,
        words::RESULT_INVALID
    );
    h.serve_pass();
    // Stopping but not yet ended -> still cannot finish
    assert_eq!(
        refused(h.call_as_machine(
            verbs::RESULT_FINISH,
            &Finish {
                order: job_stop.order,
                last: Some(1),
                verdict: "gpu.stopped".into()
            },
            work_place(),
        ))
        .word,
        words::RESULT_INVALID
    );
    h.serve_pass();
    h.place_pass();
    let stop_seen = h.read_order(job_stop.order);
    assert_eq!(stop_seen.state.state, OrderState::Cancelled);
    let pl = stop_seen.placements[0].1.clone();
    let att = stop_seen.attempts[0].1.clone();
    let end = att.end.clone().expect("stopped end");
    let stop_ev = EndEvidence {
        attempt: AttemptRef {
            order: job_stop.order,
            n: 1,
        },
        key: pl.key,
        machine: pl.machine,
        devices: pl.devices,
        start: att.started_at,
        empty: Moment(att.started_at.0 + end.occupied_ms),
        end: end.clone(),
        evidence: tid("ev-stop"),
        evaluated_model: job_stop.ticket.model.clone(),
        worker_model: None,
        outputs: Vec::new(),
        charge: None,
    };
    done(
        h.call_as_machine(verbs::RESULT_OBSERVE, &stop_ev, work_place()),
        &verbs::RESULT_OBSERVE,
    );
    assert_eq!(
        refused(h.call_as_machine(
            verbs::RESULT_FINISH,
            &Finish {
                order: job_stop.order,
                last: Some(1),
                verdict: "killed".into()
            },
            work_place(),
        ))
        .word,
        words::RESULT_INVALID
    );
    let stop_rec: ResultRecord = decode(
        &done(
            h.call_as_machine(
                verbs::RESULT_FINISH,
                &Finish {
                    order: job_stop.order,
                    last: Some(1),
                    verdict: end.cause.as_str().into(),
                },
                work_place(),
            ),
            &verbs::RESULT_FINISH,
        )
        .0,
    );
    assert_eq!(stop_rec.state, OrderState::Cancelled);
    assert_eq!(stop_rec.verdict, words::STOPPED.as_str());

    // 6. Reassigned (stale) task try: immutable accepted binding joined; task NOT finished for successor
    let job_stale = h.place_bound_job("reassigned-try", true);
    let original_attempt = job_stale.ticket.target.attempt.expect("accepted task try");
    h.place_pass();
    h.serve_pass();
    let moved: task::Moved = h.v.owner(
        tasks::verbs::REASSIGN,
        &task::AssignArgs {
            task: job_stale.task,
            to: h.bystander.person.0,
        },
        work_place(),
    );
    assert_eq!(moved.state, task::TaskState::Assigned);

    let seen = h.read_order(job_stale.order);
    let pl = seen.placements[0].1.clone();
    let start = seen.attempts[0].1.started_at;
    let end = End {
        cause: words::EXITED,
        occupied_ms: 1_000,
        exit: Some(0),
        checkpoint: None,
    };
    let outs = h.scope.finish_with(
        pl.key,
        end.clone(),
        vec![(
            "verdict.txt".into(),
            PayloadMode::Ready(b"stale-done".to_vec()),
        )],
    );
    h.serve_pass();
    h.place_pass();
    done(
        h.call_as_machine(
            verbs::RESULT_OBSERVE,
            &EndEvidence {
                attempt: AttemptRef {
                    order: job_stale.order,
                    n: 1,
                },
                key: pl.key,
                machine: pl.machine,
                devices: pl.devices,
                start,
                empty: Moment(start.0 + 1_000),
                end,
                evidence: tid("ev-stale"),
                evaluated_model: job_stale.ticket.model.clone(),
                worker_model: None,
                outputs: outs,
                charge: None,
            },
            work_place(),
        ),
        &verbs::RESULT_OBSERVE,
    );
    let stale_rec: ResultRecord = decode(
        &done(
            h.call_as_machine(
                verbs::RESULT_FINISH,
                &Finish {
                    order: job_stale.order,
                    last: Some(1),
                    verdict: "stale-done".into(),
                },
                work_place(),
            ),
            &verbs::RESULT_FINISH,
        )
        .0,
    );
    assert_eq!(stale_rec.target.attempt, Some(original_attempt));
    let task_now: task::TaskSeen = h.done_by(
        Some(h.lead.key),
        tasks::verbs::GET,
        &task::TaskRef {
            task: job_stale.task,
        },
        work_place(),
    );
    assert_eq!(task_now.state, task::TaskState::Assigned);
    assert!(!task_now.state.is_end());
    assert_eq!(task_now.assignee, Some(h.bystander.person.0));
    assert_eq!(task_now.attempt, None);
    assert_eq!(task_now.result, None);
    assert_eq!(task_now.done_at, None);

    // 7. Foreign lead isolation (other place -> gpu.no_such_order; same-place bystander -> gpu.result_denied)
    assert_eq!(
        refused(h.call_as(
            h.other_lead.key,
            verbs::RESULT_READ,
            &OrderRef { order: job1.order },
            foreign_place(),
        ))
        .word,
        words::NO_SUCH_ORDER
    );
    assert_eq!(
        refused(h.call_as(
            h.other_lead.key,
            verbs::RESULT_DELIVERY,
            &OrderRef { order: job1.order },
            foreign_place(),
        ))
        .word,
        words::NO_SUCH_ORDER
    );
    assert_eq!(
        refused(h.call_as(
            h.other_lead.key,
            verbs::OUTPUT_READ,
            &OutputAsk {
                order: job1.order,
                n: 1,
                name: None,
                from: 0,
                len: 0
            },
            foreign_place(),
        ))
        .word,
        words::NO_SUCH_ORDER
    );
    assert_eq!(
        refused(h.call_as(
            h.bystander.key,
            verbs::RESULT_READ,
            &OrderRef { order: job1.order },
            work_place(),
        ))
        .word,
        words::RESULT_DENIED
    );
    // Carrier cannot read Owner receipts
    let carrier_receipts: vault_verb::ReceiptsPage = h.done_by(
        Some(h.carrier.key),
        vault_verb::RECEIPTS,
        &vault_verb::ReceiptsRecordAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
            under: None,
            order: vault_verb::ReceiptsOrder::Oldest,
            size: Some(10),
        },
        work_place(),
    );
    assert!(carrier_receipts.receipts.is_empty());
}

#[test]
fn nonzero_exit_counts() {
    let mut h = Harness::new();
    let (line, unit) = h.open_compute_line(100);
    let job = h.place_bound_job("nonzero-exit", false);

    h.serve_pass();
    h.place_pass();
    let seen = h.read_order(job.order);
    let pl = seen.placements[0].1.clone();
    let admission = h.reserve_and_start_meter(line, &unit, pl.key, job.order, 12, "meter-nz-1");

    h.serve_pass();
    let launched = h.read_order(job.order);
    let start = launched.attempts[0].1.started_at;
    h.v.machine.later(4_200);
    let empty = Moment(start.0 + 4_200);
    let end = End {
        cause: words::EXITED,
        occupied_ms: 4_200,
        exit: Some(7),
        checkpoint: None,
    };
    let outs = h.scope.finish_with(pl.key, end.clone(), Vec::new());
    h.serve_pass();
    h.place_pass();

    let after_end = h.read_order(job.order);
    assert_eq!(
        after_end.state.state,
        OrderState::GivenUp { why: words::EXITED }
    );

    let ev_id = tid("ev-nonzero-7");
    let receipt = h.settle_meter(&admission, ev_id, start, empty);
    let line_seen: line_verb::LineSeen =
        h.v.owner(line_verb::READ, &line_verb::LineArgs { line }, work_place());
    assert_eq!((line_seen.held, line_seen.spent), (0, 5));

    // Omitting charge on metered placement is refused
    let unmetered_attempt_ev = EndEvidence {
        attempt: AttemptRef {
            order: job.order,
            n: 1,
        },
        key: pl.key,
        machine: pl.machine,
        devices: pl.devices.clone(),
        start,
        empty,
        end: end.clone(),
        evidence: ev_id,
        evaluated_model: job.ticket.model.clone(),
        worker_model: None,
        outputs: outs.clone(),
        charge: None,
    };
    assert_eq!(
        refused(h.call_as_machine(verbs::RESULT_OBSERVE, &unmetered_attempt_ev, work_place())).word,
        words::RESULT_INVALID
    );

    let ev = EndEvidence {
        charge: Some(Harness::make_charge_ref(&admission, &receipt, &unit)),
        ..unmetered_attempt_ev
    };
    let cost: Cost = decode(
        &done(
            h.call_as_machine(verbs::RESULT_OBSERVE, &ev, work_place()),
            &verbs::RESULT_OBSERVE,
        )
        .0,
    );
    assert_eq!((cost.seconds, cost.cash), (5, 0));

    // Nonzero exit cannot publish a fabricated success verdict
    assert_eq!(
        refused(h.call_as_machine(
            verbs::RESULT_FINISH,
            &Finish {
                order: job.order,
                last: Some(1),
                verdict: "pass".into()
            },
            work_place(),
        ))
        .word,
        words::RESULT_INVALID
    );

    // Nonzero exit publishes its real end cause and keeps measured cost
    let rec: ResultRecord = decode(
        &done(
            h.call_as_machine(
                verbs::RESULT_FINISH,
                &Finish {
                    order: job.order,
                    last: Some(1),
                    verdict: end.cause.as_str().into(),
                },
                work_place(),
            ),
            &verbs::RESULT_FINISH,
        )
        .0,
    );
    assert_eq!(rec.state, OrderState::GivenUp { why: words::EXITED });
    assert_eq!(rec.verdict, words::EXITED.as_str());
    assert_eq!(rec.costs, vec![cost.clone()]);

    let readback: ResultSeen = h.done_by(
        Some(h.lead.key),
        verbs::RESULT_READ,
        &OrderRef { order: job.order },
        work_place(),
    );
    assert_eq!(readback.costs, vec![cost]);
    assert_eq!(readback.result, Some(rec));
    assert!(readback.unread);

    // Unmetered attempt cannot forge a ChargeRef and refuses conflicting evidence with gpu.result_conflict
    let job_unmetered = h.place_bound_job("unmetered-conflict", false);
    h.place_pass();
    h.serve_pass();
    let seen2 = h.read_order(job_unmetered.order);
    let pl2 = seen2.placements[0].1.clone();
    let start2 = seen2.attempts[0].1.started_at;
    let end2 = End {
        cause: words::TIME_LIMIT,
        occupied_ms: 3_000,
        exit: None,
        checkpoint: None,
    };
    h.scope.finish_with(pl2.key, end2.clone(), Vec::new());
    h.serve_pass();
    h.place_pass();

    let forged_charge_ev = EndEvidence {
        attempt: AttemptRef {
            order: job_unmetered.order,
            n: 1,
        },
        key: pl2.key,
        machine: pl2.machine,
        devices: pl2.devices.clone(),
        start: start2,
        empty: Moment(start2.0 + 3_000),
        end: end2.clone(),
        evidence: tid("ev-unmetered"),
        evaluated_model: job_unmetered.ticket.model.clone(),
        worker_model: None,
        outputs: Vec::new(),
        charge: Some(Harness::make_charge_ref(&admission, &receipt, &unit)),
    };
    assert_eq!(
        refused(h.call_as_machine(verbs::RESULT_OBSERVE, &forged_charge_ev, work_place())).word,
        words::RESULT_INVALID
    );
    let valid_ev = EndEvidence {
        charge: None,
        ..forged_charge_ev
    };
    let c2: Cost = decode(
        &done(
            h.call_as_machine(verbs::RESULT_OBSERVE, &valid_ev, work_place()),
            &verbs::RESULT_OBSERVE,
        )
        .0,
    );
    assert_eq!((c2.seconds, c2.cash), (3, 0));
    let mut conflict_ev = valid_ev;
    conflict_ev.evidence = tid("ev-unmetered-conflict");
    assert_eq!(
        refused(h.call_as_machine(verbs::RESULT_OBSERVE, &conflict_ev, work_place())).word,
        words::RESULT_CONFLICT
    );
}

#[test]
fn post_replay_one_turn() {
    let mut h = Harness::new();
    let job = h.place_bound_job("delivery-replay", false);
    // Revoke carrier's intake Grant BEFORE delivery (leaving ONLY narrow delivery powers, NO memory.read!)
    h.revoke_carrier_intake();

    h.serve_pass();
    h.place_pass();
    h.serve_pass();
    let seen = h.read_order(job.order);
    let pl = seen.placements[0].1.clone();
    let start = seen.attempts[0].1.started_at;
    let end = End {
        cause: words::EXITED,
        occupied_ms: 1_200,
        exit: Some(0),
        checkpoint: None,
    };
    let outs = h.scope.finish_with(
        pl.key,
        end.clone(),
        vec![(
            "verdict.txt".into(),
            PayloadMode::Ready(b"win: margin=+3".to_vec()),
        )],
    );
    h.serve_pass();
    h.place_pass();
    done(
        h.call_as_machine(
            verbs::RESULT_OBSERVE,
            &EndEvidence {
                attempt: AttemptRef {
                    order: job.order,
                    n: 1,
                },
                key: pl.key,
                machine: pl.machine,
                devices: pl.devices,
                start,
                empty: Moment(start.0 + 1_200),
                end,
                evidence: tid("ev-delivery"),
                evaluated_model: job.ticket.model.clone(),
                worker_model: None,
                outputs: outs,
                charge: None,
            },
            work_place(),
        ),
        &verbs::RESULT_OBSERVE,
    );
    let rec: ResultRecord = decode(
        &done(
            h.call_as_machine(
                verbs::RESULT_FINISH,
                &Finish {
                    order: job.order,
                    last: Some(1),
                    verdict: "win: margin=+3".into(),
                },
                work_place(),
            ),
            &verbs::RESULT_FINISH,
        )
        .0,
    );

    // Carrier reads owed delivery report
    let report = h
        .done_by::<OrderRef, Option<Report>>(
            Some(h.carrier.key),
            verbs::RESULT_DELIVERY,
            &OrderRef { order: job.order },
            work_place(),
        )
        .expect("published report");
    assert_eq!(report.id, rec.report);
    assert_eq!(report.status, Delivery::Due);
    assert_eq!(
        report.call,
        format!("job-end/{}/{}", h.vault_id.to_hex(), job.order.to_hex())
    );
    // Exact BoundJobEnd postcard round-trip across pack boundary
    let decoded_bound: tform::BoundJobEnd = decode(&report.args);
    assert_eq!(bytes(&decoded_bound), report.args);
    assert_eq!(decoded_bound.order, job.order);
    assert_eq!(decoded_bound.request, job.request);
    assert_eq!(decoded_bound.result, rec.handle);
    assert_eq!(decoded_bound.report, report.id);
    assert_eq!(
        decoded_bound.post.placing.addressed,
        vec![tform::Addressed::Person(h.lead.person.0)]
    );
    assert_eq!(decoded_bound.post.end, tform::End::Complete);
    assert_eq!(
        decoded_bound.post.parts[0].text,
        format!(
            "answer to request {} (job): {}\nwin: margin=+3",
            job.request.to_hex(),
            rec.handle.to_hex()
        )
    );

    // Lost reply before delivery -> reconcile returns Unknown (never mints a post)
    let lost: Delivery = h.done_by(
        Some(h.carrier.key),
        verbs::RESULT_RECONCILE,
        &OrderRef { order: job.order },
        work_place(),
    );
    assert_eq!(lost, Delivery::Unknown);
    let page0: tform::RoomPage = h.done_by(
        Some(h.lead.key),
        talk::verbs::READ_ROOM,
        &tform::ReadRoomArgs {
            room: h.room,
            after: None,
            rows: Some(20),
            order: None,
            limit: None,
        },
        work_place(),
    );
    assert!(page0.turns.is_empty());

    let bound_frame = |args: Vec<u8>, place: Place| ActInput {
        place: Some(place),
        args,
        ..Default::default()
    };

    // Wrong call name -> talk.invalid_job_end
    assert_eq!(
        refused(h.call_as_person_named(
            h.carrier.key,
            "wrong-call-name",
            talk::verbs::TURN_JOB_END,
            bound_frame(report.args.clone(), work_place()),
            work_place(),
        ))
        .word,
        talk::words::INVALID_JOB_END
    );

    // Extra trailing bytes after the 4 Ids -> talk.input_unreadable
    let mut extra = report.args.clone();
    extra.push(0x42);
    assert_eq!(
        refused(h.call_as_person_named(
            h.carrier.key,
            &report.call,
            talk::verbs::TURN_JOB_END,
            bound_frame(extra, work_place()),
            work_place(),
        ))
        .word,
        talk::words::INPUT_UNREADABLE
    );

    // Misdirected to bystander -> talk.invalid_job_end
    let mut misdirected = decoded_bound.clone();
    misdirected.post.placing.addressed = vec![tform::Addressed::Person(h.bystander.person.0)];
    assert_eq!(
        refused(h.call_as_person_named(
            h.carrier.key,
            &report.call,
            talk::verbs::TURN_JOB_END,
            bound_frame(bytes(&misdirected), work_place()),
            work_place(),
        ))
        .word,
        talk::words::INVALID_JOB_END
    );

    // Bystander-prefix text -> talk.invalid_job_end
    let mut bystander_prefix = decoded_bound.clone();
    bystander_prefix.post.parts[0].text = format!("hi: {}", bystander_prefix.post.parts[0].text);
    assert_eq!(
        refused(h.call_as_person_named(
            h.carrier.key,
            &report.call,
            talk::verbs::TURN_JOB_END,
            bound_frame(bytes(&bystander_prefix), work_place()),
            work_place(),
        ))
        .word,
        talk::words::INVALID_JOB_END
    );

    // Bystander caller -> talk.invalid_job_end
    assert_eq!(
        refused(h.call_as_person_named(
            h.bystander.key,
            &report.call,
            talk::verbs::TURN_JOB_END,
            bound_frame(report.args.clone(), work_place()),
            work_place(),
        ))
        .word,
        talk::words::INVALID_JOB_END
    );

    // Foreign place -> refused
    assert!(matches!(
        h.call_as_person_named(
            h.carrier.key,
            &report.call,
            talk::verbs::TURN_JOB_END,
            bound_frame(report.args.clone(), foreign_place()),
            foreign_place(),
        ),
        CallAnswer::Refused { .. }
    ));

    // Removed room member -> talk.invalid_job_end, room history unchanged
    h.owner_remove_from_room(h.lead.person.0);
    assert_eq!(
        refused(h.call_as_person_named(
            h.carrier.key,
            &report.call,
            talk::verbs::TURN_JOB_END,
            bound_frame(report.args.clone(), work_place()),
            work_place(),
        ))
        .word,
        talk::words::INVALID_JOB_END
    );
    Harness::owner_add_to_room(&mut h.v, work_place(), h.room, h.lead.person.0);

    // Confirm room history is STILL empty after every refusal above
    let page_after_refusals: tform::RoomPage = h.done_by(
        Some(h.lead.key),
        talk::verbs::READ_ROOM,
        &tform::ReadRoomArgs {
            room: h.room,
            after: None,
            rows: Some(20),
            order: None,
            limit: None,
        },
        work_place(),
    );
    assert!(page_after_refusals.turns.is_empty());

    // Unbound talk.turn.job_end works normally and CANNOT discharge the bound order
    let unbound_post = tform::PostArgs {
        placing: tform::TurnPlacing {
            room: h.room,
            thread: None,
            head: None,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![tform::PartArgs {
            text: "unbound note".into(),
            quote: None,
        }],
        end: tform::End::Complete,
        level: None,
    };
    let unbound_posted: tform::Posted = decode(
        &done(
            h.call_as_person_named(
                h.carrier.key,
                "unbound-job-end-1",
                talk::verbs::TURN_JOB_END,
                bound_frame(bytes(&unbound_post), work_place()),
                work_place(),
            ),
            &talk::verbs::TURN_JOB_END,
        )
        .0,
    );
    assert_eq!(
        h.done_by::<OrderRef, Delivery>(
            Some(h.carrier.key),
            verbs::RESULT_RECONCILE,
            &OrderRef { order: job.order },
            work_place(),
        ),
        Delivery::Unknown
    );

    // Valid bound talk.turn.job_end under frozen report.call + exact report.args (narrow carrier, NO roster read!)
    let (posted_bytes, receipt1) = done(
        h.call_as_person_named(
            h.carrier.key,
            &report.call,
            talk::verbs::TURN_JOB_END,
            bound_frame(report.args.clone(), work_place()),
            work_place(),
        ),
        &talk::verbs::TURN_JOB_END,
    );
    let posted: tform::Posted = decode(&posted_bytes);
    assert_eq!(receipt1.end, ReceiptEnd::Applied);
    assert!(
        receipt1
            .changed
            .contains(&kept_forms::turn_row_key(h.room, posted.turn))
    );
    assert_ne!(posted.turn, unbound_posted.turn);
    assert_ne!(receipt1.id.0, posted.turn);

    // Reconcile now transitions to Applied { receipt, turn }
    let reconciled: Delivery = h.done_by(
        Some(h.carrier.key),
        verbs::RESULT_RECONCILE,
        &OrderRef { order: job.order },
        work_place(),
    );
    assert_eq!(
        reconciled,
        Delivery::Applied {
            receipt: receipt1.id.0,
            turn: posted.turn,
        }
    );

    // Replay same call name + same bytes -> same receipt and same Posted, no new turn
    let (replay_bytes, receipt2) = done(
        h.call_as_person_named(
            h.carrier.key,
            &report.call,
            talk::verbs::TURN_JOB_END,
            bound_frame(report.args.clone(), work_place()),
            work_place(),
        ),
        &talk::verbs::TURN_JOB_END,
    );
    assert_eq!(receipt2.id, receipt1.id);
    if !replay_bytes.is_empty() {
        assert_eq!(decode::<tform::Posted>(&replay_bytes), posted);
    }

    // Same call name with different bytes -> gate.call_id_reused
    assert_eq!(
        refused(h.call_as_person_named(
            h.carrier.key,
            &report.call,
            talk::verbs::TURN_JOB_END,
            bound_frame(bytes(&unbound_post), work_place()),
            work_place(),
        ))
        .word
        .as_str(),
        "gate.call_id_reused"
    );

    // Verify room has exactly two turns (1 unbound + 1 bound JobEnd), and inspect bound turn via talk.read.turn
    let page_final: tform::RoomPage = h.done_by(
        Some(h.lead.key),
        talk::verbs::READ_ROOM,
        &tform::ReadRoomArgs {
            room: h.room,
            after: None,
            rows: Some(20),
            order: None,
            limit: None,
        },
        work_place(),
    );
    assert_eq!(page_final.turns.len(), 2);

    let turn_read: tform::TurnRead = h.done_by(
        Some(h.lead.key),
        talk::verbs::READ_TURN,
        &tform::ReadTurnArgs {
            room: h.room,
            turn: posted.turn,
        },
        work_place(),
    );
    let seen_turn = turn_read.turn.expect("turn present");
    assert_eq!(seen_turn.turn, posted.turn);
    assert_eq!(seen_turn.row.room, h.room);
    assert_eq!(seen_turn.row.author, h.carrier.person.0);
    assert_eq!(seen_turn.row.mark, Some(tform::TurnMark::JobEnd));
    assert_eq!(seen_turn.row.addressed_to, vec![h.lead.person.0]);
    assert_eq!(seen_turn.row.once_for, None);
    assert_eq!(seen_turn.row.thread, None);
    assert_eq!(seen_turn.end, tform::End::Complete);
    assert_eq!(seen_turn.messages.len(), 1);
    assert_eq!(seen_turn.messages[0].row.quote, None);
    assert_eq!(
        seen_turn.messages[0].text.as_deref(),
        Some(decoded_bound.post.parts[0].text.as_str())
    );

    // Reopen: Applied persists AND lead unread stays true independently of delivery
    h.v.reopen();
    let seen_after: ResultSeen = h.done_by(
        Some(h.lead.key),
        verbs::RESULT_READ,
        &OrderRef { order: job.order },
        work_place(),
    );
    assert!(seen_after.unread);
    assert_eq!(
        seen_after.report.expect("report").status,
        Delivery::Applied {
            receipt: receipt1.id.0,
            turn: posted.turn,
        }
    );

    // Walked forms check for both packs
    let mut gpu_forms = FormNames::default();
    gpu::forms(&mut gpu_forms);
    gpu_forms
        .against(&gpu::declaration())
        .expect("gpu forms walk");
    let mut talk_forms = FormNames::default();
    talk::forms(&mut talk_forms);
    talk_forms
        .against(&talk::declaration())
        .expect("talk forms walk");
}

struct PriorBody<B> {
    pin: Pin,
    inner: B,
}

impl<B: CompiledBody> CompiledBody for PriorBody<B> {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        self.inner.call(name, cx, view, input, core)
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.inner.hook(name, cx, view, point)
    }
}

fn prior_gpu_declaration() -> Declaration {
    let mut old = gpu::declaration();
    old.version = Version::new(0, 9, 0);
    let added_verbs = [
        verbs::RESULT_OBSERVE,
        verbs::RESULT_FINISH,
        verbs::RESULT_READ,
        verbs::RESULT_DELIVERY,
        verbs::RESULT_RECONCILE,
    ];
    let added_kinds = [
        gpu::kinds::COST,
        gpu::kinds::RESULT,
        gpu::kinds::REPORT,
        gpu::kinds::RESULT_UNREAD,
    ];
    let added_words = [
        words::RESULT_CONFLICT,
        words::RESULT_PENDING,
        words::RESULT_INVALID,
        words::RESULT_DENIED,
        words::CANCELLED,
    ];
    old.verbs.retain(|v| !added_verbs.contains(&v.name));
    old.direct_only.retain(|v| !added_verbs.contains(v));
    old.kinds.retain(|k| !added_kinds.contains(&k.name));
    for k in &mut old.kinds {
        k.erased_with.retain(|n| !added_kinds.contains(n));
    }
    old.words.error_words.retain(|w| !added_words.contains(w));
    core_pack::validate(&old).expect("prior gpu declaration validates");
    old
}

fn prior_talk_declaration() -> Declaration {
    let mut old = talk::declaration();
    old.version = Version::new(0, 13, 0);
    if let Some(v) = old
        .verbs
        .iter_mut()
        .find(|v| v.name == talk::verbs::TURN_JOB_END)
    {
        v.input = tform::names::POST_ARGS;
    }
    old.grant_asked.powers.remove(&verbs::RESULT_DELIVERY);
    old.words
        .error_words
        .retain(|w| w != &talk::words::INVALID_JOB_END);
    core_pack::validate(&old).expect("prior talk declaration validates");
    old
}

#[test]
fn upgrade_old_copy_and_readback() {
    // 1. Every new and extended form walks cleanly against both declarations.
    let mut gpu_walked = FormNames::default();
    gpu::forms(&mut gpu_walked);
    gpu_walked
        .against(&gpu::declaration())
        .expect("gpu forms walk cleanly");

    let mut talk_walked = FormNames::default();
    talk::forms(&mut talk_walked);
    talk_walked
        .against(&talk::declaration())
        .expect("talk forms walk cleanly");

    // 2. Open a vault on pre-change GPU and Talk declarations and place a bound order.
    let scope = FakeScope::default();
    let old_gpu = prior_gpu_declaration();
    let old_talk = prior_talk_declaration();
    let build = Build::default()
        .with_pack(tasks::declaration(), tasks::body())
        .with_pack(notes::declaration(), notes::body())
        .with_pack(
            old_talk.clone(),
            PriorBody {
                pin: old_talk.pin(),
                inner: talk::body(),
            },
        )
        .with_pack(
            old_gpu.clone(),
            PriorBody {
                pin: old_gpu.pin(),
                inner: gpu::body(),
            },
        )
        .with_pack(FakeScope::declaration(), scope.clone());
    let mut v = Vault::open(build);
    v.install(&tasks::declaration());
    v.install(&notes::declaration());
    v.install(&old_talk);
    v.install(&old_gpu);
    v.install(&FakeScope::declaration());
    v.never_ask_for_reversible_work();

    let machine_id = v.this_machine().id;
    let vault_id = v
        .host()
        .gate()
        .open_report()
        .expect("open report")
        .vault
        .expect("vault id")
        .0;
    scope.set_machine(machine_id);
    done(
        v.set_signed_at(
            None,
            keys::SCOPE_FILLED_BY,
            SettingPlace::Machine(machine_id),
            Value::Text(SCOPE_PACK.as_str().into()),
        ),
        &Name::new("setting.set"),
    );
    done(
        v.set_signed_at(
            None,
            keys::MACHINE_EXECUTION,
            SettingPlace::Machine(machine_id),
            Value::Name(Name::new("on")),
        ),
        &Name::new("setting.set"),
    );

    let place = work_place();
    let reach = Reach::At(place);
    v.give(
        pack_holder(&gpu::PACK),
        None,
        &[tasks::verbs::GET, tasks::verbs::BRIEF, powers::READ],
        reach.clone(),
    );

    let mut device = Keystore::in_memory();
    let lead = Harness::let_in_device(&mut v, &mut device, "OldLead");
    let carrier = Harness::let_in_device(&mut v, &mut device, "OldCarrier");
    let other_lead = Harness::let_in_device(&mut v, &mut device, "OldOther");
    let bystander = Harness::let_in_device(&mut v, &mut device, "OldBystander");

    v.give(
        Holder::person(lead.person),
        None,
        &[
            powers::READ,
            tasks::verbs::GET,
            tasks::verbs::BRIEF,
            tasks::verbs::DISPATCH,
            notes::verbs::CREATE,
            verbs::WORKLOAD_PIN,
            verbs::ORDER_AUTHORIZE,
            verbs::ORDER_READ,
            verbs::ORDER_BY_KEY,
            verbs::ORDER_BOUND,
            verbs::OUTPUT_READ,
            talk::powers::POST,
            talk::powers::READ,
        ],
        reach.clone(),
    );
    v.give(
        Holder::person(carrier.person),
        None,
        &[
            talk::powers::WAKE_READ,
            talk::powers::WAKE_TAKE,
            talk::powers::PLACE_ASKS,
            talk::powers::JOB_END,
            talk::powers::CARRY_ANSWER,
        ],
        reach.clone(),
    );
    v.give(
        Holder::person(carrier.person),
        None,
        &[
            verbs::ORDER_PLACE_BOUND,
            tasks::verbs::ACCEPT,
            tasks::verbs::GET,
            tasks::verbs::BRIEF,
            powers::READ,
        ],
        reach.clone(),
    );

    let shown: grant::Shown = v.owner(grant::SHOW, &(), core_vault::log::log_place());
    let lead_grant = shown
        .grants
        .iter()
        .find(|(g, _)| {
            g.holder == Holder::person(lead.person) && g.powers.contains(&verbs::ORDER_AUTHORIZE)
        })
        .unwrap()
        .0
        .id
        .0;
    let intake_grant = shown
        .grants
        .iter()
        .find(|(g, _)| {
            g.holder == Holder::person(carrier.person)
                && g.powers.contains(&verbs::ORDER_PLACE_BOUND)
        })
        .unwrap()
        .0
        .id;

    let room = Harness::owner_make_room(&mut v, place);
    Harness::owner_add_to_room(&mut v, place, room, lead.person.0);
    Harness::owner_add_to_room(&mut v, place, room, carrier.person.0);

    let mut h = Harness {
        v,
        scope,
        device,
        lead,
        carrier,
        other_lead,
        bystander,
        room,
        lead_grant,
        intake_grant,
        machine_id,
        vault_id,
        call_seq: 0,
    };

    let job = h.place_bound_job("pre-upgrade", false);
    assert_eq!(
        refused(h.v.owner_answer(verbs::RESULT_READ, &OrderRef { order: job.order }, place)).word,
        core_gate::words::NO_SUCH_VERB
    );

    // 3. Upgrade both packs via pack.accept_upgrade on the standing vault.
    let new_gpu = gpu::declaration();
    let new_talk = talk::declaration();
    h.v.build = Build::default()
        .with_pack(tasks::declaration(), tasks::body())
        .with_pack(notes::declaration(), notes::body())
        .with_pack(new_talk.clone(), talk::body())
        .with_pack(new_gpu.clone(), gpu::body())
        .with_pack(FakeScope::declaration(), h.scope.clone());
    h.v.reopen();

    let accept = core_pack::verbs::ACCEPT_UPGRADE;
    for decl in [&new_gpu, &new_talk] {
        let ans = h.v.owner_frame(
            accept.clone(),
            frame(decl.encode()),
            core_vault::log::log_place(),
        );
        h.v.done_or_confirmed(ans, &accept);
    }

    // Grant the new powers after upgrade, and revoke carrier's intake grant.
    let this_machine = h.v.this_machine();
    h.v.give(
        this_machine,
        None,
        &[verbs::RESULT_OBSERVE, verbs::RESULT_FINISH],
        reach.clone(),
    );
    h.v.give(
        Holder::person(h.lead.person),
        None,
        &[verbs::RESULT_READ],
        reach.clone(),
    );
    h.v.give(
        Holder::person(h.carrier.person),
        None,
        &[verbs::RESULT_DELIVERY, verbs::RESULT_RECONCILE],
        reach,
    );
    h.revoke_carrier_intake();

    // 4. Run the pre-upgrade bound order to terminal completion, deliver, reconcile, and reopen.
    h.serve_pass();
    h.place_pass();
    h.serve_pass();
    let seen = h.read_order(job.order);
    let pl = seen.placements[0].1.clone();
    let start = seen.attempts[0].1.started_at;
    let verdict_bytes = b"upgraded: pass\n".to_vec();
    let end = End {
        cause: words::EXITED,
        occupied_ms: 1_500,
        exit: Some(0),
        checkpoint: None,
    };
    let scope_outputs = h.scope.finish_with(
        pl.key,
        end.clone(),
        vec![("verdict.txt".into(), PayloadMode::Ready(verdict_bytes))],
    );
    h.serve_pass();
    h.place_pass();

    let ev = EndEvidence {
        attempt: AttemptRef {
            order: job.order,
            n: 1,
        },
        key: pl.key,
        machine: pl.machine,
        devices: pl.devices,
        start,
        empty: Moment(start.0 + 1_500),
        end,
        evidence: tid("ev-upgrade"),
        evaluated_model: job.ticket.model.clone(),
        worker_model: None,
        outputs: scope_outputs,
        charge: None,
    };
    let cost: Cost = decode(
        &done(
            h.call_as_machine(verbs::RESULT_OBSERVE, &ev, place),
            &verbs::RESULT_OBSERVE,
        )
        .0,
    );
    assert_eq!((cost.seconds, cost.cash), (2, 0));

    let rec: ResultRecord = decode(
        &done(
            h.call_as_machine(
                verbs::RESULT_FINISH,
                &Finish {
                    order: job.order,
                    last: Some(1),
                    verdict: "upgraded: pass".into(),
                },
                place,
            ),
            &verbs::RESULT_FINISH,
        )
        .0,
    );
    assert_eq!(rec.verdict, "upgraded: pass");

    let rep: Report = h
        .done_by::<OrderRef, Option<Report>>(
            Some(h.carrier.key),
            verbs::RESULT_DELIVERY,
            &OrderRef { order: job.order },
            place,
        )
        .expect("report available after upgrade");

    let (posted_bytes, receipt) = done(
        h.call_as_person_named(
            h.carrier.key,
            &rep.call,
            talk::verbs::TURN_JOB_END,
            ActInput {
                place: Some(place),
                args: rep.args.clone(),
                ..Default::default()
            },
            place,
        ),
        &talk::verbs::TURN_JOB_END,
    );
    let posted: tform::Posted = decode(&posted_bytes);
    let status: Delivery = h.done_by(
        Some(h.carrier.key),
        verbs::RESULT_RECONCILE,
        &OrderRef { order: job.order },
        place,
    );
    assert_eq!(
        status,
        Delivery::Applied {
            receipt: receipt.id.0,
            turn: posted.turn,
        }
    );

    h.v.reopen();
    let final_seen: ResultSeen = h.done_by(
        Some(h.lead.key),
        verbs::RESULT_READ,
        &OrderRef { order: job.order },
        place,
    );
    assert_eq!(final_seen.result, Some(rec));
    assert_eq!(final_seen.report.expect("report").status, status);
    assert!(final_seen.unread);
}
