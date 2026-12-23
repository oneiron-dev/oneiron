//! Notes on runs, and the one history that joins them with the facts, the measurements and the receipts the pack keeps
//! anyway. A note is a row beside its order: it ends no run, reports no result, takes no report as read and wakes
//! no one. The history only reads.

use super::super::body::{self, Call, answer, encode, numbered, part, parted, refuse};
use super::measured::{MEASURED, Measured, SAMPLE_PERIOD, SAMPLE_PERIOD_MS, SAMPLED, covered};
use crate::forms::{
    AttemptPhase, AttemptRow, CallerKey, End, OrderRow, OrderState, OrderStateRow, PlacementRow,
    WaitEvent, WaitStart, WorkloadRow,
};
use crate::{effects, fit, kinds, pin, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Expected, KindDecl, RowKey, Shape};
use core_pack_api::{Answer, Declaration, Undo, VerbDecl};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeMap;

pub const NOTE: Name = Name::new("gpu.order.note");
pub const HISTORY: Name = Name::new("gpu.order.history");
/// The notes of an order (`<order>/<note>`), written once each.
pub const NOTES: Name = Name::new("gpu.order_note");
/// The author already used this replay id for another note of the order.
pub const NOTE_CONFLICT: Name = Name::new("gpu.note_conflict");
/// The most bytes of a note's text. Not set by default: a note is as long as its author makes it.
pub const NOTE_MAX_BYTES: Name = Name::new("gpu.order.note_max_bytes");

/// How many entries a page holds when the caller names no count.
pub const LOCAL_COUNT: u32 = 20;
pub const MERGED_COUNT: u32 = 30;

const NOTE_FORM: Name = Name::new("gpu.form.order_note");
const NOTE_REF_FORM: Name = Name::new("gpu.form.order_note_ref");
const ASK_FORM: Name = Name::new("gpu.form.order_history_ask");
const PAGE_FORM: Name = Name::new("gpu.form.order_history");
/// A note's id: from its order, its author and the author's replay id.
const NOTE_ID: Purpose = Purpose::new("gpu.order_note");

pub(super) fn walk(w: &mut impl core_pack_api::FormWalker) {
    w.form::<NoteArgs>(NOTE_FORM);
    w.form::<NoteRef>(NOTE_REF_FORM);
    w.form::<HistoryAsk>(ASK_FORM);
    w.form::<HistoryPage>(PAGE_FORM);
}

/// Both verbs are in no role preset: a Grant that names them gives them.
pub(super) fn declare(d: &mut Declaration) {
    d.verbs.extend([
        VerbDecl::read(HISTORY, ASK_FORM, PAGE_FORM)
            .calling(
                core_pack_api::gate_facts::PORT,
                core_pack_api::gate_facts::HOME_IDENTITY,
            )
            .calling(crate::ports::TALK_ROOM, crate::ports::TALK_ROOM_STANDING),
        VerbDecl::write(
            NOTE,
            NOTE_FORM,
            NOTE_REF_FORM,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::ROWS],
        )
        .calling(crate::ports::TALK_ROOM, crate::ports::TALK_ROOM_STANDING),
    ]);
    d.kinds.extend(
        [NOTES, MEASURED, SAMPLED].map(|name| KindDecl::new(name.clone(), name, Shape::Table)),
    );
    d.kinds
        .iter_mut()
        .find(|kind| kind.name == kinds::ORDER)
        .expect("order kind")
        .erased_with
        .extend([NOTES, MEASURED]);
    d.words
        .purposes
        .push(Name::parse(NOTE_ID.as_str()).expect("a purpose of the pack is a name"));
    d.words.error_words.push(NOTE_CONFLICT);
    let period = Value::Int(SAMPLE_PERIOD);
    d.keys.push(
        KeyDecl::new(
            SAMPLE_PERIOD_MS,
            period.clone(),
            period,
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Machine]),
    );
    d.keys.push(
        KeyDecl::new(
            NOTE_MAX_BYTES,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int),
    );
}

pub(super) fn call(name: &Name, c: &Call) -> Option<Result<Answer, Refusal>> {
    match name {
        n if n == &NOTE => Some(note(c)),
        n if n == &HISTORY => Some(read(c)),
        _ => None,
    }
}

// ---- Notes ----

/// What a note tells of its run. Neither is an end: how a run ended is its machine's word (`End`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteAbout {
    Progress,
    Outcome,
}

/// The input of `gpu.order.note`. It has no field for an author or a time: both are the Gate's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteArgs {
    pub order: Id,
    /// One attempt of the order; `None`: the order as a whole.
    pub attempt: Option<u16>,
    pub about: NoteAbout,
    pub text: String,
    /// The author's own id of this note: told again under it, the note stands once.
    pub replay: Id,
}

/// The answer of `gpu.order.note`. The answer of a write is kept, so it holds no word of the note.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRef {
    pub note: Id,
}

/// A `gpu.order_note` row. Written once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRow {
    /// The proved caller of the act that wrote it.
    pub author: Holder,
    pub attempt: Option<u16>,
    pub about: NoteAbout,
    pub text: String,
    pub at: Moment,
    pub replay: Id,
}

/// `gpu.order.note`: one row beside an order the caller is shown, and nothing else.
pub(crate) fn note(c: &Call) -> Result<Answer, Refusal> {
    let NoteArgs {
        order,
        attempt,
        about,
        text,
        replay,
    } = c.args()?;
    let beside = RowKey::by_id(kinds::ORDER, order);
    if c.row::<OrderRow>(&beside).is_none() || !body::can_access_bound(c, order)? {
        let why = "no order of this id is placed here";
        return Err(refuse(words::NO_SUCH_ORDER, why));
    }
    let placed = |n| c.row::<PlacementRow>(&numbered(kinds::PLACEMENT, order, n));
    if attempt.is_some_and(|n| placed(n).is_none()) {
        let why = "no attempt of this number is placed here";
        return Err(refuse(words::NO_SUCH_ATTEMPT, why));
    }
    if text.trim().is_empty() {
        return Err(refuse(words::INPUT_UNREADABLE, "a note holds some text"));
    }
    let (most, bytes) = (c.setting_int(&NOTE_MAX_BYTES, i64::MAX), text.len());
    if bytes as u64 > most {
        let why = format!("the note has {bytes} bytes; {NOTE_MAX_BYTES} in force is {most}");
        return Err(refuse(words::INPUT_UNREADABLE, why));
    }
    let author = c.cx.actor;
    let id = Id::of(
        NOTE_ID,
        &[order.as_bytes(), &encode(&author), replay.as_bytes()],
    );
    let row = NoteRow {
        author,
        attempt,
        about,
        text,
        at: c.cx.at,
        replay,
    };
    let key = part(NOTES, order, &id.to_stored());
    let mut done = answer(&NoteRef { note: id });
    match c.view.get(&key) {
        None => {
            let draft = c.draft_beside(&beside, key, &row)?;
            let batch = Batch::new().expect(beside, Expected::Present);
            done.batch = c.put_as_read(batch, draft);
            Ok(done)
        }
        Some(standing) => match standing.read_in_form::<NoteRow>() {
            // The first telling's time stands.
            Ok(before)
                if (NoteRow {
                    at: before.at,
                    ..row
                }) == before =>
            {
                Ok(done)
            }
            _ => Err(refuse(
                NOTE_CONFLICT,
                "another note of yours stands under this replay id: a new note takes a new one",
            )),
        },
    }
}

// ---- The history ----

/// Whose runs a history tells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistoryOf {
    /// What this machine ran, and the notes on it.
    #[default]
    Local,
    /// What every machine ran, as far as its rows are here, and the orders no machine has yet.
    Merged,
}

/// The input of `gpu.order.history`. `key` and `who` choose among what the caller is shown before a page is cut.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryAsk {
    #[serde(default)]
    pub of: HistoryOf,
    /// The key an order was placed under at the place of this call: the caller's own, or that of `who`.
    pub key: Option<CallerKey>,
    /// Only what this one did: the runs of the orders they placed, or of the one under their `key` whoever placed it
    /// for them, and the notes they wrote.
    pub who: Option<Id>,
    /// `None`: 20 of this machine, 30 merged.
    pub count: Option<u32>,
    /// `HistoryPage::next` of the page before.
    pub after: Option<HistoryAt>,
}

/// A place in the history. None of its parts changes once the event stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryAt {
    pub at: Moment,
    /// The machine of a run or of a note on it; of a note on a whole order, the one it was written on. `None`: no
    /// machine has the order yet.
    pub machine: Option<Id>,
    pub order: Id,
    /// `None`: the order as a whole.
    pub attempt: Option<u16>,
    /// A run's is the key its machine knows it by, a note's its own id, an order's with no run the order's.
    pub event: Id,
}

type Rank = (Reverse<Moment>, Option<Id>, Id, Option<u16>, Id);

impl HistoryAt {
    /// The newest first; of one moment, by machine, order, attempt and event.
    fn rank(&self) -> Rank {
        (
            Reverse(self.at),
            self.machine,
            self.order,
            self.attempt,
            self.event,
        )
    }
}

/// One page. An entry, a source or a next page is told only of what the caller is shown and asked for: of anything
/// else the page says nothing, not even that something was left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPage {
    pub entries: Vec<HistoryEntry>,
    /// Where the next page begins after; `None`: nothing more is shown.
    pub next: Option<HistoryAt>,
    /// The machines this history draws on: all of them for the Owner, else those of the caller's own entries.
    pub sources: Vec<HistorySource>,
    /// What the query's key names here; `None`: it named none.
    pub key: Option<KeySeen>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistorySource {
    pub machine: Id,
    /// Its rows are here up to this moment; `None`: it was never heard.
    pub heard_at: Option<Moment>,
    pub state: SourceState,
}

/// How whole one machine's part is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceState {
    Whole,
    /// Not heard for longer than `gpu.offer.stale_after_ms`: what it ran since is not here yet.
    Partial,
    /// Rows of a run of it that stood are gone, and nothing brings them back.
    Lost,
}

/// What a key names. A key of an order the caller is not shown is an absent one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeySeen {
    Found,
    Absent,
    /// An order was placed under it, and the order's own row is gone.
    Lost,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub at: HistoryAt,
    /// Who placed the order of a run, or wrote the note: the proved caller of that act.
    pub who: Id,
    pub what: HistoryWhat,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistoryWhat {
    Run(Box<RunSeen>),
    Note(NoteSeen),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSeen {
    pub about: NoteAbout,
    pub text: String,
    pub author: Holder,
    pub receipt: Id,
}

/// Whether the rows of a run are all here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunRecord {
    Kept,
    /// Its machine has not told of it yet, or no machine has the order yet.
    Awaited,
    /// Another row proves that a row of it stood, and that row is gone or does not read.
    Lost,
}

/// One run, joined from the rows of its order; or an order that never had one, which has neither machine nor end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSeen {
    pub record: RunRecord,
    pub ordered_at: Moment,
    pub placed_at: Option<Moment>,
    /// When its launch was asked; `None`: none was.
    pub started_at: Option<Moment>,
    pub phase: Option<AttemptPhase>,
    /// Its cause, its exit and how long it ran, as its machine stated them. No note and no sample changes it.
    pub end: Option<End>,
    /// The waits that crossed before it began, as `gpu.order.read` shows them to this caller.
    pub waits: Vec<WaitEvent>,
    /// Where the order stands now, with the reasons it waits for.
    pub state: Option<OrderState>,
    pub retry: RunRetry,
    pub pins: RunPins,
    pub devices: Vec<String>,
    /// `None`: its machine measured nothing of it.
    pub measured: Option<Measured>,
    /// How much of the run's time the measurement stands for; `None` until the run has an end and ran at all.
    pub covered_permille: Option<u16>,
    pub receipts: RunReceipts,
}

/// What followed the run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRetry {
    /// The attempt that was placed after it.
    pub next: Option<u16>,
    /// The order is tried again, not before this moment.
    pub not_before: Option<Moment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunPins {
    /// The workload the order named: its pin at the place it was pinned at.
    pub workload: Id,
    /// The digest of the pin itself, the same at every place; `None`: the workload's row does not read here.
    pub pin: Option<Id>,
}

/// The receipts of the acts behind the run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunReceipts {
    pub ordered: Id,
    pub placed: Option<Id>,
    /// The last act that wrote the attempt: of an ended one, the act that brought its end.
    pub attempt: Option<Id>,
    pub measured: Option<Id>,
}

/// How far each machine was heard. A serving pass writes its machine's offer with the attempts it saw, so a row of an
/// attempt is here once an offer seen later is.
struct Heard {
    here: Id,
    now: Moment,
    window_ms: u64,
    offers: BTreeMap<Id, Moment>,
}

impl Heard {
    fn at(&self, machine: Id) -> Option<Moment> {
        if machine == self.here {
            return Some(self.now);
        }
        self.offers.get(&machine).copied()
    }

    fn lately(&self, machine: Id) -> bool {
        self.at(machine)
            .is_some_and(|at| !fit::window_passed(at, self.now, self.window_ms))
    }
}

/// An event the caller is shown, before the facts around it are joined.
struct Found {
    at: HistoryAt,
    who: Id,
    event: Event,
}

enum Event {
    /// Attempt `n`, or an order that has none.
    Run(Option<u16>, RunRecord),
    Note(NoteSeen),
}

/// One order the caller is shown, with the rows its runs are read from.
struct Order {
    id: Id,
    who: Id,
    receipt: Id,
    row: OrderRow,
    state: Option<OrderStateRow>,
    placements: BTreeMap<u16, PlacementRow>,
    attempts: BTreeMap<u16, AttemptRow>,
    /// The runs a serving machine saw begin.
    starts: BTreeMap<u16, WaitStart>,
    /// The highest number a row names: every number up to it was placed.
    last: u16,
}

/// The numbers a table keeps rows of the order under, whether or not each still reads.
fn numbers(c: &Call, table: Name, order: Id) -> Vec<u16> {
    let prefix = part(table.clone(), order, &[]).key;
    let rows = c.view.scan(&table, &prefix).into_iter();
    rows.filter_map(|(key, _)| Some(u16::from_be_bytes(parted(&key)?.1.try_into().ok()?)))
        .collect()
}

fn last_number(
    c: &Call,
    order: Id,
    state: Option<&OrderStateRow>,
    starts: &BTreeMap<u16, WaitStart>,
) -> u16 {
    let kept = [kinds::PLACEMENT, kinds::ATTEMPT].map(|table| numbers(c, table, order));
    let placed = state.and_then(|row| match row.state {
        OrderState::Placed { n } => Some(n),
        _ => None,
    });
    let named = kept.into_iter().flatten().chain(placed);
    named.chain(starts.keys().copied()).max().unwrap_or(0)
}

impl Order {
    fn read(c: &Call, id: Id) -> Option<Order> {
        let key = RowKey::by_id(kinds::ORDER, id);
        let row = c.row::<OrderRow>(&key)?;
        let stamp = c.view.get(&key)?.stamp;
        let state = body::visible_state(c, id);
        let starts = body::proved_starts(c, id);
        Some(Order {
            id,
            who: stamp.who,
            receipt: stamp.basis,
            row,
            last: last_number(c, id, state.as_ref(), &starts),
            state,
            placements: c.placements(id).into_iter().collect(),
            attempts: c.attempts(id).into_iter().collect(),
            starts,
        })
    }

    fn machine(&self, n: u16) -> Option<Id> {
        let placed = self.placements.get(&n).map(|row| row.machine);
        placed
            .or_else(|| self.attempts.get(&n).map(|row| row.machine))
            .or_else(|| self.starts.get(&n).map(|start| start.machine))
    }

    /// When run `n` was placed; when that is not here, the first later moment that is, and else the order's own.
    fn begun(&self, n: u16) -> Moment {
        let placed = self.placements.get(&n).map(|row| row.at);
        placed
            .or_else(|| self.attempts.get(&n).map(|row| row.started_at))
            .or_else(|| self.starts.get(&n).map(|start| start.at))
            .unwrap_or(self.row.placed_at)
    }

    fn is_closed(&self) -> bool {
        use OrderState::{Cancelled, Done, GivenUp};
        let state = self.state.as_ref().map(|row| &row.state);
        matches!(state, Some(Done | GivenUp { .. } | Cancelled))
    }

    /// Whether both rows of run `n` are here. A run that was seen to begin had an attempt, and so has a row that
    /// stands and does not read. An attempt also ended before a later one was placed and before its order closed; that
    /// row may still be on its way from a machine not heard lately, and is lost only when it was.
    fn record(&self, c: &Call, heard: &Heard, n: u16) -> RunRecord {
        let placed = self.placements.contains_key(&n);
        if placed && self.attempts.contains_key(&n) {
            return RunRecord::Kept;
        }
        let attempt = numbered(kinds::ATTEMPT, self.id, n);
        let stood = self.starts.contains_key(&n) || c.view.get(&attempt).is_some();
        let implied = !placed || n < self.last || self.is_closed();
        let told = self.machine(n).is_none_or(|on| heard.lately(on));
        if stood || (implied && told) {
            RunRecord::Lost
        } else {
            RunRecord::Awaited
        }
    }

    /// The record of an order that names no run: one that was cancelled or given up needs none, one that is done had
    /// one.
    fn record_without_a_run(&self) -> RunRecord {
        match self.state.as_ref().map(|row| &row.state) {
            Some(OrderState::Done) => RunRecord::Lost,
            Some(OrderState::Cancelled | OrderState::GivenUp { .. }) => RunRecord::Kept,
            _ => RunRecord::Awaited,
        }
    }

    fn runs(&self, c: &Call, heard: &Heard) -> Vec<Found> {
        let found = |n: Option<u16>, at: Moment, event: Id, record: RunRecord| Found {
            at: HistoryAt {
                at,
                machine: n.and_then(|n| self.machine(n)),
                order: self.id,
                attempt: n,
                event,
            },
            who: self.who,
            event: Event::Run(n, record),
        };
        if self.last == 0 {
            let record = self.record_without_a_run();
            return vec![found(None, self.row.placed_at, self.id, record)];
        }
        let runs = (1..=self.last).map(|n| {
            let key = body::attempt_key(self.id, n);
            found(Some(n), self.begun(n), key, self.record(c, heard, n))
        });
        runs.collect()
    }

    fn notes(&self, c: &Call) -> Vec<Found> {
        let prefix = part(NOTES, self.id, &[]).key;
        let rows = c.view.scan(&NOTES, &prefix).into_iter();
        let shown = rows.filter(|(_, row)| c.own || row.place.is_inside(&c.cx.place));
        let notes = shown.filter_map(|(key, row)| {
            let note: NoteRow = row.read_in_form().ok()?;
            let written_on = Some(row.stamp.machine);
            Some(Found {
                at: HistoryAt {
                    at: note.at,
                    machine: note.attempt.map_or(written_on, |n| self.machine(n)),
                    order: self.id,
                    attempt: note.attempt,
                    event: Id::from_stored(parted(&key)?.1)?,
                },
                who: note.author.id,
                event: Event::Note(NoteSeen {
                    about: note.about,
                    text: note.text,
                    author: note.author,
                    receipt: row.stamp.basis,
                }),
            })
        });
        notes.collect()
    }

    /// The waits of run `n`: a wait belongs to the first run that was not over when it crossed. A run whose end is not
    /// here was over when the next was placed.
    fn waits(&self, c: &Call, n: Option<u16>) -> Vec<WaitEvent> {
        let over = |n: u16| {
            let ended = self.attempts.get(&n).and_then(|row| {
                let ran = row.end.as_ref()?.occupied_ms;
                Some(Moment(row.started_at.0.saturating_add(ran)))
            });
            ended.or_else(|| self.placements.get(&(n + 1)).map(|row| row.at))
        };
        let run_at = |at: Moment| {
            (1..self.last)
                .find(|n| over(*n).is_none_or(|over| at < over))
                .unwrap_or(self.last)
        };
        let mut waits = body::waits_of(c, self.id);
        waits.retain(|wait| n.is_none_or(|n| run_at(wait.at) == n));
        waits
    }

    fn retry(&self, n: Option<u16>) -> RunRetry {
        let next = n.filter(|n| *n < self.last).map(|n| n + 1);
        let state = self.state.as_ref().filter(|_| !self.is_closed());
        RunRetry {
            next,
            not_before: state
                .filter(|_| n == Some(self.last))
                .and_then(|row| row.retry_not_before),
        }
    }

    fn seen(&self, c: &Call, n: Option<u16>, record: RunRecord) -> RunSeen {
        let attempt = n.and_then(|n| self.attempts.get(&n));
        let placement = n.and_then(|n| self.placements.get(&n));
        let measured = n.and_then(|n| c.row::<Measured>(&numbered(MEASURED, self.id, n)));
        let receipt = |table: Name| {
            let row = c.view.get(&numbered(table, self.id, n?))?;
            Some(row.stamp.basis)
        };
        let workload = self.row.workload;
        let pinned = c.row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, workload));
        let end = attempt.and_then(|row| row.end.clone());
        RunSeen {
            record,
            ordered_at: self.row.placed_at,
            placed_at: placement.map(|row| row.at),
            started_at: attempt
                .filter(|row| !row.launch_not_asked)
                .map(|row| row.started_at),
            phase: attempt.map(|row| row.phase),
            covered_permille: end
                .as_ref()
                .and_then(|end| covered(measured, end.occupied_ms)),
            end,
            waits: self.waits(c, n),
            state: self.state.as_ref().map(|row| row.state.clone()),
            retry: self.retry(n),
            pins: RunPins {
                workload,
                pin: pinned.map(|row| pin::digest(&row.pin)),
            },
            devices: placement.map_or_else(Vec::new, |row| row.devices.clone()),
            measured,
            receipts: RunReceipts {
                ordered: self.receipt,
                placed: receipt(kinds::PLACEMENT),
                attempt: receipt(kinds::ATTEMPT),
                measured: receipt(MEASURED),
            },
        }
    }
}

/// The orders the caller is shown: all of them, or the one the query's key names, with what that key names here.
fn asked_orders(
    c: &Call,
    ask: &HistoryAsk,
) -> Result<(BTreeMap<Id, Order>, Option<KeySeen>), Refusal> {
    let mut orders = BTreeMap::new();
    let Some(key) = &ask.key else {
        for (key, _) in c.rows::<OrderRow>(&kinds::ORDER, &[]) {
            if let Some(id) = Id::from_stored(&key)
                && body::can_access_bound(c, id)?
                && let Some(order) = Order::read(c, id)
            {
                orders.insert(id, order);
            }
        }
        return Ok((orders, None));
    };
    let id = body::order_id_by_key_of(c, ask.who.unwrap_or(c.cx.for_whom.id), key)?;
    if !body::can_access_bound(c, id)? {
        return Ok((orders, Some(KeySeen::Absent)));
    }
    if let Some(order) = Order::read(c, id) {
        orders.insert(id, order);
        return Ok((orders, Some(KeySeen::Found)));
    }
    // An erase takes these rows with their order: they stand alone only when the order's row was lost.
    let remains = [kinds::ORDER_STATE, kinds::PLACEMENT, kinds::ATTEMPT]
        .iter()
        .flat_map(|table| c.view.scan(table, &part(table.clone(), id, &[]).key))
        .any(|(_, row)| c.own || row.place.is_inside(&c.cx.place));
    let seen = if remains {
        KeySeen::Lost
    } else {
        KeySeen::Absent
    };
    Ok((orders, Some(seen)))
}

/// The machines behind `found`, and for the Owner's own call every machine the query could draw on.
fn sources(
    c: &Call,
    of: HistoryOf,
    heard: &Heard,
    found: &[Found],
) -> Result<Vec<HistorySource>, Refusal> {
    let mut lost: BTreeMap<Id, bool> = BTreeMap::new();
    if !c.core.called_by_a_body() && c.cx.actor_is_owner(&c.core.owners()?) {
        lost.insert(heard.here, false);
        if of == HistoryOf::Merged {
            lost.extend(heard.offers.keys().map(|machine| (*machine, false)));
        }
    }
    for one in found {
        if let Some(machine) = one.at.machine {
            let gone = matches!(one.event, Event::Run(_, RunRecord::Lost));
            *lost.entry(machine).or_default() |= gone;
        }
    }
    let source = |(machine, lost)| HistorySource {
        machine,
        heard_at: heard.at(machine),
        state: match (lost, heard.lately(machine)) {
            (true, _) => SourceState::Lost,
            (false, true) => SourceState::Whole,
            (false, false) => SourceState::Partial,
        },
    };
    Ok(lost.into_iter().map(source).collect())
}

/// The page after `after` of what is shown, and where the next one begins. `shown` holds no entry that is not the
/// caller's to see, so neither the page's length nor `next` can tell of one.
fn page(
    mut shown: Vec<Found>,
    after: Option<HistoryAt>,
    count: usize,
) -> (Vec<Found>, Option<HistoryAt>) {
    shown.retain(|one| after.is_none_or(|after| one.at.rank() > after.rank()));
    shown.sort_by_key(|one| one.at.rank());
    let more = shown.len() > count;
    shown.truncate(count);
    let next = shown.last().filter(|_| more).map(|one| one.at);
    (shown, next)
}

/// `gpu.order.history`: what the caller is shown, then what the query asks for, then the page, then the facts.
pub(crate) fn read(c: &Call) -> Result<Answer, Refusal> {
    let ask: HistoryAsk = c.args()?;
    let count = ask.count.unwrap_or(match ask.of {
        HistoryOf::Local => LOCAL_COUNT,
        HistoryOf::Merged => MERGED_COUNT,
    });
    if count == 0 {
        let why = "a page of the history holds at least 1 entry";
        return Err(refuse(words::INPUT_UNREADABLE, why));
    }
    let offers = c.offers().into_iter();
    let heard = Heard {
        here: body::home_identity(c)?.1,
        now: c.cx.at,
        window_ms: c.window_ms(),
        offers: offers.map(|(id, offer)| (id, offer.seen_at)).collect(),
    };
    let (orders, key) = asked_orders(c, &ask)?;
    let mut found: Vec<Found> = orders
        .values()
        .flat_map(|order| [order.runs(c, &heard), order.notes(c)])
        .flatten()
        .collect();
    found.retain(|one| {
        let theirs = ask.key.is_some() && matches!(one.event, Event::Run(..));
        (theirs || ask.who.is_none_or(|who| one.who == who))
            && (ask.of == HistoryOf::Merged || one.at.machine == Some(heard.here))
    });
    let sources = sources(c, ask.of, &heard, &found)?;
    let (found, next) = page(found, ask.after, count as usize);
    let entries = found.into_iter().map(|one| HistoryEntry {
        what: match one.event {
            Event::Note(note) => HistoryWhat::Note(note),
            Event::Run(n, record) => {
                HistoryWhat::Run(Box::new(orders[&one.at.order].seen(c, n, record)))
            }
        },
        at: one.at,
        who: one.who,
    });
    Ok(answer(&HistoryPage {
        entries: entries.collect(),
        next,
        sources,
        key,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn id(n: u8) -> Id {
        Id::of(Purpose::new("gpu.test_history"), &[&[n]])
    }

    fn found(at: HistoryAt) -> Found {
        Found {
            at,
            who: at.order,
            event: Event::Run(at.attempt, RunRecord::Kept),
        }
    }

    prop_compose! {
        fn events()(rows in prop::collection::btree_map(
            any::<u8>(),
            (0..4u64, prop::option::of(0..3u8), 0..3u8, prop::option::of(1..3u16)),
            0..40,
        )) -> Vec<HistoryAt> {
            let event = |(own, (at, machine, order, attempt)): (u8, (u64, Option<u8>, u8, _))| {
                let (machine, order) = (machine.map(id), id(order));
                HistoryAt { at: Moment(at), machine, order, attempt, event: id(own) }
            };
            rows.into_iter().map(event).collect()
        }
    }

    proptest! {
        /// Any walk of pages tells every shown event once, in the one order, however the rows came and however many
        /// events share a moment; and it ends without a page that says more is there when nothing is.
        #[test]
        fn pages_tell_each_shown_event_once_in_one_order(rows in events(), count in 1..9usize) {
            let mut told = Vec::new();
            let mut after = None;
            loop {
                let shown = rows.iter().rev().map(|at| found(*at)).collect();
                let (entries, next) = page(shown, after, count);
                prop_assert_eq!(next.is_some(), told.len() + entries.len() < rows.len());
                prop_assert!(next.is_none() || entries.len() == count);
                told.extend(entries.into_iter().map(|one| one.at));
                after = next;
                if after.is_none() {
                    break;
                }
            }
            let mut whole = rows;
            whole.sort_by(|a, b| {
                let ids = |at: &HistoryAt| (at.machine, at.order, at.attempt, at.event);
                b.at.cmp(&a.at).then_with(|| ids(a).cmp(&ids(b)))
            });
            prop_assert_eq!(told, whole);
        }
    }
}
