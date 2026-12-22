//! Need G22 through the base host: the whole life of a declarative job of a pack with no body. Declared in the build,
//! installed by the Owner's own verb, armed by a person for a Memory entity they are shown, fired once at its time,
//! lapsed when the vault was closed past one cadence, and switched off by the pack's Bool key, after which nothing
//! fires and its row is gone. Only `open`, `call`, `tick` and `close`; nothing writes a row or arms a job by hand.

use core_base::register::Name;
use core_gate::types::{CallAnswer};
use core_pack_api::decls::schedule::{ArgSource, JobDecl, LapseAfter, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::scope::{Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use host_node::Host;
use proofs_host::{Machine};
use std::sync::Arc;

const BELL: Name = Name::new("bell");
const RUNG: Name = Name::new("bell.rung");
const RING: Name = Name::new("bell.ring");
const CLOCK: Name = Name::new("clock");
const CHIME: Name = Name::new("clock.chime");
const ON: Name = Name::new("clock.chime.on");
const MARKET: &[u8] = b"the market";

fn bell() -> Declaration {
    let mut d = Declaration::new(BELL, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RUNG, RUNG, Shape::Table)];
    let keep = Name::new("bell.keep");
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }];
    let form = Name::new("bell.form");
    d.verbs = vec![VerbDecl::write(RING, form.clone(), form, Name::new("checkin.class.reversible_work"), Undo::ByVerb { verb: RING }, &[keep])];
    d
}

/// The pack with no body: one job that calls `bell.ring` with the arming's subject, switched by its own Bool key,
/// armed by a holder of `bell.ring` (its call's own power) at its subject, lapsing after one cadence.
fn clock() -> Declaration {
    let mut d = Declaration::new(CLOCK, Version::new(1, 0, 0));
    d.body = BodyForm::None;
    d.keys = vec![KeyDecl::new(ON, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter)];
    d.grant_asked.powers.insert(RING);
    d.jobs = vec![
        JobDecl::new(CHIME, When::PerArming)
            .at_its_subject()
            .under_power(RING).armed_under(RING)
            .may_be_taken_again()
            .calls(RING, vec![ArgSource::Subject])
            .switched_by(ON)
            .lapse_after(LapseAfter::Cadence),
    ];
    d
}

/// Writes one row for each call, naming the subject it was handed.
struct BellBody;

impl CompiledBody for BellBody {
    fn pin(&self) -> Pin {
        bell().pin()
    }
    fn call(&self, _: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, core_base::register::Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| core_base::register::Refusal::new(Name::new("bell.bad_input"), "not a frame"))?;
        let about: core_base::fingerprint::Id = postcard::from_bytes(&frame.args).map_err(|_| core_base::register::Refusal::new(Name::new("bell.bad_input"), "not a subject"))?;
        let number = view.scan(&RUNG, b"").len();
        let line = format!("about the market: {}", about == market());
        Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(RUNG, format!("{number:04}").into_bytes()), RUNG, cx.place, &line)), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, core_base::register::Refusal> {
        Ok(Vec::new())
    }
}

fn market() -> core_base::fingerprint::Id {
    core_rows::memory::entity_id(&Name::new("memory.contact"), MARKET).0
}

fn opened(m: &Machine) -> Host {
    let mut opening = m.opening();
    opening.compiled = vec![bell(), clock()];
    opening.bodies = vec![Arc::new(BellBody)];
    proofs_host::open(opening)
}

fn vault() -> Place {
    core_vault::log::log_place()
}

fn done(answer: CallAnswer) {
    assert!(matches!(answer, CallAnswer::Done { .. }), "the call is done: {answer:?}");
}

/// The rows of `table` in the CLOSED vault, as stored.
fn rows_of(m: &Machine, table: &Name) -> Vec<core_rows::store::Row> {
    m.stored_rows().into_iter().filter(|(key, _)| &key.table == table).map(|(_, row)| row).collect()
}

/// The lines `bell.ring` wrote, one for each call, in the closed vault.
fn rung(m: &Machine) -> Vec<String> {
    rows_of(m, &RUNG).into_iter().filter_map(|row| row.read::<String>()).collect()
}
