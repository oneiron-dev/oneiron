//! End-to-end Gate regression suite for Objective 21 sole-Owner caller-program confirmation.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{
    AskId, AskRow, AskTo, Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes,
    mode_row_id, read_ask,
};
use core_decls::grant::{GrantId, GrantKind, Holder, Reach, owner_open_key, pack_holder};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::call::{HandedValue, HeldAct, read_held, resume_held, run as call_run};
use core_gate::commit::commit_at;
use core_gate::core_body::part_a::pack::{LIST_VERBS, Nothing, VerbListed};
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OWN_ASK_STATE, OpenAskSeen, OwnAskSeen,
};
use core_gate::core_body::part_b::machine::{NAME_AGENT, NameArgs, SET_NAME};
use core_gate::core_body::part_b::people::{InviteArgs, Invited, REMOVE_KEY, RemoveKeyArgs};
use core_gate::judge::ProvedActor;
use core_gate::kinds::{TABLE_HELD, TABLE_RECEIPT};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{
    ActHeader, CallAnswer, CallId, CallReq, CarriedBy, CommitPlan, Gate, Origin, Ports, Receipt,
    ReceiptEnd, Times,
};
use core_gate_read::carry::{
    CarrySession, KIND_CARRY_SESSION, session_id, session_key, words::DIRECT_ONLY,
};
use core_gate_read::opening::{
    OfferedAnswer, OpeningBinding, OpeningChoice, OpeningRequest, OpeningSource, OpeningTarget,
    normalize_reach,
};
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::is_owner_grant;
use core_grant::words::MISSING_POWER;
use core_machine::MachineId;
use core_machine::acts::AgentNamed;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, VerbPattern, Version,
};
use core_people::acts::{
    KeyClass, PURPOSE_KEY_POSSESSION, PURPOSE_KIT_SECOND, kit_add_second, kit_message,
    possession_message,
};
use core_people::keys::{enrol_key, set_recovery_root_keys};
use core_people::proof::PURPOSE_CALLER_PROOF;
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_run::{Here, NewWork, StartedUnder, WorkId, WorkKind, enqueue};
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use core_vault::{ActBody, SignedAct, log};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const TEST_PURPOSE: Purpose = Purpose::new("test.opening_program_confirm");
const PACK: Name = Name::new("prog");
const KIND_ENTRY: Name = Name::new("prog.entry");
const EFF_EXEC: Name = Name::new("prog.execute");
const EFF_WRITE: Name = Name::new("prog.write");

const RUN: Name = Name::new("prog.run");
const CHAIN_PROXY: Name = Name::new("prog.chain_proxy");
const OWNER_WRITE: Name = Name::new("prog.owner_write");
const OWNER_WRITE_TWO: Name = Name::new("prog.owner_write_two");
const DIRECT_LISTED_NO_OPEN: Name = Name::new("prog.direct_listed_no_open");
const PRIVATE_WITH_OPEN: Name = Name::new("prog.private_with_open");
const CORE_ONLY_WITH_OPEN: Name = Name::new("prog.core_only_with_open");
const DIRECT_OWNER_WRITE: Name = Name::new("prog.direct_owner_write");

const OPENING_REQUIRED: Name = Name::new("gate.opening_required");
const OWNER_ONLY: Name = Name::new("grant.owner_only");
const ASK_DENIED: Name = Name::new("gate.ask_denied");
const TAG_OPENING: Name = Name::new("checkin.opening");
const TAG_PROGRAM: Name = Name::new("checkin.opening_program");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn entry_key(tag: &str) -> RowKey {
    RowKey::by_id(
        KIND_ENTRY,
        Id::of(TEST_PURPOSE, &[b"entry", tag.as_bytes()]),
    )
}

fn frame<T: Serialize>(value: &T) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(value).expect("args encode"),
        ..ActInput::default()
    }
    .encode()
}

fn owner_open_decl(verb: &Name) -> KeyDecl {
    let key = owner_open_key(verb.as_str()).expect("valid owner_open key");
    KeyDecl::new(
        key,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum ProgStep {
    CallAsCaller {
        verb: Name,
        input: Vec<u8>,
        concurrent_dup: Option<(Name, Vec<u8>)>,
        terminal_on_held: bool,
    },
    CallVerb {
        verb: Name,
        input: Vec<u8>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ProgScript {
    steps: Vec<ProgStep>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ScriptOut {
    results: Vec<StepOutcome>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum StepOutcome {
    Done(Vec<u8>),
    DoneNotAtHand,
    HeldTerminal(Id),
    DupRefused(Name),
}

#[derive(Default)]
struct SpyState {
    outer_runs: AtomicUsize,
    writes: Mutex<BTreeMap<String, usize>>,
    dup_refusals: Mutex<Vec<Name>>,
    last_inner_refusal: Mutex<Option<Name>>,
}

impl SpyState {
    fn record_write(&self, tag: &str) -> usize {
        let mut map = self.writes.lock().expect("lock writes");
        let count = map.entry(tag.to_string()).or_insert(0);
        *count += 1;
        *count
    }

    fn write_count(&self, tag: &str) -> usize {
        self.writes
            .lock()
            .expect("lock writes")
            .get(tag)
            .copied()
            .unwrap_or(0)
    }

    fn record_dup_refusal(&self, word: Name) {
        self.dup_refusals.lock().expect("lock dups").push(word);
    }

    fn take_dup_refusals(&self) -> Vec<Name> {
        std::mem::take(&mut *self.dup_refusals.lock().expect("lock dups"))
    }

    fn record_inner_refusal(&self, word: Name) {
        *self.last_inner_refusal.lock().expect("lock inner") = Some(word);
    }

    fn take_inner_refusal(&self) -> Option<Name> {
        self.last_inner_refusal.lock().expect("lock inner").take()
    }
}

fn pack_decl() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(KIND_ENTRY, KIND_ENTRY, Shape::Table));
    d.effects.push(EffectDecl {
        name: EFF_EXEC,
        guarded: false,
    });
    d.effects.push(EffectDecl {
        name: EFF_WRITE,
        guarded: false,
    });
    d.verbs.push(VerbDecl::write(
        RUN,
        RUN,
        RUN,
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[EFF_EXEC],
    ));
    d.runs_caller_program.push(RUN);

    d.verbs.push(VerbDecl::write(
        CHAIN_PROXY,
        CHAIN_PROXY,
        CHAIN_PROXY,
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[EFF_EXEC],
    ));
    for verb in [
        OWNER_WRITE,
        OWNER_WRITE_TWO,
        DIRECT_LISTED_NO_OPEN,
        DIRECT_OWNER_WRITE,
    ] {
        d.verbs.push(VerbDecl::write(
            verb.clone(),
            verb.clone(),
            verb,
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFF_WRITE],
        ));
    }
    d.direct_only.push(DIRECT_LISTED_NO_OPEN);
    d.direct_only.push(DIRECT_OWNER_WRITE);

    d.verbs.push(VerbDecl {
        callers: Callers::SubjectOwn,
        ..VerbDecl::write(
            PRIVATE_WITH_OPEN,
            PRIVATE_WITH_OPEN,
            PRIVATE_WITH_OPEN,
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFF_WRITE],
        )
    });
    d.verbs.push(VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            CORE_ONLY_WITH_OPEN,
            CORE_ONLY_WITH_OPEN,
            CORE_ONLY_WITH_OPEN,
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFF_WRITE],
        )
    });

    for verb in [
        OWNER_WRITE,
        OWNER_WRITE_TWO,
        PRIVATE_WITH_OPEN,
        CORE_ONLY_WITH_OPEN,
        DIRECT_OWNER_WRITE,
    ] {
        d.keys.push(owner_open_decl(&verb));
    }
    d
}

struct ProgBody {
    pin: Pin,
    spy: Arc<SpyState>,
}

impl CompiledBody for ProgBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let act_in: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(Name::new("prog.bad_input"), "bad ActInput"))?;
        if *verb == RUN || *verb == CHAIN_PROXY {
            if *verb == RUN {
                self.spy.outer_runs.fetch_add(1, Ordering::SeqCst);
            }
            let script: ProgScript = postcard::from_bytes(&act_in.args)
                .map_err(|_| Refusal::new(Name::new("prog.bad_script"), "bad script"))?;
            let mut results = Vec::new();
            for step in script.steps {
                match step {
                    ProgStep::CallAsCaller {
                        verb,
                        input,
                        concurrent_dup,
                        terminal_on_held,
                    } => match core.call_as_caller(&verb, &input) {
                        InnerCall::Done(bytes) => results.push(StepOutcome::Done(bytes)),
                        InnerCall::DoneNotAtHand(_) => results.push(StepOutcome::DoneNotAtHand),
                        InnerCall::Held(held) => {
                            if let Some((dup_verb, dup_input)) = concurrent_dup {
                                match core.call_as_caller(&dup_verb, &dup_input) {
                                    InnerCall::Refused(r) => {
                                        self.spy.record_dup_refusal(r.word.clone());
                                        results.push(StepOutcome::DupRefused(r.word));
                                    }
                                    other => {
                                        panic!(
                                            "concurrent duplicate must be refused, got {other:?}"
                                        )
                                    }
                                }
                            }
                            if terminal_on_held {
                                results.push(StepOutcome::HeldTerminal(held.0));
                                break;
                            }
                            return Ok(Answer::waiting_on(held));
                        }
                        InnerCall::Refused(r) => {
                            self.spy.record_inner_refusal(r.word.clone());
                            return Err(r);
                        }
                    },
                    ProgStep::CallVerb { verb, input } => match core.call_verb(&verb, &input) {
                        InnerCall::Done(bytes) => results.push(StepOutcome::Done(bytes)),
                        InnerCall::DoneNotAtHand(_) => results.push(StepOutcome::DoneNotAtHand),
                        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                        InnerCall::Refused(r) => {
                            self.spy.record_inner_refusal(r.word.clone());
                            return Err(r);
                        }
                    },
                }
            }
            return Ok(Answer {
                output: postcard::to_allocvec(&ScriptOut { results }).expect("out encodes"),
                ..Answer::default()
            });
        }

        if *verb == OWNER_WRITE || *verb == OWNER_WRITE_TWO || *verb == DIRECT_OWNER_WRITE {
            let tag: String = postcard::from_bytes(&act_in.args)
                .map_err(|_| Refusal::new(Name::new("prog.bad_tag"), "bad tag"))?;
            if *verb == OWNER_WRITE && tag == "narrow" {
                let count = self.spy.record_write(&tag);
                let batch =
                    Batch::new().put(Draft::of(entry_key(&tag), KIND_ENTRY, cx.place, &count));
                return Ok(Answer {
                    output: b"narrow-ok".to_vec(),
                    batch,
                    ..Answer::default()
                });
            }
            if !core.owner_access().is_open() {
                return Err(core.deny_opening(Refusal::new(
                    Name::new("prog.owners_only"),
                    "owner access required for this write",
                )));
            }
            let count = self.spy.record_write(&tag);
            let batch = Batch::new().put(Draft::of(entry_key(&tag), KIND_ENTRY, cx.place, &count));
            let output = if *verb == DIRECT_OWNER_WRITE {
                b"private-direct-secret".to_vec()
            } else {
                tag.into_bytes()
            };
            return Ok(Answer {
                output,
                batch,
                ..Answer::default()
            });
        }

        Err(Refusal::new(
            Name::new("prog.unexpected"),
            format!("unexpected target execution: {verb}"),
        ))
    }

    fn hook(
        &self,
        _verb: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct Device {
    id: PersonId,
    keys: Keystore,
    handle: KeyHandle,
}

impl Device {
    fn pub_key(&self) -> PublicKey {
        self.keys.public(&self.handle).expect("public key")
    }

    fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let msg = gate.challenge_for(call, t).message();
        let signature: Signature = self
            .keys
            .sign(&self.handle, PURPOSE_CALLER_PROOF, &msg)
            .expect("sign caller proof");
        Presented::Key {
            key: self.pub_key(),
            signature,
        }
    }

    fn possession(&self, gate: &Gate, person: PersonId, class: KeyClass) -> Signature {
        let msg = possession_message(gate.folded.vault.vault(), person, self.pub_key(), class);
        self.keys
            .sign(&self.handle, PURPOSE_KEY_POSSESSION, &msg)
            .expect("possession signature")
    }
}

struct Env {
    gate: Gate,
    owner: PersonId,
    spy: Arc<SpyState>,
    clock: u64,
    seq: u64,
}

impl Env {
    fn open() -> Self {
        let decl = pack_decl();
        let spy = Arc::new(SpyState::default());
        let body = Arc::new(ProgBody {
            pin: decl.pin(),
            spy: spy.clone(),
        });
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Alice".into(),
            times: at(1_000),
        })
        .expect("open gate");
        let owner = gate.first_person().expect("first person");
        let mut env = Self {
            gate,
            owner,
            spy,
            clock: 2_000,
            seq: 1,
        };
        let install_call = env.next_call("pack.install");
        let install_in = ActInput {
            args: decl.encode(),
            ..ActInput::default()
        }
        .encode();
        let installed = env.owner_call(
            install_call,
            Name::new("pack.install"),
            install_in,
            vault_place(),
        );
        assert!(
            matches!(installed, CallAnswer::Done { .. }),
            "{installed:?}"
        );
        env.tick_clean();
        env
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn next_call(&mut self, tag: &str) -> CallId {
        self.seq += 1;
        CallId::of(&[b"prog-confirm", tag.as_bytes(), &self.seq.to_le_bytes()])
    }

    fn owner_call(&mut self, call: CallId, verb: Name, input: Vec<u8>, place: Place) -> CallAnswer {
        let t = self.next_time();
        let presented = self
            .gate
            .present_signing_key(call, t)
            .expect("owner signing key presents");
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn owner_call_args<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
        let call = self.next_call(verb.as_str());
        self.owner_call(call, verb, frame(args), place)
    }

    fn owner_done<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> Vec<u8> {
        let ans = self.owner_call_args(verb.clone(), args, place);
        match ans {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for {verb}, got {other:?}"),
        }
    }

    fn device_call(
        &mut self,
        dev: &Device,
        call: CallId,
        verb: Name,
        input: Vec<u8>,
        place: Place,
    ) -> CallAnswer {
        let t = self.next_time();
        let presented = dev.present(&self.gate, call, t);
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn owner_confirmed<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) {
        let ans = self.owner_call_args(verb.clone(), args, place);
        match ans {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => {
                let (act, _) = read_held(&self.gate.store.snapshot(), &held).expect("held act");
                let answer_args = AnswerArgs {
                    ask: act.ask,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::HolderKey,
                    effect: act.effect,
                };
                self.owner_done(ANSWER, &answer_args, act.place);
                self.tick_clean();
            }
            other => panic!("expected Done or Held for {verb}, got {other:?}"),
        }
    }

    fn tick_clean(&mut self) {
        for _ in 0..4 {
            let t = self.next_time();
            let rep = self.gate.tick(t, TickBudget::default());
            assert!(
                rep.refused.is_empty(),
                "unexpected tick refusal: {:?}",
                rep.refused
            );
            if rep.drained == 0 {
                break;
            }
        }
    }

    fn tick_drain(&mut self) -> Vec<Refusal> {
        let mut refused = Vec::new();
        for _ in 0..4 {
            let t = self.next_time();
            let rep = self.gate.tick(t, TickBudget::default());
            refused.extend(rep.refused);
            if rep.drained == 0 {
                break;
            }
        }
        refused
    }

    fn set_never_ask_reversible(&mut self, person: PersonId) {
        let about = Subject::Class(classes::REVERSIBLE_WORK);
        let at = Reach::Vault;
        let whom = Whom::Person(person);
        let author = Author::PolicyHolder(self.owner);
        let row = ModeRow {
            id: mode_row_id(&about, &at, &whom, &author),
            about,
            at,
            whom,
            mode: Mode::NeverAsk,
            author,
        };
        self.owner_confirmed(
            Name::new("checkin.write_mode_row"),
            &ModeChange::Put(row),
            vault_place(),
        );
    }

    fn invite(&mut self, label: &str, kind: PersonKind) -> Device {
        let out = self.owner_done(
            Name::new("people.invite"),
            &InviteArgs {
                kind,
                label: label.into(),
                lasts: 86_400_000,
                by_link: true,
                asks_account: false,
            },
            vault_place(),
        );
        let handed: HandedValue = postcard::from_bytes(&out).expect("HandedValue decodes");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("Invited decodes");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("invite secret");
        let mut keys = Keystore::in_memory();
        let handle = keys.generate();
        let t = self.next_time();
        let joined = accept_on_own_proof(
            &mut self.gate,
            &keys,
            &handle,
            invited.invitation,
            secret,
            &format!("join-{label}"),
            vault_place(),
            t,
        )
        .expect("invitee accepts");
        assert!(matches!(joined, CallAnswer::Done { .. }), "{joined:?}");
        Device {
            id: invited.person,
            keys,
            handle,
        }
    }

    fn give(&mut self, holder: Holder, powers: &[Name]) -> GrantId {
        let before: Vec<GrantId> = self
            .gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .map(|g| g.id)
            .collect();
        let give = Give {
            holder,
            role: None,
            powers: powers.iter().cloned().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        self.owner_done(Name::new("grant.give"), &give, vault_place());
        self.gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .find(|g| !before.contains(&g.id))
            .expect("new grant stands")
            .id
    }

    fn make_owner(&mut self, person: PersonId) -> GrantId {
        self.owner_confirmed(
            Name::new("grant.make_owner"),
            &Holder::person(person),
            vault_place(),
        );
        self.gate
            .folded
            .grant
            .standing_of(&Holder::person(person))
            .into_iter()
            .find(|g| is_owner_grant(g))
            .expect("owner grant")
            .id
    }

    fn take_back(&mut self, grant: GrantId) {
        self.owner_confirmed(
            Name::new("grant.take_back"),
            &TakeBack { grant },
            vault_place(),
        );
    }

    fn name_agent(&mut self, agent: PersonId) {
        let machine = MachineId(self.gate.machine);
        self.owner_confirmed(
            NAME_AGENT,
            &AgentNamed {
                agent,
                machine,
                moved_from: None,
            },
            vault_place(),
        );
    }

    /// Enrols a recovery root + owner-grade Device key for `existing`.
    fn enrol_owner_key_for(&mut self, existing: &Device, tag: &str) -> Device {
        let person = existing.id;
        let mut kit_root_keys = Keystore::in_memory();
        let kit_root_h = kit_root_keys.generate();
        let kit_root = Device {
            id: person,
            keys: kit_root_keys,
            handle: kit_root_h,
        };
        let mut kit_anchor_keys = Keystore::in_memory();
        let kit_anchor_h = kit_anchor_keys.generate();
        let kit_anchor = Device {
            id: person,
            keys: kit_anchor_keys,
            handle: kit_anchor_h,
        };
        let mut dev_keys = Keystore::in_memory();
        let dev_h = dev_keys.generate();
        let dev = Device {
            id: person,
            keys: dev_keys,
            handle: dev_h,
        };
        let t = self.next_time();
        let root_draft = set_recovery_root_keys(
            &self.gate.folded.people,
            person,
            kit_root.pub_key(),
            Some(kit_anchor.pub_key()),
            Some(kit_root.possession(&self.gate, person, KeyClass::RecoveryRoot)),
        )
        .expect("recovery root draft");
        let view = self.gate.store.snapshot();
        let mut parents = log::heads(&view);
        parents.sort();
        let seq_existing = log::signer_seq(&view, &existing.pub_key()).map_or(1, |s| s.last + 1);
        let root_act = SignedAct::sign(
            ActBody {
                vault: self.gate.folded.vault.vault(),
                kind: root_draft.kind,
                payload: root_draft.payload,
                signer: existing.pub_key(),
                seq: seq_existing,
                parents,
                at: t.authority,
                actor: None,
            },
            &existing.keys,
            &existing.handle,
        )
        .expect("sign recovery root");
        let enrol_draft = enrol_key(
            &self.gate.folded.people,
            person,
            dev.pub_key(),
            KeyClass::Device,
            Some(dev.possession(&self.gate, person, KeyClass::Device)),
        )
        .expect("enrol draft");
        let mut enrol_body = ActBody {
            vault: self.gate.folded.vault.vault(),
            kind: enrol_draft.kind,
            payload: enrol_draft.payload,
            signer: kit_root.pub_key(),
            seq: 1,
            parents: vec![root_act.id()],
            at: t.authority,
            actor: None,
        };
        let second_sig = kit_anchor
            .keys
            .sign(
                &kit_anchor.handle,
                PURPOSE_KIT_SECOND,
                &kit_message(&enrol_body, &enrol_body.payload),
            )
            .expect("kit second signs");
        kit_add_second(&mut enrol_body, &second_sig);
        let enrol_act = SignedAct::sign(enrol_body, &kit_root.keys, &kit_root.handle)
            .expect("kit root signs enrol");
        let enrol_call = self.next_call(tag);
        commit_at(
            &mut self.gate,
            CommitPlan {
                header: ActHeader {
                    call: enrol_call,
                    verb: Name::new("people.enrol_key"),
                    actor: Holder::person(person),
                    for_whom: Holder::person(person),
                    origin: Origin::Host,
                    place: vault_place(),
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: Batch::new(),
                arrived: Vec::new(),
                acts: vec![root_act, enrol_act],
                clear: Vec::new(),
                keep_answer: None,
            },
            t,
        )
        .expect("enrol owner key commits");
        dev
    }

    /// Enrols a second owner-grade Device key for the current Gate signing owner.
    fn enrol_second_owner_key(&mut self, tag: &str) -> Device {
        let person = self.owner;
        let owner_handle = self.gate.signing_key.expect("gate signing key");
        let owner_pub = self
            .gate
            .keystore
            .public(&owner_handle)
            .expect("owner public key");

        let mut kit_root_keys = Keystore::in_memory();
        let kit_root_h = kit_root_keys.generate();
        let kit_root = Device {
            id: person,
            keys: kit_root_keys,
            handle: kit_root_h,
        };
        let mut kit_anchor_keys = Keystore::in_memory();
        let kit_anchor_h = kit_anchor_keys.generate();
        let kit_anchor = Device {
            id: person,
            keys: kit_anchor_keys,
            handle: kit_anchor_h,
        };
        let mut second_keys = Keystore::in_memory();
        let second_h = second_keys.generate();
        let second = Device {
            id: person,
            keys: second_keys,
            handle: second_h,
        };

        let t = self.next_time();
        let root_draft = set_recovery_root_keys(
            &self.gate.folded.people,
            person,
            kit_root.pub_key(),
            Some(kit_anchor.pub_key()),
            Some(kit_root.possession(&self.gate, person, KeyClass::RecoveryRoot)),
        )
        .expect("recovery root draft");
        let view = self.gate.store.snapshot();
        let mut parents = log::heads(&view);
        parents.sort();
        let seq_existing = log::signer_seq(&view, &owner_pub).map_or(1, |s| s.last + 1);
        let root_act = SignedAct::sign(
            ActBody {
                vault: self.gate.folded.vault.vault(),
                kind: root_draft.kind,
                payload: root_draft.payload,
                signer: owner_pub,
                seq: seq_existing,
                parents,
                at: t.authority,
                actor: None,
            },
            &self.gate.keystore,
            &owner_handle,
        )
        .expect("sign recovery root");

        let enrol_draft = enrol_key(
            &self.gate.folded.people,
            person,
            second.pub_key(),
            KeyClass::Device,
            Some(second.possession(&self.gate, person, KeyClass::Device)),
        )
        .expect("enrol draft");
        let mut enrol_body = ActBody {
            vault: self.gate.folded.vault.vault(),
            kind: enrol_draft.kind,
            payload: enrol_draft.payload,
            signer: kit_root.pub_key(),
            seq: 1,
            parents: vec![root_act.id()],
            at: t.authority,
            actor: None,
        };
        let second_sig = kit_anchor
            .keys
            .sign(
                &kit_anchor.handle,
                PURPOSE_KIT_SECOND,
                &kit_message(&enrol_body, &enrol_body.payload),
            )
            .expect("kit second signs");
        kit_add_second(&mut enrol_body, &second_sig);
        let enrol_act = SignedAct::sign(enrol_body, &kit_root.keys, &kit_root.handle)
            .expect("kit root signs enrol");

        let enrol_call = self.next_call(tag);
        commit_at(
            &mut self.gate,
            CommitPlan {
                header: ActHeader {
                    call: enrol_call,
                    verb: Name::new("people.enrol_key"),
                    actor: Holder::person(person),
                    for_whom: Holder::person(person),
                    origin: Origin::Host,
                    place: vault_place(),
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: Batch::new(),
                arrived: Vec::new(),
                acts: vec![root_act, enrol_act],
                clear: Vec::new(),
                keep_answer: None,
            },
            t,
        )
        .expect("enrol second owner key commits");
        second
    }

    fn standing_grant_count(&self) -> usize {
        self.gate
            .folded
            .grant
            .standing_of(&Holder::person(self.owner))
            .len()
    }

    fn all_held(&self) -> Vec<HeldAct> {
        self.gate
            .store
            .snapshot()
            .scan(&TABLE_HELD, b"")
            .into_iter()
            .filter_map(|(_, row)| row.read::<HeldAct>())
            .collect()
    }

    fn receipts_for(&self, verb: &Name) -> Vec<Receipt> {
        self.gate
            .store
            .snapshot()
            .scan(&TABLE_RECEIPT, b"")
            .into_iter()
            .filter_map(|(_, row)| row.read_in_form::<Receipt>().ok())
            .filter(|r| r.verb == *verb)
            .collect()
    }

    fn open_asks_as_owner(&mut self) -> Vec<OpenAskSeen> {
        let out = self.owner_done(OPEN_ASKS, &Nothing {}, vault_place());
        postcard::from_bytes(&out).expect("OpenAskSeen list decodes")
    }

    fn own_ask_state_as_owner(&mut self, ask: AskId) -> OwnAskSeen {
        let out = self.owner_done(OWN_ASK_STATE, &ask, vault_place());
        postcard::from_bytes(&out).expect("OwnAskSeen decodes")
    }

    fn entry_present(&self, tag: &str) -> bool {
        self.gate.store.snapshot().get(&entry_key(tag)).is_some()
    }
}

fn find_choice(choices: &[OfferedAnswer], choice: OpeningChoice) -> &OfferedAnswer {
    choices
        .iter()
        .find(|c| c.choice == choice && c.proof == ProofKind::HolderKey)
        .unwrap_or_else(|| panic!("expected offered choice {choice:?} in {choices:?}"))
}

fn assert_program_ask_invariants(
    env: &mut Env,
    outer: CallId,
    expected_verb: &Name,
) -> (HeldAct, AskRow, OpenAskSeen) {
    let held_list = env.all_held();
    assert_eq!(
        held_list.len(),
        1,
        "expected exactly 1 pending hold: {held_list:?}"
    );
    let held = held_list[0].clone();
    assert_eq!(held.verb, *expected_verb);

    // Frozen actor MUST NOT carry owner_grade.
    let thawed_actor = held.actor.thaw();
    assert!(!thawed_actor.carries_owner_grade());
    match thawed_actor {
        ProvedActor::Carried {
            outer: actor_outer,
            owner_grade,
            ..
        } => {
            assert_eq!(actor_outer, outer);
            assert!(!owner_grade);
        }
        other => panic!("expected ProvedActor::Carried in frozen actor, got {other:?}"),
    }

    let (ask, _) = read_ask(&env.gate.store.snapshot(), held.ask).expect("ask exists");
    assert!(ask.act.reaches.contains(&TAG_OPENING));
    assert!(ask.act.reaches.contains(&TAG_PROGRAM));
    assert_eq!(ask.to, AskTo::OwnProof(env.owner));
    assert_eq!(ask.proof.answer, Some([ProofKind::HolderKey].into()));
    assert_eq!(normalize_reach(ask.act.reach), Reach::Vault);

    let open_asks = env.open_asks_as_owner();
    let seen = open_asks
        .into_iter()
        .find(|s| s.ask == held.ask)
        .expect("sole live Owner must see OwnProof opening ask in checkin.open_asks");
    let preview = seen
        .opening
        .as_ref()
        .expect("OpeningPreview must be populated");
    assert_eq!(preview.source, OpeningSource::Program { outer });
    assert_eq!(
        preview.target.as_ref().map(|t| &t.verb),
        Some(expected_verb)
    );
    assert_eq!(
        preview.choices.len(),
        2,
        "only ApproveOnce and Deny offered"
    );
    assert!(
        preview
            .choices
            .iter()
            .all(|c| c.proof == ProofKind::HolderKey
                && matches!(c.choice, OpeningChoice::ApproveOnce | OpeningChoice::Deny))
    );
    let manual_binding = OpeningBinding {
        vault: env.gate.folded.vault.vault(),
        machine: env.gate.machine,
        ask: ask.id,
        owner: env.owner,
        owner_kind: env.gate.folded.people.kind(&env.owner).expect("owner kind"),
        requester: ask.asker,
        fork: ask.fork,
        place: held.place,
        reach: normalize_reach(ask.act.reach),
        source: OpeningSource::Program { outer },
        proposal: held.call,
        request: OpeningRequest {
            key: owner_open_key(held.verb.as_str()).expect("owner_open key"),
            requester_reason: String::new(),
            target: Some(OpeningTarget {
                verb: held.verb.clone(),
                frame: held.input.clone(),
            }),
        },
        effect: Some(held.effect),
        named: Vec::new(),
    };
    for offered in &preview.choices {
        let expected_id = CallId::of(&[manual_binding
            .call_name(offered.choice, offered.proof)
            .as_bytes()]);
        assert_eq!(offered.call_id, expected_id);
    }
    (held, ask, seen)
}

fn check_part_1_two_writes_and_concurrent_duplicate() {
    let mut env = Env::open();
    let grants_before = env.standing_grant_count();

    // Verb listing is untouched.
    let verbs_out = env.owner_done(LIST_VERBS, &Nothing {}, vault_place());
    let listed: Vec<VerbListed> = postcard::from_bytes(&verbs_out).expect("VerbListed decodes");
    assert!(listed.iter().any(|v| v.name == OWNER_WRITE));
    assert!(listed.iter().any(|v| v.name == RUN));

    // Ordinary narrow operation inside caller program succeeds without any hold.
    let narrow_script = ProgScript {
        steps: vec![ProgStep::CallAsCaller {
            verb: OWNER_WRITE,
            input: frame(&"narrow".to_string()),
            concurrent_dup: None,
            terminal_on_held: false,
        }],
    };
    let narrow_out = env.owner_done(RUN, &narrow_script, vault_place());
    let narrow_res: ScriptOut = postcard::from_bytes(&narrow_out).expect("ScriptOut decodes");
    assert_eq!(
        narrow_res.results,
        vec![StepOutcome::Done(b"narrow-ok".to_vec())]
    );
    assert!(env.entry_present("narrow"));
    assert!(env.all_held().is_empty());

    // Two distinct writes in ONE program + in-run concurrent duplicate attempt.
    let two_writes = ProgScript {
        steps: vec![
            ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"first".to_string()),
                concurrent_dup: Some((OWNER_WRITE_TWO, frame(&"dup-in-run".to_string()))),
                terminal_on_held: false,
            },
            ProgStep::CallAsCaller {
                verb: OWNER_WRITE_TWO,
                input: frame(&"second".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            },
        ],
    };
    let outer_call = env.next_call("two-writes");
    let first_ans = env.owner_call(outer_call, RUN, frame(&two_writes), vault_place());
    assert!(
        matches!(first_ans, CallAnswer::Held { .. }),
        "first write must hold: {first_ans:?}"
    );
    assert_eq!(
        env.spy.take_dup_refusals(),
        vec![Name::new("checkin.opening_request_waits")],
        "concurrent second import in same run must be blocked"
    );
    assert!(!env.entry_present("first"));
    assert!(!env.entry_present("second"));

    let (held1, ask1, seen1) = assert_program_ask_invariants(&mut env, outer_call, &OWNER_WRITE);
    let preview1 = seen1.opening.as_ref().expect("preview1");
    let approve1 = find_choice(&preview1.choices, OpeningChoice::ApproveOnce).clone();

    // Concurrent duplicate from a second outer call while first is pending is also blocked.
    let dup_outer = ProgScript {
        steps: vec![ProgStep::CallAsCaller {
            verb: OWNER_WRITE,
            input: frame(&"concurrent-dup".to_string()),
            concurrent_dup: None,
            terminal_on_held: false,
        }],
    };
    let dup_ans = env.owner_call_args(RUN, &dup_outer, vault_place());
    assert!(
        matches!(dup_ans, CallAnswer::Refused { .. }),
        "concurrent duplicate outer call must be blocked: {dup_ans:?}"
    );
    assert_eq!(env.all_held().len(), 1, "still only one pending hold");

    // Reusing outer start CallId or proposal CallId as answer call id MUST fail with zero effect.
    for bad_call in [outer_call, held1.call] {
        let bad_ans = env.owner_call(
            bad_call,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask1.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask1.act.effect,
            }),
            held1.place,
        );
        assert!(
            matches!(bad_ans, CallAnswer::Refused { .. }),
            "reused call id {bad_call:?} must fail"
        );
    }
    assert!(!env.entry_present("first"));

    // Confirm first write with exact K answer.
    let ans1 = env.owner_call(
        approve1.call_id,
        ANSWER,
        frame(&AnswerArgs {
            ask: ask1.id,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: ask1.act.effect,
        }),
        held1.place,
    );
    assert!(matches!(ans1, CallAnswer::Done { .. }), "{ans1:?}");
    env.tick_clean();

    // First write executed ONCE, zero standing Grant created, second write now holds!
    assert!(env.entry_present("first"));
    assert_eq!(env.spy.write_count("first"), 1);
    assert!(!env.entry_present("second"));
    assert_eq!(env.standing_grant_count(), grants_before);

    let (held2, ask2, seen2) =
        assert_program_ask_invariants(&mut env, outer_call, &OWNER_WRITE_TWO);
    assert_ne!(
        ask2.id, ask1.id,
        "second distinct write must open a fresh ask"
    );
    let preview2 = seen2.opening.as_ref().expect("preview2");
    let approve2 = find_choice(&preview2.choices, OpeningChoice::ApproveOnce).clone();
    assert_ne!(approve2.call_id, approve1.call_id);

    // Confirm second write with its own fresh K answer.
    let ans2 = env.owner_call(
        approve2.call_id,
        ANSWER,
        frame(&AnswerArgs {
            ask: ask2.id,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: ask2.act.effect,
        }),
        held2.place,
    );
    assert!(matches!(ans2, CallAnswer::Done { .. }), "{ans2:?}");
    env.tick_clean();

    assert!(env.entry_present("second"));
    assert_eq!(
        env.spy.write_count("first"),
        1,
        "first write never re-executed"
    );
    assert_eq!(
        env.spy.write_count("second"),
        1,
        "second write executed once"
    );
    assert!(env.all_held().is_empty());
    assert_eq!(env.standing_grant_count(), grants_before);

    // Crash-after-commit / keyed replay of outer call and inner resume_held MUST NOT re-execute.
    let replay_outer = env.owner_call(outer_call, RUN, frame(&two_writes), vault_place());
    assert!(
        matches!(replay_outer, CallAnswer::Done { .. }),
        "{replay_outer:?}"
    );
    let t = env.next_time();
    let replay_resume = resume_held(&mut env.gate, held1.id, t);
    assert!(matches!(replay_resume, CallAnswer::Refused { .. }));
    assert_eq!(env.spy.write_count("first"), 1);
    assert_eq!(env.spy.write_count("second"), 1);
}

fn check_part_2_negative_and_positive_proofs() {
    let mut env = Env::open();
    let grants_before = env.standing_grant_count();
    let second_key = env.enrol_second_owner_key("owner-k2");
    let bob = env.invite("Bob", PersonKind::Human);

    let script = ProgScript {
        steps: vec![ProgStep::CallAsCaller {
            verb: OWNER_WRITE,
            input: frame(&"proof-target".to_string()),
            concurrent_dup: None,
            terminal_on_held: false,
        }],
    };
    let outer_call = env.next_call("proof-run");
    let held_ans = env.owner_call(outer_call, RUN, frame(&script), vault_place());
    assert!(matches!(held_ans, CallAnswer::Held { .. }));

    let (held, ask, seen) = assert_program_ask_invariants(&mut env, outer_call, &OWNER_WRITE);
    let preview = seen.opening.as_ref().expect("preview");
    let approve = find_choice(&preview.choices, OpeningChoice::ApproveOnce).clone();

    // 1. Same Owner ConfirmByHand (H) alone fails on ApproveOnce and Deny.
    for reply in [Reply::ApproveOnce, Reply::Deny] {
        let bad_h = env.owner_call(
            approve.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply,
                proof: ProofKind::ConfirmByHand,
                effect: ask.act.effect,
            }),
            held.place,
        );
        assert!(
            matches!(bad_h, CallAnswer::Refused { .. }),
            "H alone must fail on {reply:?}"
        );
    }

    // 2. Same Owner signing with a DIFFERENT active owner-grade key fails.
    let bad_k2 = env.device_call(
        &second_key,
        approve.call_id,
        ANSWER,
        frame(&AnswerArgs {
            ask: ask.id,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: ask.act.effect,
        }),
        held.place,
    );
    assert!(
        matches!(bad_k2, CallAnswer::Refused { .. }),
        "wrong key of same owner must fail"
    );

    // 3. Another person fails.
    let bad_bob = env.device_call(
        &bob,
        approve.call_id,
        ANSWER,
        frame(&AnswerArgs {
            ask: ask.id,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: ask.act.effect,
        }),
        held.place,
    );
    assert!(
        matches!(bad_bob, CallAnswer::Refused { .. }),
        "different person must fail"
    );

    // 4. Wrong target / wrong effect / ApproveAlways / StopAsking fail with zero effect.
    let wrong_effect = env.owner_call(
        approve.call_id,
        ANSWER,
        frame(&AnswerArgs {
            ask: ask.id,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: Id::of(TEST_PURPOSE, &[b"wrong-target"]),
        }),
        held.place,
    );
    assert!(matches!(wrong_effect, CallAnswer::Refused { .. }));

    let bad_answer_call = env.next_call("wrong-answer-call");
    let wrong_call = env.owner_call(
        bad_answer_call,
        ANSWER,
        frame(&AnswerArgs {
            ask: ask.id,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: ask.act.effect,
        }),
        held.place,
    );
    assert!(matches!(wrong_call, CallAnswer::Refused { .. }));

    for forbidden in [Reply::ApproveAlways, Reply::StopAsking] {
        let ans = env.owner_call(
            approve.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply: forbidden,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            }),
            held.place,
        );
        assert!(
            matches!(ans, CallAnswer::Refused { .. }),
            "{forbidden:?} must be refused"
        );
    }

    assert!(!env.entry_present("proof-target"));
    assert_eq!(env.spy.write_count("proof-target"), 0);
    assert_eq!(env.all_held().len(), 1);

    // 5. Direct matching K confirm executes once with zero standing Grant created.
    let ok = env.owner_call(
        approve.call_id,
        ANSWER,
        frame(&AnswerArgs {
            ask: ask.id,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: ask.act.effect,
        }),
        held.place,
    );
    assert!(matches!(ok, CallAnswer::Done { .. }), "{ok:?}");
    env.tick_clean();

    assert!(env.entry_present("proof-target"));
    assert_eq!(env.spy.write_count("proof-target"), 1);
    assert_eq!(env.standing_grant_count(), grants_before);
}

fn check_part_3_non_program_and_standing_barriers() {
    // 3A. 1-holder pack chain (InnerCaller::Chain), forward, and non-Owner agent request.
    {
        let mut env = Env::open();
        env.give(pack_holder(&PACK), &[OWNER_WRITE, CHAIN_PROXY]);

        // Call via core.call_verb inside prog.chain_proxy (InnerCaller::Chain) -> opening_required.
        let via_chain = ProgScript {
            steps: vec![ProgStep::CallVerb {
                verb: OWNER_WRITE,
                input: frame(&"via-chain".to_string()),
            }],
        };
        let chain_ans = env.owner_call_args(CHAIN_PROXY, &via_chain, vault_place());
        assert_eq!(env.spy.take_inner_refusal(), Some(OPENING_REQUIRED));
        match chain_ans {
            CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, OWNER_ONLY),
            other => panic!(
                "expected stripped outer grant.owner_only for call_verb chain, got {other:?}"
            ),
        }
        assert!(env.all_held().is_empty());

        // Identical 1-holder nested chain directly through Gate call::run (NOT InnerCaller::Program).
        let t = env.next_time();
        let one_holder_outer = env.next_call("one-holder-outer");
        let one_holder_req = CallReq {
            call: env.next_call("one-holder-inner"),
            verb: OWNER_WRITE,
            input: frame(&"one-holder-chain".to_string()),
            presented: Presented::OneMachine,
            for_whom: None,
            place: vault_place(),
        };
        let one_holder_ans = call_run(
            &mut env.gate,
            one_holder_req,
            Origin::Nested {
                outer: one_holder_outer,
                chain: vec![Holder::person(env.owner)],
                fills: None,
                in_fill: 0,
                audience: Vec::new(),
                bound: Vec::new(),
                read: Vec::new(),
                carried: None,
            },
            t,
        );
        match one_holder_ans {
            CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, OPENING_REQUIRED),
            other => panic!("expected gate.opening_required for 1-holder chain, got {other:?}"),
        }
        assert!(env.all_held().is_empty());

        // Real CarrySession forward for the sole Owner -> fails, NEVER self-confirms.
        let t_setup = env.next_time();
        let carry_work = WorkId(Id::of(TEST_PURPOSE, &[b"carry-work"]));
        let carry_opened = CallId::of(&[b"carry-opened"]);
        let here = Here {
            machine: MachineId(env.gate.machine),
            copy: env.gate.copy,
            now: t_setup.recording,
        };
        let (_, carry_batch) = enqueue(
            &env.gate.store.snapshot(),
            &here,
            NewWork {
                work: carry_work,
                kind: WorkKind::new(Name::new("test.forward_write")),
                place: vault_place(),
                paid: false,
                named: [here.machine].into_iter().collect(),
                root: None,
                started_under: StartedUnder {
                    act: carry_opened.0,
                    grant: None,
                },
                parent: None,
            },
            60_000,
        )
        .expect("enqueue carry work");
        let pin = env.gate.tables.pins.first().expect("pack pin").clone();
        let session = CarrySession {
            id: session_id(carry_work, carry_opened),
            caller: Holder::person(env.owner),
            sign_in_alone: false,
            bridge: pin.name.clone(),
            pin: pin.clone(),
            work: carry_work.0,
            opened_by: carry_opened.0,
            place: vault_place(),
            targets: vec![VerbPattern::Exact(OWNER_WRITE)],
            reads_only: false,
            opened: t_setup.authority,
            seat: None,
        };
        let draft = Draft::in_form(
            session_key(carry_work),
            KIND_CARRY_SESSION,
            vault_place(),
            &session,
        )
        .expect("carry session draft");
        let seed_call = env.next_call("seed-carry");
        commit_at(
            &mut env.gate,
            CommitPlan {
                header: ActHeader {
                    call: seed_call,
                    verb: Name::new("test.seed_carry"),
                    actor: Holder::person(env.owner),
                    for_whom: Holder::person(env.owner),
                    origin: Origin::Host,
                    place: vault_place(),
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: carry_batch.put(draft),
                arrived: Vec::new(),
                acts: Vec::new(),
                clear: Vec::new(),
                keep_answer: None,
            },
            t_setup,
        )
        .expect("seed carry session");

        let t_fwd = env.next_time();
        let fwd_step = env.next_call("fwd-step");
        let fwd_call = env.next_call("fwd-write");
        let bridge = pin.name.clone();
        let fwd_ans = call_run(
            &mut env.gate,
            CallReq {
                call: fwd_call,
                verb: OWNER_WRITE,
                input: frame(&"via-forward".to_string()),
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault_place(),
            },
            Origin::Nested {
                outer: fwd_step,
                chain: vec![Holder::person(env.owner)],
                fills: None,
                in_fill: 0,
                audience: Vec::new(),
                bound: Vec::new(),
                read: Vec::new(),
                carried: Some(CarriedBy {
                    session: session.id,
                    bridge,
                    pin,
                    step: fwd_step,
                    work: carry_work.0,
                }),
            },
            t_fwd,
        );
        match fwd_ans {
            CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, OPENING_REQUIRED),
            other => panic!("expected gate.opening_required on forward, got {other:?}"),
        }
        assert!(env.all_held().is_empty());

        // Non-Owner Agent calling prog.run (with ordinary powers) -> gate.opening_required, never OwnProof.
        let agent = env.invite("Bot", PersonKind::Agent);
        env.name_agent(agent.id);
        env.set_never_ask_reversible(agent.id);
        let agent_grant = env.give(Holder::person(agent.id), &[RUN, OWNER_WRITE]);
        let agent_script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"by-agent".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let agent_call = env.next_call("agent-prog");
        let agent_ans =
            env.device_call(&agent, agent_call, RUN, frame(&agent_script), vault_place());
        assert_eq!(env.spy.take_inner_refusal(), Some(OPENING_REQUIRED));
        match agent_ans {
            CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, OWNER_ONLY),
            other => panic!("agent program must not self-confirm, got {other:?}"),
        }
        assert!(env.all_held().is_empty());

        // Revoking ordinary authority via grant.take_back fails with MISSING_POWER on rerun.
        env.take_back(agent_grant);
        let revoked_call = env.next_call("agent-revoked");
        let revoked_ans = env.device_call(
            &agent,
            revoked_call,
            RUN,
            frame(&agent_script),
            vault_place(),
        );
        match revoked_ans {
            CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, MISSING_POWER),
            other => panic!("expected grant.missing_power after take_back, got {other:?}"),
        }
    }

    // 3B. Second Owner added (2 live Owners): blocks fresh self-confirm on both regular and direct-only writes!
    {
        let mut env = Env::open();
        let bob = env.invite("CoOwner", PersonKind::Human);
        let _bob_owner = env.make_owner(bob.id);
        // Case 1: Fresh program call under 2 live Owners NEVER self-confirms.
        let fresh_2owner = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"fresh-two-owners".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let ans_2 = env.owner_call_args(RUN, &fresh_2owner, vault_place());
        assert_eq!(env.spy.take_inner_refusal(), Some(OPENING_REQUIRED));
        match ans_2 {
            CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, OWNER_ONLY),
            other => {
                panic!("2-Owner vault must refuse with stripped grant.owner_only, got {other:?}")
            }
        }
        assert!(!env.entry_present("fresh-two-owners"));

        // Case 2: Direct-only target under 2 live Owners keeps carry.direct_only!
        let direct_2owner = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: SET_NAME,
                input: frame(&NameArgs {
                    machine: MachineId(env.gate.machine),
                    name: "DeniedByTwoOwners".into(),
                }),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let ans_d2 = env.owner_call_args(RUN, &direct_2owner, vault_place());
        match ans_d2 {
            CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, DIRECT_ONLY),
            other => panic!("2-Owner vault must keep carry.direct_only, got {other:?}"),
        }
    }

    // 3C. Pending hold interrupted by 2nd Owner added BEFORE answer -> answer & open_asks blocked!
    {
        let mut env = Env::open();
        let bob = env.invite("SecondOwner", PersonKind::Human);
        let script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"blocked-before-answer".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let outer = env.next_call("before-2nd-answer");
        let ans = env.owner_call(outer, RUN, frame(&script), vault_place());
        assert!(matches!(ans, CallAnswer::Held { .. }));
        let (held, ask, seen) = assert_program_ask_invariants(&mut env, outer, &OWNER_WRITE);
        let approve = find_choice(
            &seen.opening.as_ref().expect("preview").choices,
            OpeningChoice::ApproveOnce,
        )
        .clone();

        // Promote Bob to 2nd Owner.
        env.make_owner(bob.id);
        assert!(
            env.open_asks_as_owner().iter().all(|s| s.ask != ask.id),
            "2nd Owner added must stop surfacing OwnProof program ask"
        );
        let ans_after = env.owner_call(
            approve.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            }),
            held.place,
        );
        assert!(
            matches!(ans_after, CallAnswer::Refused { .. }),
            "answer after 2nd Owner added must fail"
        );
        assert!(!env.entry_present("blocked-before-answer"));
    }

    // 3D. Key removed (people.remove_key) while hold is pending -> answer & resume fail!
    {
        let mut env = Env::open();
        let dev_k2 = env.enrol_second_owner_key("rotatable-owner-key");

        let script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"key-removed".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let outer = env.next_call("key-rot-outer");
        let ans = env.device_call(&dev_k2, outer, RUN, frame(&script), vault_place());
        assert!(matches!(ans, CallAnswer::Held { .. }), "{ans:?}");
        let (held, ask, seen) = assert_program_ask_invariants(&mut env, outer, &OWNER_WRITE);
        let approve = find_choice(
            &seen.opening.as_ref().expect("preview").choices,
            OpeningChoice::ApproveOnce,
        )
        .clone();

        // Remove dev_k2 via people.remove_key signed by the Owner's primary key.
        env.owner_confirmed(
            REMOVE_KEY,
            &RemoveKeyArgs {
                person: env.owner,
                key: dev_k2.pub_key(),
            },
            vault_place(),
        );

        // Confirming with primary key fails (wrong key) AND dev_k2 fails (removed)!
        let ans_primary = env.owner_call(
            approve.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            }),
            held.place,
        );
        assert!(matches!(ans_primary, CallAnswer::Refused { .. }));
        let ans_removed = env.device_call(
            &dev_k2,
            approve.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            }),
            held.place,
        );
        assert!(matches!(ans_removed, CallAnswer::Refused { .. }));
        assert!(!env.entry_present("key-removed"));
    }
}

fn check_part_4_terminal_and_direct_only_controls() {
    // 4A. Deny leaves target absent, own_ask_state reports gate.ask_denied, zero standing Grant.
    {
        let mut env = Env::open();
        let grants_before = env.standing_grant_count();
        let script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"denied-target".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let outer = env.next_call("deny-outer");
        let ans = env.owner_call(outer, RUN, frame(&script), vault_place());
        assert!(matches!(ans, CallAnswer::Held { .. }));
        let (held, ask, seen) = assert_program_ask_invariants(&mut env, outer, &OWNER_WRITE);
        let deny = find_choice(
            &seen.opening.as_ref().expect("preview").choices,
            OpeningChoice::Deny,
        )
        .clone();

        let denied = env.owner_call(
            deny.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            }),
            held.place,
        );
        assert!(matches!(denied, CallAnswer::Done { .. }), "{denied:?}");

        let state = env.own_ask_state_as_owner(ask.id);
        assert!(
            matches!(state, OwnAskSeen::Ended { ref word, .. } if *word == ASK_DENIED),
            "expected Ended(gate.ask_denied), got {state:?}"
        );

        let refused = env.tick_drain();
        assert!(
            refused.iter().any(|r| r.word == ASK_DENIED),
            "expected gate.ask_denied on outer wakeup after Deny: {refused:?}"
        );
        assert!(!env.entry_present("denied-target"));
        assert_eq!(env.spy.write_count("denied-target"), 0);
        assert!(env.all_held().is_empty());
        assert_eq!(env.standing_grant_count(), grants_before);

        // Replaying the denied outer CallId stays refused and never executes.
        let replay = env.owner_call(outer, RUN, frame(&script), vault_place());
        match replay {
            CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, ASK_DENIED),
            other => panic!("expected replay refusal gate.ask_denied, got {other:?}"),
        }
        assert!(!env.entry_present("denied-target"));
    }

    // 4B. Code-mode-style terminal guest (ends Done on Held without waiting): settles inner act
    // without restarting the outer program!
    {
        let mut env = Env::open();
        let script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"terminal-guest".to_string()),
                concurrent_dup: None,
                terminal_on_held: true,
            }],
        };
        let outer = env.next_call("terminal-outer");
        let out_bytes = match env.owner_call(outer, RUN, frame(&script), vault_place()) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("terminal guest expected Done, got {other:?}"),
        };
        let parsed: ScriptOut = postcard::from_bytes(&out_bytes).expect("ScriptOut decodes");
        assert!(matches!(
            parsed.results.as_slice(),
            [StepOutcome::HeldTerminal(_)]
        ));
        let runs_before = env.spy.outer_runs.load(Ordering::SeqCst);
        assert_eq!(runs_before, 1);

        let (held, ask, seen) = assert_program_ask_invariants(&mut env, outer, &OWNER_WRITE);
        let approve = find_choice(
            &seen.opening.as_ref().expect("preview").choices,
            OpeningChoice::ApproveOnce,
        )
        .clone();
        let ok = env.owner_call(
            approve.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            }),
            held.place,
        );
        assert!(matches!(ok, CallAnswer::Done { .. }));
        env.tick_clean();

        assert!(env.entry_present("terminal-guest"));
        assert_eq!(env.spy.write_count("terminal-guest"), 1);
        assert_eq!(
            env.spy.outer_runs.load(Ordering::SeqCst),
            runs_before,
            "terminal outer program must NOT be restarted"
        );
    }

    // 4C. Direct-only targets with Owner-open barrier (`machine.set_name` and `prog.direct_owner_write`)
    // AND unrelated direct-only / non-holder / private pack controls!
    {
        let mut env = Env::open();
        let grants_before = env.standing_grant_count();

        // Unrelated direct-only, non-holder, and private pack entries keep exact carry.direct_only!
        let machine_id = MachineId(env.gate.machine);
        let forbidden_targets: Vec<(Name, Vec<u8>)> = vec![
            (
                NAME_AGENT,
                frame(&AgentNamed {
                    agent: env.owner,
                    machine: machine_id,
                    moved_from: None,
                }),
            ),
            (Name::new("grant.give"), frame(&())),
            (DIRECT_LISTED_NO_OPEN, frame(&"no-open".to_string())),
            (PRIVATE_WITH_OPEN, frame(&"private".to_string())),
            (CORE_ONLY_WITH_OPEN, frame(&"core-only".to_string())),
        ];
        for (target, input) in forbidden_targets {
            let script = ProgScript {
                steps: vec![ProgStep::CallAsCaller {
                    verb: target.clone(),
                    input,
                    concurrent_dup: None,
                    terminal_on_held: false,
                }],
            };
            let ans = env.owner_call_args(RUN, &script, vault_place());
            match ans {
                CallAnswer::Refused { refusal, .. } => {
                    assert_eq!(
                        refusal.word, DIRECT_ONLY,
                        "expected DIRECT_ONLY for {target}"
                    );
                }
                other => panic!("expected DIRECT_ONLY for {target}, got {other:?}"),
            }
            assert!(
                env.receipts_for(&target).is_empty(),
                "no receipt for {target}"
            );
            assert!(env.all_held().is_empty(), "no hold for {target}");
        }

        // Core direct-only write WITH Owner-open barrier: `machine.set_name`.
        let set_name_script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: SET_NAME,
                input: frame(&NameArgs {
                    machine: machine_id,
                    name: "Workbench".into(),
                }),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let outer_sn = env.next_call("set-name-outer");
        let ans_sn = env.owner_call(outer_sn, RUN, frame(&set_name_script), vault_place());
        assert!(matches!(ans_sn, CallAnswer::Held { .. }), "{ans_sn:?}");

        let (held_sn, ask_sn, seen_sn) =
            assert_program_ask_invariants(&mut env, outer_sn, &SET_NAME);
        assert!(matches!(held_sn.origin.thaw(), Origin::Host));
        let approve_sn = find_choice(
            &seen_sn.opening.as_ref().expect("preview").choices,
            OpeningChoice::ApproveOnce,
        )
        .clone();
        let confirmed_sn = env.owner_call(
            approve_sn.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask_sn.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask_sn.act.effect,
            }),
            held_sn.place,
        );
        assert!(
            matches!(confirmed_sn, CallAnswer::Done { .. }),
            "{confirmed_sn:?}"
        );
        env.tick_clean();

        // Machine display name updated via Owner's own authority & signature, zero standing Grant.
        assert_eq!(
            env.gate.folded.machine.display_name(&machine_id),
            Some("Workbench")
        );
        assert_eq!(env.standing_grant_count(), grants_before);

        // Outer call replay returns DoneNotAtHand (no private direct output bytes) and never re-executes.
        let out_sn = match env.owner_call(outer_sn, RUN, frame(&set_name_script), vault_place()) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on set_name outer replay, got {other:?}"),
        };
        let parsed_sn: ScriptOut = postcard::from_bytes(&out_sn).expect("ScriptOut decodes");
        let no_private_bytes = match parsed_sn.results.as_slice() {
            [StepOutcome::DoneNotAtHand] => true,
            [StepOutcome::Done(v)] => v.is_empty(),
            _ => false,
        };
        assert!(
            no_private_bytes,
            "direct-only result must deliver no private output bytes: {:?}",
            parsed_sn.results
        );

        // Pack direct-only write WITH non-empty private output: commits once, guest receives ZERO private bytes!
        let direct_pack_script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: DIRECT_OWNER_WRITE,
                input: frame(&"direct-secret".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let outer_dp = env.next_call("direct-pack-outer");
        let ans_dp = env.owner_call(outer_dp, RUN, frame(&direct_pack_script), vault_place());
        assert!(matches!(ans_dp, CallAnswer::Held { .. }), "{ans_dp:?}");
        let (held_dp, ask_dp, seen_dp) =
            assert_program_ask_invariants(&mut env, outer_dp, &DIRECT_OWNER_WRITE);
        let approve_dp = find_choice(
            &seen_dp.opening.as_ref().expect("preview").choices,
            OpeningChoice::ApproveOnce,
        )
        .clone();
        let confirmed_dp = env.owner_call(
            approve_dp.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask_dp.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask_dp.act.effect,
            }),
            held_dp.place,
        );
        assert!(matches!(confirmed_dp, CallAnswer::Done { .. }));
        env.tick_clean();

        assert!(env.entry_present("direct-secret"));
        assert_eq!(env.spy.write_count("direct-secret"), 1);
        let out_dp = match env.owner_call(outer_dp, RUN, frame(&direct_pack_script), vault_place())
        {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on direct-pack outer replay, got {other:?}"),
        };
        let parsed_dp: ScriptOut = postcard::from_bytes(&out_dp).expect("ScriptOut decodes");
        assert_eq!(
            parsed_dp.results,
            vec![StepOutcome::DoneNotAtHand],
            "direct-only pack target must never deliver private direct output bytes to caller program"
        );
        assert_eq!(env.standing_grant_count(), grants_before);
    }

    // 4D. AI sole live Owner confirming its own program with its own key K.
    {
        let mut env = Env::open();
        let ai_joined = env.invite("SoloAI", PersonKind::Agent);
        env.name_agent(ai_joined.id);
        env.set_never_ask_reversible(ai_joined.id);
        let human_owner_grant = env
            .gate
            .folded
            .grant
            .standing_of(&Holder::person(env.owner))
            .into_iter()
            .find(|g| is_owner_grant(g))
            .expect("human owner grant")
            .id;
        env.make_owner(ai_joined.id);
        let ai = env.enrol_owner_key_for(&ai_joined, "ai-owner-key");
        env.take_back(human_owner_grant);

        let script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"ai-sole-owner".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let outer = env.next_call("ai-outer");
        let ans = env.device_call(&ai, outer, RUN, frame(&script), vault_place());
        assert!(
            matches!(ans, CallAnswer::Held { .. }),
            "AI sole owner must hold: {ans:?}"
        );

        let held_list = env.all_held();
        assert_eq!(held_list.len(), 1);
        let held = held_list[0].clone();
        let (ask, _) = read_ask(&env.gate.store.snapshot(), held.ask).expect("ai ask");
        assert_eq!(ask.to, AskTo::OwnProof(ai.id));

        let open_call = env.next_call("ai-open-asks");
        let open_out =
            match env.device_call(&ai, open_call, OPEN_ASKS, frame(&Nothing {}), vault_place()) {
                CallAnswer::Done { output, .. } => output,
                other => panic!("expected AI open_asks Done, got {other:?}"),
            };
        let seen_list: Vec<OpenAskSeen> =
            postcard::from_bytes(&open_out).expect("AI OpenAskSeen decodes");
        let seen = seen_list
            .into_iter()
            .find(|s| s.ask == ask.id)
            .expect("AI sole owner sees its own program ask");
        let approve = find_choice(
            &seen.opening.as_ref().expect("ai preview").choices,
            OpeningChoice::ApproveOnce,
        )
        .clone();

        let confirmed = env.device_call(
            &ai,
            approve.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            }),
            held.place,
        );
        assert!(
            matches!(confirmed, CallAnswer::Done { .. }),
            "{confirmed:?}"
        );
        env.tick_clean();

        assert!(env.entry_present("ai-sole-owner"));
        assert_eq!(env.spy.write_count("ai-sole-owner"), 1);
    }

    // 4E. Pending hold APPROVED before 2nd Owner added, then 2nd Owner added BEFORE resume tick!
    {
        let mut env = Env::open();
        let bob = env.invite("LateCoOwner", PersonKind::Human);
        let script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"approved-then-two-owners".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let outer = env.next_call("late-co-outer");
        let ans = env.owner_call(outer, RUN, frame(&script), vault_place());
        assert!(matches!(ans, CallAnswer::Held { .. }));
        let (held, ask, seen) = assert_program_ask_invariants(&mut env, outer, &OWNER_WRITE);
        let approve = find_choice(
            &seen.opening.as_ref().expect("preview").choices,
            OpeningChoice::ApproveOnce,
        )
        .clone();

        // Approve while still sole Owner, do NOT tick yet.
        let ok = env.owner_call(
            approve.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            }),
            held.place,
        );
        assert!(matches!(ok, CallAnswer::Done { .. }));

        // Promote Bob directly in a commit BEFORE the pending approval resumes!
        let make_ans = env.owner_call_args(
            Name::new("grant.make_owner"),
            &Holder::person(bob.id),
            vault_place(),
        );
        match make_ans {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held: m_held, .. } => {
                let (m_act, _) = read_held(&env.gate.store.snapshot(), &m_held).expect("m held");
                env.owner_done(
                    ANSWER,
                    &AnswerArgs {
                        ask: m_act.ask,
                        reply: Reply::ApproveOnce,
                        proof: ProofKind::HolderKey,
                        effect: m_act.effect,
                    },
                    m_act.place,
                );
                let t = env.next_time();
                let res = resume_held(&mut env.gate, m_held, t);
                assert!(matches!(res, CallAnswer::Done { .. }), "{res:?}");
            }
            other => panic!("unexpected make_owner result: {other:?}"),
        }

        // Now tick/resume the earlier program hold -> MUST be refused, target stays absent!
        let refused = env.tick_drain();
        assert!(
            refused
                .iter()
                .any(|r| r.word == Name::new("checkin.owner_only")),
            "expected checkin.owner_only refusal on resume with 2 live Owners: {refused:?}"
        );
        assert!(!env.entry_present("approved-then-two-owners"));
        assert_eq!(env.spy.write_count("approved-then-two-owners"), 0);
    }
}

fn check_part_5_world_place_setting_open_and_post_approve_key_removal() {
    // 5A. Non-vault world place (`Reach::At(home)`) works end-to-end and setting.set K=true
    // opens regular program writes without holding while never bypassing direct_only_in_program.
    {
        let mut env = Env::open();
        let home = Place::whole_world(Id::of(TEST_PURPOSE, &[b"home-world"]));

        let script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"world-scoped".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let outer = env.next_call("world-outer");
        let ans = env.owner_call(outer, RUN, frame(&script), home);
        assert!(matches!(ans, CallAnswer::Held { .. }), "{ans:?}");

        let held_list = env.all_held();
        assert_eq!(held_list.len(), 1);
        let held = held_list[0].clone();
        assert_eq!(held.place, home);
        let (ask, _) = read_ask(&env.gate.store.snapshot(), held.ask).expect("world ask");
        assert_eq!(normalize_reach(ask.act.reach), Reach::At(home));

        let open_out = env.owner_done(OPEN_ASKS, &Nothing {}, home);
        let open_asks: Vec<OpenAskSeen> =
            postcard::from_bytes(&open_out).expect("OpenAskSeen decodes");
        let seen = open_asks
            .into_iter()
            .find(|s| s.ask == ask.id)
            .expect("owner sees world-place program ask");
        let approve = find_choice(
            &seen.opening.as_ref().expect("preview").choices,
            OpeningChoice::ApproveOnce,
        )
        .clone();
        let ok = env.owner_call(
            approve.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            }),
            home,
        );
        assert!(matches!(ok, CallAnswer::Done { .. }), "{ok:?}");
        env.tick_clean();
        assert!(env.entry_present("world-scoped"));
        assert_eq!(env.spy.write_count("world-scoped"), 1);

        // Open prog.owner_open.owner_write = true via setting.set -> regular program write runs directly.
        let open_k = owner_open_key(OWNER_WRITE.as_str()).expect("owner_open key");
        env.owner_confirmed(
            Name::new("setting.set"),
            &(open_k, core_setting::SettingPlace::Vault, Value::Bool(true)),
            vault_place(),
        );
        let direct_open_script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"setting-open".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let done_open = env.owner_done(RUN, &direct_open_script, vault_place());
        let parsed: ScriptOut = postcard::from_bytes(&done_open).expect("ScriptOut decodes");
        assert_eq!(
            parsed.results,
            vec![StepOutcome::Done(b"setting-open".to_vec())]
        );
        assert!(env.all_held().is_empty());

        // Setting machine.owner_open.set_name = true NEVER bypasses direct_only_in_program.
        let open_sn = owner_open_key(SET_NAME.as_str()).expect("set_name owner_open key");
        env.owner_confirmed(
            Name::new("setting.set"),
            &(
                open_sn,
                core_setting::SettingPlace::Vault,
                Value::Bool(true),
            ),
            vault_place(),
        );
        let sn_script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: SET_NAME,
                input: frame(&NameArgs {
                    machine: MachineId(env.gate.machine),
                    name: "NeverBypassed".into(),
                }),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        match env.owner_call_args(RUN, &sn_script, vault_place()) {
            CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, DIRECT_ONLY),
            other => panic!("open K must never bypass direct_only_in_program, got {other:?}"),
        }
    }

    // 5B. Key removed AFTER ApproveOnce settled and BEFORE resume -> resume refuses, target absent!
    {
        let mut env = Env::open();
        let dev_k2 = env.enrol_second_owner_key("post-approve-remove-key");
        let script = ProgScript {
            steps: vec![ProgStep::CallAsCaller {
                verb: OWNER_WRITE,
                input: frame(&"removed-before-resume".to_string()),
                concurrent_dup: None,
                terminal_on_held: false,
            }],
        };
        let outer = env.next_call("post-approve-key-outer");
        let ans = env.device_call(&dev_k2, outer, RUN, frame(&script), vault_place());
        assert!(matches!(ans, CallAnswer::Held { .. }));
        let (held, ask, seen) = assert_program_ask_invariants(&mut env, outer, &OWNER_WRITE);
        let approve = find_choice(
            &seen.opening.as_ref().expect("preview").choices,
            OpeningChoice::ApproveOnce,
        )
        .clone();

        // Approve with dev_k2 while still live, do NOT tick yet.
        let ok = env.device_call(
            &dev_k2,
            approve.call_id,
            ANSWER,
            frame(&AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask.act.effect,
            }),
            held.place,
        );
        assert!(matches!(ok, CallAnswer::Done { .. }), "{ok:?}");

        // Remove dev_k2 BEFORE resuming held!
        let rem_ans = env.owner_call_args(
            REMOVE_KEY,
            &RemoveKeyArgs {
                person: env.owner,
                key: dev_k2.pub_key(),
            },
            vault_place(),
        );
        match rem_ans {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held: rem_held, .. } => {
                let (rem_act, _) =
                    read_held(&env.gate.store.snapshot(), &rem_held).expect("rem held");
                env.owner_done(
                    ANSWER,
                    &AnswerArgs {
                        ask: rem_act.ask,
                        reply: Reply::ApproveOnce,
                        proof: ProofKind::HolderKey,
                        effect: rem_act.effect,
                    },
                    rem_act.place,
                );
                let t = env.next_time();
                let res = resume_held(&mut env.gate, rem_held, t);
                assert!(matches!(res, CallAnswer::Done { .. }), "{res:?}");
            }
            other => panic!("unexpected remove_key result: {other:?}"),
        }

        // Now tick drains the earlier program approval -> MUST refuse and leave target absent!
        let refused = env.tick_drain();
        assert!(
            !refused.is_empty(),
            "expected refusal on resume after key removal"
        );
        assert!(!env.entry_present("removed-before-resume"));
        assert_eq!(env.spy.write_count("removed-before-resume"), 0);
    }
}

#[test]
fn opening_program_confirm() {
    check_part_1_two_writes_and_concurrent_duplicate();
    check_part_2_negative_and_positive_proofs();
    check_part_3_non_program_and_standing_barriers();
    check_part_4_terminal_and_direct_only_controls();
    check_part_5_world_place_setting_open_and_post_approve_key_removal();
}
