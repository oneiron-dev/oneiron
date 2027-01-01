//! Default and owner-set limits on a fenced Code Mode import and a GPU order.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Reach, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::runner;
#[path = "local_job/fence.rs"]
mod fence;
use core_pack_api::FormWalker;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, VerbDecl, Version,
};
use host_home as _;
use pack_code_mode::forms::{CodeSource, Execute, RunAnswer, RunState};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_gpu_jobs::forms::{
    Limits, NETWORK_NONE, OrderClass, OrderOutcome, OrderState, PlaceArgs, Request, Wait, Wishes,
    WorkloadPin, WorkloadRef,
};
use proofs_host::{Build, Vault, refused};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const WAIT: Name = Name::new("sample.wait");
const EMPTY: Name = Name::new("sample.empty");
const FIVE_MINUTES: Duration = Duration::from_secs(300);

fn declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("sample"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(WAIT, EMPTY, EMPTY)];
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
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let left = runner::limit_wait(FIVE_MINUTES);
        self.0.lock().unwrap().push(left);
        // Only the deadline case needs real elapsed time.
        if left < FIVE_MINUTES {
            std::thread::sleep(left);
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

fn vault(folder: &tempfile::TempDir, sample: Sample) -> Vault {
    let build = Build::default()
        .with_pack(declaration(), sample)
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body());
    let mut v = Vault::open(fence::runner(build, folder, |forms| {
        forms.form::<()>(EMPTY)
    }));
    v.install(&declaration());
    v.install(&pack_code_mode::declaration());
    v.install(&pack_gpu_jobs::declaration());
    let code_mode = pack_holder(&pack_code_mode::PACK);
    v.give(code_mode, None, &[WAIT], Reach::At(place()));
    v
}

fn run(v: &mut Vault) -> RunAnswer {
    #[cfg(not(target_os = "macos"))]
    let (language, code) = (ProgramLanguage::Python, "sample.wait()\nprint('done')");
    #[cfg(target_os = "macos")]
    let (language, code) = (
        ProgramLanguage::JavaScript,
        "await oneiron.sample.wait(null); finish('done\\n');",
    );
    let program = Execute {
        code: code.into(),
        input: vec![],
        source: CodeSource::Vault,
        framed: vec![],
        imports: vec![WAIT, Name::new("print")],
        language,
    };
    v.owner(pack_code_mode::verbs::EXECUTE, &program, place())
}

fn job(arguments: usize) -> WorkloadPin {
    WorkloadPin {
        spec: b"train".to_vec(),
        scope_form: Name::new("sample"),
        args: (0..arguments).map(|n| format!("--part={n}")).collect(),
        request: Request::default(),
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec!["result".into()],
        retry_safe: false,
        resumable: false,
    }
}

#[test]
fn with_nothing_set_a_program_that_takes_five_minutes_finishes_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let sample = Sample::default();
    let mut v = vault(&folder, sample.clone());
    let answer = run(&mut v);
    assert_eq!(answer.state, RunState::Finished);
    assert_eq!(answer.output, b"done\n");
    assert_eq!(*sample.0.lock().unwrap(), [FIVE_MINUTES]);
}

#[test]
fn with_nothing_set_a_job_of_a_hundred_arguments_is_accepted() {
    let folder = tempfile::tempdir().unwrap();
    let mut v = vault(&folder, Sample::default());
    let pinned: WorkloadRef = v.owner(pack_gpu_jobs::verbs::WORKLOAD_PIN, &job(100), place());
    let order = PlaceArgs {
        workload: pinned.workload,
        request: None,
        cutoff_ms: None,
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: vec![],
        rent_from: None,
        after: None,
        output_to: None,
    };
    let placed: OrderOutcome = v.owner(pack_gpu_jobs::verbs::ORDER_PLACE, &order, place());
    let open = OrderState::Open {
        blocked: vec![],
        earliest: None,
    };
    assert_eq!(placed.state, open);
}

#[test]
fn a_tighter_value_the_owner_sets_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let sample = Sample::default();
    let mut v = vault(&folder, sample.clone());
    v.put_setting(pack_code_mode::keys::RUN_DEADLINE_MS, Value::Int(1_000));
    let answer = run(&mut v);
    assert_eq!(answer.state, RunState::Expired);
    let waits = sample.0.lock().unwrap();
    assert!(!waits.is_empty(), "expired before entering sample.wait");
    assert!(waits.iter().all(|left| *left <= Duration::from_secs(1)));

    v.put_setting(pack_gpu_jobs::keys::WORKLOAD_ARGS_MAX, Value::Int(64));
    let pin = pack_gpu_jobs::verbs::WORKLOAD_PIN;
    let refusal = refused(v.owner_answer(pin.clone(), &job(65), place()));
    assert_eq!(refusal.word, pack_gpu_jobs::words::WORKLOAD_SHAPE);
    let _: WorkloadRef = v.owner(pin, &job(64), place());
}
