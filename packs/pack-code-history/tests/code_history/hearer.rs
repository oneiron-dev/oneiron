//! An example pack of this test set-up, named `listening`, that lists `code.pointer`, `code.blob` AND `code.ingest`
//! in `hears`, as a pack that wanted a file's bytes or what the ingest made would. For each change it is told, it keeps one row of its own, keyed by
//! the heard kind and key, that says whether its view gave it the heard row.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HeardChanges, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("listening");
/// One row for each change the pack was told: its key is the heard kind, `/`, the heard key.
pub const TOLD: Name = Name::new("listening.told");
const HEARD: Name = Name::new("listening.heard");
const ROWS: Name = Name::new("listening.rows");
const FORM: Name = Name::new("listening.form.heard");

/// A row of `listening.told`: whether the pack's view gave it the row it was told of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub given: bool,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(TOLD, TOLD, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.hears = vec![pack_code_history::kinds::POINTER, pack_code_history::kinds::BLOB, pack_code_history::kinds::INGEST];
    d.jobs = vec![JobDecl::hearing(HEARD).under_power(HEARD)];
    d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(HEARD, FORM, FORM, classes::STANDING_GRANT_WORK, Undo::Unstated, &[ROWS]) }];
    d.grant_asked.powers = [HEARD, powers::READ].into_iter().collect();
    d
}

pub fn body() -> Listening {
    Listening(declaration())
}

pub struct Listening(Declaration);

impl CompiledBody for Listening {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let key = |change: &core_pack_api::HeardChange| RowKey::new(TOLD, [change.kind.as_str().as_bytes(), b"/", change.key.key.as_slice()].concat());
        let batch = heard.changes.iter().fold(Batch::new(), |batch, change| batch.put(Draft::in_form(key(change), TOLD, cx.place, &Told { given: view.get(&change.key).is_some() }).expect("encodes")));
        Ok(Answer { batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
