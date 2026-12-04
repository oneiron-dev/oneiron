//! A turn that arrives in parts: `talk.stream.begin` puts the stream's row and arms its one deadline, each
//! `talk.stream.append` saves a part and arms the deadline again, and `finish`, `cancel` or the deadline's firing
//! hand the saved text over as ONE turn and drop the rows in that commit. The rows stay on the machine that takes
//! the stream; they are keyed under the writer and go with an erase of that person.

use super::kept::{self, Ask};
use super::{Call, done, refuse};
use crate::forms::{End, PartArgs, QuoteArgs, StreamAppendArgs, StreamBeginArgs, StreamEndArgs, StreamEnded, StreamSeen, TurnPlacing};
use crate::stream_text::{idle_at, part_key, stream_id, stream_key};
use crate::turn_plan::{self, PostAsk, StreamRead};
use crate::{PACK, keys, kinds, receipts, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use core_pack_api::{Answer, armed_about};
use serde::{Deserialize, Serialize};

/// The row of an open stream (`talk.stream`): where its turn will be written, counts and moments. The text is in
/// its parts' rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StreamRow {
    pub stream: Id,
    pub writer: Id,
    pub placing: TurnPlacing,
    /// The one quote of the turn's text (old FIX 2028: one quote for each message), proved when the turn is written.
    pub quote: Option<QuoteArgs>,
    pub parts: u32,
    pub bytes: u64,
    pub begun_at: Moment,
    pub idle_at: Moment,
}

/// One saved part (`talk.stream.part`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PartRow {
    pub text: String,
}

fn unreadable(what: &str) -> Refusal {
    refuse(words::INPUT_UNREADABLE, format!("{what} does not encode"))
}

fn no_such_stream() -> Refusal {
    refuse(words::NO_SUCH_STREAM, "no stream of this writer is open under that id at this place on this machine".into())
}

/// The open stream at `key`, cut to the call's place: a row out of reach reads as one that is not there.
fn open_stream(call: &Call<'_>, key: &RowKey) -> Option<(Row, StreamRow)> {
    let row = call.view.get(key).filter(|row| row.kind == kinds::STREAM && row.place.is_inside(&call.cx.place))?;
    let stream = row.read_in_form::<StreamRow>().ok()?;
    Some((row, stream))
}

fn seen(row: &StreamRow) -> StreamSeen {
    StreamSeen { stream: row.stream, parts: row.parts, bytes: row.bytes, idle_at: row.idle_at }
}

fn put(key: &RowKey, place: Place, row: &StreamRow) -> Result<Draft, Refusal> {
    Draft::in_form(key.clone(), kinds::STREAM, place, row).map_err(|_| unreadable("the stream's row"))
}

/// `talk.stream.begin`: the stream's row at the room's place, and its deadline.
pub(crate) fn begin(call: &Call<'_>, args: StreamBeginArgs) -> Result<Answer, Refusal> {
    let quoting = PartArgs { text: String::new(), quote: args.quote };
    let cx = call.cx;
    turn_plan::check_ask(&args.placing, std::slice::from_ref(&quoting), true, call.body.ceilings(cx)?).map_err(kept::refused)?;
    // The saved text is keyed under its writer and goes with an erase of that person, and an author is never taken
    // from the input. A human and an agent that are the proved actor of their own act begin a stream. A machine's
    // or a pack's own act has no such person: its saved text would be reached by no erase.
    // NEED[G34]: an agent's reply that arrives in parts through a seat's bridge is a carried call; nothing is built for it.
    if cx.actor.kind != HolderKind::Person {
        return Err(refuse(words::NOT_IN_ROOM, "a stream is begun by the person or the agent whose turn it is, as the proved actor of the act: its saved text is kept under that writer and goes with their erase. This act is a machine's or a pack's own, and an author is never taken from the input".into()));
    }
    let stream = stream_id(cx.act);
    let key = stream_key(cx.actor.id, stream);
    let row = StreamRow { stream, writer: cx.actor.id, placing: args.placing, quote: args.quote, parts: 0, bytes: 0, begun_at: cx.at, idle_at: idle_at(cx.at, call.body.int(cx, &keys::STREAM_IDLE_AFTER)?) };
    let batch = Batch::new().put(put(&key, cx.place, &row)?);
    Ok(done(&seen(&row), batch).arming(verbs::STREAM_END_IDLE, key, row.idle_at).ending_in(receipts::ARRIVING))
}

/// `talk.stream.append`: the part is saved under the next order, and the deadline moves. An empty text saves no
/// part and only moves the deadline (the old keep-alive). The batch expects the stream's row as it was read, so two
/// appends that read the same count cannot both take one order.
pub(crate) fn append(call: &Call<'_>, args: StreamAppendArgs) -> Result<Answer, Refusal> {
    let cx = call.cx;
    let key = stream_key(cx.actor.id, args.stream);
    let (stored, mut row) = open_stream(call, &key).ok_or_else(no_such_stream)?;
    let mut batch = Batch::new().expect(key.clone(), Expected::Version(stored.version()));
    if !args.text.is_empty() {
        let most = call.body.most(cx, &keys::STREAM_PARTS_MAX)?;
        if usize::try_from(row.parts).unwrap_or(usize::MAX) >= most {
            return Err(kept::refused(turn_plan::PlanRefused::TooMany { key: keys::STREAM_PARTS_MAX, most, what: "the parts one stream saves are" }));
        }
        batch = batch.put(Draft::in_form(part_key(&key, row.parts), kinds::STREAM_PART, stored.place, &PartRow { text: args.text.clone() }).map_err(|_| unreadable("the part's row"))?);
        row.parts = row.parts.saturating_add(1);
        row.bytes = row.bytes.saturating_add(args.text.len() as u64);
    }
    row.idle_at = idle_at(cx.at, call.body.int(cx, &keys::STREAM_IDLE_AFTER)?);
    batch = batch.put(put(&key, stored.place, &row)?);
    Ok(done(&seen(&row), batch).arming(verbs::STREAM_END_IDLE, key, row.idle_at).ending_in(receipts::ARRIVING))
}

/// `talk.stream.finish` (complete) and `talk.stream.cancel` (incomplete): only the stream's own writer finds it,
/// because the key begins with the caller's id.
pub(crate) fn end_by_its_writer(call: &Call<'_>, args: StreamEndArgs, end: End) -> Result<Answer, Refusal> {
    let key = stream_key(call.cx.actor.id, args.stream);
    let (stored, row) = open_stream(call, &key).ok_or_else(no_such_stream)?;
    end_stream(call, key, stored.version(), row, end)
}

/// `talk.stream.end_idle`, the firing of a stream's deadline: the turn from the saved text, incomplete. A stream
/// that ended since, or that took a part since this deadline was armed, is left alone: its own deadline stands.
pub(crate) fn end_idle(call: &Call<'_>, input: &[u8]) -> Result<Answer, Refusal> {
    if !call.cx.is_own_act_of(&PACK) {
        return Err(refuse(words::NO_SUCH_STREAM, "a deadline's firing ends an idle stream; its writer ends it with talk.stream.cancel".into()));
    }
    let key = armed_about(input)?;
    match open_stream(call, &key) {
        Some((stored, row)) if row.idle_at <= call.cx.at => end_stream(call, key, stored.version(), row, End::Incomplete),
        _ => Ok(done(&StreamEnded { posted: None }, Batch::new())),
    }
}

/// The saved parts, in order, as the one text of the turn, and every row of the stream to drop with its write. A
/// stream that saved no text writes no turn (old FIX 3152: a stream that never started leaves nothing): its row is
/// dropped here, and its deadline ends with the row. Either way the batch expects the stream's row at the version
/// this act read: of two ends of one stream (two finishes, a finish and the deadline's firing) one commits, and an
/// end never drops a row that an append has since added a part under.
fn end_stream(call: &Call<'_>, key: RowKey, version: Id, row: StreamRow, end: End) -> Result<Answer, Refusal> {
    let mut text = String::new();
    let mut dropping = vec![key.clone()];
    for order in 0..row.parts {
        let part = part_key(&key, order);
        let saved = call.view.get(&part).and_then(|stored| stored.read_in_form::<PartRow>().ok());
        // A stream never ends short of a part it counted: the text would be written with a hole and its rows dropped.
        text.push_str(&saved.ok_or_else(|| refuse(words::NO_SUCH_STREAM, format!("part {order} of the stream is not shown to this act")))?.text);
        dropping.push(part);
    }
    if text.is_empty() {
        return Ok(done(&StreamEnded { posted: None }, Batch::new().expect(key.clone(), Expected::Version(version)).delete(key)));
    }
    let ask = PostAsk { writer: row.writer, at: call.cx.at, act: call.cx.act, placing: row.placing, parts: vec![PartArgs { text, quote: row.quote }], end, asks_again: None, may_be_empty: false, from_stream: Some(StreamRead { writer: row.writer, stream: row.stream, version }) };
    kept::keep(call, Ask::Post { ask: Box::new(ask), dropping, disarming: Some(key) })
}
