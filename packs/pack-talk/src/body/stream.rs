//! A turn that arrives in parts: `talk.stream.begin` puts the stream's row and arms its one deadline, each
//! `talk.stream.append` saves a part and arms the deadline again, and `finish`, `cancel` or the deadline's firing
//! hand the saved text over as ONE turn and drop the rows in that commit. The rows stay on the machine that takes
//! the stream; they are keyed under the writer and go with an erase of that person. Nothing is refused for size:
//! an append that brings the saved text past `talk.message.split_at` plans a FLUSH (`flush`), so no act holds more
//! than one message's bound and one part.

use super::kept::{self, Ask};
use super::{Call, done, refuse};
use crate::forms::{
    Addressed, End, PartArgs, QuoteArgs, StreamAppendInput, StreamBeginArgs, StreamEndArgs,
    StreamEnded, StreamFrame, StreamProgress, StreamSeen, StreamSegment, TurnPlacing, ViewPart,
};
use crate::kept_forms::{turn_of, turn_row_key};
use crate::stream_text::{
    NEVER, flush_cut, idle_at, part_key, stream_id, stream_key, turn_of_stream,
};
use crate::turn_files::PlacedView;
use crate::turn_messages::valid_view;
use crate::turn_plan::{self, HandOver, PostAsk, RosterMember, StreamRead};
use crate::{PACK, keys, kinds, receipts, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActInput, Answer, InnerCall, READ_ROSTER, ScopeRoster, ScopeRosterQuery, armed_about,
};
use serde::{Deserialize, Serialize};

/// The row of an open stream (`talk.stream`): where its turn will be written, counts and moments. The text is in
/// its parts' rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StreamRow {
    pub stream: Id,
    pub writer: Id,
    /// New drafts store only `Addressed::Person`. Keep the wire form for older drafts.
    pub placing: TurnPlacing,
    /// The one quote of the turn's text (old FIX 2028: one quote for each message), proved when the turn is written.
    pub quote: Option<QuoteArgs>,
    pub parts: u32,
    pub bytes: u64,
    pub begun_at: Moment,
    pub idle_at: Moment,
    /// The ONE turn the stream's text goes to, named from the begin on: the turn the stream goes on with
    /// (`placing.continues`), else the turn its first hand-over writes (`stream_text::turn_of_stream`).
    pub turn: Id,
    /// A flush has posted the stream's first messages: the turn stands, and the quote sat on the first of them.
    pub flushed: bool,
    /// A framed stream preserves segment boundaries. Legacy streams still flush plain text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub framed: bool,
}

impl StreamRow {
    fn begun(
        stream: Id,
        writer: Id,
        mut placing: TurnPlacing,
        quote: Option<QuoteArgs>,
        at: Moment,
        idle_at: Moment,
    ) -> StreamRow {
        let turn = placing.continues.unwrap_or_else(|| turn_of_stream(stream));
        if placing.continues.is_some() {
            // Begin verified that this was only a replay of the turn's own addressing.
            placing.addressed.clear();
        }
        StreamRow {
            stream,
            writer,
            placing,
            quote,
            parts: 0,
            bytes: 0,
            begun_at: at,
            idle_at,
            turn,
            flushed: false,
            framed: false,
        }
    }

    /// The post that hands saved text over: by the stream's writer, into the stream's ONE turn. While that turn
    /// does not stand (no `continues` at the begin, no flush yet) the post writes it, at the stream's placing. From
    /// then on the post goes on with it: a turn gone on with is neither answered once nor made again a second
    /// time, and a stream that continues a turn (whether flushed or opened with `continues`,
    /// including pre-upgrade drafts that still hold `addressed`) clears `addressed` on hand-over.
    /// Only the first publish of a new turn checks the saved recipients against the current roster.
    /// The quote sits on the first message the stream posts.
    fn hand_over(&self, version: Id, at: Moment, act: Id, text: String, by: HandOver) -> PostAsk {
        let placing = match self.flushed || self.placing.continues.is_some() {
            true => TurnPlacing {
                continues: Some(self.turn),
                once_for: None,
                regenerates: None,
                addressed: Vec::new(),
                ..self.placing.clone()
            },
            false => self.placing.clone(),
        };
        let end = if by == HandOver::Finish {
            End::Complete
        } else {
            End::Incomplete
        };
        let from_stream = Some(StreamRead {
            writer: self.writer,
            stream: self.stream,
            version,
            turn: self.turn,
            by,
        });
        PostAsk {
            writer: self.writer,
            at,
            act,
            placing,
            parts: vec![PartArgs {
                text,
                quote: self.quote.filter(|_| !self.flushed),
            }],
            end,
            asks_again: None,
            may_be_empty: false,
            mark: None,
            from_stream,
        }
    }

    /// The row after a flush that kept `kept` bytes as the stream's one part.
    fn after_a_flush(mut self, kept: usize, idle_at: Moment) -> StreamRow {
        (self.parts, self.bytes, self.idle_at, self.flushed) = (1, kept as u64, idle_at, true);
        self
    }
}

/// One saved part (`talk.stream.part`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PartRow {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<StreamFrame>,
}

fn unreadable(what: &str) -> Refusal {
    refuse(words::INPUT_UNREADABLE, format!("{what} does not encode"))
}

fn no_such_stream() -> Refusal {
    refuse(
        words::NO_SUCH_STREAM,
        "no stream of this writer is open under that id at this place on this machine".into(),
    )
}

/// The open stream at `key`, cut to the act's place: a row out of reach reads as one that is not there. So a
/// caller whose frame names a place that does not hold the stream's row (`finish`, `cancel` and `append` are
/// judged at the place their input names, the room's) is answered as if there were none; and what an end or a
/// flush writes is written at the ROW's own place, the room's, never at a wider one a frame named.
fn open_stream(call: &Call<'_>, key: &RowKey) -> Option<(Row, StreamRow)> {
    let row = call
        .view
        .get(key)
        .filter(|row| row.kind == kinds::STREAM && row.place.is_inside(&call.cx.place))?;
    let stream = row.read_in_form::<StreamRow>().ok()?;
    Some((row, stream))
}

fn seen(row: &StreamRow) -> StreamSeen {
    StreamSeen {
        stream: row.stream,
        parts: row.parts,
        bytes: row.bytes,
        idle_at: row.idle_at,
    }
}

fn put(key: &RowKey, place: Place, row: &StreamRow) -> Result<Draft, Refusal> {
    Draft::in_form(key.clone(), kinds::STREAM, place, row)
        .map_err(|_| unreadable("the stream's row"))
}

/// Use the same scoped read as a post. Only a handle needs People's labels and aliases.
fn resolve_at_begin(call: &Call<'_>, placing: &TurnPlacing) -> Result<Vec<Id>, Refusal> {
    let labels = placing
        .addressed
        .iter()
        .any(|a| matches!(a, Addressed::Handle(_)));
    let query = ScopeRosterQuery {
        of: placing.room,
        within: Window::ALWAYS,
        labels,
    };
    let frame = ActInput {
        args: postcard::to_allocvec(&query).expect("plain data"),
        ..ActInput::default()
    };
    call.view.inner_read();
    let roster: Option<ScopeRoster> = match call.core.call_verb(&READ_ROSTER, &frame.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "the roster's answer does not decode".into(),
            )
        })?,
        InnerCall::Refused(refusal) => return Err(refusal),
        _ => None,
    };
    let (members, aliases) = roster.map(|r| (r.members, r.aliases)).unwrap_or_default();
    let current: Vec<_> = members
        .into_iter()
        .filter(|member| member.in_now)
        .map(|member| RosterMember {
            person: member.who,
            handles: member.label.into_iter().collect(),
        })
        .collect();
    turn_plan::resolve_addressed_with_aliases(&current, &aliases, &placing.addressed)
        .map_err(kept::refused)
}

/// `talk.stream.begin`: the stream's row at the room's place, and its deadline.
pub(crate) fn begin(call: &Call<'_>, args: StreamBeginArgs) -> Result<Answer, Refusal> {
    let quoting = PartArgs {
        text: String::new(),
        quote: args.quote,
    };
    let cx = call.cx;
    turn_plan::check_ask(
        &args.placing,
        std::slice::from_ref(&quoting),
        true,
        call.body.ceilings(cx)?,
    )
    .map_err(kept::refused)?;
    // The saved text is keyed under its writer and goes with an erase of that person, and an author is never taken
    // from the input. A human and an agent that are the proved actor of their own act begin a stream. A machine's
    // or a pack's own act has no such person: its saved text would be reached by no erase.
    // NEED[G34]: an agent's reply that arrives in parts through a seat's bridge is a carried call; nothing is built for it.
    if cx.actor.kind != HolderKind::Person {
        return Err(refuse(words::NOT_IN_ROOM, "a stream is begun by the person or the agent whose turn it is, as the proved actor of the act: its saved text is kept under that writer and goes with their erase. This act is a machine's or a pack's own, and an author is never taken from the input".into()));
    }
    let mut placing = args.placing;
    if !placing.addressed.is_empty() {
        let people = resolve_at_begin(call, &placing)?;
        if let Some(continued) = placing.continues {
            let key = turn_row_key(placing.room, continued);
            let (turn, ..) = call
                .view
                .get(&key)
                .and_then(|row| turn_of(&row))
                .ok_or_else(|| {
                    refuse(words::LINK_REFUSED, turn_plan::CONTINUED_NOT_SHOWN.into())
                })?;
            turn_plan::check_continued_address(&turn, &people).map_err(kept::refused)?;
        } else {
            placing.addressed = people.into_iter().map(Addressed::Person).collect();
        }
    }
    let stream = stream_id(cx.act);
    let key = stream_key(cx.actor.id, stream);
    let idle_at = next_idle_end(call)?;
    let row = StreamRow::begun(stream, cx.actor.id, placing, args.quote, cx.at, idle_at);
    let batch = Batch::new().put(put(&key, cx.place, &row)?);
    Ok(armed(done(&seen(&row), batch), key, row.idle_at).ending_in(receipts::ARRIVING))
}

/// `talk.stream.append`: the part is saved under the next order, and the deadline moves. An empty text saves no
/// part and only moves the deadline (the old keep-alive). The batch expects the stream's row as it was read, so two
/// appends that read the same count cannot both take one order. A part that brings the saved text past
/// `talk.message.split_at` is not saved beside the others: the append flushes (`flush`).
pub(crate) fn append(call: &Call<'_>, args: StreamAppendInput) -> Result<Answer, Refusal> {
    let cx = call.cx;
    let key = stream_key(cx.actor.id, args.stream);
    let (stored, mut row) = open_stream(call, &key).ok_or_else(no_such_stream)?;
    if row.framed || args.frame.is_some() {
        return append_frame(call, key, stored, row, args);
    }
    let mut batch = Batch::new().expect(key.clone(), Expected::Version(stored.version()));
    if !args.text.is_empty() {
        // The flush comes first: it leaves the stream one saved part, so a part that flushes is never one too many.
        let split_at =
            usize::try_from(call.body.int(cx, &keys::MESSAGE_SPLIT_AT)?).unwrap_or(usize::MAX);
        if row.bytes.saturating_add(args.text.len() as u64) > split_at as u64 {
            let (mut text, dropping) = saved_text(call, &key, &row)?;
            text.push_str(&args.text);
            // A text that is still one piece (one character longer than a split of 0 to 3) has no cut: its part is
            // saved as before, and no empty text is handed over.
            if let Some(cut) = flush_cut(&text, split_at) {
                return flush(call, key, stored, row, text.split_at(cut), dropping);
            }
        }
        let most = call.body.most(cx, &keys::STREAM_PARTS_MAX)?;
        if usize::try_from(row.parts).unwrap_or(usize::MAX) >= most {
            return Err(kept::refused(turn_plan::PlanRefused::TooMany {
                key: keys::STREAM_PARTS_MAX,
                most,
                what: "the parts one stream saves are",
            }));
        }
        let added = args.text.len() as u64;
        let part = PartRow {
            text: args.text,
            frame: None,
        };
        let draft = Draft::in_form(
            part_key(&key, row.parts),
            kinds::STREAM_PART,
            stored.place,
            &part,
        );
        batch = batch.put(draft.map_err(|_| unreadable("the part's row"))?);
        row.parts = row.parts.saturating_add(1);
        row.bytes = row.bytes.saturating_add(added);
    }
    row.idle_at = next_idle_end(call)?;
    batch = batch.put(put(&key, stored.place, &row)?);
    Ok(armed(done(&seen(&row), batch), key, row.idle_at).ending_in(receipts::ARRIVING))
}

fn bad_frame() -> Refusal {
    refuse(
        words::LINK_REFUSED,
        "conflicting, out-of-order or invalid stream segment".into(),
    )
}

/// Only publish a segment once its last frame validates. On error the previous frames
/// and preview stay intact; a corrected final fragment can still complete the segment.
#[derive(Default)]
struct Preview {
    segments: Vec<StreamSegment>,
    text: String,
    view: String,
    pending: bool,
}

impl Preview {
    fn push(&mut self, part: &PartRow, sequence: u32) -> Result<(), Refusal> {
        let frame = part.frame.as_ref().ok_or_else(bad_frame)?;
        if frame.sequence != sequence {
            return Err(bad_frame());
        }
        self.text.push_str(&part.text);
        self.view.push_str(&frame.view_fragment);
        self.pending = !frame.end;
        if frame.end {
            if self.text.is_empty() {
                return Err(bad_frame());
            }
            let view = if self.view.is_empty() {
                None
            } else {
                let plan: ViewPart = serde_json::from_str(&self.view).map_err(|_| bad_frame())?;
                if !valid_view(&self.text, &plan) {
                    return Err(bad_frame());
                }
                self.view.clear();
                Some(plan)
            };
            self.segments.push(StreamSegment {
                text: std::mem::take(&mut self.text),
                view,
            });
        }
        Ok(())
    }
}

fn part_prefix(key: &RowKey) -> Vec<u8> {
    let mut prefix = Vec::with_capacity(key.key.len() + 1);
    prefix.extend_from_slice(&key.key);
    prefix.push(b'/');
    prefix
}

fn preview(call: &Call<'_>, key: &RowKey, count: u32) -> Result<Preview, Refusal> {
    Ok(preview_with_keys(call, key, count, false)?.0)
}

fn preview_with_keys(
    call: &Call<'_>,
    key: &RowKey,
    count: u32,
    collect_keys: bool,
) -> Result<(Preview, Vec<RowKey>), Refusal> {
    let mut preview = Preview::default();
    if count == 0 {
        return Ok((preview, Vec::new()));
    }
    let prefix = part_prefix(key);
    let scanned = call.view.scan(&kinds::STREAM_PART, &prefix);
    let mut keys = if collect_keys {
        Vec::with_capacity(scanned.len().min(count as usize))
    } else {
        Vec::new()
    };
    let mut expected = 0u32;
    for (raw_key, row) in scanned {
        if raw_key.len() != prefix.len() + 4 {
            continue;
        }
        let order = u32::from_be_bytes([
            raw_key[prefix.len()],
            raw_key[prefix.len() + 1],
            raw_key[prefix.len() + 2],
            raw_key[prefix.len() + 3],
        ]);
        if order >= count {
            break;
        }
        if order != expected {
            return Err(no_such_stream());
        }
        let part = row
            .read_in_form::<PartRow>()
            .map_err(|_| no_such_stream())?;
        preview.push(&part, order)?;
        if collect_keys {
            keys.push(RowKey::new(kinds::STREAM_PART, raw_key));
        }
        expected += 1;
    }
    if expected != count {
        return Err(no_such_stream());
    }
    Ok((preview, keys))
}

fn append_frame(
    call: &Call<'_>,
    key: RowKey,
    stored: Row,
    mut row: StreamRow,
    args: StreamAppendInput,
) -> Result<Answer, Refusal> {
    if !row.framed && (row.parts != 0 || row.flushed) {
        return Err(bad_frame());
    }
    let mut batch = Batch::new().expect(key.clone(), Expected::Version(stored.version()));
    let mut shown = preview(call, &key, row.parts)?;
    let incoming = PartRow {
        text: args.text,
        frame: args.frame,
    };
    if let Some(frame) = &incoming.frame {
        let part = part_key(&key, frame.sequence);
        if frame.sequence < row.parts {
            let saved = call
                .view
                .get(&part)
                .and_then(|r| r.read_in_form::<PartRow>().ok());
            if saved.as_ref() != Some(&incoming) {
                return Err(bad_frame());
            }
        } else {
            let most = call.body.most(call.cx, &keys::STREAM_PARTS_MAX)?;
            if row.parts as usize >= most {
                return Err(kept::refused(turn_plan::PlanRefused::TooMany {
                    key: keys::STREAM_PARTS_MAX,
                    most,
                    what: "the parts one stream saves are",
                }));
            }
            shown.push(&incoming, row.parts)?;
            // Reserve a part for the open segment: cancel and idle keep its unfinished prose.
            let projected_parts = shown.segments.len() + usize::from(shown.pending);
            let most = call.body.most(call.cx, &keys::TURN_PARTS_MAX)?;
            if projected_parts > most {
                return Err(kept::refused(turn_plan::PlanRefused::TooMany {
                    key: keys::TURN_PARTS_MAX,
                    most,
                    what: "the parts of one post are",
                }));
            }
            let draft = Draft::in_form(part.clone(), kinds::STREAM_PART, stored.place, &incoming)
                .map_err(|_| unreadable("the stream frame"))?;
            batch = batch.expect(part, Expected::Absent).put(draft);
            row.framed = true;
            row.parts = row.parts.checked_add(1).ok_or_else(bad_frame)?;
            row.bytes = row.bytes.saturating_add(incoming.text.len() as u64);
        }
    } else if !incoming.text.is_empty() {
        return Err(bad_frame());
    }
    row.idle_at = next_idle_end(call)?;
    batch = batch.put(put(&key, stored.place, &row)?);
    let progress = StreamProgress {
        stream: row.stream,
        parts: row.parts,
        bytes: row.bytes,
        idle_at: row.idle_at,
        segments: shown.segments,
    };
    Ok(armed(done(&progress, batch), key, row.idle_at).ending_in(receipts::ARRIVING))
}

/// When a stream that took a part in this act is ended as idle: `talk.stream.idle_after` from now, and never while
/// that key is not set. For its writer's acts alone: the values of the pack's own act hold no person's (`next_look`).
fn next_idle_end(call: &Call<'_>) -> Result<Moment, Refusal> {
    let after = call.body.int(call.cx, &keys::STREAM_IDLE_AFTER)?;
    Ok(idle_at(call.cx.at, after))
}

/// The answer with the stream's one deadline armed; a stream that is never ended as idle has none. One armed while
/// the key was set stays, and its firing finds the row's later moment and leaves the stream alone.
fn armed(answer: Answer, key: RowKey, idle_at: Moment) -> Answer {
    if idle_at == NEVER {
        return answer;
    }
    answer.arming(verbs::STREAM_END_IDLE, key, idle_at)
}

/// An append that brings the stream's saved text past `talk.message.split_at`: the text up to the last piece is
/// posted in this act as the next messages of the stream's ONE turn (incomplete), every saved part is dropped in
/// that batch, and what is left (one piece, never empty) is saved again as the stream's one part. The stream goes
/// on and its deadline moves.
fn flush(
    call: &Call<'_>,
    key: RowKey,
    stored: Row,
    row: StreamRow,
    (posting, keeping): (&str, &str),
    mut dropping: Vec<RowKey>,
) -> Result<Answer, Refusal> {
    let cx = call.cx;
    let ask = row.hand_over(
        stored.version(),
        cx.at,
        cx.act,
        posting.to_string(),
        HandOver::Flush,
    );
    let row = row.after_a_flush(keeping.len(), next_idle_end(call)?);
    let part = PartRow {
        text: keeping.to_string(),
        frame: None,
    };
    let zero_key = part_key(&key, 0);
    let kept_part = Draft::in_form(zero_key.clone(), kinds::STREAM_PART, stored.place, &part)
        .map_err(|_| unreadable("the part's row"))?;
    dropping.retain(|dropped| *dropped != zero_key);
    let flushed = Some(postcard::to_allocvec(&seen(&row)).expect("plain data"));
    let putting = vec![put(&key, stored.place, &row)?, kept_part];
    let stream = kept::StreamRows {
        place: stored.place,
        dropping,
        putting,
        disarming: None,
        arming: (row.idle_at != NEVER).then_some((key, row.idle_at)),
        writer_left: None,
        flushed,
    };
    kept::keep(
        call,
        Ask::Post {
            ask: Box::new(ask),
            stream: Some(stream),
            stated: None,
            files: Vec::new(),
            host_ended: false,
        },
    )
}

/// The saved parts of a stream, in order, as one text, and the keys of their rows.
fn saved_text(
    call: &Call<'_>,
    key: &RowKey,
    row: &StreamRow,
) -> Result<(String, Vec<RowKey>), Refusal> {
    if row.parts == 0 {
        return Ok((String::new(), Vec::new()));
    }
    let prefix = part_prefix(key);
    let scanned = call.view.scan(&kinds::STREAM_PART, &prefix);
    let cap = usize::try_from(row.bytes).unwrap_or(0).min(4 * 1024 * 1024);
    let mut text = String::with_capacity(cap);
    let mut parts = Vec::with_capacity(scanned.len().min(row.parts as usize));
    let mut expected = 0u32;
    let missing = |order: u32| {
        refuse(
            words::NO_SUCH_STREAM,
            format!("part {order} of the stream is not shown to this act"),
        )
    };
    for (raw_key, stored) in scanned {
        if raw_key.len() != prefix.len() + 4 {
            continue;
        }
        let order = u32::from_be_bytes([
            raw_key[prefix.len()],
            raw_key[prefix.len() + 1],
            raw_key[prefix.len() + 2],
            raw_key[prefix.len() + 3],
        ]);
        if order >= row.parts {
            break;
        }
        // A stream never reads short of a part it counted: the text would be written with a hole and its rows dropped.
        if order != expected {
            return Err(missing(expected));
        }
        let saved = stored
            .read_in_form::<PartRow>()
            .map_err(|_| missing(order))?;
        text.push_str(&saved.text);
        parts.push(RowKey::new(kinds::STREAM_PART, raw_key));
        expected += 1;
    }
    if expected != row.parts {
        return Err(missing(expected));
    }
    Ok((text, parts))
}

/// `talk.stream.finish` (complete) and `talk.stream.cancel` (incomplete): only the stream's own writer finds it,
/// because the key begins with the caller's id.
pub(crate) fn end_by_its_writer(
    call: &Call<'_>,
    args: StreamEndArgs,
    by: HandOver,
) -> Result<Answer, Refusal> {
    let key = stream_key(call.cx.actor.id, args.stream);
    let (stored, row) = open_stream(call, &key).ok_or_else(no_such_stream)?;
    end_stream(call, key, stored, row, by)
}

/// `talk.stream.end_idle`, the firing of a stream's deadline: the turn from the saved text, incomplete. A stream
/// that ended since, or that took a part since this deadline was armed, is left alone: its own deadline stands. The
/// stream's ROW decides, by the moment its writer's last act stored and was answered. `talk.stream.idle_after` is not
/// asked again: this is the pack's own act, whose values are the vault's alone, so a value a person set for themself
/// reads here as not set. A deadline armed before the key was cleared ends its stream too.
pub(crate) fn end_idle(call: &Call<'_>, input: &[u8]) -> Result<Answer, Refusal> {
    if !call.cx.is_own_act_of(&PACK) {
        return Err(refuse(
            words::NO_SUCH_STREAM,
            "a deadline's firing ends an idle stream; its writer ends it with talk.stream.cancel"
                .into(),
        ));
    }
    let key = armed_about(input)?;
    match open_stream(call, &key) {
        Some((stored, row)) if row.idle_at <= call.cx.at && row.idle_at != NEVER => {
            end_stream(call, key, stored, row, HandOver::IdleFiring)
        }
        _ => Ok(done(&StreamEnded { posted: None }, Batch::new())),
    }
}

fn framed_hand_over(
    shown: Preview,
    by: HandOver,
) -> Result<(Vec<PartArgs>, Vec<PlacedView>), Refusal> {
    if shown.pending && by == HandOver::Finish {
        return Err(bad_frame());
    }
    let mut parts = Vec::new();
    let mut views = Vec::new();
    for segment in shown.segments {
        if let Some(view) = segment.view {
            views.push(PlacedView {
                at: parts.len() as u32,
                view,
            });
        }
        parts.push(PartArgs {
            text: segment.text,
            quote: None,
        });
    }
    // Cancel and idle keep the unfinished segment's prose, but not its unvalidated view.
    if !shown.text.is_empty() {
        parts.push(PartArgs {
            text: shown.text,
            quote: None,
        });
    }
    Ok((parts, views))
}

/// The saved parts, in order, as the one text of the turn, and every row of the stream to drop with its write. A
/// stream that saved no text writes no turn (old FIX 3152: a stream that never started leaves nothing). Either way
/// the batch expects the stream's row at the version this act read: of two ends of one stream (two finishes, a
/// finish and the deadline's firing) one commits, and an end never drops a row that an append has since added a
/// part under. The turn is written at the stream ROW's own place (where `talk.stream.begin` was judged).
fn end_stream(
    call: &Call<'_>,
    key: RowKey,
    stored: Row,
    row: StreamRow,
    by: HandOver,
) -> Result<Answer, Refusal> {
    let version = stored.version();
    let (mut parts, views, mut dropping) = if row.framed {
        let (shown, dropping) = preview_with_keys(call, &key, row.parts, true)?;
        let (parts, views) = framed_hand_over(shown, by)?;
        (parts, views, dropping)
    } else {
        let (text, dropping) = saved_text(call, &key, &row)?;
        let mut parts = Vec::new();
        if !text.is_empty() {
            parts.push(PartArgs { text, quote: None });
        }
        (parts, Vec::new(), dropping)
    };
    if parts.is_empty() {
        return Ok(ended_with_no_turn(&key, version, dropping));
    }
    // What the keeper answers IN PLACE of the post on a writer or recipient roster failure
    // (`turn_plan::plan_hand_over`): a cancel drops the stream and posts nothing; the idle firing arms the same
    // deadline again; a finish is refused, and the saved text stays under its writer.
    let writer_left = match by {
        HandOver::Cancel => Some(ended_with_no_turn(&key, version, dropping.clone())),
        HandOver::IdleFiring => Some(waiting_on(call, &key, &stored, row.clone())?),
        HandOver::Finish | HandOver::Flush => None,
    };
    dropping.push(key.clone());
    let mut ask = row.hand_over(version, call.cx.at, call.cx.act, String::new(), by);
    parts[0].quote = ask.parts[0].quote;
    ask.parts = parts;
    let stream = kept::StreamRows {
        place: stored.place,
        dropping,
        putting: Vec::new(),
        disarming: Some(key),
        arming: None,
        writer_left,
        flushed: None,
    };
    kept::keep(
        &Call {
            views: &views,
            ..*call
        },
        Ask::Post {
            ask: Box::new(ask),
            stream: Some(stream),
            stated: None,
            files: Vec::new(),
            host_ended: false,
        },
    )
}

/// A stream ended with no turn: every row of it is deleted in a batch that expects the stream's row as this act
/// read it, and nothing is posted. Its deadline ends with the row (a firing that finds no row does nothing).
fn ended_with_no_turn(key: &RowKey, version: Id, parts: Vec<RowKey>) -> Answer {
    let batch = parts.into_iter().fold(
        Batch::new().expect(key.clone(), Expected::Version(version)),
        Batch::delete,
    );
    done(&StreamEnded { posted: None }, batch.delete(key.clone()))
}

/// An idle stream waits on: its row with the deadline moved to `next_look`, and that same deadline armed again. No
/// new key and no expiry: the text waits for a roster that allows the post, or its writer's
/// cancellation. It goes with the writer's erase.
fn waiting_on(
    call: &Call<'_>,
    key: &RowKey,
    stored: &Row,
    mut row: StreamRow,
) -> Result<Answer, Refusal> {
    row.idle_at = next_look(call, stored, &row);
    let batch = Batch::new()
        .expect(key.clone(), Expected::Version(stored.version()))
        .put(put(key, stored.place, &row)?);
    Ok(armed(
        done(&StreamEnded { posted: None }, batch),
        key.clone(),
        row.idle_at,
    ))
}

/// When a stream whose text waits is looked at again: `talk.stream.idle_after` from now, as it is in force for the
/// stream's WRITER. Where none is set for them any more, the idle time the row was stored with goes on, so a text
/// that waits is always looked at again.
fn next_look(call: &Call<'_>, stored: &Row, row: &StreamRow) -> Moment {
    let key = &keys::STREAM_IDLE_AFTER;
    let own = call.core.setting_of_person(key, row.writer).ok();
    let after = crate::declaration::int_in_force(&call.body.decl.keys, own.as_ref(), key);
    let next = idle_at(call.cx.at, after.unwrap_or(crate::declaration::NO_LIMIT));
    if next != NEVER {
        return next;
    }
    let idle_ms = row.idle_at.0.saturating_sub(stored.stamp.when.0);
    Moment(call.cx.at.0.saturating_add(idle_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Addressed;
    use crate::stream_text::split_text;
    use crate::tests::{LIMITS, ask, id, placing, posted, room, written};
    use crate::turn_plan::{Limits, plan_post};
    use core_pack_api::rows::store::Want;
    use proptest::prelude::*;

    #[test]
    fn p24_framed_stream_idle_and_cancel_hand_over_keep_open_prose_without_view() {
        let frame = |sequence, text: &str, fragment: &str, end| PartRow {
            text: text.into(),
            frame: Some(StreamFrame {
                sequence,
                view_fragment: fragment.into(),
                end,
            }),
        };
        let part = |text: &str| PartArgs {
            text: text.into(),
            quote: None,
        };
        let check = |frames: &[PartRow], expected: &[PartArgs], views: &[PlacedView]| {
            let hand_over = |by| {
                let mut shown = Preview::default();
                for (sequence, row) in frames.iter().enumerate() {
                    shown.push(row, sequence as u32).unwrap();
                }
                framed_hand_over(shown, by)
            };
            assert_eq!(
                hand_over(HandOver::Finish).unwrap_err().word,
                words::LINK_REFUSED
            );
            for by in [HandOver::Cancel, HandOver::IdleFiring] {
                let (parts, placed) = hand_over(by).unwrap();
                assert_eq!(parts, expected, "{by:?}");
                assert_eq!(placed, views, "{by:?}");
            }
        };

        check(
            &[
                frame(0, "a long answer ", "{partial", false),
                frame(1, "keeps going", "junk", false),
            ],
            &[part("a long answer keeps going")],
            &[],
        );
        let score = serde_json::json!({
            "pack": "studio", "component": "score", "version": 1,
            "blocks": [{"start": 0, "end": 5, "data": "staff"}]
        })
        .to_string();
        let view = serde_json::from_str(&score).unwrap();
        check(
            &[
                frame(0, "Score", &score, true),
                frame(1, "Tail prose", "{partial", false),
            ],
            &[part("Score"), part("Tail prose")],
            &[PlacedView { at: 0, view }],
        );
        check(&[frame(0, "", "{partial", false)], &[], &[]);
    }

    proptest! {
        // A draft saved before begin resolved handles can still fail either way at hand-over.
        #[test]
        fn legacy_drafts_with_unresolvable_handles_wait_or_drop_only_on_cancel(
            handle in "[a-z]{1,16}",
            ambiguous in any::<bool>(),
        ) {
            use crate::turn_plan::{HandedOver, PlanRefused, plan_hand_over};

            let mut standing = room();
            let why = if ambiguous {
                standing.roster_aliases = vec![(id(2), handle.clone()), (id(3), handle.clone())];
                PlanRefused::HandleNamesMany(handle.clone())
            } else {
                PlanRefused::HandleNamesNobody(handle.clone())
            };
            let mut draft =
                StreamRow::begun(id(500), id(1), placing(None), None, Moment(5), Moment(35));
            draft.placing.addressed.push(Addressed::Handle(handle));
            let plan = |by| {
                let ask = draft.hand_over(id(9), Moment(35), id(10), "saved".into(), by);
                plan_hand_over(&standing, &ask, LIMITS)
            };
            prop_assert_eq!(plan(HandOver::Finish), Err(why));
            prop_assert_eq!(plan(HandOver::IdleFiring), Ok(HandedOver::Waits));
            prop_assert_eq!(plan(HandOver::Cancel), Ok(HandedOver::Dropped));
        }

        // The stream's row names ONE turn from the begin on (the turn it goes on with, or the turn its first
        // hand-over writes), and every flush and the end write into that turn. Over a begin with and without
        // `continues`, any number of flushes and each way to end: every byte lands once, in order, in one turn
        // that exists. A person addressed at the begin who leaves after it refuses no later hand-over.
        #[test]
        fn every_byte_of_a_stream_lands_once_in_order_in_the_one_turn_its_row_names_from_the_begin_on(goes_on in any::<bool>(), parts in proptest::collection::vec("\\PC{0,24}", 0..10), split_at in 0usize..24, ends_by in 0usize..3) {
            let mut standing = room();
            let limits = Limits { split_at, ..LIMITS };
            let before = goes_on.then(|| posted(&mut standing, &PostAsk { end: End::Incomplete, ..ask(1, 0, 1, placing(None), "begun before") }).turn);
            let begun = TurnPlacing { continues: before, addressed: vec![Addressed::Person(id(3))], ..placing(before) };
            let mut row = StreamRow::begun(id(500), id(1), begun, None, Moment(5), Moment(35));
            let turn = row.turn;
            prop_assert_eq!(turn, before.unwrap_or(turn_of_stream(id(500))), "the turn is named at the begin");
            let (mut plans, mut saved, mut act) = (Vec::new(), String::new(), 10u64);
            let by = [HandOver::Finish, HandOver::Cancel, HandOver::IdleFiring][ends_by];
            for step in 0..=parts.len() {
                let (text, how) = match parts.get(step) {
                    Some(part) => {
                        saved.push_str(part);
                        let Some(cut) = flush_cut(&saved, split_at) else { continue };
                        (saved.drain(..cut).collect::<String>(), HandOver::Flush)
                    }
                    None if saved.is_empty() => break,
                    None => (std::mem::take(&mut saved), by),
                };
                act += 1;
                let handed = row.hand_over(id(act), Moment(act), id(1_000 + act), text, how);
                let plan = plan_post(&standing, &handed, limits);
                prop_assert!(plan.is_ok(), "the hand-over {} is refused: {:?}", act - 10, plan.err().map(|refused| refused.reason()));
                let plan = plan.expect("checked");
                written(&mut standing, &plan);
                plans.push(plan);
                row = row.after_a_flush(saved.len(), Moment(act + 30));
                standing.roster.retain(|member| member.person != id(3));
            }
            prop_assert!(plans.iter().all(|plan| plan.turn == turn), "every hand-over writes into the turn the row named at the begin");
            prop_assert_eq!(standing.turns.len(), usize::from(goes_on || !plans.is_empty()), "one turn and no second one");
            prop_assert!(plans.is_empty() || standing.turns.iter().any(|held| held.id == turn && held.live), "and that turn stands");
            let messages: Vec<_> = plans.iter().flat_map(|plan| plan.messages.iter()).collect();
            let whole = parts.concat();
            prop_assert_eq!(messages.iter().map(|message| message.text.as_str()).collect::<Vec<_>>(), split_text(&whole, split_at), "every byte once, in order: the pieces of the whole text split once");
            let first = u32::from(goes_on);
            prop_assert_eq!(messages.iter().map(|message| message.row.order).collect::<Vec<_>>(), (first..first + messages.len() as u32).collect::<Vec<_>>(), "each order of the turn once");
            let end = if by == HandOver::Finish { End::Complete } else { End::Incomplete };
            prop_assert!(messages.last().is_none_or(|last| last.row.end == Some(end)) && messages.iter().rev().skip(1).all(|message| message.row.end.is_none() || message.row.end == Some(End::Incomplete)));
        }
    }

    // A cancel by a writer who is no longer of the room, and the end of a stream that saved no text: one batch.
    #[test]
    fn a_stream_ended_with_no_turn_deletes_every_row_of_it_expects_its_row_as_read_and_posts_nothing()
     {
        let key = stream_key(id(1), id(500));
        let parts = vec![part_key(&key, 0), part_key(&key, 1)];
        let answer = ended_with_no_turn(&key, id(9), parts.clone());
        assert_eq!(
            postcard::from_bytes::<StreamEnded>(&answer.output),
            Ok(StreamEnded { posted: None })
        );
        let deleted: Vec<_> = answer
            .batch
            .wants
            .iter()
            .map(|want| match want {
                Want::Delete(key) => Some(key.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            deleted,
            [
                Some(parts[0].clone()),
                Some(parts[1].clone()),
                Some(key.clone())
            ],
            "the parts and the stream's row are deleted, and nothing is put"
        );
        assert!(
            answer
                .batch
                .expects
                .iter()
                .any(|expected| expected.key == key && expected.is == Expected::Version(id(9))),
            "the stream's row is expected as the cancel read it"
        );
        assert!(answer.arms.is_empty() && answer.ends_in.is_none());
    }

    #[test]
    fn legacy_continuing_draft_clears_stale_addressed_on_hand_over() {
        let mut standing = room();
        let open = posted(
            &mut standing,
            &PostAsk {
                end: End::Incomplete,
                ..ask(1, 0, 1, placing(None), "begun before")
            },
        )
        .turn;
        let begun = TurnPlacing {
            continues: Some(open),
            ..placing(Some(open))
        };
        let mut draft = StreamRow::begun(id(501), id(1), begun, None, Moment(5), Moment(35));
        assert!(!draft.flushed);
        assert_eq!(draft.placing.continues, Some(open));
        // Simulate a pre-upgrade draft row that stored addressed entries alongside `continues`.
        draft
            .placing
            .addressed
            .push(Addressed::Handle("stale-alias".into()));
        draft.placing.addressed.push(Addressed::Person(id(99)));
        let handed = draft.hand_over(
            id(9),
            Moment(35),
            id(10),
            "continued text".into(),
            HandOver::Finish,
        );
        assert_eq!(handed.placing.continues, Some(open));
        assert!(handed.placing.addressed.is_empty());
        assert!(handed.placing.once_for.is_none());
        assert!(handed.placing.regenerates.is_none());
        let plan = plan_post(&standing, &handed, LIMITS);
        assert!(
            plan.is_ok(),
            "legacy continuing draft should hand over cleanly: {:?}",
            plan.err()
        );
    }
}

#[cfg(test)]
mod framed_partition_tests {
    use super::*;
    use proptest::prelude::*;

    fn row(sequence: u32, text: &str, end: bool) -> PartRow {
        PartRow {
            text: text.into(),
            frame: Some(StreamFrame {
                sequence,
                view_fragment: String::new(),
                end,
            }),
        }
    }

    fn preview_of(rows: &[PartRow]) -> Preview {
        let mut shown = Preview::default();
        for (sequence, part) in rows.iter().enumerate() {
            shown
                .push(part, sequence as u32)
                .expect("frames are built in sequence");
        }
        shown
    }

    // Cut only between Unicode scalars; mark the last frame of each complete segment.
    fn framed_rows(segments: &[String], tail: &str, width: usize) -> Vec<PartRow> {
        let mut rows = Vec::new();
        for (text, complete) in segments
            .iter()
            .map(|s| (s.as_str(), true))
            .chain([(tail, false)])
        {
            let mut rest = text;
            while !rest.is_empty() {
                let end = rest
                    .char_indices()
                    .nth(width)
                    .map_or(rest.len(), |(n, _)| n);
                let (part, next) = rest.split_at(end);
                rows.push(row(rows.len() as u32, part, complete && next.is_empty()));
                rest = next;
            }
        }
        rows
    }

    proptest! {
        // Reassembly must not depend on frame chunking: at `width`, and
        // coalesced (64 exceeds every generated text), the preview agrees.
        #[test]
        fn framed_reassembly_is_independent_of_frame_chunking(
            segments in prop::collection::vec("[a-zé茶🦀]{1,12}", 1..5),
            tail in "[a-zé茶🦀]{0,12}",
            width in 1usize..6usize,
        ) {
            let rows = framed_rows(&segments, &tail, width);
            let shown = preview_of(&rows);
            let coalesced = preview_of(&framed_rows(&segments, &tail, 64));
            prop_assert_eq!(&shown.segments, &coalesced.segments);
            prop_assert_eq!(shown.text.as_str(), coalesced.text.as_str());
            prop_assert_eq!(shown.pending, coalesced.pending);
            let expected_segments: Vec<StreamSegment> = segments
                .iter()
                .map(|text| StreamSegment { text: text.clone(), view: None })
                .collect();
            prop_assert_eq!(&shown.segments, &expected_segments);
            prop_assert_eq!(shown.text.as_str(), tail.as_str());
            prop_assert_eq!(shown.pending, !tail.is_empty());

            let completed: Vec<PartArgs> = segments
                .iter()
                .map(|text| PartArgs { text: text.clone(), quote: None })
                .collect();
            let mut kept = completed.clone();
            if !tail.is_empty() {
                kept.push(PartArgs { text: tail.to_string(), quote: None });
            }
            // Cancel and idle keep completed segments plus unfinished prose.
            for by in [HandOver::Cancel, HandOver::IdleFiring] {
                let (parts, views) =
                    framed_hand_over(preview_of(&rows), by).expect("unfinished prose keeps");
                prop_assert_eq!(&parts, &kept);
                prop_assert!(views.is_empty(), "prose frames carry no view");
            }
            // Finish needs every segment ended: a pending tail is refused.
            let finished = framed_hand_over(preview_of(&rows), HandOver::Finish);
            if tail.is_empty() {
                let (parts, views) = finished.expect("all segments ended");
                prop_assert_eq!(parts, completed);
                prop_assert!(views.is_empty());
            } else {
                let refused = finished.expect_err("finish with a pending segment");
                prop_assert_eq!(refused.word, words::LINK_REFUSED);
            }
        }

        #[test]
        fn a_frame_ahead_of_its_sequence_is_refused_and_prior_segments_stand(
            text in "[a-zé茶🦀]{1,12}",
            ahead in 1u32..8u32,
        ) {
            let mut shown = Preview::default();
            shown.push(&row(0, &text, true), 0).expect("one complete segment");
            let refused =
                shown.push(&row(1 + ahead, "next", false), 1).expect_err("out of sequence");
            prop_assert_eq!(refused.word, words::LINK_REFUSED);
            prop_assert_eq!(shown.segments, vec![StreamSegment { text, view: None }]);
            prop_assert_eq!(shown.text.as_str(), "");
            prop_assert!(!shown.pending);
        }
    }
}
