//! The binding of an outside conversation to a place, and the reads.

use super::{ChannelsBody, describe, done, unreadable, writer};
use crate::event_check::MAX_OUTSIDE_ID_BYTES;
use crate::forms::{BindArgs, Bound, Delivery, ReadAnswer, ReadArgs, Thread};
use crate::{kinds, purposes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{Filter, NewRecord, RecordBody, Source, TABLE_RECORD, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// The fields of a thread's record. Its text is empty: a thread has no words of its own.
const PLATFORM: &str = "platform";
const OUTSIDE: &str = "outside";
const IDENTITY: &str = "identity";
const FROM: &str = "from";
/// The contacts' addresses, one a line (an address holds no control character, so no line break).
const CONTACTS: &str = "contacts";

/// The most contacts one thread's row names. A ceiling that keeps a row small: no policy.
pub(crate) const MAX_CONTACTS: usize = 4096;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn id_of_hex(text: &str) -> Option<Id> {
    let bytes: Option<Vec<u8>> = (0..text.len()).step_by(2).map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok()).collect();
    Id::from_stored(&bytes?)
}

/// A thread, read from the fields of its record.
pub(crate) fn thread_of(fields: &BTreeMap<String, String>) -> Option<Thread> {
    let field = |name: &str| fields.get(name);
    let contacts = field(CONTACTS)?.lines().map(str::to_string).collect();
    Some(Thread { platform: Name::parse(field(PLATFORM)?).ok()?, outside: field(OUTSIDE)?.clone(), identity: id_of_hex(field(IDENTITY)?)?, from: field(FROM)?.clone(), contacts })
}

/// The fields of a thread's record.
pub(crate) fn fields_of(thread: &Thread) -> BTreeMap<String, String> {
    BTreeMap::from([(PLATFORM.to_string(), thread.platform.to_string()), (OUTSIDE.to_string(), thread.outside.clone()), (IDENTITY.to_string(), hex(&thread.identity.to_stored())), (FROM.to_string(), thread.from.clone()), (CONTACTS.to_string(), thread.contacts.join("\n"))])
}

/// `channels.thread.bind`: one outside conversation is bound to the place of the call. The record's id is the
/// fingerprint of the platform and the platform's own id of the conversation: one conversation is one thread.
pub(super) fn bind(body: &ChannelsBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: BindArgs) -> Result<Answer, Refusal> {
    if args.contacts.len() > MAX_CONTACTS {
        return Err(unreadable("the list of contacts (over the ceiling of 4,096)"));
    }
    for (what, value) in [("the conversation's id", &args.outside), ("the identity's address", &args.from)].into_iter().chain(args.contacts.iter().map(|contact| ("a contact's address", contact))) {
        if value.trim().is_empty() || value.len() > MAX_OUTSIDE_ID_BYTES || value.chars().any(char::is_control) {
            return Err(unreadable(what));
        }
    }
    // The same rows give the same state: the contacts are kept sorted, each once.
    let contacts: Vec<String> = args.contacts.into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let origin = Id::of(purposes::THREAD_KEY, &[args.platform.as_str().as_bytes(), args.outside.as_bytes()]).to_stored().to_vec();
    let fields = fields_of(&Thread { platform: args.platform, outside: args.outside, identity: args.identity, from: args.from, contacts });
    let new = NewRecord { place: cx.place, text: String::new(), fields, source: Source::UserStated, level: level::PRIVATE, written_from: Vec::new(), origin };
    let (id, batch) = core.memory().put_record(view, body.kind(&kinds::THREAD), &writer(cx), new)?;
    Ok(done(&Bound { thread: record_key(id) }, batch))
}

/// The deliveries this act's view gives (the table's reader rule: the readers of each one's turn), cut to the
/// call's place.
fn deliveries<'a>(cx: &'a ActContext, view: &'a dyn View) -> impl Iterator<Item = (RowKey, Delivery)> + 'a {
    let rows = view.scan(&kinds::TABLE_DELIVERY, &[]).into_iter().filter(|(_, row)| row.place.is_inside(&cx.place));
    rows.filter_map(|(key, row)| Some((RowKey::new(kinds::TABLE_DELIVERY, key), row.read_in_form::<Delivery>().ok()?)))
}

/// `channels.read`. Every row is read through this act's view: Memory's rows and the deliveries (a table with a
/// reader rule) are narrowed there, and each answer is cut to the call's place.
pub(super) fn read(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ReadArgs) -> Result<Answer, Refusal> {
    let answer = match args {
        ReadArgs::Threads => {
            let filter = Filter { kinds: vec![kinds::THREAD], inside: Some(cx.place), ..Filter::default() };
            let seen = core.memory().read_rows(view, &TABLE_RECORD, &filter, 0);
            ReadAnswer::Threads(seen.into_iter().filter_map(|seen| Some((seen.key, thread_of(&seen.row.read::<RecordBody>()?.fields)?))).collect())
        }
        ReadArgs::Deliveries { turn } => ReadAnswer::Deliveries(deliveries(cx, view).filter(|(_, delivery)| delivery.turn == turn).collect()),
        ReadArgs::DeliveriesIn { state } => ReadAnswer::Deliveries(deliveries(cx, view).filter(|(_, delivery)| delivery.state == state).collect()),
        ReadArgs::Carried { platform } => ReadAnswer::Carried(describe(core, &platform)?),
    };
    Ok(done(&answer, Batch::new()))
}
