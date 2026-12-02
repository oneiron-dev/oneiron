//! The binding of an outside conversation to a place, and the reads.

use super::{ChannelsBody, describe, done, unreadable, writer};
use crate::event_check::MAX_OUTSIDE_ID_BYTES;
use crate::forms::{BindArgs, Binding, Bound, Delivery, ReadAnswer, ReadArgs, Thread};
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Filter, NewRecord, RecordBody, Source, TABLE_RECORD, WriterClass, record_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// The one field of a thread's record. Its text is empty: a thread has no words of its own. No field says who
/// speaks in it (that is `identity.select`'s answer at each send) or what it is bound to (its binding row).
/// The contacts' addresses, one a line (an address holds no control character, so no line break).
const CONTACTS: &str = "contacts";

/// The most contacts one thread's row names. A ceiling that keeps a row small: no policy.
pub(crate) const MAX_CONTACTS: usize = 4096;

/// The suffix of a binding's key after its thread's stored id.
const BINDING_SUFFIX: &[u8] = b"/binding";

/// A thread's contacts, read from the fields of its record.
pub(crate) fn contacts_of(fields: &BTreeMap<String, String>) -> Option<Vec<String>> {
    Some(fields.get(CONTACTS)?.lines().map(str::to_string).collect())
}

/// The fields of a thread's record.
pub(crate) fn fields_of(contacts: &[String]) -> BTreeMap<String, String> {
    BTreeMap::from([(CONTACTS.to_string(), contacts.join("\n"))])
}

/// The key of the binding of the thread at `thread`: the thread's stored id, then `/binding`.
pub(crate) fn binding_key(thread: &RowKey) -> RowKey {
    RowKey::new(kinds::TABLE_BINDING, [thread.key.as_slice(), BINDING_SUFFIX].concat())
}

/// What the thread at `thread` is bound to, with the version of the row: `None` for a thread bound to nothing. The
/// row counts only at `place`, its thread's own.
pub(crate) fn binding_at(view: &dyn View, thread: &RowKey, place: &Place) -> Option<(Binding, Id)> {
    let row = view.get(&binding_key(thread)).filter(|row| row.kind == kinds::BINDING && &row.place == place)?;
    Some((row.read_in_form::<Binding>().ok()?, row.version()))
}

/// An id or an address the caller chose reads as one: not blank, within the ceiling of an outside id, no control
/// character.
fn reads_as_an_id(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= MAX_OUTSIDE_ID_BYTES && !value.chars().any(char::is_control)
}

/// `channels.thread.bind`. A NEW thread (no `thread` named) is a record at the place of the call with its
/// contacts, and its binding row beside it; the record's id is the fingerprint of the platform and the platform's
/// own id of the conversation it is first bound to. A thread that stands is BOUND AGAIN by writing its binding row
/// again in place, and UNBOUND by deleting it: the record, its key and its contacts stay. Every write is at the
/// thread's own place.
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
    let row_of = |key: &RowKey, place: Place, to: &Binding| Draft::in_form(key.clone(), kinds::BINDING, place, to).map_err(|_| unreadable("the binding row"));
    let Some(thread) = args.thread else {
        let to = args.to.ok_or_else(|| unreadable("the binding of a new thread (name the platform and its id of the conversation)"))?;
        // The same rows give the same state: the contacts are kept sorted, each once.
        let contacts: Vec<String> = args.contacts.into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        let origin = Id::of(purposes::THREAD_KEY, &[to.platform.as_str().as_bytes(), to.outside.as_bytes()]).to_stored().to_vec();
        // The source says what the proved writer is: a person states the binding, anyone else is seen making it.
        let writer = writer(cx, core);
        let source = if writer.writer.class == WriterClass::Human { Source::UserStated } else { Source::Observed };
        let new = NewRecord { place: cx.place, text: String::new(), fields: fields_of(&contacts), source, level: level::PRIVATE, written_from: Vec::new(), origin };
        let (id, batch) = core.memory().put_record(view, body.kind(&kinds::THREAD), &writer, new)?;
        let thread = record_key(id);
        let key = binding_key(&thread);
        return Ok(done(&Bound { thread }, batch.and(Batch::new().expect(key.clone(), Expected::Absent).put(row_of(&key, cx.place, &to)?))));
    };
    if !args.contacts.is_empty() {
        return Err(unreadable("the contacts of a thread that stands (they are its record's and do not change with its binding: name none)"));
    }
    let no_thread = || Refusal::new(words::NOT_BOUND, "no thread stands here under that key for this reader");
    let record = view.get(&thread).filter(|row| row.kind == kinds::THREAD && row.place.is_inside(&cx.place)).ok_or_else(no_thread)?;
    let key = binding_key(&thread);
    // Two acts that both read one state of the binding do not both move it.
    let was = binding_at(view, &thread, &record.place).map(|(_, version)| version);
    let stood = was.map_or(Expected::Absent, Expected::Version);
    let batch = match (&args.to, was) {
        (Some(to), _) => Batch::new().expect(key.clone(), stood).put(row_of(&key, record.place, to)?),
        (None, Some(_)) => Batch::new().expect(key.clone(), stood).delete(key),
        (None, None) => Batch::new(),
    };
    Ok(done(&Bound { thread }, batch))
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
                let contacts = contacts_of(&seen.row.read::<RecordBody>()?.fields)?;
                let (to, _) = binding_at(view, &seen.key, &seen.row.place)?;
                Some((seen.key, Thread { platform: to.platform, outside: to.outside, contacts }))
            };
            ReadAnswer::Threads(seen.into_iter().filter_map(bound).collect())
        }
        ReadArgs::Deliveries { turn } => ReadAnswer::Deliveries(deliveries(cx, view, &super::deliveries_under(&turn, None)).filter(|(_, delivery)| delivery.turn == turn).collect()),
        ReadArgs::DeliveriesIn { state } => ReadAnswer::Deliveries(deliveries(cx, view, &[]).filter(|(_, delivery)| delivery.state == state).collect()),
        ReadArgs::Carried { platform } => ReadAnswer::Carried(describe(core, &platform)?),
    };
    Ok(done(&answer, Batch::new()))
}
