//! What is known of each rented box, and what keeps work off a machine until a moment.
//!
//! The history asks nobody. It joins the boxes the vault's rows know with what their provider and its sweeps last
//! said of them, each with the moment it was said. A cooldown is what the carrier of an order saw refused at the
//! machine that order was placed on. It ends at its moment and by nothing else: no verb takes it back.

use super::super::body::{Call, answer, box_history, encode, part, refusal_seen, refuse};
use crate::forms::{
    Blocker, BoxRow, BoxState, OfferRow, RentState, ReportedBox, UnknownBoxRow, UnknownBoxSeen,
    UnknownBoxState,
};
use crate::{blocker, effects, keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, Shape};
use core_pack_api::{Answer, Declaration, Undo, VerbDecl};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const HISTORY: Name = Name::new("gpu.box.history");

// The verb a carrier records a refusal with, and its two reasons. An order that waits and a rent that is refused
// carry the same word for the same cause, so one cooldown reads the same wherever it is met. The three stand here
// together, and nothing else in the tree spells them out.
pub const REFUSAL: Name = Name::new("gpu.box.refusal");
pub const DISK_REFUSAL: Name = Name::new("gpu.disk_refusal");
pub const START_OUTAGE: Name = Name::new("gpu.start_outage");

/// Beside a box (`<box id>/`), what was last said of it: one row for its look-ups, one for the sweeps. Each has one
/// writer, so a sweep never makes a pass of the placing loop stale. They go with the box's erase.
pub const SEEN: Name = Name::new("gpu.box_seen");
/// How the sweeps of one account went, keyed by the account, `/`, then the place and the provider.
pub const ACCOUNT: Name = Name::new("gpu.box_account");
/// A cooldown, keyed by its machine, `/`, then the carrier's place and what was refused. It lies beside no order:
/// an order that is cancelled or erased takes none away.
pub const COOLDOWN: Name = Name::new("gpu.cooldown");

const LOOK_UPS: &[u8] = b"look_up";
const SWEEPS: &[u8] = b"sweep";

const HISTORY_FORM: Name = Name::new("gpu.form.box_history");
const PAGE_FORM: Name = Name::new("gpu.form.box_page");
const REFUSAL_FORM: Name = Name::new("gpu.form.box_refusal");
const COOLDOWN_FORM: Name = Name::new("gpu.form.cooldown");

/// The most boxes of one page.
const PAGE_MOST: u32 = 256;
/// The most operations of one [`Evidence`], and the most kept of one box.
pub const OPERATIONS_KEPT: usize = 32;
/// The most bytes of the name of one run in an [`Evidence`].
pub const RUN_BYTES: usize = 256;
/// The longest one record of a carrier holds a machine. A hold with no end would be a drain nobody can clear.
pub const HOLD_MOST_MS: u64 = 24 * 60 * 60 * 1000;

/// Why a box was lost to its work, as far as somebody said so. None of these is an exit: what an attempt ended with
/// is the attempt's own row, and nothing here writes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Loss {
    /// The provider took the machine back.
    Preemption,
    /// This vault let the box go.
    OurSweep,
    /// Somebody else stopped it.
    OtherStop,
    /// Somebody else deleted it.
    Delete,
    /// The machine shut itself down.
    SelfShutdown,
    /// The provider could not be asked. It says nothing of the box.
    TransportInterruption,
    /// No evidence names a cause.
    CouldNotTell,
}

impl Loss {
    fn names_a_cause(self) -> bool {
        !matches!(self, Loss::TransportInterruption | Loss::CouldNotTell)
    }
}

/// One dated operation on one box. `incarnation` is the provider's own word for the run of the resource it happened
/// to: a machine stopped and started again is another run under the same name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Operation {
    pub at: Moment,
    pub loss: Loss,
    pub incarnation: Option<String>,
}

/// What a provider may add at the end of an answer to `gpu.rent.look_up`, after [`EVIDENCE_TAG`]: the run of the
/// resource it looked at and the operations it dates. The answer before it reads as ever. A provider that has none
/// leaves it out, and the cause of a loss is then not known. One past [`OPERATIONS_KEPT`] or [`RUN_BYTES`] is not
/// read at all: the provider sends the newest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub incarnation: String,
    pub operations: Vec<Operation>,
}

/// It starts with no byte a truth value has, so it is never taken for the term that may follow a box that is up.
pub const EVIDENCE_TAG: &[u8] = b"seen";

impl Evidence {
    /// The evidence `tail` is, whole and within its bounds; anything else is none.
    pub(crate) fn read(tail: &[u8]) -> Option<Evidence> {
        let tail = tail.strip_prefix(EVIDENCE_TAG)?;
        let (evidence, rest) = postcard::take_from_bytes::<Evidence>(tail).ok()?;
        let mut runs = evidence
            .operations
            .iter()
            .filter_map(|op| op.incarnation.as_ref());
        let fits = rest.is_empty()
            && evidence.operations.len() <= OPERATIONS_KEPT
            && evidence.incarnation.len() <= RUN_BYTES
            && runs.all(|run| run.len() <= RUN_BYTES);
        fits.then_some(evidence)
    }
}

/// Since when nothing was told. `word` is the refusal's own, when there was one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationError {
    pub since: Moment,
    pub loss: Loss,
    pub word: Option<Name>,
}

/// What one look-up said of its box.
pub(crate) enum Said {
    Told(Option<Evidence>),
    Nothing { loss: Loss, word: Option<Name> },
}

impl Said {
    pub(crate) fn of(state: &RentState, tail: &[u8]) -> Said {
        match state {
            RentState::CannotTell => Said::Nothing {
                loss: Loss::CouldNotTell,
                word: None,
            },
            _ => Said::Told(Evidence::read(tail)),
        }
    }

    pub(crate) fn unanswered(word: Option<Name>) -> Said {
        Said::Nothing {
            loss: Loss::TransportInterruption,
            word,
        }
    }
}

/// The row of a box's look-ups.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct LookedUp {
    /// The last look-up that told what became of the box.
    told_at: Option<Moment>,
    /// `None` while the last look-up told.
    error: Option<OperationError>,
    incarnation: Option<String>,
    operations: Vec<Operation>,
}

impl LookedUp {
    fn after(mut self, said: Said, now: Moment) -> LookedUp {
        match said {
            Said::Told(evidence) => {
                self.told_at = Some(now);
                self.error = None;
                if let Some(evidence) = evidence {
                    self.incarnation = Some(evidence.incarnation);
                    self.operations.extend(evidence.operations);
                }
            }
            Said::Nothing { loss, word } => {
                let same = self.error.take().filter(|error| error.loss == loss);
                if same.is_none() {
                    self.operations.push(Operation {
                        at: now,
                        loss,
                        incarnation: self.incarnation.clone(),
                    });
                }
                let since = same.map_or(now, |error| error.since);
                self.error = Some(OperationError { since, loss, word });
            }
        }
        self.operations.sort();
        self.operations.dedup();
        // A line that comes and goes never pushes a named cause out.
        while self.operations.len() > OPERATIONS_KEPT {
            let blank = self
                .operations
                .iter()
                .position(|op| !op.loss.names_a_cause());
            self.operations.remove(blank.unwrap_or(0));
        }
        self
    }

    /// Every operation on the box, oldest first: those its provider dated, and those the vault's own row proves.
    /// `written`: when the box's row was last written.
    fn operations(&self, row: &BoxRow, written: Moment) -> Vec<Operation> {
        let mut all = self.operations.clone();
        let mut add = |at, loss| {
            all.push(Operation {
                at,
                loss,
                incarnation: self.incarnation.clone(),
            });
        };
        if let Some(at) = row.down_at.filter(|_| row.downs > 0) {
            add(at, Loss::OurSweep);
        }
        // A box whose create never left was never there to lose.
        let lost = row.state == BoxState::Lost
            || (row.state == BoxState::Gone && row.up_told == Some(true));
        // An older run's end explains nothing of this one's.
        let explained = all
            .iter()
            .any(|op| op.loss.names_a_cause() && op.incarnation == self.incarnation);
        if lost && !explained {
            all.push(Operation {
                at: self.told_at.unwrap_or(written),
                loss: Loss::CouldNotTell,
                incarnation: self.incarnation.clone(),
            });
        }
        all.sort();
        all.dedup();
        all
    }
}

/// The last sweep that showed a box, and the status the provider gave it there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swept {
    pub at: Moment,
    pub status: String,
}

/// The row of an account's sweeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct AccountRow {
    provider: Name,
    account: Id,
    whole_at: Option<Moment>,
    error: Option<OperationError>,
}

/// What a carrier may say was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Refused {
    Disk,
    Start,
}

impl Refused {
    /// The reason, in the word an order that waits and a rent that is refused both carry.
    pub fn word(self) -> Name {
        match self {
            Refused::Disk => DISK_REFUSAL,
            Refused::Start => START_OUTAGE,
        }
    }
}

/// True for the two words of a cooldown.
pub fn is_cooldown_word(word: &Name) -> bool {
    [DISK_REFUSAL, START_OUTAGE].contains(word)
}

/// What the carrier of `order` saw at attempt `n`. It names no machine: the attempt's placement does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusalSeen {
    pub order: Id,
    pub n: u16,
    pub refused: Refused,
    pub hold_until: Moment,
}

/// No work goes to `machine`, and no box is rented under `account`, before `hold_until`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cooldown {
    pub machine: Id,
    pub refused: Refused,
    /// The provider and the account of the rented box the machine is, by the provider's own word. `None` while no
    /// provider named the machine: it is held then, and no account is.
    pub account: Option<(Name, Id)>,
    pub seen_at: Moment,
    pub hold_until: Moment,
}

impl Cooldown {
    fn is_live(&self, now: Moment) -> bool {
        now < self.hold_until
    }

    /// This record after the one that stands. While that one is live no later word ends it sooner.
    fn after(self, stands: Option<Cooldown>) -> Cooldown {
        match stands.filter(|stands| stands.is_live(self.seen_at)) {
            Some(stands) => Cooldown {
                hold_until: self.hold_until.max(stands.hold_until),
                account: self.account.or(stands.account),
                ..self
            },
            None => self,
        }
    }
}

/// The input of `gpu.box.history`. Operations before `since` are left out. `limit` counts the boxes of one page,
/// known and unknown together: at least 1 and at most 256, whatever it says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryAsk {
    pub since: Option<Moment>,
    pub offset: u32,
    pub limit: u32,
}

/// One box a row of the vault knows. A state is the last one known: `age_ms` and `operation_error` say how much it
/// is worth now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxSeen {
    pub key: Id,
    pub resource: Option<String>,
    pub incarnation: Option<String>,
    pub machine: Option<Id>,
    pub state: BoxState,
    pub keep_until: Option<Moment>,
    /// The last time a look-up or a sweep told of the box.
    pub last_success: Option<Moment>,
    pub age_ms: Option<u64>,
    pub operation_error: Option<OperationError>,
    pub swept: Option<Swept>,
    pub operations: Vec<Operation>,
    /// The box's machine drained itself and nobody cleared it. It has no end of its own: it is no cooldown. `None`
    /// as well while the machine is not known.
    pub drained_since: Option<Moment>,
}

/// One account, with its own success and its own error: none of it depends on another account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSeen {
    pub provider: Name,
    pub account: Id,
    /// The Owner names a paying line for it. One he no longer names is shown while the vault knows a box there.
    pub enabled: bool,
    /// Its last whole sweep that is known here.
    pub last_success: Option<Moment>,
    pub age_ms: Option<u64>,
    /// Since when no sweep of it was whole.
    pub operation_error: Option<OperationError>,
    pub boxes: Vec<BoxSeen>,
    /// The cooldowns in force that keep new boxes from being rented under it.
    pub held: Vec<Cooldown>,
    /// Boxes its sweep showed that no row knows. They are shown and never taken for the vault's.
    pub unknown: Vec<UnknownBoxSeen>,
}

/// The answer of `gpu.box.history`: every account in reach, and of their boxes the ones of this page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxPage {
    pub at: Moment,
    pub accounts: Vec<AccountSeen>,
    /// The `offset` of the next page, while there is one.
    pub next: Option<u32>,
}

pub(crate) fn walk(w: &mut impl core_pack_api::FormWalker) {
    w.form::<HistoryAsk>(HISTORY_FORM);
    w.form::<BoxPage>(PAGE_FORM);
    w.form::<RefusalSeen>(REFUSAL_FORM);
    w.form::<Cooldown>(COOLDOWN_FORM);
}

pub(crate) fn declare(d: &mut Declaration) {
    d.kinds
        .iter_mut()
        .find(|kind| kind.name == kinds::BOX)
        .expect("box kind")
        .erased_with
        .push(SEEN);
    let tables = [SEEN, ACCOUNT, COOLDOWN];
    d.kinds
        .extend(tables.map(|name| KindDecl::new(name.clone(), name, Shape::Table)));
    d.verbs.extend([
        VerbDecl::read(HISTORY, HISTORY_FORM, PAGE_FORM),
        VerbDecl::write(
            REFUSAL,
            REFUSAL_FORM,
            COOLDOWN_FORM,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::ROWS],
        ),
    ]);
    d.direct_only.push(REFUSAL);
    d.words.error_words.extend([DISK_REFUSAL, START_OUTAGE]);
}

pub(crate) fn call(name: &Name, c: &Call) -> Option<Result<Answer, Refusal>> {
    match name {
        n if n == &HISTORY => Some(box_history(c)),
        n if n == &REFUSAL => Some(refusal_seen(c)),
        _ => None,
    }
}

/// Keeps what a look-up of the placing loop said, beside its box. The box's own row is not written for it: a held
/// request to take the box down is bound to that row.
pub(crate) fn looked_up(c: &Call, batch: Batch, id: Id, said: Said) -> Result<Batch, Refusal> {
    let key = part(SEEN, id, LOOK_UPS);
    let before: LookedUp = c.row(&key).unwrap_or_default();
    let after = before.clone().after(said, c.cx.at);
    if after == before {
        return Ok(batch);
    }
    let draft = c.draft_beside(&RowKey::by_id(kinds::BOX, id), key, &after)?;
    Ok(c.put_as_read(batch, draft))
}

/// Keeps what one report of a sweep said: whether its account was read whole, and the status of each box a row
/// knows by the same provider, account, key and resource. `known`: the boxes of the vault's rows by their label.
/// It makes no box the vault's: one that no row knows is left to the report's own rule.
pub(crate) fn swept(
    c: &Call,
    provider: &Name,
    account: Id,
    whole: bool,
    boxes: &[ReportedBox],
    known: &BTreeMap<String, Id>,
) -> Result<Batch, Refusal> {
    let now = c.cx.at;
    let key = part(ACCOUNT, account, &encode(&(c.cx.place, provider)));
    let before: Option<AccountRow> = c.row(&key);
    let last_whole = before.as_ref().and_then(|row| row.whole_at);
    let failed = before.as_ref().and_then(|row| row.error.as_ref());
    let error = OperationError {
        since: failed.map_or(now, |error| error.since),
        loss: Loss::CouldNotTell,
        word: None,
    };
    let after = AccountRow {
        provider: provider.clone(),
        account,
        whole_at: if whole { Some(now) } else { last_whole },
        error: (!whole).then_some(error),
    };
    let mut batch = Batch::new();
    if before.as_ref() != Some(&after) {
        batch = c.put_as_read(batch, c.draft(key, &after)?);
    }
    let mut done = BTreeSet::new();
    for shown in boxes {
        let Some(&id) = known.get(&shown.key_label) else {
            continue;
        };
        let its_row = RowKey::by_id(kinds::BOX, id);
        let Some(row) = c.row::<BoxRow>(&its_row) else {
            continue;
        };
        let is_it = row.provider == *provider
            && row.account == account
            && row.resource.is_none_or(|own| own == shown.resource);
        if is_it && done.insert(id) {
            let status = shown.status.clone();
            let seen = Swept { at: now, status };
            let draft = c.draft_beside(&its_row, part(SEEN, id, SWEEPS), &seen)?;
            batch = c.put_as_read(batch, draft);
        }
    }
    Ok(batch)
}

/// Holds the machine an order's carrier spoke of. The caller has proved the carrier, `machine` and `account` from
/// the vault's own rows; `from` is the moment the assignment was last in force, so a carrier whose attempt is long
/// over holds nothing.
pub(crate) fn hold(
    c: &Call,
    machine: Id,
    account: Option<(Name, Id)>,
    from: Moment,
    seen: &RefusalSeen,
) -> Result<Answer, Refusal> {
    let latest = from.0.saturating_add(HOLD_MOST_MS);
    if seen.hold_until <= c.cx.at || seen.hold_until.0 > latest {
        return Err(refuse(
            words::INPUT_UNREADABLE,
            format!("a hold ends after this moment and no later than {latest}"),
        ));
    }
    let key = part(COOLDOWN, machine, &encode(&(c.cx.place, seen.refused)));
    let held = Cooldown {
        machine,
        refused: seen.refused,
        account,
        seen_at: c.cx.at,
        hold_until: seen.hold_until,
    }
    .after(c.row(&key));
    let batch = c.put_as_read(Batch::new(), c.draft(key, &held)?);
    Ok(Answer {
        batch,
        ..answer(&held)
    })
}

/// The rows of a table under a key's start, at whichever place of the vault they lie. `Call::rows` cuts them to the
/// place of the call.
fn everywhere<T: Serialize + DeserializeOwned>(c: &Call, table: &Name, prefix: &[u8]) -> Vec<T> {
    let rows = c.view.scan(table, prefix).into_iter();
    rows.filter_map(|(_, row)| row.read_in_form().ok())
        .collect()
}

/// The cooldowns in force under a key's start. A machine is held for every order, whichever place its carrier spoke
/// from.
fn in_force(c: &Call, prefix: &[u8]) -> Vec<Cooldown> {
    let mut held: Vec<Cooldown> = everywhere(c, &COOLDOWN, prefix);
    held.retain(|held| held.is_live(c.cx.at));
    held
}

/// Why no work goes to `machine` for now, each reason with the moment it ends.
pub(crate) fn blockers(c: &Call, machine: Id) -> Vec<Blocker> {
    let held = in_force(c, &part(COOLDOWN, machine, &[]).key);
    let of = |refused| {
        let ends = held.iter().filter(|held| held.refused == refused);
        let last = ends.map(|held| held.hold_until).max()?;
        Some(Blocker {
            clears_at: Some(last),
            ..blocker::because(refused.word(), Some(machine))
        })
    };
    [Refused::Disk, Refused::Start]
        .into_iter()
        .filter_map(of)
        .collect()
}

/// The cooldowns in force that a box of this account was held by, the one that ends last at the end.
pub(crate) fn of_account(c: &Call, provider: &Name, account: Id) -> Vec<Cooldown> {
    let mut held = in_force(c, &[]);
    held.retain(|held| matches!(&held.account, Some((p, a)) if p == provider && *a == account));
    held.sort_by_key(|held| (held.hold_until, held.machine, held.refused));
    held
}

/// The accounts the Owner's Setting names a paying line for.
fn enabled(c: &Call) -> BTreeSet<(Name, Id)> {
    let entries = c.setting(&keys::RENT_ACCOUNTS).and_then(Value::as_map);
    let named = |(entry, lines): (&String, &Value)| {
        let (provider, account) = entry.rsplit_once('/')?;
        let account = hex::decode::<33>(account).and_then(|stored| Id::from_stored(&stored))?;
        let pays = lines.as_list().is_some_and(|lines| !lines.is_empty());
        pays.then_some((Name::parse(provider).ok()?, account))
    };
    entries.into_iter().flatten().filter_map(named).collect()
}

/// A drain that began and that no later clear took back, by the rule of `fit`.
fn latched(offer: &OfferRow) -> Option<Moment> {
    let since = offer.facts.drained_since?;
    let cleared = offer
        .drain_cleared_at
        .is_some_and(|cleared| since < cleared);
    (!cleared).then_some(since)
}

fn age(now: Moment, at: Option<Moment>) -> Option<u64> {
    at.map(|at| now.0.saturating_sub(at.0))
}

fn joined(c: &Call, key: Id, row: BoxRow, keep_until: Option<Moment>, ask: &HistoryAsk) -> BoxSeen {
    let written = c.view.get(&RowKey::by_id(kinds::BOX, key));
    let written = written.map_or(c.cx.at, |row| row.stamp.when);
    let told: LookedUp = c.row(&part(SEEN, key, LOOK_UPS)).unwrap_or_default();
    let swept: Option<Swept> = c.row(&part(SEEN, key, SWEEPS));
    let last_success = told.told_at.max(swept.as_ref().map(|swept| swept.at));
    let mut operations = told.operations(&row, written);
    operations.retain(|op| ask.since.is_none_or(|since| op.at >= since));
    let offer = row.machine.and_then(|machine| c.offer(machine));
    BoxSeen {
        key,
        resource: row.resource,
        incarnation: told.incarnation,
        machine: row.machine,
        state: row.state,
        keep_until,
        last_success,
        age_ms: age(c.cx.at, last_success),
        operation_error: told.error,
        swept,
        operations,
        drained_since: offer.as_ref().and_then(latched),
    }
}

impl AccountSeen {
    /// The account before its boxes are filled in. `sweeps`: what each place it is swept from keeps of them.
    fn of(c: &Call, of: &(Name, Id), enabled: bool, sweeps: Vec<&AccountRow>) -> AccountSeen {
        let last_success = sweeps.iter().filter_map(|row| row.whole_at).max();
        let errors = sweeps.iter().filter_map(|row| row.error.clone());
        AccountSeen {
            provider: of.0.clone(),
            account: of.1,
            enabled,
            last_success,
            age_ms: age(c.cx.at, last_success),
            operation_error: errors.max_by_key(|error| error.since),
            boxes: Vec::new(),
            held: of_account(c, &of.0, of.1),
            unknown: Vec::new(),
        }
    }
}

enum Shown {
    Known(BoxRow),
    Unknown(UnknownBoxRow),
}

/// `gpu.box.history`: the boxes inside the place of the call, by their account. `kept_until`: until when the vault
/// keeps a box for the outputs of its attempt.
pub(crate) fn history(
    c: &Call,
    kept_until: impl Fn(&BoxRow) -> Option<Moment>,
) -> Result<Answer, Refusal> {
    let ask: HistoryAsk = c.args()?;
    let now = c.cx.at;
    let known = c.rows::<BoxRow>(&kinds::BOX, &[]).into_iter();
    let unknown = c
        .rows::<UnknownBoxRow>(&kinds::UNKNOWN_BOX, &[])
        .into_iter();
    let unknown = unknown.filter(|(_, row)| row.state != UnknownBoxState::Gone);
    let mut boxes = Vec::new();
    for (key, row) in known {
        let of = (row.provider.clone(), row.account);
        boxes.extend(Id::from_stored(&key).map(|id| ((of, false, id), Shown::Known(row))));
    }
    for (key, row) in unknown {
        let of = (row.provider.clone(), row.account);
        boxes.extend(Id::from_stored(&key).map(|id| ((of, true, id), Shown::Unknown(row))));
    }
    boxes.sort_by(|(a, _), (b, _)| a.cmp(b));

    let enabled = enabled(c);
    let mut of: BTreeSet<(Name, Id)> = boxes.iter().map(|((of, ..), _)| of.clone()).collect();
    // An account with no box in reach says something of the vault as a whole: only its Owner is told of it.
    if !c.core.called_by_a_body() && c.cx.actor_is_owner(&c.core.owners()?) {
        of.extend(enabled.iter().cloned());
    }
    // A sweep is recorded at its account's own place, which may be wider than the place of a box and of this call.
    // Its error is said of every account that is shown, wherever one asks.
    let sweeps: Vec<AccountRow> = everywhere(c, &ACCOUNT, &[]);
    let seen = |of: (Name, Id)| {
        let named = enabled.contains(&of);
        let its = sweeps
            .iter()
            .filter(|row| row.provider == of.0 && row.account == of.1);
        let account = AccountSeen::of(c, &of, named, its.collect());
        (of, account)
    };
    let mut accounts: BTreeMap<(Name, Id), AccountSeen> = of.into_iter().map(seen).collect();

    let end = ask.offset.saturating_add(ask.limit.clamp(1, PAGE_MOST));
    let next = (boxes.len() > end as usize).then_some(end);
    let page = boxes
        .into_iter()
        .take(end as usize)
        .skip(ask.offset as usize);
    for ((of, _, id), shown) in page {
        let Some(account) = accounts.get_mut(&of) else {
            continue;
        };
        match shown {
            Shown::Known(row) => {
                let keep_until = kept_until(&row);
                account.boxes.push(joined(c, id, row, keep_until, &ask));
            }
            Shown::Unknown(row) => account.unknown.push(UnknownBoxSeen { unknown: id, row }),
        }
    }
    Ok(answer(&BoxPage {
        at: now,
        accounts: accounts.into_values().collect(),
        next,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    const LOSSES: [Loss; 7] = [
        Loss::Preemption,
        Loss::OurSweep,
        Loss::OtherStop,
        Loss::Delete,
        Loss::SelfShutdown,
        Loss::TransportInterruption,
        Loss::CouldNotTell,
    ];

    fn id(text: &str) -> Id {
        Id::of(Purpose::new("gpu.test_boxes"), &[text.as_bytes()])
    }

    fn record(at: u64, until: u64) -> Cooldown {
        Cooldown {
            machine: id("machine"),
            refused: Refused::Disk,
            account: None,
            seen_at: Moment(at),
            hold_until: Moment(until),
        }
    }

    fn operation(at: u64, loss: Loss, run: &str) -> Operation {
        Operation {
            at: Moment(at),
            loss,
            incarnation: Some(run.into()),
        }
    }

    fn some_evidence() -> impl Strategy<Value = Evidence> {
        let one = (
            0u64..100,
            prop::sample::select(LOSSES.to_vec()),
            "[a-c]{1,3}",
        );
        let operations = prop::collection::vec(one, 0..5);
        ("[a-c]{0,3}", operations).prop_map(|(incarnation, operations)| {
            let operations = operations.into_iter();
            let operations = operations.map(|(at, loss, run)| operation(at, loss, &run));
            Evidence {
                incarnation,
                operations: operations.collect(),
            }
        })
    }

    fn tail(evidence: &Evidence) -> Vec<u8> {
        [EVIDENCE_TAG.to_vec(), encode(evidence)].concat()
    }

    fn lost_box() -> BoxRow {
        BoxRow {
            provider: Name::new("some-provider"),
            account: id("account"),
            line: id("line"),
            order: id("order"),
            n: 1,
            state: BoxState::Lost,
            resource: None,
            machine: None,
            ends_at: Moment(1_000),
            keep_until: None,
            rate: 1,
            quote: 1,
            hold: None,
            up_told: Some(true),
            let_go_owed: false,
            rented_at: None,
            downs: 0,
            down_at: None,
        }
    }

    proptest! {
        /// The law of a cooldown. While one is live it ends at the latest moment any carrier gave, never sooner,
        /// and never later than one of them said.
        #[test]
        fn a_live_cooldown_ends_at_the_latest_moment_said_and_never_sooner(
            steps in prop::collection::vec((0u64..50, 1u64..200), 1..20),
        ) {
            let (mut now, mut ends) = (0, 0);
            let mut stands = None;
            for (wait, holds) in steps {
                now += wait;
                ends = if now < ends { ends.max(now + holds) } else { now + holds };
                let held = record(now, now + holds).after(stands);
                prop_assert_eq!(held.hold_until, Moment(ends));
                prop_assert!(held.is_live(Moment(ends - 1)) && !held.is_live(Moment(ends)));
                stands = Some(held);
            }
        }

        /// An answer cut anywhere, or with a byte too many, is no evidence: nothing is guessed from a part.
        #[test]
        fn evidence_is_read_whole_or_not_at_all(
            evidence in some_evidence(),
            cut in any::<prop::sample::Index>(),
        ) {
            let whole = tail(&evidence);
            prop_assert_eq!(Evidence::read(&whole[..cut.index(whole.len())]), None);
            prop_assert_eq!(Evidence::read(&[whole.clone(), vec![0]].concat()), None);
            prop_assert_eq!(Evidence::read(&whole), Some(evidence));
        }

        /// The last success is the last look-up that told, an error dates from the first of its unbroken run, and
        /// a line that comes and goes never pushes out the cause a provider named.
        #[test]
        fn silence_is_dated_from_its_start_and_never_hides_a_named_cause(
            said in prop::collection::vec(prop::sample::select(vec![0u8, 1, 2]), 1..90),
        ) {
            let named = operation(0, Loss::Preemption, "first");
            let first = Evidence {
                incarnation: "first".into(),
                operations: vec![named.clone()],
            };
            let mut row = LookedUp::default().after(Said::Told(Some(first)), Moment(0));
            let (mut told, mut since, mut before) = (0, 0, 0);
            for (at, what) in (1u64..).zip(said) {
                let now = Moment(at);
                row = row.after(match what {
                    0 => Said::Told(None),
                    1 => Said::unanswered(None),
                    _ => Said::of(&RentState::CannotTell, &[]),
                }, now);
                if what == 0 {
                    told = at;
                } else if what != before {
                    since = at;
                }
                before = what;
                prop_assert_eq!(row.told_at, Some(Moment(told)));
                let error = row.error.as_ref().map(|error| (error.since, error.loss));
                let expected = match what {
                    0 => None,
                    1 => Some((Moment(since), Loss::TransportInterruption)),
                    _ => Some((Moment(since), Loss::CouldNotTell)),
                };
                prop_assert_eq!(error, expected);
                prop_assert!(row.operations.len() <= OPERATIONS_KEPT);
                prop_assert!(row.operations.contains(&named));
            }
        }

        /// A lost box always has a word for why, and it is "could not tell" exactly when no cause is named for the
        /// run that was lost.
        #[test]
        fn a_lost_box_is_unexplained_unless_its_own_run_has_a_cause(evidence in some_evidence()) {
            let run = Some(evidence.incarnation.clone());
            let its_own = |op: &&Operation| op.incarnation == run;
            let named = evidence.operations.iter().filter(its_own);
            let named = named.filter(|op| op.loss.names_a_cause()).count() > 0;
            let told = Said::of(&RentState::TakenAway, &tail(&evidence));
            let row = LookedUp::default().after(told, Moment(500));
            let shown = row.operations(&lost_box(), Moment(600));
            let blank = Operation {
                at: Moment(500),
                loss: Loss::CouldNotTell,
                incarnation: run,
            };
            prop_assert_eq!(shown.contains(&blank), !named);
        }
    }
}
