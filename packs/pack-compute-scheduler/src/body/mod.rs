//! The body of the compute pack: who may call each entry, what each reads, and the rows it answers with. The rules
//! themselves are the pure modules beside this one.
//!
//! While `compute.enabled` is off the loops
//! find nothing to do, and say nothing.

mod book;
pub(crate) mod cash;
mod catalog;
mod end;
mod exec;
mod home_gpu;
mod lease;
mod leased;
mod meter;
mod offers;
mod orders;
mod place;
mod reads;
mod settings;
mod setup;
mod sweep;
mod told;

pub use exec::exec_id;
pub use orders::{lease_id, order_id};
pub use settings::{METER_EVERY_MS, Settings};

use crate::forms::seen::{PassSeen, Written};
use crate::forms::stored::Kept;
use crate::forms::{V1, Versioned, encode, read_whole};
use crate::names::unit::{JPY_MICRO, SECOND, USD_MICRO};
use crate::names::{op, verb as verbs, words};
use crate::{ORDER_HOME, PACK, declaration};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InputRead,
    Pin, read_input,
};
use serde::Serialize;

pub struct ComputeBody {
    declaration: Declaration,
}

impl ComputeBody {
    pub fn new() -> ComputeBody {
        ComputeBody {
            declaration: declaration(),
        }
    }
}

impl Default for ComputeBody {
    fn default() -> Self {
        ComputeBody::new()
    }
}

/// What every entry works with.
pub(crate) struct Entry<'a> {
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
    pub input: InputRead,
    /// The bytes as they came: the firing of an armed job names its row in them.
    pub raw: &'a [u8],
}

impl CompiledBody for ComputeBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let no_verb = || refuse(words::NOT_FOUND, format!("{PACK} has no verb {name}"));
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name);
        let verb = verb.ok_or_else(no_verb)?;
        if self.declaration.jobs.iter().any(|job| &job.name == name) {
            own_act(cx, core)?;
        }
        if [verbs::LOOP_PLACE, verbs::LOOP_METER, verbs::LOOP_SWEEP].contains(name)
            && !Settings(cx).enabled()
        {
            return Ok(Answer::default());
        }
        let told_by = match &verb.fills {
            Some(_) => Some(told_by_a_provider(cx, core)?),
            None => None,
        };
        let raw = input;
        let input = read_input(verb, &cx.place, raw)?;
        let entry = Entry {
            cx,
            view,
            core,
            input,
            raw,
        };
        match name {
            n if n == &verbs::PLAN => entry.plan(),
            n if n == &verbs::CREDITS_STATUS => entry.credits_status(),
            n if n == &verbs::LEASES_LIST => entry.list_leases(),
            n if n == &verbs::LEASE_READ => entry.read_lease(),
            n if n == &verbs::VOLUMES_AUDIT => entry.audit_volumes(),
            n if n == &verbs::PROVIDERS_LIST => entry.list_providers(),
            n if n == &verbs::SETUP_DRAFT => entry.draft_setup(),
            n if n == &verbs::ACCOUNT_BIND => entry.bind_account(),
            n if n == &verbs::BUCKET_ENROLL => entry.enroll_bucket(),
            n if n == &verbs::POLICY_PUT => entry.put_policy(),
            n if n == &verbs::POLICY_REVOKE => entry.revoke_policy(),
            n if n == &verbs::DRAW_RULE_PUT => entry.put_draw_rule(),
            n if n == &verbs::PROVIDER_DRAIN => entry.drain_provider(),
            n if n == &verbs::ORDER_SUBMIT => entry.submit_order(),
            n if n == &verbs::ORDER_CANCEL => entry.cancel_order(),
            n if n == &verbs::ORDER_STATUS => entry.order_status(),
            n if n == &verbs::LOOP_PLACE => entry.place_pass(),
            n if n == &ORDER_HOME => entry.attend_order(),
            n if n == &verbs::LEASE_RENT_CREDIT_USD => entry.rent_credit(USD_MICRO),
            n if n == &verbs::LEASE_RENT_CREDIT_JPY => entry.rent_credit(JPY_MICRO),
            n if n == &verbs::LEASE_RENT_SECONDS => entry.rent_credit(SECOND),
            n if n == &verbs::CASH_REQUEST => entry.request_cash(),
            n if n == &verbs::CASH_EXPLAIN => entry.explain_cash(),
            n if n == &verbs::LEASE_RENT_CASH_USD => entry.rent_cash(),
            n if n == &verbs::RENT_TOLD => entry.rent_told(told_by),
            n if n == &verbs::EXEC_TOLD => entry.exec_told(told_by),
            n if n == &verbs::LEASE_EXPIRE => entry.expire(),
            n if n == &verbs::LEASE_DONE => entry.lease_done(true),
            n if n == &verbs::LEASE_UNDO_DONE => entry.lease_done(false),
            n if n == &verbs::LEASE_RELEASE => entry.release_lease(),
            n if n == &verbs::LEASE_EXEC => entry.run_command(),
            n if n == &verbs::EXEC_READ => entry.read_command(),
            n if n == &verbs::VOLUME_DESTROY => entry.destroy_volume(),
            n if n == &verbs::UNKNOWN_LET_GO => entry.let_go(),
            n if n == &verbs::LOOP_METER => entry.meter_pass(),
            n if n == &verbs::METER_ACCOUNT => entry.meter_account(),
            n if n == &verbs::LOOP_SWEEP => entry.sweep_pass(),
            _ => Err(refuse(words::NOT_BUILT, format!("{name} has no body yet"))),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

pub(crate) fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

/// The row is not as the caller saw it.
pub(crate) fn stale(what: &str) -> Refusal {
    let why = format!("{what} changed since it was read: read it again");
    refuse(words::STALE_ROW, why)
}

pub(crate) fn not_found(what: &str) -> Refusal {
    refuse(
        words::NOT_FOUND,
        format!("no {what} of this id stands here"),
    )
}

pub(crate) fn answer<T: Serialize>(value: &T, batch: Batch) -> Answer {
    Answer {
        output: encode(value),
        batch,
        ..Answer::default()
    }
}

/// What a pass of a loop says, before it did anything.
pub(crate) fn pass(looked_at: u32) -> PassSeen {
    PassSeen {
        v: V1,
        looked_at,
        moved: 0,
        missed: Vec::new(),
    }
}

pub(crate) fn row_of<T>(found: &Option<(Row, T)>) -> Option<&Row> {
    found.as_ref().map(|(row, _)| row)
}

/// The row is taken away, as it was read.
pub(crate) fn gone(key: RowKey, row: &Row) -> Batch {
    let is = Expected::Version(row.version());
    Batch::new().expect(key.clone(), is).delete(key)
}

/// What a write answers: ids and words alone.
pub(crate) fn written(about: Id, word: Name, batch: Batch) -> Answer {
    let said = Written { v: V1, about, word };
    answer(&said, batch)
}

/// A job runs by the pack's own firing: its verb called by hand, or by another body, does nothing.
fn own_act(cx: &ActContext, core: &dyn CoreCalls) -> Result<(), Refusal> {
    if cx.is_own_act_of(&PACK) && !core.called_by_a_body() {
        return Ok(());
    }
    let why = format!("a job of {PACK} runs by its own firing alone");
    Err(refuse(words::NOT_OWN_ACT, why))
}

/// A word on a create or a command is a provider's, said in that provider's own act. Which provider was asked is in
/// the attempt's row, which the entry compares.
fn told_by_a_provider(cx: &ActContext, core: &dyn CoreCalls) -> Result<Name, Refusal> {
    let told = core.calling_pack().filter(|pack| cx.is_own_act_of(pack));
    told.ok_or_else(|| {
        let (up, exec) = (op::UP_TOLD, op::EXEC_TOLD);
        let why = format!("{up} and {exec} are said by a provider's pack, in its own act");
        refuse(words::NOT_THE_PROVIDER, why)
    })
}

/// Which rows an entry looks for.
#[derive(Clone, Copy)]
pub(crate) enum Cut<'a> {
    /// Every row. What is read so is counted and compared, and never answered.
    All,
    /// The rows at the act's place and inside it; for a job of the whole vault, every one.
    Inside,
    /// The rows that hold for this place: what the Owner set there or around it.
    Around(&'a Place),
}

impl Entry<'_> {
    /// The arguments: whole, and of this version.
    fn args<T: Versioned>(&self) -> Result<T, Refusal> {
        let why = "the arguments do not read as the verb's form";
        read_whole(&self.input.args).ok_or_else(|| refuse(words::BAD_FORM, why))
    }

    fn own(&self) -> bool {
        self.cx.is_own_act_of(&PACK)
    }

    fn reaches(&self, cut: Cut<'_>, row: &Row) -> bool {
        match cut {
            Cut::All => true,
            Cut::Inside => self.own() || row.place.is_inside(&self.cx.place),
            Cut::Around(place) => place.is_inside(&row.place),
        }
    }

    /// The row of a key, as it stands. One out of reach is one that is not there.
    fn find<T: Kept>(&self, key: &RowKey, cut: Cut<'_>) -> Option<(Row, T)> {
        let row = self.view.get(key)?;
        let form = T::of(&row)?;
        self.reaches(cut, &row).then_some((row, form))
    }

    /// Every row of a kind in reach whose key begins so, in the order of the keys.
    fn all<T: Kept>(&self, prefix: &[u8], cut: Cut<'_>) -> Vec<(Row, T)> {
        let rows = self.view.scan(&T::KIND, prefix).into_iter();
        rows.filter(|(_, row)| self.reaches(cut, row))
            .filter_map(|(_, row)| T::of(&row).map(|form| (row, form)))
            .collect()
    }

    /// An Owner asks. Who decided it is [`Entry::by_the_owner`]'s to say.
    fn is_owner(&self) -> bool {
        let owners = self.core.owners();
        owners.is_ok_and(|owners| self.cx.actor_is_owner(&owners))
    }

    /// The Owner decided this call himself: in person, for himself, and through no program.
    fn by_the_owner(&self) -> Result<(), Refusal> {
        let direct = !self.core.called_by_a_body()
            && self.cx.actor == self.cx.for_whom
            && self.cx.actor_is_owner(&self.core.owners()?)
            && self.core.grant_basis().is_direct_owner();
        let why = "only an Owner does this, in person and for himself";
        let no = || refuse(words::NOT_OWNER, why);
        direct.then_some(()).ok_or_else(no)
    }
}
