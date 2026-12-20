//! Owner-key opening contract for `codemode.status`, `codemode.execute`, and `codemode.resume`:
//! `EndedOnHeld` answer projection only, independently per enclosing verb.

use core_gate::commit::read_receipt;
use core_gate::core_body::part_a::{memory, setting};
use core_gate::core_body::part_b::{grant, machine};
use core_gate::kinds::TABLE_HELD;
use core_gate::{Receipt, ReceiptEnd};
use core_pack::validate;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{
    Give, GrantId, GrantKind, Holder, Reach, owner_open_key, owner_open_setting_basis, pack_holder,
    powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_vault::log::log_place;
use pack_code_mode::forms::{
    self, CodeSource, Execute, GuestInput, ResultRead, ResultSlice, RunAnswer, RunEnd, RunNamed,
    RunState, RunStatus,
};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{PACK, body, declaration, end_key, keys, verbs, words};
use proofs_host::{Build, LetIn, Vault, calling_pack, decode, done, refused, setting_key_power};
use proofs_test_client as notes;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const TEST: Purpose = Purpose::new("codemode.owner_key_held_id");
const KEY_STATUS: Name = Name::new("codemode.owner_open.status");
const KEY_EXECUTE: Name = Name::new("codemode.owner_open.execute");
const KEY_RESUME: Name = Name::new("codemode.owner_open.resume");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"workshop"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"cellar"]))
}

const STUB_PACK: Name = Name::new("holdstub");
const STUB_VERB: Name = Name::new("holdstub.step");
const STUB_EFFECT: Name = Name::new("holdstub.rows");

fn stub_declaration() -> Declaration {
    let mut d = Declaration::new(STUB_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: STUB_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        STUB_VERB,
        Name::new("holdstub.args"),
        Name::new("holdstub.done"),
        classes::ERASE,
        Undo::OneWay,
        &[STUB_EFFECT],
    )];
    d
}

struct StubBody {
    pin: Pin,
    ran: Arc<AtomicUsize>,
}

impl StubBody {
    fn new(ran: Arc<AtomicUsize>) -> Self {
        Self {
            pin: stub_declaration().pin(),
            ran,
        }
    }
}

impl CompiledBody for StubBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, core_pack_api::base::register::Refusal> {
        self.ran.fetch_add(1, Ordering::SeqCst);
        Ok(Answer::default())
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, core_pack_api::base::register::Refusal> {
        Ok(Vec::new())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetVerb {
    Status,
    Execute,
    Resume,
}

impl TargetVerb {
    const ALL: [Self; 3] = [Self::Status, Self::Execute, Self::Resume];

    fn verb(self) -> Name {
        match self {
            Self::Status => verbs::STATUS,
            Self::Execute => verbs::EXECUTE,
            Self::Resume => verbs::RESUME,
        }
    }

    fn key(self) -> Name {
        match self {
            Self::Status => KEY_STATUS,
            Self::Execute => KEY_EXECUTE,
            Self::Resume => KEY_RESUME,
        }
    }

    fn siblings(self) -> [Name; 2] {
        match self {
            Self::Status => [KEY_EXECUTE, KEY_RESUME],
            Self::Execute => [KEY_STATUS, KEY_RESUME],
            Self::Resume => [KEY_STATUS, KEY_EXECUTE],
        }
    }
}

/// Stand-in runner whose guest behavior is chosen from `GuestInput::input`:
/// - `b"hold"` -> calls `memory.erase` on `target` and traps on `runner::IMPORT_HELD`.
/// - `b"fail_then_hold"` -> traps `PROGRAM_FAILED` on attempt 0, holds on attempt 1 (same `seed`).
/// - `b"finish"` -> finishes immediately with `b"ok"`.
/// - `b"nested_status:" || run_bytes` -> calls `codemode.status` on `run` and returns its bytes.
#[derive(Default)]
struct PlanFence {
    target: OnceLock<RowKey>,
    starts: AtomicUsize,
    attempts: Mutex<BTreeMap<[u8; 32], usize>>,
}

impl PlanFence {
    fn set_target(&self, key: RowKey) {
        self.target.set(key).expect("target set once");
    }

    fn target(&self) -> RowKey {
        self.target.get().expect("target configured").clone()
    }

    fn starts(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }
}

enum PlanGuest {
    Hold(RowKey),
    HoldUnframed,
    Fail,
    Finish(Vec<u8>),
    NestedStatus(Id),
}

impl InProgramFence for PlanFence {
    fn load(&self, _: &[u8], input: &[u8], _: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        let guest: GuestInput = forms::read(input).expect("python guest input");
        let mode = match guest.input.as_slice() {
            b"hold" => PlanGuest::Hold(self.target()),
            b"hold_unframed" => PlanGuest::HoldUnframed,
            b"fail_then_hold" | b"fail_then_hold_unframed" => {
                let unframed = guest.input.as_slice() == b"fail_then_hold_unframed";
                let mut map = self.attempts.lock().expect("attempts lock");
                let count = map.entry(guest.seed).or_insert(0);
                let current = *count;
                *count += 1;
                match current {
                    0 => PlanGuest::Fail,
                    1 if unframed => PlanGuest::HoldUnframed,
                    1 => PlanGuest::Hold(self.target()),
                    n => panic!("ended run must never run again (attempt {n})"),
                }
            }
            b"finish" => PlanGuest::Finish(b"done".to_vec()),
            bytes if bytes.starts_with(b"nested_status:") => {
                let run: Id = forms::read(&bytes[b"nested_status:".len()..]).expect("run id");
                PlanGuest::NestedStatus(run)
            }
            other => panic!("unexpected guest plan: {other:?}"),
        };
        Ok(Box::new(mode))
    }
}

impl InProgramGuest for PlanGuest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        match self {
            Self::Hold(target) => {
                if let Some(ans) = answer {
                    assert_eq!(ans, ImportAnswer::held());
                    return GuestStep::Trapped {
                        word: runner::IMPORT_HELD,
                    };
                }
                GuestStep::Import {
                    import: memory::ERASE,
                    args: ActInput {
                        place: Some(home()),
                        args: forms::encode(target),
                        ..Default::default()
                    }
                    .encode(),
                }
            }
            Self::HoldUnframed => {
                if let Some(ans) = answer {
                    assert_eq!(ans, ImportAnswer::held());
                    return GuestStep::Trapped {
                        word: runner::IMPORT_HELD,
                    };
                }
                GuestStep::Import {
                    import: STUB_VERB,
                    args: Vec::new(),
                }
            }
            Self::Fail => GuestStep::Trapped {
                word: words::PROGRAM_FAILED,
            },
            Self::Finish(output) => GuestStep::Done {
                output: output.clone(),
            },
            Self::NestedStatus(run) => {
                if let Some(ImportAnswer::Answered { output }) = answer {
                    return GuestStep::Done { output };
                }
                assert!(
                    answer.is_none(),
                    "unexpected nested status answer: {answer:?}"
                );
                GuestStep::Import {
                    import: verbs::STATUS,
                    args: forms::encode(&RunNamed { run: *run }),
                }
            }
        }
    }
}

fn program_hold() -> Execute {
    Execute {
        code: "memory.erase()".into(),
        input: b"hold".to_vec(),
        imports: vec![memory::ERASE],
        framed: vec![memory::ERASE],
        source: CodeSource::Vault,
        language: ProgramLanguage::Python,
    }
}

fn program_hold_unframed() -> Execute {
    Execute {
        code: "holdstub.step()".into(),
        input: b"hold_unframed".to_vec(),
        imports: vec![STUB_VERB],
        framed: Vec::new(),
        source: CodeSource::Vault,
        language: ProgramLanguage::Python,
    }
}

fn program_fail_then_hold() -> Execute {
    Execute {
        code: "memory.erase()".into(),
        input: b"fail_then_hold".to_vec(),
        imports: vec![memory::ERASE],
        framed: vec![memory::ERASE],
        source: CodeSource::Vault,
        language: ProgramLanguage::Python,
    }
}

fn program_fail_then_hold_unframed() -> Execute {
    Execute {
        code: "holdstub.step()".into(),
        input: b"fail_then_hold_unframed".to_vec(),
        imports: vec![STUB_VERB],
        framed: Vec::new(),
        source: CodeSource::Vault,
        language: ProgramLanguage::Python,
    }
}

fn program_finish() -> Execute {
    Execute {
        code: "memory.erase()".into(),
        input: b"finish".to_vec(),
        imports: vec![memory::ERASE],
        framed: Vec::new(),
        source: CodeSource::Vault,
        language: ProgramLanguage::Python,
    }
}

fn program_nested_status(run: Id) -> Execute {
    let mut input = b"nested_status:".to_vec();
    input.extend_from_slice(&forms::encode(&run));
    Execute {
        code: "codemode.status()".into(),
        input,
        imports: vec![verbs::STATUS],
        framed: Vec::new(),
        source: CodeSource::Vault,
        language: ProgramLanguage::Python,
    }
}

fn check_declarations() {
    let d = declaration();
    validate(&d).expect("pack declaration validates");
    assert_eq!(d.keys.len(), 9, "6 own keys plus 3 owner_open keys");

    let own = [
        keys::OUTSIDE_CODE_REVIEW,
        keys::TYPECHECK,
        keys::SETUP_DETAIL,
        keys::RUN_DEADLINE_MS,
        keys::RESULT_INLINE_BYTES,
        keys::RESULT_SEARCH_CONTEXT_BYTES,
    ];
    for name in own {
        assert!(
            d.keys.iter().any(|k| k.name == name),
            "missing own key {name}"
        );
    }

    let expected_openings = [
        (verbs::STATUS, KEY_STATUS),
        (verbs::EXECUTE, KEY_EXECUTE),
        (verbs::RESUME, KEY_RESUME),
    ];
    for (verb, expected_key) in expected_openings {
        assert_eq!(owner_open_key(verb.as_str()), Some(expected_key.clone()));
        let expected_decl = KeyDecl::new(
            expected_key.clone(),
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky();
        let matches: Vec<_> = d.keys.iter().filter(|k| k.name == expected_key).collect();
        assert_eq!(matches, vec![&expected_decl]);

        let power = setting_key_power(&expected_key).expect("setting key power");
        assert!(!d.grant_asked.powers.contains(&power));
        assert!(
            d.words
                .role_presets
                .iter()
                .all(|preset| !preset.powers.contains(&power))
        );
    }

    let risky: BTreeSet<_> = d
        .keys
        .iter()
        .filter(|k| k.set_by == SetBy::Risky)
        .map(|k| k.name.clone())
        .collect();
    assert_eq!(
        risky,
        BTreeSet::from([
            keys::OUTSIDE_CODE_REVIEW,
            KEY_STATUS,
            KEY_EXECUTE,
            KEY_RESUME
        ]),
    );

    for non_opened in [verbs::CANCEL, verbs::RESULT_READ] {
        let key = owner_open_key(non_opened.as_str()).expect("key name");
        assert!(
            d.keys.iter().all(|k| k.name != key),
            "unexpected opening key for {non_opened}"
        );
    }
}

fn give_args(user: LetIn, role: Option<Name>, granted: &[Name]) -> Give {
    Give::new(
        Holder::person(user.person),
        role,
        granted.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    )
}

fn give(v: &mut Vault, user: LetIn, role: Option<Name>, granted: &[Name]) -> GrantId {
    let args = give_args(user, role, granted);
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn take_back(v: &mut Vault, grant: GrantId) {
    let answer = v.owner_answer(powers::TAKE_BACK, &(grant,), log_place());
    v.done_or_confirmed(answer, &powers::TAKE_BACK);
}

fn set_key(v: &mut Vault, key: Name, value: bool) {
    let answer = v.set(None, key, Value::Bool(value));
    v.done_or_confirmed(answer, &setting::SET);
}

fn owner_grants(v: &mut Vault) -> Vec<(Id, Holder)> {
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    shown
        .grants
        .into_iter()
        .filter(|(g, state)| g.role == Some(roles::OWNER) && format!("{state:?}") == "Standing")
        .map(|(g, _)| (g.id.0, g.holder))
        .collect()
}

fn owner_root_grant(v: &mut Vault) -> Id {
    let owners = owner_grants(v);
    assert_eq!(owners.len(), 1);
    assert_eq!(owners[0].1, Holder::person(v.owner_person()));
    owners[0].0
}

struct Env {
    v: Vault,
    fence: Arc<PlanFence>,
    stub_ran: Arc<AtomicUsize>,
    target_key: RowKey,
    root: Id,
    caller: LetIn,
    ordinary: Id,
    giver: LetIn,
    agent: LetIn,
    agent_ordinary: Id,
    away: LetIn,
}

impl Env {
    fn open(relay_verb: Name) -> Self {
        let (caller_decl, caller_body) = calling_pack::calling(relay_verb);
        let stub_decl = stub_declaration();
        let stub_ran = Arc::new(AtomicUsize::new(0));
        let fence = Arc::new(PlanFence::default());
        let mut v = Vault::open(
            Build::default()
                .with_pack(notes::declaration(), notes::body())
                .with_pack(stub_decl.clone(), StubBody::new(stub_ran.clone()))
                .with_pack(declaration(), body())
                .with_pack(caller_decl.clone(), caller_body)
                .with_in_program_runner(runner::FENCE_IN_PROGRAM, fence.clone()),
        );
        v.install(&notes::declaration());
        v.install(&stub_decl);
        v.install(&declaration());
        v.install(&caller_decl);
        v.never_ask_for_reversible_work();
        set_key(&mut v, keys::OUTSIDE_CODE_REVIEW, false);

        for holder in [pack_holder(&PACK), pack_holder(&calling_pack::PACK)] {
            v.give(
                holder,
                None,
                &[powers::READ, memory::ERASE, STUB_VERB],
                Reach::Vault,
            );
        }

        // Write a real note row targeted by the held `memory.erase` and assert it stays intact.
        let put: notes::forms::PutOutput = v.owner(
            notes::verbs::PUT,
            &notes::forms::PutArgs {
                text: "protected target".into(),
            },
            home(),
        );
        let real_note_key = record_key(RecordId(put.note));
        fence.set_target(real_note_key.clone());

        let root = owner_root_grant(&mut v);
        let caller = v.let_in("River", None);
        let giver = v.let_in("Linden", None);
        let agent = v.let_in_agent("Spindle", None);
        let machine = v.host().gate().machine();
        let named = v.owner_answer(
            machine::NAME_AGENT,
            &(agent.person, machine, None::<Id>),
            log_place(),
        );
        v.done_or_confirmed(named, &machine::NAME_AGENT);
        let away = v.let_in("Cedar", Some(elsewhere()));

        let ordinary_powers = [
            verbs::EXECUTE,
            verbs::RESUME,
            verbs::CANCEL,
            verbs::STATUS,
            verbs::RESULT_READ,
            memory::ERASE,
            STUB_VERB,
            powers::READ,
            calling_pack::CALL,
        ];
        let ordinary = give(&mut v, caller, Some(roles::MEMBER), &ordinary_powers).0;
        let agent_ordinary = give(&mut v, agent, Some(roles::MEMBER), &ordinary_powers).0;

        Self {
            v,
            fence,
            stub_ran,
            target_key: real_note_key,
            root,
            caller,
            ordinary,
            giver,
            agent,
            agent_ordinary,
            away,
        }
    }

    fn all_rows(&mut self) -> BTreeMap<RowKey, Row> {
        let rows = self.v.stored_rows();
        self.v.reopen();
        rows.into_iter().collect()
    }

    fn stored_end(&mut self, run: Id) -> RunEnd {
        let rows = self.all_rows();
        let row = rows.get(&end_key(run)).expect("stored end row");
        row.read_in_form::<RunEnd>().expect("decode RunEnd")
    }

    fn assert_held_row_and_note_intact(&mut self, run: Id, held_id: Id, receipt: Option<&Receipt>) {
        let rows: BTreeMap<RowKey, Row> = self.v.stored_rows().into_iter().collect();
        if let Some(rcpt) = receipt {
            let snapshot = self.v.machine.closed_store().snapshot();
            assert_eq!(read_receipt(&snapshot, &rcpt.id).as_ref(), Some(rcpt));
        }
        self.v.reopen();
        let end = rows
            .get(&end_key(run))
            .expect("stored end row")
            .read_in_form::<RunEnd>()
            .expect("decode RunEnd");
        assert_eq!(
            end.state,
            RunState::EndedOnHeld {
                held: Some(held_id)
            },
            "stored end must keep the real held id unredacted"
        );
        let held_key = RowKey::new(TABLE_HELD, held_id.to_stored().to_vec());
        assert!(
            rows.contains_key(&held_key),
            "held inner act must remain held and never be resumed"
        );
        assert!(
            rows.contains_key(&self.target_key),
            "target note must stay intact"
        );
        assert_eq!(
            self.stub_ran.load(Ordering::SeqCst),
            0,
            "held inner act must never execute or resume"
        );
    }

    /// Creates a fresh held run started by `who` (`None` = Owner), returning `(run, real_held_id)`.
    fn make_held_run(&mut self, who: Option<LetIn>) -> (Id, Id) {
        let answer = match who {
            None => self.v.owner_answer(verbs::EXECUTE, &program_hold(), home()),
            Some(user) => self
                .v
                .call_as(&user.key, verbs::EXECUTE, &program_hold(), home()),
        };
        let (bytes, _) = done(answer, &verbs::EXECUTE);
        let ans: RunAnswer = decode(&bytes);
        let RunState::EndedOnHeld {
            held: Some(held_id),
        } = self.stored_end(ans.run).state
        else {
            panic!("expected stored EndedOnHeld with real held id");
        };
        (ans.run, held_id)
    }

    /// Creates a fresh non-terminal `Failed` run started by `who`, ready to end on held on `resume`.
    fn make_resumable_run(&mut self, who: Option<LetIn>) -> Id {
        self.make_resumable_run_with(who, &program_fail_then_hold())
    }

    fn make_resumable_run_with(&mut self, who: Option<LetIn>, program: &Execute) -> Id {
        let answer = match who {
            None => self.v.owner_answer(verbs::EXECUTE, program, home()),
            Some(user) => self.v.call_as(&user.key, verbs::EXECUTE, program, home()),
        };
        let (bytes, _) = done(answer, &verbs::EXECUTE);
        let ans: RunAnswer = decode(&bytes);
        assert_eq!(
            ans.state,
            RunState::Failed {
                word: words::PROGRAM_FAILED
            }
        );
        ans.run
    }

    /// Invokes `verb` directly as `who` (`None` = Owner) on a fresh/appropriate fixture, checks
    /// answer projection, stored `RunEnd`, receipt attribution, unresumed held act, and start count.
    fn run_direct(
        &mut self,
        target: TargetVerb,
        who: Option<LetIn>,
        status_run: Option<(Id, Id)>,
        expected_open: bool,
        expected_under: &[Id],
    ) -> (Id, Id, Receipt) {
        let actor = who.map_or_else(|| self.v.owner_person(), |u| u.person);
        let (run, state, calls, receipt) = match target {
            TargetVerb::Status => {
                let (run, _) = status_run.expect("status target run");
                let starts_before = self.fence.starts();
                let args = RunNamed { run };
                let answer = match who {
                    None => self.v.owner_answer(verbs::STATUS, &args, home()),
                    Some(user) => self.v.call_as(&user.key, verbs::STATUS, &args, home()),
                };
                let (bytes, receipt) = done(answer, &verbs::STATUS);
                assert_eq!(
                    self.fence.starts(),
                    starts_before,
                    "status must not re-run guest"
                );
                let status: RunStatus = decode(&bytes);
                assert_eq!(status.run, run);
                assert!(status.outside);
                (run, status.state, status.calls, receipt)
            }
            TargetVerb::Execute => {
                let starts_before = self.fence.starts();
                let args = program_hold();
                let answer = match who {
                    None => self.v.owner_answer(verbs::EXECUTE, &args, home()),
                    Some(user) => self.v.call_as(&user.key, verbs::EXECUTE, &args, home()),
                };
                let (bytes, receipt) = done(answer, &verbs::EXECUTE);
                assert_eq!(self.fence.starts(), starts_before + 1);
                let ans: RunAnswer = decode(&bytes);
                assert!(ans.output.is_empty());
                (ans.run, ans.state, ans.calls, receipt)
            }
            TargetVerb::Resume => {
                let run = self.make_resumable_run(who);
                let starts_before = self.fence.starts();
                let args = RunNamed { run };
                let answer = match who {
                    None => self.v.owner_answer(verbs::RESUME, &args, home()),
                    Some(user) => self.v.call_as(&user.key, verbs::RESUME, &args, home()),
                };
                let (bytes, receipt) = done(answer, &verbs::RESUME);
                assert_eq!(self.fence.starts(), starts_before + 1);
                let ans: RunAnswer = decode(&bytes);
                assert_eq!(ans.run, run);
                assert!(ans.output.is_empty());
                (run, ans.state, ans.calls, receipt)
            }
        };
        assert_eq!(calls, 1);
        let RunState::EndedOnHeld {
            held: Some(real_held_id),
        } = self.stored_end(run).state
        else {
            panic!("stored end must preserve real held id");
        };
        if let Some((_, known_id)) = status_run {
            assert_eq!(real_held_id, known_id);
        }
        let expected_state = RunState::EndedOnHeld {
            held: expected_open.then_some(real_held_id),
        };
        assert_eq!(
            state, expected_state,
            "direct projection mismatch for {target:?}"
        );

        assert_eq!(receipt.actor, Holder::person(actor));
        assert_eq!(receipt.for_whom, receipt.actor);
        assert_eq!(receipt.verb, target.verb());
        assert_eq!(receipt.end, ReceiptEnd::Applied);
        assert_eq!(receipt.word, None);
        assert_eq!(receipt.under, expected_under);
        assert!(receipt.proved.is_some());
        self.assert_held_row_and_note_intact(run, real_held_id, Some(&receipt));

        // Confirm Owner read-back via status always sees the real held id without re-executing.
        let starts_before = self.fence.starts();
        let owner_seen: RunStatus = self.v.owner(verbs::STATUS, &RunNamed { run }, home());
        assert_eq!(self.fence.starts(), starts_before);
        assert_eq!(
            owner_seen.state,
            RunState::EndedOnHeld {
                held: Some(real_held_id)
            }
        );

        (run, real_held_id, receipt)
    }

    /// Invokes `target` via `calling_pack` (nested body call) and verifies the held id is ALWAYS
    /// redacted (`None`), while the stored end still holds `Some(real_held_id)`.
    fn assert_nested_redacted(
        &mut self,
        target: TargetVerb,
        who: Option<LetIn>,
        status_run: Option<(Id, Id)>,
        expected_outer_under: &[Id],
    ) {
        let (run, bytes, outer) = match target {
            TargetVerb::Status => {
                let (run, _) = status_run.expect("status target run");
                let starts_before = self.fence.starts();
                let args = RunNamed { run };
                let answer = match who {
                    None => self.v.owner_answer(calling_pack::CALL, &args, home()),
                    Some(user) => self
                        .v
                        .call_signed(&user.key, calling_pack::CALL, &args, home()),
                };
                let (out, outer) = done(answer, &calling_pack::CALL);
                assert_eq!(self.fence.starts(), starts_before);
                let called: calling_pack::Called = decode(&out);
                assert_eq!(called.verb, verbs::STATUS);
                assert_eq!(called.refused, None);
                (run, called.done.expect("nested status output"), outer)
            }
            TargetVerb::Execute => {
                let args = program_hold_unframed();
                let answer = match who {
                    None => self.v.owner_answer(calling_pack::CALL, &args, home()),
                    Some(user) => self
                        .v
                        .call_signed(&user.key, calling_pack::CALL, &args, home()),
                };
                let (out, outer) = done(answer, &calling_pack::CALL);
                let called: calling_pack::Called = decode(&out);
                assert_eq!(called.verb, verbs::EXECUTE);
                assert_eq!(called.refused, None);
                let bytes = called.done.expect("nested execute output");
                let ans: RunAnswer = decode(&bytes);
                (ans.run, bytes, outer)
            }
            TargetVerb::Resume => {
                let run = self.make_resumable_run_with(who, &program_fail_then_hold_unframed());
                let args = RunNamed { run };
                let answer = match who {
                    None => self.v.owner_answer(calling_pack::CALL, &args, home()),
                    Some(user) => self
                        .v
                        .call_signed(&user.key, calling_pack::CALL, &args, home()),
                };
                let (out, outer) = done(answer, &calling_pack::CALL);
                let called: calling_pack::Called = decode(&out);
                assert_eq!(called.verb, verbs::RESUME);
                assert_eq!(called.refused, None);
                (run, called.done.expect("nested resume output"), outer)
            }
        };
        assert_eq!(outer.under, expected_outer_under);
        let state = match target {
            TargetVerb::Status => decode::<RunStatus>(&bytes).state,
            TargetVerb::Execute | TargetVerb::Resume => decode::<RunAnswer>(&bytes).state,
        };
        assert_eq!(
            state,
            RunState::EndedOnHeld { held: None },
            "nested call must always redact held id for {target:?}"
        );
        let RunState::EndedOnHeld {
            held: Some(real_id),
        } = self.stored_end(run).state
        else {
            panic!("nested call must not persist redaction");
        };
        self.assert_held_row_and_note_intact(run, real_id, None);
    }
}

fn verify_verb_matrix(target: TargetVerb) {
    let mut env = Env::open(target.verb());
    let key = target.key();
    let power = setting_key_power(&key).expect("opening power");
    let status_fixture =
        (target == TargetVerb::Status).then(|| env.make_held_run(Some(env.caller)));

    // 1. Owner direct -> real Some(id), no named Grant slot, nested redacted.
    let (_, _, owner_receipt) = env.run_direct(target, None, status_fixture, true, &[env.root]);
    assert_eq!(owner_receipt.under, [env.root]);
    env.assert_nested_redacted(target, None, status_fixture, &[env.root]);

    // 2. Eligible non-Owner with ordinary power only, no K -> closed (None), stored end intact.
    let (_, _, closed_receipt) = env.run_direct(
        target,
        Some(env.caller),
        status_fixture,
        false,
        &[env.ordinary],
    );
    let caller_proof = closed_receipt.proved.clone();

    // 7a. Sibling opening keys (both other codemode verbs + unrelated core key) do NOT open target:
    // check both direct Owner Grants and Setting K_sibling = true.
    let unrelated = owner_open_key("vault.receipts").expect("vault.receipts key");
    let sibling_grants: Vec<_> = target
        .siblings()
        .into_iter()
        .chain(std::iter::once(unrelated))
        .map(|sib| {
            give(
                &mut env.v,
                env.caller,
                None,
                &[setting_key_power(&sib).unwrap()],
            )
        })
        .collect();
    env.run_direct(
        target,
        Some(env.caller),
        status_fixture,
        false,
        &[env.ordinary],
    );
    for sib in target.siblings() {
        set_key(&mut env.v, sib.clone(), true);
        env.run_direct(
            target,
            Some(env.caller),
            status_fixture,
            false,
            &[env.ordinary],
        );
        set_key(&mut env.v, sib, false);
    }
    for g in sibling_grants {
        take_back(&mut env.v, g);
    }

    // 4. Distinct non-Owner attempting to grant setting.key.<K> -> closed.
    give(
        &mut env.v,
        env.giver,
        Some(roles::MEMBER),
        &[powers::GIVE, power.clone()],
    );
    let onward = give_args(env.caller, None, std::slice::from_ref(&power));
    let (_, passed) = done(
        env.v
            .call_signed(&env.giver.key, grant::GIVE, &onward, log_place()),
        &grant::GIVE,
    );
    assert_eq!(passed.actor, Holder::person(env.giver.person));
    env.run_direct(
        target,
        Some(env.caller),
        status_fixture,
        false,
        &[env.ordinary],
    );

    // 3. Direct Owner Grant naming setting.key.<K> -> opens ONLY this verb, exact receipt basis.
    let opening_grant = give(&mut env.v, env.caller, None, std::slice::from_ref(&power));
    let (opened_run, opened_held, open_receipt) = env.run_direct(
        target,
        Some(env.caller),
        status_fixture,
        true,
        &[env.ordinary, opening_grant.0],
    );
    assert_eq!(
        open_receipt.proved, caller_proof,
        "opening must not alter actor proof"
    );
    assert_eq!(
        owner_root_grant(&mut env.v),
        env.root,
        "opening must not make caller an Owner"
    );
    env.assert_nested_redacted(target, Some(env.caller), status_fixture, &[env.ordinary]);

    // While `target`'s Grant stands, sibling codemode verbs remain closed for `caller`.
    if target == TargetVerb::Execute || target == TargetVerb::Resume {
        let starts_before = env.fence.starts();
        let (bytes, st_rcpt) = done(
            env.v.call_as(
                &env.caller.key,
                verbs::STATUS,
                &RunNamed { run: opened_run },
                home(),
            ),
            &verbs::STATUS,
        );
        assert_eq!(
            env.fence.starts(),
            starts_before,
            "status must not re-run guest"
        );
        let st: RunStatus = decode(&bytes);
        assert_eq!(st.state, RunState::EndedOnHeld { held: None });
        assert_eq!(st_rcpt.under, [env.ordinary]);
        assert_eq!(
            env.stored_end(opened_run).state,
            RunState::EndedOnHeld {
                held: Some(opened_held)
            }
        );
    } else {
        let (bytes, ex_rcpt) = done(
            env.v
                .call_as(&env.caller.key, verbs::EXECUTE, &program_hold(), home()),
            &verbs::EXECUTE,
        );
        let ans: RunAnswer = decode(&bytes);
        assert_eq!(ans.state, RunState::EndedOnHeld { held: None });
        assert_eq!(ex_rcpt.under, [env.ordinary]);
    }

    // A non-held (`Finished`) run must NOT consume or record the opening basis on its receipt.
    if target == TargetVerb::Execute {
        let (bytes, fin_rcpt) = done(
            env.v
                .call_as(&env.caller.key, verbs::EXECUTE, &program_finish(), home()),
            &verbs::EXECUTE,
        );
        let ans: RunAnswer = decode(&bytes);
        assert_eq!(ans.state, RunState::Finished);
        assert_eq!(fin_rcpt.under, [env.ordinary]);
    }

    // 5. Owner takes back the Grant once -> fresh call closes while ordinary power stands.
    take_back(&mut env.v, opening_grant);
    env.run_direct(
        target,
        Some(env.caller),
        status_fixture,
        false,
        &[env.ordinary],
    );

    // 6. Change One: Setting K = true opens with Setting basis (human & agent); nested STILL redacted;
    //    Setting K = false closes again.
    let basis = owner_open_setting_basis(&key);
    set_key(&mut env.v, key.clone(), true);
    let (_, _, setting_receipt) = env.run_direct(
        target,
        Some(env.caller),
        status_fixture,
        true,
        &[env.ordinary, basis],
    );
    assert_eq!(setting_receipt.proved, caller_proof);
    env.assert_nested_redacted(target, Some(env.caller), status_fixture, &[env.ordinary]);
    env.run_direct(
        target,
        Some(env.agent),
        status_fixture,
        true,
        &[env.agent_ordinary, basis],
    );
    set_key(&mut env.v, key.clone(), false);
    env.run_direct(
        target,
        Some(env.caller),
        status_fixture,
        false,
        &[env.ordinary],
    );
    env.run_direct(
        target,
        Some(env.agent),
        status_fixture,
        false,
        &[env.agent_ordinary],
    );

    // 7b. Named agent direct Grant eligibility -> open, without becoming an Owner; take_back closes.
    let agent_grant = give(&mut env.v, env.agent, None, &[power]);
    env.run_direct(
        target,
        Some(env.agent),
        status_fixture,
        true,
        &[env.agent_ordinary, agent_grant.0],
    );
    assert_eq!(owner_root_grant(&mut env.v), env.root);
    take_back(&mut env.v, agent_grant);
    env.run_direct(
        target,
        Some(env.agent),
        status_fixture,
        false,
        &[env.agent_ordinary],
    );
}

fn check_boundaries_and_preserved_rules() {
    let mut env = Env::open(verbs::STATUS);

    // Force a held inner via stand-in under execute opening, then read status without & with its
    // separate opening. Confirm no second execution and nested guest call to status is redacted.
    let exec_grant = give(
        &mut env.v,
        env.caller,
        None,
        &[setting_key_power(&KEY_EXECUTE).unwrap()],
    );
    let (held_run, held_id, _) = env.run_direct(
        TargetVerb::Execute,
        Some(env.caller),
        None,
        true,
        &[env.ordinary, exec_grant.0],
    );
    let starts_after_exec = env.fence.starts();

    // Without status opening -> redacted, no second execution.
    env.run_direct(
        TargetVerb::Status,
        Some(env.caller),
        Some((held_run, held_id)),
        false,
        &[env.ordinary],
    );
    assert_eq!(env.fence.starts(), starts_after_exec);

    // With separate status opening -> real Some(held_id), still no second execution.
    let status_grant = give(
        &mut env.v,
        env.caller,
        None,
        &[setting_key_power(&KEY_STATUS).unwrap()],
    );
    env.run_direct(
        TargetVerb::Status,
        Some(env.caller),
        Some((held_run, held_id)),
        true,
        &[env.ordinary, status_grant.0],
    );
    assert_eq!(env.fence.starts(), starts_after_exec);

    // Guest program importing `codemode.status` receives redacted nested answer even when both
    // Grant and Setting `codemode.owner_open.status = true` are open.
    set_key(&mut env.v, KEY_STATUS, true);
    let (nested_bytes, _) = done(
        env.v.call_as(
            &env.caller.key,
            verbs::EXECUTE,
            &program_nested_status(held_run),
            home(),
        ),
        &verbs::EXECUTE,
    );
    let nested_ans: RunAnswer = decode(&nested_bytes);
    assert_eq!(nested_ans.state, RunState::Finished);
    let inner_status: RunStatus = decode(&nested_ans.output);
    assert_eq!(inner_status.run, held_run);
    assert_eq!(inner_status.state, RunState::EndedOnHeld { held: None });

    // Open ALL three settings and verify ordinary visibility, starter, terminal, cancel, result,
    // and outside-code-review checks still hold unchanged.
    set_key(&mut env.v, KEY_EXECUTE, true);
    set_key(&mut env.v, KEY_RESUME, true);

    // Visibility: `away` at `elsewhere` gets UNKNOWN_RUN on status, resume, cancel, result.read.
    let starts_before = env.fence.starts();
    for verb in [verbs::STATUS, verbs::RESUME, verbs::CANCEL] {
        assert_eq!(
            refused(env.v.call_as(
                &env.away.key,
                verb.clone(),
                &RunNamed { run: held_run },
                elsewhere()
            ))
            .word,
            words::UNKNOWN_RUN,
        );
    }
    assert_eq!(
        refused(env.v.call_as(
            &env.away.key,
            verbs::RESULT_READ,
            &ResultRead {
                run: held_run,
                from: 0,
                len: 16
            },
            elsewhere(),
        ))
        .word,
        words::UNKNOWN_RUN,
    );
    assert_eq!(env.fence.starts(), starts_before);

    // Terminal EndedOnHeld: resume and cancel both refuse RUN_ENDED without re-running guest.
    for verb in [verbs::RESUME, verbs::CANCEL] {
        assert_eq!(
            refused(
                env.v
                    .call_as(&env.caller.key, verb, &RunNamed { run: held_run }, home())
            )
            .word,
            words::RUN_ENDED,
        );
    }
    assert_eq!(env.fence.starts(), starts_before);

    // result.read on EndedOnHeld -> NO_RESULT; on Finished -> exact bytes.
    assert_eq!(
        refused(env.v.call_as(
            &env.caller.key,
            verbs::RESULT_READ,
            &ResultRead {
                run: held_run,
                from: 0,
                len: 16
            },
            home(),
        ))
        .word,
        words::NO_RESULT,
    );
    let (fin_bytes, _) = done(
        env.v
            .call_as(&env.caller.key, verbs::EXECUTE, &program_finish(), home()),
        &verbs::EXECUTE,
    );
    let fin: RunAnswer = decode(&fin_bytes);
    let (slice_bytes, slice_rcpt) = done(
        env.v.call_as(
            &env.caller.key,
            verbs::RESULT_READ,
            &ResultRead {
                run: fin.run,
                from: 0,
                len: 16,
            },
            home(),
        ),
        &verbs::RESULT_READ,
    );
    let slice: ResultSlice = decode(&slice_bytes);
    assert_eq!(slice.total, 4);
    assert_eq!(slice.bytes, b"done");
    assert_eq!(slice_rcpt.under, [env.ordinary]);

    // Starter check: `caller` cannot resume or cancel Owner's non-terminal run even with all keys open.
    let owner_failed = env.make_resumable_run(None);
    let starts_before = env.fence.starts();
    for verb in [verbs::RESUME, verbs::CANCEL] {
        assert_eq!(
            refused(env.v.call_as(
                &env.caller.key,
                verb,
                &RunNamed { run: owner_failed },
                home()
            ))
            .word,
            words::NOT_YOUR_RUN,
        );
    }
    assert_eq!(env.fence.starts(), starts_before);

    // Starter can cancel their own non-terminal run cleanly with ordinary grant only.
    let caller_failed = env.make_resumable_run(Some(env.caller));
    let (cancel_bytes, cancel_rcpt) = done(
        env.v.call_as(
            &env.caller.key,
            verbs::CANCEL,
            &RunNamed { run: caller_failed },
            home(),
        ),
        &verbs::CANCEL,
    );
    let cancelled: RunStatus = decode(&cancel_bytes);
    assert_eq!(cancelled.state, RunState::Cancelled);
    assert_eq!(cancel_rcpt.under, [env.ordinary]);

    // Outside code review check stays enforced even when all three owner_open keys are true.
    set_key(&mut env.v, keys::OUTSIDE_CODE_REVIEW, true);
    let starts_before = env.fence.starts();
    let (parked_bytes, parked_rcpt) = done(
        env.v
            .call_as(&env.caller.key, verbs::EXECUTE, &program_hold(), home()),
        &verbs::EXECUTE,
    );
    assert_eq!(
        env.fence.starts(),
        starts_before,
        "review-parked run must not start guest"
    );
    let parked: RunAnswer = decode(&parked_bytes);
    assert_eq!(parked.state, RunState::AwaitingReview);
    assert_eq!(parked_rcpt.under, [env.ordinary]);
    assert_eq!(
        refused(env.v.call_as(
            &env.caller.key,
            verbs::RESUME,
            &RunNamed { run: parked.run },
            home()
        ))
        .word,
        words::REVIEW_NEEDED,
    );

    // Held inner act from earlier run is still held and note is still intact.
    env.assert_held_row_and_note_intact(held_run, held_id, None);
}

#[test]
fn owner_key_held_id() {
    check_declarations();
    for target in TargetVerb::ALL {
        verify_verb_matrix(target);
    }
    check_boundaries_and_preserved_rules();
}
