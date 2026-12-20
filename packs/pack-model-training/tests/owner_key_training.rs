//! The real Gate judges every training act, including the two nested commits. Only the
//! compute endpoints are simulated: a stop after pinning leaves a real dispatch to settle.
#[path = "model_training/harness.rs"]
mod harness;

use core_checkin::{Author, Mode, ModeRow, Subject, Whom, classes, mode_row_id};
use core_gate::core_body::{
    part_a::setting,
    part_b::{checkin, grant},
};
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_grant::fold::TakeBack;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{
    Give, GrantId, GrantKind, Holder, OwnerAccess, Reach, owner_open_key, owner_open_setting_basis,
    powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::memory::{MemoryCalls, RecordId, record_key};
use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, HookOutcome, HookPoint,
    InnerCall, Pin, PortAnswer, PortCall,
};
use core_vault::log::log_place;
use harness::{Build, Vault, done, home, refused};
use pack_model_training::forms::{
    BaseFileIn, BaseManifest, CheckpointPin, ComputeState, FileKind, FilePin, PinDispatchArgs,
    PrepareArgs, Prepared, ProbeCase, ProbePlan, RunOutcome, RunRef, RunRow, RunSeen, RunState,
    Runs, RunsOn, Seat, StartArgs, StartOutsideArgs, gpu,
};
use pack_model_training::{
    PACK, TrainBody, body, declaration, gpu as orders, kinds, ports, verbs, words,
};
use proofs_host::{LetIn, calling_pack, decode, setting_key_power};
use serde::Serialize;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

const VERBS: [Name; 8] = [
    verbs::READ,
    verbs::LIST,
    verbs::START,
    verbs::START_OUTSIDE,
    verbs::CANCEL,
    verbs::TAKE,
    verbs::GIVE_UP,
    verbs::DISCARD,
];
const FILLER: Name = Name::new("testcompute");

fn bytes(args: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(args).unwrap()
}
fn frame(args: &impl Serialize) -> ActInput {
    ActInput {
        args: bytes(args),
        ..Default::default()
    }
}
fn key(verb: &Name) -> Name {
    owner_open_key(verb.as_str()).unwrap()
}
fn workload() -> Id {
    Id::of(Purpose::new("train.test"), &[b"workload"])
}

fn check_keys() {
    let d = declaration();
    assert_eq!(
        d.keys
            .iter()
            .filter(|k| k.name.as_str().starts_with("train.owner_open."))
            .count(),
        VERBS.len()
    );
    for verb in VERBS {
        let name = key(&verb);
        let decl = d.keys.iter().find(|k| k.name == name).unwrap();
        assert_eq!(decl.value_type, ValueType::Bool);
        assert_eq!(decl.default, Value::Bool(false));
        assert_eq!(decl.strictest, Value::Bool(false));
        assert_eq!(decl.rule, CompareRule::FalseIsStricter);
        assert_eq!(decl.set_by, SetBy::Risky);
        assert_eq!(decl.places, [PlaceKind::Vault]);
        let power = setting_key_power(&name).unwrap();
        assert!(!d.grant_asked.powers.contains(&power));
        assert!(
            d.words
                .role_presets
                .iter()
                .all(|role| !role.powers.contains(&power))
        );
    }
}

fn request() -> gpu::Request {
    gpu::Request {
        threads: 1,
        memory_mib: 512,
        disk_mib: 100,
        devices: vec![],
        tools: vec![],
        whole_machine: false,
    }
}

fn order_seen(order: Id, state: gpu::OrderState, cx: &ActContext) -> gpu::OrderSeenHead {
    let row = gpu::OrderRow {
        workload: workload(),
        request: request(),
        cutoff_ms: None,
        limits: Default::default(),
        wishes: Default::default(),
        class: gpu::OrderClass::Background,
        wait: gpu::Wait::Open,
        retry_on: vec![],
        rent_from: None,
        after: None,
        output_to: None,
        network: Name::new("none"),
        placed_at: cx.at,
    };
    gpu::OrderSeenHead {
        order,
        row,
        state: gpu::OrderStateRow {
            state,
            tries_by_cause: Default::default(),
            retry_not_before: None,
        },
    }
}

#[derive(Default)]
struct Trace {
    calls: Mutex<Vec<(Name, Vec<u8>)>>,
    spare: Mutex<Option<Id>>,
    decision: Mutex<Option<OwnerAccess>>,
    order_done: AtomicBool,
    place_order: AtomicBool,
    unreadable: AtomicBool,
    hidden: AtomicBool,
}
impl Trace {
    fn drain(&self) -> Vec<(Name, Vec<u8>)> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

struct Calls<'a> {
    gate: &'a dyn CoreCalls,
    checked: std::cell::Cell<bool>,
    cx: &'a ActContext,
    trace: &'a Trace,
}
impl CoreCalls for Calls<'_> {
    fn owner_access(&self) -> OwnerAccess {
        assert!(
            !self.checked.replace(true),
            "the same training call asked for another decision"
        );
        let decision = self.gate.owner_access();
        *self.trace.decision.lock().unwrap() = Some(decision);
        decision
    }
    fn called_by_a_body(&self) -> bool {
        self.gate.called_by_a_body()
    }
    fn calling_pack(&self) -> Option<Name> {
        self.gate.calling_pack()
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self.gate.memory()
    }
    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.gate.read_blob(view, row, hash, range)
    }
    fn stage_blob(&self, data: &[u8]) -> Result<BlobHash, Refusal> {
        self.gate.stage_blob(data)
    }
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.gate.fill_outcome(call)
    }
    fn call_port(&self, call: &PortCall, request: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        assert_eq!(call.filler, Some(FILLER));
        self.trace
            .calls
            .lock()
            .unwrap()
            .push((call.operation.clone(), request.to_vec()));
        if call.operation == ports::COMPUTE_TRAIN {
            return PortAnswer::Refused(Refusal::new(
                words::ORDER_REFUSED,
                "stopped after sending",
            ));
        }
        assert_eq!(call.operation, ports::COMPUTE_POLL);
        PortAnswer::Answered(bytes(&ComputeState::Running))
    }
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let args = decode::<ActInput>(input).args;
        self.trace
            .calls
            .lock()
            .unwrap()
            .push((verb.clone(), args.clone()));
        assert_ne!(*verb, orders::ORDER_LIST);
        assert_ne!(*verb, orders::ORDER_BY_KEY);
        if *verb == orders::WORKLOAD_PIN {
            return InnerCall::Done(bytes(&gpu::WorkloadRef {
                workload: workload(),
            }));
        }
        if *verb == orders::ORDER_PLACE {
            if self.trace.place_order.load(Ordering::SeqCst) {
                let (_, key): (gpu::PlaceArgs, Vec<u8>) = decode(&args);
                let order = gpu::order_id_by_key(&self.cx.place, self.cx.for_whom.id, &key);
                let state = gpu::OrderState::Open {
                    blocked: vec![],
                    earliest: None,
                };
                return InnerCall::Done(bytes(&gpu::OrderOutcome { order, state }));
            }
            return InnerCall::Refused(Refusal::new(words::ORDER_REFUSED, "stopped after placing"));
        }
        if *verb == orders::ORDER_READ {
            let state = if self.trace.order_done.load(Ordering::SeqCst) {
                gpu::OrderState::Done
            } else {
                gpu::OrderState::Open {
                    blocked: vec![],
                    earliest: None,
                }
            };
            return InnerCall::Done(bytes(&order_seen(
                decode::<gpu::OrderRef>(&args).order,
                state,
                self.cx,
            )));
        }
        if *verb == orders::ORDER_CANCEL {
            let (order, _) = postcard::take_from_bytes::<Id>(&args).unwrap();
            return InnerCall::Done(bytes(&gpu::OrderOutcome {
                order,
                state: gpu::OrderState::Cancelled,
            }));
        }
        self.gate.call_verb(verb, input)
    }
}

/// A part can still stand although Memory cannot decode it. Only remove information
/// from the view here; the Gate still judges deletes against the actual stored records.
struct Unreadable<'a>(&'a dyn View, bool);
impl View for Unreadable<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let mut row = self.0.get(key)?;
        if row.kind == kinds::SET {
            if self.1 {
                return None;
            }
            row.body.clear();
        }
        Some(row)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

struct Observed {
    train: TrainBody,
    trace: Arc<Trace>,
}
impl Observed {
    /// While the real parent is on the stack, try to redirect its child to another
    /// prepared run, actor or place. None may take the matching child's permission.
    fn check_child(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let spare = self.trace.spare.lock().unwrap().unwrap();
        let mut wrong = decode::<ActInput>(input);
        wrong.args = if *verb == verbs::PIN_DISPATCH {
            let pin: PinDispatchArgs = decode(&wrong.args);
            assert_ne!(pin.run, spare);
            bytes(&PinDispatchArgs { run: spare, ..pin })
        } else {
            assert_ne!(decode::<RunRef>(&wrong.args).run, spare);
            bytes(&RunRef { run: spare })
        };
        let call = |cx: &ActContext, input: &[u8]| self.train.call(verb, cx, view, input, core);
        assert_eq!(
            call(cx, &wrong.encode()).unwrap_err().word,
            words::NO_SUCH_RUN
        );
        let other = ActContext {
            actor: Holder::person(spare),
            ..cx.clone()
        };
        assert_eq!(call(&other, input).unwrap_err().word, words::NO_SUCH_RUN);
        let elsewhere = ActContext {
            place: harness::elsewhere(),
            ..cx.clone()
        };
        assert_eq!(
            call(&elsewhere, input).unwrap_err().word,
            words::NO_SUCH_RUN
        );
        let answer = call(cx, input)?;
        assert_eq!(call(cx, input).unwrap_err().word, words::NO_SUCH_RUN);
        Ok(answer)
    }
}
impl CompiledBody for Observed {
    fn pin(&self) -> Pin {
        self.train.pin()
    }
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.train.hook(hook, cx, view, point)
    }
    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        gate: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let core = Calls {
            gate,
            cx,
            trace: &self.trace,
            checked: std::cell::Cell::new(false),
        };
        if [verbs::PIN_DISPATCH, verbs::MARK_DISCARDING].contains(verb)
            && gate.calling_pack() == Some(PACK)
        {
            return self.check_child(verb, cx, view, input, &core);
        }
        if *verb == verbs::DISCARD && self.trace.unreadable.load(Ordering::SeqCst) {
            return self.train.call(
                verb,
                cx,
                &Unreadable(view, self.trace.hidden.load(Ordering::SeqCst)),
                input,
                &core,
            );
        }
        self.train.call(verb, cx, view, input, &core)
    }
}

fn set_mode(v: &mut Vault, class: Name, mode: Mode) {
    let (about, whom, author) = (
        Subject::Class(class),
        Whom::Everyone,
        Author::PolicyHolder(v.owner_person()),
    );
    let row = ModeRow {
        id: mode_row_id(&about, &Reach::Vault, &whom, &author),
        about,
        at: Reach::Vault,
        whom,
        mode,
        author,
    };
    let answer = v.owner_answer(
        checkin::WRITE_MODE_ROW,
        &checkin::ModeChange::Put(row),
        log_place(),
    );
    v.done_or_confirmed(answer, &checkin::WRITE_MODE_ROW);
}

fn give(v: &mut Vault, to: LetIn, powers: &[Name]) -> Id {
    let args = Give::new(
        Holder::person(to.person),
        None,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let receipt = match v.owner_answer(grant::GIVE, &args, log_place()) {
        CallAnswer::Done { receipt, .. } => receipt,
        CallAnswer::Held { held, receipt } => {
            v.answer_the_ask_of(held);
            v.ticks(8)
                .into_iter()
                .find(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied)
                .unwrap()
        }
        other => panic!("grant: {other:?}"),
    };
    GrantId::of(&[&receipt.acts[0].0.to_stored()]).0
}

fn set(v: &mut Vault, verb: &Name, open: bool) {
    let answer = v.set(None, key(verb), Value::Bool(open));
    v.done_or_confirmed(answer, &setting::SET);
}

fn keep(v: &mut Vault) -> CheckpointPin {
    let model = "base/small@1".to_string();
    let mut files = vec![];
    for (kind, name) in [
        (FileKind::Weights, "model.safetensors"),
        (FileKind::Config, "config.json"),
    ] {
        let data = name.as_bytes();
        let file = FilePin {
            name: name.into(),
            bytes: data.len() as u64,
            hash: BlobHash::of(data),
        };
        let pin: FilePin = v.owner(
            verbs::BASE_KEEP_FILE,
            &BaseFileIn {
                model: model.clone(),
                kind,
                file,
                bytes: data.to_vec(),
            },
            home(),
        );
        files.push((kind, pin));
    }
    v.owner(verbs::BASE_KEEP, &BaseManifest { model, files }, home())
}

struct Case {
    v: Vault,
    trace: Arc<Trace>,
    verb: Name,
    starter: LetIn,
    actor: LetIn,
    ordinary: Id,
    owner_under: Vec<Id>,
    prepare: PrepareArgs,
    base: CheckpointPin,
}

impl Case {
    fn new(verb: Name) -> Self {
        let trace = Arc::new(Trace::default());
        let (relay, caller) = calling_pack::calling(verb.clone());
        let build = Build::default()
            .with_pack(
                proofs_test_client::declaration(),
                proofs_test_client::body(),
            )
            .with_pack(
                declaration(),
                Observed {
                    train: body(),
                    trace: trace.clone(),
                },
            )
            .with_pack(relay.clone(), caller);
        let mut v = Vault::open(build);
        for d in [proofs_test_client::declaration(), declaration(), relay] {
            v.install(&d);
        }
        v.never_ask_for_reversible_work();
        set_mode(&mut v, classes::OUTBOUND_SEND, Mode::NeverAsk);
        set_mode(&mut v, classes::DELETE_ITEMS, Mode::NeverAsk);
        let owner_under = done(v.owner_answer(verbs::LIST, &(), home()), &verbs::LIST)
            .1
            .under;
        let actor = v.let_in("Aster", None);
        let starter = v.let_in("Cedar", None);
        let mut powers = VERBS.to_vec();
        powers.extend([
            verbs::PIN_DISPATCH,
            verbs::MARK_DISCARDING,
            powers::READ,
            powers::DELETE,
            calling_pack::CALL,
        ]);
        let ordinary = give(&mut v, actor, &powers);
        powers.extend([verbs::PREPARE, proofs_test_client::verbs::PUT]);
        give(&mut v, starter, &powers);
        let rows = (0..12)
            .map(|i| {
                harness::note(
                    &mut v,
                    Some(starter.key),
                    &format!("private corpus line {i}"),
                )
            })
            .collect();
        let prepare = PrepareArgs {
            seat: Seat::Role {
                role: "chat".into(),
            },
            rows,
            held_out_permille: 300,
        };
        let base = keep(&mut v);
        let mut case = Self {
            v,
            trace,
            verb,
            starter,
            actor,
            ordinary,
            owner_under,
            prepare,
            base,
        };
        let spare = case.prepare();
        *case.trace.spare.lock().unwrap() = Some(spare);
        case
    }

    fn prepare(&mut self) -> Id {
        self.v
            .done_by::<_, Prepared>(
                Some(self.starter.key),
                verbs::PREPARE,
                &self.prepare,
                home(),
            )
            .run
    }

    fn row(&mut self, run: Id) -> RunRow {
        self.v
            .owner::<_, RunSeen>(verbs::READ, &RunRef { run }, home())
            .row
    }

    fn args(&self, verb: &Name, run: Id) -> ActInput {
        let writes = vec![(FileKind::Weights, "model.safetensors".into())];
        let recipe = "small".to_string();
        let base = self.base.clone();
        if *verb == verbs::LIST {
            return frame(&());
        }
        if *verb == verbs::START {
            return frame(&StartArgs {
                run,
                base,
                recipe,
                request: request(),
                writes,
            });
        }
        if *verb == verbs::START_OUTSIDE {
            let probes = ProbePlan {
                harness: "probe@1".into(),
                settings: vec![],
                cases: vec![ProbeCase {
                    id: "one".into(),
                    input: BlobHash::of(b"probe"),
                }],
            };
            return frame(&StartOutsideArgs {
                run,
                base,
                recipe,
                filler: FILLER,
                probes,
                writes,
            });
        }
        if *verb == verbs::PIN_DISPATCH {
            return frame(&PinDispatchArgs {
                run,
                runs_on: RunsOn::Here,
                base,
                recipe,
                workload: Some(workload()),
                probes: None,
                writes,
            });
        }
        frame(&RunRef { run })
    }

    fn target(&mut self) -> Id {
        let run = self.prepare();
        let start = if self.verb == verbs::GIVE_UP {
            verbs::START
        } else if [verbs::START_OUTSIDE, verbs::TAKE].contains(&self.verb) {
            verbs::START_OUTSIDE
        } else {
            return run;
        };
        // Pin outside as the Owner, not as the starter: even the Owner's child
        // has no opening of its own. Local orders must be placed by the starter.
        let who = (start == verbs::START).then_some(self.starter.key);
        let result = self
            .v
            .call(who, start.clone(), self.args(&start, run), home());
        assert_eq!(refused(result).word, words::ORDER_REFUSED);
        let calls = self.trace.drain();
        assert_eq!(
            calls
                .iter()
                .filter(|(v, _)| *v == verbs::PIN_DISPATCH)
                .count(),
            1
        );
        assert_eq!(
            self.row(run).state,
            RunState::Dispatching {
                key: run,
                workload: (start == verbs::START).then(workload)
            }
        );
        run
    }

    fn closed(&mut self, verb: Name, run: Id) {
        let before = self.row(run);
        let answer = self.v.call(
            Some(self.actor.key),
            verb.clone(),
            self.args(&verb, run),
            home(),
        );
        let receipt = if verb == verbs::LIST {
            let (out, r) = done(answer, &verb);
            assert!(decode::<Runs>(&out).runs.is_empty());
            r
        } else {
            let (miss, r) = proofs_host::refused_with_receipt(answer);
            assert_eq!(miss.word, words::NO_SUCH_RUN, "{verb}: {miss}");
            assert_eq!(miss.why, "no run with that id at the call's place");
            r.unwrap()
        };
        assert_eq!(receipt.under, [self.ordinary]);
        assert!(receipt.changed.is_empty());
        assert!(self.trace.drain().is_empty());
        assert_eq!(before, self.row(run));
    }

    fn relay(&mut self, who: Option<LetIn>, run: Id) -> calling_pack::Called {
        let answer = self.v.call(
            who.map(|person| person.key),
            calling_pack::CALL,
            self.args(&self.verb, run),
            home(),
        );
        decode(&done(answer, &calling_pack::CALL).0)
    }

    fn nested(&mut self, who: Option<LetIn>, run: Id) {
        let before = self.row(run);
        let result = self.relay(who, run);
        assert_eq!(result.verb, self.verb);
        if self.verb == verbs::LIST {
            assert!(decode::<Runs>(&result.done.unwrap()).runs.is_empty());
        } else {
            assert_eq!(
                result.refused.as_deref(),
                Some(words::NO_SUCH_RUN.as_str()),
                "{result:?}"
            );
        }
        assert_eq!(self.row(run), before);
        assert!(self.trace.drain().is_empty());
    }

    fn non_owner_giver(&mut self, power: Name) {
        let giver = self.v.let_in("Reed", None);
        self.v.give(
            Holder::person(giver.person),
            Some(roles::MEMBER),
            &[powers::GIVE, power.clone()],
            Reach::Vault,
        );
        let args = Give::new(
            Holder::person(self.actor.person),
            None,
            [power].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let (_, r) = done(
            self.v
                .call_signed(&giver.key, grant::GIVE, &args, log_place()),
            &grant::GIVE,
        );
        assert_eq!(r.actor, Holder::person(giver.person));
    }

    fn expected_write(&self, run: Id, before: &RunRow, calls: Vec<(Name, Vec<u8>)>) -> RunState {
        if self.verb == verbs::GIVE_UP {
            let order = gpu::order_id_by_key(&home(), before.started_by, &run.to_stored());
            let mut expected = vec![(orders::ORDER_READ, bytes(&gpu::OrderRef { order }))];
            if self.trace.order_done.load(Ordering::SeqCst) {
                assert_eq!(calls, expected);
                return RunState::Ordered { order };
            }
            expected.push((
                orders::ORDER_CANCEL,
                bytes(&gpu::CancelArgs {
                    order,
                    why: words::GIVEN_UP,
                    key: None,
                }),
            ));
            assert_eq!(calls, expected);
            return RunState::GivenUp {
                why: words::GIVEN_UP,
            };
        }
        if self.verb == verbs::DISCARD {
            assert_eq!(calls[0], (verbs::MARK_DISCARDING, bytes(&RunRef { run })));
            return RunState::Discarded;
        }
        if self.verb == verbs::CANCEL {
            assert!(calls.is_empty());
            return RunState::Cancelled;
        }
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, ports::COMPUTE_POLL);
        RunState::SentOut { key: run }
    }

    fn opened(&mut self, run: Id, basis: Option<Id>) {
        let before = self.row(run);
        let (who, actor, under) = match basis {
            None => (
                None,
                Holder::person(self.v.owner_person()),
                self.owner_under.clone(),
            ),
            Some(id) => (
                Some(self.actor.key),
                Holder::person(self.actor.person),
                vec![self.ordinary, id],
            ),
        };
        assert_ne!(actor.id, before.started_by);
        *self.trace.decision.lock().unwrap() = None;
        let answer = self
            .v
            .call(who, self.verb.clone(), self.args(&self.verb, run), home());
        // Even an Owner cannot place an order for a different starter. Getting as far
        // as this check distinguishes visibility from the closed no-such-run miss.
        if self.verb == verbs::START {
            let (err, receipt) = proofs_host::refused_with_receipt(answer);
            assert_eq!(err.word, words::DISPATCH_NOT_SETTLED);
            let r = receipt.unwrap();
            self.v.close();
            let stored =
                core_gate::commit::read_receipt(&self.v.machine.closed_store().snapshot(), &r.id)
                    .unwrap();
            self.v.reopen();
            assert_eq!((stored.actor, stored.verb), (actor, verbs::START));
            assert_eq!(stored.word, Some(words::DISPATCH_NOT_SETTLED));
            assert_eq!(stored.end, ReceiptEnd::Refused);
            // A refusal has no applied opening slot. Verify the actual Gate decision
            // that got the call to the independent starter check.
            let decision = self.trace.decision.lock().unwrap().take().unwrap();
            match basis {
                None => assert_eq!(decision, OwnerAccess::Direct),
                Some(id) if id == owner_open_setting_basis(&key(&verbs::START)) => {
                    assert_eq!(decision, OwnerAccess::SettingOpen)
                }
                Some(id) => assert_eq!(decision.grant(), Some(GrantId(id))),
            }
            assert!(r.changed.is_empty());
            assert_eq!(self.row(run), before);
            assert!(self.trace.drain().is_empty());
            return;
        }
        let (output, receipt) = done(answer, &self.verb);
        self.v.close();
        let snapshot = self.v.machine.closed_store().snapshot();
        let stored: Receipt = core_gate::commit::read_receipt(&snapshot, &receipt.id).unwrap();
        assert_eq!(stored.verb, self.verb);
        assert_eq!(stored.actor, actor);
        assert_eq!(stored.for_whom, actor);
        assert_eq!(stored.under, under);
        assert_eq!(stored.end, ReceiptEnd::Applied);
        assert_eq!(stored.word, None);
        assert_eq!(
            stored.proved.as_deref(),
            Some("proved by a key of their own")
        );
        let key = RowKey::by_id(kinds::TABLE_RUN, run);
        let row = snapshot.get(&key);
        drop(snapshot);
        self.v.reopen();
        if self.verb == verbs::READ {
            let seen: RunSeen = decode(&output);
            assert_eq!(seen.run, run);
            assert_eq!(seen.row, before);
            assert!(
                !output
                    .windows(b"private corpus".len())
                    .any(|w| w == b"private corpus")
            );
        } else if self.verb == verbs::LIST {
            let listed: Runs = decode(&output);
            assert!(listed.runs.contains(&RunOutcome {
                run,
                state: before.state.clone()
            }));
        } else {
            let calls = self.trace.drain();
            if self.verb == verbs::DISCARD && basis.is_none() {
                let deletes: Vec<_> = before
                    .sets
                    .iter()
                    .map(|id| (powers::DELETE, bytes(&record_key(RecordId(*id)))))
                    .collect();
                assert_eq!(&calls[1..], deletes);
            }
            let state = self.expected_write(run, &before, calls);
            assert_eq!(
                decode::<RunOutcome>(&output),
                RunOutcome {
                    run,
                    state: state.clone()
                }
            );
            assert!(stored.changed.contains(&key));
            if state == RunState::Discarded {
                assert!(row.is_none());
                return;
            }
            let row = row.unwrap();
            assert_eq!(row.stamp.who, actor.id);
            assert_eq!(row.stamp.basis, stored.id.0);
            assert_eq!(
                row.read_in_form::<RunRow>().unwrap(),
                RunRow { state, ..before }
            );
            return;
        }
        assert!(self.trace.drain().is_empty());
        assert_eq!(row.unwrap().read_in_form::<RunRow>().unwrap(), before);
    }

    fn matrix(mut self) {
        let verb = self.verb.clone();
        let sibling = if verb == verbs::READ {
            verbs::LIST
        } else {
            verbs::READ
        };
        let power = setting_key_power(&key(&verb)).unwrap();
        let owner_target = self.target();
        self.opened(owner_target, None);
        let run = self.target();
        self.closed(verb.clone(), run);
        self.non_owner_giver(power.clone());
        self.closed(verb.clone(), run);
        let opening = give(&mut self.v, self.actor, &[power]);
        self.closed(sibling.clone(), run);
        self.nested(Some(self.actor), run);
        self.nested(None, run);
        if verb == verbs::READ {
            let own = self.relay(Some(self.starter), run);
            assert_eq!(decode::<RunSeen>(&own.done.unwrap()).row, self.row(run));
        }
        self.opened(run, Some(opening));
        let take = self.v.owner_answer(
            grant::TAKE_BACK,
            &TakeBack {
                grant: GrantId(opening),
            },
            log_place(),
        );
        self.v.done_or_confirmed(take, &grant::TAKE_BACK);
        let fresh = self.target();
        self.closed(verb.clone(), fresh);
        // An opening on the sibling is not a basis for the nested verb either.
        set(&mut self.v, &sibling, true);
        self.nested(Some(self.actor), fresh);
        set(&mut self.v, &sibling, false);
        set(&mut self.v, &verb, true);
        self.closed(sibling, fresh);
        if verb == verbs::READ {
            // A true Setting is the nested verb's own Gate decision, not a
            // delegated Grant from the outer call.
            let called = self.relay(Some(self.actor), fresh);
            assert_eq!(
                *self.trace.decision.lock().unwrap(),
                Some(OwnerAccess::SettingOpen)
            );
            assert_eq!(
                decode::<RunSeen>(&called.done.unwrap()).row,
                self.row(fresh)
            );
        }
        let basis = owner_open_setting_basis(&key(&verb));
        self.opened(fresh, Some(basis));
        if verb == verbs::GIVE_UP {
            self.trace.order_done.store(true, Ordering::SeqCst);
            let done = self.target();
            self.opened(done, Some(basis));
        }
        set(&mut self.v, &verb, false);
        let closed = self.target();
        self.closed(verb.clone(), closed);
        if verb == verbs::DISCARD {
            self.unreadable_part(closed);
        }
        if verb == verbs::START {
            self.start_here(closed);
        }
        if verb == verbs::READ {
            self.actor = self.v.let_in_agent("Otter", None);
            self.ordinary = give(&mut self.v, self.actor, &[verbs::READ, powers::READ]);
            self.closed(verbs::READ, closed);
            let named = give(
                &mut self.v,
                self.actor,
                &[setting_key_power(&key(&verb)).unwrap()],
            );
            self.opened(closed, Some(named));
        }
    }

    fn start_here(&mut self, run: Id) {
        self.trace.place_order.store(true, Ordering::SeqCst);
        let args = self.args(&verbs::START, run);
        let answer = self
            .v
            .call(Some(self.starter.key), verbs::START, args, home());
        let (out, receipt) = done(answer, &verbs::START);
        let order = gpu::order_id_by_key(&home(), self.starter.person.0, &run.to_stored());
        assert_eq!(
            decode::<RunOutcome>(&out),
            RunOutcome {
                run,
                state: RunState::Ordered { order }
            }
        );
        assert_eq!(self.row(run).state, RunState::Ordered { order });
        assert_eq!(receipt.actor, Holder::person(self.starter.person));
        let calls: Vec<_> = self.trace.drain().into_iter().map(|(v, _)| v).collect();
        assert_eq!(
            calls,
            [
                orders::WORKLOAD_PIN,
                verbs::PIN_DISPATCH,
                orders::ORDER_PLACE
            ]
        );
    }

    fn unreadable_part(&mut self, run: Id) {
        let before = self.row(run);
        for id in &before.sets {
            let key = record_key(RecordId(*id));
            let read = Name::new("memory.read_row");
            let answer = self.v.call_as(&self.actor.key, read.clone(), &key, home());
            assert_eq!(done(answer, &read).0, vec![0]);
        }
        self.trace.unreadable.store(true, Ordering::SeqCst);
        let args = RunRef { run };
        let starter = self.starter.key;
        for hidden in [true, false] {
            self.trace.hidden.store(hidden, Ordering::SeqCst);
            let answer = self.v.call_as(&starter, verbs::DISCARD, &args, home());
            assert_eq!(refused(answer).word, words::PART_GONE);
            assert_eq!(self.row(run), before);
            assert!(self.trace.drain().is_empty());
        }
        let opening = give(
            &mut self.v,
            self.starter,
            &[setting_key_power(&key(&verbs::DISCARD)).unwrap()],
        );
        set_mode(&mut self.v, classes::DELETE_ITEMS, Mode::AlwaysAsk);
        let held = self.v.call_as(&starter, verbs::DISCARD, &args, home());
        assert!(matches!(held, CallAnswer::Held { .. }), "{held:?}");
        assert_eq!(self.row(run).state, RunState::Discarding);
        assert_eq!(
            self.trace.drain(),
            vec![
                (verbs::MARK_DISCARDING, bytes(&args)),
                (powers::DELETE, bytes(&record_key(RecordId(before.sets[0]))))
            ]
        );
        set_mode(&mut self.v, classes::DELETE_ITEMS, Mode::NeverAsk);
        let answer = self.v.call_as(&starter, verbs::DISCARD, &args, home());
        let (out, receipt) = done(answer, &verbs::DISCARD);
        assert_eq!(receipt.under.last(), Some(&opening));
        assert_eq!(decode::<RunOutcome>(&out).state, RunState::Discarded);
        assert_eq!(
            refused(self.v.owner_answer(verbs::READ, &args, home())).word,
            words::NO_SUCH_RUN
        );
        let deletes: Vec<_> = before
            .sets
            .iter()
            .map(|id| (powers::DELETE, bytes(&record_key(RecordId(*id)))))
            .collect();
        assert_eq!(self.trace.drain(), deletes);
    }

    fn standalone(mut self) {
        let run = self.prepare();
        let args = self.args(&self.verb, run);
        let answer = self
            .v
            .call(Some(self.starter.key), self.verb.clone(), args, home());
        assert_eq!(refused(answer).word, words::NO_SUCH_ENTRY);
        self.nested(Some(self.starter), run);
        assert_eq!(self.row(run).state, RunState::Prepared);
    }
}

#[test]
fn owner_key_training() {
    check_keys();
    for verb in VERBS {
        eprintln!("checking {verb}");
        Case::new(verb).matrix();
    }
    for child in [verbs::PIN_DISPATCH, verbs::MARK_DISCARDING] {
        Case::new(child).standalone();
    }
}

fn set_mode_at(v: &mut Vault, class: Name, at: Reach, whom: Whom, mode: Mode) {
    let (about, author) = (
        Subject::Class(class),
        Author::PolicyHolder(v.owner_person()),
    );
    let row = ModeRow {
        id: mode_row_id(&about, &at, &whom, &author),
        about,
        at,
        whom,
        mode,
        author,
    };
    let answer = v.owner_answer(
        checkin::WRITE_MODE_ROW,
        &checkin::ModeChange::Put(row),
        log_place(),
    );
    v.done_or_confirmed(answer, &checkin::WRITE_MODE_ROW);
}

fn give_with_role(v: &mut Vault, to: LetIn, role: Option<Name>, powers: &[Name]) -> Id {
    let args = Give::new(
        Holder::person(to.person),
        role,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let receipt = match v.owner_answer(grant::GIVE, &args, log_place()) {
        CallAnswer::Done { receipt, .. } => receipt,
        CallAnswer::Held { held, receipt } => {
            v.answer_the_ask_of(held);
            v.ticks(8)
                .into_iter()
                .find(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied)
                .unwrap()
        }
        other => panic!("grant: {other:?}"),
    };
    GrantId::of(&[&receipt.acts[0].0.to_stored()]).0
}

fn open_asks_for(
    v: &mut Vault,
    approver: Option<core_secret::KeyHandle>,
) -> Vec<checkin::OpenAskSeen> {
    v.done_by(approver, checkin::OPEN_ASKS, &(), log_place())
}

fn approve_ask_as(
    v: &mut Vault,
    approver: Option<core_secret::KeyHandle>,
    ask: &checkin::OpenAskSeen,
) -> Vec<Receipt> {
    let confirm = checkin::AnswerArgs {
        ask: ask.ask,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
        effect: ask.effect,
    };
    done(
        v.call(approver, checkin::ANSWER, frame(&confirm), log_place()),
        &checkin::ANSWER,
    );
    v.ticks(8)
}

fn approve_ask_on_other_thread(
    v: Vault,
    approver: Option<core_secret::KeyHandle>,
    ask: checkin::OpenAskSeen,
) -> (Vault, Vec<Receipt>) {
    std::thread::spawn(move || {
        let mut v = v;
        let receipts = approve_ask_as(&mut v, approver, &ask);
        (v, receipts)
    })
    .join()
    .expect("approval thread completed")
}

/// Calls an outer verb (`train.start`, `train.start.outside`, or `train.discard`) and asserts
/// that Check-in directly holds its inner continuation (`train.pin_dispatch` or
/// `train.mark_discarding`), returning the outer call id and the inner ask visible to `approver`.
fn hold_inner_continuation(
    v: &mut Vault,
    who: Option<core_secret::KeyHandle>,
    approver: Option<core_secret::KeyHandle>,
    outer: Name,
    args: ActInput,
    inner: Name,
) -> (Id, checkin::OpenAskSeen) {
    let before: std::collections::BTreeSet<_> = open_asks_for(v, approver)
        .into_iter()
        .map(|a| a.ask)
        .collect();
    let answer = v.call(who, outer.clone(), args, home());
    let CallAnswer::Held { receipt, .. } = answer else {
        panic!("{outer} should wait on held {inner}: {answer:?}");
    };
    let asks = open_asks_for(v, approver);
    let ask = asks
        .into_iter()
        .filter(|a| !before.contains(&a.ask))
        .find(|a| a.verb.as_ref() == Some(&inner))
        .unwrap_or_else(|| panic!("expected held ask for {inner}"));
    (receipt.call.0, ask)
}

struct HeldCase {
    v: Vault,
    starter: LetIn,
    delegate: LetIn,
    outsider: LetIn,
    delegate_member: Id,
    prepare: PrepareArgs,
    base: CheckpointPin,
    spare: Id,
}

impl HeldCase {
    fn new(relay_target: Name) -> Self {
        let trace = Arc::new(Trace::default());
        trace.place_order.store(true, Ordering::SeqCst);
        let (relay, caller) = calling_pack::calling(relay_target);
        let build = Build::default()
            .with_pack(
                proofs_test_client::declaration(),
                proofs_test_client::body(),
            )
            .with_pack(
                declaration(),
                Observed {
                    train: body(),
                    trace: trace.clone(),
                },
            )
            .with_pack(relay.clone(), caller);
        let mut v = Vault::open(build);
        for d in [proofs_test_client::declaration(), declaration(), relay] {
            v.install(&d);
        }
        // Keep OUTBOUND_SEND and DELETE_ITEMS NeverAsk, and never call
        // `never_ask_for_reversible_work()` so default Vault settings apply.
        set_mode(&mut v, classes::OUTBOUND_SEND, Mode::NeverAsk);
        set_mode(&mut v, classes::DELETE_ITEMS, Mode::NeverAsk);
        let starter = v.let_in("Linden", None);
        let delegate = v.let_in("Birch", None);
        let outsider = v.let_in("Rowan", None);
        // Outer training powers stand on a Member role Grant (NeverAsk for REVERSIBLE_WORK),
        // while `train.pin_dispatch` and `train.mark_discarding` stand on a roleless ordinary
        // Grant (AlwaysAsk by default without `never_ask_for_reversible_work()`), so Check-in
        // holds the inner continuation directly.
        let mut outer_powers = VERBS.to_vec();
        outer_powers.extend([
            powers::READ,
            powers::DELETE,
            calling_pack::CALL,
            checkin::OPEN_ASKS,
            checkin::ANSWER,
        ]);
        let inner_powers = [verbs::PIN_DISPATCH, verbs::MARK_DISCARDING];
        let delegate_member = give_with_role(&mut v, delegate, Some(roles::MEMBER), &outer_powers);
        give_with_role(&mut v, delegate, None, &inner_powers);
        give_with_role(&mut v, outsider, Some(roles::MEMBER), &outer_powers);
        give_with_role(&mut v, outsider, None, &inner_powers);
        outer_powers.extend([verbs::PREPARE, proofs_test_client::verbs::PUT]);
        give_with_role(&mut v, starter, Some(roles::MEMBER), &outer_powers);
        give_with_role(&mut v, starter, None, &inner_powers);
        let rows = (0..12)
            .map(|i| {
                harness::note(
                    &mut v,
                    Some(starter.key),
                    &format!("held continuation line {i}"),
                )
            })
            .collect();
        let prepare = PrepareArgs {
            seat: Seat::Role {
                role: "chat".into(),
            },
            rows,
            held_out_permille: 300,
        };
        let base = keep(&mut v);
        let spare = v
            .done_by::<_, Prepared>(Some(starter.key), verbs::PREPARE, &prepare, home())
            .run;
        *trace.spare.lock().unwrap() = Some(spare);
        Self {
            v,
            starter,
            delegate,
            outsider,
            delegate_member,
            prepare,
            base,
            spare,
        }
    }

    fn add_approver(&mut self) -> LetIn {
        let approver = self.v.let_in("Alder", None);
        let made = self.v.owner_answer(
            grant::MAKE_OWNER,
            &Holder::person(approver.person),
            log_place(),
        );
        self.v.done_or_confirmed(made, &grant::MAKE_OWNER);
        approver
    }

    fn prepare_starter(&mut self) -> Id {
        let answer = self.v.call(
            Some(self.starter.key),
            verbs::PREPARE,
            frame(&self.prepare),
            home(),
        );
        match answer {
            CallAnswer::Done { output, .. } => decode::<Prepared>(&output).run,
            CallAnswer::Held { held, receipt } => {
                self.v.answer_the_ask_of(held);
                let receipts = self.v.ticks(8);
                assert!(
                    receipts
                        .iter()
                        .any(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied),
                    "prepare applied: {receipts:?}"
                );
                let run = Id::of(
                    pack_model_training::pure::PURPOSE_RUN,
                    &[&receipt.call.0.to_stored()],
                );
                assert_eq!(self.row(run).state, RunState::Prepared);
                run
            }
            other => panic!("prepare: {other:?}"),
        }
    }

    fn row(&mut self, run: Id) -> RunRow {
        self.v
            .owner::<_, RunSeen>(verbs::READ, &RunRef { run }, home())
            .row
    }

    fn start_args(&self, run: Id) -> ActInput {
        frame(&StartArgs {
            run,
            base: self.base.clone(),
            recipe: "small".into(),
            request: request(),
            writes: vec![(FileKind::Weights, "model.safetensors".into())],
        })
    }

    fn start_outside_args(&self, run: Id) -> ActInput {
        let probes = ProbePlan {
            harness: "probe@1".into(),
            settings: vec![],
            cases: vec![ProbeCase {
                id: "one".into(),
                input: BlobHash::of(b"probe"),
            }],
        };
        frame(&StartOutsideArgs {
            run,
            base: self.base.clone(),
            recipe: "small".into(),
            filler: FILLER,
            probes,
            writes: vec![(FileKind::Weights, "model.safetensors".into())],
        })
    }

    fn pin_args(&self, run: Id) -> PinDispatchArgs {
        PinDispatchArgs {
            run,
            runs_on: RunsOn::Here,
            base: self.base.clone(),
            recipe: "small".into(),
            workload: Some(workload()),
            probes: None,
            writes: vec![(FileKind::Weights, "model.safetensors".into())],
        }
    }
}

#[test]
fn held_pin_dispatch_succeeds_across_reopen_and_thread() {
    let mut c = HeldCase::new(verbs::PIN_DISPATCH);

    // 1. Starter `train.start` under default Vault settings (no never_ask_for_reversible_work()):
    //    `train.pin_dispatch` holds directly, survives vault close/reopen, and finishes `Ordered`
    //    when approved on a different thread.
    let run_starter = c.prepare_starter();
    let args = c.start_args(run_starter);
    let (call_starter, ask_starter) = hold_inner_continuation(
        &mut c.v,
        Some(c.starter.key),
        None,
        verbs::START,
        args,
        verbs::PIN_DISPATCH,
    );
    assert_eq!(c.row(run_starter).state, RunState::Prepared);
    c.v.close();
    c.v.reopen();
    let (v, receipts) = approve_ask_on_other_thread(c.v, None, ask_starter);
    c.v = v;
    assert!(
        receipts
            .iter()
            .any(|r| r.call.0 == call_starter && r.end == ReceiptEnd::Applied),
        "starter train.start applied after held pin_dispatch approval: {receipts:?}"
    );
    let expected_order =
        gpu::order_id_by_key(&home(), c.starter.person.0, &run_starter.to_stored());
    assert_eq!(
        c.row(run_starter).state,
        RunState::Ordered {
            order: expected_order
        }
    );

    // 2. Starter `train.start.outside` under default Vault settings (OUTBOUND_SEND = NeverAsk):
    //    held `train.pin_dispatch` survives close/reopen + different-thread approval -> `SentOut`.
    let run_out_starter = c.prepare_starter();
    let args = c.start_outside_args(run_out_starter);
    let (call_out_starter, ask_out_starter) = hold_inner_continuation(
        &mut c.v,
        Some(c.starter.key),
        None,
        verbs::START_OUTSIDE,
        args,
        verbs::PIN_DISPATCH,
    );
    assert_eq!(c.row(run_out_starter).state, RunState::Prepared);
    c.v.close();
    c.v.reopen();
    let (v, receipts) = approve_ask_on_other_thread(c.v, None, ask_out_starter);
    c.v = v;
    assert!(
        receipts
            .iter()
            .any(|r| r.call.0 == call_out_starter && r.end == ReceiptEnd::Applied),
        "starter train.start.outside applied: {receipts:?}"
    );
    assert_eq!(
        c.row(run_out_starter).state,
        RunState::SentOut {
            key: run_out_starter
        }
    );

    // 3. Owner `train.start.outside` on starter's run under AlwaysAsk on REVERSIBLE_WORK at
    //    `home()`: `train.pin_dispatch` holds directly for a holder on the ladder (`approver`),
    //    survives close/reopen, and finishes `SentOut`.
    let approver = c.add_approver();
    let owner = c.v.owner_person();
    set_mode_at(
        &mut c.v,
        classes::REVERSIBLE_WORK,
        Reach::At(home()),
        Whom::Person(owner),
        Mode::AlwaysAsk,
    );
    let run_out_owner = c.prepare_starter();
    let args = c.start_outside_args(run_out_owner);
    let (call_out_owner, ask_out_owner) = hold_inner_continuation(
        &mut c.v,
        None,
        Some(approver.key),
        verbs::START_OUTSIDE,
        args,
        verbs::PIN_DISPATCH,
    );
    assert_eq!(c.row(run_out_owner).state, RunState::Prepared);
    c.v.close();
    c.v.reopen();
    let receipts = approve_ask_as(&mut c.v, Some(approver.key), &ask_out_owner);
    assert!(
        receipts
            .iter()
            .any(|r| r.call.0 == call_out_owner && r.end == ReceiptEnd::Applied),
        "owner train.start.outside applied: {receipts:?}"
    );
    assert_eq!(
        c.row(run_out_owner).state,
        RunState::SentOut { key: run_out_owner }
    );
}

#[test]
fn held_mark_discarding_succeeds_for_starter_owner_and_delegates_across_reopen() {
    let mut c = HeldCase::new(verbs::MARK_DISCARDING);

    // 1. Starter `train.discard` under default Vault settings: `train.mark_discarding` holds
    //    directly, survives vault close/reopen + different-thread approval -> `Discarded`.
    let run_starter = c.prepare_starter();
    let (call_starter, ask_starter) = hold_inner_continuation(
        &mut c.v,
        Some(c.starter.key),
        None,
        verbs::DISCARD,
        frame(&RunRef { run: run_starter }),
        verbs::MARK_DISCARDING,
    );
    assert_eq!(c.row(run_starter).state, RunState::Prepared);
    c.v.close();
    c.v.reopen();
    let (v, receipts) = approve_ask_on_other_thread(c.v, None, ask_starter);
    c.v = v;
    assert!(
        receipts
            .iter()
            .any(|r| r.call.0 == call_starter && r.end == ReceiptEnd::Applied),
        "starter train.discard applied: {receipts:?}"
    );
    assert_eq!(
        refused(c.v.owner_answer(verbs::READ, &RunRef { run: run_starter }, home())).word,
        words::NO_SUCH_RUN
    );

    // 2. Authorized non-Owner delegate via direct Owner Grant (`train.owner_open.discard`):
    //    `train.mark_discarding` holds directly, approved on different thread after reopen.
    let opening_grant = give(
        &mut c.v,
        c.delegate,
        &[setting_key_power(&key(&verbs::DISCARD)).unwrap()],
    );
    let run_grant = c.prepare_starter();
    let (call_grant, ask_grant) = hold_inner_continuation(
        &mut c.v,
        Some(c.delegate.key),
        None,
        verbs::DISCARD,
        frame(&RunRef { run: run_grant }),
        verbs::MARK_DISCARDING,
    );
    assert_eq!(c.row(run_grant).state, RunState::Prepared);
    c.v.close();
    c.v.reopen();
    let (v, receipts) = approve_ask_on_other_thread(c.v, None, ask_grant);
    c.v = v;
    let applied = receipts
        .iter()
        .find(|r| r.call.0 == call_grant && r.end == ReceiptEnd::Applied)
        .expect("delegate direct-grant train.discard applied");
    assert_eq!(applied.under, vec![c.delegate_member, opening_grant]);
    assert_eq!(
        refused(c.v.owner_answer(verbs::READ, &RunRef { run: run_grant }, home())).word,
        words::NO_SUCH_RUN
    );

    // 3. Revoke direct Owner Grant, then open via Setting `train.owner_open.discard = true`.
    let take_back = c.v.owner_answer(
        grant::TAKE_BACK,
        &TakeBack {
            grant: GrantId(opening_grant),
        },
        log_place(),
    );
    c.v.done_or_confirmed(take_back, &grant::TAKE_BACK);
    set(&mut c.v, &verbs::DISCARD, true);
    let run_setting = c.prepare_starter();
    let (call_setting, ask_setting) = hold_inner_continuation(
        &mut c.v,
        Some(c.delegate.key),
        None,
        verbs::DISCARD,
        frame(&RunRef { run: run_setting }),
        verbs::MARK_DISCARDING,
    );
    assert_eq!(c.row(run_setting).state, RunState::Prepared);
    c.v.close();
    c.v.reopen();
    let receipts = approve_ask_as(&mut c.v, None, &ask_setting);
    let applied = receipts
        .iter()
        .find(|r| r.call.0 == call_setting && r.end == ReceiptEnd::Applied)
        .expect("delegate setting-open train.discard applied");
    assert_eq!(
        applied.under,
        vec![
            c.delegate_member,
            owner_open_setting_basis(&key(&verbs::DISCARD))
        ]
    );
    assert_eq!(
        refused(c.v.owner_answer(verbs::READ, &RunRef { run: run_setting }, home())).word,
        words::NO_SUCH_RUN
    );

    // 4. Owner `train.discard` on starter's run under AlwaysAsk at `home()` for the Owner:
    //    survives vault close/reopen and finishes `Discarded` once approved by a second Owner.
    let approver = c.add_approver();
    let owner = c.v.owner_person();
    let run_owner = c.prepare_starter();
    set_mode_at(
        &mut c.v,
        classes::REVERSIBLE_WORK,
        Reach::At(home()),
        Whom::Person(owner),
        Mode::AlwaysAsk,
    );
    set_mode_at(
        &mut c.v,
        classes::REVERSIBLE_WORK,
        Reach::At(home()),
        Whom::Role(roles::MEMBER),
        Mode::AlwaysAsk,
    );
    let (call_owner, ask_owner) = hold_inner_continuation(
        &mut c.v,
        None,
        Some(approver.key),
        verbs::DISCARD,
        frame(&RunRef { run: run_owner }),
        verbs::DISCARD,
    );
    assert_eq!(c.row(run_owner).state, RunState::Prepared);
    c.v.close();
    c.v.reopen();
    let receipts = approve_ask_as(&mut c.v, Some(approver.key), &ask_owner);
    assert!(
        receipts
            .iter()
            .any(|r| r.call.0 == call_owner && r.end == ReceiptEnd::Applied),
        "owner train.discard applied: {receipts:?}"
    );
    assert_eq!(
        refused(c.v.owner_answer(verbs::READ, &RunRef { run: run_owner }, home())).word,
        words::NO_SUCH_RUN
    );
    let (about, author) = (
        Subject::Class(classes::REVERSIBLE_WORK),
        Author::PolicyHolder(owner),
    );
    for whom in [Whom::Person(owner), Whom::Role(roles::MEMBER)] {
        let mode_id = mode_row_id(&about, &Reach::At(home()), &whom, &author);
        let cleared = c.v.owner_answer(
            checkin::WRITE_MODE_ROW,
            &checkin::ModeChange::Clear(mode_id),
            log_place(),
        );
        c.v.done_or_confirmed(cleared, &checkin::WRITE_MODE_ROW);
    }

    // 5. Different-pack nested call to `train.mark_discarding` refuses with `train.no_such_run`.
    let untouched = c.prepare_starter();
    let relay_answer =
        c.v.owner_answer(calling_pack::CALL, &RunRef { run: untouched }, home());
    let relayed: calling_pack::Called = decode(&done(relay_answer, &calling_pack::CALL).0);
    assert_eq!(relayed.verb, verbs::MARK_DISCARDING);
    assert_eq!(
        relayed.refused.as_deref(),
        Some(words::NO_SUCH_RUN.as_str())
    );
    assert_eq!(c.row(untouched).state, RunState::Prepared);
}

#[test]
fn multiple_held_continuations_and_security_boundaries() {
    let mut c = HeldCase::new(verbs::PIN_DISPATCH);
    give(
        &mut c.v,
        c.delegate,
        &[setting_key_power(&key(&verbs::DISCARD)).unwrap()],
    );

    // Park three held continuations simultaneously: local start, outside start (Owner under
    // AlwaysAsk at `home()`), and delegate discard.
    let run_local = c.prepare_starter();
    let run_outside = c.prepare_starter();
    let run_discard = c.prepare_starter();

    let local_args = c.start_args(run_local);
    let (call_local, ask_local) = hold_inner_continuation(
        &mut c.v,
        Some(c.starter.key),
        None,
        verbs::START,
        local_args,
        verbs::PIN_DISPATCH,
    );
    let (call_discard, ask_discard) = hold_inner_continuation(
        &mut c.v,
        Some(c.delegate.key),
        None,
        verbs::DISCARD,
        frame(&RunRef { run: run_discard }),
        verbs::MARK_DISCARDING,
    );
    let approver = c.add_approver();
    let owner = c.v.owner_person();
    set_mode_at(
        &mut c.v,
        classes::REVERSIBLE_WORK,
        Reach::At(home()),
        Whom::Person(owner),
        Mode::AlwaysAsk,
    );
    let outside_args = c.start_outside_args(run_outside);
    let (call_outside, ask_outside) = hold_inner_continuation(
        &mut c.v,
        None,
        Some(approver.key),
        verbs::START_OUTSIDE,
        outside_args,
        verbs::PIN_DISPATCH,
    );
    assert_eq!(c.row(run_local).state, RunState::Prepared);
    assert_eq!(c.row(run_outside).state, RunState::Prepared);
    assert_eq!(c.row(run_discard).state, RunState::Prepared);

    // Clear the AlwaysAsk row at `home()` before checking direct/relayed calls through the Gate
    // so the bodies execute directly and prove exact refusal words while all three held
    // continuations remain pending.
    let (about, author) = (
        Subject::Class(classes::REVERSIBLE_WORK),
        Author::PolicyHolder(owner),
    );
    let mode_id = mode_row_id(&about, &Reach::At(home()), &Whom::Person(owner), &author);
    let cleared = c.v.owner_answer(
        checkin::WRITE_MODE_ROW,
        &checkin::ModeChange::Clear(mode_id),
        log_place(),
    );
    c.v.done_or_confirmed(cleared, &checkin::WRITE_MODE_ROW);

    // 1. Standalone direct calls refuse with `train.no_such_entry`.
    let standalone_pin =
        c.v.owner_answer(verbs::PIN_DISPATCH, &c.pin_args(run_local), home());
    assert_eq!(refused(standalone_pin).word, words::NO_SUCH_ENTRY);
    let standalone_mark =
        c.v.owner_answer(verbs::MARK_DISCARDING, &RunRef { run: run_discard }, home());
    assert_eq!(refused(standalone_mark).word, words::NO_SUCH_ENTRY);

    // 2. Different-pack nested call to `train.pin_dispatch` refuses with `train.no_such_run`.
    let relay_answer =
        c.v.owner_answer(calling_pack::CALL, &c.pin_args(run_local), home());
    let relayed: calling_pack::Called = decode(&done(relay_answer, &calling_pack::CALL).0);
    assert_eq!(relayed.verb, verbs::PIN_DISPATCH);
    assert_eq!(
        relayed.refused.as_deref(),
        Some(words::NO_SUCH_RUN.as_str())
    );

    // 3. Unauthorized non-Owner without opening refuses with `train.no_such_run`.
    let unauth_discard = c.v.call(
        Some(c.outsider.key),
        verbs::DISCARD,
        frame(&RunRef { run: run_discard }),
        home(),
    );
    assert_eq!(refused(unauth_discard).word, words::NO_SUCH_RUN);
    let unauth_start = c.v.call(
        Some(c.outsider.key),
        verbs::START_OUTSIDE,
        c.start_outside_args(run_outside),
        home(),
    );
    assert_eq!(refused(unauth_start).word, words::NO_SUCH_RUN);

    // 4. Forged same-pack nested call with a different `cx.act` cannot hijack any pending held
    //    continuation, and leaves all three pending continuations intact.
    c.v.close();
    let snap = c.v.machine.closed_store().snapshot();
    let train = body();
    let forged_cx = ActContext {
        actor: Holder::person(c.starter.person),
        for_whom: Holder::person(c.starter.person),
        place: home(),
        settings: Default::default(),
        at: core_pack_api::rows::scope::Moment(1),
        act: Id::of(Purpose::new("train.test"), &[b"forged-act"]),
        scope: core_pack_api::rows::scope::ScopeValue::nothing(
            c.starter.person.0,
            core_pack_api::rows::scope::Moment(1),
        ),
    };
    struct MinimalCore {
        calling: Option<Name>,
        by_body: bool,
    }
    impl CoreCalls for MinimalCore {
        fn called_by_a_body(&self) -> bool {
            self.by_body
        }
        fn calling_pack(&self) -> Option<Name> {
            self.calling.clone()
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("refused before memory")
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!("refused before read_blob")
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!("refused before stage_blob")
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            unreachable!("refused before call_port")
        }
        fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
            unreachable!("refused before call_verb")
        }
    }
    let forged_pin_input = frame(&c.pin_args(run_local)).encode();
    let forged_same_pack = MinimalCore {
        calling: Some(PACK),
        by_body: true,
    };
    assert_eq!(
        train
            .call(
                &verbs::PIN_DISPATCH,
                &forged_cx,
                &snap,
                &forged_pin_input,
                &forged_same_pack,
            )
            .unwrap_err()
            .word,
        words::NO_SUCH_RUN
    );
    let forged_other_pack = MinimalCore {
        calling: Some(Name::new("other")),
        by_body: true,
    };
    assert_eq!(
        train
            .call(
                &verbs::MARK_DISCARDING,
                &forged_cx,
                &snap,
                &frame(&RunRef { run: run_discard }).encode(),
                &forged_other_pack,
            )
            .unwrap_err()
            .word,
        words::NO_SUCH_RUN
    );
    drop(snap);
    c.v.reopen();

    // Approve all three out of order (outside on another thread, then discard, then local).
    // `Observed::check_child` runs on every single resumed child, proving wrong run, wrong actor,
    // wrong place, and immediate replay all refuse with `train.no_such_run`.
    let (v, r_outside) = approve_ask_on_other_thread(c.v, Some(approver.key), ask_outside);
    c.v = v;
    assert!(
        r_outside
            .iter()
            .any(|r| r.call.0 == call_outside && r.end == ReceiptEnd::Applied)
    );
    assert_eq!(
        c.row(run_outside).state,
        RunState::SentOut { key: run_outside }
    );
    assert_eq!(c.row(run_local).state, RunState::Prepared);
    assert_eq!(c.row(run_discard).state, RunState::Prepared);

    let r_discard = approve_ask_as(&mut c.v, None, &ask_discard);
    assert!(
        r_discard
            .iter()
            .any(|r| r.call.0 == call_discard && r.end == ReceiptEnd::Applied)
    );
    assert_eq!(
        refused(c.v.owner_answer(verbs::READ, &RunRef { run: run_discard }, home())).word,
        words::NO_SUCH_RUN
    );
    assert_eq!(c.row(run_local).state, RunState::Prepared);

    let r_local = approve_ask_as(&mut c.v, None, &ask_local);
    assert!(
        r_local
            .iter()
            .any(|r| r.call.0 == call_local && r.end == ReceiptEnd::Applied)
    );
    let expected_order = gpu::order_id_by_key(&home(), c.starter.person.0, &run_local.to_stored());
    assert_eq!(
        c.row(run_local).state,
        RunState::Ordered {
            order: expected_order
        }
    );
    assert_eq!(c.row(c.spare).state, RunState::Prepared);
}
