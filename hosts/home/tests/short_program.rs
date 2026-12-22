//! The real Gate and fenced Python, including the difference between ending on
//! an ask and waiting for it. Only the target of the imports is a test pack.
use core_gate::types::{HeldId, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Reach, pack_holder};
use core_pack_api::decls::setting::{Loss, Value};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::runner::{self, FENCE_IN_PROGRAM};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, Undo, VerbDecl, Version,
};
use host_home as _;
use host_node::fenced_code::FencedPython;
use pack_code_mode::call_journal::{CallAnswer, JournalEntry};
use pack_code_mode::forms::{CodeSource, Execute, RunAnswer, RunNamed, RunState, RunStatus};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{keys, kinds, verbs, words};
use proofs_host::{Build, Vault, done, refused};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const REMOVE: Name = Name::new("sample.remove");
const SAVE: Name = Name::new("sample.save");
const WAIT: Name = Name::new("sample.wait");
const EMPTY: Name = Name::new("sample.empty");
const ROWS: Name = Name::new("sample.rows");

fn declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("sample"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let write = |name, class| VerbDecl::write(name, EMPTY, EMPTY, class, Undo::OneWay, &[ROWS]);
    let mut remove = write(REMOVE, classes::ERASE);
    remove.losses.push(Loss::DataWithNoCopy);
    d.verbs = vec![
        remove,
        write(SAVE, classes::REVERSIBLE_WORK),
        VerbDecl::read(WAIT, EMPTY, EMPTY),
    ];
    d
}

#[derive(Clone, Default)]
struct Sample(Arc<Mutex<Vec<Duration>>>);

impl CompiledBody for Sample {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(
        &self,
        verb: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if verb == &WAIT {
            let left = runner::limit_wait(Duration::from_secs(10));
            self.0.lock().unwrap().push(left);
            std::thread::sleep(left.min(Duration::from_millis(2_000)));
        }
        Ok(Answer::default())
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!("no hooks")
    }
}

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("sample.tests"), &[b"place"]))
}

fn set(v: &mut Vault, key: Name, value: Value) {
    done(v.set(None, key, value), &Name::new("setting.set"));
}

fn setup(folder: &tempfile::TempDir, sample: Sample) -> Vault {
    let mut roots = Vec::new();
    for folder in host_node::sandbox_run::READABLE {
        if let Ok(path) = std::fs::canonicalize(folder)
            && !roots.iter().any(|root| path.starts_with(root))
        {
            roots.push(path);
        }
    }
    let python = FencedPython::admitted(folder.path().to_owned(), roots).unwrap();
    let mut v = Vault::open(
        Build::default()
            .with_pack(declaration(), sample)
            .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
            .with_in_program_runner(FENCE_IN_PROGRAM, Arc::new(python)),
    );
    v.install(&declaration());
    v.install(&pack_code_mode::declaration());
    v.give(
        pack_holder(&pack_code_mode::PACK),
        None,
        &[REMOVE, SAVE, WAIT],
        Reach::At(place()),
    );
    set(&mut v, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false));
    v
}

fn execute(v: &mut Vault, code: &str) -> RunAnswer {
    v.owner(verbs::EXECUTE, &program(code), place())
}

fn program(code: &str) -> Execute {
    Execute {
        code: code.into(),
        input: vec![],
        source: CodeSource::Vault,
        framed: vec![],
        imports: vec![
            REMOVE,
            SAVE,
            WAIT,
            Name::new("missing.verb"),
            Name::new("print"),
        ],
        language: ProgramLanguage::Python,
    }
}

fn status(v: &mut Vault, run: Id) -> RunStatus {
    v.owner(verbs::STATUS, &RunNamed { run }, place())
}

fn stored<T: serde::Serialize + serde::de::DeserializeOwned>(v: &mut Vault, table: Name) -> Vec<T> {
    v.stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == table)
        .map(|(_, row)| row.read_in_form().unwrap())
        .collect()
}

fn assert_terminal(v: &mut Vault, answer: &RunAnswer) {
    let named = RunNamed { run: answer.run };
    let receipts: Vec<Receipt> = stored(v, core_gate::kinds::TABLE_RECEIPT);
    let outer: Vec<_> = receipts
        .iter()
        .filter(|r| r.verb == verbs::EXECUTE)
        .collect();
    assert_eq!(outer.len(), 1);
    assert_eq!(outer[0].end, ReceiptEnd::Applied);
    assert!(
        !v.stored_rows()
            .iter()
            .any(|(k, _)| k.table == core_gate::kinds::TABLE_WAITING)
    );
    v.reopen();
    assert_eq!(status(v, answer.run).state, answer.state);
    for verb in [verbs::RESUME, verbs::CANCEL] {
        assert_eq!(
            refused(v.owner_answer(verb, &named, place())).word,
            words::RUN_ENDED
        );
    }
}

fn first_call(v: &mut Vault) -> CallAnswer {
    let calls: Vec<JournalEntry> = stored(v, kinds::CALL);
    v.reopen();
    calls.into_iter().find(|c| c.number == 0).unwrap().answer
}

#[test]
fn uncaught_hold_is_stored_not_waited_on_and_only_shown_to_the_owner() {
    let folder = tempfile::tempdir().unwrap();
    let mut v = setup(&folder, Sample::default());
    let member = v.let_in("reader-short-program", Some(place()));
    let answer = execute(&mut v, "sample.remove()\nsample.save()");
    let RunState::EndedOnHeld { held: Some(_) } = answer.state else {
        panic!("{answer:?}")
    };
    assert_eq!(answer.calls, 1);
    assert_terminal(&mut v, &answer);
    assert_eq!(first_call(&mut v), CallAnswer::Held);
    let named = RunNamed { run: answer.run };
    match v.call_as(&member.key, verbs::STATUS, &named, place()) {
        core_gate::types::CallAnswer::Done { output, .. } => {
            let status: RunStatus = proofs_host::decode(&output);
            assert_eq!(status.state, RunState::EndedOnHeld { held: None });
        }
        other => assert_eq!(refused(other).word, words::UNKNOWN_RUN),
    }
}

#[test]
fn approving_a_members_held_call_runs_only_the_inner_act_once() {
    use core_pack_api::decls::grant::Holder;
    let folder = tempfile::tempdir().unwrap();
    let mut v = setup(&folder, Sample::default());
    // The asker cannot also approve. The member starts it, the Owner answers.
    let member = v.let_in("starter-short-program", Some(place()));
    v.give(
        Holder::person(member.person),
        None,
        &[REMOVE, SAVE],
        Reach::At(place()),
    );
    let code = program("sample.remove()\nsample.save()");
    let (bytes, _) = done(
        v.call_as(&member.key, verbs::EXECUTE, &code, place()),
        &verbs::EXECUTE,
    );
    let answer: RunAnswer = proofs_host::decode(&bytes);
    assert_eq!(answer.state, RunState::EndedOnHeld { held: None });
    let named = RunNamed { run: answer.run };
    v.reopen();
    let seen = status(&mut v, answer.run);
    let RunState::EndedOnHeld { held: Some(id) } = seen.state else {
        panic!("{seen:?}")
    };
    let resume = v.call_as(&member.key, verbs::RESUME, &named, place());
    assert_eq!(refused(resume).word, words::RUN_ENDED);
    v.answer_the_ask_of(HeldId(id));
    v.ticks(8);
    assert_eq!(status(&mut v, answer.run), seen);
    let receipts: Vec<Receipt> = stored(&mut v, core_gate::kinds::TABLE_RECEIPT);
    assert_eq!(
        receipts
            .iter()
            .filter(|r| r.verb == REMOVE && r.end == ReceiptEnd::Applied)
            .count(),
        1
    );
    assert!(!receipts.iter().any(|r| r.verb == SAVE));
    assert_eq!(
        receipts.iter().filter(|r| r.verb == verbs::EXECUTE).count(),
        1
    );
}

#[test]
fn caught_hold_continues_but_refusal_is_a_different_exception() {
    let folder = tempfile::tempdir().unwrap();
    let mut v = setup(&folder, Sample::default());
    let caught = execute(
        &mut v,
        "try:\n    sample.remove()\nexcept Held:\n    print('held')\nprint('after')",
    );
    assert_eq!(caught.state, RunState::Finished);
    assert_eq!(caught.output, b"held\nafter\n");
    assert_eq!(first_call(&mut v), CallAnswer::Held);
    let refusal = execute(
        &mut v,
        "try:\n    missing.verb()\nexcept Held:\n    print('held')",
    );
    assert!(matches!(refusal.state, RunState::Failed { .. }));
    assert_eq!(refusal.output, b"Refused: gate.no_such_verb");
}

#[test]
fn imports_share_the_budget_and_expiry_keeps_the_committed_write() {
    let sample = Sample::default();
    let folder = tempfile::tempdir().unwrap();
    let mut v = setup(&folder, sample.clone());
    set(&mut v, keys::RUN_DEADLINE_MS, Value::Int(3_500));
    let answer = execute(
        &mut v,
        "sample.save()\nsample.wait()\nsample.wait()\nsample.save()",
    );
    assert_eq!(answer.state, RunState::Expired);
    assert_eq!(answer.calls, 3);
    let waits = sample.0.lock().unwrap();
    assert_eq!(waits.len(), 2);
    assert!(waits[1] < Duration::from_millis(1_500));
    assert_eq!(first_call(&mut v), CallAnswer::AnswerWithheld);
    assert_terminal(&mut v, &answer);
    let receipts: Vec<Receipt> = stored(&mut v, core_gate::kinds::TABLE_RECEIPT);
    assert_eq!(
        receipts
            .iter()
            .filter(|r| r.verb == SAVE && r.end == ReceiptEnd::Applied)
            .count(),
        1
    );
}

#[test]
fn awaiting_review_does_not_start_the_deadline() {
    let folder = tempfile::tempdir().unwrap();
    let mut v = setup(&folder, Sample::default());
    set(&mut v, keys::OUTSIDE_CODE_REVIEW, Value::Bool(true));
    set(&mut v, keys::RUN_DEADLINE_MS, Value::Int(1));
    let parked = execute(&mut v, "sample.wait()");
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(status(&mut v, parked.run).state, RunState::AwaitingReview);
    let named = RunNamed { run: parked.run };
    assert_eq!(
        refused(v.owner_answer(verbs::RESUME, &named, place())).word,
        words::REVIEW_NEEDED
    );
    set(&mut v, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false));
    assert_eq!(execute(&mut v, "sample.wait()").state, RunState::Expired);
}
