//! The taking-in side, on a maker's vault: `feedback.take` lands a note or a bundle that came in as
//! `feedback.arrived`; `feedback.arrived.list` and `feedback.sent.list` read. What arrives is evidence from an
//! outside source and proposes only; the caller is answered an id and nothing of the vault.

use super::bundle::{DeliveryRow, bundle_refused};
use super::{FeedbackBody, done, encode};
use crate::bundle_codec::{BundleEncoding, bundle_digest, decode_bundle};
use crate::forms::{ArrivedHow, ArrivedSeen, ListArgs, SentSeen, TakeArgs, Taken};
use crate::inbox_intake::{FloodWindow, SenderAddress, plain_note};
use crate::{keys, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Filter, NewRecord, RecordBody, RecordId, Source, TABLE_RECORD, Writer, WriterClass, WriteContext};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One page of a list when the caller names no count, and the most one answer carries: ceilings of the code.
const LIST_PAGE: usize = 256;
const LIST_AT_MOST: usize = 4096;

/// The flood window of one place as its row holds it: a start in seconds and counts by bucket. A bucket is a
/// fingerprint of the sender's bucket of addresses, never the address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
struct FloodRow {
    started_at: u64,
    all: u32,
    by_sender: Vec<(Option<SenderAddress>, u32)>,
}

fn flood_key(cx: &ActContext) -> RowKey {
    RowKey::new(kinds::TABLE_FLOOD, postcard::to_allocvec(&cx.place).expect("a place encodes"))
}

/// The bucket a sender is counted under: the act's proved caller, fingerprinted. The Gate fills the caller from
/// what it proved; nothing of the input says who sends, so a caller cannot name itself a new sender. (The old
/// bucket of a network address, an IPv6 sender by its /64, is `inbox_intake::sender_bucket`: the body is told
/// no address, and a caller from outside with no Grant is need G16.)
fn bucket_of(cx: &ActContext) -> Option<SenderAddress> {
    let mut key = [0u8; 16];
    key.copy_from_slice(&Id::of(purposes::SENDER, &[&cx.actor.id.to_stored()]).to_stored()[1..17]);
    Some(key)
}

/// `feedback.take`: the flood count is asked before anything of the note is read; besides it only a shut inbox
/// and what is no note (no words, or bytes that are no bundle) are refused. The pack holds no bound of bytes.
pub(super) fn take(body: &FeedbackBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: TakeArgs) -> Result<Answer, Refusal> {
    if !body.switch(cx, &keys::INBOX_OPEN) {
        return Err(Refusal::new(words::INBOX_SHUT, "this vault takes in no feedback from outside: the Setting feedback.inbox.open lets a note in"));
    }
    let key = flood_key(cx);
    let stored = view.get(&key).filter(|row| row.kind == kinds::FLOOD && row.place == cx.place);
    let kept: FloodRow = stored.as_ref().and_then(|row| row.read_in_form().ok()).unwrap_or_default();
    let mut window = FloodWindow { started_at: kept.started_at, all: kept.all, by_sender: kept.by_sender.into_iter().collect() };
    // Counted whether or not a count is set, so that one the Owner sets binds within the hour he sets it.
    if let Err(shed) = window.admit_bucket(
        bucket_of(cx),
        cx.at.0 / 1000,
        body.cap(cx, &keys::INBOX_FLOOD_PER_SENDER),
        body.cap(cx, &keys::INBOX_FLOOD_ALL),
    ) {
        return Err(Refusal::new(words::INBOX_FLOOD, format!("the inbox took its hour's notes: try again in {} seconds (the Settings feedback.inbox.flood.per_sender and feedback.inbox.flood.all hold the numbers)", shed.retry_after_seconds)));
    }
    let mut by_sender: Vec<_> = window.by_sender.into_iter().collect();
    by_sender.sort();
    let flood = Draft::in_form(key.clone(), kinds::FLOOD, cx.place, &FloodRow { started_at: window.started_at, all: window.all, by_sender }).map_err(|_| Refusal::new(words::INBOX_FLOOD, "the flood window does not write in its stored form"))?;
    let expected = stored.map_or(Expected::Absent, |row| Expected::Version(row.version()));

    let (how, text, mut fields) = match (args.bundle, args.encoding) {
        (Some(bytes), Some(token)) if args.note.is_none() && args.category.is_none() => {
            let encoding = BundleEncoding::from_token(&token).map_err(bundle_refused)?;
            // A hop's relation was a name of the old engine's closed list of edge kinds. Here it is to be one of
            // this pack's own declared relations; none is declared until the diagnosis is built, so a bundle that
            // carries hops is refused (the stricter side).
            let bundle = decode_bundle(encoding, &bytes, &|_| false).map_err(bundle_refused)?;
            let mut fields = BTreeMap::from([("digest".to_string(), bundle_digest(encoding, &bytes)), ("encoding".to_string(), token), ("category".to_string(), category_word(&bundle.category))]);
            if let Some(proposal) = bundle.proposal {
                fields.extend([("problem".to_string(), proposal.problem), ("fix".to_string(), proposal.fix)]);
            }
            (ArrivedHow::Bundle, bundle.user_note.unwrap_or_default(), fields)
        }
        (None, None) => {
            let note = plain_note(args.note, args.category.as_deref()).map_err(|why| Refusal::new(words::NOTE_REFUSED, format!("the note is refused: {why:?}")))?;
            let mut fields = BTreeMap::from([("digest".to_string(), Id::of(purposes::DIGEST, &[note.text.as_bytes()]).to_hex())]);
            if let Some(category) = note.category {
                fields.insert("category".to_string(), category_word(&category));
            }
            (ArrivedHow::Note, note.text, fields)
        }
        _ => return Err(Refusal::new(words::NOTE_REFUSED, "a bundle comes with its encoding's token and nothing else, and a note with neither")),
    };
    fields.insert("how".to_string(), if how == ArrivedHow::Bundle { "bundle" } else { "note" }.to_string());
    // What arrives is the outside's: the record says so whoever handed it in, and it claims no person.
    let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Outside }, at: cx.at };
    let origin = Id::of(purposes::ARRIVED, &[&cx.act.to_stored()]).to_stored().to_vec();
    // A stranger's words are written where only their readers stand. Memory shows a record to every reader
    // whose reach covers its place and whose floor reaches its band, so the band is the sealed one: the Owner
    // reads what arrived, and nobody else does, by Memory's search or by this pack's list. AN ADMIN READS
    // NOTHING OF IT until a record kind can name its readers (request MAKER-N5).
    let new = NewRecord {
        place: cx.place,
        text,
        fields,
        source: Source::ToolOutput,
        level: level::SEALED,
        written_from: Vec::new(),
        origin,
        occurred: None,
    };
    let (RecordId(arrived), put) = core.memory().put_record(view, body.kind(&kinds::ARRIVED), &writer, new)?;
    done(&Taken { arrived }, put.and(Batch::new().expect(key, expected).put(flood)))
}

fn category_word(category: &crate::bundle_codec::FeedbackCategory) -> String {
    serde_json::to_value(category).ok().and_then(|word| word.as_str().map(str::to_string)).unwrap_or_default()
}

fn how_many(args: &ListArgs) -> Result<usize, Refusal> {
    let count = args.count.map_or(LIST_PAGE, |count| count as usize);
    if count > LIST_AT_MOST { Err(Refusal::new(words::OVER_BOUND, format!("one answer carries at most {LIST_AT_MOST} rows"))) } else { Ok(count) }
}

/// `feedback.arrived.list`: what came in at the call's place, newest first. The rows are read through the
/// caller's own view: a caller the sealed band is shut to (everyone but the Owner) is answered no row.
pub(super) fn arrived_list(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ListArgs) -> Result<Answer, Refusal> {
    let count = how_many(&args)?;
    let mut seen = core.memory().read_rows(view, &TABLE_RECORD, &Filter { kinds: vec![kinds::ARRIVED], inside: Some(cx.place), ..Filter::default() }, 0);
    seen.sort_by(|a, b| (b.row.stamp.when, &a.key).cmp(&(a.row.stamp.when, &b.key)));
    let arrived: Vec<ArrivedSeen> = seen
        .into_iter()
        .filter_map(|seen| {
            let record: RecordBody = seen.row.read()?;
            let how = if record.fields.get("how").map(String::as_str) == Some("bundle") { ArrivedHow::Bundle } else { ArrivedHow::Note };
            Some(ArrivedSeen { arrived: Id::from_stored(&seen.key.key)?, how, digest: record.fields.get("digest").cloned().unwrap_or_default(), text: record.text, category: record.fields.get("category").cloned(), at: seen.row.stamp.when })
        })
        .take(count)
        .collect();
    Ok(Answer { output: encode(&arrived), ..Answer::default() })
}

/// `feedback.sent.list`: the sends at the call's place and where each stands, newest first. No word of content.
pub(super) fn sent_list(cx: &ActContext, view: &dyn View, args: ListArgs) -> Result<Answer, Refusal> {
    let count = how_many(&args)?;
    let mut rows: Vec<DeliveryRow> = view.scan(&kinds::TABLE_DELIVERY, b"").into_iter().filter(|(_, row)| row.kind == kinds::DELIVERY && row.place.is_inside(&cx.place)).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    rows.sort_by(|a, b| (b.at, a.record).cmp(&(a.at, b.record)));
    let sent: Vec<SentSeen> = rows.into_iter().take(count).map(|row| SentSeen { row: row.record, what: row.what, maker: row.maker, digest: row.digest, state: row.state, sends: row.sends, at: row.at }).collect();
    Ok(Answer { output: encode(&sent), ..Answer::default() })
}

