//! The view of ids a run is opened with: an option beside the ordinary input, kept with the run, read back by its
//! resume, and told to the guest by its generated calls alone.

use super::*;
use pack_code_mode::forms::{ExecuteInput, RunState};
use proptest::prelude::*;
use std::sync::Mutex;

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

fn beside(ordinary: &Execute, model_ids: bool) -> ExecuteInput {
    let Execute { code, input, imports, source, framed, language } = ordinary.clone();
    ExecuteInput { code, input, imports, source, framed, language, model_ids }
}

const CALL: &str = r#"globalThis.__callVerb("notes.note.list", input)"#;
const MODEL_CALL: &str = r#"globalThis.__callVerb("notes.note.list", input, "model")"#;

#[test]
fn a_resume_stages_the_view_its_run_was_opened_with() {
    let fence = Arc::new(Fence::default());
    let mut v = vault_with(&fence);
    fence.closed.store(true, Ordering::SeqCst);
    let args = Execute {
        code: "finish(await notes.note.list({}));".into(),
        input: b"41".to_vec(),
        language: ProgramLanguage::TypeScript,
        ..program("", &[notes::LIST])
    };
    let stopped = [
        v.owner(verbs::EXECUTE, &args, home()),
        v.owner(verbs::EXECUTE, &beside(&args, true), home()),
    ];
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
    let mut v = vault_with(&fence);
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
    (any::<String>(), any::<Vec<u8>>(), names(), source, names(), language)
        .prop_map(|(code, input, imports, source, framed, language)| Execute {
            code, input, imports, source, framed, language,
        })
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
