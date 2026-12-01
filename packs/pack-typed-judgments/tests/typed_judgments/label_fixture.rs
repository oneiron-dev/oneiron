//! A fixture pack of the tests: a stand-in for the pack `standing-questions` as far as this pack leans on it. It
//! declares the label table and writes label rows through a verb, so that label rows exist in a real vault. It is
//! not `standing-questions`, and sentence 5 of the gate still waits for that pack.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_typed_judgments::forms::LabelledAnswer;
use serde::{Deserialize, Serialize};

// NAMES[standing-questions]: its pack name, and its label kind as its brief (section 2) gives it: `standq.label`,
// Shape::Table in a table of its own; key: question, answer, occurrence.
pub const PACK: Name = Name::new("standq");
pub const KIND_LABEL: Name = Name::new("standq.label");
/// The fixture's one verb: writes the label rows it is handed at the call's place.
pub const SEED: Name = Name::new("standq.fixture_seed");
const EFFECT_ROWS: Name = Name::new("standq.label_rows");
const FORM_SEED: Name = Name::new("standq.form.fixture_seed");
const FORM_COUNT: Name = Name::new("standq.form.fixture_count");
const UNREADABLE: Name = Name::new("standq.fixture_unreadable");
const LABEL_KEY: Purpose = Purpose::new("standq.fixture.label_key");

/// The labels to write at the call's place.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Seed {
    pub rows: Vec<LabelledAnswer>,
}

/// The key of a label row: question, answer, occurrence (always the first here).
pub fn label_key(label: &LabelledAnswer) -> RowKey {
    RowKey::by_id(KIND_LABEL, Id::of(LABEL_KEY, &[label.question.as_bytes(), label.answer.as_bytes(), &0u32.to_le_bytes()]))
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    // NAMES[standing-questions]: a label is read by anyone in its place. With no reader rule declared, a plain table is
    // given to the body of its own pack alone, and the fit job would read no label (a line for the lead).
    d.kinds = vec![KindDecl::new(KIND_LABEL, KIND_LABEL, Shape::Table).read_by(ReaderRule::AnyoneInThePlace)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = vec![VerbDecl::write(SEED, FORM_SEED, FORM_COUNT, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS])];
    d.words.error_words = vec![UNREADABLE];
    d
}

pub fn body() -> FixtureBody {
    FixtureBody(declaration())
}

pub struct FixtureBody(Declaration);

impl CompiledBody for FixtureBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = |_| Refusal::new(UNREADABLE, "the seed does not read as its form");
        let seed: Seed = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(unreadable)?.args).map_err(unreadable)?;
        let mut batch = Batch::new();
        for label in &seed.rows {
            batch = batch.put(Draft::of(label_key(label), KIND_LABEL, cx.place, label));
        }
        Ok(Answer { output: postcard::to_allocvec(&(seed.rows.len() as u32)).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
