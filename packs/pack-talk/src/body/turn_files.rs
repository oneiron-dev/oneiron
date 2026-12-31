//! The file parts of a turn: looked for and written with the post, given with every read of the turn, read in ranges,
//! and taken out.
//!
//! Who reads a file is decided by the place it is kept at, and by nothing here: each read asks the core for the
//! version's row under the reader's own view (this pack hears `artifacts.version`), and the core gives it or not.

use super::kept::{Ask, prefix_upper_bound};
use super::{Call, done, refuse};
use crate::forms::{PartArgs, PostArgs, QuoteArgs, TurnSeen, ViewAnchor};
use crate::kept_forms::{
    conversation_of, conversation_prefix_of, message_of, message_row_key_in, own_id, turn_of,
    turn_of_in, turn_row_key, turn_row_key_in,
};
use crate::turn_files::{
    CommentSeen, FileFacts, FileNamed, FilePart, FilePartSeen, FileRead, FileRow, FileState,
    PlacedFile, PostInput, ReadFileArgs, TurnFiles, ViewRow, ViewSeen, block_id, part_id, row_key,
    rows_prefix, view_key, view_part_id,
};
use crate::turn_messages::{revision, valid_view};
use crate::turn_plan::{PlanRefused, PostPlan, pieces_count};
use crate::{keys, kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::ConversationId;
use core_pack_api::rows::memory::{Filter, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, ByteRange, Draft, Expected, Row, RowKey, View};
use forms_artifacts::{VersionRow, version_key};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// A file of a post, and whether the vault keeps it at the act's own place.
pub(crate) type Looked = (PlacedFile, bool);

/// A comment uses the normal reply and quote links. It stores no excerpt, label or second
/// copy of its source. The keeper proves range, thread and branch as for every other quote.
pub(super) fn post(call: &Call<'_>, input: PostInput) -> Result<Answer, Refusal> {
    let PostInput {
        mut post,
        files,
        host_ended,
        views,
        comment,
        choice,
    } = input;
    let room = post.placing.room;
    if let Some(anchor) = comment {
        if choice.is_some() || post.placing.continues.is_some() || host_ended {
            return Err(bad_view());
        }
        let key = view_key(room, anchor.turn, anchor.part);
        let stored = call.view.get(&key).ok_or_else(bad_view)?;
        let row: ViewRow = stored.read_in_form().map_err(|_| bad_view())?;
        let actual = anchor_for(call, room, anchor.turn, &row, anchor.quote);
        if stored.place != call.cx.place || actual != Some(anchor) {
            return Err(bad_view());
        }
        let first = post.parts.first_mut().ok_or_else(bad_view)?;
        if first.quote.is_some_and(|q| q != anchor.quote)
            || post
                .placing
                .answers
                .is_some_and(|m| m != anchor.quote.message)
            || call
                .view
                .get(&super::choice::choice_key(room, anchor.turn))
                .is_some()
        {
            return Err(bad_view());
        }
        first.quote = Some(anchor.quote);
        post.placing.answers = Some(anchor.quote.message);
    }
    let mut proof = Batch::new();
    if let Some(selection) = choice {
        if !files.is_empty() || !views.is_empty() || host_ended {
            return Err(bad_view());
        }
        proof = super::choice::select(call, &mut post, selection)?;
    }
    let ask = post_ask(call, &post, files, host_ended)?;
    let mut answer = super::kept::keep(
        &Call {
            views: &views,
            ..*call
        },
        ask,
    )?;
    answer.batch = answer.batch.and(proof);
    Ok(answer)
}

fn bad_view() -> Refusal {
    refuse(
        words::LINK_REFUSED,
        "invalid or unavailable view or block reference".into(),
    )
}

/// The ask of `talk.turn.post`. What needs no stored row is judged here: the texts and the files together are the
/// parts `talk.turn.parts_max` counts, and each file's stated length is held against `talk.turn.file_bytes_max`.
fn post_ask(
    call: &Call<'_>,
    post: &PostArgs,
    files: Vec<PlacedFile>,
    host_ended: bool,
) -> Result<Ask, Refusal> {
    let ceilings = call.body.ceilings(call.cx)?;
    let parts = post.parts.len().saturating_add(files.len());
    let largest = files.iter().map(|placed| placed.part.bytes).max();
    let ask = Ask::post_with_files(call.cx, post, ceilings, None, files, host_ended)?;
    let too_many = |key, most, what| {
        Err(super::kept::refused(PlanRefused::TooMany {
            key,
            most,
            what,
        }))
    };
    if parts > ceilings.parts_max {
        let what = "the parts of one post are";
        return too_many(keys::TURN_PARTS_MAX, ceilings.parts_max, what);
    }
    let most = call.body.most(call.cx, &keys::TURN_FILE_BYTES_MAX)?;
    if largest.is_some_and(|bytes| bytes > most as u64) {
        let what = "the bytes of one file of a post are";
        return too_many(keys::TURN_FILE_BYTES_MAX, most, what);
    }
    Ok(ask)
}

/// Each file of a post, looked for where the vault keeps it. Whoever may not post here was refused before this runs.
///
/// A file kept at the act's own place is read: its version holds the bytes the pin names. One kept elsewhere is not:
/// a post reads only what everybody in the room may read, and what it read of another room's place would bar the turn
/// from this one. Of that file the post knows that such a version stands, and each reader's own read says the rest. The
/// look at this place finds a file kept in a room inside it too; so the poster says of such a file that it lives
/// elsewhere, and the post does not look.
pub(super) fn looked_for(call: &Call<'_>, files: Vec<PlacedFile>) -> Result<Vec<Looked>, Refusal> {
    let look = |placed: PlacedFile| {
        let pin = &placed.part;
        let key = version_key(pin.file, pin.version);
        let found = (!placed.elsewhere).then(|| found_inside(call, pin.file));
        let version = match found.flatten() {
            Some(at) if at == call.cx.place => call.view.get(&key),
            Some(_) => {
                return Err(file_refused(
                    "a file of the post is kept in a narrower place than the room's, and no turn stands here that is written by an act which read it there: say \"elsewhere\": true beside the file, and it is posted as it is, or post a copy of it (artifacts.copy)",
                ));
            }
            None => None,
        };
        match version {
            Some(row) if version_of(&row, pin).is_some() => Ok((placed, true)),
            Some(_) => Err(file_refused(
                "a file of the post is not the one its pin names: its version holds other bytes",
            )),
            None if call.view.callers_value(&key).is_some() => Ok((placed, false)),
            None => Err(file_refused(
                "a file of the post names no version of a file the vault keeps",
            )),
        }
    };
    files.into_iter().map(look).collect()
}

/// The place the file is kept at, when that is the act's own or one inside it and the act is shown the file. Memory
/// gives only rows inside that place, so a file kept anywhere else is no row this act read.
fn found_inside(call: &Call<'_>, file: Id) -> Option<Place> {
    let here = Filter {
        kinds: vec![forms_artifacts::kinds::FILE],
        inside: Some(call.cx.place),
        ..Filter::default()
    };
    let (view, key) = (call.view.view, file.to_stored());
    call.view.inner_read();
    let memory = call.core.memory();
    let found = memory.read_rows_after(view, &TABLE_ENTITY, &here, &key, None, 1);
    found.first().map(|seen| seen.row.place)
}

/// The rows of a post's files, at the turn's place: each stands before the message that begins the text after it.
pub(super) fn rows(
    call: &Call<'_>,
    room: Id,
    place: Place,
    plan: &PostPlan,
    texts: &[PartArgs],
    files: &[Looked],
) -> Result<Vec<Draft>, Refusal> {
    if files.is_empty() && call.views.is_empty() {
        return Ok(Vec::new());
    }
    let split_at = call.body.int(call.cx, &keys::MESSAGE_SPLIT_AT)?;
    let split_at = usize::try_from(split_at).unwrap_or(usize::MAX);
    // The order each text begins at, and the one after the last text.
    let mut begins = vec![plan.messages.first().map_or(0, |first| first.row.order)];
    for part in texts {
        let pieces = pieces_count(part, split_at);
        let pieces = u32::try_from(pieces).unwrap_or(u32::MAX);
        begins.push(begins[begins.len() - 1].saturating_add(pieces));
    }
    let mut drafts = Vec::new();
    if !call.views.is_empty() {
        let writer = match &plan.new_turn {
            Some(turn) => turn.author,
            None => {
                call.view
                    .get(&turn_row_key(room, plan.turn))
                    .and_then(|row| turn_of(&row))
                    .ok_or_else(bad_view)?
                    .0
                    .author
            }
        };
        let mut last = None;
        for placed in call.views {
            let i = placed.at as usize;
            let text = &texts.get(i).ok_or_else(bad_view)?.text;
            if last.is_some_and(|n| n >= i) || !valid_view(text, &placed.view) {
                return Err(bad_view());
            }
            last = Some(i);
            let start = (begins[i] - begins[0]) as usize;
            let end = (begins[i + 1] - begins[0]) as usize;
            let pieces = plan.messages.get(start..end).ok_or_else(bad_view)?;
            let part = view_part_id(plan.turn, pieces.first().ok_or_else(bad_view)?.id);
            let row = ViewRow {
                turn: plan.turn,
                writer,
                messages: pieces.iter().map(|m| m.id).collect(),
                revision: revision(part, text, &placed.view),
                view: placed.view.clone(),
            };
            let key = view_key(room, plan.turn, part);
            drafts
                .push(Draft::in_form(key, kinds::TURN_VIEW, place, &row).map_err(|_| bad_view())?);
        }
    }
    if files.is_empty() {
        return Ok(drafts);
    }
    // A post that goes on with a turn goes on with the count of its files.
    let held = match plan.new_turn {
        Some(_) => Vec::new(),
        None => held(call, conversation_of(room), plan.turn),
    };
    let first = held.iter().map(|(_, row, _)| row.index.saturating_add(1));
    let first = first.max().unwrap_or(0);
    let row = |(at, (placed, here)): (u32, &Looked)| {
        let row = FileRow {
            order: begins[placed.after as usize],
            index: first.saturating_add(at),
            here: *here,
            part: Some(placed.part),
        };
        let key = row_key(room, plan.turn, part_id(call.cx.act, at));
        draft(key, place, &row)
    };
    for file in (0u32..).zip(files) {
        drafts.push(row(file)?);
    }
    Ok(drafts)
}

fn draft(key: RowKey, place: Place, row: &FileRow) -> Result<Draft, Refusal> {
    Draft::in_form(key, kinds::TURN_FILE, place, row).map_err(|e| {
        let why = format!("a file part does not encode as its form: {e}");
        refuse(words::INPUT_UNREADABLE, why)
    })
}

/// The prefix of one family of rows under a turn, its files' or its views', with its room's conversation at hand.
fn under_turn(conversation: ConversationId, turn: Id, family: &[u8]) -> Vec<u8> {
    [turn_row_key_in(conversation, turn).key.as_slice(), family].concat()
}

/// The rows of a turn's file parts with their ids, those taken out among them.
fn held(call: &Call<'_>, conversation: ConversationId, turn: Id) -> Vec<(Id, FileRow, Row)> {
    let prefix = under_turn(conversation, turn, b"/file/");
    let rows = call.view.scan(&kinds::TURN_FILE, &prefix).into_iter();
    rows.filter_map(|(key, row)| Some((own_id(&key)?, row.read_in_form().ok()?, row)))
        .collect()
}

/// Whether the turn holds a file part the view gives: one look at its rows, at most one row read. A turn of files and
/// no words is still somebody's words to the room (a screenshot dropped with nothing said).
pub(super) fn holds_a_file(call: &Call<'_>, room: Id, turn: Id) -> bool {
    let prefix = rows_prefix(room, turn);
    let end = prefix_upper_bound(&prefix);
    !call
        .view
        .scan_range(&kinds::TURN_FILE, &prefix, end.as_deref(), 1)
        .is_empty()
}

/// Maximum room-wide file or view rows prefetched in a single bounded scan on multi-turn pages.
const PREFETCH_LIMIT: usize = 64;

enum FileLookup {
    None,
    Prefetched(BTreeMap<Id, Vec<(Id, FileRow, Row)>>),
    PerTurn,
}

enum ViewLookup {
    None,
    Prefetched(BTreeMap<(Id, Id), Row>),
    PerMessage,
}

fn prefetch_files(call: &Call<'_>, prefix: &[u8], end: Option<&[u8]>) -> FileLookup {
    let rows = call
        .view
        .scan_range(&kinds::TURN_FILE, prefix, end, PREFETCH_LIMIT + 1);
    if rows.is_empty() {
        return FileLookup::None;
    }
    if rows.len() > PREFETCH_LIMIT {
        return FileLookup::PerTurn;
    }
    let mut by_turn: BTreeMap<Id, Vec<(Id, FileRow, Row)>> = BTreeMap::new();
    for (key, row) in rows {
        if key.len() != 105 || &key[66..72] != b"/file/" {
            return FileLookup::PerTurn;
        }
        let (Some(turn), Some(part)) = (Id::from_stored(&key[33..66]), own_id(&key)) else {
            return FileLookup::PerTurn;
        };
        if let Ok(parsed) = row.read_in_form::<FileRow>() {
            by_turn.entry(turn).or_default().push((part, parsed, row));
        }
    }
    FileLookup::Prefetched(by_turn)
}

fn prefetch_views(call: &Call<'_>, prefix: &[u8], end: Option<&[u8]>) -> ViewLookup {
    let rows = call
        .view
        .scan_range(&kinds::TURN_VIEW, prefix, end, PREFETCH_LIMIT + 1);
    if rows.is_empty() {
        return ViewLookup::None;
    }
    if rows.len() > PREFETCH_LIMIT {
        return ViewLookup::PerMessage;
    }
    let mut by_part: BTreeMap<(Id, Id), Row> = BTreeMap::new();
    for (key, row) in rows {
        if key.len() != 105 || &key[66..72] != b"/view/" {
            return ViewLookup::PerMessage;
        }
        let (Some(turn), Some(part)) = (Id::from_stored(&key[33..66]), own_id(&key)) else {
            return ViewLookup::PerMessage;
        };
        by_part.insert((turn, part), row);
    }
    ViewLookup::Prefetched(by_part)
}

/// The files of each of `turns` that holds one, for the reads that give a turn to their caller, beside its marks.
pub(super) fn beside(call: &Call<'_>, turns: &[TurnSeen]) -> Vec<TurnFiles> {
    if !super::reactions::GIVES_TURNS.contains(call.verb) {
        return Vec::new();
    }
    let Some(room) = turns.first().map(|seen| seen.row.room) else {
        return Vec::new();
    };
    let conversation = conversation_of(room);
    let (mut file_lookup, view_lookup) = if turns.len() == 1 {
        let single = &turns[0];
        let views = if call.headers_only || single.messages.is_empty() {
            ViewLookup::None
        } else {
            ViewLookup::PerMessage
        };
        (FileLookup::PerTurn, views)
    } else {
        // One bounded look for the whole page: in a room that never held a file/view no turn is
        // asked; in a room with up to PREFETCH_LIMIT rows the single scan serves the entire page.
        let prefix = conversation_prefix_of(conversation);
        let end = prefix_upper_bound(&prefix);
        let files = prefetch_files(call, &prefix, end.as_deref());
        let views = if call.headers_only {
            ViewLookup::None
        } else {
            prefetch_views(call, &prefix, end.as_deref())
        };
        (files, views)
    };
    let rich = !matches!(view_lookup, ViewLookup::None);
    if matches!(file_lookup, FileLookup::None) && !rich {
        return Vec::new();
    }
    let mut sources = CommentResolver::new(room, conversation, &view_lookup);
    let mut out = Vec::new();
    for seen in turns {
        let mut held = match &mut file_lookup {
            FileLookup::None => Vec::new(),
            FileLookup::Prefetched(by_turn) => by_turn.remove(&seen.turn).unwrap_or_default(),
            FileLookup::PerTurn => held(call, conversation, seen.turn),
        };
        held.sort_by_key(|(part, row, _)| (row.order, row.index, *part));
        let parts: Vec<FilePartSeen> = held
            .into_iter()
            .filter_map(|(part, row, stored)| {
                Some(FilePartSeen {
                    part,
                    order: row.order,
                    file: state(call, &row, &row.part?, &stored),
                })
            })
            .collect();
        let turn = seen.turn;
        let (views, comments) = if rich {
            (
                shown_views(call, conversation, seen, &view_lookup),
                sources.comments(call, seen),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        if !parts.is_empty() || !views.is_empty() || !comments.is_empty() {
            out.push(TurnFiles {
                turn,
                parts,
                views,
                comments,
            });
        }
    }
    out
}

/// Join only to the messages this read actually returned, not merely to a visible turn.
fn shown_views(
    call: &Call<'_>,
    conversation: ConversationId,
    seen: &TurnSeen,
    lookup: &ViewLookup,
) -> Vec<ViewSeen> {
    let (room, turn) = (seen.row.room, seen.turn);
    let prefix = under_turn(conversation, turn, b"/view/");
    let mut views = Vec::new();
    for (at, first) in seen.messages.iter().enumerate() {
        let part = view_part_id(turn, first.message);
        let row = match lookup {
            ViewLookup::None => continue,
            ViewLookup::Prefetched(by_part) => {
                let Some(stored) = by_part.get(&(turn, part)) else {
                    continue;
                };
                let Ok(row) = stored.read_in_form::<ViewRow>() else {
                    continue;
                };
                row
            }
            ViewLookup::PerMessage => {
                let key = [prefix.as_slice(), &part.to_stored()].concat();
                let Some(stored) = call.view.get(&RowKey::new(kinds::TURN_VIEW, key)) else {
                    continue;
                };
                let Ok(row) = stored.read_in_form::<ViewRow>() else {
                    continue;
                };
                row
            }
        };
        if row.turn != turn
            || row.writer != seen.row.author
            || row.messages.first() != Some(&first.message)
        {
            continue;
        }
        let valid = if row.messages.len() == 1 {
            first
                .text
                .as_deref()
                .is_some_and(|text| revision(part, text, &row.view) == row.revision)
        } else {
            let text: Option<String> = row
                .messages
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    let piece = seen.messages.get(at + i)?;
                    if piece.message != *id {
                        return None;
                    }
                    piece.text.as_deref()
                })
                .collect();
            text.is_some_and(|text| revision(part, &text, &row.view) == row.revision)
        };
        if !valid {
            continue;
        }
        let blocks = (0..row.view.blocks.len())
            .map(|i| block_id(part, i as u32))
            .collect();
        let options = if row.view.component == "choice" && row.view.pack == crate::PACK.as_str() {
            super::choice::shown_options(call, room, turn, row.revision)
        } else {
            Vec::new()
        };
        views.push(ViewSeen {
            part,
            blocks,
            row,
            options,
        });
    }
    views
}

/// The views the comments of one page quote from. Old replies already carry a message id and
/// scalar range. Resolve their source only when showing an actual quote; do not persist a
/// reverse index or a copy of the quote. Each view a page quotes from is read and proved once.
struct CommentResolver<'a> {
    room: Id,
    conversation: ConversationId,
    lookup: &'a ViewLookup,
    by_message: BTreeMap<Id, Rc<ViewRow>>,
    /// The turns whose views are in `by_message`.
    turns: BTreeSet<Id>,
    /// Every view of the room is in `by_message`.
    whole_room: bool,
    validated: BTreeMap<(Id, Id), Option<ValidatedSource>>,
}

impl<'a> CommentResolver<'a> {
    fn new(room: Id, conversation: ConversationId, lookup: &'a ViewLookup) -> Self {
        Self {
            room,
            conversation,
            lookup,
            by_message: BTreeMap::new(),
            turns: BTreeSet::new(),
            whole_room: false,
            validated: BTreeMap::new(),
        }
    }

    /// The comments of `seen`: its messages that quote a block of a view from the message it answers.
    fn comments(&mut self, call: &Call<'_>, seen: &TurnSeen) -> Vec<CommentSeen> {
        let mut comments = Vec::new();
        for message in &seen.messages {
            let answered = |quote: &QuoteArgs| {
                seen.row.answers == Some(quote.message) && quote.start < quote.end
            };
            if let Some(quote) = message.row.quote.filter(answered)
                && let Some((writer, source)) = self.anchor(call, quote)
            {
                comments.push(CommentSeen {
                    by_message: message.message,
                    source,
                    authors: [writer, seen.row.author],
                });
            }
        }
        comments
    }

    /// The block `quote` lies in, and who wrote its view.
    fn anchor(&mut self, call: &Call<'_>, quote: QuoteArgs) -> Option<(Id, ViewAnchor)> {
        if !self.whole_room && !self.by_message.contains_key(&quote.message) {
            self.look_for(call, quote.message);
        }
        let row = self.by_message.get(&quote.message)?.clone();
        let (room, conversation) = (self.room, self.conversation);
        let source = self
            .validated
            .entry((row.turn, *row.messages.first()?))
            .or_insert_with(|| validate_source(call, room, conversation, row.turn, &row));
        let anchor = anchor_from_validated(source.as_ref()?, row.turn, &row, quote)?;
        Some((row.writer, anchor))
    }

    /// Reads the views `message` can stand in: those of its own turn, as the room's index names it.
    /// The page may hold every view of the room already; and a message the index does not name (a
    /// room from before the index) costs one look at them all.
    fn look_for(&mut self, call: &Call<'_>, message: Id) {
        let views = |prefix: &[u8]| call.view.scan(&kinds::TURN_VIEW, prefix);
        if let ViewLookup::Prefetched(by_part) = self.lookup {
            self.whole_room = true;
            self.hold(by_part.values());
        } else if let Some(turn) = super::kept::turn_of_message(call, self.room, message) {
            if self.turns.insert(turn) {
                let rows = views(&under_turn(self.conversation, turn, b"/view/"));
                self.hold(rows.iter().map(|(_, row)| row));
            }
        } else {
            self.whole_room = true;
            let rows = views(&conversation_prefix_of(self.conversation));
            self.hold(rows.iter().map(|(_, row)| row));
        }
    }

    /// Holds each view under the messages it stands in.
    fn hold<'r>(&mut self, rows: impl Iterator<Item = &'r Row>) {
        for row in rows.filter_map(|row| row.read_in_form::<ViewRow>().ok()) {
            let row = Rc::new(row);
            for message in &row.messages {
                self.by_message.insert(*message, row.clone());
            }
        }
    }
}

struct ValidatedSource {
    part: Id,
    pieces: Vec<(Id, u32, u32)>,
}

fn validate_source(
    call: &Call<'_>,
    room: Id,
    conversation: ConversationId,
    turn: Id,
    row: &ViewRow,
) -> Option<ValidatedSource> {
    let source = call.view.get(&turn_row_key_in(conversation, turn))?;
    if row.turn != turn || turn_of_in(&source, room, conversation)?.0.author != row.writer {
        return None;
    }
    let part = view_part_id(turn, *row.messages.first()?);
    let mut text = String::new();
    let mut pieces = Vec::with_capacity(row.messages.len());
    let mut base: u32 = 0;
    for &id in &row.messages {
        let stored = call.view.get(&message_row_key_in(conversation, turn, id))?;
        let (message, piece, _) = message_of(&stored)?;
        if message.turn != turn {
            return None;
        }
        let len = u32::try_from(piece.chars().count()).ok()?;
        pieces.push((id, base, len));
        base = base.checked_add(len)?;
        text.push_str(&piece);
    }
    if revision(part, &text, &row.view) != row.revision {
        return None;
    }
    Some(ValidatedSource { part, pieces })
}

fn anchor_from_validated(
    validated: &ValidatedSource,
    turn: Id,
    row: &ViewRow,
    quote: QuoteArgs,
) -> Option<ViewAnchor> {
    if quote.start >= quote.end {
        return None;
    }
    let (_, base, len) = validated
        .pieces
        .iter()
        .copied()
        .find(|(id, _, _)| *id == quote.message)?;
    if quote.end > len {
        return None;
    }
    let start = base.checked_add(quote.start)?;
    let end = base.checked_add(quote.end)?;
    let i = row
        .view
        .blocks
        .iter()
        .position(|b| b.start <= start && end <= b.end)?;
    Some(ViewAnchor {
        turn,
        part: validated.part,
        block: block_id(validated.part, i as u32),
        revision: row.revision,
        quote,
    })
}

fn anchor_for(
    call: &Call<'_>,
    room: Id,
    turn: Id,
    row: &ViewRow,
    quote: QuoteArgs,
) -> Option<ViewAnchor> {
    if quote.start >= quote.end {
        return None;
    }
    let validated = validate_source(call, room, conversation_of(room), turn, row)?;
    anchor_from_validated(&validated, turn, row, quote)
}

/// What this act is given of the file `pin` names, a part of a turn it is shown, together with
/// whether the shown version row is archived.
fn state_with_archived(
    call: &Call<'_>,
    row: &FileRow,
    pin: &FilePart,
    stored: &Row,
) -> (FileState, bool) {
    let key = version_key(pin.file, pin.version);
    if let Some(found) = call.view.get(&key) {
        return version_of(&found, pin).map_or((FileState::Withheld, false), |version| {
            let archived = version.archived;
            (
                FileState::Shown(FileFacts {
                    file: pin.file,
                    version: pin.version,
                    name: version.name,
                    media_type: version.media_type,
                    bytes: pin.bytes,
                    hash: pin.hash,
                    width: pin.width,
                    height: pin.height,
                    length_ms: pin.length_ms,
                }),
                archived,
            )
        });
    }
    // Not given, and "erased" is said of it only where the core has its erase on record. A file the post found at the
    // turn's own place stood there: so a run whose view is narrowed to the room is told of that erase too.
    let stood_at = row.here.then_some(stored.place);
    let memory = call.core.memory();
    let state = if memory.erase_recorded(call.view, &key, stood_at) {
        FileState::Erased
    } else {
        FileState::Withheld
    };
    (state, false)
}

/// What this act is given of the file `pin` names, a part of a turn it is shown.
fn state(call: &Call<'_>, row: &FileRow, pin: &FilePart, stored: &Row) -> FileState {
    state_with_archived(call, row, pin, stored).0
}

/// `talk.read.turn_file`: a stretch of one part's bytes, for whoever is shown the turn and may read the file.
pub(super) fn read(call: &Call<'_>, asked: ReadFileArgs) -> Result<Answer, Refusal> {
    let ReadFileArgs {
        room,
        turn,
        part,
        from,
        len,
    } = asked;
    let (_, row, pin, stored) = part_of(call, FileNamed { room, turn, part })?;
    let (facts, archived) = match state_with_archived(call, &row, &pin, &stored) {
        (FileState::Shown(facts), archived) => (facts, archived),
        (FileState::Withheld, _) => {
            return Err(file_refused(
                "the file of this part is withheld: this reader is given no version that holds the bytes the part names",
            ));
        }
        (FileState::Erased, _) => return Err(file_refused("the file of this part was erased")),
    };
    if archived {
        return Err(file_refused(
            "the file's version is archived: artifacts.version.restore brings its bytes back",
        ));
    }
    let key = version_key(pin.file, pin.version);
    let Some(rest) = pin.bytes.checked_sub(from) else {
        return Err(file_refused(
            "the stretch asked for starts past the end of the file",
        ));
    };
    let range = ByteRange {
        from,
        len: len.map_or(rest, |len| len.min(rest)),
    };
    let bytes = call.core.read_blob(call.view, &key, &pin.hash, range)?;
    let read = FileRead {
        hash: facts.hash,
        total: facts.bytes,
        name: facts.name,
        media_type: facts.media_type,
        bytes,
    };
    Ok(done(&read, Batch::new()))
}

/// `talk.turn.file.take_out`: the turn no longer shows the part, by whoever wrote the turn or an Owner. The file stays
/// where it is kept, as it is. Whoever may not post here was refused before this runs.
pub(super) fn take_out(call: &Call<'_>, named: FileNamed) -> Result<Answer, Refusal> {
    let (author, row, _, stored) = part_of(call, named)?;
    if author != call.cx.actor.id && !call.cx.actor_is_owner(&call.core.owners()?) {
        return Err(file_refused(
            "a part is taken out by whoever wrote the turn, or by an Owner",
        ));
    }
    if stored.place != call.cx.place {
        return Err(file_refused(
            "a part is taken out at the place its turn was written at",
        ));
    }
    let key = row_key(named.room, named.turn, named.part);
    let batch = Batch::new()
        .expect(key.clone(), Expected::Version(stored.version()))
        .put(draft(key, stored.place, &FileRow { part: None, ..row })?);
    Ok(done(&named, batch))
}

/// A part that stands in a turn this act is shown, as a turn is read (from a place that holds the act's place): the
/// turn's author, the part's row, its pin, and the row as stored. One answer for everything else.
fn part_of(call: &Call<'_>, named: FileNamed) -> Result<(Id, FileRow, FilePart, Row), Refusal> {
    let turn = call.view.get(&turn_row_key(named.room, named.turn));
    let turn = turn.filter(|row| call.cx.place.is_inside(&row.place));
    let found = turn.and_then(|row| turn_of(&row)).and_then(|(turn, ..)| {
        let key = row_key(named.room, named.turn, named.part);
        let stored = call.view.get(&key)?;
        let row: FileRow = stored.read_in_form().ok()?;
        Some((turn.author, row, row.part?, stored))
    });
    found.ok_or_else(|| file_refused("no such file part of a turn of this room is shown here"))
}

/// The version's row, when it holds the bytes the pin names.
fn version_of(row: &Row, pin: &FilePart) -> Option<VersionRow> {
    let version: VersionRow = row.read_in_form().ok()?;
    (version.hash == pin.hash && version.bytes == pin.bytes).then_some(version)
}

fn file_refused(why: &str) -> Refusal {
    refuse(words::FILE_REFUSED, why.into())
}
