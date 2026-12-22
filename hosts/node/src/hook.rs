//! `hook start` and `hook end`: a turn of an agent that stays in its own harness starts with what the vault recalls
//! for it and ends kept in the vault. For Claude Code they are two hooks (`UserPromptSubmit` or `SessionStart`, and
//! `Stop`); a company's loop runs the same two commands around each turn. Both speak at the door as the person whose
//! key `--as <folder>` names (else as the door's own holder), and only a separately admitted start score may ask a model.
//!
//! - `[--as <folder>] hook start [--query <words>] [--place <json>] [--room <id>] [--count <n>]`: first, at a place,
//!   the person's own newest note of kind `plan` (the notes pack's kind; `notes.list` gives the newest first by the
//!   time its row was stamped), as it reads now: its id, its kind, its version (the pin `memory.read_document_at`
//!   takes) and its text's first 1,200 characters (read as a slice: no more of the text than is shown), whatever
//!   the words find. Next, where the person stands: its own newest note of kind
//!   `decision`, its own newest of kind `result` and its own newest of kind `research` (each from `notes.list` of that
//!   kind, the newest first, the same bounded read as the plan's; the notes starts keep for themselves under
//!   `research`, a long start's map and an ended mark, are none of them), and with each every other of its kind the
//!   person wrote in the same turn of the start's room (since the start that opened that turn), whatever the words.
//!   Then the turn's words, from `--query` or the standard input
//!   (plain text, or a hook's JSON with `prompt`), are looked up: the notes `notes.find` gives for them take the slots
//!   left of `2 * count` (count 3), each with its id and kind, no note twice; of two found notes of near rank (scores
//!   within a quarter of the higher) the newer comes first. Then the best `count` of the room's newest kept turns
//!   that hold the words, the most of them first. A turn the hooks kept (opened by a start, or an end's turn of its
//!   own: what a harness asked and said) is no recall line while the notes hold any of the words: the harness has
//!   those turns and the person pages them; a turn said in the room otherwise (its discussion) is. A turn holds the
//!   words as the note search finds them: ONE parse, the vault's word rule (`core_memory::index::channel_terms`),
//!   cuts the words and both the notes and the turns, so a Japanese task written without spaces finds a turn by
//!   the same terms it finds a note by. Then the person's open asks (`checkin.open_asks`), each with its identifier
//!   and its effect, which `checkin.answer` takes. THE TASKS GIVEN TO THE PERSON (row m3-dispatch-to-seat): with a
//!   table (`--table <json>`, else `ONEIRON_TABLE`: the place where a lane's rows stand), the live tasks there given
//!   to the person by name (`tasks.list` with `asked`, read in the start's last request, once the person is known),
//!   each as `- task <id> given to you by name at the table, <state>: <line>`. No word is left out for its length.
//!   A task closed by another's hand while the person's try stands (row m3-table-close-is-closed-in-the-vault) is
//!   shown `closed (<state>) by <who>, why: <reason>` in place of its state, until that try ends.
//!   THE STATE AN EARLIER TRY LEFT (row m3-handover-to-next-seat): under each such task, the words the newest earlier
//!   try that ended left on it (`tasks.tries`: a seat that ended mid-row gave the row back with its state, what is
//!   done, what runs, what to check next, the files, its branch and newest commit), whole, line by line; two more
//!   requests, only when tasks are given.
//!   THE RESULT KEPT FROM AN EARLIER TRY (row tasks-repeat-shows-result-and-check): of a live task repeated after
//!   `tasks.redo` or a steering reopen (taken by another or not), the same `tasks.tries` answer names the result it
//!   keeps (`prior_check`): that result is shown in place of the state above, whole and marked set aside, with only
//!   the check recorded with it (the ask or the review behind it, the revision it was judged against, who judged, that
//!   revision's done means) and the reason whoever set it aside gave, when one was given; nothing else of the earlier
//!   work. The starter's [`HANDOFF_VAR`] chooses: `result` (unset, or a word this host does not know), `none` (the
//!   task's line alone, no read for it) or `history` (also every ended try's words and every note left as a result
//!   was set aside).
//!   THE ANSWERS TO THE PERSON'S QUESTIONS (row m3-question-rows-inside): with a table, the person's questions there
//!   (`tasks.questions` with `asker`, in the same last request) that the steering one answered, each the question and
//!   the answer whole, line by line, with who answered and when; once: the key folder keeps a mark of each shown
//!   ([`ANSWERS_SHOWN`]).
//!   THE DIRECTION AT THE TABLE (row m3-look-cycle-inside): with a table, the lane's direction note there (the newest
//!   note at the table's place tagged [`DIRECTION_TAG`], listed in the recall request, its text read in the last one),
//!   whole, line by line, with who wrote it and who rewrote it last: the one note the steering seat rewrites in place.
//!   THE CHARTER AT THE PLACE: the person's own newest note tagged [`CHARTER_TAG`]. Read its
//!   version and the start policy with the recall. Show the whole text once per intact context
//!   by default, then the versioned read until the page or the context changes. A place with
//!   none shows what it showed before, byte for byte. A charter longer than the one
//!   slice read there (row m3-long-charter-shown-whole) is read on by further slices at the same version, in ONE more
//!   request, to its end, and shown whole, in order and once; past [`CHARTER_SHOWN`] characters it is shown to them
//!   with one last line that says so and names the read that gives the rest.
//!   THE CODE MODE GUIDE (row code-mode-guide-at-the-start-and-in-verbs): with Code Mode in force, a session's first
//!   start and its first after a compaction (with a Board, each keyframe) show a seat granted `codemode.execute` at
//!   its place how to write and run a program ([`crate::code_mode_guide`]), for one read more (`pack.list_verbs`, as
//!   the seat). A later start neither reads nor shows it; a seat without that grant and a vault without Code Mode are
//!   shown what they were before, byte for byte.
//!   THE ANSWERS TO THE PERSON'S ASKS AND REQUESTS (row m3-lead-sees-answers-and-knows-requests): in the start's room,
//!   every Complete turn of another linked to the person's room ask or beginning with the
//!   [`ANSWER_TO`] ask or request prefix that stands after the person's newest ended turn
//!   and is addressed to the person, read whole, oldest first, in a block of its own before the
//!   recall: its words whole, line by line, with what it answers, its turn, who answered and when. It is shown at each
//!   start until a turn of the person begun after it has ended (a turn the hooks kept: opened by a start, or an end's
//!   own; a turn the person posts in the room, an ask, ends none); an answer to another seat is never in it; a room with
//!   none shows what it showed before, byte for byte. The headers' page reads on toward older turns only when it does
//!   not hold the person's newest Complete turn.
//!   THE FIRST START OF A SESSION (row m3-first-start-shows-what-was-carried): a new seat (a harness and model swapped
//!   under the same person, or a fresh harness session) starts with a plain task, and a recall by the task's words
//!   alone showed it nothing of what was carried for it. So at a session's FIRST start in the room, whatever its words,
//!   the start shows, after the newest plan: the newest handover carried for the person (its own newest plan titled
//!   [`CARRIED`]) whole, as the charter is shown; the titles of its carried memory notes (its own notes of kind
//!   [`MEMORY_KIND`] titled so), each with the one call that reads it; and, when a handover was carried for it or the
//!   start names no query (row door-start-no-query-shows-old-turns: the door's start for a session no hook started, a
//!   hook start with no words; no query is not a query that matches nothing), its last Complete turns in the room's
//!   page (at most [`FIRST_TURNS`]), oldest first (a fresh session of a seat with nothing carried whose start names
//!   words recalls by them alone: TEAM3-09, a start whose words match nothing shows no earlier turn). THE SIGN is what the vault holds already: the start names a session, and
//!   the person's newest turn in the room's page that a start opened was not opened by that session (its opening's
//!   `session:` line, read cut in the start's last request, no request more), or the page holds none. A start of a
//!   session that opened a turn before, and a start that names no session, show what they showed before; only a first
//!   start pays the two requests more (the key's proofs, and the reads).
//!   A HANDOVER UNDER A NEWER PLAN (row start-omits-carried-handover-under-plan): once the person has written a plan of
//!   its own after that handover, a first start gives of the handover ONE line: its id, its title and the ONE call that
//!   reads it whole. Its text is neither read nor shown. A wake the person set is a note of kind `plan` too (tagged
//!   [`WAKE_TAG`]) and no such plan; a plan written before the handover is none either.
//!   THE OPENING NAMES WHAT WAS CARRIED (row m3-opening-names-what-was-carried): a start with a key folder, of a named
//!   session, in a room the folder does not note as opened by that session ([`SESSIONS_OPENED`]) reads what was carried
//!   in its last request (their proofs come with the first) and opens its turn after it, in one request of its own: its
//!   opening names, in one line after the session's ([`CARRIED_SHOWN`]), each carried part the start showed with its
//!   count (the handover by its title, the memory notes, the kept turns, each by its ids). Once the turn is opened the
//!   folder notes the room, so a later start of the session posts in its last request as before and reads no sign. A
//!   start with no key folder does as before: its opening is posted before the carried block is read.
//!   THE SHORT NUMBERS OF THE VAULT (row start-names-vault-ids-once): with [`REPLY_VIEW_VAR`] `model`, every call asks
//!   the door for its short numbers beside the full ids, and the lines are printed with them: a person, a room or a
//!   note is `Name (number)` where the opening first names it and the number alone after that; a number stands alone
//!   in the JSON of a call. What the start keeps, posts and asks for holds full ids in every view ([`model_start`]).
//!   The lines are printed. With a
//!   room, the start also opens the turn there, when it has words or names its session (a harness's `SessionStart`
//!   with no prompt opens its turn too): one message of an incomplete turn of the person (`talk.turn.post`)
//!   that names what was recalled, the harness's session (a line `session: <id>`, when the harness gives one) and
//!   what was asked, so the vault holds that the turn began with its recall and which session it belongs to. A turn
//!   of the person whose end was not kept (its transcript could not be read), since the person's last Complete turn
//!   in that page, comes first: one line that names it, says it is not Complete and why.
//!   A start is three requests at the door, however much the vault holds: the key's proofs for its calls, the
//!   recall (the door's `calls`: the search, the plans, one page of the room as headers, the asks), and the plan's
//!   text read with the post that opens the turn (`calls` again). Only when the page holds a turn the start may show
//!   (one the words may find, or the person's own whose end was not kept) are two more: the proofs for those turns
//!   and their reads whole; a turn it cannot show is never read past its header.
//! - `[--as <folder>] hook end [--place <json>] [--room <id>] [--session <id>]`: the turn from the standard input (plain text, or
//!   Claude Code's `Stop` JSON, whose `transcript_path` gives what was asked and what was said) is kept as a turn of
//!   the person in the room (`talk.turn.post`): it goes on with the open turn its OWN session's last start opened
//!   and completes it, with one line `wrote: <kind> <note>, ...` for each note the person wrote, or revised in place,
//!   since that start, and never a note another session of the key wrote: `call` with a session (`ONEIRON_SESSION`)
//!   and a key folder notes, in that folder ([`SESSIONS`]), each note its `notes.create` made and each document its
//!   `memory.edit_document` revised (a read is no write), and the MCP server (`mcp`) notes each tool call so in its
//!   key folder; a note so noted under another session alone is that session's, not this turn's. An end whose own
//!   session noted a write in the folder books its noted writes alone: a session that wrote through a copy of the key
//!   folder noted its notes in that copy, not here.
//!   Several sessions of one key may overlap; each end closes only its own session's turn. With no open turn of its
//!   own session the end closes none and the turn is a turn of its own, after the room's head; when another
//!   session's turn stands open it says so by its session's name (one line on the standard error). That turn of its
//!   own names, in its `wrote:` line, the writes its session noted that no turn of the room names yet (row
//!   hole-end-without-start-books-its-writes: a start that never reached the vault opened no turn to book them in);
//!   an end that names no session, those noted under its asks' starts and the door's own starts no longer open. A turn left open
//!   by a session that never ended stays open. The end reads the room newest first, a page at a time, until a page
//!   holds that open turn: one read when the open turn is on the newest page, however long the room is. What
//!   was asked stands in a turn once: an end that goes on with a turn whose start wrote the same asks carries only
//!   what was done and said. A transcript that could not be read (the transcript Claude Code names, with no
//!   `last_assistant_message`; or an adapter's `unread`, the reason it could not read its harness's) is no empty
//!   answer: the turn is kept NOT Complete, with a line `the end of this turn is not kept: <why>` in place of what was
//!   said, the end says so on the standard error (`hook.transcript_unread`), no later end goes on with that turn, and
//!   the person's next start names it.
//!
//! A REFUSED REPLY (row m3-end-reports-a-refused-reply): only a continuation that lost its open
//! turn (refused as raced, or `talk.link_refused`) is told once more as a turn of its own; a
//! refusal of the work itself is never retried as a smaller recording. When the reply is refused
//! for good, or the scan refuses the turn's private material before any post, the end prints
//! [`NOT_KEPT_WHOLE`] alone and the session's matching open turn gets ONE fixed line, `the end of
//! this turn is not kept: hook.turn_not_kept_whole`, so the next start names it; another session's
//! turn gets none. An answer that never came is no refusal: the post is not told again.
//!
//! THE SESSION of a start or an end: `--session <id>`, else the session id of the hook's JSON (Claude Code's
//! `session_id`, Antigravity's `conversationId`), else `ONEIRON_SESSION`. A harness that gives none (a company's loop
//! with `--query` and `asked: ...`) is told apart by what was asked: its end goes on with the newest open turn,
//! opened with no session, whose start wrote the same asks.
//! A START THAT NAMES NO SESSION IS THE SEAT'S ONE START (row m3-hook-start-no-session-is-one-start): the kit's hook
//! line names none, yet its start marks its turn open in the key folder all the same, under a session of the mark's
//! own ([`HOOK_SESSION`], a digest of what was asked, the start's process and moment); the turn it opens names no
//! session, as before. So the kit's MCP server finds the hook's start by that mark (the same harness, as for a named
//! session) and gives no second start at the door, and notes the seat's writes under that session, which no end takes
//! for another's: the session-less end books them, and takes away the marks of the session-less starts of its asks
//! (of its own harness first).
//!
//! The place and the room may also come from `ONEIRON_PLACE` and `ONEIRON_ROOM`, the key folder from `ONEIRON_AS`.
//! A hook never blocks its harness: what cannot reach the door, or is refused, is one line on the standard error and
//! exit 0; only a command line that does not read exits 1 (never 2, which a harness reads as "block").
//! A SLOW DOOR (row hook-end-gives-up-in-time-and-says-so): an end waits on the door no longer than a start's deadline
//! (`board.start.deadline_ms`). One that runs out of it keeps no turn, says so ([`NOT_KEPT_IN_TIME`]) and marks the key
//! folder ([`END_NOT_KEPT`]); the seat's next start says, once, that the last turn's end was not kept.
//!
//! A PART REFUSED (row hole-hook-part-refused; ja-ocr's hole of 7 Dec 15:45: talk.read.room was refused
//! `gate.not_available_here` and its whole start and end failed): when one read of a hook is refused (the room's
//! turns, the notes of a kind, the notes the words find, the open asks, the plan's text), or its pack is not available
//! here, the hook does everything else it does, prints every part it could read, exits 0, and says FIRST, in ONE plain
//! line on the standard output that begins [`PARTIAL`], which part it could not read and the refusal's code, so that
//! the resident knows the picture is partial. A vault that cannot be reached, a key that is refused or a refusal of
//! every read of a start fails as before. No read is told again: an end that could not read the room keeps the turn
//! as one of its own with one post, or says it is not kept.

mod end_notice;
mod exchange;
mod frame;
mod late_end;
mod linked_answers;
mod model_start;
pub mod outcome;
mod resumed;
mod standing;
pub mod stream;
pub use late_end::{END_NOT_KEPT, NOT_KEPT_IN_TIME};
pub use resumed::INTERRUPTED_TURNS;

use crate::code_mode_guide;
use crate::door::{self, OwnKey};
use core_memory::index::channel_terms;
use end_notice::EndPost;
use frame::Unit;
use host_door_client::Deadline;
use model_start as view;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

/// The variables a harness may set in place of the flags.
pub const PLACE_VAR: &str = "ONEIRON_PLACE";
pub const ROOM_VAR: &str = "ONEIRON_ROOM";
pub const AS_VAR: &str = "ONEIRON_AS";
pub const SESSION_VAR: &str = "ONEIRON_SESSION";
/// The variable a harness may set in place of `--table`: the place where the lane's rows stand.
pub const TABLE_VAR: &str = "ONEIRON_TABLE";
/// The variable a starter may set to choose what a start shows of the earlier work on each task given to the person
/// (row tasks-repeat-shows-result-and-check): `result` (as when unset), `none` or `history`. A word this host does not
/// know shows what `result` shows: it never widens the start.
pub const HANDOFF_VAR: &str = "ONEIRON_TASK_HANDOFF";
/// The variable that says how a seat is shown what the vault holds: `model` for the vault's short numbers, each with
/// its name where a start first shows it (row start-names-vault-ids-once). With any other word, or none, a start is
/// shown with full ids, as before.
pub const REPLY_VIEW_VAR: &str = "ONEIRON_REPLY_VIEW";
/// The variable by which an MCP server tells the start it runs itself whether it lists every verb (`--full`): `true`,
/// and it has no tool `help` to read the Code Mode guide by.
pub const MCP_FULL_VAR: &str = "ONEIRON_MCP_FULL";

/// What a start shows of the earlier work on a task given to the person ([`HANDOFF_VAR`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Handoff {
    /// The result kept from an earlier try of a task repeated after a redo or a reopen, in full and set aside, with
    /// its recorded check and the reason of whoever set it aside; with none kept, the state the newest earlier try left.
    #[default]
    Result,
    /// Nothing of the earlier work: the task's line alone.
    Nothing,
    /// What `Result` shows, then every ended try's words and every note left as a result was set aside, of the same
    /// `tasks.tries` answer.
    History,
}

impl Handoff {
    /// The choice a starter's word names; `None` for no word, or a word this host does not know.
    pub fn named(word: Option<&str>) -> Option<Handoff> {
        match word? {
            "result" => Some(Handoff::Result),
            "none" => Some(Handoff::Nothing),
            "history" => Some(Handoff::History),
            _ => None,
        }
    }

    /// The choice's word, as a starter sets it.
    pub fn word(self) -> &'static str {
        match self {
            Handoff::Result => "result",
            Handoff::Nothing => "none",
            Handoff::History => "history",
        }
    }
}

/// How many of the tasks given to the person a start shows.
const GIVEN: u32 = 16;

/// The first words of the message a start opens the turn with. An end goes on with the person's newest turn that
/// begins so, is not complete and is of the end's own session; a start recalls neither that message nor a turn that
/// is still open.
pub const OPENED: &str = "turn started with the vault's recall";
/// The line of the message a start opens the turn with that names the harness's session the turn is bound to.
pub const SESSION: &str = "session: ";
/// The fields of a hook's JSON that carry the harness's session: Claude Code's, Antigravity's, any other's.
const SESSION_FIELDS: [&str; 3] = ["session_id", "conversationId", "session"];
/// The line of an end that names the notes the person wrote since the turn's start.
pub const WROTE: &str = "wrote: ";
/// The folder, in a key folder, where `call` notes which notes each harness session of the key wrote: one file a
/// session (its name in hex), one note a line.
pub const SESSIONS: &str = "sessions";
/// The folder, in a key folder, where a start that names its harness's session marks that session's turn open, one
/// file a session (its name in hex), and its end takes the mark away (row t06-kit-names-session): an MCP server started
/// from the kit's config names no session and notes its write under the open turn its harness started.
pub const OPEN_TURNS: &str = "sessions-open";
/// The folder, in a key folder, where a start that opened its session's turn in a room notes that room, one file a
/// session (its name in hex), one room a line (row m3-opening-names-what-was-carried): a later start of the session
/// in that room knows so before it posts, so a first start's opening can name what was carried and shown.
pub const SESSIONS_OPENED: &str = "sessions-opened";
/// The verb whose answer names the note it wrote (`output.note`).
const NOTE_WRITE: &str = "notes.create";
/// The verb a start reads the tasks given to the person with, at the table.
const GIVEN_VERB: &str = "tasks.list";
/// The verb a start reads, for each task given to the person, the state its earlier tries left (row
/// m3-handover-to-next-seat).
const TRIES_VERB: &str = "tasks.tries";
/// The verb a start reads the person's questions at the table with, and their answers (row m3-question-rows-inside).
const QUESTIONS_VERB: &str = "tasks.questions";
/// The folder, in a key folder, where a start marks each answer to the person's questions it has shown, one file an
/// ask (its id): an answer is shown once.
pub const ANSWERS_SHOWN: &str = "answers-shown";
/// The folder, in a key folder, where a start that read a room's older pages back for the answers to the person's asks
/// and requests keeps what that read back found, one file a room (its id) (row m3-first-start-reads-no-whole-room-back;
/// q153 (1)): the person, the room's newest turn when it read, the answers it found at or before that turn (newest
/// first) and whether it reached the person's newest ended turn. A later start of the person reads back only to that
/// turn, so a first start with no ended turn of the person on the room's newest page reads the pages written since,
/// not the whole room again. The seat's own index, beside its other marks: never a row of the vault.
pub const ROOMS_READ_BACK: &str = "rooms-read-back";
/// The folder of a key folder that keeps, for each room, the commit of the host's store up to which a start read the
/// turns carried into it from another machine (row m3-late-carried-answer-is-recalled: an answer carried in late, at
/// a moment older than the room's read back, is found by its arrival).
pub const ROOMS_ARRIVED: &str = "rooms-arrived";

/// The proofs a start hands the door's `arrived` for one room: it reads that many turns carried in as the person.
const ARRIVED_PROOFS: usize = 32;
/// The verb that revises a document in place; its input names the document at its top level (`entity`).
const DOCUMENT_EDIT: &str = "memory.edit_document";
/// The tag of the lane's direction note (row m3-look-cycle-inside): ONE note at the table's place, at most ten lines,
/// which the steering seat rewrites in place (`memory.edit_document`); every start with a table shows its newest whole.
pub const DIRECTION_TAG: &str = "direction";
/// The label the direction note's text is read under, in a start's last request.
const DIRECTION_READ: &str = "direction.read";
/// How many characters of the direction note a start reads in one slice: the note is short; it is shown whole.
const DIRECTION_SHOWN: usize = 8000;

/// The tag of a company's standing order. The move-in carries the charter in as that note.
pub const CHARTER_TAG: &str = "charter";
/// The label the charter's text is read under, in a start's last request.
const CHARTER_READ: &str = "charter.read";
/// How many characters of a charter a start shows (row m3-long-charter-shown-whole, q94 (1)): the charter is read by
/// slices of [`DIRECTION_SHOWN`] until its end and shown whole, in order and once; one over this is shown to it, with
/// one last line that says so and names the read that gives the rest. A start never fails for a charter's length.
const CHARTER_SHOWN: u64 = 64_000;

/// A START A HARNESS CUTS (row m3-start-cut-by-a-harness-still-whole; HOOK-START-LENGTH.md of the lane): every harness
/// measured shows a start whole to this many characters (Claude Code shows a longer one than 10,000 as a preview of its
/// first 2,000). A start this long or shorter prints as before, byte for byte; a longer one gets a head after its partial
/// line (else first) that names its whole length and its parts in order, each with its length and the ONE call that
/// reads it again, and an end mark as its last line that repeats the length: a lead that does not see the end mark
/// knows its start was cut and reads by the head what it lacks.
/// 10,000, not less: a start of the length a lead had before this head (a recall of a few thousand characters) prints
/// as before, first line the recall's head (tools/m3/company_way_back.sh reads it so).
const START_WHOLE: usize = 10_000;
/// The head's first words, and the end mark's.
pub const START_HEAD: &str = "the start in parts: ";
pub const START_PART: &str = "start part ";
pub const START_END: &str = "the end of the start: ";
/// How a part's line names the ONE call that reads it again. The call is printed as it is run (row
/// m3-cut-start-every-part-has-a-read): `<verb> <args>` at the seat's own place, `<verb> --place <place> <args>` at
/// another (the table's), the place as JSON, as `call` takes it.
pub const READ_AGAIN: &str = "; read it again: ";
/// EVERY PART HAS ITS READ AND THE MAP STAYS IN WHAT A HARNESS SHOWS (row m3-cut-start-every-part-has-a-read): Claude
/// Code shows a long start as its first 2,000 characters. The head stands whole inside them, after the partial line:
/// when the head with each part's call does not fit, each part's line is shortened to its number, length and name
/// (no part goes unnamed) and the head's first line names the ONE call that prints the whole map, each part with
/// its call: the kit's own tool [`MAP_TOOL`], which reads the map the start left in the key folder ([`START_MAP`]).
pub const START_SHOWN: usize = 2_000;
/// Where a long start's head ends at the latest when it can (row m3-start-cut-by-a-harness-still-whole): its first
/// 1,000 characters name its length and its parts; a part's call printed on every line (row
/// m3-cut-start-every-part-has-a-read) does not move it past them: the lines are shortened and the map named instead.
pub const START_HEAD_WITHIN: usize = 1_000;
/// The file, in a key folder, where a start whose head was shortened leaves its whole map, one part a line.
pub const START_MAP: &str = "start-map";
/// The kit's own tool (no verb of the vault; `oneiron mcp`) that prints the whole map of the key's newest long start.
pub const MAP_TOOL: &str = "start_map";
/// THE MAP IS READ AT THE VAULT'S DOOR (row m3-short-start-map-read-at-the-door; q134 (4)): a start whose head is
/// shortened keeps its whole map in the vault as ONE note of the person at its place, tagged so, made once and
/// rewritten in place at each shortened start; the shortened head names the ONE call that reads it at the door
/// (`memory.read_document_at` of that note), which answers for a seat with a key folder and for one without. The key
/// folder's copy ([`START_MAP`], the kit's [`MAP_TOOL`]) stays as the quick way, and is what the head names when the
/// vault does not take the note.
pub const START_MAP_TAG: &str = "start-map";
/// The map note's kind: a shipped kind that the Dreamer does not extract from until it is sealed.
const START_MAP_KIND: &str = "research";
/// The map note's level: read only when asked for by name, so no search, no list that does not name its kind and no
/// recall of a later start shows it.
const START_MAP_LEVEL: &str = "explicit_only";
/// The map note's title.
pub const START_MAP_TITLE: &str = "the whole map of your newest long start";

/// How a start names the read of the Code Mode guide: not at all under a server with no `help` ([`MCP_FULL_VAR`]), whose
/// instructions hold the guide.
fn guide_call() -> String {
    if std::env::var(MCP_FULL_VAR).as_deref() == Ok("true") {
        String::new()
    } else {
        format!("{READ_AGAIN}{}", code_mode_guide::READ)
    }
}

/// A part of a start that one call at the door reads again: the first line of its block as the start prints it, how many
/// lines the block has, what it is and its call, as it is run.
#[derive(Clone)]
struct Part {
    first: String,
    lines: usize,
    name: String,
    call: String,
}

impl Part {
    /// A part read again by `verb` with `args`, at `at` (none: the seat's own place), printed as the call is run.
    fn of(
        first: &str,
        lines: usize,
        name: String,
        verb: &str,
        args: &str,
        at: Option<&str>,
    ) -> Part {
        let place = at
            .map(|p| {
                format!(
                    "--place {} ",
                    serde_json::from_str::<Value>(p)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|_| p.to_owned())
                )
            })
            .unwrap_or_default();
        Part {
            first: first.to_owned(),
            lines,
            name,
            call: format!("{READ_AGAIN}{verb} {place}{args}"),
        }
    }

    fn document(first: &str, lines: usize, name: String, note: &Value, at: Option<&str>) -> Part {
        Part::of(
            first,
            lines,
            name,
            "memory.read_document_at",
            &json!({ "document": { "entity": note, "fork": null }, "at": null }).to_string(),
            at,
        )
    }
}

fn chars_of(lines: &[String]) -> usize {
    lines.iter().map(|l| l.chars().count() + 1).sum()
}

/// The lines a start prints (`out`): as they are, to [`START_WHOLE`] characters; else with the head after the partial
/// line (when `partial`) or first, and the end mark last. The parts tile the start in order, the head and the end mark
/// among them, so a lead that sees the first k characters adds the lengths up to know which parts it lacks. A block of
/// `parts` is found by its first line; a line of no part is one the start writes itself (the recall's first line).
#[cfg(test)]
fn with_head(out: Vec<String>, parts: &[Part], partial: bool) -> Vec<String> {
    with_map(out, parts, partial, &format!("{MAP_TOOL} {{}}")).0
}

/// The name of a part cut to `most` characters (row m3-cut-start-every-part-has-a-read): a shortened head still names
/// every part.
fn cut_name(what: &str, most: usize) -> String {
    if what.chars().count() <= most {
        return what.to_owned();
    }
    format!(
        "{}...",
        what.chars()
            .take(most.saturating_sub(3))
            .collect::<String>()
            .trim_end()
    )
}

/// [`with_head`], and the whole map when the head shown is shortened to stand inside [`START_SHOWN`] characters (row
/// m3-cut-start-every-part-has-a-read): the head's lines with each part's call, the lengths those the start shows.
/// Empty when the head shows every call. The head comes after a partial line no longer than half of what a harness
/// shows; before a longer one, so the map stays inside it whatever that line's length.
/// A shortened head's first line names `map_call`, printed as it is run, after [`READ_AGAIN`] (row
/// m3-short-start-map-read-at-the-door: the read of the map note at the vault's door, else the kit's [`MAP_TOOL`]).
fn with_map(
    out: Vec<String>,
    parts: &[Part],
    partial: bool,
    map_call: &str,
) -> (Vec<String>, Vec<String>) {
    let (shown, map, _) = with_map_layout(out, parts, partial, map_call, false);
    (shown, map)
}

/// A long start as one head shows it: each part's words in the head, each part's length, and the lines before and
/// after the head. The head is printed before the lines after it, so what it names is bare in them.
struct Laid {
    words: Vec<String>,
    map_call: String,
    lengths: Vec<usize>,
    before: Vec<String>,
    after: Vec<String>,
    names: view::Opening,
}

// A long sessionless Board charter needs a separate recovery map even when
// its only other part is the plan and both calls would fit in the head.
fn with_map_layout(
    out: Vec<String>,
    parts: &[Part],
    partial: bool,
    map_call: &str,
    separate: bool,
) -> (Vec<String>, Vec<String>, view::Opening) {
    // Lines are found as they were made; every length is of the lines as they are shown.
    let mut names = view::Opening::default();
    let whole = names.lines(&out);
    if chars_of(&whole) <= START_WHOLE {
        return (whole, Vec::new(), names);
    }
    // The body's segments in order: (how many lines, what it is, its call).
    let mut segments: Vec<(usize, String, String)> = Vec::new();
    let mut used = vec![false; parts.len()];
    let mut other = 0;
    let mut i = 0;
    let head_first = partial && out[0].chars().count() + 1 > START_SHOWN / 2;
    let at = usize::from(partial && !head_first);
    if partial {
        let what = "what the vault could not read (the next start says it again)";
        segments.push((1, what.into(), String::new()));
        i = 1;
    }
    let head_at = if head_first { 0 } else { segments.len() };
    let own = "lines the start writes itself (no text of the vault's)";
    while i < out.len() {
        let found = parts
            .iter()
            .enumerate()
            .find(|(k, p)| !used[*k] && p.first == out[i] && i + p.lines <= out.len());
        match found {
            Some((k, p)) => {
                used[k] = true;
                if other > 0 {
                    segments.push((std::mem::take(&mut other), own.into(), String::new()));
                }
                segments.push((p.lines, p.name.clone(), p.call.clone()));
                i += p.lines;
            }
            None => {
                other += 1;
                i += 1;
            }
        }
    }
    if other > 0 {
        segments.push((other, own.into(), String::new()));
    }
    // The start with each part's name cut to `cap` characters, or whole and with its call.
    let lay = |cap: Option<usize>| -> Laid {
        let mut names = view::Opening::default();
        let before = names.lines(&out[..at]);
        let words = segments
            .iter()
            .map(|(_, what, call)| match cap {
                None => names.part(what, call),
                Some(most) => names.cut(what, most),
            })
            .collect();
        let after = names.lines(&out[at..]);
        let mut shown = before.iter().chain(&after);
        let lengths = segments
            .iter()
            .map(|(n, ..)| shown.by_ref().take(*n).map(|l| l.chars().count() + 1).sum())
            .collect();
        let map_call = names.call(map_call);
        Laid {
            words,
            map_call,
            lengths,
            before,
            after,
            names,
        }
    };
    // The head's lines and the end mark for the head's and the mark's own lengths; `cap`: each part's name cut to so
    // many characters and no call (the head's first line names the one that prints the whole map), none: whole.
    let render = |laid: &Laid,
                  head_len: usize,
                  end_len: usize,
                  cap: Option<usize>|
     -> (Vec<String>, String) {
        let total: usize = laid.lengths.iter().sum::<usize>() + head_len + end_len;
        let n = segments.len() + 2;
        let mut lines = vec![match cap {
            None => format!(
                "{START_HEAD}{total} characters in all, {n} parts in order; a harness that shows less cut it, and its last line, the end mark, repeats the {total}: read a part it cut by its call"
            ),
            Some(_) => format!(
                "{START_HEAD}{total} characters in all, {n} parts in order; its last line, the end mark, repeats the {total}; the whole map, each part with its call, is one read at the vault's door{READ_AGAIN}{}",
                laid.map_call
            ),
        }];
        let own = |what: &str| cap.map_or_else(|| what.to_owned(), |most| cut_name(what, most));
        let mut k = 0;
        let mut name = |len: usize, what: &str| {
            k += 1;
            format!("{START_PART}{k}, {len} characters: {what}")
        };
        for (s, what) in laid.words.iter().enumerate() {
            if s == head_at {
                lines.push(name(head_len, &own("this head")));
            }
            lines.push(name(laid.lengths[s], what));
        }
        if head_at == segments.len() {
            lines.push(name(head_len, &own("this head")));
        }
        lines.push(name(end_len, &own("the end mark")));
        (lines, format!("{START_END}{total} characters in all"))
    };
    // The head and the end mark name the whole's length, theirs among it: rendered again until the numbers hold.
    let settle = |cap: Option<usize>| {
        let laid = lay(cap);
        let (mut head_len, mut end_len) = (0, 0);
        let (mut head, mut end) = (Vec::new(), String::new());
        for _ in 0..8 {
            (head, end) = render(&laid, head_len, end_len, cap);
            let (h, e) = (chars_of(&head), end.chars().count() + 1);
            let settled = h == head_len && e == end_len;
            (head_len, end_len) = (h, e);
            if settled {
                break;
            }
        }
        (head_len, end_len, head, end, laid)
    };
    let mut map = Vec::new();
    let (mut head_len, _, mut head, mut end, mut laid) = settle(None);
    let before = chars_of(&laid.before);
    // A long start names its length and parts within its first [`START_HEAD_WITHIN`] characters: shortened to stand
    // there when a cap of the names makes it so; else the head with every call when it stands inside [`START_SHOWN`];
    // else the longest names that stand inside it.
    if separate || before + head_len > START_HEAD_WITHIN {
        const CAPS: [usize; 5] = [80, 48, 24, 12, 0];
        let mut fitted = CAPS
            .iter()
            .map(|&cap| settle(Some(cap)))
            .find(|s| before + s.0 <= START_HEAD_WITHIN);
        if fitted.is_none() && before + head_len > START_SHOWN {
            for cap in CAPS {
                let s = settle(Some(cap));
                let fits = before + s.0 <= START_SHOWN;
                fitted = Some(s);
                if fits {
                    break;
                }
            }
        }
        if let Some(s) = fitted {
            let end_len;
            (head_len, end_len, head, end, laid) = s;
            // The map is read after the start: what the start has named is bare in it.
            let names = &mut laid.names;
            let calls = segments
                .iter()
                .map(|(_, what, call)| names.part(what, call));
            laid.words = calls.collect();
            map = render(&laid, head_len, end_len, None).0;
        }
    }
    let mut shown = laid.before;
    shown.reserve(laid.after.len() + head.len() + 1);
    shown.extend(head);
    shown.extend(laid.after);
    shown.push(end);
    (shown, map, laid.names)
}

/// THE FIRST START OF A SESSION (row m3-first-start-shows-what-was-carried): the first words of the title a move-in
/// gives each note it carries in for a seat ("carried <its path in the folder>": tools/m3/move_resident_in.sh).
pub const CARRIED: &str = "carried ";
/// The tag of a wake a person set. Kept as a note of kind [`PLAN_KIND`], it says when to wake the person and why, and is
/// no plan of its work.
const WAKE_TAG: &str = "wake";
/// The kind of a seat's carried memory notes (the move-in registers it at the seat's place).
pub const MEMORY_KIND: &str = "memory";
/// How many of the place's newest memory notes a first start lists, the seat's carried ones among them by title.
const MEMORY_LISTED: usize = 64;
/// How many of the person's last kept turns a first start shows, whatever the words.
const FIRST_TURNS: usize = 5;
/// The label the read of the person's newest opened turn is told under, in a start's last request: its opening's
/// `session:` line tells whether this start is its session's first.
const FIRST_SIGN: &str = "first.sign";
/// THE OPENING NAMES WHAT WAS CARRIED (row m3-opening-names-what-was-carried): the label the reads of what was carried
/// are told under in a start's last request, and the first words of the line of a session's first opening that names
/// each carried part the start showed, with its count.
const CARRIED_READ: &str = "carried.read";
pub const CARRIED_SHOWN: &str = "carried and shown at this first start of the session: ";

/// THE CARRIED ASKS FROM OUTSIDE THE VAULT (row m3-opening-names-carried-outside-asks; q119): the label of the read, in
/// a first start's last request, of the room's oldest turns, each message cut to [`OUTSIDE_CUT`] bytes: the move of a
/// resident carries an ask to it from one not in the vault, its own letters and its asks to one not in the vault as
/// turns of its room addressed to no one, each turn's first line naming the file, the party and the date
/// (tools/m3/move_resident_in.sh). A first start names their counts, the ONE call that reads them all and the asks to
/// the seat, newest first, in at most [`OUTSIDE_SHOWN`] characters before the recall; nothing is judged open or
/// answered. A room with none: no line.
const OUTSIDE_READ: &str = "outside.read";
/// The first words of the block's first line, and of the part the opening names.
pub const OUTSIDE_HEAD: &str = "- carried from outside the vault at your move (turns of this room addressed to no one; none judged open or answered): ";
const OUTSIDE_NAMED: &str = "carried from outside the vault: ";
/// How many bytes of each message a first start reads of the room's oldest turns: a carried turn's first line whole.
const OUTSIDE_CUT: usize = 400;
/// How many of the room's oldest turns that read gives: one page, the most a room's page holds (the move carries them
/// right after the room is made, so they stand among its first).
const READ_ROOM_ROWS: usize = 256;
/// How many characters the block takes at most (each line and its end counted): what a harness that cuts a start at
/// its first 2,000 still shows, after its head.
const OUTSIDE_SHOWN: usize = 600;
/// The three kinds, by the words the move writes after the file's name: (the phrase, which kind).
const OUTSIDE_KINDS: [(&str, usize); 4] = [
    (", an ask to you from ", 0),
    (", the open asks between you and ", 0),
    (", your letter to ", 1),
    (", your ask to ", 2),
];

/// A turn the move carried from outside the vault: its place in the page, its id, its kind (0: an ask to the seat,
/// 1: a letter of the seat's, 2: an ask of the seat's), its file, its party and its date.
struct Outside {
    at: usize,
    turn: Value,
    kind: usize,
    file: String,
    who: String,
    date: String,
}

/// The turns of a page (oldest first, as [`headed`] gives them) that the move carried from outside the vault.
fn outside_turns(page: &Value) -> Vec<Outside> {
    let mut found = Vec::new();
    for (at, t) in page["turns"].as_array().into_iter().flatten().enumerate() {
        let first = t["messages"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .lines()
            .next()
            .unwrap_or_default();
        if !first.contains(", carried in at the move") {
            continue;
        }
        let Some((phrase, kind)) = OUTSIDE_KINDS.iter().find(|(p, _)| first.contains(p)) else {
            continue;
        };
        let Some((file, rest)) = first.split_once(phrase) else {
            continue;
        };
        let upper = file.to_uppercase();
        let outgoing = *kind == 1 && (upper.starts_with("TO-") || upper.starts_with("ANSWER-"));
        if file.contains(", ") || (!upper.ends_with(".MD") && !outgoing) {
            continue;
        }
        let Some((who, rest)) = rest.split_once(", dated ") else {
            continue;
        };
        let date = rest
            .split_once(", carried in at the move")
            .map_or(rest, |(d, _)| d);
        found.push(Outside {
            at,
            turn: t["turn"].clone(),
            kind: *kind,
            file: file.to_string(),
            who: who.to_string(),
            date: date.to_string(),
        });
    }
    found
}

/// The block a first start shows of the turns carried from outside the vault (none: no line), the part the opening
/// names, and the ONE call that reads them all: the room's turns from the first of them through the last, oldest first.
fn outside_block(room: &str, page: &Value) -> Option<(Vec<String>, String, String)> {
    let found = outside_turns(page);
    let (first, last) = (found.first()?.at, found.last()?.at);
    let turns = page["turns"].as_array()?;
    let after = if first == 0 {
        Value::Null
    } else {
        turns[first - 1]["turn"].clone()
    };
    let rows = last - first + 1;
    let call = format!(
        "talk.read.room {{\"room\":{},\"after\":{after},\"rows\":{rows},\"order\":\"OldestFirst\"}}",
        json!(room)
    );
    // A file carried in pieces is one ask, one letter: counted by its file.
    let mut files: Vec<(&str, usize)> = Vec::new();
    for o in &found {
        if !files.iter().any(|(f, k)| *f == o.file && *k == o.kind) {
            files.push((&o.file, o.kind));
        }
    }
    let n = |k: usize| files.iter().filter(|(_, kind)| *kind == k).count();
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let counts = format!(
        "{}, {}, {}",
        plural(n(0), "ask to you", "asks to you"),
        plural(n(1), "letter of yours", "letters of yours"),
        plural(n(2), "ask of yours", "asks of yours")
    );
    let between = rows - found.len();
    let others = if between == 0 {
        String::new()
    } else {
        format!(" (it gives {between} other turns between them too)")
    };
    let mut lines = vec![view::line(format!(
        "{OUTSIDE_HEAD}{counts}; all {} turns by ONE call{others}: {}",
        found.len(),
        view::call(&*call)
    ))];
    // The asks to the seat, newest first by their date (of one date, the later carried first), each by file, party
    // and date, while the block holds; the last line then says how many more the call reads.
    let mut asks: Vec<&Outside> = Vec::new();
    for o in found.iter().rev() {
        if o.kind == 0 && !asks.iter().any(|a| a.file == o.file) {
            asks.push(o);
        }
    }
    asks.sort_by(|a, b| {
        b.date
            .get(..10)
            .unwrap_or(&b.date)
            .cmp(a.date.get(..10).unwrap_or(&a.date))
            .then(b.at.cmp(&a.at))
    });
    let ask_line = |o: &Outside| {
        format!(
            "  - ask to you: {}, from {}, dated {}",
            one_line(&o.file, 120),
            one_line(&o.who, 60),
            one_line(&o.date, 40)
        )
    };
    let more_line = |more: usize| {
        format!(
            "  - and {more} more {} to you, which that call reads",
            if more == 1 { "ask" } else { "asks" }
        )
    };
    for (i, o) in asks.iter().enumerate() {
        let line = ask_line(o);
        let left = asks.len() - i - 1;
        let room_for_more = if left > 0 {
            more_line(left).chars().count() + 1
        } else {
            0
        };
        let used = view::Opening::default().chars(&lines);
        if used + line.chars().count() + 1 + room_for_more > OUTSIDE_SHOWN {
            lines.push(more_line(asks.len() - i));
            break;
        }
        lines.push(line);
    }
    Some((lines, format!("{OUTSIDE_NAMED}{counts}"), call))
}

/// The person's last Complete turns of the page (`turns`, newest first) a first start reads whole and shows: those the
/// recall does not show already, in a room. The start passes them only when a handover was carried for the person (a
/// seat moved in) or when it names no query (row door-start-no-query-shows-old-turns); a fresh session of a seat with
/// nothing carried whose start names words recalls by them alone (row replay-start-no-match-shows-no-old-turns;
/// TEAM3-09: a start whose words match nothing shows no earlier turn and reads none whole).
fn carried_turns(room: Option<&str>, turns: &[Value], recalled: &[String]) -> Vec<Value> {
    turns
        .iter()
        .filter(|t| room.is_some() && !recalled.contains(&format!("turn {}", text_of(&t["turn"]))))
        .cloned()
        .collect()
}

/// The newest handover carried for a person (its own newest plan titled [`CARRIED`]), as a first start gives it (row
/// start-omits-carried-handover-under-plan). Only [`Handover::Whole`] has a text to read and to show, so a start can do
/// neither with a handover that a newer plan of the person's own stands over.
enum Handover {
    /// The person has written no plan of its own since: the text, whole.
    Whole(Value),
    /// It has: ONE line, the note's id and title and the call that reads it.
    Named(Value),
}

impl Handover {
    /// The handover among the person's own plans, newest first. A wake it set since (tagged [`WAKE_TAG`]) is no plan of
    /// its own: a person that has only set one is still shown the handover whole.
    fn of(plans: &[Value]) -> Option<Handover> {
        let at = plans
            .iter()
            .position(|p| p["title"].as_str().is_some_and(|t| t.starts_with(CARRIED)))?;
        let wake = |p: &Value| {
            p["tags"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|t| t == WAKE_TAG))
        };
        let note = plans[at].clone();
        Some(if plans[..at].iter().all(wake) {
            Handover::Whole(note)
        } else {
            Handover::Named(note)
        })
    }

    fn note(&self) -> &Value {
        match self {
            Handover::Whole(note) | Handover::Named(note) => note,
        }
    }

    /// The note whose text a first start reads and shows; none when it gives the one line.
    fn text(&self) -> Option<&Value> {
        match self {
            Handover::Whole(note) => Some(note),
            Handover::Named(_) => None,
        }
    }

    /// The ONE line of a handover whose text is not shown, as a part of the start, and how the opening names it: never
    /// as lines that were shown. The line ends with the part's own call, the read [`Part::document`] names, as it is run.
    fn line(note: &Value) -> (Part, String) {
        let id = text_of(&note["note"]);
        let title = one_line(&text_of(&note["title"]), 200);
        let verb = "memory.read_document_at";
        let args = format!(
            "{{\"document\":{{\"entity\":{},\"fork\":null}},\"at\":null}}",
            note["note"]
        );
        let line = view::line(format!(
            "- note {}: \"{title}\" (the handover carried for you; you have a newer plan of your own, so its text is not shown); read it whole: {}",
            view::titled(&*id, &title),
            view::call(format!("{verb} {args}"))
        ));
        let name = view::line(format!(
            "the one line of the handover carried for you, note {}",
            view::thing(&*id)
        ));
        let part = Part::of(&line, 1, name, verb, &args, None);
        let named = format!(
            "the handover \"{title}\" (note {id}, one line with the call that reads it, its text not shown)"
        );
        (part, named)
    }
}

/// The reads of what was carried, in their order: the place's newest memory notes, the handover's text (when there is
/// one to show) and each of `turns` whole.
fn carried_calls(
    room: Option<&str>,
    handover: Option<&Handover>,
    turns: &[Value],
) -> Vec<(&'static str, String)> {
    let mut calls: Vec<(&str, String)> = vec![(
        "notes.list",
        format!(
            "{{\"kind\":{},\"tag\":null,\"about\":null,\"count\":{MEMORY_LISTED}}}",
            json!(MEMORY_KIND)
        ),
    )];
    if let Some(note) = handover.and_then(Handover::text) {
        calls.push(("memory.read_document_at", format!("{{\"document\":{{\"entity\":{},\"fork\":null}},\"at\":null,\"offset\":0,\"count\":{DIRECTION_SHOWN}}}", note["note"])));
    }
    let room_id = room.unwrap_or_default();
    calls.extend(
        turns
            .iter()
            .map(|t| (READ_TURN, turn_args(room_id, &t["turn"]))),
    );
    calls
}

/// How many of the turn's words are looked up.
const WORDS: usize = 16;
/// The kind of note that holds a person's plan: the notes pack's own kind, as a company registers it.
pub const PLAN_KIND: &str = "plan";
/// The tag of a project's own plan (with the project's name as its other tag): hook start names each, a line a project.
pub const PROJECT_TAG: &str = "project";
/// How many of the place's newest plans a start reads to find the person's own: one bounded read.
const PLANS: usize = 16;
/// How many characters of the plan's text a start shows (its whitespace made single spaces; `...` when more follows).
/// Row t24-start-hook-plan-bytes: the start reads only that much of the text, one character more (a slice of
/// `memory.read_document_at`), and reads on only while the text's whitespace leaves fewer to show.
const PLAN_SHOWN: usize = 1200;
/// The kinds of note whose newest, of the person's own, follow the plan in every recall whatever the words: where the
/// person stands (its last decision, its last result, its last research).
pub const NEWEST_KINDS: [&str; 3] = ["decision", "result", "research"];
/// Two found notes whose scores differ by less than this share of the higher are of near rank: the newer comes first.
const NEAR_RANK: f64 = 0.25;
/// How many of the room's newest turns a start reads: one page, never the whole room. It reads them as headers
/// (row t2-17-start-transfers-what-it-shows): each message's first line and its length, no body; it reads whole only
/// the turns it may show.
const ROOM_TURNS: usize = 64;

/// The turns of the first page an end reads to find the turn its start opened (the room's newest as a rule).
const ROOM_TURNS_FIRST: usize = 8;
/// How many bytes of each message of a turn the start may show a start reads to score the turn by the words (row
/// t3-09-recall-no-match): the turns are scored on a page cut to this many bytes a message, and a turn is read whole
/// only when its cut text holds one of the words (a turn shorter than this is scored whole on the page). A start whose
/// words no turn holds moves no turn's body past these bytes, however long the room's turns are.
const SCORE_BYTES: usize = 4096;

const SMALL_WORDS: &[&str] = &[
    "a", "i", "am", "an", "as", "at", "be", "by", "do", "go", "he", "if", "in", "is", "it", "me",
    "my", "no", "of", "on", "or", "so", "to", "up", "us", "we", "the", "and", "for", "are", "but",
    "not", "you", "all", "any", "can", "had", "her", "was", "one", "our", "out", "has", "his",
    "how", "its", "may", "new", "now", "old", "see", "two", "way", "who", "did", "get", "let",
    "say", "she", "too", "use", "that", "this", "with", "from", "what", "when", "where", "which",
    "will", "would", "there", "their", "them", "then", "than", "they", "have", "been", "were",
    "into", "your", "about", "some", "just", "like", "does", "done", "said", "asked", "should",
    "could", "also", "only", "here", "these", "those", "please",
];

struct Hook {
    started: Instant,
    count_set: bool,
    initial_limit: RefCell<Option<Deadline>>,
    notice: RefCell<Option<String>>,
    /// Whether the path to the door went silent under the last call.
    silent: std::cell::Cell<bool>,
    door: PathBuf,
    key: Option<OwnKey>,
    /// The key folder, where `call` noted the notes each session of the key wrote.
    folder: Option<PathBuf>,
    place: Option<String>,
    room: Option<String>,
    /// The place where the lane's rows stand: a start shows the tasks given to the person there.
    table: Option<String>,
    /// What a start shows of the earlier work on each task given to the person ([`HANDOFF_VAR`]).
    handoff: Handoff,
}

/// `hook <event> ...`, with the key folder `--as` named before it (or `ONEIRON_AS`).
pub fn main(as_folder: Option<&str>, event: &str, rest: &[&str]) -> ExitCode {
    let started = Instant::now();
    let initial_limit = (event == "start")
        .then(|| Deadline::enter(started + Duration::from_millis(stream::DEFAULT_MS)));
    let (mut query, mut place, mut room, mut count) = (
        None,
        std::env::var(PLACE_VAR).ok(),
        std::env::var(ROOM_VAR).ok(),
        3usize,
    );
    let mut session = None;
    let mut compact = false;
    let mut table = std::env::var(TABLE_VAR).ok();
    for pair in rest.chunks(2) {
        match pair {
            ["--query", words] => query = Some(words.to_string()),
            ["--cause", "compact"] if event == "start" => compact = true,
            ["--place", at] => place = Some(at.to_string()),
            ["--room", id] => room = Some(id.to_string()),
            ["--session", id] => session = Some(id.to_string()),
            ["--table", at] => table = Some(at.to_string()),
            ["--count", n] => match n.parse() {
                Ok(n) => count = n,
                Err(_) => return usage(),
            },
            _ => return usage(),
        }
    }
    let folder = as_folder.map(PathBuf::from).or_else(|| {
        std::env::var_os(AS_VAR)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
    });
    let env_session = || std::env::var(SESSION_VAR).ok();
    if event == "compact" {
        let id = session
            .or_else(|| session_of_input(&stdin()))
            .or_else(env_session);
        standing::epoch(folder.as_deref(), id.as_deref(), true);
        return ExitCode::SUCCESS;
    }
    let place = place.filter(|p| !p.trim().is_empty());
    let table = table.filter(|p| !p.trim().is_empty());
    if let Some(p) = &table
        && serde_json::from_str::<&serde_json::value::RawValue>(p).is_err()
    {
        return said("the table's place is no JSON (it is what `id` prints)");
    }
    let room = room
        .map(|r| r.trim().trim_matches('"').to_string())
        .filter(|r| !r.is_empty());
    if let Some(p) = &place
        && serde_json::from_str::<&serde_json::value::RawValue>(p).is_err()
    {
        return said("the place is no JSON (it is what `id` prints)");
    }
    let Some(at) = door::found_door() else {
        return said(&format!(
            "no door: set {} to the door's socket",
            door::DOOR_VAR
        ));
    };
    let key = match folder.as_deref().map(OwnKey::open) {
        None => None,
        Some(Ok(key)) => Some(key),
        Some(Err(e)) => return said(&e),
    };
    let hook = Hook {
        started,
        count_set: rest.chunks(2).any(|pair| pair[0] == "--count"),
        initial_limit: RefCell::new(initial_limit),
        notice: RefCell::new(None),
        silent: Default::default(),
        door: at,
        key,
        folder,
        place,
        room,
        table,
        handoff: Handoff::named(std::env::var(HANDOFF_VAR).ok().as_deref()).unwrap_or_default(),
    };
    match event {
        "start" => {
            view::open(std::env::var(REPLY_VIEW_VAR).ok().as_deref());
            let input = query.is_none().then(stdin).unwrap_or_default();
            let words = query.unwrap_or_else(|| words_of_input(&input));
            let id = session
                .or_else(|| session_of_input(&input))
                .or_else(env_session);
            // Rotate before joining an MCP opening: that turn cannot acknowledge this epoch.
            let epoch = standing::epoch(
                hook.folder.as_deref(),
                id.as_deref(),
                compact || standing::compact_event(&input),
            );
            let session = session_named(id);
            resumed::run_start(&hook, &words, count, session.as_deref(), epoch)
        }
        "end" => {
            let handed = Handed::of(&stdin());
            let session = session_named(
                session
                    .or_else(|| handed.session.clone())
                    .or_else(env_session),
            );
            resumed::run_end(&hook, &handed, session.as_deref())
        }
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!(
        "usage: [--as <folder>] hook start [--query <words>] [--cause compact] [--place <json>] \
         [--room <id>] [--count <n>] [--session <id>] [--table <json>] | \
         [--as <folder>] hook compact [--session <id>] | \
         [--as <folder>] hook end [--place <json>] [--room <id>] [--session <id>] < turn"
    );
    ExitCode::from(1)
}

/// The file of a key folder that holds the notes a session of the key wrote.
fn session_file(folder: &std::path::Path, session: &str) -> PathBuf {
    folder
        .join(SESSIONS)
        .join(core_base::hex::encode(session.as_bytes()))
}

/// After a call at the door made with a key folder in a harness session (`ONEIRON_SESSION`): the note it wrote
/// (`notes.create`'s `output.note`) or the document it revised in place (`memory.edit_document`'s top-level
/// `entity`), when it was done, is noted in the folder under that session, so that an end of another session of the
/// key does not book it. A read (`memory.read_document_at`'s `document.entity`, any other read) is no write and is
/// not noted (row t2-11-session-edits-counted-true). Nothing is said when it cannot be noted: the call stands as the
/// door answered it.
pub fn note_session_write(
    folder: &std::path::Path,
    verb: &str,
    args: Option<&str>,
    answer: &Value,
) {
    let Some(session) = session_named(std::env::var(SESSION_VAR).ok()) else {
        return;
    };
    note_write_of(folder, &session, verb, args, answer);
}

/// The MCP server's note of a write (row t06-kit-names-session): under `ONEIRON_SESSION` when its launcher gave one,
/// else under the session whose turn is open in the key folder and whose start shares the server's nearest process
/// ([`open_session`]): a harness starts its server from the kit's config, which names no session, and runs its hooks,
/// which do; the harness's own process is the nearest that the server and that session's start share.
pub fn note_server_write(folder: &std::path::Path, verb: &str, args: Option<&str>, answer: &Value) {
    let Some(session) =
        session_named(std::env::var(SESSION_VAR).ok()).or_else(|| open_session(folder))
    else {
        return;
    };
    note_write_of(folder, &session, verb, args, answer);
}

/// The file of a key folder that marks a session's turn as open.
fn open_file(folder: &std::path::Path, session: &str) -> PathBuf {
    folder
        .join(OPEN_TURNS)
        .join(core_base::hex::encode(session.as_bytes()))
}

/// A start of `session` marks its turn open in the key folder: the session, the moment (nanoseconds since the epoch)
/// and the start's processes ([`lineage`]). Nothing is said when it cannot be marked.
fn mark_open(folder: &std::path::Path, session: &str) {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let _ = std::fs::create_dir_all(folder.join(OPEN_TURNS));
    let file = open_file(folder, session);
    let staged = file.with_extension(format!("{}.part", std::process::id()));
    // the machine line last (row m3-killed-start-is-closed-at-the-next): a later start of the seat tells by it whether
    // the start's processes can be looked at from where it runs
    // and a hook's start names its harness after it (row m3-killed-hook-start-is-closed-at-next): a later start of the
    // seat tells by it whether the harness still lives
    let processes = lineage();
    let harness = if session.starts_with(DOOR_SESSION) {
        String::new()
    } else {
        format!("{HARNESS}{}\n", harness_of(&processes))
    };
    let made = format!(
        "{session}\n{at}\n{}\n{MACHINE}{}\n{harness}",
        processes.join("\n"),
        this_machine()
    );
    if std::fs::write(&staged, made).is_ok() && std::fs::rename(&staged, &file).is_err() {
        let _ = std::fs::remove_file(&staged);
    }
}

/// An end of `session` takes its turn's mark away.
fn mark_closed(folder: &std::path::Path, session: &str) {
    let _ = std::fs::remove_file(open_file(folder, session));
}

/// THE ROOM OF AN OPEN TURN (row m3-door-start-joins-the-seats-open-turn): the first words of a mark's line that names
/// the room its start opened its turn in, written once the turn is posted there. A door told that room
/// (`ONEIRON_ROOM`) joins that turn, and a hook start told it takes a door's turn there, whatever the processes' kinship.
const ROOM_LINE: &str = "room ";

/// The first words of a hook start's mark's line that names the door's start whose turn the hook took as its own
/// session's (row m3-door-start-joins-the-seats-open-turn): its end goes on with that turn.
const TOOK: &str = "took ";

/// One line more under the open mark of `session`, once; nothing when the mark is gone or it cannot be written.
#[cfg(test)]
fn mark_line(folder: &std::path::Path, session: &str, line: &str) {
    use std::io::Write;
    let file = open_file(folder, session);
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    if text.lines().any(|l| l.trim() == line) {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&file) {
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
}

/// Whether a mark's text says its start opened its turn in `room`.
fn open_in_room(text: &str, room: &str) -> bool {
    let room = room.trim().trim_matches('"');
    !room.is_empty()
        && text
            .lines()
            .any(|l| l.trim().strip_prefix(ROOM_LINE) == Some(room))
}

/// Whether the turn of `session` (a door's own start) still stands open in the key folder: the mark is there. A hook
/// start that took the door's turn as its session's took its mark away, and the door's server then ends no turn.
pub fn still_open(folder: &std::path::Path, session: &str) -> bool {
    open_file(folder, session).exists()
}

/// The door's starts whose turns an end's session took as its own at its start (row
/// m3-door-start-joins-the-seats-open-turn): the [`TOOK`] lines of its mark; with no session, of the marks of the
/// session-less starts of its asks.
fn doors_taken(
    folder: &std::path::Path,
    session: Option<&str>,
    asked: Option<&str>,
) -> Vec<String> {
    let took = |text: &str| -> Vec<String> {
        text.lines()
            .filter_map(|l| l.trim().strip_prefix(TOOK))
            .map(str::to_string)
            .collect()
    };
    if let Some(session) = session {
        // THE CLOSING END (row hole-closure-finds-the-door-turn-it-took): a later start that closes this session's
        // killed start took its mark first ([`close_killed_starts`]: <mark>.<pid>.closing); the took lines are read there
        let file = open_file(folder, session);
        return std::fs::read_to_string(&file)
            .ok()
            .or_else(|| closing_text(&file))
            .map(|t| took(&t))
            .unwrap_or_default();
    }
    let Some(digest) = asked.map(|a| format!("{HOOK_SESSION}{}-", asks_digest(a))) else {
        return Vec::new();
    };
    let Ok(files) = std::fs::read_dir(folder.join(OPEN_TURNS)) else {
        return Vec::new();
    };
    files
        .flatten()
        .filter(|f| f.path().extension().is_none())
        .filter_map(|f| std::fs::read_to_string(f.path()).ok())
        .filter(|t| {
            t.lines()
                .next()
                .is_some_and(|s| s.trim().starts_with(&digest))
        })
        .flat_map(|t| took(&t))
        .collect()
}

/// The text of the mark `file` as a closing start took it ([`close_killed_starts`] renames it `<file>.<pid>.closing`).
fn closing_text(file: &std::path::Path) -> Option<String> {
    let name = format!("{}.", file.file_name()?.to_str()?);
    std::fs::read_dir(file.parent()?)
        .ok()?
        .flatten()
        .find_map(|f| {
            let other = f.file_name().into_string().ok()?;
            other
                .strip_prefix(&name)?
                .ends_with(".closing")
                .then(|| std::fs::read_to_string(f.path()).ok())?
        })
}

/// THE OPENING NAMES WHAT WAS CARRIED (row m3-opening-names-what-was-carried): the file of a key folder that names the
/// rooms where `session` opened a turn at a start, one room a line.
fn opened_file(folder: &std::path::Path, session: &str) -> PathBuf {
    folder
        .join(SESSIONS_OPENED)
        .join(core_base::hex::encode(session.as_bytes()))
}

/// Whether the key folder holds that `session` opened a turn in `room` at a start before.
fn opened_before(folder: &std::path::Path, session: &str, room: &str) -> bool {
    std::fs::read_to_string(opened_file(folder, session))
        .is_ok_and(|text| text.lines().any(|l| l.trim() == room))
}

/// A start of `session` that opened its turn in `room` notes so in the key folder. Nothing is said when it cannot.
fn mark_opened(folder: &std::path::Path, session: &str, room: &str) {
    use std::io::Write;
    if opened_before(folder, session, room) {
        return;
    }
    let _ = std::fs::create_dir_all(folder.join(SESSIONS_OPENED));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(opened_file(folder, session))
    {
        let _ = file.write_all(format!("{room}\n").as_bytes());
    }
}

/// The session a write with no session of its own is noted under: of the turns marked open in the key folder, the one
/// whose start shares the nearest of this process's ancestors (the harness that started both), and of those that share
/// the same, the newest; none when no turn is open.
fn open_session(folder: &std::path::Path) -> Option<String> {
    let files = std::fs::read_dir(folder.join(OPEN_TURNS)).ok()?;
    let mine = lineage();
    let mut best: Option<(usize, u128, String)> = None;
    for file in files.flatten() {
        if file.path().extension().is_some() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(file.path()) else {
            continue;
        };
        let mut lines = text.lines();
        let (Some(session), Some(at)) = (
            lines.next(),
            lines.next().and_then(|a| a.trim().parse::<u128>().ok()),
        ) else {
            continue;
        };
        let theirs: BTreeSet<&str> = lines.map(str::trim).filter(|l| !l.is_empty()).collect();
        let near = mine
            .iter()
            .position(|p| theirs.contains(p.as_str()))
            .unwrap_or(usize::MAX);
        if best
            .as_ref()
            .is_none_or(|(n, a, _)| near < *n || (near == *n && at > *a))
        {
            best = Some((near, at, session.to_string()));
        }
    }
    best.and_then(|(_, _, session)| session_named(Some(session)))
}

/// The first words of the session the MCP server names for a start it gives itself (row m3-start-at-the-door-with-no-hook):
/// a turn marked open under such a session is the door's, never a hook's.
pub const DOOR_SESSION: &str = "door-start-";

/// The first words of the session a hook start that names NO session marks its turn open under (row
/// m3-hook-start-no-session-is-one-start): then the digest of what it was asked ([`asks_digest`]), its process and its
/// moment. Such a session is no other session's: its noted writes are the session-less turn's.
pub const HOOK_SESSION: &str = "hook-start-";

/// What was asked, its words joined by one space, as a digest of 16 hex digits (FNV-1a, 64 bits): a start and an end
/// of no session that were handed the same asks give the same.
fn asks_digest(asked: &str) -> String {
    let digest = flat(asked).bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{digest:016x}")
}

/// The session a start that names none marks its turn open under: [`HOOK_SESSION`], the digest of its asks, its
/// process and its moment.
fn sessionless_mark(asked: &str) -> String {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{HOOK_SESSION}{}-{}-{at}",
        asks_digest(asked),
        std::process::id()
    )
}

/// An end that names no session takes away the marks of the session-less starts it ends (row
/// m3-hook-start-no-session-is-one-start): of the marks of its asks, those whose start shares its harness (a parent or
/// a grandparent of each), else the newest of them; with no mark of its asks (or no asks handed), those whose start
/// shares its harness by a parent ([`same_harness`] either way round). Nothing is said when none is found.
#[cfg(test)]
fn close_sessionless(folder: &std::path::Path, asked: Option<&str>) {
    close_sessionless_in(folder, asked, None);
}

fn close_sessionless_in(folder: &std::path::Path, asked: Option<&str>, room: Option<&str>) {
    let Ok(files) = std::fs::read_dir(folder.join(OPEN_TURNS)) else {
        return;
    };
    let mine = lineage();
    let ours: Vec<&str> = mine.iter().skip(1).take(2).map(String::as_str).collect();
    let digest = asked.map(|a| format!("{HOOK_SESSION}{}-", asks_digest(a)));
    let mut marks: Vec<(String, u128, Vec<String>)> = Vec::new();
    for file in files.flatten().filter(|f| f.path().extension().is_none()) {
        let Ok(text) = std::fs::read_to_string(file.path()) else {
            continue;
        };
        if let (Some(end_room), Some(mark)) = (room, resumed::OpenMark::parse(&text))
            && mark.room.as_deref().is_some_and(|r| r != end_room)
        {
            continue;
        }
        let mut lines = text.lines().map(str::trim);
        let (Some(theirs), Some(at)) = (
            lines.next().filter(|s| s.starts_with(HOOK_SESSION)),
            lines.next().and_then(|a| a.parse::<u128>().ok()),
        ) else {
            continue;
        };
        let processes = lines
            .filter(|l| {
                !l.is_empty()
                    && !l.starts_with(MACHINE)
                    && !l.starts_with(HARNESS)
                    && !l.starts_with(KEPT_BY)
                    && !resumed::is_mark_meta(l)
            })
            .map(str::to_string)
            .collect();
        marks.push((theirs.to_string(), at, processes));
    }
    let closing = resumed::closing_sessionless_marks(&marks, digest.as_deref(), &mine, &ours);
    for session in closing {
        mark_closed(folder, session);
    }
}

/// The first words of what a hook start prints in place of the start when the door gave it first in the session (row
/// m3-hooked-seat-gets-one-start); the door's session and the rest of the line follow.
pub const GIVEN_AT_DOOR: &str =
    "the start of this session was given at the door (the MCP server's start, its turn ";

/// THE START AT THE DOOR (row m3-start-at-the-door-with-no-hook): whether a hook start already gave this harness session
/// its start, as the key folder's marks of open turns tell it to the kit's MCP server: the mark of `session` (the
/// harness's `ONEIRON_SESSION`, which the wrapper kits hand their harness), or a mark whose start shares the harness
/// with this server ([`same_harness`]: the harness that started the hook and the server, or the wrapper that started
/// the hook and the harness). A mark of the door's own ([`DOOR_SESSION`]) is none. THE SSH FORM (row m3-hooked-seat-gets-one-start):
/// a server started through ssh shares no process with a hook started through ssh, so there any open mark of a hook's
/// start in the seat's key folder on the vault's host is the seat's own start mark, and counts.
///
/// A KILLED HOOK START IS NO START (row m3-killed-hook-start-is-closed-at-next): a mark of a hook start that named no
/// session ([`HOOK_SESSION`]) whose harness is gone ([`harness_gone`]) counts for no session: the start this server
/// gives then closes it. A mark that counts is taken by this server as its harness's start: its process is written
/// under the mark ([`KEPT_BY`]) and it beats the mark while it runs, so that in the SSH form (where the hook's own
/// processes are gone once it printed) a later start tells by this server whether the harness still lives.
///
/// A KILLED NAMED SESSION IS NO START EITHER (row m3-killed-named-session-closed-at-next): the same holds for the mark of
/// a hook start that NAMED its session, unless it is this server's own session (`session`): by the same rule
/// ([`harness_gone`]) it counts for no session once its harness is gone, and a mark that counts is kept and beaten so.
pub fn start_given(folder: &std::path::Path, session: Option<&str>) -> bool {
    start_given_in(folder, session, None)
}

/// THE JOIN KEY IS THE ROOM (row m3-door-start-joins-the-seats-open-turn): [`start_given`] for a server told the seat's
/// room (`room`, its `ONEIRON_ROOM`): a hook start's mark whose turn stands open in that room ([`ROOM_LINE`]) counts
/// too, whatever the processes' kinship (the hook and the server are separate processes of one seat). A killed start
/// is no start here either: its mark counts for no session once its harness is gone. A server told no room keeps the
/// kinship's test alone.
///
/// A START MARK IS KNOWN BY ITS SESSION'S NAME (row hole-start-mark-known-by-session-name): a server handed its session's
/// name (`ONEIRON_SESSION`, which the kit's ssh lines carry across when the loop exports it) takes the mark under that
/// name first, at any age, whenever it asks (at `initialize`, or at its first call when its hook had not started yet);
/// in the SSH form it never takes another session's mark, named or nameless (a dead session's, a stray start's): those
/// are told apart by name there, where no process is shared. A server handed no name is as before.
pub fn start_given_in(folder: &std::path::Path, session: Option<&str>, room: Option<&str>) -> bool {
    let Ok(files) = std::fs::read_dir(folder.join(OPEN_TURNS)) else {
        return false;
    };
    let mine = lineage();
    let session = session.map(str::trim).filter(|s| !s.is_empty());
    let far = over_ssh();
    if let Some(own) = session
        && std::fs::read_to_string(open_file(folder, own))
            .is_ok_and(|text| text.lines().next().map(str::trim) == Some(own))
    {
        keep_mark(folder, own, &mine);
        return true;
    }
    let now = std::time::SystemTime::now();
    let found = files
        .flatten()
        .filter(|f| f.path().extension().is_none())
        .find_map(|file| {
            let text = std::fs::read_to_string(file.path()).ok()?;
            let mut lines = text.lines().map(str::trim);
            let theirs = lines
                .next()
                .filter(|s| !s.is_empty() && !s.starts_with(DOOR_SESSION))?;
            if session != Some(theirs) {
                let beat_age = file
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|m| now.duration_since(m).ok())
                    .map(|d| d.as_secs());
                if harness_gone(&text, beat_age).is_some() {
                    return None;
                }
            }
            // the mark's processes: the hook start, its parent, its grandparent
            let hook: Vec<&str> = lines.skip(1).collect();
            // the room joins a turn no other door of the seat holds now: a server that took it and still runs is another
            // session's (a second harness of the seat in its room gets its own start, as the m3-killed-* checks hold)
            let joined = session.is_none()
                && room.is_some_and(|room| open_in_room(&text, room))
                && !kept_by_live(&text);
            // the SSH form shares no process: a server handed a name takes there no mark but its own (found above)
            let far = far && session.is_none();
            (far || session == Some(theirs) || joined || same_harness(&mine, &hook))
                .then(|| theirs.to_string())
        });
    let Some(theirs) = found else { return false };
    keep_mark(folder, &theirs, &mine);
    true
}

/// The first words of a hook start's mark's line that names its harness (row m3-killed-hook-start-is-closed-at-next):
/// `<pid>/<its start time>` of a process of the mark's machine, or `far <the ssh client>` in the SSH form.
const HARNESS: &str = "harness ";

/// The first words of a mark's line that names a kit's MCP server which took the hook's start as its harness's: its
/// process `<pid>/<its start time>`, then its machine and boot.
const KEPT_BY: &str = "kept by ";

/// The marks of hook starts this process (a kit's MCP server) took as its harness's start: it beats them.
static KEPT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// This server (`mine`, its lineage) takes the hook start `session` as its harness's: its line under the mark, once.
fn keep_mark(folder: &std::path::Path, session: &str, mine: &[String]) {
    use std::io::Write;
    let Some(me) = mine.first() else { return };
    let line = format!("{KEPT_BY}{me} {}", this_machine());
    let file = open_file(folder, session);
    if std::fs::read_to_string(&file).is_ok_and(|t| t.lines().any(|l| l.trim() == line)) {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&file) {
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if !kept.iter().any(|s| s == session) {
        kept.push(session.to_string());
    }
}

/// Whether a kit's MCP server that took the start of the mark `text` as its harness's ([`KEPT_BY`]) still runs: a
/// process of this machine that lives, or one of another machine, which cannot be looked at from here.
fn kept_by_live(text: &str) -> bool {
    kept_by_live_on(text, &this_machine())
}

fn kept_by_live_on(text: &str, here: &str) -> bool {
    let (ours, our_boot) = here.split_once(' ').unwrap_or((here, "-"));
    text.lines()
        .filter_map(|l| l.trim().strip_prefix(KEPT_BY))
        .filter_map(|k| k.split_once(' '))
        .any(|(process, machine)| {
            let (m, boot) = machine.split_once(' ').unwrap_or((machine, "-"));
            if !same_machine(m, boot, ours, our_boot) {
                return true;
            }
            boot == our_boot && lives(process)
        })
}

/// THE SERVER'S BEAT of the hook starts it took as its harness's (row m3-killed-hook-start-is-closed-at-next).
pub fn beat_kept(folder: &std::path::Path) {
    let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for session in kept {
        beat(folder, &session);
    }
}

/// The harness a hook start runs under, as its mark names it: `far <the ssh client's address and port>` at the far end
/// of an ssh (the SSH form: the harness runs on another machine), else the nearest of the start's ancestors
/// (`processes`, itself first) that is no mere runner of the hook line ([`runner`]); `-` when none is read.
fn harness_of(processes: &[String]) -> String {
    if over_ssh() {
        let client = std::env::var("SSH_CONNECTION").unwrap_or_default();
        return format!(
            "far {}",
            client
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    processes
        .iter()
        .skip(1)
        .take(4)
        .find(|p| !runner(p))
        .cloned()
        .unwrap_or_else(|| "-".into())
}

/// Whether the process `<pid>/<its start time>` only runs a hook line for its harness and ends with it: a shell given
/// `-c`, or `timeout`, `env`, `nice`, `nohup`, `stdbuf`, `setsid`.
fn runner(process: &str) -> bool {
    let Some((pid, _)) = process.split_once('/') else {
        return false;
    };
    let Ok(cmdline) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let args: Vec<String> = cmdline
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let Some(first) = args.first() else {
        return false;
    };
    let name = first
        .rsplit('/')
        .next()
        .unwrap_or(first)
        .trim_start_matches('-');
    match name {
        "sh" | "bash" | "dash" | "zsh" | "ksh" | "mksh" | "ash" | "fish" => args
            .iter()
            .skip(1)
            .take_while(|a| a.starts_with('-'))
            .any(|a| !a.starts_with("--") && a.contains('c')),
        "timeout" | "env" | "nice" | "nohup" | "stdbuf" | "setsid" => true,
        // a hook line's adapter given as code (row m3-door-start-joins-the-seats-open-turn: Antigravity's hooks run the
        // kit's adapter as `python3 -c <code> start ...`, which ends with its hook): it is no harness either
        n if n.starts_with("python") => args.get(1).is_some_and(|a| a == "-c"),
        _ => false,
    }
}

/// Why the harness of a hook start (that named no session, or since row m3-killed-named-session-closed-at-next one that
/// named its session), whose mark is `text` (last changed `beat_age` seconds ago), is gone, by a fact this start can
/// check; `None` while it may live (row m3-killed-hook-start-is-closed-at-next). The
/// harness the mark names, when it is a process of this machine; else (the SSH form) the kit's MCP servers that took
/// the start as their harness's ([`KEPT_BY`]), when they ran on this machine: all of them gone; else, as for a server
/// that cannot be looked at (row m3-killed-start-is-closed-at-the-next), the mark's beat older than
/// [`BEAT_BOUND_SECONDS`]. An older mark that names no harness falls to the beat.
fn harness_gone(text: &str, beat_age: Option<u64>) -> Option<String> {
    harness_gone_on(text, beat_age, &this_machine())
}

fn harness_gone_on(text: &str, beat_age: Option<u64>, here: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let (ours, our_boot) = here.split_once(' ').unwrap_or((here, "-"));
    // a process of the machine `<machine> <boot>`: Some(why) gone, Some(None) lives, None when not looked at from here
    let look = |process: &str, machine: &str, whose: &str| -> Option<Option<String>> {
        let (m, boot) = machine.split_once(' ').unwrap_or((machine, "-"));
        if !same_machine(m, boot, ours, our_boot) {
            return None;
        }
        if boot != our_boot && boot != "-" {
            return Some(Some(format!(
                "its machine has started again since (its {whose} was process {process})"
            )));
        }
        Some(
            (!lives(process))
                .then(|| format!("its {whose}, process {process} on this machine, is gone")),
        )
    };
    let machine = lines.iter().find_map(|l| l.strip_prefix(MACHINE));
    if let (Some(harness), Some(machine)) = (
        lines
            .iter()
            .find_map(|l| l.strip_prefix(HARNESS))
            .filter(|h| !h.starts_with("far") && *h != "-"),
        machine,
    ) && let Some(found) = look(harness, machine, "harness")
    {
        return found;
    }
    let kept: Vec<Option<String>> = lines
        .iter()
        .filter_map(|l| l.strip_prefix(KEPT_BY))
        .filter_map(|k| k.split_once(' '))
        .filter_map(|(process, at)| {
            look(
                process,
                at,
                "harness's MCP server (which took this start as its harness's)",
            )
        })
        .collect();
    if !kept.is_empty() {
        return if kept.iter().all(Option::is_some) {
            kept.into_iter().flatten().next()
        } else {
            None
        };
    }
    let age = beat_age?;
    (age > BEAT_BOUND_SECONDS).then(|| {
        format!("its harness cannot be looked at from here (another machine, or a mark that names none), and the mark's beat is {age} s old, over the bound of {BEAT_BOUND_SECONDS} s")
    })
}

/// Whether a server (its lineage, itself first) and a hook start (its lineage, itself first) were started by the same
/// harness: the server's parent is the hook's parent or grandparent (a harness that runs its hooks directly or through
/// a shell), or the hook's parent is the server's grandparent or ANY ancestor above it (a wrapper that ran the hook and
/// then the harness, whose launcher, script, time limit or runner may start the agent that starts the server through
/// as many layers as it has; row m3-wrapper-any-generation-is-one-start, after m3-wrapper-start-reaches-the-model's
/// bound of six). The wrapper is the hook's parent itself, its pid and its start time: an ancestor above it that the
/// wrapper shares with another process (the shell both wrappers run under) is no match, so a start whose wrapper is
/// not an ancestor of the server is never taken. Two harnesses under one shell share only their grandparents, which
/// is no match.
fn same_harness(server: &[impl AsRef<str>], hook: &[impl AsRef<str>]) -> bool {
    fn at(l: &[impl AsRef<str>], i: usize) -> Option<&str> {
        l.get(i).map(AsRef::as_ref)
    }
    let parent = at(server, 1);
    let (their_parent, their_grand) = (at(hook, 1), at(hook, 2));
    let wrapper = their_parent
        .is_some_and(|w| !w.is_empty() && server.iter().skip(2).any(|p| p.as_ref() == w));
    parent.is_some() && (parent == their_parent || parent == their_grand) || wrapper
}

/// Whether this process runs at the far end of an ssh connection (the SSH form of a kit: its server and its hooks run
/// on the vault's host, each started by its own ssh).
fn over_ssh() -> bool {
    std::env::var_os("SSH_CONNECTION").is_some_and(|v| !v.is_empty())
}

/// The door's own start of `session` ended with its server: its mark goes, as an end takes a hook's away.
pub fn close_open(folder: &std::path::Path, session: &str) {
    mark_closed(folder, session);
}

/// The first words of a mark's last line: the machine its start ran on (row m3-killed-start-is-closed-at-the-next).
const MACHINE: &str = "machine ";

/// How often the door's MCP server renews the mark of its own start's open turn (its beat), in seconds.
pub const BEAT_SECONDS: u64 = 60;

/// THE BOUND: a door's start marked by a server on ANOTHER machine (whose process cannot be looked at from here) is
/// taken as ended without an end only when its beat is older than this, in seconds: ten beats.
pub const BEAT_BOUND_SECONDS: u64 = 10 * BEAT_SECONDS;

/// The first words of the ONE line a start says when it closed turns of the seat's door starts whose server was gone.
pub const ENDED_WITHOUT_END: &str = "an earlier session of this seat ended without an end: ";

/// The words a turn so closed is ended with (its end's "done and said"); the finding follows.
pub const ENDED_WITHOUT_END_MARK: &str = "ENDED WITHOUT AN END: ";

/// Whether a mark's `<machine> <boot>` belongs to this machine (`ours`, `our_boot`): matching
/// known machine ids, or matching non-`-` boot ids when either machine id is unknown (`-` or
/// legacy boot-id fallback where `machine == boot`).
fn same_machine(m: &str, boot: &str, ours: &str, our_boot: &str) -> bool {
    let known = |id: &str, b: &str| id != "-" && (b == "-" || id != b);
    if known(m, boot) && known(ours, our_boot) {
        m == ours
    } else {
        boot != "-" && boot == our_boot
    }
}

/// A machine mark `<machine> <boot>` read from `machine_path` and `boot_path` (Linux; `-` when
/// a file is absent or unreadable, keeping unknown machine ids distinct from real ones while
/// retaining the boot id).
fn machine_from(machine_path: &str, boot_path: &str) -> String {
    let read = |path: &str| {
        std::fs::read_to_string(path)
            .map(|t| t.trim().to_string())
            .ok()
            .filter(|t| !t.is_empty() && !t.contains(char::is_whitespace))
    };
    let machine = read(machine_path).unwrap_or_else(|| "-".into());
    let boot = read(boot_path).unwrap_or_else(|| "-".into());
    format!("{machine} {boot}")
}

/// This machine, as a mark names it: its machine id and the id of its boot (Linux; `-` for one
/// not read).
fn this_machine() -> String {
    let machine_path = std::env::var("ONEIRON_MACHINE_ID_PATH")
        .ok()
        .filter(|p| !p.is_empty());
    machine_from(
        machine_path.as_deref().unwrap_or("/etc/machine-id"),
        "/proc/sys/kernel/random/boot_id",
    )
}

/// THE SERVER'S BEAT: the door's MCP server renews the mark of its own start's open turn (the mark's time of change),
/// so a start on another machine can tell a server that lives from one that is gone. Nothing is said when it cannot.
pub fn beat(folder: &std::path::Path, session: &str) {
    if let Ok(file) = std::fs::OpenOptions::new()
        .append(true)
        .open(open_file(folder, session))
    {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
}

/// Whether the process `<pid>/<its start time>` (as [`lineage`] names it) lives on this machine.
fn lives(process: &str) -> bool {
    let Some((pid, started)) = process.split_once('/') else {
        return false;
    };
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let Some(after) = stat.rfind(')').map(|i| &stat[i + 1..]) else {
        return false;
    };
    let fields: Vec<&str> = after.split_whitespace().collect();
    // a zombie has ended: only its parent has not read its end yet
    fields.first() != Some(&"Z") && fields.get(19) == Some(&started)
}

/// Why the server of a door's start whose mark is `text` (last changed `beat_age` seconds ago) is gone, by a fact this
/// start can check; `None` while it may live. The mark's lines: the session, the moment, the hook start's processes
/// (the hook start, then the server that ran it, then the server's ancestors), and the machine line last.
fn server_gone(text: &str, beat_age: Option<u64>) -> Option<String> {
    server_gone_on(text, beat_age, &this_machine())
}

fn server_gone_on(text: &str, beat_age: Option<u64>, here: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let machine = lines.iter().find_map(|l| l.strip_prefix(MACHINE));
    let processes: Vec<&str> = lines
        .iter()
        .skip(2)
        .copied()
        .filter(|l| !l.starts_with(MACHINE))
        .collect();
    let server = processes.get(1).copied();
    let (ours, our_boot) = here.split_once(' ').unwrap_or((here, "-"));
    let theirs = machine.map(|m| m.split_once(' ').unwrap_or((m, "-")));
    let checkable = match theirs {
        // a mark made before this row: its start ran where its key folder is, as every start did then
        None => true,
        Some((m, b)) => same_machine(m, b, ours, our_boot),
    };
    if !checkable || server.is_none() {
        let age = beat_age?;
        return (age > BEAT_BOUND_SECONDS).then(|| {
            format!("its server on another machine cannot be looked at from here, and its beat is {age} s old, over the bound of {BEAT_BOUND_SECONDS} s")
        });
    }
    let server = server.unwrap_or_default();
    if let Some((_, boot)) = theirs
        && boot != our_boot
        && boot != "-"
    {
        return Some(format!(
            "its machine has started again since (its server was process {server})"
        ));
    }
    (!lives(server)).then(|| format!("its server, process {server} on this machine, is gone"))
}

/// A moment (seconds since the epoch) as UTC text, `YYYY-MM-DDTHH:MM:SSZ`.
fn utc_text(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // days to the civil date (H. Hinnant's algorithm, from 1970-01-01)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// THE KILLED START IS CLOSED AT THE NEXT (row m3-killed-start-is-closed-at-the-next): a start of the seat (`folder`,
/// its key folder), by the door or by a hook, finds the turns the door's own starts opened ([`DOOR_SESSION`]) still
/// marked open whose server is gone ([`server_gone`]: its process is gone from this machine, its machine started again,
/// or, on another machine, its beat is older than [`BEAT_BOUND_SECONDS`]), and ends each by `hook end` of its session,
/// as the server's own end does, with a mark that says it ended without an end and when that was found (the end is
/// kept at that finding; no end time is made up). A server that lives is never touched: two live sessions of one seat
/// stay two. Each mark is taken first (renamed), so two starts at once close it once. The ONE line the start says, or
/// `None` when nothing was closed. The starts of hooks, those that named no session and (row
/// m3-killed-named-session-closed-at-next) those that named one other than this start's, are closed so when their
/// harness is gone ([`harness_gone`]).
///
/// A MARK WITH NO TURN IS CLOSED WITHOUT A TURN (row hole-orphan-start-mark-closed-quietly): a gone start that opened
/// no turn and acted not ([`opened_no_turn`]) is ended with NO turn in the room ([`end_quietly`]): nothing of it is
/// posted, and the start's line does not name it. A start that opened its turn is closed as above, and its closing
/// names when that session began and its mark's last beat, so a reader places it before the turns that began later.
fn close_killed_starts(
    hook: &Hook,
    folder: &std::path::Path,
    session: Option<&str>,
) -> Option<String> {
    let (place, room) = (hook.place.as_deref(), hook.room.as_deref());
    let files = std::fs::read_dir(folder.join(OPEN_TURNS)).ok()?;
    let now = std::time::SystemTime::now();
    let found_at = utc_text(
        now.duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    );
    let mut closed: Vec<String> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    for file in files.flatten() {
        let path = file.path();
        if path.extension().is_some() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        // the door's starts, the starts of hooks that named no session (row m3-killed-hook-start-is-closed-at-next),
        // and the starts of hooks that named their session (row m3-killed-named-session-closed-at-next); never the
        // starting session's own
        let Some(theirs) = text.lines().next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        if Some(theirs) == session {
            continue;
        }
        let door = theirs.starts_with(DOOR_SESSION);
        let nameless = theirs.starts_with(HOOK_SESSION);
        let modified = file.metadata().and_then(|m| m.modified()).ok();
        let beat_age = modified
            .and_then(|m| now.duration_since(m).ok())
            .map(|d| d.as_secs());
        let Some(why) = (if door {
            server_gone(&text, beat_age)
        } else {
            harness_gone(&text, beat_age)
        }) else {
            continue;
        };
        // the mark is taken by this start alone; a start that lost the race leaves it to the one that won
        let taken = path.with_extension(format!("{}.closing", std::process::id()));
        if std::fs::rename(&path, &taken).is_err() {
            continue;
        }
        let (began, last_beat) = (
            mark_began(&text),
            modified
                .map(seconds_of)
                .map(utc_text)
                .unwrap_or_else(|| "not read".into()),
        );
        // THE MARK ALONE: no turn of it stands in the room, so none is posted for it; its end is kept in the vault
        if opened_no_turn(folder, theirs, &text) {
            match end_quietly(hook, theirs, &began, &last_beat, &why, &found_at) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&taken);
                }
                Err(e) => {
                    // kept for a later start, which tries again; the start's page says nothing of it
                    let _ = std::fs::rename(&taken, &path);
                    eprintln!(
                        "oneiron hook: the start mark {theirs}, which opened no turn, is not ended yet (a later start tries again): {e}"
                    );
                }
            }
            continue;
        }
        let by = session
            .map(|s| format!("the start of session {s} of this seat"))
            .unwrap_or_else(|| "a start of this seat".into());
        let when =
            format!("That session began at {began}; its mark's last beat was at {last_beat}.");
        let said = if nameless {
            format!(
                "asked: the start of a hook that named no session\ndone and said: {ENDED_WITHOUT_END_MARK}the harness of the hook start marked {theirs} (it named no session) ended without an end (killed, cut, or its machine lost): {why}. {when} Found at {found_at} by {by}, which closed this turn then; when the harness ended is not known, and this end is kept at the finding.\n"
            )
        } else if !door {
            format!(
                "asked: the start of session {theirs} by its hook\ndone and said: {ENDED_WITHOUT_END_MARK}the harness of session {theirs} (its hook start named it) ended without an end (killed, cut, or its machine lost): {why}. {when} Found at {found_at} by {by}, which closed this turn then; when the harness ended is not known, and this end is kept at the finding.\n"
            )
        } else {
            format!(
                "asked: the start at the door\ndone and said: {ENDED_WITHOUT_END_MARK}the door's MCP server of session {theirs} ended without an end (killed, cut, or its machine lost): {why}. {when} Found at {found_at} by {by}, which closed this turn then; when the server ended is not known, and this end is kept at the finding.\n"
            )
        };
        match end_session(folder, theirs, place, room, &said) {
            Ok(turn) => {
                let _ = std::fs::remove_file(&taken);
                closed.push(format!(
                    "session {theirs}{} ({why})",
                    turn.map(|t| format!(", turn {t}")).unwrap_or_default()
                ));
            }
            Err(e) => {
                // kept for a later start, which tries again
                let _ = std::fs::rename(&taken, &path);
                failed.push(format!("session {theirs} ({why}) could not be closed: {e}"));
            }
        }
    }
    if closed.is_empty() && failed.is_empty() {
        return None;
    }
    let mut line = String::from(ENDED_WITHOUT_END);
    if !closed.is_empty() {
        line.push_str(&format!(
            "{} closed now, at {found_at}, by this start, marked ended without an end",
            closed.join("; ")
        ));
    }
    if !failed.is_empty() {
        line.push_str(&format!(
            "{}{}",
            if closed.is_empty() { "" } else { "; " },
            failed.join("; ")
        ));
    }
    // Include the closing notice in the frame's byte limit and stdout digest.
    if resumed::find_adoptable_door(folder, session, room).is_some() {
        return Some(line);
    }
    hook.notice.replace(Some(line));
    None
}

/// THE MARK ALONE (row hole-orphan-start-mark-closed-quietly): the tag of the note a start keeps, at the seat's own
/// place, of a start mark it ended with no turn; the seat's own read of its ended marks lists the notes of kind
/// [`ENDED_NO_TURN_KIND`] tagged so.
pub const ENDED_NO_TURN_TAG: &str = "start-mark-ended";
/// The note's kind and level, as the map note's: read only when asked for by name, so no search, no list that does not
/// name its kind and no recall of a later start shows it.
pub const ENDED_NO_TURN_KIND: &str = "research";
/// The first words of the note's title; the mark's session follows.
pub const ENDED_NO_TURN_TITLE: &str = "a start mark of this seat ended with no turn: ";
/// The first words of the note's line that gives why the mark was ended.
pub const ENDED_NO_TURN_REASON: &str = "reason: ended, no turn: ";

/// A moment as seconds since the epoch (0 before it).
fn seconds_of(at: std::time::SystemTime) -> u64 {
    at.duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// When the start of a mark (its text) began, as UTC text: its second line, the moment in nanoseconds since the epoch.
fn mark_began(text: &str) -> String {
    text.lines()
        .nth(1)
        .and_then(|l| l.trim().parse::<u128>().ok())
        .map(|n| utc_text((n / 1_000_000_000) as u64))
        .unwrap_or_else(|| "not read".into())
}

/// Whether the start of the mark of `session` (its text) opened no turn and its session acted not: the mark names no
/// room its turn was opened in ([`ROOM_LINE`]: nothing was said in the room), no door's turn it took ([`TOOK`]), and
/// the key folder notes no write of the session ([`SESSIONS`]).
fn opened_no_turn(folder: &std::path::Path, session: &str, text: &str) -> bool {
    let said = text
        .lines()
        .map(str::trim)
        .any(|l| l.starts_with(ROOM_LINE) || l.starts_with(TOOK));
    let wrote =
        std::fs::read_to_string(session_file(folder, session)).is_ok_and(|t| !t.trim().is_empty());
    !said && !wrote
}

/// THE MARK ALONE IS ENDED WITH NO TURN (row hole-orphan-start-mark-closed-quietly): the end of the start mark of
/// `session`, which opened no turn, kept in the vault as ONE note of the seat at its own place ([`ENDED_NO_TURN_TAG`]):
/// its session, when it began, its last beat, when and why it was ended. Nothing is posted in the room.
fn end_quietly(
    hook: &Hook,
    session: &str,
    began: &str,
    last_beat: &str,
    why: &str,
    found_at: &str,
) -> Result<(), String> {
    if hook.place.is_none() {
        return Err("the start names no place to keep its end at".into());
    }
    let text = format!(
        "session: {session}\nbegan: {began}\nlast beat: {last_beat}\nended: {found_at}, by a later start of this seat\n{ENDED_NO_TURN_REASON}its start opened no turn in the room and its session wrote nothing, so no turn is posted for it; {why}\n"
    );
    let args = json!({
        "kind": ENDED_NO_TURN_KIND, "title": format!("{ENDED_NO_TURN_TITLE}{session}"), "text": text, "tags": [ENDED_NO_TURN_TAG], "about": [],
        "overrides": { "extraction": null, "level": START_MAP_LEVEL, "retention": null, "archive_after_days": null },
        "source": "Observed", "written_from": [], "origin": null
    });
    hook.call(NOTE_WRITE, &args.to_string()).map(|_| ())
}

/// `hook end` of `session` as this program, the seat's key folder `folder`, handed `said`: the turn kept, as it says.
fn end_session(
    folder: &std::path::Path,
    session: &str,
    place: Option<&str>,
    room: Option<&str>,
    said: &str,
) -> Result<Option<String>, String> {
    use std::io::Write;
    let program =
        std::env::current_exe().map_err(|e| format!("this program is not found ({e})"))?;
    let mut end = Command::new(program);
    end.arg("--as")
        .arg(folder)
        .args(["hook", "end", "--session", session])
        .env_remove(SESSION_VAR);
    if let Some(place) = place {
        end.args(["--place", place]);
    }
    if let Some(room) = room {
        end.args(["--room", room]);
    }
    let mut child = end
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("hook end did not run ({e})"))?;
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(said.as_bytes());
    }
    // A start which closes a dead harness must not wait forever on its
    // child either. The end writes just its single receipt or refusal.
    while let Some(left) = Deadline::remaining() {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        if left.is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("start deadline exceeded closing an earlier turn".into());
        }
        std::thread::sleep(left.min(Duration::from_millis(5)));
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("hook end did not run ({e})"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        return Err(one_line(stderr.trim(), 300));
    }
    // An end that gave up in time exits 0 too, and closed nothing.
    if let Some(late) = stderr.lines().find(|l| l.contains(NOT_KEPT_IN_TIME)) {
        return Err(one_line(late, 300));
    }
    let turn = stdout
        .lines()
        .find_map(|l| l.strip_prefix("kept turn "))
        .and_then(|r| r.split_whitespace().next())
        .unwrap_or("not named");
    // its turn no longer open in the room (closed some other way): the end was kept as a turn of its own, said so
    if stderr.contains("has no open turn of its own") {
        return Ok(Some(format!(
            "{turn}, kept as a turn of its own: its turn was not found open in the room"
        )));
    }
    Ok(Some(turn.to_string()))
}

/// This process's PID as `/proc` names it (`/proc/self`), matching `/proc/<pid>` even inside a
/// child PID namespace sharing an outer `/proc`.
fn self_proc_pid() -> u32 {
    std::fs::read_link("/proc/self")
        .ok()
        .and_then(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse().ok())
        })
        .filter(|&pid| pid > 0)
        .unwrap_or_else(std::process::id)
}

/// This process and its ancestors up to the first, nearest first, each `<pid>/<its start time>` (Linux's /proc; none
/// elsewhere): a pid is given again once its process ended, with its start time it names one process.
fn lineage() -> Vec<String> {
    let mut out = Vec::new();
    let mut pid = self_proc_pid();
    while pid > 1 && out.len() < 64 {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            break;
        };
        let Some(after) = stat.rfind(')').map(|i| &stat[i + 1..]) else {
            break;
        };
        let fields: Vec<&str> = after.split_whitespace().collect();
        let (Some(parent), Some(started)) = (fields.get(1), fields.get(19)) else {
            break;
        };
        out.push(format!("{pid}/{started}"));
        let Ok(parent) = parent.parse() else { break };
        pid = parent;
    }
    out
}

/// The note a done call wrote or revised in place, if any ([`session_written`]), noted under `session` in `folder`.
fn note_write_of(
    folder: &std::path::Path,
    session: &str,
    verb: &str,
    args: Option<&str>,
    answer: &Value,
) {
    let Some(note) = session_written(verb, args, answer) else {
        return;
    };
    use std::io::Write;
    let _ = std::fs::create_dir_all(folder.join(SESSIONS));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(session_file(folder, session))
    {
        let _ = file.write_all(format!("{note}\n").as_bytes());
    }
}

/// The note a call wrote (`notes.create`) or revised in place (`memory.edit_document`), when the door answered it
/// done; none for a read or any other call.
fn session_written(verb: &str, args: Option<&str>, answer: &Value) -> Option<String> {
    if answer.pointer("/result/answer").and_then(Value::as_str) != Some("done") {
        return None;
    }
    let note = match verb {
        NOTE_WRITE => answer
            .pointer("/result/output/note")
            .and_then(Value::as_str)
            .map(str::to_string),
        DOCUMENT_EDIT => args
            .and_then(|a| serde_json::from_str::<Value>(a).ok())
            .and_then(|a| a.get("entity").and_then(Value::as_str).map(str::to_string)),
        _ => None,
    };
    note.filter(|n| !n.is_empty() && !n.contains('\n'))
}

/// Which notes an end of `session` may book, as `call` and the MCP server noted them in the key folder. When the
/// end's own session noted a write there, it books those alone (row t06-mcp-note-own-session: a note another session
/// wrote through a COPY of the key folder, here or on another machine, is noted in that copy, not in this one, so
/// "every note but the others' noted ones" would book it): `Only(mine)`. Else every note but those another session
/// noted and the end's own did not: `AllBut(others)`. With no session, every noted session is another. A session of the
/// door's own start ([`DOOR_SESSION`]) is no other (row m3-move-in-kept-turn-names-its-notes): the kit's MCP server
/// gives that start when it finds no hook's mark (a hook start that names no session leaves none), and the writes it
/// carries after are the harness session's own; so an end that noted none books them as before the door gave starts,
/// and the door's own end books its own alone. So is the session a hook start that names none marks its turn under
/// ([`HOOK_SESSION`], row m3-hook-start-no-session-is-one-start): the server notes the seat's writes there, and the
/// session-less end books them.
enum Bookable {
    Only(BTreeSet<String>),
    AllBut(BTreeSet<String>),
}

impl Bookable {
    fn books(&self, note: &str) -> bool {
        match self {
            Bookable::Only(mine) => mine.contains(note),
            Bookable::AllBut(others) => !others.contains(note),
        }
    }
}

#[cfg(test)]
fn bookable(folder: Option<&std::path::Path>, session: Option<&str>) -> Bookable {
    bookable_taking(folder, session, &[])
}

/// [`bookable`] for an end whose session took the turns of the door's starts `took` as its own (row
/// m3-door-start-joins-the-seats-open-turn): a session that noted its own writes books those and the writes noted
/// under those door starts.
fn bookable_taking(
    folder: Option<&std::path::Path>,
    session: Option<&str>,
    took: &[String],
) -> Bookable {
    let Some(folder) = folder else {
        return Bookable::AllBut(BTreeSet::new());
    };
    let Ok(files) = std::fs::read_dir(folder.join(SESSIONS)) else {
        return Bookable::AllBut(BTreeSet::new());
    };
    let own = session.map(|s| session_file(folder, s));
    // the door's own start's, and a session-less hook start's (row m3-hook-start-no-session-is-one-start): no other's
    let door = core_base::hex::encode(DOOR_SESSION.as_bytes());
    let sessionless = core_base::hex::encode(HOOK_SESSION.as_bytes());
    let (mut mine, mut others) = (BTreeSet::new(), BTreeSet::new());
    for file in files.flatten() {
        let path = file.path();
        let ours = own.as_ref() == Some(&path);
        if !ours
            && file
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(&door) || name.starts_with(&sessionless))
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let into = if ours { &mut mine } else { &mut others };
        into.extend(
            text.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string),
        );
    }
    if !mine.is_empty() {
        for door in took {
            if let Ok(text) = std::fs::read_to_string(session_file(folder, door)) {
                mine.extend(
                    text.lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .map(str::to_string),
                );
            }
        }
        return Bookable::Only(mine);
    }
    Bookable::AllBut(others)
}

/// THE END WITHOUT A START BOOKS ITS WRITES (row hole-end-without-start-books-its-writes; the Orchestrator's cases D1
/// and D1OLD): the notes an end with NO open turn of its own may name in the turn it keeps, as the key folder noted
/// them. A named end: its own session's (and the door starts' it took). An end that names no session: those noted
/// under its asks' session-less starts ([`HOOK_SESSION`] of their digest) and under the door's own starts
/// ([`DOOR_SESSION`]) whose turn no longer stands open (a door whose mark stands ends its own turn and books them
/// there). The end leaves out every one a turn of the room already names in its `wrote:` line.
fn noted_without_turn(
    folder: &std::path::Path,
    session: Option<&str>,
    asked: Option<&str>,
    took: &[String],
) -> BTreeSet<String> {
    let read = |s: &str| -> Vec<String> {
        std::fs::read_to_string(session_file(folder, s))
            .map(|t| {
                t.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut mine = BTreeSet::new();
    if let Some(session) = session {
        mine.extend(read(session));
        for door in took {
            mine.extend(read(door));
        }
        return mine;
    }
    let digest = asked.map(|a| format!("{HOOK_SESSION}{}-", asks_digest(a)));
    let Ok(files) = std::fs::read_dir(folder.join(SESSIONS)) else {
        return mine;
    };
    for file in files.flatten() {
        let Some(name) = file
            .file_name()
            .to_str()
            .and_then(core_base::hex::decode_vec)
            .and_then(|b| String::from_utf8(b).ok())
        else {
            continue;
        };
        let of_asks = digest.as_deref().is_some_and(|d| name.starts_with(d));
        if of_asks || (name.starts_with(DOOR_SESSION) && !still_open(folder, &name)) {
            mine.extend(read(&name));
        }
    }
    mine
}

/// Whether a turn of the room names `note` in a `wrote:` line (an end booked it there).
fn books_note(turn: &Value, note: &str) -> bool {
    whole_text(turn)
        .lines()
        .any(|l| l.starts_with(WROTE) && l.contains(note))
}

/// Whether a turn was opened by the door's own start (its opening names a [`DOOR_SESSION`] session).
fn opened_at_door(turn: &Value) -> bool {
    let whole = whole_text(turn);
    whole.starts_with(OPENED)
        && opened_of(&whole)
            .0
            .is_some_and(|s| s.starts_with(DOOR_SESSION))
}

/// A session as a turn names it: one line, none when empty.
fn session_named(session: Option<String>) -> Option<String> {
    session.map(|s| one_line(&s, 200)).filter(|s| !s.is_empty())
}

/// The harness's session in a hook's JSON (Claude Code's `session_id`, Antigravity's `conversationId`), if any.
fn session_of_input(text: &str) -> Option<String> {
    match serde_json::from_str::<Value>(text.trim()) {
        Ok(Value::Object(o)) => session_of(&o),
        _ => None,
    }
}

fn session_of(o: &serde_json::Map<String, Value>) -> Option<String> {
    SESSION_FIELDS
        .iter()
        .find_map(|k| o.get(*k).and_then(Value::as_str))
        .map(str::to_string)
}

/// Whether a turn opened with the message `opened` (its whole text) is of the end's own session: the same session id,
/// or, for an end and a start that name none, the same asks (`asked` whole, its words joined by one space).
fn own_turn(session: Option<&str>, asked: Option<&str>, opened: &str) -> bool {
    if !opened.starts_with(OPENED) {
        return false;
    }
    match (session, opened_of(opened)) {
        (Some(mine), (Some(theirs), their_ask)) => {
            resumed::same_session_and_ask(mine, &theirs, asked, their_ask.as_deref())
        }
        // the session of a hook start's mark that named none ([`HOOK_SESSION`]): the turn opened with no session whose
        // asks have its digest (row m3-killed-hook-start-is-closed-at-next: its killed harness's turn is closed so)
        (Some(mine), (None, Some(theirs))) => mine
            .strip_prefix(HOOK_SESSION)
            .is_some_and(|rest| rest.split('-').next() == Some(asks_digest(&theirs).as_str())),
        (None, (None, Some(theirs))) => asked == Some(theirs.as_str()),
        _ => false,
    }
}

/// What the message a start opened a turn with says of its turn: the session it names (none for a start given no
/// session) and what was asked (whole, after the line that begins `asked: `), its words joined by one space.
fn opened_of(opened: &str) -> (Option<String>, Option<String>) {
    let (head, asked) = match opened.split_once(&format!("\n{ASKED}")) {
        Some((head, asked)) => (head, Some(flat(asked))),
        None => (opened, None),
    };
    (
        head.lines()
            .find_map(|l| l.strip_prefix(SESSION))
            .map(|s| s.trim().to_string()),
        asked,
    )
}

const SEAT_START: &str = "seat start: ";
const SEAT_END: &str = "seat end: ";

/// Reject line breaks and controls before trimming, even at the ends of a name.
fn seat_name(name: &str) -> Option<&str> {
    if name.contains(char::is_control) || name.contains(['\u{2028}', '\u{2029}']) {
        return None;
    }
    let name = name.trim();
    (!name.is_empty()).then_some(name)
}

fn seat_pair(harness: Option<&str>, model: Option<&str>) -> String {
    let harness = harness.and_then(seat_name).unwrap_or("unknown");
    let model = model.and_then(seat_name).unwrap_or("unknown");
    format!("{harness} / {model}")
}

fn current_seat() -> String {
    seat_pair(
        std::env::var("ONEIRON_HARNESS").ok().as_deref(),
        std::env::var("ONEIRON_MODEL").ok().as_deref(),
    )
}

/// Keep the seat before any carried material, within the first-start read of a long opening.
fn opening_text(
    total: usize,
    recalled: &[String],
    session: Option<&str>,
    seat: &str,
    named: &str,
    asked: &str,
) -> String {
    let of = if recalled.is_empty() {
        String::new()
    } else {
        format!(" ({})", recalled.join(", "))
    };
    let bound = session
        .map(|s| format!("{SESSION}{s}\n"))
        .unwrap_or_default();
    format!("{OPENED}: {total} lines{of}\n{bound}{SEAT_START}{seat}\n{named}{ASKED}{asked}")
}

fn completion_text(mut text: String, wrote: &str, seat: &str) -> String {
    text.push_str(wrote);
    text.push('\n');
    text.push_str(SEAT_END);
    text.push_str(seat);
    text
}

/// Read only the complete line after the opening's header and optional session. A cut
/// through the pair, or a lookalike in the task of a legacy opening, tells us nothing.
fn seat_swap(message: &Value, seat: &str) -> Option<String> {
    let (_, rest) = message["text"].as_str()?.split_once('\n')?;
    let (line, rest) = rest.split_once('\n')?;
    let line = if line.starts_with(SESSION) {
        rest.split_once('\n')?.0
    } else {
        line
    };
    let old = stamped_pair(line, SEAT_START)?;
    (old != seat).then(|| format!("seat swap: {old} -> {seat}"))
}

fn stamped_pair<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let pair = line.strip_prefix(prefix)?;
    let (harness, model) = pair.split_once(" / ")?;
    seat_name(harness)?;
    seat_name(model)?;
    Some(pair)
}

/// The part of a start determined by the room page, once both lists and reader are known.
#[derive(Default)]
struct RoomRecall {
    sign: Sign,
    last_turns: Vec<Value>,
    answers: Vec<Value>,
    unkept_lines: Vec<String>,
    head: Option<Value>,
    unread: Vec<Unread>,
    parts: Vec<Part>,
    recalled: Vec<String>,
    lines: Vec<String>,
}

/// Whether a start is its session's first in the room (row m3-first-start-shows-what-was-carried), as the room's page
/// of headers tells it: a later start (or one that cannot tell: no session named), a first, or one the opening of the
/// person's newest opened turn (`turn`, read as the one turn before `after`) tells.
#[derive(Default)]
enum Sign {
    #[default]
    Later,
    First,
    Ask {
        turn: Value,
        after: Value,
    },
}

impl Sign {
    /// Only the opening selected for this author and room can announce a change of seat.
    fn first_start(
        &self,
        page: &Value,
        session: Option<&str>,
        seat: &str,
    ) -> (bool, Option<String>) {
        let turn = match self {
            Self::Later => return (false, None),
            Self::First => return (true, None),
            Self::Ask { turn, .. } => turn,
        };
        let prior = &page["turns"][0];
        let message = &prior["messages"][0];
        if prior["turn"] != *turn || !opened_by_another_session(message, session) {
            return (false, None);
        }
        (true, seat_swap(message, seat))
    }
}

/// Whether the opening message of a turn (as a cut page gives it) was told by a start of another session than
/// `session`: its `session:` line names another, or it names none and is read whole. An opening cut before that line,
/// or no opening, tells nothing (false).
fn opened_by_another_session(message: &Value, session: Option<&str>) -> bool {
    let (Some(mine), Some(text)) = (
        session,
        message["text"].as_str().filter(|t| t.starts_with(OPENED)),
    ) else {
        return false;
    };
    match opened_of(text).0 {
        Some(theirs) => theirs != mine,
        None => message["bytes"].is_null() || message["shown"] == message["bytes"],
    }
}

/// The first words of the ONE line a hook prints first when a part of what it reads was refused.
pub const PARTIAL: &str = "partial: ";

/// The code of a refusal in the door's words (`refused (<code>): <why>`); none for an error that is no refusal.
fn refusal_code(e: &str) -> Option<&str> {
    let (_, rest) = e.split_once("refused (")?;
    rest.split_once(')')
        .map(|(code, _)| code)
        .filter(|c| !c.is_empty() && !c.contains(char::is_whitespace))
}

/// A part a hook could not read: what it is, and the call's error (a refusal names its code).
struct Unread {
    part: String,
    error: String,
}

impl Unread {
    fn of(part: impl Into<String>, error: &str) -> Unread {
        Unread {
            part: part.into(),
            error: error.to_string(),
        }
    }
}

/// The ONE line a hook prints first when parts were not read: each part, the call that was refused and its code.
fn partial_line(unread: &[Unread]) -> String {
    let parts: Vec<String> = unread
        .iter()
        .map(|u| {
            let verb = u
                .error
                .split_once(": ")
                .map_or(u.error.as_str(), |(verb, _)| verb);
            match refusal_code(&u.error) {
                Some(code) => format!("{} ({verb} refused: {code})", u.part),
                None => format!("{} ({})", u.part, one_line(&u.error, 160)),
            }
        })
        .collect();
    format!(
        "{PARTIAL}not read: {}; every other part the vault gave is below",
        parts.join(", ")
    )
}

/// One line on the standard error, and exit 0: a hook never blocks its harness.
fn said(line: &str) -> ExitCode {
    eprintln!("oneiron hook: {}", line.replace('\n', " "));
    ExitCode::SUCCESS
}

fn stdin() -> String {
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    text
}

/// The words of a start's input: a hook's JSON gives its `prompt` (or `query`); a JSON with neither (a
/// `SessionStart`) gives none; anything else is the words.
fn words_of_input(text: &str) -> String {
    match serde_json::from_str::<Value>(text.trim()) {
        Ok(Value::Object(o)) => ["prompt", "query", "words"]
            .iter()
            .find_map(|k| o.get(*k).and_then(Value::as_str))
            .unwrap_or("")
            .to_string(),
        _ => text.to_string(),
    }
}

/// The distinct words of a text, in their order, lowercased. No word is left out for its length: two characters are
/// a word in Japanese.
fn all_words(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
    {
        if !word.is_empty() && !seen.contains(&word) {
            seen.push(word);
        }
    }
    seen
}

/// The words of the turn that are looked up: those that are no small word of English; when the turn has no other
/// word, all of its words, so that every turn that is not empty is looked up.
fn words_of(text: &str) -> Vec<String> {
    let all = all_words(text);
    let carrying: Vec<String> = all
        .iter()
        .filter(|w| !SMALL_WORDS.contains(&w.as_str()))
        .cloned()
        .collect();
    if carrying.is_empty() { all } else { carrying }
}

/// The terms of a text as the vault's word index cuts a note and the note search cuts its words
/// (`core_memory::index::channel_terms`: the analyzer's surface forms, stems and normalised forms and, for text
/// written without spaces, its character n-grams). ONE parse for the notes and the room's turns.
fn terms_of(text: &str) -> BTreeSet<String> {
    channel_terms(text).0.into_keys().collect()
}

/// How many of `terms` (the [`terms_of`] the words the note search is given) the text holds, cut by the same rule.
fn held_of(terms: &BTreeSet<String>, text: &str) -> usize {
    let held = terms_of(text);
    terms.iter().filter(|t| held.contains(*t)).count()
}

/// Whether the hooks kept a turn: its first message opened it at a start, or it is an end's turn of its own (what
/// was asked, then a line of what was done and said). Its harness has it; any other kept turn is the room's talk.
fn kept_by_hooks(turn: &Value) -> bool {
    let first = turn["messages"][0]["text"].as_str().unwrap_or_default();
    first.starts_with(OPENED)
        || first.starts_with(exchange::HEADER)
        || (first.starts_with(ASKED) && first.contains(&format!("\n{DONE}")))
}

fn one_line(text: &str, most: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(most) {
        Some((cut, _)) => format!("{}...", &flat[..cut]),
        None => flat,
    }
}

/// How many characters `text` has as [`one_line`] makes it one line (its whitespace made single spaces).
fn flat_chars(text: &str) -> usize {
    let (chars, words) = text
        .split_whitespace()
        .fold((0usize, 0usize), |(chars, words), word| {
            (chars + word.chars().count(), words + 1)
        });
    chars + words.saturating_sub(1)
}

/// The arguments of `memory.read_document_at` for a slice of the plan's text (row t24-start-hook-plan-bytes): from
/// the character `offset`, one more character than a start shows, at the version `at` (null: the head).
fn plan_slice(id: &Value, at: &Value, offset: u64) -> String {
    format!(
        "{{\"document\":{{\"entity\":{id},\"fork\":null}},\"at\":{at},\"offset\":{offset},\"count\":{}}}",
        PLAN_SHOWN + 1
    )
}

/// The arguments of `memory.read_document_at` for a slice of a document's text: `count` characters from the character
/// `offset`, at the version `at` (row m3-long-charter-shown-whole: the charter's slices after its first).
fn document_slice(id: &Value, at: &Value, offset: u64, count: u64) -> String {
    format!(
        "{{\"document\":{{\"entity\":{id},\"fork\":null}},\"at\":{at},\"offset\":{offset},\"count\":{count}}}"
    )
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    }
}

/// A call of a start that is told with others: its name and, for a hook with a key of its own, the key's proof for
/// it (at the Owner's side of the door there is none, and the door lends this machine's key).
struct Told {
    name: String,
    proof: Option<Value>,
}

/// A call's result (`answer`, `output`, `receipt`), or the refusal in the door's words.
fn result_of(verb: &str, answer: &Value) -> Result<Value, String> {
    answer
        .get("result")
        .cloned()
        .ok_or_else(|| answer_error(verb, answer))
}

fn take_result(verb: &str, answer: &mut Value) -> Result<Value, String> {
    answer
        .get_mut("result")
        .map(Value::take)
        .ok_or_else(|| answer_error(verb, answer))
}

fn answer_error(verb: &str, answer: &Value) -> String {
    let reason = answer.pointer("/error/message").and_then(Value::as_str);
    format!("{verb}: {}", reason.unwrap_or("the door gave no answer"))
}

/// A page of the room's turns, newest first: from the head (`after` null) or before the turn `after` names (a page's
/// `next_after`), `rows` of them (none: the room's own page size). Every page names the head.
fn newest_room_args(room: &str, after: &Value, rows: Option<usize>) -> String {
    format!(
        "{{\"room\":{},\"after\":{after},\"rows\":{},\"order\":\"NewestFirst\"}}",
        json!(room),
        json!(rows)
    )
}

/// A page of the room's `rows` newest turns as headers (`limit` 0: each message's first line, at most 60 characters
/// of it, and its whole length; no body): what a start reads of the room in its one request (row
/// t2-17-start-transfers-what-it-shows). Every page names the head.
fn newest_headers_args(room: &str, rows: usize) -> String {
    newest_cut_args(room, rows, 0)
}

/// A page of the room's `rows` newest turns, each message's body cut to `limit` bytes (0: its first line alone).
fn newest_cut_args(room: &str, rows: usize, limit: usize) -> String {
    format!(
        "{{\"room\":{},\"after\":null,\"rows\":{rows},\"order\":\"NewestFirst\",\"limit\":{limit}}}",
        json!(room)
    )
}

/// Whether a turn as a cut page gives it is whole: each message shows all of its bytes (a page that gives its turns
/// whole names no `bytes`, and a message whose text the reader is not given has neither).
fn shown_whole(turn: &Value) -> bool {
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .all(|m| m["bytes"].is_null() || m["shown"] == m["bytes"])
}

/// The text of a turn the words are looked up in: its messages but the one that opened it at a start.
fn scored_text(t: &Value) -> String {
    let text: Vec<&str> = t["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .filter(|m| !m.starts_with(OPENED))
        .collect();
    // A hook's new trailer is metadata, not words by which to rank this turn.
    let mut text = text.join(" ");
    if let Some((body, last)) = text.rsplit_once('\n')
        && stamped_pair(last, SEAT_END).is_some()
        && kept_by_hooks(t)
    {
        text.truncate(body.len());
    }
    text
}

/// A room's page read as headers in the shape of a page read whole: its `turn_headers` as its `turns`, each with
/// `turn`, `row.author` (the header's `seat`), `row.at`, the answer link, `end` and messages.
/// A page that gives its turns whole (a door that gives no headers) stands as it came.
fn headed(mut page: Value) -> Value {
    if let Some(headers) = page.get("turn_headers").and_then(Value::as_array) {
        let turns = headers
            .iter()
            .map(|h| {
                json!({
                    "turn": h["turn"], "end": h["end"], "messages": h["messages"],
                    "row": {
                        "author": h["seat"], "at": h["at"], "answers": h["answered"]["message"]
                    },
                    "answered": h["answered"]
                })
            })
            .collect();
        page["turns"] = Value::Array(turns);
    }
    page
}

/// Whether a turn's header shows the hooks kept it whatever its body holds: its first message opened it at a start.
/// An end's turn of its own (`asked: ` first) is told only by its body, so its header is no answer.
fn headed_kept_by_hooks(header: &Value) -> bool {
    header["messages"][0]["text"]
        .as_str()
        .is_some_and(|m| m.starts_with(OPENED))
}

/// The arguments of `talk.read.turn`: the turn `turn` of the room, whole.
fn turn_args(room: &str, turn: &Value) -> String {
    format!("{{\"room\":{},\"turn\":{turn}}}", json!(room))
}

const READ_TURN: &str = "talk.read.turn";

/// The arguments of `talk.turn.post`: a turn after `head`, or further messages of the person's own open turn.
fn post_args(room: &str, head: &Value, continues: &Value, text: &str, end: &str) -> String {
    parts_args(room, head, continues, &[text], end)
}

fn parts_args(
    room: &str,
    head: &Value,
    continues: &Value,
    texts: &[impl AsRef<str>],
    end: &str,
) -> String {
    let parts: Vec<_> = texts
        .iter()
        .map(|s| json!({"text": s.as_ref(), "quote": null}))
        .collect();
    json!({
        "placing": {
            "room": room, "thread": null, "head": head, "answers": null, "addressed": [],
            "once_for": null, "continues": continues, "regenerates": null, "started_session": null
        },
        "parts": parts,
        "end": end
    })
    .to_string()
}

const POST: &str = "talk.turn.post";

/// The words of a post refused for the turn it follows when another session's turn landed in the room between the
/// read of the head and the post: the shape's (no parent where the room now has turns) and the Gate's (two commits
/// made from one reading of the head, one lands). The shape rule and the Gate are right: the post is told again.
const RACED: [&str; 2] = ["talk.shape_refused", "gate.stale"];
/// How many times a post refused so is told again, the room's head read anew before each.
const POST_AGAIN: usize = 5;

/// Whether a post's raw answer is a refusal of [`RACED`].
fn raced(answer: &Value) -> bool {
    end_notice::refusal_word(answer).is_some_and(|word| RACED.contains(&word))
}

/// The pause before the `n`th post again (from 1): a few tens of milliseconds, apart for each process, never 200.
fn pause_before(n: usize) {
    let spread = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::from(d.subsec_nanos()))
        ^ u64::from(std::process::id());
    let delay = Duration::from_millis((10 * n as u64 + spread % 40).min(150));
    std::thread::sleep(Deadline::remaining().map_or(delay, |left| left.min(delay)));
}

/// A post's answer: done, or what it said instead.
fn posted_done(posted: Result<Value, String>) -> Result<Value, String> {
    match posted {
        Ok(posted) if posted["answer"] == "done" => Ok(posted),
        Ok(posted) => Err(format!(
            "{POST} answered {}, not done",
            one_line(&posted.to_string(), 300)
        )),
        Err(e) => Err(e),
    }
}

/// The notes of `notes.find`'s hits, in its order (score, then newest), save that of two hits of near rank the newer
/// comes first: a band begins at the best hit left and holds every hit whose score is within NEAR_RANK of it.
fn near_rank_newer_first(hits: &[Value]) -> Vec<&Value> {
    let score = |hit: &Value| hit["score"].as_f64().unwrap_or(0.0);
    let written = |hit: &Value| hit["note"]["written"].as_u64().unwrap_or(0);
    let mut out = Vec::with_capacity(hits.len());
    let mut at = 0;
    while at < hits.len() {
        let floor = score(&hits[at]) * (1.0 - NEAR_RANK);
        let end = hits[at..]
            .iter()
            .position(|hit| score(hit) < floor)
            .map_or(hits.len(), |n| at + n.max(1));
        let mut band: Vec<&Value> = hits[at..end].iter().collect();
        band.sort_by(|a, b| written(b).cmp(&written(a)));
        out.extend(band.into_iter().map(|hit| &hit["note"]));
        at = end;
    }
    out
}

/// When the person's turns in a room page began: the time of each turn it opened with a start (newest first or not).
fn openings_of(page: &Value, person: &Value) -> Vec<u64> {
    page["turns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| {
            t["row"]["author"] == *person
                && t["messages"][0]["text"]
                    .as_str()
                    .is_some_and(|m| m.starts_with(OPENED))
        })
        .filter_map(|t| t["row"]["at"].as_u64())
        .collect()
}

/// Whether a listed note is one the starts keep for themselves: the map of a long start ([`START_MAP_TAG`]) or a mark
/// ended with no turn ([`ENDED_NO_TURN_TAG`]). Both are the person's own notes of kind `research`, read only when asked
/// for by name, and a start lists that kind by its name ([`NEWEST_KINDS`]): it leaves them out itself. A note of any
/// other kind tagged so (a plan, a decision, a result) is one the person wrote: its tag does not leave it out.
fn kept_by_starts(note: &Value) -> bool {
    note["tags"].as_array().is_some_and(|tags| {
        let kept = |kind: &str, tag: &str| note["kind"] == kind && tags.iter().any(|t| t == tag);
        kept(START_MAP_KIND, START_MAP_TAG) || kept(ENDED_NO_TURN_KIND, ENDED_NO_TURN_TAG)
    })
}

/// Of the person's own notes of a kind (newest first), those that say where it stands now: the newest, and every
/// other written in the same turn, since the newest start that opened a turn before it. With no such start, the
/// newest alone.
fn same_turn(own: &[Value], openings: &[u64]) -> Vec<Value> {
    let written = |n: &Value| n["written"].as_u64().unwrap_or(0);
    let Some(newest) = own.first() else {
        return Vec::new();
    };
    match openings
        .iter()
        .copied()
        .filter(|at| *at <= written(newest))
        .max()
    {
        None => vec![newest.clone()],
        Some(since) => own
            .iter()
            .take_while(|n| written(n) >= since)
            .cloned()
            .collect(),
    }
}

/// The state the newest earlier try of a task left, from `tasks.tries`' answer: a line that names the try, how it
/// ended and who held it, then every line of its words as they were written, none cut. Nothing when no try that
/// ended left words.
fn left_lines(seen: &Value) -> Vec<String> {
    let tries = seen
        .pointer("/output/tries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let newest = tries
        .iter()
        .filter(|t| {
            t["ended"]["text"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty())
        })
        .max_by_key(|t| t["number"].as_u64().unwrap_or(0));
    let Some(newest) = newest else {
        return Vec::new();
    };
    let how = ended_how(&newest["ended"]["how"]);
    let text = newest["ended"]["text"].as_str().unwrap_or_default();
    let mut lines = vec![view::line(format!(
        "  the state its try {} left ({how} by {}), in full ({} lines, {} tries in all):",
        text_of(&newest["number"]),
        view::person(text_of(&newest["by"])),
        text.lines().count(),
        tries.len()
    ))];
    lines.extend(text.lines().map(|line| format!("  | {line}")));
    lines
}

/// How a try ended (`tasks.tries`' `ended.how`), in a start's words.
fn ended_how(how: &Value) -> &'static str {
    match how.as_str() {
        Some("GivenBack") => "given back",
        Some("Refused") => "refused",
        Some("SetAside") => "set aside",
        Some("Done") => "done",
        Some("Failed") => "failed",
        _ => "ended",
    }
}

/// The earlier work on a task given to the person that the starter's choice shows, from `tasks.tries`' answer (row
/// tasks-repeat-shows-result-and-check): the result kept from an earlier try ([`kept_lines`]), else the state the
/// newest earlier try left ([`left_lines`]), whole; with `history`, every ended try's words and every note left as a
/// result was set aside after it ([`history_lines`]); with `none`, nothing.
fn earlier_lines(seen: &Value, handoff: Handoff) -> Vec<String> {
    if handoff == Handoff::Nothing {
        return Vec::new();
    }
    let mut lines = kept_lines(seen).unwrap_or_else(|| left_lines(seen));
    if handoff == Handoff::History {
        lines.extend(history_lines(seen));
    }
    lines
}

/// The result kept from an earlier try of a live task repeated after `tasks.redo` or a steering reopen, from
/// `tasks.tries`' answer: the result its `prior_check` names, in full and marked set aside; the check recorded with
/// it ([`check_lines`]); and the reason whoever set it aside gave, when they gave one ([`aside_lines`]). Nothing else:
/// no later try's hand-back, no other result, no later revision's done means. `None`: no result is kept.
fn kept_lines(seen: &Value) -> Option<Vec<String>> {
    let check = seen
        .pointer("/output/prior_check")
        .filter(|check| !check.is_null())?;
    let results = seen.pointer("/output/results").and_then(Value::as_array)?;
    let kept = results
        .iter()
        .find(|entry| entry["result"] == check["result"])?;
    let (text, aside) = (text_of(&kept["text"]), &kept["set_aside"]);
    let mut lines = vec![view::line(format!(
        "  the result its try {} left (done by {} at {}), set aside by {} at {}, in full ({} lines):",
        try_number(seen, &kept["attempt"]),
        view::person(text_of(&kept["by"])),
        text_of(&kept["at"]),
        view::person(text_of(&aside["by"])),
        text_of(&aside["at"]),
        text.lines().count()
    ))];
    lines.extend(text.lines().map(|line| format!("  | {line}")));
    lines.extend(check_lines(check));
    lines.extend(aside_lines(aside));
    Some(lines)
}

/// The number of the try `attempt` names in `tasks.tries`' answer; its id, marked for its line, when the answer gives
/// no such try.
fn try_number(seen: &Value, attempt: &Value) -> String {
    let tries = seen.pointer("/output/tries").and_then(Value::as_array);
    tries
        .into_iter()
        .flatten()
        .find(|t| t["attempt"] == *attempt)
        .map_or_else(|| view::thing(text_of(attempt)), |t| text_of(&t["number"]))
}

/// The check recorded with a kept result (`prior_check`), each part only where it was recorded, never a word of one
/// that was not: the ask or the review behind it; the revision of the brief it was judged against and who judged; and
/// that revision's done means, line by line.
fn check_lines(check: &Value) -> Vec<String> {
    let (behind, judged) = (&check["behind"], &check["judged"]);
    let means: Vec<String> = check["done_means"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|means| {
            text_of(means)
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut lines: Vec<String> = Vec::new();
    lines.extend((!behind.is_null()).then(|| {
        view::line(format!(
            "  recorded with it: the ask or the review {}",
            view::thing(text_of(behind))
        ))
    }));
    lines.extend((!judged.is_null()).then(|| {
        view::line(format!(
            "  recorded with it: judged against revision {} of the brief by {}",
            text_of(&judged["brief_revision"]),
            view::person(text_of(&judged["by"]))
        ))
    }));
    lines.extend((!means.is_empty()).then(|| {
        format!(
            "  recorded with it: the done means of revision {}, in full ({} lines):",
            text_of(&judged["brief_revision"]),
            means.len()
        )
    }));
    lines.extend(means.iter().map(|line| format!("  | {line}")));
    lines
}

/// The reason whoever set a kept result aside gave with it (a redo's, a steering reopen's what is left), as that
/// person's word, line by line; nothing when none was given.
fn aside_lines(aside: &Value) -> Vec<String> {
    let words = aside["why"].as_str().unwrap_or_default();
    if words.trim().is_empty() {
        return Vec::new();
    }
    let mut lines = vec![view::line(format!(
        "  the reason given by {}, who set the result aside ({} lines):",
        view::person(text_of(&aside["by"])),
        words.lines().count()
    ))];
    lines.extend(words.lines().map(|line| format!("  reason: {line}")));
    lines
}

/// With `history` (row tasks-repeat-shows-result-and-check): every try of the task that ended with words, in the order
/// of their numbers, how it ended, who held it and when, and its words in full; then every note left as a result was
/// set aside (a redo's reason, a steering reopen's what is left), whose word it is and when. All of the same
/// `tasks.tries` answer: nothing when no try and no setting aside left words.
fn history_lines(seen: &Value) -> Vec<String> {
    let output = &seen["output"];
    let mut lines = Vec::new();
    for t in output["tries"].as_array().into_iter().flatten() {
        let text = t["ended"]["text"].as_str().unwrap_or_default();
        if !text.trim().is_empty() {
            let (how, by, at) = (
                ended_how(&t["ended"]["how"]),
                view::person(text_of(&t["by"])),
                text_of(&t["ended"]["at"]),
            );
            lines.push(view::line(format!(
                "  history: the words its try {} left ({how} by {by} at {at}), in full ({} lines):",
                text_of(&t["number"]),
                text.lines().count()
            )));
            lines.extend(text.lines().map(|line| format!("  | {line}")));
        }
    }
    for entry in output["results"].as_array().into_iter().flatten() {
        let note = entry["set_aside"]["why"].as_str().unwrap_or_default();
        if !note.trim().is_empty() {
            let (by, at) = (
                view::person(text_of(&entry["set_aside"]["by"])),
                text_of(&entry["set_aside"]["at"]),
            );
            let result = view::thing(text_of(&entry["result"]));
            let count = note.lines().count();
            lines.push(view::line(format!(
                "  history: the note {by} left as it set the result {result} aside at {at}, in full ({count} lines):"
            )));
            lines.extend(note.lines().map(|line| format!("  | {line}")));
        }
    }
    lines
}

/// The lines of an answered question (row m3-question-rows-inside): one that names the ask, the row it is about, who
/// answered and when; then the question and the answer, each whole, line by line.
fn answer_lines(question: &Value) -> Vec<String> {
    let answer = &question["answer"];
    let row = view::thing(text_of(&question["row"]));
    let row = match question["row_line"].as_str() {
        Some(line) => format!("{row} ({})", one_line(line, 200)),
        None => row,
    };
    let mut lines = vec![view::line(format!(
        "- your question {} on the row {row} is answered by {} at {}:",
        view::thing(text_of(&question["ask"])),
        view::person(text_of(&answer["by"])),
        text_of(&answer["at"])
    ))];
    lines.push("  the question, in full:".into());
    lines.extend(
        text_of(&question["question"])
            .lines()
            .map(|line| format!("  | {line}")),
    );
    lines.push("  the answer, in full:".into());
    lines.extend(
        text_of(&answer["text"])
            .lines()
            .map(|line| format!("  | {line}")),
    );
    lines
}

/// The file of a key folder that marks an answer as shown; none for an id that is not plain hex.
fn answer_file(folder: &std::path::Path, ask: &str) -> Option<PathBuf> {
    (!ask.is_empty() && ask.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| folder.join(ANSWERS_SHOWN).join(ask))
}

fn answer_shown(folder: &std::path::Path, ask: &str) -> bool {
    answer_file(folder, ask).is_some_and(|file| file.exists())
}

fn mark_answer_shown(folder: &std::path::Path, ask: &str) {
    if let Some(file) = answer_file(folder, ask) {
        let _ = std::fs::create_dir_all(folder.join(ANSWERS_SHOWN));
        let _ = std::fs::write(file, b"shown\n");
    }
}

/// The first words of the Owner's answer to a lead's ask or request (row m3-lead-sees-answers-and-knows-requests; the
/// carrier's `tools/m3/company_asks.sh answer`): ONE turn of his in the lead's room, addressed to who asked, whose first
/// line is `answer to ask <id> (<kind>): ...` or `answer to request <id> (<kind>): ...`.
pub const ANSWER_TO: &str = "answer to ";
/// What an answer answers, the word after [`ANSWER_TO`].
const ANSWERED: [&str; 2] = ["ask ", "request "];

/// Whether a turn (a header or whole) begins as an answer to an ask or a request does.
fn begins_as_answer(t: &Value) -> bool {
    t["messages"][0]["text"]
        .as_str()
        .and_then(|m| m.strip_prefix(ANSWER_TO))
        .is_some_and(|rest| ANSWERED.iter().any(|w| rest.starts_with(w)))
}

/// Of a room's turns NEWEST first, the ids of the answers to asks and requests that stand after the person's newest
/// ended turn (a turn of its harness the hooks kept, begun after them and Complete: they were shown at its start), newest
/// first; and whether that turn of the person was among them (else older turns may hold more). An answer is a Complete
/// turn of another. A turn the person posts itself in the room (an ask of its own, by `talk.turn.post`) ends no turn.
fn answers_since_ended(turns: &[Value], me: &Value) -> (Vec<Value>, bool) {
    let (ids, reach) = answers_until(turns, me, None);
    (ids, reach == Reach::Ended)
}

/// Where a walk of a room's turns, newest first, for the answers to the person stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    /// At the person's newest ended turn: no older answer is shown.
    Ended,
    /// At the turn a former read back began at ([`ROOMS_READ_BACK`]): what lies at or before it, that read found.
    Through,
    /// At neither: older turns may hold more.
    Neither,
}

/// [`answers_since_ended`], stopping also at the turn `through` (before it, which a former read back took).
fn answers_until(turns: &[Value], me: &Value, through: Option<&Value>) -> (Vec<Value>, Reach) {
    let mut ids = Vec::new();
    if me.is_null() {
        return (ids, Reach::Ended);
    }
    let kept = |t: &Value| {
        t["messages"][0]["text"].as_str().is_some_and(|m| {
            m.starts_with(OPENED) || m.starts_with(ASKED) || m.starts_with(exchange::HEADER)
        })
    };
    for t in turns {
        // The saved cursor can itself be an opening that has since completed.
        if t["row"]["author"] == *me && t["end"] == "Complete" && kept(t) {
            return (ids, Reach::Ended);
        }
        if through.is_some_and(|th| t["turn"] == *th) {
            return (ids, Reach::Through);
        }
        if linked_answers::candidate(t, me) {
            ids.push(t["turn"].clone());
        }
    }
    (ids, Reach::Neither)
}

/// The file of a key folder that keeps the commit of the host's store a start in a room read the turns carried in
/// up to (row m3-late-carried-answer-is-recalled); none for a room id that is not plain hex.
fn arrived_file(folder: &std::path::Path, room: &str) -> Option<PathBuf> {
    (!room.is_empty() && room.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| folder.join(ROOMS_ARRIVED).join(room))
}

/// The file of a key folder that keeps a room's read back; none for a room id that is not plain hex.
fn read_back_file(folder: &std::path::Path, room: &str) -> Option<PathBuf> {
    (!room.is_empty() && room.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| folder.join(ROOMS_READ_BACK).join(room))
}

/// What a former read back of `room` for the person `me` found: the turn it began at, the answers at or before it
/// (newest first) and whether it reached the person's newest ended turn. None when there is none of this person.
fn read_back_of(
    folder: &std::path::Path,
    room: &str,
    me: &Value,
) -> Option<(Value, Vec<Value>, bool)> {
    let kept: Value =
        serde_json::from_str(&std::fs::read_to_string(read_back_file(folder, room)?).ok()?).ok()?;
    // A prefix-only walk could have skipped prose replies behind its cursor.
    if kept["person"] != *me || kept["through"].is_null() || kept["linked"] != true {
        return None;
    }
    Some((
        kept["through"].clone(),
        kept["answers"].as_array()?.clone(),
        kept["ended"].as_bool()?,
    ))
}

/// Keeps what a read back of `room` found (written whole, then moved in place: two starts at once never leave half).
fn keep_read_back(
    folder: &std::path::Path,
    room: &str,
    me: &Value,
    through: &Value,
    answers: &[Value],
    ended: bool,
) {
    let Some(file) = read_back_file(folder, room) else {
        return;
    };
    let _ = std::fs::create_dir_all(folder.join(ROOMS_READ_BACK));
    let new = file.with_extension(format!("{}.new", std::process::id()));
    let text = json!({
        "person": me, "through": through, "answers": answers, "ended": ended, "linked": true
    })
    .to_string();
    if std::fs::write(&new, text).is_ok() && std::fs::rename(&new, &file).is_err() {
        let _ = std::fs::remove_file(&new);
    }
}

/// Whether a turn read whole is addressed to the person: an answer to another seat's ask or request never is.
fn addressed_to(t: &Value, me: &Value) -> bool {
    !me.is_null()
        && t["row"]["addressed_to"]
            .as_array()
            .is_some_and(|to| to.contains(me))
}

/// The block of the answers to the person's asks and requests (oldest first) followed by owed
/// job reports in descending page order: one line that names them, then each room answer with
/// its words whole, then each owed job report line.
#[cfg(test)]
fn answer_block(answers: &[Value], room: &str) -> Vec<String> {
    answer_block_with_reports(answers, Some(room), &[])
}

fn answer_block_with_reports(
    answers: &[Value],
    room: Option<&str>,
    owed_reports: &[pack_gpu_jobs::forms::ReportItem],
) -> Vec<String> {
    let total = answers.len() + owed_reports.len();
    if total == 0 {
        return Vec::new();
    }
    let mut lines = vec![format!(
        "the answers to your asks and requests ({total}), shown at each start until a turn of yours begun after the answer has ended:"
    )];
    if let Some(room) = room {
        for t in answers {
            let text = whole_text(t);
            let (what, id) = linked_answers::subject(t, &text);
            // A carried answer (talk.turn.carry_answer, q84): its turn is marked Carried, the carrier's own.
            let carried = if t["row"]["mark"].as_str() == Some("Carried") {
                " (carried, not signed by the Owner)"
            } else {
                ""
            };
            lines.push(view::line(format!(
                "- the answer to your {what} {}: turn {} in room {}, by {}{carried} at {} ({} lines):",
                view::thing(id),
                view::thing(text_of(&t["turn"])),
                view::room(room),
                view::person(text_of(&t["row"]["author"])),
                text_of(&t["row"]["at"]),
                text.lines().count()
            )));
            lines.extend(text.lines().map(|line| format!("  | {line}")));
        }
    }
    for item in owed_reports {
        lines.push(view::line(format!(
            "- job report {} order {} result {}",
            view::thing(item.report.to_hex()),
            view::thing(item.order.to_hex()),
            view::thing(item.handle.to_hex()),
        )));
    }
    lines
}

/// The line of a note found or listed: its id, its title, its kind and its writer.
fn note_line(note: &Value) -> String {
    view::line(note_words(note))
}

/// [`note_line`] as a line that says more of the note takes it, its references marked.
fn note_words(note: &Value) -> String {
    let title = one_line(&text_of(&note["title"]), 200);
    format!(
        "- note {}: \"{title}\" (a note of kind {}, written by {})",
        view::titled(text_of(&note["note"]), &title),
        text_of(&note["kind"]),
        view::person(text_of(&note["writer"]))
    )
}

/// [`note_words`] with `more` said of the note inside its last bracket.
fn note_line_with(note: &Value, more: &str) -> String {
    let words = note_words(note);
    view::line(format!(
        "{}; {more}",
        words.strip_suffix(')').unwrap_or(&words)
    ))
}

impl Hook {
    /// The params of one call; with `told`, under its name and with its proof.
    fn params(&self, verb: &str, args: &str, told: Option<&Told>) -> String {
        self.params_at(self.place.as_deref(), verb, args, told)
    }

    /// The params of one call at `place`; with `told`, under its name and with its proof.
    fn params_at(
        &self,
        place: Option<&str>,
        verb: &str,
        args: &str,
        told: Option<&Told>,
    ) -> String {
        let place = place.map(|p| format!(",\"place\":{p}")).unwrap_or_default();
        let told = told
            .map(|t| {
                format!(
                    ",\"call\":{}{}",
                    json!(t.name),
                    t.proof
                        .as_ref()
                        .map(|p| format!(",\"as\":{p}"))
                        .unwrap_or_default()
                )
            })
            .unwrap_or_default();
        let view = view::asked();
        format!(
            "{{\"verb\":{}{place}{told}{view},\"args\":{args}}}",
            json!(verb)
        )
    }

    /// Pages `gpu.report.page` without mutating report state and returns all owed (`Unread`)
    /// job reports in descending `(at, report)` page order. Silently yields empty if the pack
    /// is not installed or the caller lacks `gpu.report.page`.
    fn owed_job_reports(
        &self,
        first: Option<Result<Value, String>>,
    ) -> Vec<pack_gpu_jobs::forms::ReportItem> {
        use pack_gpu_jobs::forms::{ReportPageSeen, ReportState};

        let decode = |reply: &Value| -> Option<ReportPageSeen> {
            let raw = reply["output_raw"].as_str()?;
            let bytes = core_base::hex::decode_vec(raw)?;
            postcard::from_bytes(&bytes).ok()
        };
        let Some(Ok(mut current)) = first else {
            return Vec::new();
        };
        let mut owed = Vec::new();
        let mut seen_cursors = BTreeSet::new();
        loop {
            let Some(page) = decode(&current) else {
                break;
            };
            for item in page.items {
                if matches!(item.state, ReportState::Unread(_)) {
                    owed.push(item);
                }
            }
            let Some((at, report)) = page.next else {
                break;
            };
            if !seen_cursors.insert((at, report)) {
                break;
            }
            let Ok(args) = serde_json::to_string(&pack_gpu_jobs::forms::ReportPageAsk {
                after: Some((at, report)),
                limit: 64,
            }) else {
                break;
            };
            match self.call("gpu.report.page", &args) {
                Ok(next_page) => current = next_page,
                Err(_) => break,
            }
        }
        owed
    }

    /// One call at the door, as the hook's person: the call's result, or the refusal in the door's words.
    fn call(&self, verb: &str, args: &str) -> Result<Value, String> {
        result_of(verb, &self.call_raw(verb, args)?)
    }

    /// The Code Mode guide's lines for a seat that may run programs at its place, by the Gate's own listing: ONE read,
    /// which a keyframe start asks for where Code Mode is in force. With no listing the start stands as it is, the
    /// standard error says so, and `help {}` gives the guide.
    fn code_mode_guide(&self) -> Option<Vec<String>> {
        let listed = match self.call("pack.list_verbs", "null") {
            Ok(listed) => listed,
            Err(e) => {
                eprintln!("oneiron hook: the Code Mode guide is not shown: {e}");
                return None;
            }
        };
        let runs = |verb: &Value| verb["name"] == "codemode.execute" && verb["granted"] == true;
        let guide = code_mode_guide::lines().iter().map(|l| l.to_string());
        let may_run = listed["output"].as_array()?.iter().any(runs);
        may_run.then(|| guide.collect())
    }

    /// One call at the door at an explicit place (for reconciling a prior opening in another room).
    fn call_at(&self, place: Option<&str>, verb: &str, args: &str) -> Result<Value, String> {
        let request = self.params_at(place, verb, args, None);
        let raw = match &self.key {
            None => door::ask_raw(&self.door, "call", &request),
            Some(key) => door::call_as(&self.door, key, &request).map(|(answer, _)| answer),
        }
        .map_err(|e| format!("{verb}: {e}"))?;
        view::heard(verb, &raw);
        result_of(verb, &raw)
    }

    /// One call at the door, as the hook's person: the door's answer as it came (`result` or `error`).
    fn call_raw(&self, verb: &str, args: &str) -> Result<Value, String> {
        let request = self.params(verb, args, None);
        let answer = match &self.key {
            None => door::ask_raw(&self.door, "call", &request),
            Some(key) => door::call_as(&self.door, key, &request).map(|(answer, _)| answer),
        };
        let silent = |e: &std::io::Error| e.to_string().contains(door::PATH_SILENT);
        self.silent.set(answer.as_ref().is_err_and(silent));
        answer
            .inspect(|answer| view::heard(verb, answer))
            .map_err(|e| format!("{verb}: {e}"))
    }

    /// The room's head as it stands now: its newest page of one turn.
    fn head_now(&self, room: &str) -> Result<Value, String> {
        let page = self.call(
            "talk.read.room",
            &newest_room_args(room, &Value::Null, Some(1)),
        )?;
        Ok(page.pointer("/output/head").cloned().unwrap_or(Value::Null))
    }

    /// A new turn's post in the room, `first` its answer as the door gave it (told after the head `args_after` was
    /// made with). When it was refused because another session's turn landed in the room since the head was read
    /// ([`RACED`]), the head is read again and the post told once more after it, at most [`POST_AGAIN`] times, a
    /// short pause before each. The post's result, and the number of times it was told.
    fn post_after_head(
        &self,
        room: &str,
        first: Result<Value, String>,
        args_after: impl Fn(&Value) -> String,
    ) -> (Result<Value, String>, usize) {
        let (answer, tries) = self.post_after_head_raw(room, first, args_after);
        let posted = posted_done(answer.and_then(|answer| result_of(POST, &answer)));
        (posted, tries)
    }

    /// [`Self::post_after_head`] with the last answer as the door gave it (`result` or `error`):
    /// an end tells a refusal from an answer that never came.
    fn post_after_head_raw(
        &self,
        room: &str,
        first: Result<Value, String>,
        args_after: impl Fn(&Value) -> String,
    ) -> (Result<Value, String>, usize) {
        let mut answer = first;
        let mut tries = 1;
        while tries <= POST_AGAIN && answer.as_ref().is_ok_and(raced) {
            pause_before(tries);
            tries += 1;
            answer = self
                .head_now(room)
                .and_then(|head| self.call_raw(POST, &args_after(&head)));
        }
        (answer, tries)
    }

    /// The names of `n` calls to come and the key's proof for each: ONE request at the door for all of them (none
    /// for a hook with no key of its own).
    /// THE MAP IS READ AT THE VAULT'S DOOR (row m3-short-start-map-read-at-the-door): keeps the whole map of a start
    /// whose head is shortened in the person's ONE map note at this place ([`START_MAP_TAG`]) and gives the start as
    /// `render` shows it with the read of that note named, and its map. The note is found by a list that names its
    /// kind; none of the person's: it is made with the map (rendered first with an id of the same length, which gives
    /// the same map), else rewritten in place. One write at the door; a second only when the made note's id is of
    /// another length.
    fn keep_map(
        &self,
        whom: &Value,
        render: impl Fn(&str) -> (Vec<String>, Vec<String>),
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let read_of = |note: &Value| {
            let call = Part::document("", 0, String::new(), note, None).call;
            call.strip_prefix(READ_AGAIN).unwrap_or(&call).to_string()
        };
        let text_of_map = |map: &[String]| map.iter().map(|l| format!("{l}\n")).collect::<String>();
        let listed = self.call(
            "notes.list",
            &json!({ "kind": START_MAP_KIND, "tag": START_MAP_TAG, "about": null, "count": 4 })
                .to_string(),
        )?;
        let own = listed["output"].as_array().into_iter().flatten().find(|n| {
            !whom.is_null()
                && n["writer"] == *whom
                && n["tags"]
                    .as_array()
                    .is_some_and(|tags| tags.iter().any(|t| t == START_MAP_TAG))
        });
        let edit = |note: &Value, map: &[String]| {
            let args = json!({ "entity": note, "replace": text_of_map(map), "at": null, "source": "Observed", "written_from": [] });
            self.call(DOCUMENT_EDIT, &args.to_string()).map(|_| ())
        };
        match own {
            Some(own) => {
                let note = own["note"].clone();
                let (shown, map) = render(&read_of(&note));
                edit(&note, &map)?;
                Ok((shown, map))
            }
            None => {
                let (_, first) = render(&read_of(&json!("0".repeat(66))));
                let args = json!({
                    "kind": START_MAP_KIND, "title": START_MAP_TITLE, "text": text_of_map(&first), "tags": [START_MAP_TAG], "about": [],
                    "overrides": { "extraction": null, "level": START_MAP_LEVEL, "retention": null, "archive_after_days": null },
                    "source": "Observed", "written_from": [], "origin": null
                });
                let made = self.call(NOTE_WRITE, &args.to_string())?;
                let note = made
                    .pointer("/output/note")
                    .cloned()
                    .filter(|n| !n.is_null())
                    .ok_or_else(|| format!("{NOTE_WRITE}: no note in its answer"))?;
                let (shown, map) = render(&read_of(&note));
                if map != first {
                    edit(&note, &map)?;
                }
                Ok((shown, map))
            }
        }
    }

    fn told(&self, n: usize) -> Result<Vec<Told>, String> {
        match &self.key {
            None => Ok((0..n)
                .map(|_| Told {
                    name: door::fresh_name(),
                    proof: None,
                })
                .collect()),
            // Fresh names: their challenge needs no beat before it (row hole-hook-start-time-red-on-head).
            Some(key) => Ok(door::fresh_proofs_as(&self.door, key, n)
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|(name, proof)| Told {
                    name,
                    proof: Some(proof),
                })
                .collect()),
        }
    }

    /// What the door answered a call told with its proof, as [`Hook::call`] gives it. A call the Gate wants an act
    /// of the key signed for first is told again under its name the long way ([`door::call_as`]).
    fn answered(
        &self,
        verb: &str,
        args: &str,
        told: &Told,
        answer: Value,
    ) -> Result<Value, String> {
        let mut reply = self.answered_raw(verb, args, told, answer)?;
        take_result(verb, &mut reply)
    }

    /// What the door answered a call told with its proof, as it came (`result` or `error`), after any acts the Gate
    /// wanted signed first.
    fn answered_raw(
        &self,
        verb: &str,
        args: &str,
        told: &Told,
        answer: Value,
    ) -> Result<Value, String> {
        let answer = match &self.key {
            Some(key)
                if answer.pointer("/error/data/word").and_then(Value::as_str)
                    == Some(door::SIGN_THIS_FIRST) =>
            {
                let again = self.params(
                    verb,
                    args,
                    Some(&Told {
                        name: told.name.clone(),
                        proof: None,
                    }),
                );
                door::call_as(&self.door, key, &again)
                    .map(|(answer, _)| answer)
                    .map_err(|e| format!("{verb}: {e}"))
            }
            _ => Ok(answer),
        };
        answer.inspect(|answer| view::heard(verb, answer))
    }

    /// The turns of the room, NEWEST first, as `talk.read.room` gives them page by page from the head back (order
    /// NewestFirst; the oldest page is the one with no `next_after`), until a page holds a turn `wanted` (of the turn
    /// and the person the read was answered to) holds of: a recent turn is found on the first page however long the
    /// room is, and only a turn that is not there reads the room to its oldest page. With them, this machine's head
    /// (as the last page read names it) and that person. A page that would start again where the one before it
    /// started is an error that says where the read stopped, never a whole room.
    fn room_turns(
        &self,
        room: &str,
        wanted: impl Fn(&Value, &Value) -> bool,
    ) -> Result<(Vec<Value>, Value, Value), String> {
        let (mut turns, mut after) = (Vec::new(), Value::Null);
        // The first page is small (row m3-talk-turn-plan-flat-in-old-vault): the turn sought is the newest as a rule
        // (a start opened it), so the end reads a few turns, not a page of the room's size; the pages after it are the
        // room's size, and the turns read until the one sought, newest first, are the same.
        let mut rows = Some(ROOM_TURNS_FIRST);
        loop {
            let page = self.call(
                "talk.read.room",
                &newest_room_args(room, &after, rows.take()),
            )?;
            let person = page
                .pointer("/receipt/actor/id")
                .cloned()
                .unwrap_or(Value::Null);
            let page = page.get("output").cloned().unwrap_or(Value::Null);
            let read = page["turns"].as_array().cloned().unwrap_or_default();
            let found = read.iter().any(|t| wanted(t, &person));
            turns.extend(read);
            match &page["next_after"] {
                Value::Null => return Ok((turns, page["head"].clone(), person)),
                _ if found => return Ok((turns, page["head"].clone(), person)),
                next if *next == after => {
                    return Err(format!(
                        "talk.read.room gave the page before {after} again, after {} turns: the turns before it are not read",
                        turns.len()
                    ));
                }
                next => after = next.clone(),
            }
        }
    }

    /// The answers to the person's asks and requests since its newest ended turn, of the room's newest page `newest`
    /// (headers, newest first) and of its older pages (from `after`), read on only until a page holds the person's
    /// newest Complete turn, or the turn a former read back of this seat began at (row
    /// m3-first-start-reads-no-whole-room-back): what that read back found at or before it is taken from the key
    /// folder ([`ROOMS_READ_BACK`]), so a first start reads only the pages written since, however long the room. What
    /// it found is kept there again, from the newest turn now. A room whose newest page holds that turn of the person
    /// reads none of them (and is not called here).
    fn answers_read_back(
        &self,
        room: &str,
        newest: &[Value],
        mut after: Value,
        me: &Value,
    ) -> Result<Vec<Value>, String> {
        let folder = self.folder.as_deref();
        let former = folder.and_then(|f| read_back_of(f, room, me));
        let through = former.as_ref().map(|(through, _, _)| through);
        let (mut ids, mut reach) = answers_until(newest, me, through);
        while reach == Reach::Neither && !after.is_null() {
            let args = format!(
                "{{\"room\":{},\"after\":{after},\"rows\":{ROOM_TURNS},\"order\":\"NewestFirst\",\"limit\":0}}",
                json!(room)
            );
            let page = headed(
                self.call("talk.read.room", &args)?
                    .get("output")
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            let (more, r) = answers_until(
                page["turns"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                me,
                through,
            );
            ids.extend(more);
            reach = r;
            match &page["next_after"] {
                _ if reach != Reach::Neither => {}
                next if !next.is_null() && *next == after => {
                    return Err(format!(
                        "talk.read.room gave the page before {after} again: the turns before it are not read"
                    ));
                }
                next => after = next.clone(),
            }
        }
        let ended = match (reach, former) {
            (Reach::Through, Some((_, answers, ended))) => {
                ids.extend(answers);
                ended
            }
            (reach, _) => reach == Reach::Ended,
        };
        if let (Some(folder), Some(top)) = (
            folder,
            newest
                .first()
                .map(|t| t["turn"].clone())
                .filter(|t| !t.is_null()),
        ) {
            keep_read_back(folder, room, me, &top, &ids, ended);
        }
        Ok(ids)
    }

    /// The params of the door's `arrived` for `room`: after the commit `kept` (none: 0), proved by `told`.
    fn arrived_params(&self, room: &str, kept: Option<u64>, told: &[Told]) -> Value {
        let calls: Vec<Value> = told
            .iter()
            .filter_map(|t| Some(json!({"call": t.name, "as": t.proof.clone()?})))
            .collect();
        let place: Value = self
            .place
            .as_deref()
            .and_then(|p| serde_json::from_str(p).ok())
            .unwrap_or(Value::Null);
        json!({"room": room, "after": kept.unwrap_or(0), "place": place, "calls": calls})
    }

    /// The commit the key folder keeps for `room` ([`ROOMS_ARRIVED`]), whoever it was kept for: what a start asks
    /// `arrived` after in its line of calls (the person is known after it, and [`Hook::arrived_answers`] judges).
    fn arrived_kept(&self, room: &str) -> Option<Option<u64>> {
        let file = self.folder.as_deref().and_then(|f| arrived_file(f, room))?;
        Some(
            std::fs::read_to_string(&file)
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|kept| kept["commit"].as_u64()),
        )
    }

    /// The turns that came into `room` from another machine since this person's last start in it, as the host's
    /// store took them in (its feed by commit: the door's `arrived`, after the commit the key folder keeps in
    /// [`ROOMS_ARRIVED`]), that may be answers to the person: a turn on the room's newest page `newest` only when its
    /// header shows a possible answer; a turn not on it, by its id (it is read whole and
    /// shown only when it is an answer addressed to the person). The commit now is kept for the next start, so each
    /// comes in once. No commit kept (a first start, a missing or cut-short file): none, and the commit is kept. A
    /// feed that no longer keeps what follows the kept commit (or a host that does not answer `arrived`): none, and the
    /// room's read back ([`ROOMS_READ_BACK`]) is dropped, so the room is read back once.
    /// `asked`: what the start's line of calls was answered for `arrived` ([`Hook::arrived_params`]), when it was
    /// asked there (row hole-hook-start-time-red-on-head): no request more; a door that answered it not, the request
    /// of its own as before.
    fn arrived_answers(
        &self,
        room: &str,
        newest: &[Value],
        me: &Value,
        unread: &mut Vec<Unread>,
        asked: Option<Value>,
    ) -> Vec<Value> {
        let (Some(folder), Some(file)) = (
            self.folder.as_deref(),
            self.folder.as_deref().and_then(|f| arrived_file(f, room)),
        ) else {
            return Vec::new();
        };
        if me.is_null() {
            return Vec::new();
        }
        let kept: Option<u64> = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .filter(|kept| kept["person"] == *me)
            .and_then(|kept| kept["commit"].as_u64());
        let answer = match asked {
            Some(answer) => Ok(answer),
            None => {
                // The door names a turn only to a reader who may read it (row m3-arrived-ids-held-to-the-roster): the
                // key's proofs for the reads it makes as this person, one a turn; more turns than proofs, and the room
                // is read back. With no commit kept no turn is shown (below): the commit alone is asked, with no proof.
                let told = match (self.key.is_some() && kept.is_some())
                    .then(|| self.told(ARRIVED_PROOFS))
                    .transpose()
                {
                    Ok(told) => told.unwrap_or_default(),
                    Err(e) => {
                        unread.push(Unread::of(
                            "the turns carried into the room since your last start",
                            &e,
                        ));
                        return Vec::new();
                    }
                };
                door::ask(
                    &self.door,
                    "arrived",
                    &self.arrived_params(room, kept, &told),
                )
            }
        };
        let read = match answer {
            Ok(answer) if answer["result"].is_object() => answer["result"].clone(),
            Ok(answer) => {
                let _ = std::fs::remove_file(&file);
                if kept.is_some() {
                    unread.push(Unread::of(
                        "the turns carried into the room since your last start",
                        &text_of(&answer["error"]["message"]),
                    ));
                }
                return Vec::new();
            }
            Err(e) => {
                unread.push(Unread::of(
                    "the turns carried into the room since your last start",
                    &e.to_string(),
                ));
                return Vec::new();
            }
        };
        if let Some(commit) = read["commit"].as_u64() {
            let _ = std::fs::create_dir_all(folder.join(ROOMS_ARRIVED));
            let new = file.with_extension(format!("{}.new", std::process::id()));
            if std::fs::write(&new, json!({"person": me, "commit": commit}).to_string()).is_ok()
                && std::fs::rename(&new, &file).is_err()
            {
                let _ = std::fs::remove_file(&new);
            }
        }
        if read["kept"] == false {
            if let Some(file) = read_back_file(folder, room) {
                let _ = std::fs::remove_file(file);
            }
        }
        if kept.is_none() {
            return Vec::new();
        }
        read["turns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|id| {
                newest
                    .iter()
                    .find(|t| t["turn"] == **id)
                    .is_none_or(|t| linked_answers::candidate(t, me))
            })
            .cloned()
            .collect()
    }

    /// The turns of `room` that `turns` name (their ids), each whole as `talk.read.turn` gives it, in their order: ONE
    /// request at the door for all of them, after the one that gives the key's proofs for them (row
    /// t2-17-start-transfers-what-it-shows: a start reads whole only the turns it may show). A turn the reader is not
    /// shown is left out; none named, no request.
    fn whole_turns(&self, room: &str, turns: &[Value]) -> Result<Vec<Value>, String> {
        if turns.is_empty() {
            return Ok(Vec::new());
        }
        let args: Vec<String> = turns.iter().map(|turn| turn_args(room, turn)).collect();
        let told = self.told(args.len())?;
        let params: Vec<String> = args
            .iter()
            .zip(&told)
            .map(|(args, told)| self.params(READ_TURN, args, Some(told)))
            .collect();
        let answers =
            door::ask_calls(&self.door, &params).map_err(|e| format!("{READ_TURN}: {e}"))?;
        let mut whole = Vec::new();
        for ((args, told), answer) in args.iter().zip(&told).zip(answers) {
            let read = self.answered(READ_TURN, args, told, answer)?;
            if let Some(turn) = read.pointer("/output/turn").filter(|t| !t.is_null()) {
                whole.push(turn.clone());
            }
        }
        Ok(whole)
    }

    /// The turns of `may_show` (headers of the room's newest page) scored by `terms` on ONE page of the room's newest
    /// turns cut to [`SCORE_BYTES`] a message (row t3-09-recall-no-match): those the page gives whole, as it gives them
    /// (they are scored as they stand), and the ids of the others to read whole: a cut turn whose cut text holds one of
    /// the terms, and a turn the page does not hold (a turn posted since pushed it off). A cut turn whose cut text holds
    /// none is not read. When the page is refused, every turn is to be read whole.
    fn scored_on_a_cut_page(
        &self,
        room: &str,
        may_show: &[&Value],
        terms: &BTreeSet<String>,
    ) -> (Vec<Value>, Vec<Value>) {
        if may_show.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let page = match self.call(
            "talk.read.room",
            &newest_cut_args(room, ROOM_TURNS, SCORE_BYTES),
        ) {
            Ok(page) => headed(page.get("output").cloned().unwrap_or(Value::Null)),
            Err(_) => {
                return (
                    Vec::new(),
                    may_show.iter().map(|t| t["turn"].clone()).collect(),
                );
            }
        };
        let cut = page["turns"].as_array().cloned().unwrap_or_default();
        let (mut whole, mut to_read) = (Vec::new(), Vec::new());
        for t in may_show {
            match cut.iter().find(|c| c["turn"] == t["turn"]) {
                Some(c) if shown_whole(c) => whole.push(c.clone()),
                Some(c) if held_of(terms, &scored_text(c)) == 0 => {}
                _ => to_read.push(t["turn"].clone()),
            }
        }
        (whole, to_read)
    }

    /// One post in the room: a turn after `head`, or further messages of the person's own open turn `continues`.
    /// Told once, its answer read as an end reads it ([`EndPost`]): a refusal apart from an answer
    /// that never came.
    fn post(
        &self,
        room: &str,
        head: &Value,
        continues: &Value,
        texts: &[String],
        end: &str,
    ) -> EndPost {
        let args = parts_args(room, head, continues, texts, end);
        EndPost::from_raw(self.call_raw(POST, &args))
    }

    fn post_at(
        &self,
        place: Option<&str>,
        room: &str,
        head: &Value,
        continues: &Value,
        texts: &[String],
        end: &str,
    ) -> Result<Value, String> {
        let args = parts_args(room, head, continues, texts, end);
        posted_done(self.call_at(place, POST, &args))
    }

    /// The plan's text as a start shows it, from `read`, the first slice of it (row t24-start-hook-plan-bytes): the
    /// next slices are read, at the version the first was read at, only while what was read shows no more than
    /// [`PLAN_SHOWN`] characters and text is left (a text of long whitespace). What is shown is what the whole text
    /// shows. An answer with no `next_offset` (a door that gives the whole text) is the whole text.
    fn plan_shown(&self, id: &Value, read: &Value, unread: &mut Vec<Unread>) -> String {
        let mut text = read["text"].as_str().unwrap_or_default().to_owned();
        let mut next = read["next_offset"].as_u64();
        while let Some(offset) = next.filter(|_| flat_chars(&text) <= PLAN_SHOWN) {
            match self.call(
                "memory.read_document_at",
                &plan_slice(id, &read["version"], offset),
            ) {
                Ok(more) => {
                    text.push_str(more["output"]["text"].as_str().unwrap_or_default());
                    next = more["output"]["next_offset"]
                        .as_u64()
                        .filter(|n| *n > offset);
                }
                Err(e) => {
                    unread.push(Unread::of("the rest of the plan's text", &e));
                    return format!("{}...", one_line(&text, PLAN_SHOWN));
                }
            }
        }
        one_line(&text, PLAN_SHOWN)
    }

    /// What the plan's line says after `your newest plan`, its version marked for that line.
    fn plan_suffix(
        &self,
        id: &Value,
        answer: Result<Value, String>,
        unread: &mut Vec<Unread>,
    ) -> String {
        match answer.and_then(|a| result_of("memory.read_document_at", &a)) {
            Ok(read) => {
                let read = &read["output"];
                format!(
                    ", at its version {}): {}",
                    view::thing(text_of(&read["pin"])),
                    self.plan_shown(id, read, unread)
                )
            }
            Err(e) => {
                unread.push(Unread::of("the plan's text", &e));
                ")".into()
            }
        }
    }

    /// The charter's text as a start shows it, from `read`, its first slice (row m3-long-charter-shown-whole): the
    /// slices after it, of [`DIRECTION_SHOWN`] characters each, at the version the first was read at, to its end or to
    /// [`CHARTER_SHOWN`] characters, all in ONE request at the door after the one that gives the key's proofs for them;
    /// joined in their order, so the text is shown in order and once. With it, the character it stops at while text is
    /// left after it (`None`: the whole charter). A slice refused stops the text where it stood, and it is named among
    /// what was not read. An answer with no `next_offset` (a door that gives the whole text) is the whole text.
    fn charter_whole(
        &self,
        id: &Value,
        read: &Value,
        unread: &mut Vec<Unread>,
    ) -> (String, Option<u64>) {
        let first = read["text"].as_str().unwrap_or_default();
        let Some(mut next) = read["next_offset"].as_u64() else {
            let cut = first
                .char_indices()
                .nth(CHARTER_SHOWN as usize)
                .map(|(at, _)| at);
            return (
                first[..cut.unwrap_or(first.len())].to_owned(),
                cut.map(|_| CHARTER_SHOWN),
            );
        };
        let mut text = first.to_owned();
        let end = read["chars"]
            .as_u64()
            .unwrap_or(CHARTER_SHOWN)
            .min(CHARTER_SHOWN);
        let step = DIRECTION_SHOWN as u64;
        let args: Vec<String> = (next..end)
            .step_by(DIRECTION_SHOWN)
            .map(|at| document_slice(id, &read["version"], at, step.min(end - at)))
            .collect();
        if args.is_empty() {
            return (text, Some(next));
        }
        let verb = "memory.read_document_at";
        let answers = self.told(args.len()).and_then(|told| {
            let params: Vec<String> = args
                .iter()
                .zip(&told)
                .map(|(a, t)| self.params_at(self.place.as_deref(), verb, a, Some(t)))
                .collect();
            let answers =
                door::ask_calls(&self.door, &params).map_err(|e| format!("{verb}: {e}"))?;
            Ok(args
                .iter()
                .zip(&told)
                .zip(answers)
                .map(|((a, t), answer)| {
                    self.answered_raw(verb, a, t, answer)
                        .and_then(|answer| result_of(verb, &answer))
                })
                .collect::<Vec<_>>())
        });
        match answers {
            Ok(answers) => {
                for answer in answers {
                    match answer {
                        Ok(more) => {
                            text.push_str(more["output"]["text"].as_str().unwrap_or_default());
                            match more["output"]["next_offset"].as_u64() {
                                Some(at) => next = at,
                                None => return (text, None),
                            }
                        }
                        Err(e) => {
                            unread.push(Unread::of("the rest of the charter's text", &e));
                            return (text, Some(next));
                        }
                    }
                }
                (text, Some(next))
            }
            Err(e) => {
                unread.push(Unread::of("the rest of the charter's text", &e));
                (text, Some(next))
            }
        }
    }

    fn room_recall(
        &self,
        room: &str,
        page: Value,
        me: &Value,
        check_first: bool,
        words: &[String],
        count: usize,
        found_any: bool,
        arrived_asked: Option<Value>,
        board: Option<&mut frame::Frame>,
        cut_page: bool,
    ) -> RoomRecall {
        let mut recalled = Vec::new();
        let mut parts = Vec::new();
        let mut lines = Vec::new();
        let mut unread = Vec::new();
        let mut sign = Sign::Later;
        let mut last_turns = Vec::new();
        let mut unkept_lines = Vec::new();
        let head = Some(page["head"].clone());
        let headers = page["turns"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if check_first && !me.is_null() {
            sign = match headers
                .iter()
                .position(|t| t["row"]["author"] == *me && headed_kept_by_hooks(t))
            {
                None => Sign::First,
                Some(i) => Sign::Ask {
                    turn: headers[i]["turn"].clone(),
                    after: if i == 0 {
                        Value::Null
                    } else {
                        headers[i - 1]["turn"].clone()
                    },
                },
            };
            last_turns = headers
                .iter()
                .filter(|t| t["row"]["author"] == *me && t["end"] == "Complete")
                .take(FIRST_TURNS)
                .cloned()
                .collect();
        }
        // The person's turns whose end an end could not keep (the transcript was not read),
        // since its last Complete turn: the start tells the person so, first, whatever the
        // words.
        let mine = || {
            headers
                .iter()
                .filter(|t| !me.is_null() && t["row"]["author"] == *me)
        };
        let last_complete = mine()
            .filter(|t| t["end"] == "Complete")
            .filter_map(|t| t["row"]["at"].as_u64())
            .max();
        let not_kept: Vec<&Value> = mine()
            .filter(|t| {
                t["end"] == "Incomplete"
                    && last_complete
                        .is_none_or(|c| t["row"]["at"].as_u64().is_some_and(|at| at > c))
            })
            .filter(|t| unkept(t).is_some())
            .collect();
        // The turns whose text the words may hold: not Incomplete and, when a note holds any of
        // the words, none whose header shows the hooks kept it. No words, no turn is read.
        let terms = terms_of(&words.join(" "));
        let may_show: Vec<&Value> = headers
            .iter()
            .filter(|_| !terms.is_empty())
            .filter(|t| t["end"] != "Incomplete")
            .filter(|t| !found_any || !headed_kept_by_hooks(t))
            .collect();
        // They are scored on a page of them cut to SCORE_BYTES a message (row t3-09-recall-no-
        // match): a turn the page gives whole is scored there; a cut turn is read whole only
        // when its cut text holds one of the words. A page that could not be read leaves every
        // one of them to be read whole, as before.
        let (cut_whole, to_read) = if cut_page {
            let (whole, cut): (Vec<_>, Vec<_>) = may_show.iter().partition(|t| shown_whole(t));
            (
                whole.into_iter().map(|t: &&Value| (*t).clone()).collect(),
                cut.into_iter()
                    .filter(|t| held_of(&terms, &scored_text(t)) > 0)
                    .map(|t| t["turn"].clone())
                    .collect(),
            )
        } else {
            self.scored_on_a_cut_page(room, &may_show, &terms)
        };
        // The answers to the person's asks and requests since its newest Complete turn: from
        // their headers (link or first line), read whole with the turns above, and shown when
        // addressed to the person. Only a page that does not hold that turn of the person reads
        // on toward older turns.
        let (mut answer_ids, ended) = answers_since_ended(headers, me);
        if !ended && !page["next_after"].is_null() {
            match self.answers_read_back(room, headers, page["next_after"].clone(), me) {
                Ok(all) => answer_ids = all,
                Err(e) => unread.push(Unread::of("the answers to your asks and requests", &e)),
            }
        }
        // THE ANSWERS CARRIED IN LATE (row m3-late-carried-answer-is-recalled): an answer
        // written on another machine at a moment older than the person's newest ended turn, or
        // than the kept read back, that came in since the last start; found by its arrival,
        // shown once.
        let arrived = self.arrived_answers(room, headers, me, &mut unread, arrived_asked);
        answer_ids.extend(arrived);
        if let Some(board) = board {
            board.pending = frame::Pending::load(self, me, room, headers);
            answer_ids.extend(board.pending.ids());
        }
        linked_answers::distinct(&mut answer_ids);
        let mut ids: Vec<Value> = not_kept
            .iter()
            .map(|t| t["turn"].clone())
            .chain(to_read)
            .chain(answer_ids.iter().cloned())
            .collect();
        linked_answers::distinct(&mut ids);
        let whole = match self.whole_turns(room, &ids) {
            Ok(whole) => whole,
            Err(e) => {
                unread.push(Unread::of("the room's turns", &e));
                Vec::new()
            }
        };
        let answers = linked_answers::select(&answer_ids, &whole, me);
        let whole_of = |t: &Value| {
            whole
                .iter()
                .chain(&cut_whole)
                .find(|w| w["turn"] == t["turn"])
        };
        // Its why from the turn read whole; when that read failed, from the header (its first
        // line, cut).
        for t in not_kept {
            let t = whole_of(t).unwrap_or(t);
            if let Some(why) = unkept(t) {
                recalled.push(format!("turn {}", text_of(&t["turn"])));
                unkept_lines.push(view::line(format!(
                    "- your turn {} in room {} (at {}) is NOT Complete: \
                    its end is not kept ({}); what you did and said in it is not in the vault",
                    view::thing(text_of(&t["turn"])),
                    view::room(room),
                    text_of(&t["row"]["at"]),
                    one_line(&why, 400)
                )));
            }
        }
        let mut kept: Vec<(usize, Value, Value, String)> = may_show
            .iter()
            .filter_map(|t| whole_of(t))
            .filter(|t| t["end"] != "Incomplete")
            .filter(|t| !found_any || !kept_by_hooks(t))
            .filter(|t| !answers.iter().any(|a| a["turn"] == t["turn"]))
            .filter_map(|t| {
                let text = scored_text(t);
                let n = held_of(&terms, &text);
                (n > 0).then(|| (n, t["row"]["at"].clone(), t.clone(), text))
            })
            .collect();
        kept.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.as_u64().cmp(&a.1.as_u64())));
        let turns_at = lines.len();
        for (_, at, t, text) in kept.into_iter().take(count) {
            recalled.push(format!("turn {}", text_of(&t["turn"])));
            lines.push(view::line(format!(
                "- turn {} in room {}, kept by {} at {}: {}",
                view::thing(text_of(&t["turn"])),
                view::room(room),
                view::person(text_of(&t["row"]["author"])),
                text_of(&at),
                one_line(&text, 400)
            )));
        }
        if lines.len() > turns_at {
            let n = lines.len() - turns_at;
            parts.push(Part::of(
                &lines[turns_at],
                n,
                format!("the {n} turns of the room your words find"),
                "talk.read.room",
                &newest_room_args(room, &Value::Null, Some(ROOM_TURNS)),
                None,
            ));
            if !answers.is_empty() {
                lines.insert(turns_at, "recalled:".into());
            }
        }
        if let Some(first) = unkept_lines.first() {
            parts.push(Part::of(
                first,
                unkept_lines.len(),
                "your turns whose end is not kept".into(),
                "talk.read.room",
                &newest_room_args(room, &Value::Null, Some(ROOM_TURNS)),
                None,
            ));
        }
        RoomRecall {
            sign,
            last_turns,
            answers,
            unkept_lines,
            head,
            unread,
            parts,
            recalled,
            lines,
        }
    }

    fn start(
        &self,
        asked: &str,
        count: usize,
        session: Option<&str>,
        mark: Option<&str>,
        epoch: Option<standing::Epoch>,
        reconciled: &[resumed::ReconciledNotice],
    ) -> ExitCode {
        if exchange::sensitive(asked) {
            return self.start_failed(&format!(
                "{NOT_KEPT_WHOLE}: the prompt contains private material"
            ));
        }
        let words: Vec<String> = words_of(asked).into_iter().take(WORDS).collect();
        if !words.is_empty() && self.place.is_none() {
            return self.start_failed(&format!(
                "no place: give --place <json> or set {PLACE_VAR} (it is what `id` prints)"
            ));
        }
        // The recall is ONE request at the door, whatever the vault holds: the notes' own search for all of the turn's
        // words (the vault's word index ranks them: a note that holds more of the words, or rarer ones, comes first),
        // the place's newest plans (the person's own newest is the recall's first line), one page of the room's
        // newest turns as headers, and the person's open asks. Before it, one request gives the key's proofs for these calls, for
        // the read of the plan's text and for the post that opens the turn; those two are the third and last.
        let slots = count.saturating_mul(2);
        // The room is read and the turn opened in it whenever the start has words OR names its session: a harness's
        // `SessionStart` gives a session and no prompt, and its turn is opened all the same (an end of that session
        // finds it). A start with neither opens no turn, for no end could tell that turn as its own.
        let read_room = self.room.as_deref();
        let room = read_room.filter(|_| !words.is_empty() || session.is_some());
        // Each call under a label of its own (the newest of two kinds are two lists), its verb and its arguments.
        let list_of = |kind: &str| {
            format!(
                "{{\"kind\":{},\"tag\":null,\"about\":null,\"count\":{PLANS}}}",
                json!(kind)
            )
        };
        let mut calls: Vec<(&str, &str, String)> = Vec::new();
        let find_args = stream::find_args(&words.join(" "), count);
        // A named start can isolate optional reads after learning the rank budget.
        // A sessionless start must share the batch, including the original bare count.
        let shared = session.is_none() && !words.is_empty();
        if shared {
            calls.push(("notes.find", "notes.find", find_args.clone()));
        }
        if self.place.is_some() {
            calls.push((PLAN_KIND, "notes.list", list_of(PLAN_KIND)));
            for kind in NEWEST_KINDS {
                calls.push((kind, "notes.list", list_of(kind)));
            }
        }
        if let Some(read_room) = read_room {
            let args = if shared {
                newest_cut_args(read_room, ROOM_TURNS, SCORE_BYTES)
            } else {
                newest_headers_args(read_room, ROOM_TURNS)
            };
            calls.push(("talk.read.room", "talk.read.room", args));
        }
        calls.push(("checkin.open_asks", "checkin.open_asks", "null".into()));
        // THE DIRECTION AT THE TABLE (row m3-look-cycle-inside): with a table, its direction note, the newest note there
        // tagged `direction`, read at the table's place in the same request; its text in the last one.
        if self.table.is_some() {
            calls.push((
                DIRECTION_TAG,
                "notes.list",
                format!(
                    "{{\"kind\":null,\"tag\":{},\"about\":null,\"count\":4}}",
                    json!(DIRECTION_TAG)
                ),
            ));
        }
        // Read the charter metadata, policy, and owed job reports with the recall.
        if self.place.is_some() {
            calls.extend(standing::calls());
            calls.extend(stream::calls());
            calls.push((
                "gpu.report.page",
                "gpu.report.page",
                r#"{"after":null,"limit":64}"#.into(),
            ));
        }
        // THE FIRST START OF A SESSION: one name more, for the read of the person's newest opened turn, when the start
        // names a session and reads the room.
        let sign_slot = calls.len()
            + 2
            + 3 * usize::from(self.table.is_some())
            + usize::from(self.place.is_some());
        // THE OPENING NAMES WHAT WAS CARRIED (row m3-opening-names-what-was-carried): a start of a named session in a
        // room that the key folder does not note as opened there before may be its session's first: it reads what was
        // carried in its last request (the names of those reads come with these) and opens its turn after it, so the
        // opening names what the start showed. A start the folder notes so is a later one and reads no sign.
        let opened = match (self.folder.as_deref(), session, room) {
            (Some(folder), Some(session), Some(room)) => Some(opened_before(folder, session, room)),
            _ => None,
        };
        let maybe_first = opened == Some(false);
        let carried_slot = sign_slot + 1;
        // THE CARRIED ASKS FROM OUTSIDE THE VAULT (row m3-opening-names-carried-outside-asks): one name more, for the read
        // of the room's oldest turns in the same last request, after the reads of what was carried.
        let outside_slot = carried_slot + 2 + FIRST_TURNS;
        // THE ARRIVED IN THE SAME LINE (row hole-hook-start-time-red-on-head): what came into the room from another
        // machine since the last start is asked in this line of calls, its proofs with theirs, so a start is three
        // lines at the door: the challenge, the calls and the last request.
        let arrived_kept = room.and_then(|room| self.arrived_kept(room));
        let arrived_n = if self.key.is_some() && arrived_kept.flatten().is_some() {
            ARRIVED_PROOFS
        } else {
            0
        };
        let told_n = sign_slot
            + usize::from(room.is_some() && session.is_some())
            + if maybe_first { 3 + FIRST_TURNS } else { 0 };
        let told_n = if session.is_some() {
            told_n.max(outside_slot + 1)
        } else {
            told_n
        };
        let mut told = match self.told(told_n + arrived_n) {
            Ok(told) => told,
            Err(e) => return self.start_failed(&e),
        };
        let arrived_told = told.split_off(told_n);
        let arrived_args = match (room, arrived_kept) {
            (Some(room), Some(kept)) => Some(self.arrived_params(room, kept, &arrived_told)),
            _ => None,
        };
        let params: Vec<String> = calls
            .iter()
            .zip(&told)
            .map(|((label, verb, args), told)| {
                self.params_at(
                    if *label == DIRECTION_TAG {
                        self.table.as_deref()
                    } else {
                        self.place.as_deref()
                    },
                    verb,
                    args,
                    Some(told),
                )
            })
            .collect();
        let reading = Instant::now();
        let reply = door::ask_calls_with(&self.door, &params, arrived_args.as_ref());
        let (answers, arrived_asked) = match reply {
            Ok(answers) => answers,
            Err(e) => return self.start_failed(&e.to_string()),
        };
        let mut answered: BTreeMap<&str, Result<Value, String>> = calls
            .iter()
            .zip(&told)
            .zip(answers)
            .map(|(((label, verb, args), told), answer)| {
                (*label, self.answered(verb, args, told, answer))
            })
            .collect();
        let elapsed = reading.elapsed();
        self.initial_limit.take();
        let mut board = stream::Policy::read(self, &answered, count)
            .map(|policy| frame::Frame::new(policy, &answered));
        let _limit = board.as_ref().map(|b| Deadline::enter(b.policy.deadline));
        let notice = self.notice.take();
        if board.is_none() {
            if let Some(line) = &notice {
                println!("{line}");
            }
            self.say_last_end();
            if !shared && !words.is_empty() {
                answered.insert("notes.find", self.call("notes.find", &find_args));
            }
        }
        // Every read refused (a key the door does not take, a vault that answers nothing): the start fails as ever, one
        // line on the standard error. One read refused, or some: the parts the vault gave, and the ONE line first.
        let reads = || {
            calls
                .iter()
                .filter(|(_, verb, _)| !matches!(*verb, "setting.read" | "pack.list_catalogue"))
                .map(|(label, ..)| &answered[label])
        };
        if let Some(Err(first)) = reads().next()
            && reads().all(Result::is_err)
            && !answered.get("notes.find").is_some_and(Result::is_ok)
        {
            return self.start_failed(first);
        }
        let mut unread: Vec<Unread> = Vec::new();
        // The parts a door call reads again, for the head of a start a harness may cut.
        let mut parts: Vec<Part> = Vec::new();
        let (read_told, post_told) = (&told[calls.len()], &told[calls.len() + 1]);
        let mut person = Value::Null;
        // The room's newest page, read in the same request: its head (for the post) and the person's turns in it.
        let room_read = read_room.and_then(|_| answered.remove("talk.read.room"));
        // The person the room's page was answered to (a start whose notes are not read still knows its own turns).
        let room_actor = room_read
            .as_ref()
            .and_then(|p| p.as_ref().ok())
            .and_then(|p| p.pointer("/receipt/actor/id").cloned())
            .unwrap_or(Value::Null);
        let room_page = room_read.map(|page| {
            page.map(|mut p| headed(p.get_mut("output").map(Value::take).unwrap_or_default()))
        });
        if let Some(b) = &mut board {
            if let Some(line) = notice {
                b.add(Unit::new("notice", "ended", &[line], String::new()));
            }
            if let Some(line) = self.folder.as_deref().and_then(late_end::marked) {
                b.add(Unit::new("notice", END_NOT_KEPT, &[line], String::new()));
            }
            if shared {
                b.batch = Some(stream::Batch {
                    elapsed,
                    notes: answered.remove("notes.find"),
                    page: room_page.as_ref().and_then(|r| r.as_ref().ok()).cloned(),
                });
            }
        }
        // The person's own notes of a kind, newest first, as `notes.list` gives the place's newest of it.
        let mut own_of = |kind: &str, person: &mut Value| -> Vec<Value> {
            match answered.remove(kind) {
                None => Vec::new(),
                Some(Err(e)) => {
                    unread.push(Unread::of(format!("your notes of kind {kind}"), &e));
                    Vec::new()
                }
                Some(Ok(listed)) => {
                    if person.is_null() {
                        *person = listed
                            .pointer("/receipt/actor/id")
                            .cloned()
                            .unwrap_or(Value::Null);
                    }
                    listed["output"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|n| !standing::tagged(n) && !kept_by_starts(n))
                        .filter(|n| {
                            !person.is_null() && n["writer"] == *person && n["kind"] == kind
                        })
                        .cloned()
                        .collect()
                }
            }
        };
        let plans = own_of(PLAN_KIND, &mut person);
        let handover = Handover::of(&plans);
        let carried = handover.as_ref().map(Handover::note);
        let carrying = board.is_some() && session.is_some();
        let plan = plans
            .iter()
            .find(|p| !carrying || Some(*p) != carried)
            .cloned();
        // After the plan, where the person stands, whatever the words: of each kind its own newest note, and with it
        // every other note of the kind it wrote in the same turn of its room (since the start that opened that turn).
        let mut standing: Vec<(&str, Value)> = Vec::new();
        for kind in NEWEST_KINDS {
            let own = own_of(kind, &mut person);
            if person.is_null() {
                continue;
            }
            let openings = room_page
                .as_ref()
                .and_then(|p| p.as_ref().ok())
                .map(|p| openings_of(p, &person))
                .unwrap_or_default();
            standing.extend(
                same_turn(&own, &openings)
                    .into_iter()
                    .map(|note| (kind, note)),
            );
        }
        let plan_id = plan.as_ref().map(|p| p["note"].clone());
        let mut shown: Vec<Value> = plan_id.iter().cloned().collect();
        let mut lines = Vec::new();
        let mut recalled: Vec<String> = plan_id
            .iter()
            .map(|id| format!("note {}", text_of(id)))
            .collect();
        // THE PROJECTS (row m3-move-in-takes-every-folder-shape): a company moved in with nested project folders has each
        // project's handover or plan as its own note of kind plan, tagged `project` and the project's name. Whatever the
        // words, a line a project names its newest such note, after the person's newest plan.
        let mut named: Vec<String> = Vec::new();
        // EVERY PART HAS ITS READ (row m3-cut-start-every-part-has-a-read): each block of the recall is a part of the
        // head with the ONE call that gives its lines again, the call the start read them by.
        let projects_at = lines.len();
        for note in &plans {
            if carrying && Some(note) == carried {
                continue;
            }
            let tags: Vec<&str> = note["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let Some(name) = tags
                .iter()
                .find(|t| **t != PROJECT_TAG)
                .filter(|_| tags.contains(&PROJECT_TAG))
            else {
                continue;
            };
            if named.iter().any(|n| n == name) {
                continue;
            }
            // The person's newest plan, shown already, is its project's newest too: no older one takes its place.
            named.push(name.to_string());
            if plan_id.as_ref() == Some(&note["note"]) {
                continue;
            }
            shown.push(note["note"].clone());
            recalled.push(format!("note {}", text_of(&note["note"])));
            let words = note_words(note);
            lines.push(view::line(format!(
                "- project {name}: {}",
                words.trim_start_matches("- ")
            )));
            if let Some(b) = &mut board {
                b.add(Unit::note("project", note, &lines[lines.len() - 1..]));
            }
        }
        if lines.len() > projects_at {
            parts.push(Part::of(
                &lines[projects_at],
                lines.len() - projects_at,
                format!("the plans of your {} projects", lines.len() - projects_at),
                "notes.list",
                &list_of(PLAN_KIND),
                None,
            ));
        }
        for kind in NEWEST_KINDS {
            let kind_at = lines.len();
            for (_, note) in standing.iter().filter(|(k, _)| *k == kind) {
                shown.push(note["note"].clone());
                recalled.push(format!("note {}", text_of(&note["note"])));
                lines.push(note_line_with(note, &format!("your newest {kind})")));
                if let Some(b) = &mut board {
                    b.add(Unit::note(kind, note, &lines[lines.len() - 1..]));
                }
            }
            if lines.len() > kind_at {
                parts.push(Part::of(
                    &lines[kind_at],
                    lines.len() - kind_at,
                    format!("your newest notes of kind {kind}"),
                    "notes.list",
                    &list_of(kind),
                    None,
                ));
            }
        }
        // The notes the words find take the slots left; of two of near rank the newer comes first; none stands twice.
        let mut found_any = false;
        match answered.remove("notes.find") {
            None => {}
            Some(Err(e)) => unread.push(Unread::of("the notes the words find", &e)),
            Some(Ok(found)) => {
                if person.is_null() {
                    person = found
                        .pointer("/receipt/actor/id")
                        .cloned()
                        .unwrap_or(Value::Null);
                }
                let notes = found["output"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let mut hits = near_rank_newer_first(notes);
                hits.retain(|n| !standing::tagged(n));
                found_any = !hits.is_empty();
                let left = slots.saturating_sub(shown.len());
                let found_at = lines.len();
                for note in hits
                    .into_iter()
                    .filter(|n| !shown.contains(&n["note"]))
                    .take(left)
                {
                    recalled.push(format!("note {}", text_of(&note["note"])));
                    lines.push(note_line(note));
                }
                if lines.len() > found_at {
                    parts.push(Part::of(
                        &lines[found_at],
                        lines.len() - found_at,
                        "the notes your words find".into(),
                        "notes.find",
                        &find_args,
                        None,
                    ));
                }
            }
        }
        // The room's newest page: its head, for the post; its kept turns whose text holds the most of the words (cut
        // as the note search cuts them), the newest first. A turn the hooks kept only when no note holds any of the
        // words (the person has those in its harness and pages them); the room's talk whatever the notes hold.
        let me = if person.is_null() {
            &room_actor
        } else {
            &person
        };
        let turns = match read_room.zip(room_page) {
            Some((room, Ok(page))) => self.room_recall(
                room,
                page,
                me,
                session.is_some() && opened != Some(true),
                if board.is_some() { &[] } else { &words },
                count,
                found_any,
                arrived_asked,
                board.as_mut(),
                shared,
            ),
            Some((_, Err(e))) => {
                unread.push(Unread::of("the room's turns", &e));
                RoomRecall::default()
            }
            None => RoomRecall::default(),
        };
        lines.extend(turns.lines);
        recalled.extend(turns.recalled);
        parts.extend(turns.parts);
        unread.extend(turns.unread);
        let RoomRecall {
            head,
            sign,
            last_turns,
            answers,
            mut unkept_lines,
            ..
        } = turns;
        resumed::merge_reconciled(
            reconciled,
            room,
            &mut unkept_lines,
            &mut recalled,
            &mut parts,
        );
        // Owed job reports from `gpu.report.page` (non-mutating, descending page order, reachable beyond wake cursor).
        let owed_reports = self.owed_job_reports(answered.remove("gpu.report.page"));
        // The answers' block, and the turns/reports it shows among what the opening names as recalled.
        if let Some(b) = &mut board {
            b.answers(&answers, read_room);
            if !owed_reports.is_empty() {
                let reports = answer_block_with_reports(&[], None, &owed_reports);
                let refs = owed_reports
                    .iter()
                    .map(|r| format!("report {}", r.report.to_hex()))
                    .collect();
                let read = r#"gpu.report.page {"after":null,"limit":64}"#;
                b.add(Unit::new("reports", "owed", &reports, read.into()).with_refs(refs));
            }
            if !unkept_lines.is_empty() {
                let call = read_room
                    .map(|room| {
                        format!(
                            "talk.read.room {}",
                            newest_room_args(room, &Value::Null, Some(ROOM_TURNS))
                        )
                    })
                    .unwrap_or_default();
                let ids = recalled
                    .iter()
                    .filter(|s| s.starts_with("turn "))
                    .cloned()
                    .collect();
                b.add(Unit::new("notice", "unkept", &unkept_lines, call).with_refs(ids));
            }
        }
        let answer_lines_shown = answer_block_with_reports(&answers, read_room, &owed_reports);
        if let Some(first) = answer_lines_shown.first() {
            let (verb, args) = match (read_room, answers.is_empty()) {
                (Some(r), false) => (
                    "talk.read.room",
                    newest_room_args(r, &Value::Null, Some(ROOM_TURNS)),
                ),
                _ => ("gpu.report.page", r#"{"after":null,"limit":64}"#.into()),
            };
            parts.push(Part::of(
                first,
                answer_lines_shown.len(),
                "the answers to your asks and requests".into(),
                verb,
                &args,
                None,
            ));
        }
        recalled.extend(
            answers
                .iter()
                .map(|t| format!("turn {}", text_of(&t["turn"]))),
        );
        recalled.extend(
            owed_reports
                .iter()
                .map(|item| format!("report {}", item.report.to_hex())),
        );
        // The person's open asks, each as the vault gives it (the person they were answered to: the tasks given to it).
        let mut asker = Value::Null;
        match answered
            .remove("checkin.open_asks")
            .unwrap_or_else(|| Err("checkin.open_asks: not asked".into()))
        {
            Ok(asks) => {
                if asker.is_null() {
                    asker = asks
                        .pointer("/receipt/actor/id")
                        .cloned()
                        .unwrap_or(Value::Null);
                }
                let asks_at = lines.len();
                for ask in asks["output"].as_array().into_iter().flatten() {
                    lines.push(view::line(format!(
                        "- open ask {} ({}), asked by {}, on rung {}; checkin.answer takes it with the effect {}",
                        view::thing(text_of(&ask["ask"])),
                        text_of(&ask["class"]),
                        view::person(text_of(&ask["asker"])),
                        text_of(&ask["rung"]),
                        view::thing(text_of(&ask["effect"]))
                    )));
                    if let Some(b) = &mut board {
                        b.add(
                            Unit::new(
                                "ask",
                                &text_of(&ask["ask"]),
                                &lines[lines.len() - 1..],
                                "checkin.open_asks null".into(),
                            )
                            .state(ask),
                        );
                    }
                }
                if lines.len() > asks_at {
                    let n = lines.len() - asks_at;
                    parts.push(Part::of(
                        &lines[asks_at],
                        n,
                        format!("your {n} open asks"),
                        "checkin.open_asks",
                        "null",
                        None,
                    ));
                }
            }
            Err(e) => unread.push(Unread::of("your open asks", &e)),
        }
        // The direction note at the table: the newest note there tagged `direction`.
        let direction: Option<Value> = match answered.remove(DIRECTION_TAG) {
            None => None,
            Some(Err(e)) => {
                unread.push(Unread::of("the direction at the table", &e));
                None
            }
            Some(Ok(listed)) => listed["output"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|n| !standing::tagged(n))
                .find(|n| {
                    n["tags"]
                        .as_array()
                        .is_some_and(|tags| tags.iter().any(|t| t == DIRECTION_TAG))
                })
                .cloned(),
        };
        let generation = session
            .zip(self.folder.as_ref())
            .filter(|_| epoch.is_some())
            .map(|(id, folder)| {
                let file = folder
                    .join("start-epochs")
                    .join(core_base::hex::encode(id.as_bytes()));
                std::fs::read_to_string(file).unwrap_or_default()
            });
        let first_start = epoch.as_ref().map(|e| e.first_start(self));
        let mut charter = standing::select(self, &answered, epoch, &mut recalled);
        let charter_id = charter
            .as_ref()
            .and_then(|_| recalled.last())
            .and_then(|s| s.strip_prefix("note "))
            .map(str::to_owned);
        let total = lines.len()
            + unkept_lines.len()
            + usize::from(plan.is_some())
            + usize::from(charter.is_some())
            + answers.len()
            + owed_reports.len();
        // The third request: the plan's text as it reads now, with its pin, and the post that opens the turn in the
        // room (what was recalled for it, by id, and what was asked).
        let mut late = Vec::new();
        let mut read_args = plan.as_ref().map(|note| {
            let pin = if board.is_some() {
                &note["version"]
            } else {
                &Value::Null
            };
            plan_slice(&note["note"], pin, 0)
        });
        // Rebuild the same opening with what was carried, keeping the asks whole both times.
        let seat = current_seat();
        let opening_text =
            |named: &str| opening_text(total, &recalled, session, &seat, named, asked);
        let mut opening = match (room.filter(|_| board.is_none()), head.clone()) {
            (Some(room), Some(head)) => Some((room, head, opening_text(""))),
            _ => None,
        };
        let post = opening
            .as_ref()
            .map(|(room, head, text)| post_args(room, head, &Value::Null, text, "Incomplete"));
        // THE OPENING NAMES WHAT WAS CARRIED: a start that may be its session's first reads what was carried in this
        // request, and opens its turn after it, in one request of its own.
        // NO QUERY IS NO NO-MATCH (row door-start-no-query-shows-old-turns): a first start carries the person's last
        // turns when a handover was carried for it, or when it names no query at all (the door's start for a session
        // no hook started, a hook start with no words): there are no words to recall by. A start whose words match
        // nothing shows no earlier turn (TEAM3-09).
        let kept_turns: &[Value] = if handover.is_some() || asked.trim().is_empty() {
            &last_turns
        } else {
            &[]
        };
        let to_carry: Vec<Value> = if maybe_first && !matches!(sign, Sign::Later) {
            carried_turns(room, kept_turns, &recalled)
        } else {
            Vec::new()
        };
        let carry_calls: Vec<(&str, String)> = if carrying {
            handover
                .as_ref()
                .and_then(Handover::text)
                .iter()
                .map(|n| {
                    (
                        "memory.read_document_at",
                        document_slice(&n["note"], &n["version"], 0, DIRECTION_SHOWN as u64),
                    )
                })
                .collect()
        } else if board.is_none() && maybe_first && !matches!(sign, Sign::Later) {
            carried_calls(room, handover.as_ref(), &to_carry)
        } else {
            Vec::new()
        };
        // The tasks given to the person at the table, read with them once the person is known.
        let whom = [&person, &room_actor, &asker]
            .into_iter()
            .find(|p| !p.is_null())
            .cloned()
            .unwrap_or(Value::Null);
        let given_args = match (&self.table, told.get(calls.len() + 2)) {
            (Some(_), Some(_)) if !whom.is_null() => Some(format!(
                "{{\"asked\":{whom},\"origin\":null,\"role\":null,\"live_only\":false,\"count\":{GIVEN},\"after\":null}}"
            )),
            _ => None,
        };
        let given_told = told.get(calls.len() + 2);
        // The person's questions at the table and their answers (row m3-question-rows-inside), in the same request.
        let questions_told = told.get(calls.len() + 3);
        let questions_args = match (&self.table, questions_told) {
            (Some(_), Some(_)) if !whom.is_null() => {
                Some(json!({ "asker": whom, "open_only": false }).to_string())
            }
            _ => None,
        };
        // The direction note's text, whole, at the table's place (row m3-look-cycle-inside), in the same request.
        let direction_told = told.get(calls.len() + 4);
        let charter_told = told.get(calls.len() + 2 + 3 * usize::from(self.table.is_some()));
        let mut charter_args = charter.as_ref().and_then(standing::Charter::first_slice);
        // Even without a post, read the sessionless charter in one batch.
        if shared
            && board.is_some()
            && let Some(args) = &mut charter_args
        {
            let mut slice: Value = serde_json::from_str(args).expect("a charter document slice");
            slice["count"] = json!(CHARTER_SHOWN);
            *args = slice.to_string();
        }
        // Only a room opening can carry reads after fitting. Under a tight cap,
        // fit the actual text before committing to any optional recall IDs.
        let can_batch = shared && room.is_some() && head.is_some();
        if can_batch
            && let (Some(b), Some(told), Some(id)) = (&mut board, charter_told, &charter_id)
            && b.policy.bytes >= CHARTER_SHOWN as usize * 4 + 32_768
            && let Some(args) = charter_args.take()
        {
            let read = format!("memory.read_document_at {args}");
            let lines = [view::line(format!(
                "- the charter at this place{}: {}",
                view::aside(&**id),
                view::call(&*read)
            ))];
            b.add(Unit::new("charter", id, &lines, read).with_refs(vec![format!("note {id}")]));
            late.push(frame::Late {
                group: "charter",
                args,
                told,
                charter: charter.take(),
            });
        }
        // If the charter already needs a pre-read, fit the plan beside its
        // actual size in that same request, not against the entire byte cap.
        if can_batch
            && charter_args.is_none()
            && board.as_ref().is_some_and(|b| b.policy.bytes >= 16_384)
            && let Some(args) = read_args.take()
        {
            late.push(frame::Late {
                group: "plan",
                args,
                told: read_told,
                charter: None,
            });
        }
        let direction_args = direction.as_ref().map(|note| format!("{{\"document\":{{\"entity\":{},\"fork\":null}},\"at\":null,\"offset\":0,\"count\":{DIRECTION_SHOWN}}}", note["note"]));
        // THE FIRST START OF A SESSION: the person's newest opened turn, its messages cut, read FIRST in the last request
        // (before this start's own post): one turn, before the one newer than it on the page.
        let sign_args = match (&sign, room) {
            (Sign::Ask { after, .. }, Some(room)) => Some(format!(
                "{{\"room\":{},\"after\":{after},\"rows\":1,\"order\":\"NewestFirst\",\"limit\":{SCORE_BYTES}}}",
                json!(room)
            )),
            _ => None,
        };
        let sign_told = told.get(sign_slot);
        let mut last: Vec<(&str, &str, &String, &Told, Option<&str>)> = sign_args
            .iter()
            .zip(sign_told)
            .map(|(a, t)| (FIRST_SIGN, "talk.read.room", a, t, self.place.as_deref()))
            .chain(read_args.iter().map(|a| {
                (
                    "memory.read_document_at",
                    "memory.read_document_at",
                    a,
                    read_told,
                    self.place.as_deref(),
                )
            }))
            .chain(
                post.iter()
                    .filter(|_| !maybe_first)
                    .map(|a| (POST, POST, a, post_told, self.place.as_deref())),
            )
            .chain(
                given_args
                    .iter()
                    .zip(given_told)
                    .map(|(a, t)| (GIVEN_VERB, GIVEN_VERB, a, t, self.table.as_deref())),
            )
            .chain(
                questions_args
                    .iter()
                    .zip(questions_told)
                    .map(|(a, t)| (QUESTIONS_VERB, QUESTIONS_VERB, a, t, self.table.as_deref())),
            )
            .chain(direction_args.iter().zip(direction_told).map(|(a, t)| {
                (
                    DIRECTION_READ,
                    "memory.read_document_at",
                    a,
                    t,
                    self.table.as_deref(),
                )
            }))
            .chain(charter_args.iter().zip(charter_told).map(|(a, t)| {
                (
                    CHARTER_READ,
                    "memory.read_document_at",
                    a,
                    t,
                    self.place.as_deref(),
                )
            }))
            .collect();
        let carried_from = last.len();
        last.extend(
            carry_calls
                .iter()
                .zip(told.get(carried_slot..).unwrap_or_default())
                .map(|((verb, args), t)| (CARRIED_READ, *verb, args, t, self.place.as_deref())),
        );
        // THE CARRIED ASKS FROM OUTSIDE THE VAULT: the room's oldest turns, cut, last in the same request (no request more).
        let outside_args = match (
            room,
            carrying || (maybe_first && !matches!(sign, Sign::Later)),
        ) {
            (Some(room), true) => Some(format!(
                "{{\"room\":{},\"after\":null,\"rows\":{READ_ROOM_ROWS},\"order\":\"OldestFirst\",\"limit\":{OUTSIDE_CUT}}}",
                json!(room)
            )),
            _ => None,
        };
        let outside_read = outside_args
            .as_ref()
            .zip(told.get(outside_slot))
            .map(|(args, t)| ("talk.read.room", args, t));
        if let Some((verb, args, t)) = outside_read {
            last.push((OUTSIDE_READ, verb, args, t, self.place.as_deref()));
        }
        let mut last_answers: BTreeMap<&str, Result<Value, String>> = BTreeMap::new();
        let mut carried_answers: Vec<Result<Value, String>> = Vec::new();
        let mut outside_answer: Option<Result<Value, String>> = None;
        if !last.is_empty() {
            let params: Vec<String> = last
                .iter()
                .map(|(_, verb, args, told, at)| self.params_at(*at, verb, args, Some(told)))
                .collect();
            let mut all: Vec<(&str, &str, Result<Value, String>)> =
                match door::ask_calls(&self.door, &params) {
                    Ok(answers) => last
                        .iter()
                        .zip(answers)
                        .map(|((label, verb, args, told, _), answer)| {
                            (*label, *verb, self.answered_raw(verb, args, told, answer))
                        })
                        .collect(),
                    Err(e) => last
                        .iter()
                        .map(|(label, verb, ..)| (*label, *verb, Err(format!("{verb}: {e}"))))
                        .collect(),
                };
            if outside_read.is_some()
                && let Some((_, verb, answer)) = all.pop()
            {
                outside_answer = Some(answer.and_then(|mut a| take_result(verb, &mut a)));
            }
            carried_answers = all
                .split_off(carried_from.min(all.len()))
                .into_iter()
                .map(|(_, verb, answer)| answer.and_then(|mut a| take_result(verb, &mut a)))
                .collect();
            last_answers = all
                .into_iter()
                .map(|(label, _, answer)| (label, answer))
                .collect();
        }
        // Reuse the first-session read from before the post. A refused read gives no sign.
        let sign_page = last_answers
            .remove(FIRST_SIGN)
            .and_then(Result::ok)
            .and_then(|mut answer| take_result("talk.read.room", &mut answer).ok())
            .map(|read| headed(read["output"].clone()))
            .unwrap_or_default();
        let (first, swap) = sign.first_start(&sign_page, session, &seat);
        if let Some(plan) = &plan {
            let now = last_answers
                .remove("memory.read_document_at")
                .map(|answer| self.plan_suffix(&plan["note"], answer, &mut unread))
                .unwrap_or_else(|| ")".into());
            let line = note_line_with(plan, &format!("your newest plan{now}"));
            // The plan's list gives its id, title, kind and writer again.
            let plan_note = view::thing(text_of(&plan["note"]));
            let what = view::line(format!("your newest plan, note {plan_note}"));
            parts.push(Part::of(
                &line,
                1,
                what,
                "notes.list",
                &list_of(PLAN_KIND),
                None,
            ));
            if let Some(b) = &mut board {
                b.add(Unit::note("plan", plan, std::slice::from_ref(&line)));
            }
            lines.insert(0, line);
        }
        // THE DIRECTION AT THE TABLE (row m3-look-cycle-inside): one line that names the note, who wrote it and who last
        // rewrote it, then its text whole, line by line.
        if let Some(note) = &direction {
            match last_answers
                .remove(DIRECTION_READ)
                .map(|read| read.and_then(|read| result_of("memory.read_document_at", &read)))
            {
                Some(Ok(read)) => {
                    let read = read.get("output").cloned().unwrap_or(Value::Null);
                    let text = text_of(&read["text"]);
                    let more = read["next_offset"].as_u64().map(|at| format!("; more of it from character {at}, which memory.read_document_at reads")).unwrap_or_default();
                    let first = view::line(format!(
                        "- the direction at the table, note {} at its version {}, written by {}, rewritten last by {} ({} lines{more}):",
                        view::thing(text_of(&note["note"])),
                        view::thing(text_of(&read["pin"])),
                        view::person(text_of(&note["writer"])),
                        view::person(text_of(&note["editor"])),
                        text.lines().count()
                    ));
                    let what = view::line(format!(
                        "the direction at the table, note {}",
                        view::thing(text_of(&note["note"]))
                    ));
                    let table = self.table.as_deref();
                    let count = 1 + text.lines().count();
                    parts.push(Part::document(&first, count, what, &note["note"], table));
                    let start = lines.len();
                    lines.push(first);
                    lines.extend(text.lines().map(|line| format!("  | {line}")));
                    if let Some(b) = &mut board {
                        if !b.reserved.contains(&text_of(&note["note"])) {
                            b.add(Unit::note(DIRECTION_TAG, note, &lines[start..]));
                        }
                    }
                }
                Some(Err(e)) => {
                    if let Some(b) = &mut board {
                        b.complete.remove(DIRECTION_TAG);
                    }
                    unread.push(Unread::of("the direction's text", &e));
                }
                None => {}
            }
        }
        let charter_at = lines.len();
        let delivery = charter.and_then(|page| {
            page.render(
                self,
                last_answers.remove(CHARTER_READ),
                &mut unread,
                &mut lines,
                &mut parts,
            )
        });
        if let (Some(b), Some(id), Some(part)) = (&mut board, &charter_id, parts.last())
            && lines.len() > charter_at
        {
            let read = part.call.trim_start_matches(READ_AGAIN).to_owned();
            b.add(
                Unit::new("charter", id, &lines[charter_at..], read)
                    .with_refs(vec![format!("note {id}")]),
            );
        }
        // The tasks given to the person by name at the table, each with its state and its line.
        let mut given: Vec<(Value, String)> = Vec::new();
        match last_answers
            .remove(GIVEN_VERB)
            .map(|listed| listed.and_then(|listed| result_of(GIVEN_VERB, &listed)))
        {
            Some(Ok(listed)) => {
                if let Some(b) = &mut board
                    && listed["output"]["tasks"].is_array()
                    && listed["output"]["more"] == false
                    && listed["output"]["next"].is_null()
                    && listed["output"]["unreadable"] == 0
                {
                    b.complete.insert("task");
                }
                for seen in listed
                    .pointer("/output/tasks")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    // A page's item is the task as it is seen, or a pair of a number and it.
                    let task = seen.as_array().and_then(|pair| pair.last()).unwrap_or(seen);
                    if task["assignee"] == whom && task["role"] != "Ask" {
                        // A task closed by another's hand while your try stands (row m3-table-close-is-closed-in-the-vault):
                        // closed, by whom and why (its closing result with no try), not its bare state.
                        let state = text_of(&task["state"]).to_lowercase();
                        let closed = task["result"].as_object().filter(|result| {
                            ["done", "failed", "cancelled"].contains(&state.as_str())
                                && result.get("attempt").is_none_or(Value::is_null)
                        });
                        let state = match closed {
                            Some(result) => format!(
                                "closed ({state}) by {}, why: {}",
                                view::person(text_of(&result["by"])),
                                one_line(&text_of(&result["text"]), 400)
                            ),
                            None if state == "cancelled" => "closed (cancelled)".to_string(),
                            None => state,
                        };
                        let line = view::line(format!(
                            "- task {} given to you by name at the table, {state}: {}",
                            view::thing(text_of(&task["task"])),
                            one_line(&text_of(&task["line"]), 200)
                        ));
                        given.push((task["task"].clone(), line));
                    }
                }
            }
            Some(Err(e)) => unread.push(Unread::of("the tasks given to you", &e)),
            None => {}
        }
        // THE STATE AN EARLIER TRY LEFT (row m3-handover-to-next-seat): a builder that ends mid-row writes its state on
        // the row as it gives it back; the next seat that takes the row reads that state here, whole, under the task.
        let left = if given.is_empty() {
            Vec::new()
        } else {
            self.earlier_work(&given, &mut unread)
        };
        // The tasks' lines are parts read again by the list of them; the state a try left under one, by its tries.
        let tasks_part = |lines: &[String], from: usize| {
            let n = lines.len() - from;
            (n > 0).then(|| {
                Part::of(
                    &lines[from],
                    n,
                    format!("{n} tasks given to you at the table"),
                    GIVEN_VERB,
                    given_args.as_deref().unwrap_or("null"),
                    self.table.as_deref(),
                )
            })
        };
        let mut run_at = lines.len();
        for ((task, line), left) in given.into_iter().zip(left) {
            // A closed task's line says why already: the try the close set aside left nothing of its own.
            let start = lines.len();
            let closed = line.contains(" given to you by name at the table, closed (");
            lines.push(line);
            if !closed && !left.is_empty() {
                parts.extend(tasks_part(&lines, run_at));
                let left_at = lines.len();
                lines.extend(left);
                let what = view::line(format!(
                    "the state an earlier try left on task {}",
                    view::thing(text_of(&task))
                ));
                let (count, args) = (lines.len() - left_at, json!({ "task": task }).to_string());
                let table = self.table.as_deref();
                parts.push(Part::of(
                    &lines[left_at],
                    count,
                    what,
                    TRIES_VERB,
                    &args,
                    table,
                ));
                run_at = lines.len();
            }
            if let Some(b) = &mut board {
                let read = format!("{GIVEN_VERB} {}", given_args.as_deref().unwrap_or("null"));
                b.add(Unit::new("task", &text_of(&task), &lines[start..], read).state(&task));
            }
        }
        parts.extend(tasks_part(&lines, run_at));
        // THE ANSWERS TO THE PERSON'S QUESTIONS (row m3-question-rows-inside): a question the person asked on a row at
        // the table that the steering one answered is shown here, the question and the answer in full, once: the key
        // folder keeps a mark of each answer shown.
        match last_answers
            .remove(QUESTIONS_VERB)
            .map(|read| read.and_then(|read| result_of(QUESTIONS_VERB, &read)))
        {
            Some(Ok(read)) => {
                let questions_at = lines.len();
                for question in read
                    .pointer("/output/questions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let ask = text_of(&question["ask"]);
                    if question["answer"].is_null()
                        || question["asker"] != whom
                        || self
                            .folder
                            .as_deref()
                            .is_some_and(|folder| answer_shown(folder, &ask))
                    {
                        continue;
                    }
                    let block = answer_lines(question);
                    if let Some(b) = &mut board {
                        let read = format!(
                            "{QUESTIONS_VERB} {}",
                            questions_args.as_deref().unwrap_or("null")
                        );
                        b.add(Unit::new("question", &ask, &block, read));
                    } else if let Some(folder) = self.folder.as_deref() {
                        mark_answer_shown(folder, &ask);
                    }
                    lines.extend(block);
                }
                if lines.len() > questions_at {
                    parts.push(Part::of(
                        &lines[questions_at],
                        lines.len() - questions_at,
                        "the answers to your questions at the table".into(),
                        QUESTIONS_VERB,
                        questions_args.as_deref().unwrap_or("null"),
                        self.table.as_deref(),
                    ));
                }
            }
            Some(Err(e)) => unread.push(Unread::of("the answers to your questions", &e)),
            None => {}
        }
        // THE FIRST START OF A SESSION: what was carried for the person, after its newest plan, whatever the words.
        if let Some(mut b) = board {
            if let Some(line) = swap {
                b.add(Unit::new("notice", "swap", &[line], String::new()));
            }
            if let Some(Handover::Named(note)) = handover.as_ref().filter(|_| carrying) {
                let (part, named) = Handover::line(note);
                b.add(
                    Unit::note("handover", note, &[part.first])
                        .carried(named)
                        .once(),
                );
            }
            if let (Some(Handover::Whole(note)), Some(read)) = (&handover, carried_answers.pop()) {
                match read {
                    Ok(value) => {
                        let data = &value["output"];
                        let (text, stopped) = self.charter_whole(&note["note"], data, &mut unread);
                        let id = text_of(&note["note"]);
                        let title = one_line(&text_of(&note["title"]), 200);
                        let mut block = vec![view::line(format!(
                            "- note {}: {title} (the handover carried for you, at its version {}):",
                            view::titled(&*id, &title),
                            view::thing(text_of(&data["pin"]))
                        ))];
                        block.extend(text.lines().map(|line| format!("  | {line}")));
                        if let Some(at) = stopped {
                            let rest = json!({ "document": { "entity": id, "fork": null }, "at": data["version"], "offset": at });
                            let read = view::call(format!("memory.read_document_at {rest}"));
                            block.push(view::line(format!("- the rest: {read}")));
                        }
                        let named = format!(
                            "the handover {title} (note {id}, {} lines)",
                            text.lines().count()
                        );
                        b.add(Unit::note("handover", note, &block).carried(named));
                    }
                    Err(e) => {
                        b.complete.remove("handover");
                        b.reserved.insert(text_of(&note["note"]));
                        unread.push(Unread::of("the handover carried for you", &e));
                    }
                }
            }
            match (outside_answer, room) {
                (Some(Ok(read)), Some(room)) => {
                    let page = headed(read["output"].clone());
                    b.outside(room, &page);
                }
                (Some(Err(e)), _) => unread.push(Unread::of(
                    "the asks and letters carried from outside the vault",
                    &e,
                )),
                _ => {}
            }
            return b.finish(
                self, session, mark, room, head, asked, &words, &whom, post_told, unread, delivery,
                generation, late,
            );
        }
        let carried_at = unkept_lines.len() + usize::from(plan.is_some());
        lines.splice(0..0, unkept_lines);
        let mut outside_lines: Vec<String> = Vec::new();
        if let (true, Some(session)) = (first, session) {
            let (carried, mut named) = if maybe_first {
                self.carried_shown(
                    room,
                    session,
                    &whom,
                    handover.as_ref(),
                    &recalled,
                    carried_answers,
                    &mut unread,
                    &mut parts,
                )
            } else {
                self.carried_lines(
                    room,
                    session,
                    &whom,
                    handover.as_ref(),
                    kept_turns,
                    &recalled,
                    &mut unread,
                    &mut parts,
                )
            };
            lines.splice(carried_at..carried_at, carried);
            // THE CARRIED ASKS FROM OUTSIDE THE VAULT: their block, before the recall, and one part more the opening names.
            match (outside_answer, room) {
                (Some(Ok(read)), Some(room)) => {
                    if let Some((block, part, call)) = outside_block(
                        room,
                        &headed(read.get("output").cloned().unwrap_or(Value::Null)),
                    ) {
                        parts.push(Part {
                            first: block[0].clone(),
                            lines: block.len(),
                            name: "the asks and letters carried from outside the vault".into(),
                            call: format!("{READ_AGAIN}{call}"),
                        });
                        named = Some(match named {
                            Some(named) => format!("{named}; {part}"),
                            None => format!("{CARRIED_SHOWN}{part}"),
                        });
                        outside_lines = block;
                    }
                }
                (Some(Err(e)), _) => unread.push(Unread::of(
                    "the asks and letters carried from outside the vault",
                    &e,
                )),
                _ => {}
            }
            // THE OPENING NAMES WHAT WAS CARRIED: the opening, not posted yet, names each carried part the start shows.
            if let (Some(named), Some((_, _, text))) =
                (named.filter(|_| maybe_first), opening.as_mut())
            {
                *text = opening_text(&format!("{named}\n"));
            }
        }
        // THE CODE MODE GUIDE (row code-mode-guide-at-the-start-and-in-verbs): with no Board there is no frame to tell a
        // keyframe by, so the key folder notes the session's first start and its first after a compaction. The guide
        // stands first under the recall's head, which counts its lines: a start the door cuts still shows it.
        let mut noted: Vec<_> = delivery.into_iter().collect();
        if stream::active(&answered, "codemode")
            && !first_start.as_ref().is_some_and(standing::Stamp::noted)
        {
            if let Some(guide) = self.code_mode_guide() {
                parts.push(Part {
                    first: guide[0].clone(),
                    lines: guide.len(),
                    name: code_mode_guide::NAME.into(),
                    call: guide_call(),
                });
                lines.splice(0..0, guide);
            }
            noted.extend(first_start);
        }
        // The ONE line that says the picture is partial comes first, before every part the vault gave.
        let mut out: Vec<String> = Vec::new();
        if !unread.is_empty() {
            out.push(partial_line(&unread));
        }
        out.extend(swap);
        // THE CARRIED ASKS FROM OUTSIDE THE VAULT: first after that line (and the head of a long start): what a harness
        // that cuts the start at its first 2,000 characters still shows.
        out.extend(outside_lines);
        // THE ANSWERS TO THE PERSON'S ASKS AND REQUESTS (row m3-lead-sees-answers-and-knows-requests): a block of its own,
        // before the recall; none, no line.
        out.extend(answer_lines_shown);
        if !lines.is_empty() {
            let who = match &person {
                Value::Null => String::new(),
                person => format!(" for {}", view::person(text_of(person))),
            };
            out.push(view::line(format!(
                "the vault recalls{who} ({} lines):",
                lines.len()
            )));
            out.extend(lines);
        }
        // A START A HARNESS CUTS (row m3-start-cut-by-a-harness-still-whole): a long one names its length and its parts.
        // EVERY PART HAS ITS READ (row m3-cut-start-every-part-has-a-read): a head shortened to stand inside what a
        // harness shows leaves the whole map in the key folder, where the kit's own tool prints it.
        // THE MAP IS READ AT THE VAULT'S DOOR (row m3-short-start-map-read-at-the-door): the whole map is kept in the
        // vault, in the person's ONE map note at its place, and the shortened head names its read; the key folder's
        // copy stays as the quick way.
        let shown = out.iter().map(String::as_str);
        let read_by = parts.iter().flat_map(|p| [&*p.name, &*p.call]);
        self.read_names(shown.chain(read_by));
        let partial = !unread.is_empty();
        let quick = format!("{MAP_TOOL} {{}}");
        let (mut shown_lines, mut map) = with_map(out.clone(), &parts, partial, &quick);
        if !map.is_empty() && self.place.is_some() {
            match self.keep_map(&whom, |call| with_map(out.clone(), &parts, partial, call)) {
                Ok((shown, kept)) => (shown_lines, map) = (shown, kept),
                Err(e) => eprintln!(
                    "oneiron hook: the whole map of this start is not kept in the vault, the head names the key folder's copy: {e}"
                ),
            }
        }
        if let Some(folder) = self.folder.as_deref().filter(|_| !map.is_empty()) {
            let text: String = map.iter().map(|l| format!("{l}\n")).collect();
            if let Err(e) = std::fs::write(folder.join(START_MAP), text) {
                eprintln!(
                    "oneiron hook: the whole map of this start is not left in the key folder: {e}"
                );
            }
        }
        if let Err(e) = standing::emit(&shown_lines, noted) {
            return said(&format!("the start was not written: {e}"));
        }
        // Another session of the key may have opened its turn in the room since the head was read (a builder and its
        // helper start together): the post is told again after the head as it stands then.
        // A start that may be its session's first opens its turn now, in one request of its own, its opening naming what
        // was carried and shown; the key folder then notes the room, so a later start of the session posts as before.
        let posted_now = match (&opening, maybe_first) {
            (Some((room, head, text)), true) => {
                let args = post_args(room, head, &Value::Null, text, "Incomplete");
                Some(
                    match door::ask_calls(&self.door, &[self.params(POST, &args, Some(post_told))])
                    {
                        Ok(answers) => answers
                            .into_iter()
                            .next()
                            .ok_or_else(|| format!("{POST}: no answer"))
                            .and_then(|answer| self.answered_raw(POST, &args, post_told, answer)),
                        Err(e) => Err(format!("{POST}: {e}")),
                    },
                )
            }
            _ => None,
        };
        let first = posted_now.or_else(|| last_answers.remove(POST));
        resumed::finish_opening(self, session, mark, room, asked, &opening, first);
        ExitCode::SUCCESS
    }

    /// The notes the person wrote at the place since `at`, oldest first, as the line an end adds: `wrote: <kind>
    /// <note>, ...`; nothing when there is none (or the notes are not read). A note written before `at` whose text
    /// the person revised in place since (row turn-names-plan: its newest version is theirs, from `at` on) is one of
    /// them, at the moment of that version. Row t29-turn-end-notes-since-start: the list asked for is bounded to the
    /// notes whose newest version is from `at` on (`since`), so the door gives those and not the place's history.
    /// For each task given to the person (its id, in `given`'s order): the lines of the state the newest earlier try
    /// left on it (row m3-handover-to-next-seat), none when no earlier try left words. An earlier try is one that
    /// ended (given back, refused, set aside or with a result) while the task lives on; its words are the text its
    /// holder left at that end (`tasks.tries`). The state is shown whole, line by line, as it was written: a seat that
    /// ended mid-row wrote there what is done, what runs, what to check next, the files, its branch and newest commit.
    /// Of a task repeated after a redo or a reopen, the result kept from an earlier try stands in its place, as the
    /// starter's choice shows it ([`earlier_lines`], row tasks-repeat-shows-result-and-check).
    /// Two requests at the door, only when tasks are given: the proofs for the reads and the reads of every try.
    fn left_by_earlier_tries(
        &self,
        given: &[(Value, String)],
        unread: &mut Vec<Unread>,
    ) -> Vec<Vec<String>> {
        let args: Vec<String> = given
            .iter()
            .map(|(task, _)| json!({ "task": task }).to_string())
            .collect();
        let read = self.told(args.len()).and_then(|told| {
            let params: Vec<String> = args
                .iter()
                .zip(&told)
                .map(|(a, t)| self.params_at(self.table.as_deref(), TRIES_VERB, a, Some(t)))
                .collect();
            let answers =
                door::ask_calls(&self.door, &params).map_err(|e| format!("{TRIES_VERB}: {e}"))?;
            Ok(args
                .iter()
                .zip(&told)
                .zip(answers)
                .map(|((a, t), answer)| self.answered(TRIES_VERB, a, t, answer))
                .collect::<Vec<_>>())
        });
        let answers = match read {
            Ok(answers) => answers,
            Err(e) => {
                unread.push(Unread::of("the state earlier tries left", &e));
                return vec![Vec::new(); given.len()];
            }
        };
        answers
            .into_iter()
            .map(|answer| match answer {
                Ok(seen) => earlier_lines(&seen, self.handoff),
                Err(e) => {
                    unread.push(Unread::of("the state earlier tries left", &e));
                    Vec::new()
                }
            })
            .collect()
    }

    /// For each task given to the person (its id, in `given`'s order): the lines of the earlier work on it that the
    /// starter's choice shows ([`earlier_lines`], row tasks-repeat-shows-result-and-check). With `none` there are none,
    /// and nothing is read at the door for them.
    fn earlier_work(
        &self,
        given: &[(Value, String)],
        unread: &mut Vec<Unread>,
    ) -> Vec<Vec<String>> {
        match self.handoff {
            Handoff::Nothing => vec![Vec::new(); given.len()],
            Handoff::Result | Handoff::History => self.left_by_earlier_tries(given, unread),
        }
    }

    /// THE FIRST START OF A SESSION (row m3-first-start-shows-what-was-carried): the lines of what was carried for
    /// `person`, ONE request at the door after the one that gives the key's proofs: the newest handover carried for it
    /// (`handover`, its own newest plan titled [`CARRIED`]) whole, as the charter is shown, or its ONE line when a newer
    /// plan of the person's own stands over it ([`Handover`]); the titles of its carried
    /// memory notes, each with the one call that reads it; its last Complete turns of the room's page (`turns`, newest
    /// first, at most [`FIRST_TURNS`]) read whole, shown oldest first. A note or turn the recall already shows
    /// (`recalled`) is not shown twice. A memory list refused says nothing (a place with no kind `memory`); the
    /// handover's text or a turn refused is named among what was not read. Nothing carried: no line.
    #[allow(clippy::too_many_arguments)]
    fn carried_lines(
        &self,
        room: Option<&str>,
        session: &str,
        person: &Value,
        handover: Option<&Handover>,
        turns: &[Value],
        recalled: &[String],
        unread: &mut Vec<Unread>,
        parts: &mut Vec<Part>,
    ) -> (Vec<String>, Option<String>) {
        if person.is_null() {
            return (Vec::new(), None);
        }
        let turns = carried_turns(room, turns, recalled);
        let calls = carried_calls(room, handover, &turns);
        let answered = self.told(calls.len()).and_then(|told| {
            let params: Vec<String> = calls
                .iter()
                .zip(&told)
                .map(|((verb, args), t)| self.params(verb, args, Some(t)))
                .collect();
            let answers = door::ask_calls(&self.door, &params).map_err(|e| e.to_string())?;
            Ok(calls
                .iter()
                .zip(&told)
                .zip(answers)
                .map(|(((verb, args), t), answer)| self.answered(verb, args, t, answer))
                .collect::<Vec<_>>())
        });
        match answered {
            Ok(answered) => self.carried_shown(
                room, session, person, handover, recalled, answered, unread, parts,
            ),
            Err(e) => {
                unread.push(Unread::of("what was carried for you", &e));
                (Vec::new(), None)
            }
        }
    }

    /// The lines of what was carried for `person` from the answers to [`carried_calls`] (in their order), and the ONE
    /// line the opening names them by (row m3-opening-names-what-was-carried): each carried part the lines show, with
    /// its count, after [`CARRIED_SHOWN`]: the handover by its title, the memory notes and the kept turns, each by its
    /// ids. A part not shown (refused, or none) is not named, and a handover given in one line is named as that; nothing
    /// shown, no line.
    #[allow(clippy::too_many_arguments)]
    fn carried_shown(
        &self,
        room: Option<&str>,
        session: &str,
        person: &Value,
        handover: Option<&Handover>,
        recalled: &[String],
        answered: Vec<Result<Value, String>>,
        unread: &mut Vec<Unread>,
        parts: &mut Vec<Part>,
    ) -> (Vec<String>, Option<String>) {
        if person.is_null() {
            return (Vec::new(), None);
        }
        let room_id = room.unwrap_or_default();
        let mut answered = answered.into_iter();
        let mut lines = Vec::new();
        let mut named: Vec<String> = Vec::new();
        let memory: Vec<Value> = match answered.next() {
            Some(Ok(listed)) => listed["output"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|n| !standing::tagged(n))
                .filter(|n| {
                    n["writer"] == *person
                        && n["kind"] == MEMORY_KIND
                        && n["title"].as_str().is_some_and(|t| t.starts_with(CARRIED))
                })
                .filter(|n| !recalled.contains(&format!("note {}", text_of(&n["note"]))))
                .cloned()
                .collect(),
            _ => Vec::new(),
        };
        if let Some(Handover::Named(note)) = handover {
            let (part, name) = Handover::line(note);
            named.push(name);
            lines.push(part.first.clone());
            parts.push(part);
        }
        if let Some(Handover::Whole(note)) = handover {
            match answered.next() {
                Some(Ok(read)) => {
                    let read = read.get("output").cloned().unwrap_or(Value::Null);
                    let (text, stopped) = self.charter_whole(&note["note"], &read, unread);
                    let title = one_line(&text_of(&note["title"]), 200);
                    let first = view::line(format!(
                        "- note {}: \"{title}\" (the handover carried for you, at its version {}, {} lines; a note of kind {}, written by {}):",
                        view::titled(text_of(&note["note"]), &title),
                        view::thing(text_of(&read["pin"])),
                        text.lines().count(),
                        text_of(&note["kind"]),
                        view::person(text_of(&note["writer"]))
                    ));
                    named.push(format!(
                        "the handover \"{}\" (note {}, {} lines)",
                        one_line(&text_of(&note["title"]), 200),
                        text_of(&note["note"]),
                        text.lines().count()
                    ));
                    let what = view::line(format!(
                        "the handover carried for you, note {}",
                        view::thing(text_of(&note["note"]))
                    ));
                    let count = 1 + text.lines().count() + usize::from(stopped.is_some());
                    parts.push(Part::document(&first, count, what, &note["note"], None));
                    lines.push(first);
                    lines.extend(text.lines().map(|line| format!("  | {line}")));
                    if let Some(at) = stopped {
                        let rest = json!({ "document": { "entity": note["note"], "fork": null }, "at": read["version"], "offset": at });
                        lines.push(view::line(format!(
                            "- the handover is shown to its first {at} of {} characters; the rest: {}",
                            text_of(&read["chars"]),
                            view::call(format!("memory.read_document_at {rest}"))
                        )));
                    }
                }
                Some(Err(e)) => unread.push(Unread::of("the handover carried for you", &e)),
                None => {}
            }
        }
        let memory_at = lines.len();
        for note in &memory {
            let title = one_line(&text_of(&note["title"]), 200);
            let read = json!({ "note": note["note"] });
            lines.push(view::line(format!(
                "- note {}: \"{title}\" (a memory carried for you, written by {}; {} reads it whole)",
                view::titled(text_of(&note["note"]), &title),
                view::person(text_of(&note["writer"])),
                view::call(format!("notes.brief.view {read}"))
            )));
        }
        if !memory.is_empty() {
            named.push(format!(
                "{} memory notes ({})",
                memory.len(),
                memory
                    .iter()
                    .map(|n| text_of(&n["note"]))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let mut kept = Vec::new();
        let mut kept_ids = Vec::new();
        for answer in answered {
            match answer {
                Ok(read) => {
                    if let Some(t) = read.pointer("/output/turn").filter(|t| !t.is_null()) {
                        kept_ids.push(text_of(&t["turn"]));
                        kept.push(view::line(format!(
                            "- turn {} in room {}, kept by {} at {}, before this session: {}",
                            view::thing(text_of(&t["turn"])),
                            view::room(room_id),
                            view::person(text_of(&t["row"]["author"])),
                            text_of(&t["row"]["at"]),
                            one_line(&scored_text(t), 400)
                        )));
                    }
                }
                Err(e) => unread.push(Unread::of("your last turns", &e)),
            }
        }
        if !kept_ids.is_empty() {
            kept_ids.reverse();
            named.push(format!(
                "{} kept turns ({})",
                kept_ids.len(),
                kept_ids.join(", ")
            ));
        }
        // The carried memory notes are one part, read again by the one list of them (each line names its own read too);
        // the last turns one part, read again by the room's newest page of them.
        if let Some(first) = lines.get(memory_at) {
            let call = format!(
                "{READ_AGAIN}notes.list {{\"kind\":{},\"tag\":null,\"about\":null,\"count\":{MEMORY_LISTED}}}",
                json!(MEMORY_KIND)
            );
            parts.push(Part {
                first: first.clone(),
                lines: memory.len(),
                name: format!("the {} memory notes carried for you", memory.len()),
                call,
            });
        }
        if let Some(first) = kept.last() {
            let call = format!(
                "{READ_AGAIN}talk.read.room {}",
                newest_room_args(room_id, &Value::Null, Some(FIRST_TURNS))
            );
            parts.push(Part {
                first: first.clone(),
                lines: kept.len(),
                name: format!("your last {} turns before this session", kept.len()),
                call,
            });
        }
        lines.extend(kept.into_iter().rev());
        if lines.is_empty() {
            return (lines, None);
        }
        lines.insert(0, format!("- the first start of session {session} in this room: what was carried for you, once, whatever the task says (a later start of the session recalls by its words):"));
        let named = (!named.is_empty()).then(|| format!("{CARRIED_SHOWN}{}", named.join("; ")));
        (lines, named)
    }

    fn wrote_since(
        &self,
        person: &Value,
        at: &Value,
        session: Option<&str>,
        took: &[String],
    ) -> String {
        let asked = json!({"kind": null, "tag": null, "about": null, "count": null, "order": "edited", "since": at.as_u64()});
        let Ok(listed) = self.call("notes.list", &asked.to_string()) else {
            return String::new();
        };
        let since = |moment: &Value| moment.as_u64() >= at.as_u64();
        // A note another session of the key wrote is that session's, however near in time; a session that noted its
        // own writes books those alone.
        let bookable = bookable_taking(self.folder.as_deref(), session, took);
        let mut wrote: Vec<(u64, String)> = listed["output"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| {
                let moment = if &n["editor"] == person && since(&n["edited"]) {
                    &n["edited"]
                } else if &n["writer"] == person && since(&n["written"]) {
                    &n["written"]
                } else {
                    return None;
                };
                if !bookable.books(&text_of(&n["note"])) {
                    return None;
                }
                Some((
                    moment.as_u64().unwrap_or(0),
                    format!("{} {}", text_of(&n["kind"]), text_of(&n["note"])),
                ))
            })
            .collect();
        wrote.sort();
        match wrote.is_empty() {
            true => String::new(),
            false => format!(
                "\n{WROTE}{}",
                wrote
                    .into_iter()
                    .map(|(_, n)| n)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    /// THE END WITHOUT A START BOOKS ITS WRITES (row hole-end-without-start-books-its-writes): the `wrote:` line of an
    /// end that keeps a turn of its own, having found no open turn of its own in the room (`turns`, the whole room it
    /// read): the notes its session noted ([`noted_without_turn`]) that no turn of the room names yet, each once,
    /// oldest first; nothing when there is none. The notes are asked for since the person's newest turn that no door
    /// start opened (none in the room: every note), and only when there is one to name.
    fn wrote_without_turn(
        &self,
        person: &Value,
        session: Option<&str>,
        asked: Option<&str>,
        took: &[String],
        turns: &[Value],
    ) -> String {
        let Some(folder) = self.folder.as_deref() else {
            return String::new();
        };
        let mine: BTreeSet<String> = noted_without_turn(folder, session, asked, took)
            .into_iter()
            .filter(|n| !turns.iter().any(|t| books_note(t, n)))
            .collect();
        if mine.is_empty() {
            return String::new();
        }
        let since = turns
            .iter()
            .filter(|t| t["row"]["author"] == *person && !opened_at_door(t))
            .filter_map(|t| t["row"]["at"].as_u64())
            .max();
        let asked = json!({"kind": null, "tag": null, "about": null, "count": null, "order": "edited", "since": since});
        let Ok(listed) = self.call("notes.list", &asked.to_string()) else {
            return String::new();
        };
        let mut wrote: Vec<(u64, String)> = listed["output"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| {
                (&n["writer"] == person || &n["editor"] == person)
                    && mine.contains(&text_of(&n["note"]))
            })
            .map(|n| {
                (
                    n["edited"]
                        .as_u64()
                        .or_else(|| n["written"].as_u64())
                        .unwrap_or(0),
                    format!("{} {}", text_of(&n["kind"]), text_of(&n["note"])),
                )
            })
            .collect();
        wrote.sort();
        wrote.dedup_by(|a, b| a.1 == b.1);
        match wrote.is_empty() {
            true => String::new(),
            false => format!(
                "\n{WROTE}{}",
                wrote
                    .into_iter()
                    .map(|(_, n)| n)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    fn end(&self, handed: &Handed, session: Option<&str>, took: &[String]) -> (ExitCode, bool) {
        let Some(room) = &self.room else {
            return (
                said(&format!("no room: give --room <id> or set {ROOM_VAR}")),
                false,
            );
        };
        if self.place.is_none() {
            return (
                said(&format!(
                    "no place: give --place <json> or set {PLACE_VAR} (it is what `id` prints)"
                )),
                false,
            );
        }
        // The scan refuses private material before any post: refused as when both posts are.
        let restricted = handed.restricted();
        if handed.empty() && !restricted {
            return (said("the turn is empty: nothing kept"), false);
        }
        let whole_of = |t: &Value| -> String { whole_text(t) };
        let asked = handed.asked.as_deref().map(flat).filter(|a| !a.is_empty());
        let matcher = resumed::EndMatcher::new(
            self.folder.as_deref(),
            session,
            handed,
            asked.as_deref(),
            took,
            room,
        );
        let own_open = |t: &Value, person: &Value| matcher.stops_scan(t, person);
        let limit = late_end::EndLimit::enter(self, handed, session);
        let mut partial = None;
        let (turns, head, person) = match self.room_turns(room, own_open) {
            Ok(read) => read,
            // Private material is never posted, whatever the read: no open turn to mark.
            Err(_) if restricted => (Vec::new(), Value::Null, Value::Null),
            Err(e) if refusal_code(&e).is_some_and(|code| !code.starts_with("host.")) => {
                partial = Some(partial_line(&[Unread::of(
                    "the room's turns, so no open turn of this session is gone on with",
                    &e,
                )]));
                (Vec::new(), Value::Null, Value::Null)
            }
            Err(e) => return (limit.unkept(&e, false), false),
        };
        let open = matcher.pick_open(&turns, &person);
        if restricted {
            return self.refused_end(room, &head, open, end_notice::PRIVATE, &limit);
        }
        // The writes since the open turn go on with it. With no open turn of its own, the end names
        // the writes its session noted that no turn of the room names (row
        // hole-end-without-start-books-its-writes: a start that never reached the vault leaves them
        // in no turn else).
        let room_refused = partial.is_some();
        let wrote = match open {
            Some(open) => self.wrote_since(&person, &open["row"]["at"], session, took),
            None if !room_refused => {
                self.wrote_without_turn(&person, session, asked.as_deref(), took, &turns)
            }
            None => String::new(),
        };
        let told = !limit.passed();
        let posted = self.post_end(room, &head, open, handed, &wrote, room_refused);
        // Keep the partial-read report, but never prefix a refusal receipt with it.
        if let Some(line) = partial {
            match posted {
                EndPost::Kept(_) => println!("{line}"),
                _ => eprintln!("oneiron hook: {line}"),
            }
        }
        let turn = match posted {
            EndPost::Kept(turn) => turn,
            EndPost::Refused(why) => return self.refused_end(room, &head, open, why, &limit),
            // The post may stand: it is told no second time, and no turn is named kept.
            EndPost::Unknown if told => {
                let unknown = format!("{POST} not confirmed: read the room before sending again");
                return (limit.unkept(&unknown, true), false);
            }
            // The deadline had passed before the post: it never left.
            EndPost::Unknown => return (limit.unkept(&format!("{POST} not sent"), false), false),
        };
        // An open turn of another session is left as it is; the end says so by its own session's
        // name. With no open turn at all the end is a turn of its own, as ever, and says nothing.
        // Said once the turn is kept: an ask is never echoed for an end the door refused.
        let open_of = |t: &Value| -> Option<String> {
            (t["end"] == "Incomplete" && t["row"]["author"] == person && unkept(t).is_none())
                .then(|| whole_of(t))
        };
        let left_open = turns
            .iter()
            .any(|t| open_of(t).is_some_and(|whole| whole.starts_with(OPENED)));
        if open.is_none() && left_open {
            let whose = match (session, &asked) {
                (Some(mine), _) => format!("the session {mine}"),
                (None, Some(asked)) => format!(
                    "the session that asked \"{}\" (it names no session id)",
                    one_line(asked, 120)
                ),
                (None, None) => "this end (it names no session id and no asks)".to_string(),
            };
            eprintln!(
                "oneiron hook: {whose} has no open turn of its own in room {room}: \
                 it closes none, and the turn is kept as one of its own"
            );
        }
        if let Some(why) = &handed.unread {
            return (
                said(&format!(
                    "{TRANSCRIPT_UNREAD}: turn {turn} in room {room} is kept NOT Complete, \
                     its end is not known: {why}; the person's next start tells it so"
                )),
                true,
            );
        }
        if room_refused {
            return (
                said(&format!(
                    "{NOT_KEPT_WHOLE}: the room read was refused; the turn is NOT Complete"
                )),
                true,
            );
        }
        if let Some(open) = open
            && open["turn"] == turn
            && open["row"]["author"] == person
        {
            outcome::complete(self, open, session, &handed.work.spoken(), &wrote);
        }
        println!("kept turn {turn} in room {room}");
        (ExitCode::SUCCESS, true)
    }
}

/// The word an end says when the turn it was handed is not kept whole: then it marks no turn Complete.
pub const NOT_KEPT_WHOLE: &str = "hook.turn_not_kept_whole";

/// The first words of what an end keeps of what was asked, and of what was done and said.
const ASKED: &str = "asked: ";
const DONE: &str = "done and said: ";
/// The first words of the line an end keeps in place of what was done and said when the harness's transcript could
/// not be read: the turn stays not Complete, and the next start of the person tells it so.
pub const UNREAD: &str = "the end of this turn is not kept: ";
/// The word an end says when the harness's transcript could not be read: it keeps the turn, not Complete.
pub const TRANSCRIPT_UNREAD: &str = "hook.transcript_unread";

/// A turn's whole text: its messages' texts, in order (a long text is kept in several messages, each the next piece).
fn whole_text(t: &Value) -> String {
    t["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .collect()
}

/// Why a turn's end is not kept, when an end kept it so: the first line of a message of the turn that begins with
/// UNREAD (an end that could not read its transcript posts its text so; a start's message begins with OPENED).
fn unkept(t: &Value) -> Option<String> {
    t["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .find_map(|text| text.strip_prefix(UNREAD))
        .map(|why| why.lines().next().unwrap_or_default().to_string())
}

/// What an end is handed: what was asked and what was said, when the input names them; else the turn as it is.
#[derive(Default)]
struct Handed {
    asked: Option<String>,
    work: exchange::Work,
    plain: String,
    /// The harness's session, when its JSON names one.
    session: Option<String>,
    /// Why the harness's transcript could not be read, when it could not (and no field gave what was said): the
    /// end of the turn is not known, so the turn is kept as not Complete, with this reason.
    unread: Option<String>,
}

impl Handed {
    /// Claude Code's `Stop` JSON gives what was last asked and what was said after it (from its transcript, or its
    /// `last_assistant_message`); a JSON with `asked` and `said` (or `prompt` and `response`) gives those; plain text
    /// of a company's loop, `asked: ...` then a line `done and said: ...`, gives those; anything else is the turn as
    /// it is.
    fn of(input: &str) -> Handed {
        let plain = input.trim();
        if let Ok(Value::Object(event)) = serde_json::from_str(plain) {
            return resumed::handed_from_event(event);
        }
        let mut end = Self::default();
        if let Some((asked, said)) = plain
            .strip_prefix(ASKED.trim_end())
            .and_then(|s| s.split_once(&format!("\n{}", DONE.trim_end())))
        {
            end.asked = Some(asked.trim().to_owned());
            end.work.text(said.trim());
        } else {
            end.plain = plain.to_owned();
        }
        end
    }

    /// The readable fallback for a plain turn or unread transcript. UNREAD comes first
    /// so a later start can find the failure without inspecting a prompt.
    fn whole(&self) -> String {
        if self.unread.is_some() {
            let prompt = self.asked.as_deref().map(|a| format!("\n{ASKED}{a}"));
            return format!("{}{}", self.tail(), prompt.unwrap_or_default());
        }
        if !self.plain.is_empty() || self.empty() {
            return self.plain.clone();
        }
        format!(
            "{ASKED}{}\n{}",
            self.asked.as_deref().unwrap_or_default(),
            self.tail()
        )
    }

    /// What the end says of the turn besides what was asked: what was done and said, or, when the transcript could not
    /// be read, the line that says the turn's end is not kept and why.
    fn tail(&self) -> String {
        match &self.unread {
            Some(why) => format!("{UNREAD}{why}"),
            None => format!("{DONE}{}", self.work.spoken()),
        }
    }

    /// The text an end adds to the turn a start opened with `opened` (its whole text): what was done and said alone
    /// when that start wrote the same asks, ALL of them (they stand in the turn once), else the whole turn. The asks
    /// are compared whole, never cut: an ask longer than the start kept is carried whole by the end.
    fn going_on(&self, opened: &str) -> String {
        // A seat name containing `asked: ` is not part of the task.
        let opened = opened
            .find(&format!("\n{ASKED}"))
            .map_or("", |at| &opened[at..]);
        match &self.asked {
            Some(asked) if flat(opened).contains(&format!("{ASKED}{}", flat(asked))) => self.tail(),
            _ => self.whole(),
        }
    }
}

/// A text's words joined by one space each, whole (no cut).
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
fn turn_of(input: &str) -> String {
    Handed::of(input).whole()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seat_names_are_independently_safe_for_one_line() {
        assert_eq!(seat_pair(None, None), "unknown / unknown");
        assert_eq!(seat_pair(Some("  "), Some("model")), "unknown / model");
        assert_eq!(seat_pair(Some("runner"), Some("")), "runner / unknown");
        assert_eq!(
            seat_pair(Some(" runner "), Some("model A")),
            "runner / model A"
        );
        for bad in ["r\nx", "r\r", "\tm", "m\u{7f}", "a\u{2028}b", "x\u{2029}"] {
            assert_eq!(seat_pair(Some(bad), Some("m")), "unknown / m");
            assert_eq!(seat_pair(Some("r"), Some(bad)), "r / unknown");
        }
    }

    #[test]
    fn seat_stamps_leave_the_asks_and_writes_in_the_same_turn() {
        let seat = "runner / model";
        let opened = opening_text(0, &[], Some("s"), seat, "", "read\npage 3");
        assert_eq!(
            opened,
            format!(
                "{OPENED}: 0 lines\nsession: s\nseat start: runner / model\nasked: read\npage 3"
            )
        );
        assert!(own_turn(Some("s"), None, &opened));
        let handed = Handed::of("asked: read page 3\ndone and said: filed");
        let closing = completion_text(handed.going_on(&opened), "\nwrote: plan n", seat);
        assert_eq!(
            closing,
            "done and said: filed\nwrote: plan n\nseat end: runner / model"
        );
        let turn = json!({"messages": [{"text": opened}, {"text": closing}]});
        assert_eq!(scored_text(&turn), "done and said: filed\nwrote: plan n");
        assert_eq!(
            completion_text(handed.whole(), "", seat),
            "asked: read page 3\ndone and said: filed\nseat end: runner / model"
        );
        let other = opening_text(0, &[], None, "asked: read page 3 / m", "", "other task");
        assert_eq!(handed.going_on(&other), handed.whole());
    }

    #[test]
    fn seat_swap_only_on_the_first_start_with_a_changed_pair() {
        let opened = opening_text(1, &[], Some("old"), "h / a", "carried\n", "task");
        let page = json!({"turns": [{"turn": "t", "messages": [{"text": opened}]}]});
        let sign = Sign::Ask {
            turn: json!("t"),
            after: Value::Null,
        };
        let new = Some("new");
        assert_eq!(
            Sign::First.first_start(&Value::Null, new, "h / b"),
            (true, None)
        );
        assert_eq!(Sign::Later.first_start(&page, new, "h / b"), (false, None));
        assert_eq!(sign.first_start(&page, Some("old"), "h / b"), (false, None));
        assert_eq!(sign.first_start(&page, new, "h / a"), (true, None));
        assert_eq!(
            sign.first_start(&page, new, "h / b"),
            (true, Some("seat swap: h / a -> h / b".into()))
        );
        assert_eq!(
            sign.first_start(&page, new, "k / a"),
            (true, Some("seat swap: h / a -> k / a".into()))
        );
    }

    #[test]
    fn no_seat_swap_from_a_missing_or_cut_stamp_or_task_text() {
        let sign = Sign::Ask {
            turn: json!("t"),
            after: Value::Null,
        };
        let start = |page: &Value| sign.first_start(page, Some("new"), "h / b");
        assert_eq!(start(&Value::Null), (false, None));
        for tail in ["asked: task\nseat start: fake / a\n", "seat start: h / cu"] {
            let text = format!("{OPENED}: 0 lines\nsession: old\n{tail}");
            let page = json!({"turns": [{"turn": "t", "messages": [{"text": text}]}]});
            assert_eq!(start(&page), (true, None));
        }
    }

    /// Row start-omits-carried-handover-under-plan: a plan of the person's own written after the newest carried handover
    /// leaves it one line; a wake, an older plan and a handover carried since do not.
    #[test]
    fn a_handover_is_whole_until_a_plan_stands_over_it() {
        let [today, yesterday, handover, again, wake] = [
            ("today", "Today", vec![]),
            ("yesterday", "Yesterday", vec![]),
            ("handover", "carried HANDOVER.md", vec![]),
            ("again", "carried STATE.md", vec![]),
            ("wake", "wake not before 1", vec!["wake", "wake-entry:gull"]),
        ]
        .map(|(note, title, tags)| json!({"note": note, "title": title, "tags": tags}));
        let given = |plans: &[&Value]| {
            let plans: Vec<Value> = plans.iter().map(|p| (*p).clone()).collect();
            Handover::of(&plans).map(|h| (text_of(&h.note()["note"]), h.text().is_some()))
        };
        let whole = |id: &str| Some((id.to_string(), true));
        let named = |id: &str| Some((id.to_string(), false));
        assert_eq!(given(&[]), None);
        assert_eq!(given(&[&today, &wake]), None);
        assert_eq!(given(&[&handover]), whole("handover"));
        assert_eq!(given(&[&handover, &yesterday]), whole("handover"));
        assert_eq!(given(&[&wake, &handover]), whole("handover"));
        assert_eq!(given(&[&today, &handover]), named("handover"));
        assert_eq!(given(&[&wake, &today, &handover]), named("handover"));
        assert_eq!(given(&[&today, &wake, &handover]), named("handover"));
        assert_eq!(given(&[&again, &today, &handover]), whole("again"));
    }

    /// The line is ONE whatever the title holds, and it ends with the call of its own part, as it is run.
    #[test]
    fn a_handovers_one_line_ends_with_the_call_that_reads_it() {
        let note = json!({"note": "h1", "title": "carried HANDOVER.md\n(of the quay)"});
        let (part, named) = Handover::line(&note);
        assert_eq!((part.lines, part.first.lines().count()), (1, 1));
        let head = "- note h1: \"carried HANDOVER.md (of the quay)\" (";
        assert!(part.first.starts_with(head), "{}", part.first);
        let read = r#"memory.read_document_at {"document":{"entity":"h1","fork":null},"at":null}"#;
        assert!(part.first.ends_with(&format!(": {read}")), "{}", part.first);
        assert_eq!(part.call, format!("{READ_AGAIN}{read}"));
        // The same read a part shown whole names, whatever the order its fields are printed in.
        let asked = |call: &str| {
            let (_, args) = call.rsplit_once("memory.read_document_at ").unwrap();
            serde_json::from_str::<Value>(args).unwrap()
        };
        let whole = Part::document("", 1, String::new(), &note["note"], None);
        assert_eq!(asked(&part.call), asked(&whole.call));
        assert!(!named.contains(" lines"), "{named}");
    }

    /// In the model view the line gives the note's number in both of its places and the title once, so the call is run
    /// as it stands there too; the opening the start posts names the note by its full id in every view.
    #[test]
    fn a_handovers_one_line_holds_its_number_alone_in_the_model_view() {
        view::open(Some("model"));
        let id = "ab".repeat(33);
        let listed = |note: &str| json!([{"note": note, "title": "carried HANDOVER.md"}]);
        let (full, shown) = (listed(&id), listed("no7"));
        let answer = json!({"result": {"output": &full, "model_output": shown}});
        view::heard("notes.list", &answer);
        let (part, named) = Handover::line(&full[0]);
        let mut opening = view::Opening::default();
        let line = opening.line(&part.first);
        assert!(
            line.starts_with("- note no7: \"carried HANDOVER.md\" ("),
            "{line}"
        );
        let read = r#"memory.read_document_at {"document":{"entity":"no7","fork":null},"at":null}"#;
        assert!(line.ends_with(&format!(": {read}")), "{line}");
        assert!(!line.contains(&id), "{line}");
        // The line has given the title: a head that comes after it says the number alone, and the same call.
        assert_eq!(
            opening.part(&part.name, &part.call),
            format!("the one line of the handover carried for you, note no7{READ_AGAIN}{read}")
        );
        assert!(part.first.contains(&id) && named.contains(&id), "{named}");
        view::open(None);
    }

    /// Row m3-opening-names-carried-outside-asks: the turns the move carried from outside the vault are counted by kind,
    /// the asks to the seat named newest first within the block's 600 characters with how many more the ONE call reads,
    /// the call spans exactly them; a page with none gives no block.
    #[test]
    fn carried_outside_turns_are_counted_and_capped() {
        let turn = |id: String, first: String| json!({"turn": id, "row": {"author": "owner", "at": 1}, "end": "Complete", "messages": [{"text": format!("{first}\n\nthe text")}]});
        let mut turns = vec![turn("t0".into(), format!("{OPENED}: 0 lines"))];
        for d in 1..=7 {
            turns.push(turn(format!("a{d}"), format!("ASK-FROM-THE-BINDERY-2026120{d}.md, an ask to you from the bindery, dated 2026-12-0{d}, carried in at the move (a record: open until you answer it; it notifies nobody):")));
        }
        turns.push(turn("l1".into(), "ANSWER-TO-THE-BINDERY-20261203.md, your letter to the bindery, dated 2026-12-03, carried in at the move:".into()));
        turns.push(turn("o1".into(), "ASK-THE-PRINTER-20261204.md, your ask to the printer, dated 2026-12-04, carried in at the move (a record: it notifies nobody):".into()));
        turns.push(turn("t9".into(), "and the talk goes on".into()));
        let (block, named, call) =
            outside_block("r1", &json!({ "turns": turns })).expect("a block");
        assert!(
            block[0].starts_with(OUTSIDE_HEAD)
                && block[0].contains(
                    "7 asks to you, 1 letter of yours, 1 ask of yours; all 9 turns by ONE call: "
                )
        );
        assert_eq!(
            call,
            r#"talk.read.room {"room":"r1","after":"t0","rows":9,"order":"OldestFirst"}"#
        );
        assert_eq!(
            named,
            format!("{OUTSIDE_NAMED}7 asks to you, 1 letter of yours, 1 ask of yours")
        );
        assert!(chars_of(&block) <= OUTSIDE_SHOWN, "{}", chars_of(&block));
        assert_eq!(
            block[1],
            "  - ask to you: ASK-FROM-THE-BINDERY-20261207.md, from the bindery, dated 2026-12-07"
        );
        let shown = block
            .iter()
            .filter(|l| l.starts_with("  - ask to you: "))
            .count();
        assert!(
            shown < 7
                && block.last().is_some_and(|l| *l
                    == format!(
                        "  - and {} more asks to you, which that call reads",
                        7 - shown
                    ))
        );
        assert!(
            outside_block(
                "r1",
                &json!({ "turns": [turns[0].clone(), turns[10].clone()] })
            )
            .is_none()
        );
    }

    /// Row m3-lead-sees-answers-and-knows-requests: the answers since the person's newest turn its hooks kept and that
    /// ended, newest first; its own ask, an open turn and another's talk end nothing and are no answer; the block shows
    /// each whole with what it answers, and only those addressed to the person.
    #[test]
    fn answers_stand_until_a_kept_turn_of_the_person_ends() {
        let turn = |id: &str, author: &str, end: &str, first: &str| json!({"turn": id, "row": {"author": author, "at": 1}, "end": end, "messages": [{"text": first}]});
        let me = json!("me");
        let page = vec![
            turn("t7", "me", "Incomplete", &format!("{OPENED}: 1 lines")),
            turn("t6", "me", "Complete", "and the third column"),
            turn(
                "t5",
                "owner",
                "Complete",
                "answer to request 01aa (publish): the publish",
            ),
            turn(
                "t4",
                "owner",
                "Complete",
                "answer to ask 01bb (ask): which scale",
            ),
            turn("t3", "owner", "Complete", "answer to nothing"),
            turn("t2", "me", "Complete", &format!("{OPENED}: 0 lines")),
            turn("t1", "owner", "Complete", "answer to ask 01cc (ask): older"),
        ];
        assert_eq!(
            answers_since_ended(&page, &me),
            (vec![json!("t5"), json!("t4")], true)
        );
        assert_eq!(
            answers_since_ended(&page[..4], &me),
            (vec![json!("t5"), json!("t4")], false)
        );
        assert_eq!(answers_since_ended(&page, &Value::Null), (vec![], true));
        // Row m3-first-start-reads-no-whole-room-back: a walk stops before the turn a former read back began at, and
        // what that read back found is kept in the key folder, of one person.
        assert_eq!(
            answers_until(&page[2..], &me, Some(&json!("t4"))),
            (vec![json!("t5")], Reach::Through)
        );
        assert_eq!(
            answers_until(&page[2..], &me, Some(&json!("t9"))),
            (vec![json!("t5"), json!("t4")], Reach::Ended)
        );
        assert_eq!(
            answers_until(&page[2..4], &me, None),
            (vec![json!("t5"), json!("t4")], Reach::Neither)
        );
        let folder = std::env::temp_dir().join(format!("hook-read-back-{}", std::process::id()));
        assert!(read_back_of(&folder, "01ab", &me).is_none());
        keep_read_back(
            &folder,
            "01ab",
            &me,
            &json!("t4"),
            &[json!("t4"), json!("t1")],
            false,
        );
        assert_eq!(
            read_back_of(&folder, "01ab", &me),
            Some((json!("t4"), vec![json!("t4"), json!("t1")], false))
        );
        assert!(read_back_of(&folder, "01ab", &json!("other")).is_none());
        assert!(read_back_file(&folder, "../x").is_none());
        let _ = std::fs::remove_dir_all(&folder);
        let mut whole = turn(
            "t4",
            "owner",
            "Complete",
            "answer to ask 01bb (ask): which scale",
        );
        whole["messages"] =
            json!([{"text": "answer to ask 01bb (ask): which scale\n\nthe old one"}]);
        whole["row"]["addressed_to"] = json!(["me"]);
        assert!(addressed_to(&whole, &me) && !addressed_to(&whole, &json!("other")));
        assert_eq!(
            answer_block(&[whole], "r1"),
            vec![
                "the answers to your asks and requests (1), shown at each start until a turn of yours begun after the answer has ended:",
                "- the answer to your ask 01bb: turn t4 in room r1, by owner at 1 (3 lines):",
                "  | answer to ask 01bb (ask): which scale",
                "  | ",
                "  | the old one"
            ]
        );
    }

    /// Row m3-question-rows-inside: an answered question shows the question and the answer whole, line by line; an
    /// answer is marked shown once in the key folder.
    #[test]
    fn an_answered_question_is_shown_whole_once() {
        let question = json!({"ask": "01ab", "row": "01cd", "row_line": "m3-one", "question": "which port?\nthe second line", "asker": "p",
            "answer": {"text": "port 7\nand why", "by": "look", "at": 42}});
        let lines = answer_lines(&question);
        assert_eq!(
            lines,
            vec![
                "- your question 01ab on the row 01cd (m3-one) is answered by look at 42:",
                "  the question, in full:",
                "  | which port?",
                "  | the second line",
                "  the answer, in full:",
                "  | port 7",
                "  | and why"
            ]
        );
        let folder = std::env::temp_dir().join(format!("hook-answers-{}", std::process::id()));
        assert!(!answer_shown(&folder, "01ab"));
        mark_answer_shown(&folder, "01ab");
        assert!(answer_shown(&folder, "01ab"));
        assert!(answer_file(&folder, "../x").is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Row m3-handover-to-next-seat: the state the newest earlier try left is shown whole, every line as written; a
    /// task whose tries left no words shows nothing under it.
    #[test]
    fn the_state_an_earlier_try_left_is_shown_whole() {
        let state = format!(
            "done: the first half\nrunning: nothing\nnext: {}\nfiles: carry.txt\nbranch: row/x at 0123abcd",
            "word ".repeat(120).trim_end()
        );
        let tries = json!({"output": {"tries": [
            {"attempt": "t1", "number": 1, "by": "p-a", "ended": {"how": "GivenBack", "at": 5, "text": "an older state"}},
            {"attempt": "t2", "number": 2, "by": "p-b", "ended": {"how": "GivenBack", "at": 9, "text": state}},
            {"attempt": "t3", "number": 3, "by": "p-c", "ended": null}
        ]}});
        let lines = left_lines(&tries);
        assert_eq!(
            lines[0],
            "  the state its try 2 left (given back by p-b), in full (5 lines, 3 tries in all):"
        );
        assert_eq!(
            lines[1..].to_vec(),
            state
                .lines()
                .map(|l| format!("  | {l}"))
                .collect::<Vec<_>>()
        );
        let none = json!({"output": {"tries": [{"attempt": "t1", "number": 1, "by": "p-a", "ended": null}]}});
        assert!(left_lines(&none).is_empty());
    }

    /// Row tasks-repeat-shows-result-and-check: of a task repeated after a redo or a reopen, the start shows the kept
    /// result whole and set aside, only the check recorded with it and the reason of whoever set it aside (no reason
    /// line when none was given, nothing in its place); `none` shows nothing, `history` also every ended try's words
    /// and every note, and a word this host does not know is no choice. With no kept result, the state as before.
    #[test]
    fn the_state_an_earlier_try_left_is_shown_whole_or_the_kept_result_with_its_check() {
        let result = "the ledger balances\nevery column summed";
        let seen = |why: &str| {
            json!({"output": {
                "tries": [
                    {"attempt": "t1", "number": 1, "by": "p-a", "at": 1, "ended": {"how": "Done", "at": 4, "text": result}},
                    {"attempt": "t2", "number": 2, "by": "p-a", "at": 6, "ended": {"how": "GivenBack", "at": 7, "text": "branch: row/x at 0123abcd\nworking place: /w/a"}},
                    {"attempt": "t3", "number": 3, "by": "p-b", "at": 8, "ended": null}
                ],
                "results": [{"result": "r1", "attempt": "t1", "outcome": "Done", "by": "p-a", "at": 4, "text": result, "closes": false, "set_aside": {"by": "own", "at": 5, "why": why}}],
                "prior_check": {"result": "r1", "behind": "ask1", "judged": {"brief_revision": 2, "by": "judge"}, "done_means": ["green tests", "no lint"]}
            }})
        };
        let with = earlier_lines(&seen("the totals are off by one"), Handoff::Result);
        assert_eq!(
            with,
            vec![
                "  the result its try 1 left (done by p-a at 4), set aside by own at 5, in full (2 lines):",
                "  | the ledger balances",
                "  | every column summed",
                "  recorded with it: the ask or the review ask1",
                "  recorded with it: judged against revision 2 of the brief by judge",
                "  recorded with it: the done means of revision 2, in full (2 lines):",
                "  | green tests",
                "  | no lint",
                "  the reason given by own, who set the result aside (1 lines):",
                "  reason: the totals are off by one",
            ]
        );
        let without = earlier_lines(&seen(""), Handoff::Result);
        assert_eq!(
            without,
            with[..8].to_vec(),
            "no reason given: no reason line, nothing in its place"
        );
        let captions = ["reason", "why", "because", "rationale", "explanation"];
        assert!(
            !without.iter().any(|line| captions
                .iter()
                .any(|word| line.to_lowercase().contains(word))),
            "{without:?}"
        );
        assert!(
            !with
                .iter()
                .any(|line| line.contains("branch: ") || line.contains("working place")),
            "a later try's hand-back is no part of the default"
        );
        let bare = json!({"output": {"tries": [], "results": [{"result": "r1", "attempt": "t1", "text": "ok", "set_aside": {"by": "own", "at": 5, "why": ""}}],
            "prior_check": {"result": "r1", "behind": null, "judged": null, "done_means": []}}});
        assert_eq!(
            earlier_lines(&bare, Handoff::Result),
            vec![
                "  the result its try t1 left (done by - at -), set aside by own at 5, in full (1 lines):",
                "  | ok"
            ],
            "no check recorded: none told"
        );
        assert!(earlier_lines(&seen("the totals are off by one"), Handoff::Nothing).is_empty());
        let history = earlier_lines(&seen("the totals are off by one"), Handoff::History);
        assert_eq!(
            history[..with.len()],
            with[..],
            "history shows what result shows first"
        );
        assert_eq!(
            history[with.len()..].to_vec(),
            vec![
                "  history: the words its try 1 left (done by p-a at 4), in full (2 lines):",
                "  | the ledger balances",
                "  | every column summed",
                "  history: the words its try 2 left (given back by p-a at 7), in full (2 lines):",
                "  | branch: row/x at 0123abcd",
                "  | working place: /w/a",
                "  history: the note own left as it set the result r1 aside at 5, in full (1 lines):",
                "  | the totals are off by one",
            ]
        );
        for choice in [Handoff::Result, Handoff::Nothing, Handoff::History] {
            assert_eq!(Handoff::named(Some(choice.word())), Some(choice));
        }
        assert_eq!(
            (
                Handoff::named(None),
                Handoff::named(Some("everything")),
                Handoff::named(Some("History"))
            ),
            (None, None, None)
        );
        assert_eq!(
            Handoff::default(),
            Handoff::Result,
            "unset, or a word not known, shows what result shows: never more"
        );
        let mut no_kept = seen("");
        no_kept["output"]["prior_check"] = Value::Null;
        assert_eq!(
            earlier_lines(&no_kept, Handoff::Result),
            left_lines(&no_kept),
            "with no kept result, the state the newest earlier try left"
        );
        assert_eq!(
            earlier_lines(&no_kept, Handoff::Result)[0],
            "  the state its try 2 left (given back by p-a), in full (2 lines, 3 tries in all):"
        );
    }

    /// Row t2-11-session-edits-counted-true (TEAM2-11): an edit in place is a write of the session that made it (its
    /// `entity` is top level), and a read of a document (`document.entity`) is none; a call not done notes nothing.
    #[test]
    fn a_session_notes_its_edit_and_not_its_read() {
        let done = json!({"result": {"answer": "done", "output": {"note": "n-made"}}});
        let edit = r#"{"entity":"n-p","offset":0,"remove":0,"insert":"revised: ","source":"Observed","written_from":[]}"#;
        let read = r#"{"document":{"entity":"n-p","fork":null},"at":null}"#;
        assert_eq!(
            session_written("notes.create", None, &done).as_deref(),
            Some("n-made")
        );
        assert_eq!(
            session_written("memory.edit_document", Some(edit), &done).as_deref(),
            Some("n-p")
        );
        assert_eq!(
            session_written("memory.read_document_at", Some(read), &done),
            None
        );
        assert_eq!(
            session_written("memory.read_document", Some(r#"{"entity":"n-p"}"#), &done),
            None
        );
        let refused = json!({"result": {"answer": "refused"}});
        assert_eq!(
            session_written("memory.edit_document", Some(edit), &refused),
            None
        );
        let folder =
            std::env::temp_dir().join(format!("hook-session-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        note_write_of(
            &folder,
            "gamma",
            "notes.create",
            None,
            &json!({"result": {"answer": "done", "output": {"note": "n-p"}}}),
        );
        note_write_of(
            &folder,
            "beta",
            "memory.read_document_at",
            Some(read),
            &done,
        );
        assert!(
            !bookable(Some(&folder), Some("beta")).books("n-p"),
            "a read of gamma's note books it to beta"
        );
        note_write_of(&folder, "delta", "memory.edit_document", Some(edit), &done);
        assert!(
            bookable(Some(&folder), Some("delta")).books("n-p"),
            "delta's edit in place is not delta's"
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Row t24-start-hook-plan-bytes: a slice of one character more than is shown shows what the whole text shows,
    /// and a prefix that shows more than [`PLAN_SHOWN`] characters needs no further slice.
    #[test]
    fn a_slice_of_the_plan_shows_what_the_whole_plan_shows() {
        for text in [
            "mile ".repeat(400),
            format!("{}{}", " \n".repeat(900), "word ".repeat(300)),
            "short plan".into(),
            "x".repeat(1201),
        ] {
            assert_eq!(
                flat_chars(&text),
                text.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .count()
            );
            let whole = one_line(&text, PLAN_SHOWN);
            let mut cut = 0;
            while cut < text.chars().count()
                && flat_chars(&text.chars().take(cut).collect::<String>()) <= PLAN_SHOWN
            {
                cut += PLAN_SHOWN + 1;
            }
            assert_eq!(
                one_line(&text.chars().take(cut).collect::<String>(), PLAN_SHOWN),
                whole
            );
        }
        assert!(
            plan_slice(&json!("n1"), &Value::Null, 0)
                .contains(&format!("\"count\":{}", PLAN_SHOWN + 1))
        );
    }

    /// Row t2-17-start-transfers-what-it-shows: a start reads the room as headers. A header page reads as a page of
    /// turns: the person's openings, a turn an end could not keep and a turn a start opened are told by the header
    /// alone; an end's turn of its own (`asked: ` first) is not, so it is read whole before it is shown or left out.
    #[test]
    fn a_page_of_headers_tells_what_a_start_may_show_without_the_bodies() {
        let header = |turn: &str, seat: &str, at: u64, end: &str, first: &str| {
            json!({
                "room": "r", "turn": turn, "at": at, "seat": seat, "end": end, "follows": null,
                "messages": [{"order": 0, "bytes": 70000, "shown": first.len(), "text": first}]
            })
        };
        let page = headed(
            json!({"head": "t3", "more": false, "turns": [], "turn_headers": [
                header("t3", "me", 30, "Complete", "turn started with the vault's recall: 0 lines"),
                header("t2", "me", 20, "Incomplete", "the end of this turn is not kept: the transcript /x could"),
                header("t1", "me", 10, "Complete", "asked: where the walnuts go"),
            ]}),
        );
        let turns = page["turns"].as_array().unwrap();
        assert_eq!(turns.len(), 3);
        assert_eq!(openings_of(&page, &json!("me")), vec![30]);
        assert!(unkept(&turns[1]).is_some() && unkept(&turns[0]).is_none());
        assert!(headed_kept_by_hooks(&turns[0]) && !headed_kept_by_hooks(&turns[2]));
        assert_eq!(turns[1]["row"]["author"], "me");
        assert_eq!(turns_args_of(&page), vec!["t3", "t2", "t1"]);
        let whole = json!({"turns": [{"turn": "t1"}]});
        assert_eq!(
            headed(whole.clone()),
            whole,
            "a page that gives its turns whole stands as it came"
        );
        assert_eq!(
            turn_args("r", &json!("t1")),
            "{\"room\":\"r\",\"turn\":\"t1\"}"
        );
    }

    #[test]
    fn a_turn_is_scored_on_its_cut_text_and_read_whole_only_when_that_holds_a_word() {
        let turn = |bytes: u64, text: &str| {
            json!({"turn": "t", "messages": [
                {"order": 0, "bytes": 60, "shown": 60, "text": "turn started with the vault's recall: 0 lines\nasked: walnut"},
                {"order": 1, "bytes": bytes, "shown": text.len(), "text": text},
            ]})
        };
        assert!(
            shown_whole(&turn(13, "done: walnuts")),
            "a turn the page gives whole is scored as it stands"
        );
        assert!(
            !shown_whole(&turn(70_000, "done: walnuts")),
            "a cut turn is not whole"
        );
        assert!(shown_whole(
            &json!({"turn": "t", "messages": [{"text": "a turn read whole names no bytes"}]})
        ));
        assert_eq!(
            scored_text(&turn(13, "done: walnuts")),
            "done: walnuts",
            "the message that opened the turn is not scored"
        );
        let terms = terms_of("walnut");
        assert!(held_of(&terms, &scored_text(&turn(70_000, "done: the walnuts"))) > 0);
        assert_eq!(
            held_of(
                &terms_of("qzxvbn"),
                &scored_text(&turn(70_000, "done: the walnuts"))
            ),
            0
        );
        assert_eq!(
            newest_cut_args("r", 64, SCORE_BYTES),
            "{\"room\":\"r\",\"after\":null,\"rows\":64,\"order\":\"NewestFirst\",\"limit\":4096}"
        );
        assert_eq!(
            newest_headers_args("r", 64),
            "{\"room\":\"r\",\"after\":null,\"rows\":64,\"order\":\"NewestFirst\",\"limit\":0}"
        );
    }

    fn turns_args_of(page: &Value) -> Vec<&str> {
        page["turns"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["turn"].as_str())
            .collect()
    }

    #[test]
    fn a_start_looks_up_the_words_that_carry_the_turn() {
        assert_eq!(
            words_of("Where do the grafted WALNUTS go, and the quince?"),
            vec!["grafted", "walnuts", "quince"]
        );
        assert_eq!(
            words_of_input("{\"prompt\":\"walnut grafting\",\"session_id\":\"s\"}"),
            "walnut grafting"
        );
        assert_eq!(words_of_input("{\"hook_event_name\":\"SessionStart\"}"), "");
        assert_eq!(words_of_input("walnut grafting"), "walnut grafting");
    }

    #[test]
    fn no_word_is_left_out_for_its_length_and_no_turn_for_its_small_words() {
        assert_eq!(words_of("漢字 の 印刷"), vec!["漢字", "の", "印刷"]);
        assert_eq!(words_of("the CI of it"), vec!["ci"]);
        assert_eq!(words_of("who is it?"), vec!["who", "is", "it"]);
        assert_eq!(words_of(" ?! "), Vec::<String>::new());
        // A turn holds the words as the note search finds them: the same terms, cut by the vault's word rule.
        let terms = terms_of("漢字 walnut");
        assert!(held_of(&terms, "The Walnut, 漢字") >= 2);
        assert_eq!(held_of(&terms, "the quince hedge"), 0);
    }

    #[test]
    fn a_japanese_task_finds_a_turn_by_the_terms_it_finds_a_note_by() {
        // The task is one clause to the word splitter; the turn holds its words but not the clause whole.
        let task = words_of("低信頼の行を拾い直す");
        assert_eq!(task, vec!["低信頼の行を拾い直す"]);
        let terms = terms_of(&task.join(" "));
        assert!(
            held_of(
                &terms,
                "MMFlash の領収書を読んだ。低信頼の行が 12 件あった。"
            ) > 0,
            "the turn holds the task's terms"
        );
        assert!(held_of(&terms_of("mmflash"), "MMFlash の領収書を読んだ。") >= 1);
        // A turn the hooks kept, and a turn of the room's talk.
        let turn = |text: &str| json!({"messages": [{"text": text}, {"text": "done and said: x"}]});
        assert!(kept_by_hooks(&turn(&format!(
            "{OPENED}: 0 lines\n{ASKED}read page 3"
        ))));
        assert!(kept_by_hooks(&turn(
            "asked: read page 3\ndone and said: 41 lines kept"
        )));
        assert!(!kept_by_hooks(&turn(
            "MMFlash の領収書を読んだ。低信頼の行が 12 件あった。"
        )));
        assert!(!kept_by_hooks(&json!({"messages": []})));
    }

    #[test]
    fn where_a_person_stands_is_every_note_of_the_kind_its_newest_turn_wrote() {
        let note = |id: &str, written: u64| json!({"note": id, "written": written});
        let own = [
            note("r4", 400),
            note("r3", 390),
            note("r2", 200),
            note("r1", 100),
        ];
        let ids = |v: Vec<Value>| {
            v.into_iter()
                .map(|n| n["note"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(same_turn(&own, &[])), ["r4"]);
        assert_eq!(ids(same_turn(&own, &[150, 380, 500])), ["r4", "r3"]);
        assert_eq!(ids(same_turn(&own, &[150])), ["r4", "r3", "r2"]);
        assert!(same_turn(&[], &[150]).is_empty());
        let me = json!("p1");
        let page = json!({"turns": [
            {"row": {"author": "p1", "at": 380}, "messages": [{"text": format!("{OPENED}: 3 lines")}]},
            {"row": {"author": "p2", "at": 390}, "messages": [{"text": format!("{OPENED}: 1 lines")}]},
            {"row": {"author": "p1", "at": 395}, "messages": [{"text": "a turn of its own"}]}
        ]});
        assert_eq!(openings_of(&page, &me), [380]);
    }

    /// The variable that makes [`a_start_shows_the_newest_research_with_the_newest_decision_and_result`] one start.
    const AS_ONE_START: &str = "ONEIRON_TEST_AS_ONE_START";

    /// One whole `hook start` at a door whose place holds `notes` (the newest first), with all it printed: this test
    /// program runs `test` again as that start, and the door gives each `notes.list` the notes of the kind it names and
    /// every other read nothing.
    fn one_start(notes: &[Value], test: &str) -> std::process::Output {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::{UnixListener, UnixStream};
        use std::sync::atomic::{AtomicBool, Ordering};
        let answer = |call: &Value| {
            let listed =
                |n: &&Value| call["verb"] == "notes.list" && n["kind"] == call["args"]["kind"];
            let output: Vec<&Value> = notes.iter().filter(listed).collect();
            json!({"result": {"output": output, "receipt": {"actor": {"id": "me"}}}})
        };
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("door");
        let door = UnixListener::bind(&at).unwrap();
        let over = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                for stream in door.incoming() {
                    if over.load(Ordering::SeqCst) {
                        break;
                    }
                    let mut stream = stream.unwrap();
                    let mut line = String::new();
                    let _ = BufReader::new(&stream).read_line(&mut line);
                    let asked: Value = serde_json::from_str(&line).unwrap_or_default();
                    let calls = asked["params"]["calls"].as_array().into_iter().flatten();
                    let answers: Vec<Value> = calls.map(answer).collect();
                    let _ = writeln!(stream, "{}", json!({"result": {"answers": answers}}));
                }
            });
            let mut start = Command::new(std::env::current_exe().unwrap());
            for var in [AS_VAR, PLACE_VAR, ROOM_VAR, SESSION_VAR, TABLE_VAR] {
                start.env_remove(var);
            }
            start.env(door::DOOR_VAR, &at).env(AS_ONE_START, "1");
            let ran = start.args(["--exact", test, "--nocapture"]).output();
            over.store(true, Ordering::SeqCst);
            let _ = UnixStream::connect(&at);
            ran.unwrap()
        })
    }

    /// The notes' lines of [`one_start`], as a harness reads them.
    fn note_lines_of_a_start(notes: &[Value], test: &str) -> Vec<String> {
        let ran = one_start(notes, test);
        let shown = String::from_utf8(ran.stdout).unwrap();
        assert!(
            ran.status.success(),
            "{shown}{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let lines = shown.lines().filter(|l| l.starts_with("- note "));
        lines.map(str::to_string).collect()
    }

    /// Row start-newest-notes-count-research: a start shows the person's newest research as it shows its newest
    /// decision and its newest result, from the first start after it is written; what the starts keep for themselves
    /// under that kind is never the person's newest research.
    #[test]
    fn a_start_shows_the_newest_research_with_the_newest_decision_and_result() {
        if std::env::var_os(AS_ONE_START).is_some() {
            main(None, "start", &["--query", "", "--place", "{}"]);
            return;
        }
        let test =
            "hook::tests::a_start_shows_the_newest_research_with_the_newest_decision_and_result";
        let note = |title: &str, kind: &str, writer: &str, tags: &[&str]| {
            json!({
                "note": title, "title": title, "kind": kind, "writer": writer, "tags": tags
            })
        };
        let shown = |title: &str, kind: &str| {
            format!(
                "- note {title}: \"{title}\" (a note of kind {kind}, written by me; your newest {kind})"
            )
        };
        let mut held = vec![
            note("walnuts go north", "decision", "me", &[]),
            note("walnuts go south", "decision", "me", &[]),
            note("nine sacks", "result", "me", &[]),
            note("two sacks", "result", "me", &[]),
            note(START_MAP_TITLE, "research", "me", &[START_MAP_TAG]),
        ];
        let mut expected = vec![
            shown("walnuts go north", "decision"),
            shown("nine sacks", "result"),
        ];
        assert_eq!(note_lines_of_a_start(&held, test), expected);
        // Newly written: the next start shows it.
        held.insert(0, note("where walnuts keep", "research", "me", &[]));
        expected.push(shown("where walnuts keep", "research"));
        assert_eq!(note_lines_of_a_start(&held, test), expected);
        // Newer notes of the kind that are not the person's research take no place of it.
        held.insert(0, note("where figs keep", "research", "you", &[]));
        held.insert(0, note(START_MAP_TITLE, "research", "me", &[START_MAP_TAG]));
        held.insert(
            0,
            note(ENDED_NO_TURN_TITLE, "research", "me", &[ENDED_NO_TURN_TAG]),
        );
        assert_eq!(note_lines_of_a_start(&held, test), expected);
    }

    /// Row start-research-fix-internal-tag-filter: the tags of the notes the starts keep for themselves leave out notes
    /// of the kind the starts write them under, `research`, and no other: a plan, a decision or a result the person
    /// tagged so stands in its start as any other of its kind.
    #[test]
    fn internal_start_tags_only_exclude_research_notes() {
        if std::env::var_os(AS_ONE_START).is_some() {
            main(None, "start", &["--query", "", "--place", "{}"]);
            return;
        }
        let test = "hook::tests::internal_start_tags_only_exclude_research_notes";
        let note = |title: &str, kind: &str, tags: &[&str]| {
            json!({
                "note": title, "title": title, "kind": kind, "writer": "me", "tags": tags
            })
        };
        // Each tag on each kind a start lists, alone and beside a tag of the person's.
        for kind in ["plan", "decision", "result", "research"] {
            for tag in [START_MAP_TAG, ENDED_NO_TURN_TAG] {
                for tags in [&[tag][..], &["project", tag][..]] {
                    let note = note("figs", kind, tags);
                    assert_eq!(kept_by_starts(&note), kind == "research", "{note}");
                }
            }
            assert!(!kept_by_starts(&note("figs", kind, &["project"])));
        }
        // One whole start: of each kind, the newest note is the tagged one.
        let held = [
            note("map every start", "plan", &["project", "start-map"]),
            note("an older plan", "plan", &[]),
            note("maps go at the door", "decision", &["start-map"]),
            note("an older decision", "decision", &[]),
            note("six marks ended", "result", &["start-mark-ended"]),
            note("an older result", "result", &[]),
            note(START_MAP_TITLE, "research", &["start-map"]),
            note(ENDED_NO_TURN_TITLE, "research", &["start-mark-ended"]),
            note("where walnuts keep", "research", &[]),
        ];
        let shown = |title: &str, kind: &str| {
            format!(
                "- note {title}: \"{title}\" (a note of kind {kind}, written by me; your newest {kind}"
            )
        };
        let lines = note_lines_of_a_start(&held, test);
        let (plan, standing) = lines.split_first().unwrap();
        // The plan's line goes on with its version and its text.
        assert!(
            plan.starts_with(&shown("map every start", "plan")),
            "{lines:#?}"
        );
        let expected = [
            shown("maps go at the door", "decision"),
            shown("six marks ended", "result"),
            shown("where walnuts keep", "research"),
        ];
        assert_eq!(standing, expected.map(|line| format!("{line})")));
    }

    /// Row start-project-plan-skip-shown: a project whose newest plan a start shows already, as the person's newest
    /// plan, has no line of its own: the older plan it took the place of never stands as that project's. Every other
    /// project's newest plan has its line as before.
    #[test]
    fn project_plan_line_does_not_show_superseded_plan_when_newest_is_already_shown() {
        if std::env::var_os(AS_ONE_START).is_some() {
            main(None, "start", &["--query", "", "--place", "{}"]);
            return;
        }
        let test = "hook::tests::project_plan_line_does_not_show_superseded_plan_when_newest_is_already_shown";
        let plan = |id: &str, title: &str, project: &str| {
            json!({
                "note": id, "title": title, "kind": "plan", "writer": "me", "tags": ["project", project]
            })
        };
        let held = [
            plan("P2", "map every start by its door", "start-map"),
            plan("P1", "map every start", "start-map"),
            plan("B2", "ship the beta in spring", "beta"),
            plan("B1", "ship the beta", "beta"),
        ];
        let ran = one_start(&held, test);
        // All the start shows, not the notes' lines alone: a project's line is none of those.
        let shown = String::from_utf8(ran.stdout).unwrap();
        assert!(
            ran.status.success(),
            "{shown}{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        // The person's newest plan is P2, and its line goes on with its version and its text.
        let newest = "- note P2: \"map every start by its door\" (a note of kind plan, written by me; your newest plan";
        assert!(shown.lines().any(|l| l.starts_with(newest)), "{shown}");
        // So its project has no line: P1 is not its plan any more.
        assert!(!shown.contains("- project start-map:"), "{shown}");
        // The other project's one line names B2, not B1; and no project's line names P1.
        let projects = shown.lines().filter(|l| l.starts_with("- project "));
        assert_eq!(
            projects.collect::<Vec<_>>(),
            [
                "- project beta: note B2: \"ship the beta in spring\" (a note of kind plan, written by me)"
            ],
            "{shown}"
        );
    }

    #[test]
    fn an_end_keeps_what_was_asked_and_what_was_said() {
        assert_eq!(turn_of("  the walnuts go north  "), "the walnuts go north");
        assert_eq!(
            turn_of("{\"asked\":\"where\",\"said\":\"north\"}"),
            "asked: where\ndone and said: north"
        );
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("t.jsonl");
        let lines = [
            json!({"type": "user", "message": {"content": "first"}}),
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "old"}]}}),
            json!({"type": "user", "message": {"content": [{"type": "text", "text": "where do the walnuts go"}]}}),
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Read"}]}}),
            json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": "x"}]}}),
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "north, by the quince hedge"}]}}),
        ];
        std::fs::write(
            &log,
            lines
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        let stop = json!({"session_id": "s", "transcript_path": log, "hook_event_name": "Stop"})
            .to_string();
        assert_eq!(
            turn_of(&stop),
            "asked: where do the walnuts go\ndone and said: north, by the quince hedge"
        );
    }

    #[test]
    fn an_end_goes_on_only_with_a_turn_of_its_own_session() {
        let one = format!("{OPENED}: 2 lines (note a, note b)\n{SESSION}s-1\n{ASKED}read page 3");
        let two = format!("{OPENED}: 0 lines\n{SESSION}s-2\n{ASKED}read page 3");
        let none = format!("{OPENED}: 0 lines\n{ASKED}read page 3 say which kanji were missed");
        assert_eq!(
            opened_of(&one),
            (Some("s-1".to_string()), Some("read page 3".to_string()))
        );
        assert_eq!(
            opened_of(&none),
            (
                None,
                Some("read page 3 say which kanji were missed".to_string())
            )
        );
        // The same asks, two sessions: each end takes its own session's turn and no other.
        assert!(
            own_turn(Some("s-1"), Some("read page 3"), &one)
                && !own_turn(Some("s-1"), Some("read page 3"), &two)
        );
        assert!(own_turn(Some("s-2"), None, &two) && !own_turn(Some("s-2"), None, &one));
        // No session named: the asks tell the turn apart, and only of a turn opened with no session.
        assert!(own_turn(
            None,
            Some("read page 3 say which kanji were missed"),
            &none
        ));
        assert!(
            !own_turn(None, Some("read page 3"), &none)
                && !own_turn(None, Some("read page 3"), &one)
                && !own_turn(None, None, &none)
        );
        assert!(!own_turn(
            Some("s-1"),
            Some("read page 3 say which kanji were missed"),
            &none
        ));
        assert!(!own_turn(None, Some("read page 3"), "read page 3"));
        // The session comes from the harness's JSON: Claude Code's and Antigravity's fields.
        assert_eq!(
            session_of_input("{\"session_id\":\"cc-1\",\"prompt\":\"x\"}"),
            Some("cc-1".to_string())
        );
        assert_eq!(
            session_of_input("{\"conversationId\":\"agy-1\",\"lastUserInput\":\"x\"}"),
            Some("agy-1".to_string())
        );
        assert_eq!(
            (
                session_of_input("read page 3"),
                Handed::of("{\"session_id\":\"s\",\"asked\":\"a\",\"said\":\"b\"}").session
            ),
            (None, Some("s".to_string()))
        );
        assert_eq!(
            session_named(Some(" s\n1 ".to_string())),
            Some("s 1".to_string())
        );
        assert_eq!(session_named(Some("  ".to_string())), None);
    }

    #[test]
    fn a_transcript_that_could_not_be_read_is_no_empty_answer() {
        // The adapter's reason: the end keeps what was asked and the reason, never an empty "done and said".
        let agy = Handed::of(&json!({"asked": "read the four panels", "unread": "the transcript /x.jsonl could not be read: gone", "session_id": null}).to_string());
        assert_eq!(
            agy.whole(),
            format!(
                "{UNREAD}the transcript /x.jsonl could not be read: gone\nasked: read the four panels"
            )
        );
        let opened = format!("{OPENED}: 0 lines\n{ASKED}read the four panels");
        assert_eq!(
            agy.going_on(&opened),
            format!("{UNREAD}the transcript /x.jsonl could not be read: gone")
        );
        let turn = |texts: &[&str]| json!({"messages": texts.iter().map(|t| json!({"text": t})).collect::<Vec<_>>()});
        let why = Some("the transcript /x.jsonl could not be read: gone".to_string());
        assert_eq!(
            unkept(&turn(&[
                &opened,
                &format!("{}\nwrote: plan n1", agy.going_on(&opened))
            ])),
            why
        );
        assert_eq!(unkept(&turn(&[&agy.whole()])), why);
        // Claude Code's transcript that cannot be read, and no last_assistant_message: not read.
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("gone.jsonl");
        let cc = Handed::of(
            &json!({"session_id": "s", "transcript_path": gone, "prompt": "where"}).to_string(),
        );
        assert!(
            cc.unread.as_deref().is_some_and(
                |why| why.starts_with("the transcript ") && why.contains("could not be read")
            ),
            "{:?}",
            cc.unread
        );
        assert!(cc.whole().starts_with(UNREAD) && cc.whole().ends_with("\nasked: where"));
        // ... with last_assistant_message, what was said is known: the turn is whole.
        let known = Handed::of(&json!({"session_id": "s", "transcript_path": gone, "prompt": "where", "last_assistant_message": "north"}).to_string());
        assert_eq!(
            (known.unread.clone(), known.whole()),
            (None, "asked: where\ndone and said: north".to_string())
        );
        // A transcript that was read and holds no answer is an empty answer, kept whole.
        let empty = Handed::of(&json!({"asked": "where", "said": ""}).to_string());
        assert_eq!(
            (empty.unread.clone(), empty.whole()),
            (None, "asked: where\ndone and said: ".to_string())
        );
        assert_eq!(unkept(&turn(&[&opened, "done and said: "])), None);
        assert_eq!(
            unkept(&turn(&[&format!(
                "{OPENED}: 0 lines\n{ASKED}{UNREAD}is a phrase in my ask"
            )])),
            None
        );
    }

    #[test]
    fn a_post_is_told_again_only_when_another_turn_landed_since_the_head_was_read() {
        let refused = |word: &str| json!({"error": {"code": 1, "message": "refused", "data": {"word": word, "why": "x"}}});
        assert!(
            raced(&refused("talk.shape_refused")),
            "no parent where the room now has turns"
        );
        assert!(
            raced(&refused("gate.stale")),
            "two commits from one reading of the head"
        );
        assert!(
            !raced(&refused("gate.denied")) && !raced(&refused(door::SIGN_THIS_FIRST)),
            "any other refusal stands"
        );
        assert!(
            !raced(&json!({"result": {"answer": "done"}})),
            "a post that landed is not told again"
        );
        let t0 = std::time::Instant::now();
        pause_before(POST_AGAIN);
        assert!(
            t0.elapsed() < std::time::Duration::from_millis(200),
            "no pause of 200 ms or more between two posts"
        );
    }

    /// Row t06-mcp-note-own-session: an end whose session noted its writes books those alone (a note of another session
    /// noted in a COPY of the folder is in no file here); an end whose session noted none books all but the others'.
    #[test]
    fn an_end_whose_session_noted_writes_books_those_alone() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        std::fs::create_dir_all(folder.join(SESSIONS)).unwrap();
        std::fs::write(session_file(folder, "alpha"), "n-alpha\n").unwrap();
        std::fs::write(session_file(folder, "beta"), "n-beta\n").unwrap();
        let alpha = bookable(Some(folder), Some("alpha"));
        assert!(alpha.books("n-alpha"));
        assert!(
            !alpha.books("n-beta"),
            "another session's noted note is not booked"
        );
        assert!(
            !alpha.books("n-copy"),
            "a note noted in a copy of the folder (in no file here) is not booked"
        );
        let gamma = bookable(Some(folder), Some("gamma"));
        assert!(
            gamma.books("n-unnoted") && !gamma.books("n-alpha") && !gamma.books("n-beta"),
            "a session that noted nothing books all but the others'"
        );
        let none = bookable(Some(folder), None);
        assert!(none.books("n-unnoted") && !none.books("n-alpha"));
        assert!(bookable(None, Some("alpha")).books("n-anything"));
    }

    /// Row m3-move-in-kept-turn-names-its-notes: the writes the kit's MCP server noted under the door's own start are
    /// no other session's: an end that noted none (or names no session) books them; the door's own end books its own
    /// alone; another named session's notes stay another's.
    #[test]
    fn the_doors_own_session_is_no_other() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        std::fs::create_dir_all(folder.join(SESSIONS)).unwrap();
        let door = format!("{DOOR_SESSION}42-abcdef");
        std::fs::write(session_file(folder, &door), "n-decision\nn-result\n").unwrap();
        std::fs::write(session_file(folder, "beta"), "n-beta\n").unwrap();
        let none = bookable(Some(folder), None);
        assert!(
            none.books("n-decision")
                && none.books("n-result")
                && none.books("n-unnoted")
                && !none.books("n-beta")
        );
        let gamma = bookable(Some(folder), Some("gamma"));
        assert!(gamma.books("n-decision") && !gamma.books("n-beta"));
        let own = bookable(Some(folder), Some(&door));
        assert!(
            own.books("n-decision")
                && own.books("n-result")
                && !own.books("n-beta")
                && !own.books("n-unnoted")
        );
        let beta = bookable(Some(folder), Some("beta"));
        assert!(
            beta.books("n-beta") && !beta.books("n-decision"),
            "a session that noted its own books those alone"
        );
    }

    /// Row hole-end-without-start-books-its-writes: an end with no open turn of its own names its own session's noted
    /// writes; one that names no session, those of its asks' starts and of the door's starts no longer open (a door whose
    /// mark stands books its own at its end); never another named session's; a turn that names a note books it.
    #[test]
    fn an_end_without_a_start_names_its_sessions_writes() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        std::fs::create_dir_all(folder.join(SESSIONS)).unwrap();
        let (gone, live) = (
            format!("{DOOR_SESSION}41-aaaaaa"),
            format!("{DOOR_SESSION}42-bbbbbb"),
        );
        let asks = format!("{HOOK_SESSION}{}-7-1", asks_digest("count the ledger"));
        std::fs::write(session_file(folder, "named"), "n-named\n").unwrap();
        std::fs::write(session_file(folder, "other"), "n-other\n").unwrap();
        std::fs::write(session_file(folder, &gone), "n-gone\n").unwrap();
        std::fs::write(session_file(folder, &live), "n-live\n").unwrap();
        std::fs::write(session_file(folder, &asks), "n-asks\n").unwrap();
        mark_open(folder, &live);
        let set = |v: &[&str]| {
            v.iter()
                .map(|s| s.to_string())
                .collect::<BTreeSet<String>>()
        };
        assert_eq!(
            noted_without_turn(folder, Some("named"), None, &[]),
            set(&["n-named"])
        );
        assert_eq!(
            noted_without_turn(folder, Some("named"), None, std::slice::from_ref(&gone)),
            set(&["n-gone", "n-named"])
        );
        assert_eq!(
            noted_without_turn(folder, Some("fresh"), None, &[]),
            set(&[]),
            "a named session that noted nothing names nothing"
        );
        assert_eq!(
            noted_without_turn(folder, None, Some("count the ledger"), &[]),
            set(&["n-asks", "n-gone"])
        );
        assert_eq!(
            noted_without_turn(folder, None, Some("other words"), &[]),
            set(&["n-gone"])
        );
        let turn = json!({"messages": [{"text": "asked: x\ndone and said: y\nwrote: observation n-gone, plan n-p"}]});
        assert!(
            books_note(&turn, "n-gone")
                && books_note(&turn, "n-p")
                && !books_note(&turn, "n-named")
        );
        let said = json!({"messages": [{"text": "asked: x\ndone and said: I wrote n-named"}]});
        assert!(
            !books_note(&said, "n-named"),
            "a note named outside a wrote line is not booked"
        );
        let door = json!({"messages": [{"text": format!("{OPENED}: 0 lines\n{SESSION}{live}\nasked: the start at the door")}]});
        assert!(opened_at_door(&door) && !opened_at_door(&said));
    }

    /// Row m3-hook-start-no-session-is-one-start: a start that names no session marks its turn open under a session of
    /// the mark's own, which the kit's server finds as this harness's start and notes its writes under; the session-less
    /// end books them and takes away the mark of its asks, and a mark of other asks stays.
    #[test]
    fn a_start_with_no_session_is_marked_and_its_end_takes_the_mark() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let mine = sessionless_mark("the  lead's\ntask");
        let other = sessionless_mark("another task");
        assert!(
            mine.starts_with(&format!(
                "{HOOK_SESSION}{}-",
                asks_digest("the lead's task")
            )),
            "the same asks give the same digest"
        );
        mark_open(folder, &mine);
        mark_open(folder, &other);
        assert!(
            start_given(folder, None),
            "the mark of a start of this process's own harness is found"
        );
        assert_eq!(
            open_session(folder).map(|s| s.starts_with(HOOK_SESSION)),
            Some(true)
        );
        std::fs::create_dir_all(folder.join(SESSIONS)).unwrap();
        std::fs::write(session_file(folder, &mine), "n-plan\n").unwrap();
        std::fs::write(session_file(folder, "beta"), "n-beta\n").unwrap();
        let none = bookable(Some(folder), None);
        assert!(
            none.books("n-plan") && none.books("n-unnoted") && !none.books("n-beta"),
            "the session-less mark's writes are the session-less end's"
        );
        close_sessionless(folder, Some("the lead's task"));
        assert!(
            !open_file(folder, &mine).exists(),
            "the end of the same asks takes its mark away"
        );
        assert!(
            open_file(folder, &other).exists(),
            "a mark of other asks stays"
        );
        close_sessionless(folder, None);
        assert!(
            !open_file(folder, &other).exists(),
            "an end handed no asks takes the marks of its own harness"
        );
    }

    /// Row hole-orphan-start-mark-closed-quietly: a mark is the mark alone while its start named no room it opened a
    /// turn in, took no door's turn and its session noted no write; its begin time is read from its second line.
    #[test]
    fn a_mark_alone_opened_no_turn() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let bare = "hook-start-cbf29ce484222325-1-2\n1796769480198241222\n1/1\n";
        assert!(opened_no_turn(
            folder,
            "hook-start-cbf29ce484222325-1-2",
            bare
        ));
        assert!(
            !opened_no_turn(folder, "s", &format!("s\n1\n{ROOM_LINE}r-1\n")),
            "a turn opened in a room"
        );
        assert!(
            !opened_no_turn(folder, "s", &format!("s\n1\n{TOOK}{DOOR_SESSION}1-2\n")),
            "a door's turn taken"
        );
        std::fs::create_dir_all(folder.join(SESSIONS)).unwrap();
        std::fs::write(session_file(folder, "w"), "n-1\n").unwrap();
        assert!(
            !opened_no_turn(folder, "w", "w\n1\n"),
            "a session that wrote a note acted"
        );
        assert_eq!(mark_began(bare), "2026-12-08T22:38:00Z");
        assert_eq!(mark_began("s\nnot a moment\n"), "not read");
    }

    /// A live process of another tree than this test's (row hook-resume-one-door-chooser): a
    /// child the test starts, which no [`lineage`] of the test names. Dropped, it is ended and
    /// reaped, on a failed assertion too, so no test leaves it behind.
    struct Stranger(std::process::Child);

    impl Stranger {
        fn start() -> Self {
            let child = Command::new("sleep")
                .arg("600")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            Self(child.expect("a process of no kinship starts"))
        }

        /// The child as [`lineage`] names a process: `<pid>/<its start time>`.
        fn name(&self) -> String {
            let pid = self.0.id();
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).expect("its stat");
            let after = &stat[stat.rfind(')').expect("its stat names its command") + 1..];
            let started = after.split_whitespace().nth(19).expect("its start time");
            format!("{pid}/{started}")
        }
    }

    impl Drop for Stranger {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Row m3-door-start-joins-the-seats-open-turn: the join key is the room. A server told the room joins a live hook
    /// start whose turn stands open there with no kinship; a hook told the room takes the door's turn there and its end
    /// finds the door's start it took; a killed hook start is joined by no room.
    #[test]
    fn the_room_joins_a_door_and_a_hook_of_one_seat() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let here = this_machine();
        let me = lineage().remove(0);
        // a hook start of another process tree (no kinship): its harness lives (this process), its turn open in r-1
        let hook = format!(
            "beta\n1\n111111111/1\n222222222/1\n333333333/1\n{MACHINE}{here}\n{HARNESS}{me}\n"
        );
        std::fs::create_dir_all(folder.join(OPEN_TURNS)).unwrap();
        std::fs::write(open_file(folder, "beta"), &hook).unwrap();
        // at the far end of an ssh (a test run there) every live mark counts by the SSH form's rule: the negatives
        // are looked at only here
        let near = !over_ssh();
        assert!(
            !near || !start_given_in(folder, None, Some("r-1")),
            "a mark that names no room is not joined by the room"
        );
        mark_line(folder, "beta", &format!("{ROOM_LINE}r-1"));
        mark_line(folder, "beta", &format!("{ROOM_LINE}r-1"));
        assert_eq!(
            std::fs::read_to_string(open_file(folder, "beta"))
                .unwrap()
                .matches(ROOM_LINE)
                .count(),
            1,
            "a line is written once"
        );
        assert!(
            !near || !start_given(folder, None),
            "with no room, the kinship's test alone"
        );
        assert!(
            !near || !start_given_in(folder, None, Some("r-2")),
            "another room is not joined"
        );
        assert!(
            start_given_in(folder, None, Some("r-1")),
            "the room joins it whatever the kinship"
        );
        assert!(
            !near || !start_given_in(folder, Some("zeta"), Some("r-1")),
            "a server of a session of its own joins no other's turn by the room"
        );
        let taken = format!(
            "beta\n1\n111111111/1\n{MACHINE}{here}\n{HARNESS}{me}\n{ROOM_LINE}r-1\n{KEPT_BY}{me} {here}\n"
        );
        std::fs::write(open_file(folder, "beta"), &taken).unwrap();
        assert!(
            !near || !start_given_in(folder, None, Some("r-1")),
            "a turn a live server took is another session's"
        );
        if !here.starts_with('-') {
            let left = format!(
                "beta\n1\n111111111/1\n{MACHINE}{here}\n{HARNESS}{me}\n{ROOM_LINE}r-1\n{KEPT_BY}999999999/1 {here}\n"
            );
            std::fs::write(open_file(folder, "beta"), &left).unwrap();
            assert!(
                start_given_in(folder, None, Some("r-1")),
                "a turn whose server ended is joined by the next door"
            );
        }
        if !here.starts_with('-') {
            let dead = format!(
                "beta\n1\n111111111/1\n{MACHINE}{here}\n{HARNESS}999999999/1\n{ROOM_LINE}r-1\n"
            );
            std::fs::write(open_file(folder, "beta"), dead).unwrap();
            assert!(
                !start_given_in(folder, None, Some("r-1")),
                "a killed session's turn is not joined as though alive"
            );
        }
        mark_closed(folder, "beta");
        // the door first: a door's mark of no kinship whose turn stands open in r-1
        // (row hook-resume-one-door-chooser: its server lives, a process this test's lineage does
        // not name, for the one chooser takes no door whose server is gone)
        let stranger = Stranger::start();
        let server = stranger.name();
        assert!(
            lives(&server) && !lineage().contains(&server),
            "a live server of no kinship"
        );
        let door = format!("{DOOR_SESSION}7-abc");
        let text = format!("{door}\n1\n444444444/1\n{server}\n{MACHINE}{here}\n{ROOM_LINE}r-1\n");
        std::fs::write(open_file(folder, &door), text).unwrap();
        assert!(
            !near || resumed::find_adoptable_door(folder, None, None).is_none(),
            "no room, no kinship: not taken"
        );
        assert!(
            !near || resumed::find_adoptable_door(folder, None, Some("r-2")).is_none(),
            "another room: not taken"
        );
        assert_eq!(
            resumed::find_adoptable_door(folder, None, Some("r-1")).as_deref(),
            Some(door.as_str()),
            "the room takes it"
        );
        mark_open(folder, "gamma");
        mark_line(folder, "gamma", &format!("{TOOK}{door}"));
        mark_closed(folder, &door);
        assert!(
            !still_open(folder, &door),
            "the door's server ends no turn a hook took"
        );
        assert_eq!(doors_taken(folder, Some("gamma"), None), vec![door.clone()]);
        // the closing end (row hole-closure-finds-the-door-turn-it-took): a later start took gamma's mark to close it
        let (gamma, closing) = (
            open_file(folder, "gamma"),
            open_file(folder, "gamma").with_extension("4242.closing"),
        );
        std::fs::rename(&gamma, &closing).unwrap();
        assert_eq!(
            doors_taken(folder, Some("gamma"), None),
            vec![door.clone()],
            "the closing end reads the mark taken to close it"
        );
        assert!(
            doors_taken(folder, Some("gam"), None).is_empty(),
            "another session's closing mark is not read"
        );
        std::fs::rename(&closing, &gamma).unwrap();
        let mark = sessionless_mark("fold the heron");
        mark_open(folder, &mark);
        mark_line(folder, &mark, &format!("{TOOK}{door}"));
        assert_eq!(
            doors_taken(folder, None, Some("fold  the heron")),
            vec![door.clone()],
            "a session-less end finds it by its asks"
        );
        assert!(doors_taken(folder, None, Some("another task")).is_empty());
        let opened = format!("{OPENED}: 0 lines\n{SESSION}{door}\n{ASKED}");
        assert!(
            own_turn(Some(&door), None, &opened),
            "the door's turn is found by its session"
        );
    }

    /// The wrapper's start is a hook's for the server its harness starts (row m3-wrapper-start-reaches-the-model): the
    /// wrapper ran the hook (its parent) and the harness, which starts the server from below its own command (a
    /// launcher and its agent); a hook of another harness under the same shell, and a wrapper that is not the server's ancestor, are not.
    #[test]
    fn a_wrapper_that_ran_the_hook_shares_the_harness_of_a_server_below_its_launcher() {
        let hook = ["hook/1", "wrapper/1", "shell/1"];
        // the harness started the server itself, or through its launcher and agent, or a script and a time limit
        assert!(same_harness(
            &["server/1", "harness/1", "wrapper/1", "shell/1"],
            &hook
        ));
        assert!(same_harness(
            &["server/1", "agent/1", "launcher/1", "wrapper/1", "shell/1"],
            &hook
        ));
        assert!(same_harness(
            &[
                "server/1",
                "agent-rs/1",
                "agent/1",
                "limit/1",
                "script/1",
                "wrapper/1"
            ],
            &hook
        ));
        // another harness under the same shell: its hook's parent is that harness, the shell is only both grandparents
        assert!(!same_harness(
            &["server/2", "harness/2", "shell/1"],
            &["hook/3", "harness/3", "shell/1"]
        ));
        assert!(!same_harness(
            &["server/2", "agent/2", "launcher/2", "shell/1"],
            &hook
        ));
        // a harness that runs its hooks directly or through a shell, as before
        assert!(same_harness(
            &["server/4", "harness/4", "shell/1"],
            &["hook/5", "harness/4", "shell/1"]
        ));
        assert!(same_harness(
            &["server/4", "harness/4", "shell/1"],
            &["hook/5", "sh/5", "harness/4"]
        ));
        // the wrapper at any generation above the server (row m3-wrapper-any-generation-is-one-start): 4, 8, 12, 40
        let under = |up: usize, wrapper: &str| -> Vec<String> {
            std::iter::once("server/6".to_string())
                .chain((1..up).map(|i| format!("p{i}/6")))
                .chain([wrapper.to_string(), "shell/1".to_string()])
                .collect()
        };
        for up in [4, 8, 12, 40] {
            assert_eq!(under(up, "wrapper/1")[up], "wrapper/1");
            assert!(
                same_harness(&under(up, "wrapper/1")[..], &hook),
                "the wrapper at generation {up}"
            );
            // another wrapper of the same seat under the same shell: its own start, never this one's
            assert!(
                !same_harness(&under(up, "wrapper/2")[..], &hook),
                "a sibling wrapper at generation {up}"
            );
        }
        // the same pid with another start time is another process: no match
        assert!(!same_harness(
            &under(8, "wrapper/9")[..],
            &["hook/1", "wrapper/1", "shell/1"]
        ));
        // a server with no wrapper above it, under the shell the wrapper runs under: the shell is no wrapper of it
        assert!(!same_harness(
            &["server/7", "agent/7", "launcher/7", "shell/1"],
            &hook
        ));
    }

    /// A start a harness may cut (row m3-start-cut-by-a-harness-still-whole): a short one prints as before; a long one
    /// names its whole length and its parts in its first 1,000 characters, the parts tile it in order and its last
    /// line repeats the length; the partial line stays first.
    #[test]
    fn a_long_start_names_its_length_and_parts_and_ends_with_the_mark() {
        let short = vec![
            "the vault recalls for p (1 lines):".to_string(),
            "- note n: a plan".to_string(),
        ];
        assert_eq!(with_head(short.clone(), &[], false), short);
        let note = json!("n-charter");
        let mut out = vec![
            "partial: not read: x".to_string(),
            "the vault recalls for p (2 lines):".to_string(),
            "- a line".to_string(),
        ];
        let first = "- the charter at this place, note n-charter at its version v, written by p (600 lines):".to_string();
        out.push(first.clone());
        out.extend((0..600).map(|i| format!("  | clause {i} of the charter")));
        out.push("- a line after".to_string());
        let parts = [Part::document(
            &first,
            601,
            "the charter, note n-charter".into(),
            &note,
            None,
        )];
        let shown = with_head(out.clone(), &parts, true);
        let text: String = shown.iter().map(|l| format!("{l}\n")).collect();
        let total = text.chars().count();
        assert_eq!(shown[0], out[0]);
        assert!(
            shown[1].starts_with(&format!("{START_HEAD}{total} characters in all")),
            "{}",
            shown[1]
        );
        assert_eq!(
            shown.last().unwrap(),
            &format!("{START_END}{total} characters in all")
        );
        let heads: Vec<&String> = shown.iter().filter(|l| l.starts_with(START_PART)).collect();
        let lens: Vec<usize> = heads
            .iter()
            .map(|l| {
                l[START_PART.len()..]
                    .split(", ")
                    .nth(1)
                    .unwrap()
                    .split(' ')
                    .next()
                    .unwrap()
                    .parse()
                    .unwrap()
            })
            .collect();
        assert_eq!(lens.iter().sum::<usize>(), total);
        assert!(heads.iter().any(|l| {
            l.contains("the charter, note n-charter; read it again: memory.read_document_at {")
        }));
        let head_end: usize = shown[..2 + heads.len()]
            .iter()
            .map(|l| l.chars().count() + 1)
            .sum();
        assert!(head_end <= 1000, "the head ends at character {head_end}");
        assert_eq!(&shown[2 + heads.len()..shown.len() - 1], &out[1..]);
    }

    /// Row m3-cut-start-every-part-has-a-read: many parts with long calls after a partial line of 400 characters: the
    /// head stands whole inside the first 2,000 characters, names every part and the ONE call that prints the whole
    /// map; the map names each part's call as it is run, the table's place in its form.
    #[test]
    fn a_head_of_many_parts_stays_inside_what_a_harness_shows() {
        let partial = format!(
            "{PARTIAL}not read: {}",
            "x".repeat(400 - PARTIAL.len() - 10)
        );
        let mut out = vec![
            partial.clone(),
            "the vault recalls for p (9 lines):".to_string(),
        ];
        let mut parts = Vec::new();
        let table =
            r#"{"world": "01aa", "project": "Whole", "facet": "Whole", "relationship": "Whole"}"#;
        for k in 0..30 {
            let first = format!("- block {k} of the recall, a line that names it");
            out.push(first.clone());
            out.extend((0..40).map(|i| format!("  | line {i} of block {k}")));
            let at = if k % 2 == 0 { Some(table) } else { None };
            parts.push(Part::of(
                &first,
                41,
                format!("the block {k} of the recall, with a long name that a short head cuts"),
                "tasks.list",
                &format!("{{\"asked\":\"{}\",\"count\":16}}", "0".repeat(66)),
                at,
            ));
        }
        let door_read = format!(
            "memory.read_document_at {{\"document\":{{\"entity\":\"{}\",\"fork\":null}},\"at\":null}}",
            "0".repeat(66)
        );
        let (shown, map) = with_map(out.clone(), &parts, true, &door_read);
        assert_eq!(shown[0], partial);
        let heads: Vec<&String> = shown
            .iter()
            .skip(1)
            .take_while(|l| l.starts_with(START_HEAD) || l.starts_with(START_PART))
            .collect();
        let head_end: usize = shown[..1 + heads.len()]
            .iter()
            .map(|l| l.chars().count() + 1)
            .sum();
        assert!(
            head_end <= START_SHOWN,
            "the head ends at character {head_end}"
        );
        assert!(
            heads[0].ends_with(&format!("{READ_AGAIN}{door_read}")),
            "{}",
            heads[0]
        );
        assert_eq!(heads.len(), 1 + 30 + 4, "{heads:?}");
        assert_eq!(map.len(), heads.len());
        assert!(
            map[1..]
                .iter()
                .zip(&heads[1..])
                .all(|(m, h)| m.split(": ").next() == h.split(": ").next())
        );
        assert!(map.iter().any(|l| l.ends_with(&format!(
            "{READ_AGAIN}tasks.list --place {} {{\"asked\":\"{}\",\"count\":16}}",
            serde_json::from_str::<Value>(table).unwrap(),
            "0".repeat(66)
        ))));
        let text: String = shown.iter().map(|l| format!("{l}\n")).collect();
        assert_eq!(
            shown.last().unwrap(),
            &format!("{START_END}{} characters in all", text.chars().count())
        );
    }

    /// Row m3-start-at-the-door-green-on-the-head: a few parts whose calls carry long ids put the head with every call
    /// past 1,000 characters, inside 2,000: it is shortened to stand within the first 1,000 and names the map.
    #[test]
    fn a_head_of_a_few_long_calls_stays_within_its_first_thousand() {
        let id = "1".repeat(66);
        let mut out = vec!["the vault recalls for p (9 lines):".to_string()];
        let mut parts = Vec::new();
        for k in 0..5 {
            let first = format!("- block {k} of the recall, note {id}");
            out.push(first.clone());
            out.extend((0..400).map(|i| format!("  | line {i} of block {k}")));
            parts.push(Part::document(
                &first,
                401,
                format!("the block {k}, note {id}"),
                &json!(id),
                None,
            ));
        }
        let (shown, map) = with_map(out, &parts, false, &format!("{MAP_TOOL} {{}}"));
        let heads: Vec<&String> = shown
            .iter()
            .take_while(|l| l.starts_with(START_HEAD) || l.starts_with(START_PART))
            .collect();
        let head_end: usize = heads.iter().map(|l| l.chars().count() + 1).sum();
        assert!(
            head_end <= START_HEAD_WITHIN,
            "the head ends at character {head_end}"
        );
        assert!(
            heads[0].ends_with(&format!("{MAP_TOOL} {{}}")),
            "{}",
            heads[0]
        );
        assert_eq!(map.len(), heads.len());
        let map_end: usize = map.iter().map(|l| l.chars().count() + 1).sum();
        assert!(
            map_end > START_HEAD_WITHIN && map_end <= START_SHOWN,
            "the head with every call ends at {map_end}"
        );
    }

    #[test]
    fn machine_fallback_and_proc_self_lineage_identify_local_dead_harness() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("no-machine-id");
        let empty = dir.path().join("empty-machine-id");
        let fixed = dir.path().join("machine-id");
        let boot = dir.path().join("boot-id");
        std::fs::write(&empty, "  \n").unwrap();
        std::fs::write(&fixed, "abc123\n").unwrap();
        std::fs::write(&boot, "boot-uuid-1\n").unwrap();

        assert_eq!(
            machine_from(missing.to_str().unwrap(), boot.to_str().unwrap()),
            "- boot-uuid-1"
        );
        assert_eq!(
            machine_from(empty.to_str().unwrap(), boot.to_str().unwrap()),
            "- boot-uuid-1"
        );
        assert_eq!(
            machine_from(fixed.to_str().unwrap(), boot.to_str().unwrap()),
            "abc123 boot-uuid-1"
        );
        assert_eq!(
            machine_from(missing.to_str().unwrap(), missing.to_str().unwrap()),
            "- -"
        );
        assert_eq!(
            machine_from(fixed.to_str().unwrap(), missing.to_str().unwrap()),
            "abc123 -"
        );

        assert!(same_machine("m1", "b1", "m1", "b1"));
        assert!(same_machine("m1", "b1", "m1", "b2"));
        assert!(!same_machine("m1", "b1", "m2", "b1"));
        assert!(!same_machine("m1", "b1", "m2", "b2"));
        assert!(same_machine("-", "b1", "-", "b1"));
        assert!(same_machine("-", "b1", "m1", "b1"));
        assert!(same_machine("m1", "b1", "-", "b1"));
        assert!(same_machine("b1", "b1", "m1", "b1"));
        assert!(same_machine("m1", "b1", "b1", "b1"));
        assert!(same_machine("-", "b1", "b1", "b1"));
        assert!(same_machine("b1", "b1", "-", "b1"));
        assert!(!same_machine("-", "b1", "m1", "b2"));
        assert!(!same_machine("b1", "b1", "m1", "b2"));
        assert!(!same_machine("-", "-", "-", "-"));

        let here = this_machine();
        let (_, our_boot) = here.split_once(' ').unwrap();
        assert_ne!(
            our_boot, "-",
            "Linux /proc/sys/kernel/random/boot_id is readable"
        );
        let me = lineage().remove(0);
        let (pid_str, _) = me.split_once('/').unwrap();
        assert_eq!(pid_str.parse::<u32>().unwrap(), self_proc_pid());

        let unknown_mark = format!("s1\n1\n{me}\n{MACHINE}- {our_boot}\n{HARNESS}999999999/1\n");
        let legacy_boot_mark =
            format!("s1\n1\n{me}\n{MACHINE}{our_boot} {our_boot}\n{HARNESS}999999999/1\n");
        let known_m1_mark =
            format!("s1\n1\n{me}\n{MACHINE}machine-1 {our_boot}\n{HARNESS}999999999/1\n");
        assert!(harness_gone(&unknown_mark, Some(0)).is_some());
        assert!(harness_gone(&legacy_boot_mark, Some(0)).is_some());

        let here_known_1 = format!("machine-1 {our_boot}");
        let here_known_2 = format!("machine-2 {our_boot}");
        let here_unknown = format!("- {our_boot}");
        assert!(harness_gone_on(&unknown_mark, Some(0), &here_known_1).is_some());
        assert!(harness_gone_on(&legacy_boot_mark, Some(0), &here_known_1).is_some());
        assert!(harness_gone_on(&known_m1_mark, Some(0), &here_unknown).is_some());
        assert_eq!(
            harness_gone_on(&known_m1_mark, Some(0), &here_known_2),
            None,
            "distinct known machine ids on same boot must defer"
        );

        let far_boot = format!("s1\n1\n{me}\n{MACHINE}- other-boot\n{HARNESS}999999999/1\n");
        assert_eq!(
            harness_gone(&far_boot, Some(0)),
            None,
            "unknown machine with another boot defers to beat bound"
        );

        let dead_server_unknown =
            format!("{DOOR_SESSION}1\n1\n{me}\n999999999/1\n{MACHINE}- {our_boot}\n");
        let dead_server_legacy =
            format!("{DOOR_SESSION}1\n1\n{me}\n999999999/1\n{MACHINE}{our_boot} {our_boot}\n");
        let dead_server_m1 =
            format!("{DOOR_SESSION}1\n1\n{me}\n999999999/1\n{MACHINE}machine-1 {our_boot}\n");
        assert!(server_gone(&dead_server_unknown, Some(0)).is_some());
        assert!(server_gone_on(&dead_server_unknown, Some(0), &here_known_1).is_some());
        assert!(server_gone_on(&dead_server_legacy, Some(0), &here_known_1).is_some());
        assert!(server_gone_on(&dead_server_m1, Some(0), &here_unknown).is_some());
        assert_eq!(
            server_gone_on(&dead_server_m1, Some(0), &here_known_2),
            None
        );

        let dead_keeper_unknown = format!("{KEPT_BY}999999999/1 - {our_boot}\n");
        let dead_keeper_legacy = format!("{KEPT_BY}999999999/1 {our_boot} {our_boot}\n");
        let dead_keeper_m1 = format!("{KEPT_BY}999999999/1 machine-1 {our_boot}\n");
        assert!(!kept_by_live(&dead_keeper_unknown));
        assert!(!kept_by_live_on(&dead_keeper_unknown, &here_known_1));
        assert!(!kept_by_live_on(&dead_keeper_legacy, &here_known_1));
        assert!(!kept_by_live_on(&dead_keeper_m1, &here_unknown));
        assert!(kept_by_live_on(&dead_keeper_m1, &here_known_2));
    }
}
