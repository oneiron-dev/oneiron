//! Room conversations, branches and threads, including turns delivered in parts.
//!
//! Talk fills `memory.conversation_keeper`. Every turn goes through `body::kept::keep`,
//! the sole writer of the core's conversation, session, turn and message rows.
//! Each room maps to one conversation via [`kept_forms::conversation_of`].

pub mod board_section;

/// The ports this pack offers.
pub mod ports {
    use core_pack_api::base::register::Name;
    /// Room membership and `talk.carry` standing at the caller's place, offered and filled by `talk`.
    pub const ROOM: Name = Name::new("talk.room");
    /// Operation: `(room, person)` -> membership and `talk.carry` standing at this place.
    pub const ROOM_STANDING: Name = Name::new("talk.room.standing");
}
mod body;
pub mod conversation_shape;
mod declaration;
mod exchange;
pub mod facet_mentions;
pub mod forms;
pub mod kept_forms;
mod lead_defaults;
pub mod placed;
pub mod room_pages;
pub mod session;
pub mod stream_text;
pub mod turn_files;
pub mod turn_messages;
pub mod turn_plan;

#[cfg(test)]
mod tests;

pub use body::TalkBody;
pub use declaration::{VERSION, declaration};

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam): [`forms::walk`]
/// plus [`placed::walk_all`] for the guarded wake input/output extension codecs.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    placed::walk_all(w)
}

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("talk");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    // CHOICE[S1-Q1]: A, this pack is the one writer of the core's four kinds. A hearer lists these in `hears`; the
    // core declares them (need G50) and this pack declares none of them.
    pub const CONVERSATION: Name = core_pack_api::rows::conversation::TABLE_CONVERSATION;
    pub const SESSION: Name = core_pack_api::rows::conversation::TABLE_SESSION;
    /// The kind other packs hear: one row per turn, written once (`core_pack_api::rows::conversation::TurnBody`,
    /// this pack's fields in its `kept`: `kept_forms::TurnKept`).
    pub const TURN: Name = core_pack_api::rows::conversation::TABLE_TURN;
    /// One ordered part of a turn, written once (`MessageBody`; `kept_forms::MessageKept`).
    pub const MESSAGE: Name = core_pack_api::rows::conversation::TABLE_MESSAGE;
    /// For one conversation, the branch this machine reads as the main line. It stays on one machine.
    pub const HEAD: Name = Name::new("talk.head");
    /// Derived, made again from the turns: the main child of a parent, and a thread's count and last time.
    pub const LINE: Name = Name::new("talk.line");
    /// Derived, one row for each turn that was gone on with: the order of its last message as a number, no word of
    /// content. Keyed under the turn, it goes with the turn's erase. Declared with the code that writes it (G50).
    pub const TURN_TAIL: Name = Name::new("talk.turn.tail");
    /// One row for each once-for key of an answered turn (TALK-I5): the id of its one answer, no word of content.
    /// Keyed under the answered turn, it goes with that turn's erase.
    pub const TURN_ONCE: Name = Name::new("talk.turn.once");
    /// The end of a session by `talk.session.close` (a session row is born once): no word, keyed under the session's
    /// kept key, so it goes with the session's erase.
    pub const SESSION_CLOSED: Name = Name::new("talk.session.closed");
    /// A room's turns by time, written at post (row hole-room-read-flat): ids and moments, no word of content, keyed
    /// under the conversation's kept key, so it goes with the conversation's erase. A page of a room reads about its
    /// own turns, from either end or from a turn, whatever the room holds.
    pub const ROOM_INDEX: Name = Name::new("talk.room.index");
    /// A room's turns by time AT EACH PLACE they were written (row thread-read-flat): the same ids and moments as
    /// `talk.room.index`, in one family for each place (the room's, a private thread's), each row at its turn's place,
    /// and one row naming each such place. A read at a private thread's place walks only the families of the places
    /// that hold it, so it costs what it returns, not the room's length. Keyed under the conversation's kept key.
    pub const ROOM_BY_PLACE: Name = Name::new("talk.room.by_place");
    /// The turn a home room was born from and the project it is the home of, ids alone (`talk.room.link_origin`): one
    /// row for each such room, at the project's place, read by whoever reads there. Keyed under the room's
    /// conversation, so it goes with the conversation's erase.
    pub const ROOM_ORIGIN: Name = Name::new("talk.room.origin");
    /// A turn that arrives in parts, on the machine that takes it: ids, counts and moments, and its saved text as
    /// large bytes that go with the row.
    pub const STREAM: Name = Name::new("talk.stream");
    /// One saved part of a stream's text, keyed under its stream; dropped with it.
    pub const STREAM_PART: Name = Name::new("talk.stream.part");
    /// The newest take of a room's wake (`forms::WakeMark`), keyed under the room's conversation.
    pub const WAKE_MARK: Name = Name::new("talk.wake.mark");
    /// The place-level fence and start accounting for guarded wakes (`placed::SlotState`), keyed by exact place.
    pub const WAKE_SLOT: Name = Name::new("talk.wake.slot");
    pub const RELAY_EVIDENCE: Name = Name::new("talk.relay.evidence");
    /// One bound relay route for a room, keyed under the room's conversation so it goes with the
    /// conversation's erase.
    pub const RELAY_BINDING: Name = Name::new("talk.relay.binding");
    /// One typed room choice card, attached to its ask turn.
    pub const CHOICE: Name = Name::new("talk.choice");
    /// The single winning settlement of a room choice card, attached to its ask turn.
    pub const CHOICE_WINNER: Name = Name::new("talk.choice.winner");
    /// A watch rule's last sample of each subject it watches, and each hit that made the lead's
    /// wake due: one for each rule, subject and episode or civil slot. Keyed under the room's
    /// conversation, so it goes with the conversation's erase.
    pub const WATCH_HIT: Name = Name::new("talk.watch.hit");
    /// One entry of a reaction: a CLAIM about a turn or about one message of it, in the core's table of claims (it
    /// has no table of its own). One entry for each put and each take-back, under an identity of its own, so two
    /// machines' entries both stand; which marks stand is the chain's word (`core_pack_api::reaction_chain`). It goes
    /// with the erase of the turn. A mark a platform mirrors is this same kind.
    pub const REACTION: Name = Name::new("talk.reaction");
    /// One file part of a turn (`turn_files::FileRow`): the pin of a kept file's version in ids and numbers, with what
    /// its poster states of it, and no word of the file. Keyed under the turn, it goes with the turn's erase; an erase
    /// of the file leaves it, and it then says that a file was here.
    // CHOICE[turn-file-names]: the row that asked for file parts names their Setting alone. The names of their kind,
    // their two verbs, their refusal's word and their forms, here and in `forms::names`, are its builder's.
    pub const TURN_FILE: Name = Name::new("talk.turn.file");
    /// One note part of a turn (`turn_files::NoteRow`): the note's id and the version it is carried at, and no word of
    /// the note. Keyed under the turn, it goes with the turn's erase; an erase of the note leaves it, and it then says
    /// that a note was here.
    pub const TURN_NOTE: Name = Name::new("talk.turn.note");
    /// Inert presentation of a message, erased with its turn.
    pub const TURN_VIEW: Name = Name::new("talk.turn.view");
    /// One edit of a message (`body::edits`): the words that stand in place of the posted ones from then on, who wrote
    /// them and when. Keyed under the message's turn, by the message's place in it and the version, so each version is
    /// a row of its own and none is written over. It goes with the turn's erase; the message stays as it was posted.
    pub const TURN_EDIT: Name = Name::new("talk.turn.edit");
    /// An Owner's purge of a message's earlier words: the version its words are told from. It holds no word of them.
    pub const TURN_EDIT_PURGE: Name = Name::new("talk.turn.edit.purge");
    /// Of which facets a turn is: its author's, and those it is addressed to (`body::facets`).
    pub const TURN_FACET: Name = forms_talk::TURN_FACET;
}

/// What this pack asks of the notes pack by name alone: a pack depends on no other pack.
pub(crate) mod leans_on {
    use core_pack_api::base::register::Name;
    /// Read: what a message shows of a note, for a reader of the note.
    pub const NOTES_ATTACHMENT_VIEW: Name = Name::new("notes.attachment.view");
    /// The power that read is under.
    pub const NOTES_BRIEF_VIEW: Name = Name::new("notes.brief.view");
    /// The kind of the row that stands while its note does.
    pub const NOTES_WITNESS: Name = Name::new("notes.witness");
}

/// Its verbs.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Write: a turn, whole. `forms::PostArgs` to `forms::Posted`; with files between its texts, or ended in the
    /// host's own words (`forms::TurnMark::HostEnded`), `turn_files::PostInput`.
    pub const TURN_POST: Name = Name::new("talk.turn.post");
    /// Write: a turn no longer shows one of its file parts, by its author or an Owner; the file stays where it is kept.
    /// `turn_files::FileNamed` to the same.
    pub const TURN_FILE_TAKE_OUT: Name = Name::new("talk.turn.file.take_out");
    /// Write: one message of a turn is given new words, by the turn's author or an Owner. The posted message stays as it
    /// is, and every read that gives the turn gives the new words. `forms::EditArgs` to `forms::Edited`.
    pub const EDIT: Name = Name::new("talk.edit");
    /// Write: an Owner drops for good every version of a message's words but the one that stands.
    /// `forms::EditPurgeArgs` to `forms::EditPurged`.
    pub const EDIT_PURGE: Name = Name::new("talk.edit.purge");
    /// The author of a turn names the facet they spoke as.
    pub const TURN_STAMP_FACET: Name = Name::new("talk.turn.stamp_facet");
    pub const READ_TURN_FACETS: Name = Name::new("talk.read.turn_facets");
    /// Write: asks the author of a turn to go on with it or to make it again; a turn with no text.
    pub const TURN_ASK_AGAIN: Name = Name::new("talk.turn.ask_again");
    /// Write: the caller's mark on a turn or on one message of it. `forms::ReactionArgs` to `forms::Reacted`. A mark
    /// that stands already stays as it is, and nothing is written.
    pub const REACTION_PUT: Name = Name::new("talk.reaction.put");
    /// Write: takes the caller's own mark back. `forms::ReactionArgs` to `forms::Reacted`.
    pub const REACTION_TAKE_BACK: Name = Name::new("talk.reaction.take_back");
    /// Write: a job's end, written from outside by whoever ran the job (a carrier's seat, the Owner): a turn as
    /// `talk.turn.post` writes it (`forms::PostArgs` to `forms::Posted`), marked `forms::TurnMark::JobEnd` on its row.
    /// Under a power of its own, so a Grant can hold it without the power to post, and a post never carries the mark.
    pub const TURN_JOB_END: Name = Name::new("talk.turn.job_end");
    /// Write: opens a turn that arrives in parts. `forms::StreamBeginArgs` to `forms::StreamSeen`.
    pub const STREAM_BEGIN: Name = Name::new("talk.stream.begin");
    /// Write: saves the next part of the text. `forms::StreamAppendArgs` to `forms::StreamSeen`.
    pub const STREAM_APPEND: Name = Name::new("talk.stream.append");
    /// Write: the turn and its messages, complete, and the stream's row dropped, in one commit.
    pub const STREAM_FINISH: Name = Name::new("talk.stream.finish");
    /// Write: the turn from the saved text, incomplete, and the row dropped.
    pub const STREAM_CANCEL: Name = Name::new("talk.stream.cancel");
    /// The job armed for one stream, and its verb: ends an idle stream as incomplete with its text kept.
    pub const STREAM_END_IDLE: Name = Name::new("talk.stream.end_idle");
    /// Write: this machine reads another branch as the main line.
    pub const HEAD_MOVE: Name = Name::new("talk.head.move");
    /// Keep a source snapshot and index its readable parts, at the frame's place.
    pub const SESSION_INGEST: Name = Name::new("talk.session.ingest");
    /// Talk's own nested commit. The outer ingest indexes the standing rows.
    pub const SESSION_KEEP: Name = Name::new("talk.session.ingest.keep");
    pub const READ_SESSION: Name = Name::new("talk.read.session");
    /// Write: ends the open session of a room; the next turn opens a new one.
    pub const SESSION_CLOSE: Name = Name::new("talk.session.close");
    /// Write: a home room, at its project's place, points at the turn of another room it was born from.
    pub const ROOM_LINK_ORIGIN: Name = Name::new("talk.room.link_origin");
    /// Read: a room by time and id, with visible answer links on its headers.
    pub const READ_ROOM: Name = Name::new("talk.read.room");
    /// Read: a thread from its root.
    pub const READ_THREAD: Name = Name::new("talk.read.thread");
    /// Read: the threads of a room this reader is shown, the newest activity first: links, moments and counts, no text.
    pub const READ_THREADS: Name = Name::new("talk.read.threads");
    /// Read: the answers to a turn and the strips of what they quote, paged.
    pub const READ_REPLIES: Name = Name::new("talk.read.replies");
    /// Read: one turn, with the same visible answer link as on its header.
    pub const READ_TURN: Name = Name::new("talk.read.turn");
    /// Read: every version of one message's words, the posted ones first. `forms::EditHistoryArgs` to
    /// `forms::EditHistorySeen`.
    pub const EDIT_HISTORY: Name = Name::new("talk.edit.history");
    /// Read: a stretch of the bytes of one file part of a turn. `turn_files::ReadFileArgs` to `turn_files::FileRead`.
    pub const READ_TURN_FILE: Name = Name::new("talk.read.turn_file");
    /// Read: `talk.turn.post` takes notes among its parts here. No arguments, to `forms::PartsNoteSupported`; a vault
    /// whose pack is older has no such verb.
    pub const PARTS_NOTE: Name = Name::new("talk.parts.note");
    /// Read: a span between two turns.
    pub const READ_SPAN: Name = Name::new("talk.read.span");
    /// Read: which model answered each turn, in the order shown; no route, login, credential or seat.
    pub const READ_TURN_MODELS: Name = Name::new("talk.read.turn_models");
    /// Read: the caller's open asks, in every room it is shown: each turn addressed to it that no turn answers yet,
    /// in full (its text, its room, its thread, its asker), oldest first. No arguments.
    pub const READ_ASKS: Name = Name::new("talk.read.asks");
    /// Read: for each room the caller names, in its order, the moment of the newest turn
    /// the caller is shown there; none when it is shown no turn of that room.
    /// `forms::ReadLastActivityArgs` to `forms::LastActivities`. Nothing new is stored: a
    /// room written before the index is read whole.
    pub const READ_LAST_ACTIVITY: Name = Name::new("talk.read.last_activity");
    /// The entry that fills the context board's port `board.section`: the reader's room, its recent turns as
    /// references. Only the core calls it.
    pub const BOARD_SECTION: Name = Name::new("talk.board_section");
    /// The entry that fills this pack's own port `talk.room` (`talk.room.standing`). Only the core calls it.
    pub const ROOM_STANDING: Name = Name::new("talk.room.standing");
    /// Read: what is due at the frame's ONE place for a room's lead (`forms::WakeArgs` to `forms::WakeLine`), the
    /// carrier's read of the wake, under a power of its own.
    pub const WAKE_READ: Name = Name::new("talk.wake.read");
    /// Write: takes what is due (`forms::WakeArgs` to `forms::WakeLine`); its mark is a row of `kinds::WAKE_MARK`.
    pub const WAKE_TAKE: Name = Name::new("talk.wake.take");
    /// Read: the open asks and requests at the frame's ONE place (`forms::PlaceAsksArgs` to `forms::PlaceAsks`).
    pub const READ_PLACE_ASKS: Name = Name::new("talk.read.place_asks");
    /// Write: the Owner's answer on ONE ask or request, carried (`forms::CarryArgs` to `forms::Posted`): a turn of
    /// the carrier's marked `forms::TurnMark::Carried`, addressed to who asked (q84; row m3-carried-answer-on-one-ask).
    pub const TURN_CARRY_ANSWER: Name = Name::new("talk.turn.carry_answer");
    /// Write: one attested sample of a watch rule's stored read (`forms::Sample` to
    /// `forms::Sampled`), by the rule's reader at the rule's exact place, under a power of its own.
    pub const WATCH_SAMPLE: Name = Name::new("talk.watch.sample");
    pub const RELAY_SAY: Name = Name::new("talk.relay.say");
    /// Direct proved Owner binds one expiring role-less Delegate Grant to a room, lead and route at the
    /// room's exact place, and sets the highest band the phone may show through it
    /// (`forms::RelayBindInput` to `forms::RelayBindOutput`).
    pub const RELAY_BIND: Name = Name::new("talk.relay.bind");
    /// Bound relay seat reads addressed mail from its bound lead to the Grant's Owner giver without
    /// consumption (`forms::RelayReadArgs` to `forms::RelayRead`), under a power of its own.
    pub const RELAY_READ: Name = Name::new("talk.relay.read");
    /// Lead creates one typed trunk choice card addressed to one Owner (`forms::ChoiceArgs` to `forms::Posted`).
    pub const TURN_CHOICE: Name = Name::new("talk.turn.choice");
    /// Bound relay seat settles one eligible room choice card (`forms::RelayPressArgs` to `forms::RelayTurn`).
    pub const RELAY_PRESS: Name = Name::new("talk.relay.press");
}

/// Grant powers share names with verbs. Some verbs share a power, while
/// carriers, job ends and relay operations have narrower grants.
pub mod powers {
    use core_pack_api::base::register::Name;
    pub const POST: Name = super::verbs::TURN_POST;
    pub const SESSION_INGEST: Name = super::verbs::SESSION_INGEST;
    pub const READ: Name = super::verbs::READ_ROOM;
    pub const JOB_END: Name = super::verbs::TURN_JOB_END;
    /// A carrier's three, each under its own power that no role preset holds (row m3-carrier-reads-are-verbs-of-their-own).
    pub const WAKE_READ: Name = super::verbs::WAKE_READ;
    pub const WAKE_TAKE: Name = super::verbs::WAKE_TAKE;
    pub const PLACE_ASKS: Name = super::verbs::READ_PLACE_ASKS;
    /// The carried answer, under its own power that no role preset holds (row m3-carried-answer-on-one-ask).
    pub const CARRY_ANSWER: Name = super::verbs::TURN_CARRY_ANSWER;
    /// A watch rule's reader, under its own power that no role preset holds.
    pub const WATCH_SAMPLE: Name = super::verbs::WATCH_SAMPLE;
    /// Relay binding and mail read, each under its own power that no role preset holds.
    pub const RELAY_BIND: Name = super::verbs::RELAY_BIND;
    pub const RELAY_READ: Name = super::verbs::RELAY_READ;
    pub const RELAY_SAY: Name = super::verbs::RELAY_SAY;
    pub const RELAY_PRESS: Name = super::verbs::RELAY_PRESS;
}

/// Its Setting keys. The wake clock, lead kit and watch rules are Risky.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The Owner's limits for automatic wakes, a map by exact place: its key is `decls::setting::place_key`'s, or a
    /// world's bare id for the whole of it, and its entry reaches no other place. Empty by default.
    pub const WAKE_CLOCK: Name = Name::new("talk.wake.clock");
    /// Non-secret budgets and paces for the lead kit (`lead_defaults` has their names). No budget is
    /// set by default, and one the map does not name is no limit. Setting one does not enrol a world.
    pub const LEAD_DEFAULTS: Name = Name::new("talk.lead.defaults");
    /// Explicit enrolment by whole world id, independent of the wake clock. Empty by default.
    pub const LEAD_PLACES: Name = Name::new("talk.lead.places");
    /// The Owner's watch rules: typed saved reads, their predicates and exact targets, each rule a
    /// map (`body::watch`). Only a rule's reader makes a lead's wake due by them. Empty by default.
    pub const WATCH_RULES: Name = Name::new("talk.watch.rules");
    /// Seconds of quiet after which the next turn opens a new session. Refuses nothing.
    pub const SESSION_IDLE_AFTER: Name = Name::new("talk.session.idle_after");
    /// Seconds after the last part at which an idle stream is ended as incomplete, its text kept.
    /// Not set by default: an idle stream is not ended.
    pub const STREAM_IDLE_AFTER: Name = Name::new("talk.stream.idle_after");
    /// Bytes of text after which a turn's text goes on in its next message. Refuses nothing.
    pub const MESSAGE_SPLIT_AT: Name = Name::new("talk.message.split_at");
    /// Seconds a quiet thread shows as live.
    pub const THREAD_FRESH_FOR: Name = Name::new("talk.thread.fresh_for");
    /// The most strips one page of `talk.read.replies` gives; a stored 0 reads as 1.
    pub const REPLY_STRIPS_PAGE_MAX: Name = Name::new("talk.reply_strips.page_max");
    /// The most turns one call of `talk.read.turn_models` reads.
    pub const READ_TURN_MODELS_MAX: Name = Name::new("talk.read.turn_models_max");
    /// The most people one turn addresses; a post that addresses more is refused `talk.too_many`.
    /// Not set by default: no ceiling.
    pub const TURN_ADDRESSED_MAX: Name = Name::new("talk.turn.addressed_max");
    /// The most parts one post holds, its files and notes among them; a post of more is refused `talk.too_many` (a longer turn
    /// arrives as a stream). Not set by default: no ceiling.
    pub const TURN_PARTS_MAX: Name = Name::new("talk.turn.parts_max");
    /// The most bytes a file has that a post puts into its turn; a larger one is refused `talk.too_many`.
    /// Not set by default: no ceiling.
    pub const TURN_FILE_BYTES_MAX: Name = Name::new("talk.turn.file_bytes_max");
    pub const CHOICE_OPTIONS_MAX: Name = Name::new("talk.choice.options_max");
    pub const CHOICE_TEXT_BYTES_MAX: Name = Name::new("talk.choice.text_bytes_max");
    /// The most parts one stream saves; a part past it is refused `talk.too_many` (end the stream, go on in a new one).
    /// Not set by default: no ceiling.
    pub const STREAM_PARTS_MAX: Name = Name::new("talk.stream.parts_max");
    /// The most turns one page of `talk.read.room` serves; a larger ask is served this many, the rest by the cursor.
    /// Not set by default: the caller's count stands.
    pub const READ_ROOM_PAGE_MAX: Name = Name::new("talk.read.room_page_max");
    /// Risky, Owner-only Vault map from exact place to return room, lead and typed handlers.
    pub const CARRY: Name = Name::new("talk.carry");
    /// Risky, Owner-only Vault map from exact place (keyed as `WAKE_CLOCK`) to bound room, lead, issuing carrier,
    /// authorised turn workload id and current authority revision. Empty by default.
    pub const WAKE_PLACEMENT: Name = Name::new("talk.wake.placement");
    /// Milliseconds a room's turns settle before they wake its lead: a burst of the Owner's messages wakes one turn,
    /// [`super::WAKE_DEBOUNCE_DEFAULT_MS`] by default, at most [`super::WAKE_DEBOUNCE_MAX_MS`] (also the most a burst
    /// is held after its first turn); 0 wakes at the first turn, as before this key.
    pub const WAKE_DEBOUNCE_MS: Name = Name::new("talk.wake.debounce_ms");
}

/// The settle debounce a room's wake has when `talk.wake.debounce_ms` says nothing, in milliseconds.
pub const WAKE_DEBOUNCE_DEFAULT_MS: u64 = 3_500;

/// The most a room's wake is held for a burst to settle, after the burst's first turn, in milliseconds; also the
/// largest `talk.wake.debounce_ms` read.
pub const WAKE_DEBOUNCE_MAX_MS: u64 = 12_000;

/// The effect its writes reach. Not guarded.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("talk.rows");
}

/// The words a done act's receipt can end in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const POSTED: Name = Name::new("talk.posted");
    pub const ARRIVING: Name = Name::new("talk.arriving");
    pub const COMPLETE: Name = Name::new("talk.complete");
    pub const INCOMPLETE: Name = Name::new("talk.incomplete");
    pub const CONTINUED: Name = Name::new("talk.continued");
    pub const REGENERATED: Name = Name::new("talk.regenerated");
    pub const ASKED_AGAIN: Name = Name::new("talk.asked_again");
    pub const HEAD_MOVED: Name = Name::new("talk.head_moved");
    /// A cancel posted nothing and dropped a stream's saved text that no act could post (`HandedOver::Dropped`).
    pub const DROPPED: Name = Name::new("talk.dropped");
    pub const REACTED: Name = Name::new("talk.reacted");
    pub const REACTION_TAKEN_BACK: Name = Name::new("talk.reaction_taken_back");
    /// The mark was put or taken back before, and stands as it was left: the act wrote nothing.
    pub const REACTION_REPLAYED: Name = Name::new("talk.reaction_replayed");
    pub const ALL: &[Name] = &[
        POSTED,
        ARRIVING,
        COMPLETE,
        INCOMPLETE,
        CONTINUED,
        REGENERATED,
        ASKED_AGAIN,
        HEAD_MOVED,
        DROPPED,
        REACTED,
        REACTION_TAKEN_BACK,
        REACTION_REPLAYED,
    ];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The head is not the one the writer read (`talk.head.move`). A post on an older head is no refusal: it lands
    /// as a second child and moves no head.
    pub const STALE_HEAD: Name = Name::new("talk.stale_head");
    /// A turn posted with `once_for` already has its one answer. The refusal's text names the first answer: the
    /// hex id of that turn is the text after the last space.
    pub const ALREADY_ANSWERED: Name = Name::new("talk.already_answered");
    /// A person addressed by id is not on the roster of the room (or of the private thread); or a typed handle names
    /// nobody on it, or more than one person (the text ends in the handle); or a stream is begun by
    /// a machine's or a pack's own act, which is no person and no agent; or the writer of a stream's saved text is no
    /// longer of the room when its end would post it. Whether the WRITER of a post by hand may post is the Gate's.
    pub const NOT_IN_ROOM: Name = Name::new("talk.not_in_room");
    /// The shape of the conversation refuses the append, the span or the move (the text says which rule).
    pub const SHAPE_REFUSED: Name = Name::new("talk.shape_refused");
    /// A post that names both `continues` and `regenerates`, or one of them with a turn that cannot take it (not
    /// the writer's own, not in this room, already complete for `continues`).
    pub const LINK_REFUSED: Name = Name::new("talk.link_refused");
    /// A quote that names no text of the message it quotes (the text says which rule).
    pub const QUOTE_REFUSED: Name = Name::new("talk.quote_refused");
    /// A post with no file part, no note part and no part with text.
    pub const NOTHING_TO_POST: Name = Name::new("talk.nothing_to_post");
    /// The stream named is not open on this machine at the act's place, or is not the caller's.
    pub const NO_SUCH_STREAM: Name = Name::new("talk.no_such_stream");
    /// A page was asked for that the reads do not serve (the text says which bound).
    pub const PAGE_REFUSED: Name = Name::new("talk.page_refused");
    /// A count in the input is over the value of a Setting (the text names the key and its value).
    pub const TOO_MANY: Name = Name::new("talk.too_many");
    /// The input does not decode as the verb's form.
    pub const INPUT_UNREADABLE: Name = Name::new("talk.input_unreadable");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("talk.no_such_entry");
    /// The verb's write is not built in this build: nothing was written. It names the verb. No verb refuses with it now.
    pub const NOT_BUILT: Name = Name::new("talk.not_built");
    /// `talk.turn.carry_answer` names no ask or request at the frame's place (an id that is no talk ask, such as a
    /// grant, a role, a permission, a consent or a Setting, or an ask at another place): nothing was written. A
    /// carried answer carries words on an ask, never standing (q84).
    pub const NOT_AN_ASK: Name = Name::new("talk.not_an_ask");
    /// A bound `talk.turn.job_end` call failed caller, report, request note, room or act verification.
    pub const INVALID_JOB_END: Name = Name::new("talk.invalid_job_end");
    /// A mark that is empty, too long or holds a control character (the text says which).
    pub const MARK_REFUSED: Name = Name::new("talk.mark_refused");
    /// The caller never put this mark there: there is nothing of its own to take back.
    pub const NO_REACTION: Name = Name::new("talk.no_reaction");
    /// A file part that cannot be posted, read or taken out: its pin names no kept version or not that version's bytes,
    /// or its file is withheld from the reader, erased or archived (the text says which).
    pub const FILE_REFUSED: Name = Name::new("talk.file_refused");
    /// A note part that cannot be posted. One answer, whatever the reason: the post says nothing of a note the poster
    /// may not know of.
    pub const NOTE_REFUSED: Name = Name::new("talk.note_refused");
    /// A message that is not the caller's to edit or to purge, or none that this caller is shown (the text says which).
    pub const EDIT_REFUSED: Name = Name::new("talk.edit_refused");
    /// A facet that is not named as one, or a stamp that is not the caller's to make (the text says which).
    pub const INVALID_FACET: Name = Name::new("talk.invalid_facet");
    pub const RELAY_DENIED: Name = Name::new("relay.denied");
    pub const RELAY_BAD_SOURCE: Name = Name::new("relay.bad_source");
    pub const RELAY_SOURCE_CONFLICT: Name = Name::new("relay.source_conflict");
    pub const RELAY_BAD_OPTION: Name = Name::new("relay.bad_option");
    pub const RELAY_CLOSED: Name = Name::new("relay.closed");
    pub const ALL: &[Name] = &[
        STALE_HEAD,
        ALREADY_ANSWERED,
        NOT_IN_ROOM,
        SHAPE_REFUSED,
        LINK_REFUSED,
        QUOTE_REFUSED,
        NOTHING_TO_POST,
        NO_SUCH_STREAM,
        PAGE_REFUSED,
        TOO_MANY,
        INPUT_UNREADABLE,
        NO_SUCH_ENTRY,
        NOT_BUILT,
        NOT_AN_ASK,
        INVALID_JOB_END,
        MARK_REFUSED,
        NO_REACTION,
        FILE_REFUSED,
        NOTE_REFUSED,
        EDIT_REFUSED,
        INVALID_FACET,
        RELAY_DENIED,
        RELAY_BAD_SOURCE,
        RELAY_SOURCE_CONFLICT,
        RELAY_BAD_OPTION,
        RELAY_CLOSED,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> TalkBody {
    TalkBody::new()
}

thread_local! {
    static WRITES_ROOM_INDEX: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// For a test of a room written before the index (row hole-room-read-flat): on this thread, posts write no row of
/// `talk.room.index` while `false`, as the code before the index did. On by default.
#[doc(hidden)]
pub fn writes_room_index(on: bool) {
    WRITES_ROOM_INDEX.with(|w| w.set(on));
}

pub(crate) fn room_index_written() -> bool {
    WRITES_ROOM_INDEX.with(|w| w.get())
}
