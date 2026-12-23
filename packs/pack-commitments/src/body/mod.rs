//! The compiled body: one module per group of entries (the writes, the jobs, the reads) and the parts they share
//! (the keys of the pack's rows, reading a promise back, the Settings in force).

pub(crate) mod jobs;
mod reads;
mod writes;

use crate::forms::{OccurrenceRow, Phase, Promise, Schedule, StateRow, Stated};
use crate::{declaration, jobs as job, kinds, schedule, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    RecordBody, RecordId, Source, WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The field of a promise's record that holds its form (JSON, the text apart: the text is the record's text).
pub(crate) const FIELD_PROMISE: &str = "promise";

/// The body of the commitments pack.
pub struct CommitmentsBody {
    declaration: Declaration,
}

impl CommitmentsBody {
    pub fn new() -> CommitmentsBody {
        CommitmentsBody {
            declaration: declaration(),
        }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }

    /// The verb's own form: the frame read as the verb's declaration says, then its `args`.
    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args)
            .map_err(|_| unreadable(&format!("the arguments of {verb}")))
    }

    /// A whole-number Setting in force; a value that does not read as a number counts as the key's strictest.
    fn int(&self, cx: &ActContext, key: &Name) -> i64 {
        let decl = self
            .declaration
            .keys
            .iter()
            .find(|k| &k.name == key)
            .expect("a key this pack declares");
        cx.settings
            .get(key)
            .map_or(decl.default.as_int(), |v| {
                v.as_int().or(decl.strictest.as_int())
            })
            .unwrap_or(0)
    }

    /// A bound from its Setting: none while it is not set, and a negative value bounds at zero.
    fn bound(&self, cx: &ActContext, key: &Name) -> usize {
        match cx.settings.get(key) {
            None | Some(Value::Absent) => usize::MAX,
            Some(_) => usize::try_from(self.int(cx, key)).unwrap_or(0),
        }
    }

    /// The lead before due, in milliseconds: the promise's own where it carries one (the old payload's
    /// `lead_seconds`), else the key `commitments.lead` (seconds, today's unit).
    fn lead_ms(&self, cx: &ActContext, promise: &Promise) -> u64 {
        promise
            .lead_seconds
            .unwrap_or_else(|| u64::try_from(self.int(cx, &crate::keys::LEAD)).unwrap_or(0))
            .saturating_mul(1_000)
    }
}

impl Default for CommitmentsBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for CommitmentsBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        self.select_power_for(name, cx, view, input)
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name {
            n if n == &verbs::MAKE => self.make(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::OPEN => self.open(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::REPLACE => self.replace(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::KEEP => self.keep(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::RELEASE => self.release(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::LINK => self.link(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::GET => self.get(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::OCCURRENCES => self.occurrences(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::LEDGER => self.ledger(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::GET_DUE => self.get_due(cx, view, self.args(n, cx, input)?),
            n if n == &job::PROJECT => self.project(cx, view, input),
            n if n == &job::PHASE => self.phase(cx, view, input, core),
            n if n == &job::HEARD => self.heard(cx, view, input, core),
            other => Err(no_such_entry(other)),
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

/// A promise as read back: its key, its row, its form (the text restored), its state row as stored and the state
/// it reads as.
pub(crate) struct Held {
    pub id: Id,
    pub key: RowKey,
    pub row: Row,
    pub promise: Promise,
    pub proposal: bool,
    /// The state row as stored: what a move writes again. It never holds "kept".
    pub state: StateRow,
    /// The state the promise READS as: the stored one, or kept while the evidence of its one occurrence stands.
    pub reads_as: Stated,
}

/// The length of an id's stored bytes, read from the type of `Id::to_stored`: a key under a promise or a task
/// begins with them.
const fn stored_len<const N: usize>(_: fn(&Id) -> [u8; N]) -> usize {
    N
}
const STORED_ID: usize = stored_len(Id::to_stored);

/// The id a key begins with, and the rest of the key.
pub(crate) fn id_then_rest(key: &[u8]) -> Option<(Id, &[u8])> {
    let (id, rest) = key.split_at_checked(STORED_ID)?;
    Some((Id::from_stored(id)?, rest))
}

/// The key of a promise's record.
pub(crate) fn promise_key(promise: Id) -> RowKey {
    record_key(RecordId(promise))
}

/// A row of the pack's own table keyed under its promise: `<promise>/<part>`, so an erase of the promise takes it.
fn under(table: Name, promise: Id, part: &[u8]) -> RowKey {
    RowKey::new(table, [promise.to_stored().as_slice(), part].concat())
}

pub(crate) fn state_key(promise: Id) -> RowKey {
    under(kinds::STATE, promise, b"/s")
}

/// The draft of a promise's state row.
pub(crate) fn state_draft(
    promise: Id,
    place: core_pack_api::rows::scope::Place,
    state: &StateRow,
) -> Draft {
    Draft::in_form(state_key(promise), kinds::STATE, place, state).expect("a state row encodes")
}

pub(crate) fn occurrence_key(promise: Id, occurrence: Id) -> RowKey {
    under(
        kinds::OCCURRENCE,
        promise,
        &[b"/o/".as_slice(), &occurrence.to_stored()].concat(),
    )
}

/// The promise and the occurrence an occurrence row's key names.
pub(crate) fn occurrence_of_key(key: &RowKey) -> Option<(Id, Id)> {
    let (promise, rest) = id_then_rest(&key.key).filter(|_| key.table == kinds::OCCURRENCE)?;
    Some((promise, Id::from_stored(rest.strip_prefix(b"/o/")?)?))
}

/// The prefix of every occurrence of a promise in the occurrence table.
pub(crate) fn occurrences_prefix(promise: Id) -> Vec<u8> {
    [promise.to_stored().as_slice(), b"/o/"].concat()
}

/// The promise at `id`, as the act's view gives it and inside the call's place; one out of reach reads as one
/// that is not there. The pack's OWN act (a firing, the entry that hears) is judged under the pack's own Grant: the
/// entry that hears runs at the vault's level and reads a promise at the place where it sits.
pub(crate) fn read_promise(cx: &ActContext, view: &dyn View, id: Id) -> Result<Held, Refusal> {
    let key = promise_key(id);
    let gone = || {
        Refusal::new(
            words::NO_SUCH_PROMISE,
            "no promise with that id at the call's place",
        )
    };
    let row = view
        .get(&key)
        .filter(|row| {
            row.kind == kinds::PROMISE
                && (row.place.is_inside(&cx.place) || cx.is_own_act_of(&crate::PACK))
        })
        .ok_or_else(gone)?;
    let (promise, proposal) = promise_of(&row).ok_or_else(gone)?;
    let state = view
        .get(&state_key(id))
        .and_then(|row| row.read_in_form::<StateRow>().ok())
        .unwrap_or(StateRow {
            state: promise.stated,
            task: None,
            replaced_by: None,
            next_slot: 0,
            opened_at: row.stamp.when,
        });
    // "Kept" is read, never stored: an open promise of one occurrence reads as kept while that occurrence's
    // evidence stands, whichever entry settled it.
    let kept_whole = state.state == Stated::Open
        && one_occurrence(&promise)
        && occurrences_of(view, id)
            .iter()
            .any(|(_, _, row)| kept(view, row));
    let reads_as = if kept_whole {
        Stated::Kept
    } else {
        state.state
    };
    Ok(Held {
        id,
        key,
        row,
        promise,
        proposal,
        state,
        reads_as,
    })
}

/// Whether a promise has one occurrence only: a once, and every promise that comes due at no time.
fn one_occurrence(promise: &Promise) -> bool {
    !schedule::comes_due(promise.schedule.as_ref(), promise.strength)
        || matches!(promise.schedule, Some(Schedule::Once { .. }))
}

/// Whether the derived record `id` of `kind` (an evidence, a due row) stands in the act's view.
fn stands(view: &dyn View, id: Id, kind: &Name) -> bool {
    view.get(&record_key(RecordId(id)))
        .is_some_and(|row| &row.kind == kind)
}

/// Whether an occurrence reads as kept: the evidence its row names STANDS in the act's view. An erase of the row
/// the evidence rested on took the evidence, and the occurrence is kept no more.
pub(crate) fn kept(view: &dyn View, occurrence: &OccurrenceRow) -> bool {
    occurrence
        .settled
        .is_some_and(|evidence| stands(view, evidence, &kinds::EVIDENCE))
}

/// Whether an occurrence is OPEN at `at`: not kept, and the moment it lapses at, `lapses_at`, came after `at`. One
/// meaning of "open", judged by MOMENTS and never by which records a tick has committed so far: for the ledger
/// (`at` is now, and a lapsed record stands only once its moment has passed) and for a heard result (`at` is the
/// moment the result was written, which a lapsed record committed since does not change).
pub(crate) fn open_at(
    view: &dyn View,
    occurrence: &OccurrenceRow,
    lapses_at: Option<Moment>,
    at: Moment,
) -> bool {
    !kept(view, occurrence) && lapses_at.is_none_or(|lapses| lapses > at)
}

/// The phases committed for an occurrence, in order: those whose `commitments.due` record stands.
pub(crate) fn phases(view: &dyn View, occurrence: &OccurrenceRow) -> Vec<Phase> {
    let mut passed: Vec<Phase> = occurrence
        .committed
        .iter()
        .filter(|(_, due)| stands(view, *due, &kinds::DUE))
        .map(|(phase, _)| *phase)
        .collect();
    passed.sort();
    passed
}

/// The form of a promise's record: its JSON field read by the strict reader (an unknown, doubled, missing or
/// wrongly typed field does not read), the text restored from the record's text.
pub(crate) fn promise_of(row: &Row) -> Option<(Promise, bool)> {
    let body = row.read::<RecordBody>()?;
    let mut promise: Promise = serde_json::from_str(body.fields.get(FIELD_PROMISE)?).ok()?;
    promise.content.text = body.text;
    let proposal = body.fields.contains_key(FIELD_PROPOSAL);
    Some((promise, proposal))
}

/// The field present on the record of a promise found by extraction: a proposal.
pub(crate) const FIELD_PROPOSAL: &str = "proposal";

/// The occurrence rows of a promise, as the view gives them, in key order.
pub(crate) fn occurrences_of(view: &dyn View, promise: Id) -> Vec<(RowKey, Id, OccurrenceRow)> {
    view.scan(&kinds::OCCURRENCE, &occurrences_prefix(promise))
        .into_iter()
        .filter_map(|(key, row)| {
            let key = RowKey::new(kinds::OCCURRENCE, key);
            let (_, occurrence) = occurrence_of_key(&key)?;
            Some((key, occurrence, row.read_in_form::<OccurrenceRow>().ok()?))
        })
        .collect()
}

/// Who writes. A person's or an agent's call writes as the core PROVED its caller (a human, an agent, a writer from
/// outside); where the core does not say (a stand-in of a test) a person's call writes as a human. The pack's own
/// act (a firing, the entry that hears) writes what it reasoned from rows of the vault: it says "agent", which
/// claims no person, and never "human" for an act no human made.
pub(crate) fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let class = match cx.actor.kind {
        HolderKind::Person => core
            .memory()
            .writer()
            .map_or(WriterClass::Human, |proved| proved.class),
        _ => WriterClass::Agent,
    };
    WriteContext {
        writer: Writer {
            id: cx.actor.id,
            class,
        },
        at: cx.at,
    }
}

/// The label of a derived row (an evidence, a due row): reasoned from rows of the vault, which Memory takes from a
/// human and an agent; a writer from outside brings it as a tool's output.
pub(crate) fn derived(writer: &WriteContext) -> Source {
    if writer.writer.class == WriterClass::Outside {
        Source::ToolOutput
    } else {
        Source::Inferred
    }
}

pub(crate) fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::INPUT_UNREADABLE,
        format!("{what} do not read as the verb's form"),
    )
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("the commitments pack has no verb or job {name}"),
    )
}
