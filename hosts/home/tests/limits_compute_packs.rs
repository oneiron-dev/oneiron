//! What the packs that compute take from a vault in which nothing is set, and what the Owner's own tighter value
//! still does: the real Gate, Code Mode behind the fence for Python, and the GPU jobs. Only the verb the program
//! calls is a test pack's.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Reach, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::runner::{self, FENCE_IN_PROGRAM};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, VerbDecl, Version,
};
use host_home as _;
use host_node::fenced_code::FencedPython;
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

/// How long the run around it left each `sample.wait` of the five minutes it asks for.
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
        // Left all of them, it answers at once: the five minutes pass on no clock of the run's.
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

/// A scratch vault with the three packs installed and no Setting set.
fn vault(folder: &tempfile::TempDir, sample: Sample) -> Vault {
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
            .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
            .with_in_program_runner(FENCE_IN_PROGRAM, Arc::new(python)),
    );
    v.install(&declaration());
    v.install(&pack_code_mode::declaration());
    v.install(&pack_gpu_jobs::declaration());
    let code_mode = pack_holder(&pack_code_mode::PACK);
    v.give(code_mode, None, &[WAIT], Reach::At(place()));
    v
}

fn set(v: &mut Vault, key: Name, value: i64) {
    let answer = v.set(None, key, Value::Int(value));
    v.done_or_confirmed(answer, &Name::new("setting.set"));
}

fn run(v: &mut Vault, code: &str) -> RunAnswer {
    let program = Execute {
        code: code.into(),
        input: vec![],
        source: CodeSource::Vault,
        framed: vec![],
        imports: vec![WAIT, Name::new("print")],
        language: ProgramLanguage::Python,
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
    let answer = run(&mut v, "sample.wait()\nprint('done')");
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
    set(&mut v, pack_code_mode::keys::RUN_DEADLINE_MS, 1_000);
    let answer = run(&mut v, "sample.wait()\nprint('done')");
    assert_eq!(answer.state, RunState::Expired);
    let waits = sample.0.lock().unwrap().clone();
    assert!(waits.iter().all(|left| *left <= Duration::from_secs(1)));

    set(&mut v, pack_gpu_jobs::keys::WORKLOAD_ARGS_MAX, 64);
    let pin = pack_gpu_jobs::verbs::WORKLOAD_PIN;
    let refusal = refused(v.owner_answer(pin.clone(), &job(65), place()));
    assert_eq!(refusal.word, pack_gpu_jobs::words::WORKLOAD_SHAPE);
    let _: WorkloadRef = v.owner(pin, &job(64), place());
}
