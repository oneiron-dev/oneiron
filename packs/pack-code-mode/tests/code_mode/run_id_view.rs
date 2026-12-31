//! The view of ids a run is opened with: an option beside the ordinary input, kept with the run, read back by its
//! resume, and told to the guest by its generated calls alone.

use core_gate::core_body::part_a::setting;
use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use pack_code_mode::forms::{
    self, CodeSource, Execute, ExecuteInput, RunAnswer, RunNamed, RunState,
};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{keys, verbs};
use proofs_host::{Build, Vault, done};
use proofs_test_client::verbs as notes;
use proptest::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("codemode.run_id_view");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

/// Keeps every program and input it is handed. While `closed` it starts none of them.
#[derive(Default)]
struct Fence {
    handed: Mutex<Vec<(String, Vec<u8>)>>,
    closed: AtomicBool,
}

impl Fence {
    fn take(&self) -> Vec<(String, Vec<u8>)> {
        std::mem::take(&mut self.handed.lock().unwrap())
    }
}

impl InProgramFence for Fence {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        _: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        let code = String::from_utf8(code.to_vec()).unwrap();
        self.handed.lock().unwrap().push((code, input.to_vec()));
        if self.closed.load(Ordering::SeqCst) {
            return Err(Name::new("test.closed"));
        }
        Ok(Box::new(Guest))
    }
}

struct Guest;

impl InProgramGuest for Guest {
    fn step(&mut self, _: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        GuestStep::Done {
            output: b"done".to_vec(),
        }
    }
}

fn vault(fence: &Arc<Fence>) -> Vault {
    let (code_mode, notes) = (
        pack_code_mode::declaration(),
        proofs_test_client::declaration(),
    );
    let mut build = Build::default()
        .with_pack(code_mode.clone(), pack_code_mode::body())
        .with_pack(notes.clone(), proofs_test_client::body());
    for name in [runner::FENCE_IN_PROGRAM, runner::FENCE_JS_IN_PROGRAM] {
        build = build.with_in_program_runner(name, fence.clone());
    }
    let mut v = Vault::open(build);
    v.install(&code_mode);
    v.install(&notes);
    let review = v.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false));
    done(review, &setting::SET);
    v
}

fn program(language: ProgramLanguage, code: &str) -> Execute {
    Execute {
        code: code.into(),
        input: b"41".to_vec(),
        imports: vec![notes::LIST],
        source: CodeSource::Vault,
        framed: vec![],
        language,
    }
}

/// The same input with the option beside it.
fn beside(ordinary: &Execute, model_ids: bool) -> ExecuteInput {
    let Execute {
        code,
        input,
        imports,
        source,
        framed,
        language,
    } = ordinary.clone();
    ExecuteInput {
        code,
        input,
        imports,
        source,
        framed,
        language,
        model_ids,
    }
}

/// One run of a caller that knows no option, then one that asks.
fn both(v: &mut Vault, program: &Execute) -> [RunAnswer; 2] {
    [
        v.owner(verbs::EXECUTE, program, home()),
        v.owner(verbs::EXECUTE, &beside(program, true), home()),
    ]
}

fn record(v: &mut Vault, run: Id) -> RecordBody {
    let key = record_key(RecordId(run));
    let rows = v.stored_rows();
    v.reopen();
    let (_, row) = rows.into_iter().find(|(stored, _)| *stored == key).unwrap();
    row.read().unwrap()
}

const CALL: &str = r#"globalThis.__callVerb("notes.note.list", input)"#;
const MODEL_CALL: &str = r#"globalThis.__callVerb("notes.note.list", input, "model")"#;

#[test]
fn a_resume_stages_the_view_its_run_was_opened_with() {
    let fence = Arc::new(Fence::default());
    let mut v = vault(&fence);
    fence.closed.store(true, Ordering::SeqCst);
    let code = "finish(await notes.note.list({}));";
    let stopped = both(&mut v, &program(ProgramLanguage::TypeScript, code));
    fence.closed.store(false, Ordering::SeqCst);
    v.reopen();
    for RunAnswer { run, state, .. } in stopped {
        assert!(matches!(state, RunState::Failed { .. }));
        let resumed: RunAnswer = v.owner(verbs::RESUME, &RunNamed { run }, home());
        assert_eq!(resumed.state, RunState::Finished);
    }
    let [plain, model, plain_again, model_again]: [_; 4] = fence.take().try_into().unwrap();
    assert!(plain.0.contains(CALL) && model.0.contains(MODEL_CALL));
    assert_eq!([plain_again, model_again], [plain, model]);
}

#[test]
fn cm6_codemode_view_honors_model_ids_and_keeps_legacy_block_bytes_compatible() {
    use forms::{Block, ViewArgs, ViewSource, Viewed};

    let legacy = forms::encode(&(
        "list",
        "finish(await notes.note.list({}));",
        Vec::<u8>::new(),
        Vec::<Name>::new(),
        CodeSource::Vault,
        ProgramLanguage::JavaScript,
    ));
    let plain: Block = forms::read(&legacy).unwrap();
    assert!(!plain.model_ids);
    assert_eq!(forms::encode(&plain), legacy);
    let json = serde_json::to_value(&plain).unwrap();
    assert!(json.get("model_ids").is_none());
    assert_eq!(serde_json::from_value::<Block>(json).unwrap(), plain);
    let mut asking = legacy.clone();
    asking.push(1);
    let model: Block = forms::read(&asking).unwrap();
    assert!(model.model_ids);
    assert_eq!(forms::encode(&model), asking);

    // An omitted tag in a list must not consume the next Code discriminant.
    let old = [&[2, 1][..], &legacy, &[1], &legacy].concat();
    let mut args: ViewArgs = forms::read(&old).unwrap();
    assert_eq!(forms::encode(&args), old);
    args.sources.insert(1, ViewSource::Code(model));
    let fence = Arc::new(Fence::default());
    let mut v = vault(&fence);
    let seen: Viewed = v.owner(verbs::VIEW, &args, home());
    assert_eq!(seen.sources.len(), 3);
    let [first, middle, last]: [_; 3] = fence.take().try_into().unwrap();
    assert!(first.0.contains(CALL));
    assert!(middle.0.contains(MODEL_CALL));
    assert!(last.0.contains(CALL));
}

fn names() -> impl Strategy<Value = Vec<Name>> {
    let name = "[a-z]{1,6}\\.[a-z]{1,6}".prop_map(|name| Name::parse(&name).unwrap());
    prop::collection::vec(name, 0..4)
}

fn ordinary_inputs() -> impl Strategy<Value = Execute> {
    let source = prop_oneof![
        Just(CodeSource::Vault),
        any::<String>().prop_map(|origin| CodeSource::Outside { origin }),
        any::<[u8; 8]>().prop_map(|seed| CodeSource::Record {
            record: Id::of(TEST, &[&seed])
        }),
    ];
    let language = prop_oneof![
        Just(ProgramLanguage::Python),
        Just(ProgramLanguage::JavaScript),
        Just(ProgramLanguage::TypeScript),
    ];
    let texts = (any::<String>(), any::<Vec<u8>>());
    (texts, names(), source, names(), language).prop_map(
        |((code, input), imports, source, framed, language)| Execute {
            code,
            input,
            imports,
            source,
            framed,
            language,
        },
    )
}

proptest! {
    /// An ordinary input keeps its bytes and its JSON and reads as one that does not ask. The option is one byte
    /// after them, and no other bytes there read at all.
    #[test]
    fn the_option_stands_after_the_whole_ordinary_input(
        ordinary in ordinary_inputs(),
        after in prop::collection::vec(any::<u8>(), 1..4),
    ) {
        let (whole, model) = (beside(&ordinary, false), beside(&ordinary, true));
        let bytes = forms::encode(&ordinary);
        prop_assert_eq!(&forms::encode(&whole), &bytes);
        prop_assert_eq!(forms::read(&bytes), Some(whole.clone()));
        let asking = [&bytes[..], &[1]].concat();
        prop_assert_eq!(&forms::encode(&model), &asking);
        prop_assert_eq!(forms::read(&asking), Some(model.clone()));
        prop_assert_eq!(forms::read::<Execute>(&asking), None);
        prop_assert_eq!(forms::read::<ExecuteInput>(&bytes[..bytes.len() - 1]), None);
        if after != [1] {
            prop_assert_eq!(forms::read::<ExecuteInput>(&[bytes, after].concat()), None);
        }

        let json = serde_json::to_value(&ordinary).unwrap();
        prop_assert_eq!(&serde_json::to_value(&whole).unwrap(), &json);
        prop_assert_eq!(serde_json::from_value::<ExecuteInput>(json).unwrap(), whole);
        let json = serde_json::to_value(&model).unwrap();
        prop_assert_eq!(&json["model_ids"], &serde_json::json!(true));
        prop_assert_eq!(serde_json::from_value::<ExecuteInput>(json).unwrap(), model);
    }
}
