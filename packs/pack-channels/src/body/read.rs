//! The binding of an outside conversation to a place, and the reads.

use super::{ChannelsBody, describe, done, unreadable, writer};
use crate::event_check::MAX_OUTSIDE_ID_BYTES;
use crate::forms::{BindArgs, BindingRow, BindingState, Bound, Delivery, ReadAnswer, ReadArgs, Thread};
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Filter, NewRecord, Source, TABLE_RECORD, WriterClass, record_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// The most contacts one binding's row names. A ceiling that keeps a row small: no policy.
pub(crate) const MAX_CONTACTS: usize = 4096;

/// The suffix of a binding's key after its thread's stored id.
const BINDING_SUFFIX: &[u8] = b"/binding";

/// The key of the binding of the thread at `thread`: the thread's stored id, then `/binding`.
pub(crate) fn binding_key(thread: &RowKey) -> RowKey {
    RowKey::new(kinds::TABLE_BINDING, [thread.key.as_slice(), BINDING_SUFFIX].concat())
}

/// The state the binding row of the thread at `thread` holds, with the version of the row: `None` where no row
/// stands. The row counts only at `place`, its thread's own.
fn binding_state_at(view: &dyn View, thread: &RowKey, place: &Place) -> Option<(BindingState, Id)> {
    let row = view.get(&binding_key(thread)).filter(|row| row.kind == kinds::BINDING && &row.place == place)?;
    Some((row.read_in_form::<BindingState>().ok()?, row.version()))
}

/// What the thread at `thread` is bound to and that destination's contacts, with the version of the row: `None`
/// for a thread bound to nothing, which is one whose row says unbound and one with no row. Every reader of a
/// binding (a send, a read, a word about a message) reads it here.
pub(crate) fn binding_at(view: &dyn View, thread: &RowKey, place: &Place) -> Option<(BindingRow, Id)> {
    match binding_state_at(view, thread, place)? {
        (BindingState::Bound(bound), version) => Some((bound, version)),
        (BindingState::Unbound { .. }, _) => None,
    }
}

/// An id or an address the caller chose reads as one: not blank, within the ceiling of an outside id, no control
/// character.
fn reads_as_an_id(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= MAX_OUTSIDE_ID_BYTES && !value.chars().any(char::is_control)
}

/// `channels.thread.bind`. A NEW thread (no `thread` named) is a record at the place of the call, and its binding
/// row beside it; the record's id is the fingerprint of the platform and the platform's own id of the conversation
/// it is first bound to. A thread that stands is BOUND AGAIN by writing its binding row again in place, and UNBOUND
/// by writing the row again in the state unbound ([`BindingState`]: a put travels between machines, a body's
/// delete does not): the record and its key stay. Every write is at the thread's own place.
///
/// THE CONTACTS BELONG TO THE BINDING: the row holds the destination and the contacts of that destination. A bind
/// to a destination the thread is not bound to now names that destination's contacts in the same act (none named:
/// `channels.no_contacts`), and they replace the old ones; the audience a send is checked against is that of the
/// binding its request goes to. An unbind takes them with the row.
pub(super) fn bind(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: BindArgs) -> Result<Answer, Refusal> {
    if args.contacts.len() > MAX_CONTACTS {
        return Err(unreadable("the list of contacts (over the ceiling of 4,096)"));
    }
    if args.to.as_ref().is_some_and(|to| !reads_as_an_id(&to.outside)) {
        return Err(unreadable("the conversation's id (blank, over the ceiling of 1,024 bytes, or with a control character)"));
    }
    if !args.contacts.iter().all(|contact| reads_as_an_id(contact)) {
        return Err(unreadable("a contact's address (blank, over the ceiling of 1,024 bytes, or with a control character)"));
    }
    if args.to.is_none() && !args.contacts.is_empty() {
        return Err(unreadable("the contacts of an unbind (the contacts are the binding's and go with it: name none)"));
    }
    // The same rows give the same state: the contacts are kept sorted, each once.
    let named: Vec<String> = args.contacts.into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let no_contacts = || Refusal::new(words::NO_CONTACTS, "a bind to a destination the thread is not bound to now names the contacts of that destination: name at least one");
    let row_of = |key: &RowKey, place: Place, state: &BindingState| Draft::in_form(key.clone(), kinds::BINDING, place, state).map_err(|_| unreadable("the binding row"));
    let Some(thread) = args.thread else {
        let to = args.to.ok_or_else(|| unreadable("the binding of a new thread (name the platform and its id of the conversation)"))?;
        if named.is_empty() {
            return Err(no_contacts());
        }
        let origin = Id::of(purposes::THREAD_KEY, &[to.platform.as_str().as_bytes(), to.outside.as_bytes()]).to_stored().to_vec();
        // The source says what the proved writer is: a person states the binding, anyone else is seen making it.
        let writer = writer(cx, core);
        let source = if writer.writer.class == WriterClass::Human { Source::UserStated } else { Source::Observed };
        let new = NewRecord {
            place: cx.place,
            text: String::new(),
            fields: BTreeMap::new(),
            source,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin,
            occurred: None,
        };
        let (id, batch) = core.memory().put_record(view, body.kind(&kinds::THREAD), &writer, new)?;
        let thread = record_key(id);
        let key = binding_key(&thread);
        return Ok(done(&Bound { thread }, batch.and(Batch::new().expect(key.clone(), Expected::Absent).put(row_of(&key, cx.place, &BindingState::Bound(BindingRow { to, contacts: named }))?))));
    };
    let no_thread = || Refusal::new(words::NOT_BOUND, "no thread stands here under that key for this reader");
    let record = view.get(&thread).filter(|row| row.kind == kinds::THREAD && row.place.is_inside(&cx.place)).ok_or_else(no_thread)?;
    let key = binding_key(&thread);
    // Two acts that both read one state of the row, bound or unbound, do not both move it.
    let stands = binding_state_at(view, &thread, &record.place);
    let stood = stands.as_ref().map_or(Expected::Absent, |(_, version)| Expected::Version(*version));
    let bound = stands.and_then(|(state, _)| match state {
        BindingState::Bound(bound) => Some(bound),
        BindingState::Unbound { .. } => None,
    });
    let state = match (args.to, bound) {
        (Some(to), bound) => {
            // The contacts that stand are kept only for the destination they are of.
            let contacts = match bound {
                _ if !named.is_empty() => named,
                Some(bound) if bound.to == to => bound.contacts,
                _ => return Err(no_contacts()),
            };
            BindingState::Bound(BindingRow { to, contacts })
        }
        // The unbind is written, never deleted: the state travels to the vault's other machines, where the row
        // still says bound. It holds this act's moment and nothing of the destination.
        (None, Some(_)) => BindingState::Unbound { at: cx.at },
        // A thread bound to nothing stays as it is: its state keeps the moment of the unbind that made it.
        (None, None) => return Ok(done(&Bound { thread }, Batch::new())),
    };
    Ok(done(&Bound { thread }, Batch::new().expect(key.clone(), stood).put(row_of(&key, record.place, &state)?)))
}

/// The deliveries this act's view gives (the table's reader rule: the readers of each one's turn), cut to the
/// call's place.
/// `prefix`: of one turn's deliveries ([`super::deliveries_under`]), or empty for every delivery.
fn deliveries<'a>(cx: &'a ActContext, view: &'a dyn View, prefix: &[u8]) -> impl Iterator<Item = (RowKey, Delivery)> + 'a {
    let rows = view.scan(&kinds::TABLE_DELIVERY, prefix).into_iter().filter(|(_, row)| row.place.is_inside(&cx.place));
    rows.filter_map(|(key, row)| Some((RowKey::new(kinds::TABLE_DELIVERY, key), row.read_in_form::<Delivery>().ok()?)))
}

/// `channels.read`. Every row is read through this act's view: Memory's rows and the deliveries (a table with a
/// reader rule) are narrowed there, and each answer is cut to the call's place.
pub(super) fn read(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ReadArgs) -> Result<Answer, Refusal> {
    let answer = match args {
        ReadArgs::Threads => {
            let filter = Filter { kinds: vec![kinds::THREAD], inside: Some(cx.place), ..Filter::default() };
            let seen = core.memory().read_rows(view, &TABLE_RECORD, &filter, 0);
            // A thread bound to nothing is no outside conversation: it is not listed.
            let bound = |seen: core_pack_api::rows::memory::Seen| {
                let (bound, _) = binding_at(view, &seen.key, &seen.row.place)?;
                Some((seen.key, Thread { platform: bound.to.platform, outside: bound.to.outside, contacts: bound.contacts }))
            };
            ReadAnswer::Threads(seen.into_iter().filter_map(bound).collect())
        }
        ReadArgs::Deliveries { turn } => ReadAnswer::Deliveries(deliveries(cx, view, &super::deliveries_under(&turn, None)).filter(|(_, delivery)| delivery.turn == turn).collect()),
        ReadArgs::DeliveriesIn { state } => ReadAnswer::Deliveries(deliveries(cx, view, &[]).filter(|(_, delivery)| delivery.state == state).collect()),
        ReadArgs::Carried { platform } => ReadAnswer::Carried(describe(core, &platform)?),
    };
    Ok(done(&answer, Batch::new()))
}
