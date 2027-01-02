//! A message given new words. The posted message is never written again: each edit is kept as a version beside it,
//! every read that gives a turn gives the newest of them in place of the posted words ([`lay_over`]), `talk.edit.history`
//! gives them all, and an Owner's `talk.edit.purge` drops for good every version but the one that stands.
//!
//! An edit's key holds its message's turn, the message's place in that turn and the version, which only goes up; the
//! posted words are version 0. A purge keeps the version the words are told from and deletes the edits before it. Which
//! versions a message has is one rule, [`Beside::told`], asked by every read and by both writes.

use super::kept::prefix_upper_bound;
use super::{Call, done, refuse};
use crate::forms::{
    EditArgs, EditHistoryArgs, EditHistorySeen, EditPurgeArgs, EditPurged, EditVersionSeen, Edited,
    End, Turn, TurnSeen,
};
use crate::kept_forms::{
    conversation_of, conversation_prefix_of, message_of, turn_of, turn_row_key, turn_row_key_in,
};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A kept conversation key is one stored id.
const CONVERSATION_KEY: usize = 33;

/// What stands between a turn's key and the place of the message, in the key of what is kept beside one.
const EDIT: &[u8] = b"/edit/";

/// Memory's words for a key where no row can be made: one stands there that this writer is not shown, or an erase
/// closed it.
const CLOSED: [Name; 2] = [
    Name::new("memory.not_shown"),
    Name::new("memory.row_erased"),
];

/// The most versions one edit goes past because their keys are closed to it.
const CLOSED_MOST: usize = 1_000;

/// One edit, as it is kept.
#[derive(Serialize, Deserialize)]
struct EditRow {
    version: u32,
    message_index: u32,
    text: String,
    editor: Id,
    edited_at: Moment,
}

/// An Owner's purge, as it is kept: the version the message's words are told from, and no word of them.
#[derive(Serialize, Deserialize)]
struct PurgeRow {
    from: u32,
}

/// The key of a message's purge, and what the key of each of its edits begins with.
fn under_message(turn: &[u8], index: u32) -> Vec<u8> {
    [turn, EDIT, &index.to_be_bytes()].concat()
}

fn edit_key(under: &[u8], version: u32) -> RowKey {
    RowKey::new(kinds::TURN_EDIT, [under, &version.to_be_bytes()].concat())
}

/// What is kept beside one message, as this act is shown it: its edits in the order of their versions, and the version
/// an Owner's purge has its words told from.
#[derive(Default)]
struct Beside {
    edits: Vec<EditRow>,
    purged: Option<u32>,
}

impl Beside {
    /// The versions the message has, the oldest first; the last one stands. `None` is the posted words, version 0. No
    /// version at all: a purge dropped those this reader was shown, and it is not shown the one that stands.
    fn told(&self) -> impl DoubleEndedIterator<Item = Option<&EditRow>> {
        let from = self.purged.unwrap_or(0);
        let edits = self.edits.iter().filter(move |edit| edit.version >= from);
        let posted = (from == 0).then_some(None);
        posted.into_iter().chain(edits.map(Some))
    }

    /// The version that stands, where this reader is told it.
    fn standing(&self) -> Option<u32> {
        let last = self.told().next_back()?;
        Some(last.map_or(0, |edit| edit.version))
    }

    /// The version after every one this act knows of, an edit's or a purge's.
    fn next(&self) -> Option<u32> {
        let newest = self.edits.last().map_or(0, |edit| edit.version);
        newest.max(self.purged.unwrap_or(0)).checked_add(1)
    }
}

/// The visible versions under a turn or message prefix. Edit keys end with the big-endian
/// version, so the view gives each message's edits oldest first. A purge key has no suffix.
fn beside(view: &dyn View, prefix: &[u8]) -> BTreeMap<Vec<u8>, Beside> {
    let mut found: BTreeMap<Vec<u8>, Beside> = BTreeMap::new();
    for (key, row) in view.scan(&kinds::TURN_EDIT, prefix) {
        if let Some((message, _)) = key.split_last_chunk::<4>()
            && let Ok(edit) = row.read_in_form()
        {
            found.entry(message.to_vec()).or_default().edits.push(edit);
        }
    }
    for (key, row) in view.scan(&kinds::TURN_EDIT_PURGE, prefix) {
        // Never fall back to the original just because a purge marker is unreadable.
        let from = row.read_in_form::<PurgeRow>().map_or(u32::MAX, |p| p.from);
        found.entry(key).or_default().purged = Some(from);
    }
    found
}

/// Only replace text on messages already shown by Talk. A reader who cannot see the
/// version left by a purge gets no text, not a previous version. Quotes still use the
/// posted words and their original offsets.
pub(super) fn lay_over(call: &Call<'_>, turns: &mut [TurnSeen]) {
    let Some(first) = turns.first() else {
        return;
    };
    if !super::reactions::GIVES_TURNS.contains(call.verb) {
        return;
    }
    let conversation = conversation_of(first.row.room);
    if turns.len() > 1 {
        // In a room without edits, two bounded probes cover the whole page.
        let prefix = conversation_prefix_of(conversation);
        let end = prefix_upper_bound(&prefix);
        let empty = |kind: &Name| {
            call.view
                .scan_range(kind, &prefix, end.as_deref(), 1)
                .is_empty()
        };
        if empty(&kinds::TURN_EDIT) && empty(&kinds::TURN_EDIT_PURGE) {
            return;
        }
    }
    for turn in turns {
        let key = turn_row_key_in(conversation, turn.turn);
        let mut versions = beside(call.view, &key.key);
        if versions.is_empty() {
            continue;
        }
        for message in &mut turn.messages {
            // For concurrent continuations at one order, only the first by id is edited.
            let under = under_message(&key.key, message.row.order);
            if let Some(history) = versions.remove(&under) {
                match history.told().next_back() {
                    Some(Some(edit)) => message.text = Some(edit.text.clone()),
                    Some(None) => {}
                    None => message.text = None,
                }
            }
        }
    }
}

/// A turn this caller is shown, with its kept key and the place it stands at.
pub(super) struct Shown {
    pub key: RowKey,
    pub place: Place,
    pub row: Turn,
}

/// The turn `id`, as `talk.read.turn` shows it at the place of the call. No input here names its room, so each
/// conversation is asked for it by key: the index by place names them, whoever reads, and one from before that index
/// is named by the first turn of it this caller is shown.
pub(super) fn turn_shown(call: &Call<'_>, id: Id) -> Option<Shown> {
    let mut from = Vec::new();
    loop {
        let next = |table: &Name, to: Option<&[u8]>| {
            let rows = call.view.scan_range(table, &from, to, 1);
            let (key, _) = rows.first()?;
            key.get(..CONVERSATION_KEY).map(<[u8]>::to_vec)
        };
        let indexed = next(&kinds::ROOM_BY_PLACE, None);
        let conversation = next(&kinds::TURN, indexed.as_deref()).or(indexed)?;
        let key = [conversation.as_slice(), &id.to_stored()].concat();
        let key = RowKey::new(kinds::TURN, key);
        let row = call.view.get(&key);
        if let Some(row) = row.filter(|row| call.cx.place.is_inside(&row.place))
            && let Some((turn, ..)) = turn_of(&row)
            && turn_row_key(turn.room, id) == key
            && super::kept::matches_room(call, turn.room)
        {
            return Some(Shown {
                key,
                place: row.place,
                row: turn,
            });
        }
        from = prefix_upper_bound(&conversation)?;
    }
}

/// The message an input names, as it was posted, and what is kept beside it.
struct Target {
    key: RowKey,
    text: String,
    under: Vec<u8>,
    beside: Beside,
}

/// The message at `index` of `turn`: the first by its key, where two machines each went on with the turn.
fn message_at(call: &Call<'_>, turn: &Shown, index: u32) -> Result<Target, Refusal> {
    let rows = call.view.scan(&kinds::MESSAGE, &turn.key.key).into_iter();
    let mut messages = rows.filter_map(|(key, row)| {
        let (message, text, _) = message_of(&row)?;
        (message.order == index && turn_row_key(turn.row.room, message.turn) == turn.key)
            .then_some((key, text))
    });
    let (key, text) = messages.next().ok_or_else(no_such_message)?;
    let under = under_message(&turn.key.key, index);
    let beside = beside(call.view.view, &under).remove(&under);
    Ok(Target {
        key: RowKey::new(kinds::MESSAGE, key),
        text,
        under,
        beside: beside.unwrap_or_default(),
    })
}

/// [`message_at`], to write beside it: what is kept beside a message stands where its turn does.
fn message_here(call: &Call<'_>, turn: &Shown, index: u32) -> Result<Target, Refusal> {
    if turn.place != call.cx.place {
        let why = "a message is edited, and its history purged, at the place its turn stands at";
        return Err(refuse(words::EDIT_REFUSED, why.into()));
    }
    message_at(call, turn, index)
}

/// One answer for a message that never was, one this caller is not shown and one whose words it is not told.
fn no_such_message() -> Refusal {
    let why = "no such message is shown to this caller here";
    refuse(words::EDIT_REFUSED, why.into())
}

/// Whether the caller wrote `turn` and may still write in its room, as a post asks it. What a relay carried is an
/// Owner's words under the relay's name: they are not the relay's to change.
pub(super) fn is_its_author(call: &Call<'_>, turn: &Shown) -> bool {
    let (room, author) = (turn.row.room, turn.row.author);
    let in_the_room = || {
        call.core.room_has_member(room, author) || call.core.private_thread_has_member(room, author)
    };
    let carried = RowKey::new(kinds::RELAY_EVIDENCE, turn.key.key.clone());
    call.cx.actor.person_id() == Some(author) && in_the_room() && call.view.get(&carried).is_none()
}

fn writer(call: &Call<'_>) -> WriteContext {
    let outside = Writer {
        id: call.cx.actor.id,
        class: WriterClass::Outside,
    };
    WriteContext {
        writer: call.core.memory().writer().unwrap_or(outside),
        at: call.cx.at,
    }
}

fn unencoded(e: impl std::fmt::Display) -> Refusal {
    let why = format!("what is kept of an edit does not encode as its form: {e}");
    refuse(words::INPUT_UNREADABLE, why)
}

/// `talk.edit`: the turn's author or an Owner gives one message new words, a version of their own beside the others.
pub(super) fn edit(call: &Call<'_>, args: EditArgs) -> Result<Answer, Refusal> {
    let turn = turn_shown(call, args.turn).ok_or_else(no_such_message)?;
    if !is_its_author(call, &turn) && !call.cx.actor_is_owner(&call.core.owners()?) {
        let why = "a message is edited by its turn's author, while in the room, or by an Owner";
        return Err(refuse(words::EDIT_REFUSED, why.into()));
    }
    // A continuation can finish a turn without rewriting the end it was born with.
    let end = super::kept::answer_end(call, turn.row.room, args.turn, turn.row.end);
    if end != End::Complete {
        return Err(refuse(
            words::EDIT_REFUSED,
            "the turn is not complete".into(),
        ));
    }
    // Unlike a post, one edit cannot spill over into another message.
    let split_at = super::kept::limits(call)?.split_at;
    if args.text.trim().is_empty()
        || crate::stream_text::split_text_count(&args.text, split_at) != 1
    {
        let why = "an edit must have non-blank text that fits in one message";
        return Err(refuse(words::EDIT_REFUSED, why.into()));
    }
    let index = args.message_index.unwrap_or(0);
    let message = message_here(call, &turn, index)?;
    let declared = &call.body.decl.kinds;
    let kind = declared
        .iter()
        .find(|kind| kind.name == kinds::TURN_EDIT)
        .expect("the pack declares the kind it writes");
    let mut row = EditRow {
        version: 0,
        message_index: index,
        text: args.text,
        editor: call.cx.actor.id,
        edited_at: call.cx.at,
    };
    let first = message.beside.next().ok_or_else(no_such_message)?;
    for version in (first..=u32::MAX).take(CLOSED_MOST) {
        row.version = version;
        let key = edit_key(&message.under, version);
        let draft = Draft::in_form(key.clone(), kinds::TURN_EDIT, turn.place, &row);
        let draft = draft.map_err(unencoded)?;
        // The message is its source, so its readers alone read the new words.
        let source = std::slice::from_ref(&message.key);
        let memory = call.core.memory();
        match memory.put_table_row(call.view.view, kind, &writer(call), draft, source) {
            Ok(batch) => {
                let edited = Edited {
                    turn: args.turn,
                    message_index: index,
                    version,
                    edited_at: row.edited_at,
                };
                // A version is written once: of two edits of one reading the second is stale.
                return Ok(done(&edited, batch.expect(key, Expected::Absent)));
            }
            // That version was made while this author was away, or was erased: the new words go past it.
            Err(refused) if CLOSED.contains(&refused.word) => {}
            Err(refused) => return Err(refused),
        }
    }
    Err(no_such_message())
}

/// `talk.edit.purge`: the words that stand stay as they are, and every version before them is gone for good.
pub(super) fn purge(call: &Call<'_>, args: EditPurgeArgs) -> Result<Answer, Refusal> {
    // Asked before anything is looked up. A pack's call inside an Owner's act is that pack's choice, not the Owner's.
    if call.core.called_by_a_body() || !call.cx.actor_is_owner(&call.core.owners()?) {
        let why = "a history is purged by an Owner alone, in an act of his own";
        return Err(refuse(words::EDIT_REFUSED, why.into()));
    }
    let turn = turn_shown(call, args.turn).ok_or_else(no_such_message)?;
    let index = args.message_index.unwrap_or(0);
    let message = message_here(call, &turn, index)?;
    let version = message.beside.standing().ok_or_else(no_such_message)?;
    // By their keys, so that one that does not read is dropped too.
    let to = edit_key(&message.under, version).key;
    let table = &kinds::TURN_EDIT;
    let earlier = call
        .view
        .scan_range(table, &message.under, Some(&to), usize::MAX);
    let purged = EditPurged {
        turn: args.turn,
        message_index: index,
        version,
    };
    if message.beside.purged == Some(version) && earlier.is_empty() {
        return Ok(done(&purged, Batch::new()));
    }

    let key = RowKey::new(kinds::TURN_EDIT_PURGE, message.under.clone());
    let old = call.view.get(&key);
    let as_read = old.map_or(Expected::Absent, |old| Expected::Version(old.version()));
    let row = PurgeRow { from: version };
    let draft = Draft::in_form(key.clone(), kinds::TURN_EDIT_PURGE, turn.place, &row);
    // An edit made since this reading would leave the version kept here standing before it: the purge is then stale.
    let newer = edit_key(&message.under, version.saturating_add(1));
    let mut batch = Batch::new()
        .expect(newer, Expected::Absent)
        .expect(key, as_read)
        .put(draft.map_err(unencoded)?);
    for (key, _) in earlier {
        let key = RowKey::new(kinds::TURN_EDIT, key);
        let memory = call.core.memory();
        batch = batch.and(memory.delete_own_kind(call.view.view, &writer(call), &key)?);
    }
    Ok(done(&purged, batch))
}

/// `talk.edit.history`: every version of one message's words that this reader is told.
pub(super) fn history(call: &Call<'_>, args: EditHistoryArgs) -> Result<Answer, Refusal> {
    // The word `talk.read.turn` refuses with, and one text whether the turn is hidden or never was.
    let turn = turn_shown(call, args.turn).ok_or_else(|| {
        let why = "no such turn is shown to this reader at this place";
        refuse(words::NOT_IN_ROOM, why.into())
    })?;
    let index = args.message_index.unwrap_or(0);
    let message = message_at(call, &turn, index)?;
    let version = |edit: Option<&EditRow>| match edit {
        None => EditVersionSeen {
            version: 0,
            text: message.text.clone(),
            editor: turn.row.author,
            edited_at: turn.row.at,
        },
        Some(edit) => EditVersionSeen {
            version: edit.version,
            text: edit.text.clone(),
            editor: edit.editor,
            edited_at: edit.edited_at,
        },
    };
    let versions: Vec<_> = message.beside.told().map(version).collect();
    let stands = versions.last().ok_or_else(no_such_message)?;
    let seen = EditHistorySeen {
        turn: args.turn,
        message_index: index,
        current_text: stands.text.clone(),
        history_purged: message.beside.purged.is_some(),
        versions,
    };
    Ok(done(&seen, Batch::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    proptest! {
        /// Whatever edits and purges a message went through, the newest words stand, the versions told are those since
        /// the last purge with the one it kept, and none it dropped is told again, though its row be there still (one
        /// another machine sends later).
        #[test]
        fn the_newest_words_stand_and_no_dropped_version_is_told_again(
            purges in proptest::collection::vec(any::<bool>(), 0..24),
        ) {
            let mut beside = Beside::default();
            let mut told = vec![0];
            for purge in purges {
                if purge {
                    beside.purged = beside.standing();
                    told.drain(..told.len() - 1);
                } else {
                    let version = beside.next().expect("a version is left");
                    beside.edits.push(EditRow {
                        version,
                        message_index: 0,
                        text: String::new(),
                        editor: Id::of(Purpose::new("talk.test"), &[]),
                        edited_at: Moment(u64::from(version)),
                    });
                    told.push(version);
                }
                let versions = beside.told().map(|edit| edit.map_or(0, |edit| edit.version));
                prop_assert_eq!(versions.collect::<Vec<_>>(), told.clone());
                prop_assert_eq!(beside.standing(), told.last().copied());
            }
        }
    }
}
