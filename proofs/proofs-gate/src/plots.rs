//! A small pack of the bench: one plain table, read by anyone in its place, and one Setting key that takes a value
//! at its rows (need G80), so that the core's read of a Setting at a row has a shown row to answer at and a hidden
//! one to keep silent about. It has one write verb and no read verb of its own.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync, Value};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};

pub const PACK: Name = Name::new("plots");
pub const KIND_PLOT: Name = Name::new("plots.plot");
/// How often a plot is watered: a value at the vault and one at each plot, kept on the machine it was set on.
pub const KEY_WATER_DAYS: Name = Name::new("plots.water_days");
/// Puts one plot, named by its argument, at the place of the act.
pub const PUT: Name = Name::new("plots.put");
const FORM: Name = Name::new("plots.form");
const EFFECT: Name = Name::new("plots.rows");

pub fn plot_key(name: &str) -> RowKey {
    RowKey::new(KIND_PLOT, name.as_bytes().to_vec())
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_PLOT, KIND_PLOT, Shape::Table).read_by(ReaderRule::AnyoneInThePlace)];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    d.verbs = vec![VerbDecl::write(PUT, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT])];
    d.keys = vec![KeyDecl::new(KEY_WATER_DAYS, Value::Int(3), Value::Int(0), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Row]).rows_of(&[KIND_PLOT]).sync(Sync::Install)];
    d
}

pub struct PlotsBody;

impl CompiledBody for PlotsBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(&self, _: &Name, cx: &ActContext, _: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = |_| Refusal::new(Name::new("plots.bad_input"), "no name of a plot");
        let name: String = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(bad)?.args).map_err(bad)?;
        Ok(Answer { batch: Batch::new().put(Draft::of(plot_key(&name), KIND_PLOT, cx.place, &name)), ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
