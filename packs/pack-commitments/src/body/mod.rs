//! The compiled body: one module per group of entries (the writes, the jobs, the reads) and the parts they share
//! (the keys of the pack's rows, reading a promise back, the Settings in force).

mod jobs;
mod reads;
mod writes;

use crate::forms::{OccurrenceRow, Phase, Promise, StateRow};
use crate::{declaration, jobs as job, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{RecordBody, RecordId, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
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
        CommitmentsBody { declaration: declaration() }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    /// The verb's own form: the frame read as the verb's declaration says, then its `args`.
    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| unreadable(&format!("the arguments of {verb}")))
    }

    /// A whole-number Setting in force; a value that does not read as a number counts as the key's strictest.
    fn int(&self, cx: &ActContext, key: &Name) -> i64 {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key).expect("a key this pack declares");
        cx.settings.get(key).map_or(decl.default.as_int(), |v| v.as_int().or(decl.strictest.as_int())).unwrap_or(0)
    }

    /// A bound in bytes from its Setting (a negative value bounds at zero).
    fn bound(&self, cx: &ActContext, key: &Name) -> usize {
        usize::try_from(self.int(cx, key)).unwrap_or(0)
    }

    /// The lead before due, in milliseconds (the key holds seconds, today's unit).
    fn lead_ms(&self, cx: &ActContext) -> u64 {
        u64::try_from(self.int(cx, &crate::keys::LEAD)).unwrap_or(0).saturating_mul(1_000)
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

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if n == &verbs::MAKE => self.make(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::OPEN => self.open(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::REPLACE => self.replace(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::KEEP => self.keep(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::RELEASE => self.release(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::LINK => self.link(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::GET => self.get(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::OCCURRENCES => self.occurrences(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::LEDGER => self.ledger(cx, view, self.args(n, cx, input)?, core),
            n if n == &job::PROJECT => self.project(cx, view, input),
            n if n == &job::PHASE => self.phase(cx, view, input, core),
            n if n == &job::HEARD => self.heard(cx, view, input, core),
            other => Err(no_such_entry(other)),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A promise as read back: its key, its row, its form (the text restored) and its state.
pub(crate) struct Held {
    pub id: Id,
    pub key: RowKey,
    pub row: Row,
    pub promise: Promise,
    pub proposal: bool,
    pub state: StateRow,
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

pub(crate) fn occurrence_key(promise: Id, occurrence: Id) -> RowKey {
    under(kinds::OCCURRENCE, promise, &[b"/o/".as_slice(), &occurrence.to_stored()].concat())
}

/// The prefix of every occurrence of a promise in the occurrence table.
pub(crate) fn occurrences_prefix(promise: Id) -> Vec<u8> {
    [promise.to_stored().as_slice(), b"/o/"].concat()
}

pub(crate) fn due_key(promise: Id, occurrence: Id, phase: Phase) -> RowKey {
    under(kinds::DUE, promise, &[b"/d/".as_slice(), &occurrence.to_stored(), &[phase as u8]].concat())
}

/// The promise at `id`, as the act's view gives it and inside the call's place; one out of reach reads as one
/// that is not there.
pub(crate) fn read_promise(cx: &ActContext, view: &dyn View, id: Id) -> Result<Held, Refusal> {
    let key = promise_key(id);
    let gone = || Refusal::new(words::NO_SUCH_PROMISE, "no promise with that id at the call's place");
    let row = view.get(&key).filter(|row| row.kind == kinds::PROMISE && row.place.is_inside(&cx.place)).ok_or_else(gone)?;
    let (promise, proposal) = promise_of(&row).ok_or_else(gone)?;
    let state = view.get(&state_key(id)).and_then(|row| row.read_in_form::<StateRow>().ok()).unwrap_or(StateRow {
        state: promise.stated,
        task: None,
        replaced_by: None,
        next_slot: 0,
        opened_at: row.stamp.when,
    });
    Ok(Held { id, key, row, promise, proposal, state })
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
            let occurrence = Id::from_stored(key.get(occurrences_prefix(promise).len()..)?)?;
            Some((RowKey::new(kinds::OCCURRENCE, key), occurrence, row.read_in_form::<OccurrenceRow>().ok()?))
        })
        .collect()
}

/// Who writes: the person or agent of the act; the pack's own acts write as an agent.
pub(crate) fn writer(cx: &ActContext) -> WriteContext {
    let class = match cx.actor.kind {
        HolderKind::Person => WriterClass::Human,
        _ => WriterClass::Agent,
    };
    WriteContext { writer: Writer { id: cx.actor.id, class }, at: cx.at }
}

pub(crate) fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, format!("{what} do not read as the verb's form"))
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the commitments pack has no verb or job {name}"))
}
