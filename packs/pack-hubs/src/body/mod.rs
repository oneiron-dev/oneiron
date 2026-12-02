//! The compiled body: one entry per verb. It runs only after the Gate has judged the call; it answers output
//! bytes and a batch. A row of its own tables is read through the view and cut to the call's place: a row out of
//! reach reads as one that is not there. Every write lands at the call's place or inside it.

mod hub_rows;
mod package;
mod scan;
mod take;

use crate::{PACK, kinds, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{MemoryCalls, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The key of a hub's entity row.
pub fn hub_key(hub: &Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, *hub)
}

/// The prefix of the keys of a hub's rows of one sort (`ref`, `update`): the hub's stored id, then `/<sort>/`. A
/// row under it goes with the hub's erase and its delete.
fn under_hub(hub: &Id, sort: &str) -> Vec<u8> {
    [&hub.to_stored()[..], b"/", sort.as_bytes(), b"/"].concat()
}

pub fn refs_prefix(hub: &Id) -> Vec<u8> {
    under_hub(hub, "ref")
}

pub fn updates_prefix(hub: &Id) -> Vec<u8> {
    under_hub(hub, "update")
}

/// The key of one followed ref: under its hub, by the fingerprint of the ref's text.
pub fn ref_key(hub: &Id, ref_string: &str) -> RowKey {
    RowKey::new(kinds::REF, [&refs_prefix(hub)[..], &Id::of(purposes::REF, &[ref_string.as_bytes()]).to_stored()].concat())
}

/// The key of a fetched package: its content hash, 64 lowercase hex characters.
pub fn package_key(content_hash: &str) -> RowKey {
    RowKey::new(kinds::PACKAGE, content_hash.as_bytes())
}

/// The prefix of the origin rows and of the signal rows of one hash.
pub fn under_hash(content_hash: &str) -> Vec<u8> {
    [content_hash.as_bytes(), b"/"].concat()
}

/// The key of an origin row: under its hash, by the fingerprint of the hub and the ref. The same bytes through a
/// second hub are a second key; the same hub and ref again are the same row.
pub fn origin_key(content_hash: &str, hub: &Id, ref_string: &str) -> RowKey {
    RowKey::new(kinds::ORIGIN, [&under_hash(content_hash)[..], &Id::of(purposes::ORIGIN, &[&hub.to_stored(), ref_string.as_bytes()]).to_stored()].concat())
}

/// The key of a signal row: under its hash, by the fingerprint of the scanner's name. One row per scanner.
pub fn signal_key(content_hash: &str, provider: &str) -> RowKey {
    RowKey::new(kinds::SIGNAL, [&under_hash(content_hash)[..], &Id::of(purposes::SIGNAL, &[provider.as_bytes()]).to_stored()].concat())
}

/// The compiled body. It holds its own declaration: the one source of its kinds and its verbs' forms.
#[derive(Clone, Debug)]
pub struct HubsBody {
    declaration: Declaration,
    pin: Pin,
}

impl HubsBody {
    pub fn new() -> HubsBody {
        let declaration = crate::declaration();
        let pin = declaration.pin();
        HubsBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the body names only kinds its declaration declares")
    }

    /// The verb's own form: the frame read as the verb's declaration says, then its `args`, in exactly its bytes.
    fn args_of<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        exactly(&frame.args).ok_or_else(|| Refusal::new(words::UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
    }
}

impl Default for HubsBody {
    fn default() -> HubsBody {
        HubsBody::new()
    }
}

impl CompiledBody for HubsBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &verbs::PUT {
            self.put(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::REMOVE {
            self.remove(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::REF_SET {
            self.ref_set(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::LIST {
            let _: crate::forms::Nothing = self.args_of(name, cx, input)?;
            self.list(cx, view)
        } else if name == &verbs::FETCH {
            self.fetch(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::DROP {
            self.drop_package(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::ORIGIN {
            self.origins(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::SCAN {
            self.scan(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::SIGNALS {
            self.signals(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::STATIC_SCAN {
            self.static_scan_entry(cx, self.args_of(name, cx, input)?)
        } else if name == &verbs::TAKE {
            self.take(cx, view, core, self.args_of(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// A form read in exactly its bytes: a byte after the form is no form.
pub(crate) fn exactly<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    postcard::take_from_bytes::<T>(bytes).ok().filter(|(_, rest)| rest.is_empty()).map(|(value, _)| value)
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form encodes: every field is plain data")
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), batch, ..Answer::default() })
}

/// The writer of an act's rows: the proved actor with its class, as Memory reads it for this act.
fn writer(cx: &ActContext, memory: &dyn MemoryCalls) -> WriteContext {
    WriteContext { writer: memory.writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at }
}

/// A row of the pack's own table as the call may see it: through the view, cut to the call's place.
fn own_row(view: &dyn View, place: &Place, key: &RowKey) -> Option<Row> {
    view.get(key).filter(|row| row.place.is_inside(place))
}

/// The rows of a table of the pack's own under a key prefix, cut to the call's place, with their keys.
fn own_rows(view: &dyn View, place: &Place, table: &Name, prefix: &[u8]) -> Vec<(RowKey, Row)> {
    view.scan(table, prefix).into_iter().filter(|(_, row)| row.place.is_inside(place)).map(|(key, row)| (RowKey::new(table.clone(), key), row)).collect()
}

fn stored<T: Serialize + DeserializeOwned>(row: &Row) -> Result<T, Refusal> {
    row.read_in_form().map_err(|_| invalid(format!("a stored row of {} does not read as its form", row.kind)))
}

/// A row of one of the pack's own tables, in its stored form by name.
fn draft<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind, place, value).map_err(|_| invalid("a row does not write in its stored form".to_string()))
}

/// The value in force of one of the pack's bounds: a count or a size, never below zero.
fn bound(cx: &ActContext, key: &Name, default: i64) -> usize {
    let value = match cx.settings.get(key) {
        Some(Value::Int(n)) => *n,
        _ => default,
    };
    usize::try_from(value).unwrap_or(0)
}

fn invalid(why: impl Into<String>) -> Refusal {
    Refusal::new(words::ROW_INVALID, why.into())
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the pack {PACK} has no verb, job or hook {name}"))
}

fn no_such_hub(hub: &Id) -> Refusal {
    Refusal::new(words::NO_SUCH_HUB, format!("no hub {} is shown at the call's place", hub.short()))
}

fn no_such_package(content_hash: &str) -> Refusal {
    Refusal::new(words::NO_SUCH_PACKAGE, format!("no fetched package {content_hash} is shown at the call's place"))
}
