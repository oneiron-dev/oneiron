//! An example pack of this test set-up, named `reminding`, that hears `commitments.due` as whoever reminds would,
//! and `commitments.promise` beside it: for each row it is told as written it keeps one row of its own, keyed by
//! the heard kind and key. It reads no row of the commitments pack: a hearer is told the key, the kind and what
//! happened.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HeardChanges, HeardHow, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("reminding");
/// One row for each row the pack was told as written: its key is the heard kind, `/`, the heard key.
pub const TOLD: Name = Name::new("reminding.told");
const HEARD: Name = Name::new("reminding.heard");
const ROWS: Name = Name::new("reminding.rows");
const FORM: Name = Name::new("reminding.form.heard");

/// A row of `reminding.told`: nothing but the fact, under the heard key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(TOLD, TOLD, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.hears = vec![pack_commitments::kinds::DUE, pack_commitments::kinds::PROMISE];
    d.jobs = vec![JobDecl::hearing(HEARD).under_power(HEARD)];
    d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(HEARD, FORM, FORM, classes::STANDING_GRANT_WORK, Undo::Unstated, &[ROWS]) }];
    d.grant_asked.powers = [HEARD, powers::READ].into_iter().collect();
    d
}

pub fn body() -> Reminding {
    Reminding(declaration())
}

pub struct Reminding(Declaration);

impl CompiledBody for Reminding {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let told = heard.changes.iter().filter(|change| change.how == HeardHow::Written);
        let key = |change: &core_pack_api::HeardChange| RowKey::new(TOLD, [change.kind.as_str().as_bytes(), b"/", change.key.key.as_slice()].concat());
        let batch = told.fold(Batch::new(), |batch, change| batch.put(Draft::in_form(key(change), TOLD, cx.place, &Told {}).expect("encodes")));
        Ok(Answer { batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
