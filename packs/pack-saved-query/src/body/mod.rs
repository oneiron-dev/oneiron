//! The body: one entry per verb and job. Every row is written through Memory's moves or as a draft of the pack's own
//! table; the body answers a batch and the Gate applies it whole. Writes answer ids, counts and states, never words.

mod evaluate;
mod query;
mod watch;

use crate::forms::{PAGE_ROWS_CEILING, QueryState, QueryView, StoredDefinition};
use crate::{declaration, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, WriteContext, Writer, WriterClass, read_entity};
use core_pack_api::rows::store::{Batch, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body of the pack.
pub struct SavedQueryBody {
    declaration: Declaration,
}

impl SavedQueryBody {
    pub fn new() -> SavedQueryBody {
        SavedQueryBody { declaration: declaration() }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).expect("a verb this pack declares");
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its form")))
    }
}

impl Default for SavedQueryBody {
    fn default() -> Self {
        SavedQueryBody::new()
    }
}

impl CompiledBody for SavedQueryBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let at = Act { cx, view, core, body: self };
        match name.as_str() {
            n if n == verbs::PUT.as_str() => at.put(self.args(name, cx, input)?),
            n if n == verbs::PAUSE.as_str() => at.set_state(self.args(name, cx, input)?, QueryState::Paused),
            n if n == verbs::RESUME.as_str() => at.set_state(self.args(name, cx, input)?, QueryState::Active),
            n if n == verbs::ARCHIVE.as_str() => at.archive(self.args(name, cx, input)?),
            n if n == verbs::READ.as_str() => at.read(self.args(name, cx, input)?),
            n if n == verbs::HEALTH.as_str() => at.health(self.args(name, cx, input)?),
            n if n == verbs::EVALUATE.as_str() => at.evaluate(self.args(name, cx, input)?),
            n if n == verbs::SWEEP.as_str() => at.sweep(name, input),
            n if n == verbs::VERDICTS.as_str() => at.verdicts(self.args(name, cx, input)?),
            n if n == verbs::CHANGES.as_str() => at.changes(self.args(name, cx, input)?),
            n if n == verbs::WATCH_SET.as_str() => at.set_watch(self.args(name, cx, input)?, true),
            n if n == verbs::WATCH_CLEAR.as_str() => at.set_watch(self.args(name, cx, input)?, false),
            n if n == verbs::WATCH_LIST.as_str() => at.watches(self.args(name, cx, input)?),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not an entry of this pack"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// One act: what the Gate handed the body.
pub(crate) struct Act<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    body: &'a SavedQueryBody,
}

/// A query as the act's view gives it.
pub(crate) struct Query {
    pub id: Id,
    pub row: Row,
    pub label: String,
    pub stored: StoredDefinition,
}

impl Query {
    pub fn view(&self) -> QueryView {
        let s = &self.stored;
        QueryView {
            query: self.id,
            owner: s.owner,
            label: self.label.clone(),
            entity_kind: s.entity_kind.clone(),
            filter: s.filter.clone(),
            matcher: s.matcher.clone(),
            version: s.version,
            seen_version: s.seen_version,
            state: s.state,
        }
    }
}

pub(crate) fn unreadable() -> Refusal {
    Refusal::new(words::UNREADABLE, "no such query can be read here")
}

pub(crate) fn query_key(id: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, id)
}

/// `<query><entity>` and a part: the key of a verdict or a change, in parts (`core_pack_api::rows::store::key_in_parts`).
pub(crate) fn pair_key(table: Name, query: Id, entity: Id, part: &[u8]) -> RowKey {
    RowKey::new(table, [query.to_stored().as_slice(), entity.to_stored().as_slice(), b"/", part].concat())
}

/// The first key after every key that starts with `prefix` (`None`: the table's end).
fn end_of(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut end = prefix.to_vec();
    while let Some(last) = end.pop() {
        if last < u8::MAX {
            end.push(last + 1);
            return Some(end);
        }
    }
    None
}

/// A caller's limit under the ceiling in code: 0 asks for the ceiling, more is refused by its name.
pub(crate) fn page_limit(limit: u32) -> Result<usize, Refusal> {
    match limit as usize {
        0 => Ok(PAGE_ROWS_CEILING),
        limit if limit <= PAGE_ROWS_CEILING => Ok(limit),
        _ => Err(Refusal::new(words::INPUT_UNREADABLE, format!("a page is at most {PAGE_ROWS_CEILING} rows (the ceiling in code PAGE_ROWS_CEILING)"))),
    }
}

/// Old `require_expected_version`: the caller saw the query as it stands.
pub(crate) fn seen(query: &Query, seen_version: u64) -> Result<(), Refusal> {
    if seen_version == query.stored.version {
        return Ok(());
    }
    Err(Refusal::new(words::STALE_VERSION, format!("the query is at version {}, not {seen_version}", query.stored.version)))
}

impl Act<'_> {
    fn writer(&self) -> WriteContext {
        let class = match self.cx.actor.kind {
            HolderKind::Person => WriterClass::Human,
            HolderKind::Machine => WriterClass::Machine,
            HolderKind::Pack => WriterClass::Core,
        };
        WriteContext { writer: Writer { id: self.cx.actor.id, class }, at: self.cx.at }
    }

    fn setting(&self, key: &Name, default: i64) -> i64 {
        match self.cx.settings.get(key) {
            Some(Value::Int(value)) => *value,
            _ => default,
        }
    }

    /// The longest text of a filter's term that a put takes: the Setting's; any length while it is not set.
    fn text_max(&self) -> usize {
        match self.cx.settings.get(&keys::FILTER_TEXT_MAX_BYTES) {
            None | Some(Value::Absent) => usize::MAX,
            Some(most) => most
                .as_int()
                .and_then(|most| usize::try_from(most).ok())
                .unwrap_or(0),
        }
    }

    /// At most `limit` rows of `table` under `prefix`, in key order, from the key `from`: a range read, not the table.
    fn rows_from(&self, table: &Name, prefix: &[u8], from: &[u8], limit: usize) -> Vec<Row> {
        self.view.scan_range(table, from, end_of(prefix).as_deref(), limit).into_iter().map(|(_, row)| row).collect()
    }

    /// The query at `id`, as the act's view gives it, cut to the call's place: a query out of reach reads as none.
    fn query(&self, id: Id) -> Result<Query, Refusal> {
        let (row, body) = read_entity(self.view, &EntityId(id)).ok_or_else(unreadable)?;
        if body.kind != kinds::QUERY || !row.place.is_inside(&self.cx.place) {
            return Err(unreadable());
        }
        let bytes = body.fields.get("definition").and_then(|hex| core_pack_api::base::hex::decode_vec(hex)).ok_or_else(unreadable)?;
        let stored: StoredDefinition = postcard::from_bytes(&bytes).map_err(|_| unreadable())?;
        Ok(Query { id, row, label: body.label, stored })
    }

    /// The query, read for a change by its owner: another person's query reads as none.
    fn own_query(&self, id: Id) -> Result<Query, Refusal> {
        let query = self.query(id)?;
        if query.stored.owner != self.cx.for_whom.id {
            return Err(unreadable());
        }
        Ok(query)
    }
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}
