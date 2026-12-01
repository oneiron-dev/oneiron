//! A test filler of `lensadopt.generator`: it writes a tree from the intent it is handed, and counts each call in a
//! row of its own (so a test sees whether it was called). The intents name the cases of the gate's sentence 2.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_lens_adoption::forms::{GenerateRequest, Generated, ReadDecl, ReadRole};

pub const PACK: Name = Name::new("lensgen");
const ENTRY: Name = Name::new("lensgen.generate");
pub const CALLS: Name = Name::new("lensgen.calls");
const ROWS: Name = Name::new("lensgen.rows");

/// A read of notes with a filter.
pub fn notes(filter: &str) -> ReadDecl {
    ReadDecl { handle: "notes".into(), role: ReadRole::EntitySet, verb: Name::new("notes.note.find"), args: filter.as_bytes().to_vec(), place_in_frame: false }
}

pub fn tasks() -> ReadDecl {
    ReadDecl { handle: "tasks".into(), role: ReadRole::Timeline, verb: Name::new("tasks.list"), args: Vec::new(), place_in_frame: false }
}

/// The tree and the reads for an intent: the cases of the gate's sentence 2.
pub fn generated_for(intent: &str) -> Generated {
    let (tree, reads) = match intent {
        "the base view" => ("list", vec![notes("a")]),
        "another layout" => ("card list", vec![notes("a")]),
        "one more read" => ("list", vec![notes("a"), tasks()]),
        "another filter" => ("list", vec![notes("b")]),
        "an unknown atom" => ("blink", vec![notes("a")]),
        _ => ("", Vec::new()),
    };
    Generated { tree: tree.into(), reads, actions: Vec::new() }
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(CALLS, CALLS, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let entry = VerbDecl::write(ENTRY, Name::new("lensadopt.form.generate_request"), Name::new("lensadopt.form.generated"), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.verbs = vec![entry.filling(Name::new("lensadopt.generator"), Name::new("lensadopt.generator.generate"))];
    d.ports_filled = vec![Name::new("lensadopt.generator")];
    d.grant_asked.powers = [ENTRY].into_iter().collect();
    d.words.error_words = vec![Name::new("lensgen.unreadable")];
    d
}

pub struct Generator(Declaration);

pub fn body() -> Generator {
    Generator(declaration())
}

impl CompiledBody for Generator {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("lensgen.unreadable"), "the request does not read as the port's form");
        let request: GenerateRequest = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())?;
        let key = RowKey::new(CALLS, b"count".to_vec());
        let before = view.get(&key);
        let count = before.as_ref().and_then(|row| row.read::<u64>()).unwrap_or(0) + 1;
        let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let batch = Batch::new().expect(key.clone(), expected).put(Draft::of(key, CALLS, cx.place, &count));
        Ok(Answer { output: postcard::to_allocvec(&generated_for(&request.intent)).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
