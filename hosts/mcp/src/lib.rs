//! The door over MCP (M2 step 2; canon ARCH-0028, the MCP surface for an outside agent): a harness (Claude Code,
//! Antigravity) starts `oneiron --as <key folder> mcp` with the door's path in `ONEIRON_DOOR`, and speaks MCP to it on
//! the standard input and output, one JSON-RPC message a line. It answers `initialize`, `ping`, `tools/list` and
//! `tools/call` by asking the door, each call proved by the key in that folder: the harness speaks as that key's
//! person, and as nobody else.
//!
//! `tools/list` projects `pack.list_verbs`, asked as that person. With Code Mode installed,
//! `execute` and `resume` take their fields directly (`run_ref` for `run`; `execute` needs its `code`
//! alone) and speak text where a run's bytes are UTF-8, and beside `execute` the server's own tool
//! `help` gives the guide to its programs ([`host_node::code_mode_guide`]), the verbs that person's
//! Grant gives and the fields of one. The text of a reply of the two is the run's own (row
//! mcp-execute-reply-is-the-programs-text): a finished run's output and nothing else, the state, error
//! and run id of any other; the structured copy keeps every field, and a board update stands in it
//! alone. Without Code Mode, or
//! with `--full`, the list holds all the verbs that person's Grant can call:
//! the Gate says of each listed verb whether the caller's Grant gives its power (`granted`), and the Owner's key
//! lists them all. A verb in force whose body is not here (its pack stands under another declaration than the program
//! links, and waits on the Owner's `pack.accept_upgrade`) is listed too, its description starting with one sentence
//! that says so; its call is refused by the Gate, `gate.not_available_here` (row hole-verbs-listed-when-passed-on).
//! Nothing is refused here for it: a call of a verb that is not listed, by its name, goes to the
//! door as any other and the Gate judges it. A tool's name is its verb's with each `.` written `_` (harnesses take
//! no dot in a tool's name); its arguments are `{"args": <the verb's input form as JSON>, "place": <a place as
//! JSON>}`, and the schema of `args` is the fields of that form with their types and which are required, read off
//! the form's own type (`host_node::forms::Forms::schema`; the program hands its linked packs' forms). A done call
//! comes back as its answer, output and receipt; a held one as its hold; a refused one as the tool's error in the
//! Gate's own words. The surface keeps no authority of its own and adds no refusal, confirm or cap:
//! every refusal is the Gate's (or the door's, for arguments that are not the verb's form).
//!
//! THE REPLY BUDGET (row hole-reply-budget): a harness shows a tool reply inline only up to a size (Antigravity with
//! the sandbox on writes a longer one to a file the seat may not read), so the server holds a budget in bytes
//! (`--reply-budget`, else `ONEIRON_REPLY_BUDGET`, else 8000; 0 turns it off). The budget counts EVERY byte of the
//! reply as the harness receives it (row hole-doc-read-inline): the whole JSON-RPC line, its text as escaped there and
//! the structured copy of the answer beside it (`structuredContent`, the same answer once more). A reply whose line is
//! over it only by that copy comes whole as its text, the copy left out (row hole-room-newest-door-red-on-head); a board
//! update that stood in the copy alone comes with the next reply. A reply
//! whose line without the copy is over it comes back as its first part, FIRST in it one line that says how many bytes are left and names the cursor; the
//! server's own tool `reply_more` (its one field: the cursor) gives the next part the same way until none is left.
//! Nothing is dropped, summarized or reordered: the parts joined, each without its first line, are the reply's text
//! byte for byte (a part ends on a character's edge), and the line of each part is within the budget. The cursors are this process's own and name the eight newest
//! long replies; an older cursor is refused with the word to call the tool again. A reply within the budget is unchanged.
//!
//! THE MODEL VIEW (row mcp-shows-vault-ids-for-models): with `--reply-view model` (else `ONEIRON_REPLY_VIEW`) a tool's
//! reply shows the vault's short IDs where the door gives them, in its text, its structured copy and its parts alike,
//! and so does the start at the door; a call that names a `view` beside its args has that one. The view is `whole`
//! where nothing says otherwise: a reply holds full IDs, and the door is asked nothing more (`model_reply`).
//!
//! THE START AT THE DOOR (row m3-start-at-the-door-with-no-hook): a harness with no start hook (prime-agent has none)
//! gives its seat no start: no charter, no carried words, no asks. So the server started from the command line gives
//! the start itself when no hook gave it in this session ([`host_node::hook::start_given`]: the key folder's mark of a
//! hook start of this harness session): it runs `hook start` as the seat, under a session of its own
//! ([`host_node::hook::DOOR_SESSION`]: the turn opened in the seat's room, what was carried shown as at a session's
//! first start), and gives the start's first [`START_SHOWN`] characters, after one line ([`DOOR_START`]) that says how
//! many of how many: a long start's first characters are its head, the whole's length and its parts in order with the
//! ONE call that reads each (row m3-start-cut-by-a-harness-still-whole). It gives them in `initialize`'s instructions and
//! once more in the first tool reply of the session, as a second text after the reply's own (whose first text is as
//! before; the budget counts both), and in that reply's structured copy under [`START_FIELD`] beside the answer's own
//! fields (row m3-sol-door-start-keeps-its-turn: prime-agent's REPL hands its agent the structured copy alone); no
//! later reply carries it. A first reply that is over the budget with it comes in parts, and its first part is still
//! ONE text alone within the budget (row hole-reply-budget-with-the-door-start: a seat that reads its replies inline
//! reads that one text): the start stands inside it on its first line, after the part's words, as one JSON string
//! ([`start_on_one_line`]), counted in the budget; the parts joined, each without its first line, are the reply. That
//! holds for a start given at the first reply alone; a session whose instructions held the start (the word
//! [`START_WORD`]) gets it in its first reply as the second text after the reply's own, a long reply's first part
//! too, the budget counting both, so that the seat reads the instructions' start word for word once more
//! ([`Replies::budgeted_beside`], row m3-door-start-no-hook-starts-once). A hook that gave the start before the instructions, or before the first reply, gives the seat the only one. Nothing is cut silently.
//!
//! ONE START FOR A HOOKED SEAT (row m3-hooked-seat-gets-one-start): a harness may connect its MCP servers before its
//! start hook runs (Claude Code may), and the SSH form's server and hooks share no process. So the instructions hold
//! the start only when the kit's MCP entry says the door gives it, the word [`START_WORD`] after `mcp`, which
//! tools/m2/attach.sh writes only for a harness with no hook and no wrapper; an entry without it (every kit attached
//! before this row) answers `initialize` as before the door's row. The first tool reply still carries the start when no
//! hook gave it by then (a seat whose hook never ran gets it there); a hook start that comes after the door's start
//! gives none ([`host_node::hook::GIVEN_AT_DOOR`]). In the SSH form the seat's own start mark in its key folder on the
//! vault's host tells it, where no `ONEIRON_SESSION` is handed on. When the server ends (its input closes, or SIGTERM,
//! SIGINT or SIGHUP) it ends the turn its own start opened in the seat's room by `hook end`, as a harness's hook end
//! does; a server killed without an end leaves that turn open.

mod board;
mod current;
pub mod http;
mod model_reply;
mod projection;

use host_door_client::{self as door, OwnKey};
use host_node::forms::{Forms, WalkForms};
use host_node::hook::{
    AS_VAR, DOOR_SESSION, MAP_TOOL, PLACE_VAR, REPLY_VIEW_VAR, SESSION_VAR, START_MAP,
};
use model_reply::{VIEW_FIELD, View};
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// The MCP revisions this server speaks, newest first; `initialize` answers the one the client asks for when it is
/// here, else the newest. Every one is served alike: tools alone, no batch, no stream.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The verb whose answer is the list of tools: every verb in force at the door, as the caller is told it.
pub const LIST_VERBS: &str = "pack.list_verbs";

/// The variable that sets the reply budget in bytes (`--reply-budget` names it on the command line); 0 turns it off.
pub const BUDGET_VAR: &str = "ONEIRON_REPLY_BUDGET";

/// The reply budget when nothing sets it: bytes of a tool reply, as its line is sent, that a harness shows inline
/// (row hole-doc-read-inline: ja-ocr's lead read a plan of 8,251 characters inline and one of 9,296 not).
pub const DEFAULT_BUDGET: usize = 8_000;

/// How many long replies the server holds for `reply_more`: the newest ones.
pub const HELD_REPLIES: usize = 8;

/// The server's own tool that gives the next part of a long reply.
pub const MORE_TOOL: &str = "reply_more";

/// The word of a kit's MCP entry, after `mcp`, that says the door gives the start in `initialize`'s instructions: a
/// harness with no start hook and no wrapper (row m3-hooked-seat-gets-one-start).
pub const START_WORD: &str = "--start-at-door";

const FULL_WORD: &str = "--full";

/// `<program> [--as <folder>] mcp [--full] [--start-at-door] [--place <json>] [--door <path>]
/// [--reply-budget <bytes>] [--reply-view model|whole]`, when the command line is that; `None` for any
/// other command line, which is the host program's. The key folder is `--as`, else `ONEIRON_AS` (as the hooks read
/// it); with neither, each call is proved by this machine's key, on the Owner's side of the door, as `call` is. The
/// place is the one a tool call takes when it names none (also `ONEIRON_PLACE`); the door is `ONEIRON_DOOR` unless
/// `--door` names it. `walks` gives the forms of the packs the program links (the core's are walked always): a
/// tool's schema is read off them.
pub fn command(args: &[String], walks: impl FnOnce() -> Vec<WalkForms>) -> Option<ExitCode> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (folder, rest) = match words.as_slice() {
        ["mcp", rest @ ..] => (None, rest),
        ["--as", folder, "mcp", rest @ ..] => (Some(*folder), rest),
        _ => return None,
    };
    let from_env = std::env::var(AS_VAR).ok().filter(|f| !f.trim().is_empty());
    let folder = folder.map(str::to_string).or(from_env);
    let mut place = std::env::var(PLACE_VAR)
        .ok()
        .filter(|p| !p.trim().is_empty());
    let mut at = door::found_door();
    let mut budget = std::env::var(BUDGET_VAR)
        .ok()
        .filter(|b| !b.trim().is_empty());
    let mut view = std::env::var(REPLY_VIEW_VAR)
        .ok()
        .and_then(|word| View::named(&word));
    let at_initialize = rest.contains(&START_WORD);
    let full = rest.contains(&FULL_WORD);
    let rest: Vec<&str> = rest
        .iter()
        .copied()
        .filter(|w| !matches!(*w, START_WORD | FULL_WORD))
        .collect();
    for pair in rest.chunks(2) {
        match pair {
            ["--place", text] => place = Some((*text).to_string()),
            ["--door", path] => at = Some(PathBuf::from(path)),
            ["--reply-budget", bytes] => budget = Some((*bytes).to_string()),
            ["--reply-view", word] if View::named(word).is_some() => view = View::named(word),
            _ => {
                eprintln!(
                    "usage: [--as <key folder>] mcp [{FULL_WORD}] [{START_WORD}] [--place <json>] \
                     [--door <path>] [--reply-budget <bytes>] [--reply-view model|whole] (the door \
                     is {} unless --door names it. The budget is {BUDGET_VAR}, else \
                     {DEFAULT_BUDGET}. 0 turns it off. The view is {REPLY_VIEW_VAR}, else whole)",
                    door::DOOR_VAR,
                );
                return Some(ExitCode::from(2));
            }
        }
    }
    let budget = match budget.map(|b| b.trim().parse::<usize>()) {
        None => DEFAULT_BUDGET,
        Some(Ok(bytes)) => bytes,
        Some(Err(e)) => {
            eprintln!("the reply budget is no count of bytes: {e}");
            return Some(ExitCode::from(2));
        }
    };
    if let Some(text) = &place
        && let Err(e) = serde_json::from_str::<&RawValue>(text)
    {
        eprintln!("the place is no JSON: {e}");
        return Some(ExitCode::from(2));
    }
    let Some(at) = at else {
        eprintln!(
            "host.no_door: set {} to the socket of the door (or name it with --door)",
            door::DOOR_VAR
        );
        return Some(ExitCode::from(2));
    };
    let key = match folder
        .as_ref()
        .map(|f| OwnKey::open(Path::new(f)))
        .transpose()
    {
        Ok(key) => key,
        Err(e) => {
            eprintln!("{e}");
            return Some(ExitCode::from(1));
        }
    };
    let server = Server {
        door: at,
        key,
        folder: folder.map(PathBuf::from),
        place,
        forms: Forms::walked(&walks()),
    };
    ends_on_signal();
    beats(server.folder.clone());
    let stdin = io::stdin();
    let mut replies = Replies::new(budget).giving_start(at_initialize);
    replies.full = full;
    replies.view = view.unwrap_or_default();
    let served = server.serve_within(&replies, stdin.lock(), io::stdout().lock());
    end_door_start();
    match served {
        Ok(()) => Some(ExitCode::SUCCESS),
        Err(e) => {
            eprintln!("host.mcp: {e}");
            Some(ExitCode::from(1))
        }
    }
}

/// One server: the door it asks, the key its calls are proved by (none: this machine's) and the folder that key is
/// in, the place a call takes when it names none, and the forms a tool's schema is read off. Its reply budget and
/// the long replies it holds are the session's ([`Replies`], held by [`Server::serve_within`] for as long as the
/// input lasts).
pub struct Server {
    pub door: PathBuf,
    pub key: Option<OwnKey>,
    /// The key folder (row t06-mcp-note-own-session): in a harness session (`ONEIRON_SESSION`), a note a tool call
    /// wrote is noted there as that session's, as `call` notes it, so that `hook end` books it to that session alone.
    pub folder: Option<PathBuf>,
    pub place: Option<String>,
    pub forms: Forms,
}

thread_local! {
    static HTTP_DISPATCH: Cell<bool> = const { Cell::new(false) };
}

struct HttpDispatchGuard(bool);

impl HttpDispatchGuard {
    fn enter() -> Self {
        Self(HTTP_DISPATCH.with(|flag| flag.replace(true)))
    }
}

impl Drop for HttpDispatchGuard {
    fn drop(&mut self) {
        HTTP_DISPATCH.with(|flag| flag.set(self.0));
    }
}

fn in_http_dispatch() -> bool {
    HTTP_DISPATCH.with(Cell::get)
}

fn effective_door_start(replies: &Replies) -> DoorStart {
    if in_http_dispatch() {
        DoorStart::Off
    } else {
        replies.door_start()
    }
}

/// A [`Server`] verified to hold an enrolled seat key (never implicit-machine `ask_raw`)
/// and a bound non-empty JSON object place. Only [`Server::keyed`] constructs one.
pub(crate) struct KeyedServer<'a> {
    server: &'a Server,
    _key: &'a OwnKey,
    place: Value,
}

impl KeyedServer<'_> {
    pub(crate) fn place_matches(&self, requested: &Value) -> bool {
        requested == &self.place
    }

    pub(crate) fn answer(&self, replies: &Replies, line: &str, value: &Value) -> Option<String> {
        let _guard = HttpDispatchGuard::enter();
        if let Some(answer) = current::answered(self.server, replies, line, value) {
            return answer;
        }
        self.server.answer_legacy(replies, line, value)
    }
}

/// The reply budget in bytes (0: none) and the newest long replies, each by its id, for `reply_more`; and the start at
/// the door, which this session gives once.
pub struct Replies {
    pub budget: usize,
    stamp: String,
    held: RefCell<(u64, VecDeque<Held>)>,
    /// The long replies of revision 2026-07-28 (row mcp-version-on-each-request), held apart from the legacy ones:
    /// each handle names the reader it was cut for ([`current`]).
    pages: RefCell<(u64, VecDeque<Held>)>,
    board: RefCell<board::Stream>,
    start: RefCell<DoorStart>,
    at_initialize: bool,
    full: bool,
    /// The view of a reply whose call names none.
    view: View,
}

struct Held {
    id: String,
    text: String,
    board: Option<Value>,
}

/// The start at the door in a session: not given by this server (`Off`, as a server made in code is), not yet asked,
/// given in the instructions and owed to the first tool reply (its text, as shown), or done with (given twice, or a hook
/// gave it). `session` is the one its `hook start` named.
#[derive(Clone, Debug, PartialEq)]
pub enum DoorStart {
    Off,
    Unasked,
    Owed(String),
    Done,
}

/// How many characters of the start the door gives (the first ones; a longer start's head is in them): every harness
/// measured shows a start whole this far (HOOK-START-LENGTH.md of the lane: Claude Code's preview of a long one).
pub const START_SHOWN: usize = 2000;

/// The first words of the line before the start the door gives.
pub const DOOR_START: &str = "THE START AT THE DOOR";

/// The field of the first reply's structured copy that holds the start the door gives (beside its text after the
/// reply's own), for a harness that hands its agent the structured copy alone (row m3-sol-door-start-keeps-its-turn).
pub const START_FIELD: &str = "start_at_the_door";

impl Replies {
    pub fn new(budget: usize) -> Replies {
        // this process's own mark in every cursor, so a cursor of another run of the server names nothing here
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64 ^ d.as_secs())
            .unwrap_or(0);
        let stamp = format!(
            "{:06x}",
            (nanos ^ u64::from(std::process::id()).rotate_left(20)) & 0xff_ffff
        );
        Replies {
            budget,
            stamp,
            held: RefCell::new((0, VecDeque::new())),
            pages: RefCell::new((0, VecDeque::new())),
            board: RefCell::new(board::Stream::new()),
            start: RefCell::new(DoorStart::Off),
            at_initialize: false,
            full: false,
            view: View::default(),
        }
    }

    /// The same session, giving the start at the door once (the server of the command line): in the first tool reply
    /// when no hook gave it, and in `initialize`'s instructions too when `at_initialize` (the kit's entry says
    /// [`START_WORD`]).
    pub fn giving_start(mut self, at_initialize: bool) -> Replies {
        *self.start.borrow_mut() = DoorStart::Unasked;
        self.at_initialize = at_initialize;
        self
    }

    /// The session the door's own start names: this process's.
    pub fn door_session(&self) -> String {
        format!("{DOOR_SESSION}{}-{}", std::process::id(), self.stamp)
    }

    /// Where the start at the door stands in this session.
    pub fn door_start(&self) -> DoorStart {
        self.start.borrow().clone()
    }

    /// A tool's result as the harness gets it in the answer to the request `asked`: unchanged when its whole line is
    /// within the budget; its text whole without the structured copy when that line is within it; else its first part
    /// (one text, no structured copy, its line within the budget), the whole text held for `reply_more`.
    pub fn budgeted(&self, asked: &Value, result: Value) -> Value {
        self.budgeted_with(asked, result, None)
    }

    /// The same, with `extra` (the start at the door): a reply within the budget with it carries it as one text more
    /// after the reply's own and in its structured copy; a reply over the budget comes in parts as any long reply, and
    /// its first part stays ONE text alone (row hole-reply-budget-with-the-door-start: a seat that reads its replies
    /// inline reads that one text): the start stands inside it, on its first line after the words of the part
    /// ([`start_on_one_line`]), and the budget counts it, so that part's slice of the reply is that much shorter. The
    /// parts joined, each without its first line, are still the reply byte for byte.
    pub fn budgeted_with(&self, asked: &Value, result: Value, extra: Option<&str>) -> Value {
        self.budgeted_shaped(asked, result, extra, false)
    }

    /// THE START BESIDE THE FIRST PART (row m3-door-start-no-hook-starts-once): the same, for a session whose
    /// instructions gave the start (the entry's word [`START_WORD`]): its first tool reply carries that start once more
    /// as one text after the reply's own, a long reply's first part too, the budget counting both (that part's slice
    /// of the reply is that much shorter; the line stays within the budget). Such a seat read the start in the
    /// instructions already, and reads the same start word for word after the reply's own text
    /// (tools/m3/start_at_the_door_with_no_hook.sh). A budget too small for the start beside a part's line and a
    /// slice of the reply gives the shape of [`Replies::budgeted_with`] (the start inside the one text, cut to stand).
    pub fn budgeted_beside(&self, asked: &Value, result: Value, start: &str) -> Value {
        self.budgeted_shaped(asked, result, Some(start), true)
    }

    fn budgeted_shaped(
        &self,
        asked: &Value,
        result: Value,
        extra: Option<&str>,
        beside: bool,
    ) -> Value {
        let with_extra = |mut result: Value| {
            if let (Some(extra), Some(content)) = (
                extra,
                result.get_mut("content").and_then(Value::as_array_mut),
            ) {
                content.push(json!({"type": "text", "text": extra}));
            }
            // THE START IN THE STRUCTURED COPY (row m3-sol-door-start-keeps-its-turn): a harness that hands its agent
            // the structured copy alone (prime-agent's REPL prefers it to the texts) gets the start there too
            if let (Some(extra), Some(copy)) = (
                extra,
                result
                    .get_mut("structuredContent")
                    .and_then(Value::as_object_mut),
            ) {
                copy.insert(START_FIELD.into(), json!(extra));
            }
            result
        };
        let long = match result
            .get("content")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        {
            Some([only])
                if self.budget > 0
                    && line_of(asked, &with_extra(result.clone())).len() > self.budget =>
            {
                only.get("text").and_then(Value::as_str).map(str::to_string)
            }
            _ => None,
        };
        let Some(text) = long else {
            return with_extra(result);
        };
        // THE TEXT WHOLE WITHOUT ITS COPY (row hole-room-newest-door-red-on-head): a reply whose line is over the budget
        // only by its structured copy comes whole as its text (with the door's start when it carries one), the copy left
        // out and no reply_more line; only a reply whose own line is over the budget comes in parts
        let mut alone = with_extra(result.clone());
        if let Some(fields) = alone.as_object_mut() {
            fields.remove("structuredContent");
        }
        if line_of(asked, &alone).len() <= self.budget {
            return alone;
        }
        let failed = result.get("isError").cloned().unwrap_or(json!(false));
        let mut held = self.held.borrow_mut();
        held.0 += 1;
        let id = format!("r{}-{}", held.0, self.stamp);
        let room = self.room(asked, &failed);
        // the start beside the part: the room left with it as a second text, when a part's line and a slice still stand
        let beside = extra.filter(|_| beside).and_then(|start| {
            let room = self.budget.saturating_sub(line_of(asked, &json!({"content": [{"type": "text", "text": ""}, {"type": "text", "text": start}], "isError": failed})).len());
            (room >= part_line_width(&id, &text) + MIN_SLICE).then_some((start, room))
        });
        let content = match beside {
            Some((start, room)) => {
                json!([{"type": "text", "text": part(&id, &text, 0, room)}, {"type": "text", "text": start}])
            }
            None => {
                let said = extra.map(|start| {
                    start_carried(
                        &mut held,
                        &self.stamp,
                        start,
                        room.saturating_sub(
                            part_line_width(&id, &text) + sent_width(' ') + MIN_SLICE,
                        ),
                    )
                });
                json!([{"type": "text", "text": part_said(&id, &text, 0, room, said.as_deref())}])
            }
        };
        let board = board::in_text(&result);
        held.1.push_back(Held { id, text, board });
        while held.1.len() > HELD_REPLIES {
            held.1.pop_front();
        }
        json!({"content": content, "isError": failed})
    }

    /// The bytes a part's text may take, escaped as it is sent, in the line of the answer to `asked`.
    fn room(&self, asked: &Value, failed: &Value) -> usize {
        self.budget.saturating_sub(
            line_of(
                asked,
                &json!({"content": [{"type": "text", "text": ""}], "isError": failed}),
            )
            .len(),
        )
    }

    /// What `reply_more` answers for a cursor in the request `asked`: the next part, or a refusal that says why and
    /// what to do.
    pub fn more(&self, asked: &Value, cursor: &str) -> Value {
        let refused = |why: String| {
            refused_result(&why, json!({"word": "reply_more.refused", "message": why}))
        };
        let Some((id, at)) = cursor
            .rsplit_once('@')
            .and_then(|(id, at)| Some((id, at.parse::<usize>().ok()?)))
        else {
            return refused(format!(
                "reply_more.refused: {cursor:?} is no cursor: a cursor is what the first line of a part names (as r1-{}@12000)",
                self.stamp
            ));
        };
        let held = self.held.borrow();
        match held.1.iter().find(|h| h.id == id).map(|h| (&h.id, &h.text)) {
            None => refused(format!(
                "reply_more.refused: the cursor {cursor} is of a long reply this server does not hold: it holds the {HELD_REPLIES} newest, for as long as it runs. Call the tool again: its reply comes with a new cursor"
            )),
            Some((_, text)) if at > text.len() || !text.is_char_boundary(at) => refused(format!(
                "reply_more.refused: the cursor {cursor} names no part of its reply"
            )),
            Some((id, text)) => {
                json!({"content": [{"type": "text", "text": part(id, text, at, self.room(asked, &json!(false)))}], "isError": false})
            }
        }
    }
}

/// The line the harness receives for `result`, the answer to the request `asked`, as [`Server::answer`] writes it.
pub fn line_of(asked: &Value, result: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": asked, "result": result}).to_string()
}

/// The bytes `c` takes in a JSON text as it is sent: a quote, a backslash and a control character are escaped.
fn sent_width(c: char) -> usize {
    match c {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        c if (c as u32) < 0x20 => 6,
        c => c.len_utf8(),
    }
}

/// The bytes `text` takes in a JSON text as it is sent.
fn sent_len(text: &str) -> usize {
    text.chars().map(sent_width).sum()
}

/// The part of `text` from the byte `at` whose text, with its first line and escaped as it is sent, takes at most
/// `room` bytes, the line first: how many bytes are left after it and the cursor of the next part. A part ends on a
/// character's edge and holds one character at least.
pub fn part(id: &str, text: &str, at: usize, room: usize) -> String {
    part_said(id, text, at, room, None)
}

/// The bytes the first line of a part of `text` (held as `id`) may take at most, escaped as it is sent, with its line
/// break: the widest its count and cursor can be.
fn part_line_width(id: &str, text: &str) -> usize {
    sent_len(&more_line(
        text.len(),
        Some(format!("{id}@{}", text.len()).as_str()),
    ))
    .max(sent_len(&more_line(0, None)))
        + sent_width('\n')
}

/// The bytes of the reply that a first part carrying the start keeps for its own slice at least (two characters as
/// wide as they are sent).
const MIN_SLICE: usize = 12;

/// [`part`], with `said` (one line, no line break: the start at the door) on the part's first line after its words.
fn part_said(id: &str, text: &str, at: usize, room: usize, said: Option<&str>) -> String {
    let said = said.map(|said| format!(" {said}")).unwrap_or_default();
    let widest = sent_len(&more_line(
        text.len() - at,
        Some(format!("{id}@{}", text.len()).as_str()),
    ))
    .max(sent_len(&more_line(0, None)))
        + sent_len(&said);
    let mut left = room.saturating_sub(widest + sent_width('\n'));
    let mut end = at;
    for c in text[at..].chars() {
        let width = sent_width(c);
        if width > left {
            break;
        }
        left -= width;
        end += c.len_utf8();
    }
    if end == at && at < text.len() {
        end = (at + 1..=text.len())
            .find(|e| text.is_char_boundary(*e))
            .unwrap_or(text.len());
    }
    let left = text.len() - end;
    let next = (left > 0).then(|| format!("{id}@{end}"));
    format!(
        "{}{said}\n{}",
        more_line(left, next.as_deref()),
        &text[at..end]
    )
}

/// THE START ON ONE LINE (row hole-reply-budget-with-the-door-start): the start at the door as the first part of a long
/// reply carries it, inside its one text on its first line: the door's line before the start, then the start as ONE
/// JSON string (each line break written `\n`), whole when it stands in `room` bytes as it is sent; else its first
/// characters that do, and the line says how many of how many and that the rest is cut here for the reply budget (the
/// whole start is the turn the door opened in the seat's room, as it is without a budget).
pub fn start_on_one_line(start: &str, room: usize) -> String {
    let (head, rest) = start.split_once('\n').unwrap_or((start, ""));
    let head = head.replace(['\r', '\n'], " ");
    if rest.is_empty() {
        return head;
    }
    let head = head.trim_end().trim_end_matches(':');
    let whole = format!(
        "{head}, on this line as one JSON string (each line break written \\n): {}",
        json!(rest)
    );
    if sent_len(&whole) <= room {
        return whole;
    }
    let chars: Vec<char> = rest.chars().collect();
    let cut = |n: usize| {
        let shown: String = chars[..n].iter().collect();
        format!(
            "{head}, on this line as one JSON string (each line break written \\n), its first {n} of {} characters, cut here to stand within the reply budget: {}",
            chars.len(),
            json!(shown)
        )
    };
    // the most characters that stand in the room (none, when not even the words do)
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if sent_len(&cut(mid)) <= room {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    cut(lo)
}

/// THE NOTICE NEVER CUT MID-LINE (row hole-own-live-start-mark-is-not-closed): the start on a long reply's first line
/// as [`start_on_one_line`] gives it when it stands there whole; else its first WHOLE lines that stand in `room` (none,
/// when not even one does), and the rest of it held as a long reply of its own in `held` (the server's held replies,
/// `stamp` its cursors' mark): the line names the cursor at which `reply_more` gives that rest, in parts, until 0
/// bytes are left. The lines shown and the rest joined are the start after its first line, byte for byte.
fn start_carried(
    held: &mut (u64, VecDeque<Held>),
    stamp: &str,
    start: &str,
    room: usize,
) -> String {
    let whole = start_on_one_line(start, usize::MAX);
    let (head, rest) = start.split_once('\n').unwrap_or((start, ""));
    if rest.is_empty() || sent_len(&whole) <= room {
        return whole;
    }
    held.0 += 1;
    let id = format!("r{}-{stamp}", held.0);
    let head = head.replace(['\r', '\n'], " ");
    let head = head.trim_end().trim_end_matches(':');
    let total = rest.chars().count();
    let said = |end: usize| {
        let shown = &rest[..end];
        format!(
            "{head}, on this line as one JSON string (each line break written \\n), its first {} of {total} characters, whole lines; the rest, {} bytes, comes by the tool {MORE_TOOL} with {{\"cursor\":\"{id}@{end}\"}}, in parts, until 0 bytes are left: {}",
            shown.chars().count(),
            rest.len() - end,
            json!(shown)
        )
    };
    // the edges of whole lines: after each line break, the rest's end left out (that is the whole, which does not stand)
    let edges: Vec<usize> = std::iter::once(0)
        .chain(rest.match_indices('\n').map(|(i, _)| i + 1))
        .filter(|e| *e < rest.len())
        .collect();
    let (mut lo, mut hi) = (0, edges.len() - 1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if sent_len(&said(edges[mid])) <= room {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    let line = said(edges[lo]);
    held.1.push_back(Held {
        id,
        text: rest.to_string(),
        board: None,
    });
    line
}

/// The first line of a part.
fn more_line(left: usize, cursor: Option<&str>) -> String {
    match cursor {
        Some(cursor) => format!(
            "[reply_more: {left} bytes left, cursor {cursor}: the tool {MORE_TOOL} with {{\"cursor\":\"{cursor}\"}} gives the next part; the parts joined, each without this line, are the reply]"
        ),
        None => "[reply_more: 0 bytes left, cursor none: this part ends the reply]".to_string(),
    }
}

/// THE WHOLE MAP OF A CUT START (row m3-cut-start-every-part-has-a-read): the server's own tool that prints the map a
/// long start of this key left in its key folder ([`START_MAP`]), each part with the ONE call that reads it again; the
/// start's head names it when it had to shorten its parts' lines to stand inside what a harness shows.
fn map_tool() -> Value {
    json!({
        "name": MAP_TOOL,
        "description": "The server's own tool, no verb of the vault: prints the whole map of this key's newest start whose head was shortened to stand inside the first 2,000 characters a harness shows: its length, its parts in order, each with its length and the ONE call that reads it again, as the call is run.",
        "inputSchema": {"type": "object", "properties": {}},
        "annotations": {"readOnlyHint": true},
        "_meta": {"server": true},
    })
}

/// The server's own tool, as `tools/list` names it.
fn more_tool(budget: usize) -> Value {
    json!({
        "name": MORE_TOOL,
        "description": format!("The server's own tool, no verb of the vault: a tool reply longer than {budget} bytes as it is sent (the whole JSON-RPC line: its text as escaped there and its structured copy) comes back as its first part, its line within that, and the first line of each part says how many bytes are left and names the cursor of the next part; {MORE_TOOL} with that cursor gives the next part the same way, until 0 bytes are left. The parts joined, each without its first line, are the reply byte for byte. The server holds the {HELD_REPLIES} newest long replies while it runs; for an older cursor, call the tool again."),
        "inputSchema": {
            "type": "object",
            "properties": {"cursor": {"type": "string", "description": "the cursor the first line of the part before names"}},
            "required": ["cursor"],
        },
        "annotations": {"readOnlyHint": true},
        "_meta": {"server": true},
    })
}

/// One message from the client.
#[derive(Deserialize)]
struct Message {
    id: Option<Value>,
    method: Option<String>,
    params: Option<Box<RawValue>>,
}

#[derive(Deserialize, Default)]
struct InitializeParams {
    #[serde(rename = "protocolVersion")]
    protocol_version: Option<String>,
}

#[derive(Deserialize)]
struct CallParams {
    name: String,
    arguments: Option<Box<RawValue>>,
}

#[derive(Deserialize, Default)]
struct CallArguments {
    args: Option<Box<RawValue>>,
    place: Option<Box<RawValue>>,
    /// The caller's own name for the call (row hole-write-retry-once): see [`CALL_FIELD`].
    call: Option<Value>,
    /// The view of this reply alone: see [`VIEW_FIELD`].
    view: Option<Value>,
}

/// The field of a tool's arguments that names the call (row hole-write-retry-once; M2-12 of the batch read of M2;
/// ARCH-0028: a call sent again under a new request id with the same idempotency key has one effect). A call sent
/// again under the same name with the same args, after a lost reply or from another session, makes no second effect
/// and answers with the first answer (the Gate's GA-3: the same call id and request give the first answer and write
/// nothing); the same name with other args is refused by the Gate (`gate.call_id_reused`). A call that names none is
/// a call of its own each time, as before. With a key, the name is the seat's own: the door is told it under the key's
/// id, so two seats that pick the same name never meet.
pub const CALL_FIELD: &str = "call";

/// What a tool's schema says of [`CALL_FIELD`].
const CALL_SAYS: &str = "your own name for this call (optional): a write sent again with the same name and the same args (after a lost reply, from another session) makes no second write and answers with the first answer; the same name with other args is refused. A read reads again. Give a new name for each new write.";

/// A JSON-RPC error: its code and message.
type Failed = (i64, String);

impl Server {
    /// Answers every line of `input` on `output` until the input ends, with the default reply budget.
    pub fn serve(&self, input: impl BufRead, output: impl Write) -> io::Result<()> {
        self.serve_within(&Replies::new(DEFAULT_BUDGET), input, output)
    }

    /// Answers every line of `input` on `output` until the input ends; `replies` holds the budget and the long
    /// replies of this session.
    pub fn serve_within(
        &self,
        replies: &Replies,
        input: impl BufRead,
        mut output: impl Write,
    ) -> io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            // answer_within hands its caller a whole line. On stdio the handoff can still fail,
            // including on the last page. Keep the prior base and cursor for a retry.
            let before = replies.board.borrow().clone();
            if let Some(answer) = self.answer_within(replies, &line)
                && let Err(e) = writeln!(output, "{answer}").and_then(|()| output.flush())
            {
                replies.board.replace(before);
                return Err(e);
            }
        }
        Ok(())
    }

    /// The answer to one line alone; `None` for a notification (a message without an id), which is answered by
    /// nothing. No session holds a long reply here, so a tool's reply comes whole (budget 0).
    pub fn answer(&self, line: &str) -> Option<String> {
        self.answer_within(&Replies::new(0), line)
    }

    /// The answer to one line of a session whose replies `replies` holds. A line that is no JSON is -32700; JSON that
    /// is no request (a value that is no object, a field of the wrong kind) is -32600, naming what is wrong; params of
    /// the wrong shape for their method are -32602, naming the field (JSON-RPC 2.0).
    pub fn answer_within(&self, replies: &Replies, line: &str) -> Option<String> {
        let value: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(e) => {
                return Some(error(
                    Value::Null,
                    (-32700, format!("the line is no JSON: {e}")),
                ));
            }
        };
        // THE REVISION ON EACH REQUEST (row mcp-version-on-each-request): one decision a message,
        // before its method is looked up; a legacy message goes on below as before.
        if let Some(answer) = current::answered(self, replies, line, &value) {
            return answer;
        }
        self.answer_legacy(replies, line, &value)
    }

    pub(crate) fn keyed(&self) -> Option<KeyedServer<'_>> {
        let key = self.key.as_ref()?;
        let place_raw = self.place.as_deref()?;
        let place = http::parse_json_unique(place_raw).ok()?;
        if !place.as_object().is_some_and(|fields| !fields.is_empty()) {
            return None;
        }
        Some(KeyedServer {
            server: self,
            _key: key,
            place,
        })
    }

    /// Validate and answer one static `server/discover` request via the single current parser
    /// without resolving a seat or touching any door, key folder, or vault state.
    pub(crate) fn answer_discover_static(line: &str, value: &Value) -> Option<String> {
        let obj = value.as_object()?;
        if obj.get("method").and_then(Value::as_str) != Some("server/discover")
            || !obj.contains_key("id")
        {
            return None;
        }
        let server = Server {
            door: PathBuf::new(),
            key: None,
            folder: None,
            place: None,
            forms: Forms::walked(&[]),
        };
        let replies = Replies::new(0);
        current::answered(&server, &replies, line, value).flatten()
    }

    fn answer_legacy(&self, replies: &Replies, line: &str, value: &Value) -> Option<String> {
        if let Err(why) = request_shape(value) {
            return Some(error(id_of(value), (-32600, why)));
        }
        let message: Message = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(e) => {
                let why = format!("the message is no JSON-RPC request: {e}");
                return Some(error(id_of(value), (-32600, why)));
            }
        };
        let id = message.id?;
        let params = message.params.as_deref().map(RawValue::get).unwrap_or("{}");
        let answered = match message.method.as_deref() {
            Some("initialize") => {
                let start = self.start_for_instructions(replies);
                self.take_hook_start(replies);
                let init = serde_json::from_str::<InitializeParams>(params).unwrap_or_default();
                let mut result = initialized(
                    init.protocol_version.as_deref(),
                    replies.budget,
                    self.setup(replies.full),
                    start.as_deref(),
                );
                replies.board.borrow_mut().setup(self, &mut result);
                Ok(result)
            }
            Some("ping") => Ok(json!({})),
            Some("tools/list") => self.catalogue(replies).map(|tools| json!({"tools": tools})),
            Some("tools/call") => match call_shape(params).and_then(|()| {
                serde_json::from_str::<CallParams>(params)
                    .map_err(|e| format!("the params of tools/call do not read: {e}"))
            }) {
                Ok(call) if call.name == MORE_TOOL => {
                    let cursor = cursor_of(call.arguments.as_deref());
                    Ok(self.more(replies, &id, &cursor))
                }
                Ok(call) if call.name == MAP_TOOL => {
                    Ok(replies.budgeted_with(&id, self.start_map(), None))
                }
                Ok(call) if call.name == projection::HELP_TOOL => self
                    .help(replies, &call)
                    .map(|result| replies.budgeted(&id, result)),
                Ok(call) => self
                    .call_tool(replies, &call)
                    .map(|result| self.tool_reply(replies, &id, result)),
                Err(why) => Err((-32602, why)),
            },
            Some("resources/list") => Ok(json!({"resources": []})),
            Some("prompts/list") => Ok(json!({"prompts": []})),
            Some(other) => Err((
                -32601,
                format!(
                    "no method {other} here: this server answers initialize, ping, tools/list and tools/call"
                ),
            )),
            None => Err((-32600, "the message names no method".into())),
        };
        Some(match answered {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
            Err(failed) => error(id, failed),
        })
    }

    fn more(&self, replies: &Replies, id: &Value, cursor: &str) -> Value {
        let held = replies.held.borrow();
        if let Some((name, _)) = cursor.rsplit_once('@')
            && let Some(reply) = held.1.iter().find(|h| h.id == name)
            && let Some(board) = &reply.board
            && !board::readable(self, board)
        {
            let why = "reply_more.refused: board no longer readable; call the tool again";
            return refused_result(why, json!({"word": "reply_more.refused", "message": why}));
        }
        let reply = replies.more(id, cursor);
        replies.board.borrow_mut().page(cursor, &reply);
        reply
    }

    fn tool_reply(&self, replies: &Replies, id: &Value, mut result: Value) -> Value {
        let mut board = replies.board.borrow_mut();
        let mut update = match result["isError"] {
            Value::Bool(false) => board.build(self),
            _ => None,
        };
        if let Some(update) = &mut update {
            update.attach(&mut result);
        }
        // The start given in instructions rides beside the first reply, otherwise inside it.
        let reply = match self.start_for_reply(replies) {
            Some((start, true)) => replies.budgeted_beside(id, result, &start),
            Some((start, false)) => replies.budgeted_with(id, result, Some(&start)),
            None => replies.budgeted(id, result),
        };
        if let Some(update) = update {
            board.sent(update, &reply);
        }
        reply
    }

    /// Local key folder for stdio/harness helpers; always `None` during HTTP dispatch so
    /// local key-folder files (`start-map`, hook marks, write notes) are never touched over HTTP.
    fn local_folder(&self) -> Option<&Path> {
        (!in_http_dispatch())
            .then_some(self.folder.as_deref())
            .flatten()
    }

    /// THE START AT THE DOOR for `initialize`'s instructions: the start as the door gives it when this session gives one
    /// and no hook gave it; it is then owed to the first tool reply.
    fn start_for_instructions(&self, replies: &Replies) -> Option<String> {
        if effective_door_start(replies) != DoorStart::Unasked || !replies.at_initialize {
            return None;
        }
        if self.hook_gave_start() {
            *replies.start.borrow_mut() = DoorStart::Done;
            return None;
        }
        let shown = self.start_shown(replies, true);
        *replies.start.borrow_mut() = DoorStart::Owed(shown.clone());
        Some(shown)
    }

    /// THE OWN LIVE START MARK IS KEPT (row hole-own-live-start-mark-is-not-closed): a session that gives its start in a
    /// tool reply alone (no [`START_WORD`]) looks for its hook's start already at `initialize`, which a harness sends as
    /// it starts its session, right after its hook start ran, and not first at its first tool call, which may come after
    /// the bound (a turn that works ten minutes before it calls the door). A mark found then is taken by this server as
    /// its harness's ([`host_node::hook::start_given_in`]: its line under the mark, its beat), so it counts at any age
    /// while this server runs: no second start at the first call, and no start of the seat closes it. A session whose
    /// mark is not there yet asks again at its first tool call, as before.
    ///
    /// THE ROOM JOINS AT THE FIRST CALL (row m3-wrapper-any-generation-red-on-head): at `initialize` a mark is taken by
    /// its session's name, by kinship or in the SSH form only, never by the room alone. A wrapped harness's server takes
    /// its wrapper's mark as it starts, a moment after the wrapper's hook start opened it; a server of the seat with no
    /// wrapper above it, started beside that session, must not join that turn by the room in between: it asks at its
    /// first call, when the wrapped session's live server holds the mark, and then gives the door's own start.
    fn take_hook_start(&self, replies: &Replies) {
        if effective_door_start(replies) == DoorStart::Unasked && self.hook_gave_start_by(false) {
            *replies.start.borrow_mut() = DoorStart::Done;
        }
    }

    /// THE START AT THE DOOR for a tool reply: the same once, in the session's first, unless a hook gave the start
    /// since (or before: a session with no `initialize` asks here first); never again. With it, whether the
    /// instructions gave it too.
    fn start_for_reply(&self, replies: &Replies) -> Option<(String, bool)> {
        let owed = match effective_door_start(replies) {
            DoorStart::Off | DoorStart::Done => return None,
            DoorStart::Unasked => {
                (!self.hook_gave_start()).then(|| (self.start_shown(replies, false), false))
            }
            DoorStart::Owed(shown) => (!self.hook_gave_start()).then_some((shown, true)),
        };
        *replies.start.borrow_mut() = DoorStart::Done;
        owed
    }

    /// Whether a hook start gave this harness session its start (the key folder's marks; none without a folder).
    fn hook_gave_start(&self) -> bool {
        self.hook_gave_start_by(true)
    }

    /// [`Self::hook_gave_start`], the seat's room joining a mark only when `by_room`.
    fn hook_gave_start_by(&self, by_room: bool) -> bool {
        let session = std::env::var(SESSION_VAR).ok();
        // THE JOIN KEY IS THE ROOM (row m3-door-start-joins-the-seats-open-turn): a server told the seat's room joins
        // the hook start whose turn stands open there, whatever the processes' kinship
        let room = std::env::var(host_node::hook::ROOM_VAR)
            .ok()
            .filter(|r| by_room && !r.trim().is_empty());
        self.local_folder().is_some_and(|folder| {
            host_node::hook::start_given_in(folder, session.as_deref(), room.as_deref())
        })
    }

    /// The start as the door gives it: [`Self::hook_start`] run by this program; its first [`START_SHOWN`]
    /// characters after one line that says how many of how many. A start that could not run says so in that line.
    fn start_shown(&self, replies: &Replies, twice: bool) -> String {
        let session = &replies.door_session();
        let mut run = match std::env::current_exe() {
            Ok(program) => self.hook_start(program, replies),
            Err(e) => {
                return format!(
                    "{DOOR_START}: no hook gave this session its start, and the door could not give it: this program is not found ({e})"
                );
            }
        };
        let mut open = DOOR_OPEN.lock().unwrap_or_else(|e| e.into_inner());
        let said = match run
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
        {
            Ok(said) => said,
            Err(e) => {
                return format!(
                    "{DOOR_START}: no hook gave this session its start, and the door could not give it: hook start did not run ({e})"
                );
            }
        };
        // a start printed is a turn opened in the seat's room (a hook start says its failures on the standard error); so
        // is a start that printed nothing and said nothing: the vault recalled nothing, and the turn was opened all the
        // same (row m3-killed-start-is-closed-at-the-next: its end was lost before)
        if said.status.success()
            && (!said.stdout.trim_ascii().is_empty() || said.stderr.trim_ascii().is_empty())
        {
            let envs = run
                .get_envs()
                .map(|(k, v)| (k.to_os_string(), v.map(OsStr::to_os_string)))
                .collect();
            *open = Some(DoorEnd {
                program: PathBuf::from(run.get_program()),
                envs,
                session: session.to_string(),
            });
        }
        drop(open);
        let start = String::from_utf8_lossy(&said.stdout).into_owned();
        if start.trim().is_empty() {
            let why = String::from_utf8_lossy(&said.stderr)
                .lines()
                .find(|l| !l.trim().is_empty())
                .map(str::to_string);
            return match why {
                Some(why) => format!(
                    "{DOOR_START}: no hook gave this session its start, and the door could not give it: {why}"
                ),
                None => format!(
                    "{DOOR_START} (no hook gave this session its start): the vault recalls nothing for this seat here."
                ),
            };
        }
        door_start_text(&start, twice)
    }

    /// The `hook start` of `program` as this server's seat (its key folder, door, place; the room and the table as
    /// the harness set them), under the door's own session, no words, in the view the session's replies have.
    fn hook_start(&self, program: PathBuf, replies: &Replies) -> Command {
        let mut run = Command::new(program);
        run.args(["hook", "start", "--query", "", "--session"])
            .arg(replies.door_session())
            .env(door::DOOR_VAR, &self.door)
            .env(REPLY_VIEW_VAR, replies.view.word())
            .env_remove(SESSION_VAR);
        match self.local_folder() {
            Some(folder) => run.env(AS_VAR, folder),
            None => run.env_remove(AS_VAR),
        };
        match &self.place {
            Some(place) => run.env(PLACE_VAR, place),
            None => run.env_remove(PLACE_VAR),
        };
        run
    }

    /// The whole map the key's newest long start left in the key folder, as [`map_tool`] prints it; a refusal that says
    /// why when there is none.
    fn start_map(&self) -> Value {
        let refused = |why: String| {
            refused_result(&why, json!({"word": "start_map.refused", "message": why}))
        };
        let Some(folder) = self.local_folder() else {
            return refused(
                "start_map.refused: this server holds no key folder, where a start leaves its map"
                    .into(),
            );
        };
        match std::fs::read_to_string(folder.join(START_MAP)) {
            Ok(map) => json!({"content": [{"type": "text", "text": map}], "isError": false}),
            Err(e) => refused(format!(
                "start_map.refused: no start of this key left a whole map in its key folder ({e}): a start whose head shows every call leaves none"
            )),
        }
    }

    /// One call through the door, proved by this server's key; the door's answer as it came (`result` or `error`).
    fn ask(&self, request: &str) -> io::Result<Value> {
        match &self.key {
            Some(key) => door::call_as(&self.door, key, request).map(|(answer, _signed)| answer),
            None if in_http_dispatch() => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "http dispatch requires an enrolled seat key",
            )),
            None => door::ask_raw(&self.door, "call", request),
        }
    }

    fn read_at(&self, verb: &str, args: Value) -> Result<Value, Failed> {
        let place = self
            .place
            .as_ref()
            .map(|p| format!(",\"place\":{p}"))
            .unwrap_or_default();
        let request = format!("{{\"verb\":{}{place},\"args\":{args}}}", json!(verb));
        let mut answer = self
            .ask(&request)
            .map_err(|e| (-32603, format!("host.door: {e}")))?;
        if let Some(error) = answer.get("error") {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("the door gave no answer");
            return Err((-32603, format!("{verb} was refused: {message}")));
        }
        answer
            .pointer_mut("/result/output")
            .map(Value::take)
            .ok_or_else(|| (-32603, format!("{verb} gave no output")))
    }

    /// Only a readable listing can establish that Code Mode is absent.
    fn verbs(&self) -> Result<Vec<Value>, Failed> {
        let output = self.read_at(LIST_VERBS, Value::Null)?;
        let invalid = || (-32603, format!("{LIST_VERBS}: unreadable verb list"));
        let Value::Array(verbs) = output else {
            return Err(invalid());
        };
        for verb in &verbs {
            let name = verb["name"].as_str().and_then(host_node::forms::form_name);
            if name.is_none() || verb.get("granted").is_some_and(|g| !g.is_boolean()) {
                return Err(invalid());
            }
        }
        Ok(verbs)
    }

    /// The tools `tools/list` answers in every revision, in the order of their names: the verbs projected for this
    /// seat, mode and installation, and the server's own tools.
    fn catalogue(&self, replies: &Replies) -> Result<Vec<Value>, Failed> {
        let verbs = self.verbs()?;
        let mut tools = projection::tools(&verbs, &self.forms, replies.full);
        tools.insert(MORE_TOOL.to_string(), more_tool(replies.budget));
        // Listed while the key folder holds a whole map to print: a start that showed every call leaves none.
        if self
            .local_folder()
            .is_some_and(|folder| folder.join(START_MAP).is_file())
        {
            tools.insert(MAP_TOOL.to_string(), map_tool());
        }
        Ok(tools.into_values().collect())
    }

    fn call_tool(&self, replies: &Replies, call: &CallParams) -> Result<Value, Failed> {
        let mut listed = None;
        let target = projection::target(&call.name).unwrap_or(&call.name);
        let verb = if target.contains('.') {
            target.to_owned()
        } else {
            // Look among every verb in force, granted or not: the Gate judges the call.
            let verbs = self.verbs()?;
            let names = names_of(&verbs);
            listed = Some(verbs);
            names.get(&call.name).cloned().ok_or_else(|| {
                (
                    -32602,
                    format!("no tool {} among the verbs in force at the door", call.name),
                )
            })?
        };
        let mut arguments: CallArguments = match call.arguments.as_deref() {
            Some(raw) if raw.get().trim() != "null" => {
                let raw_args = strip_untrusted_as(arguments_text(raw.get()));
                let text = projection::arguments(self, &call.name, raw_args)?;
                parse_call_arguments(&call.name, text)?
            }
            _ => CallArguments::default(),
        };
        // Row hole-mcp-no-args-empty-object: a verb whose input form takes nothing takes its args left out, null or {}
        // alike; the door is told none, which every form without fields reads (its bytes are none). Args left out are told
        // as none whatever the listing says, so only a null or {} given asks the door for the listing (row
        // m3-verb-list-flat-in-old-vault: a dotted tool called with no args cost a second pack.list_verbs).
        if arguments
            .args
            .as_deref()
            .is_some_and(|args| no_args(args.get()))
        {
            // A listing the door does not give leaves the args as they came: the door answers the call as before.
            let verbs = listed.unwrap_or_else(|| self.verbs().unwrap_or_default());
            if verbs.iter().any(|v| {
                v.get("name").and_then(Value::as_str) == Some(verb.as_str())
                    && input_schema(v, &self.forms).is_some_and(|s| takes_nothing(&s))
            }) {
                arguments.args = None;
            }
        }
        let mut request = match arguments
            .call
            .as_ref()
            .map(|given| self.call_name(given))
            .transpose()?
        {
            Some(Some(name)) => format!("{{\"call\":{},\"verb\":{}", json!(name), json!(verb)),
            _ => format!("{{\"verb\":{}", json!(verb)),
        };
        if let Some(place) = arguments
            .place
            .as_deref()
            .map(RawValue::get)
            .or(self.place.as_deref())
        {
            request.push_str(&format!(",\"place\":{place}"));
        }
        let view = replies.view.of_call(arguments.view.as_ref());
        request.push_str(view.asked());
        if let Some(args) = arguments.args.as_deref() {
            request.push_str(&format!(",\"args\":{}", args_text(args.get())));
        }
        request.push('}');
        let mut result = match self.ask(&request) {
            Ok(answer) => {
                // In a harness session, the note the call wrote is noted as that session's, the path `call` takes; a
                // server started from the kit's config (no session) notes it under its harness's open turn.
                if let Some(folder) = self.local_folder() {
                    let written = arguments.args.as_deref().map(|args| args_text(args.get()));
                    host_node::hook::note_server_write(folder, &verb, written.as_deref(), &answer);
                }
                // The text, the structured copy and the parts are all made of the one output shown from here on.
                let mut answer = view.shown(answer);
                projection::text_output(&call.name, &mut answer);
                tool_result(answer)
            }
            // A path that went silent under the call is told by its word (row hole-call-is-told-the-path-is-down).
            Err(e) if e.to_string().starts_with(door::PATH_SILENT) => refused_result(
                &format!("host.door: {e}"),
                json!({"word": door::PATH_SILENT, "message": format!("host.door: {e}")}),
            ),
            Err(e) => refused_result(
                &format!("host.door: {e}"),
                json!({"message": format!("host.door: {e}")}),
            ),
        };
        let args = arguments.args.as_deref().map(RawValue::get);
        projection::run_text(&call.name, args, &mut result);
        Ok(result)
    }

    /// The name the door is told for a call the caller named (`call`, [`CALL_FIELD`]): a text as it is, a number as
    /// its digits; `null` or an empty text names none. With a key, the name is under the key's id.
    fn call_name(&self, given: &Value) -> Result<Option<String>, Failed> {
        let name = match given {
            Value::Null => return Ok(None),
            Value::String(text) if text.trim().is_empty() => return Ok(None),
            Value::String(text) => text.clone(),
            Value::Number(n) => n.to_string(),
            other => {
                return Err((
                    -32602,
                    format!(
                        "`{CALL_FIELD}` is the caller's own name for the call, a text; it was given {}",
                        kind_of(other)
                    ),
                ));
            }
        };
        Ok(Some(match &self.key {
            Some(key) => format!("mcp:{}:{name}", key.public().id().to_hex()),
            None => name,
        }))
    }
}

/// What kind of JSON value `v` is, in a word, for an error that quotes no value.
fn kind_of(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a text",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// The kind of a JSON value, as an error names it.
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "text",
        Value::Array(_) => "list",
        Value::Object(_) => "object",
    }
}

/// What makes a JSON value no JSON-RPC request, naming the field: a value that is no object, an id that is no text
/// or number, a method that is no text, params that are neither an object nor a list.
fn request_shape(value: &Value) -> Result<(), String> {
    let Some(fields) = value.as_object() else {
        return Err(format!(
            "the message is a JSON {} {}, not a JSON-RPC request: a request is an object {{\"jsonrpc\": \"2.0\", \"id\": <a text or a number>, \"method\": <a text>, \"params\": <an object>}}",
            kind(value),
            head(&value.to_string())
        ));
    };
    match fields.get("id") {
        None | Some(Value::Null | Value::String(_) | Value::Number(_)) => {}
        Some(other) => {
            return Err(format!(
                "the field id is a {}: an id is a text or a number",
                kind(other)
            ));
        }
    }
    match fields.get("method") {
        None | Some(Value::String(_)) => {}
        Some(other) => {
            return Err(format!(
                "the field method is a {}: a method is a text (as \"tools/call\")",
                kind(other)
            ));
        }
    }
    match fields.get("params") {
        None | Some(Value::Null | Value::Object(_) | Value::Array(_)) => Ok(()),
        Some(other) => Err(format!(
            "the field params is a {}: params are an object (or a list)",
            kind(other)
        )),
    }
}

/// The id of a message as far as it can be read; null when it cannot (JSON-RPC 2.0 answers so).
fn id_of(value: &Value) -> Value {
    match value.get("id") {
        Some(id @ (Value::String(_) | Value::Number(_))) => id.clone(),
        _ => Value::Null,
    }
}

/// The first characters of a value shown in an error (never a byte slice: a value holds any script).
fn head(text: &str) -> String {
    let mut shown: String = text.chars().take(40).collect();
    if shown.len() < text.len() {
        shown.push('…');
    }
    shown
}

/// What makes params no params of `tools/call`, naming the field: `name` a text, `arguments` an object (or a text
/// that holds one, as some harnesses send it), or null.
fn call_shape(params: &str) -> Result<(), String> {
    let value: Value = serde_json::from_str(params)
        .map_err(|e| format!("the params of tools/call do not read: {e}"))?;
    let Some(fields) = value.as_object() else {
        return Err(format!(
            "the params of tools/call are a {}: they are an object {{\"name\": <a tool's name>, \"arguments\": {{\"args\": ..., \"place\": ...}}}}",
            kind(&value)
        ));
    };
    match fields.get("name") {
        Some(Value::String(_)) => {}
        None => return Err("the field params.name is missing: tools/call names the tool it calls (tools/list names them)".into()),
        Some(other) => return Err(format!("the field params.name is a {}: a tool's name is a text (tools/list names them)", kind(other))),
    }
    match fields.get("arguments") {
        None | Some(Value::Null | Value::Object(_)) => Ok(()),
        Some(Value::String(text))
            if serde_json::from_str::<Value>(text).is_ok_and(|v| v.is_object()) =>
        {
            Ok(())
        }
        Some(other) => Err(format!(
            "the field params.arguments is a {}: the arguments are an object {{\"args\": <the verb's input form as JSON>, \"place\": <a place as JSON>}}",
            kind(other)
        )),
    }
}

/// The arguments' text as an object: a text that holds an object (a harness that sends its arguments as text) is
/// that object; anything else as it came.
fn arguments_text(raw: &str) -> String {
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::String(inner))
            if serde_json::from_str::<Value>(&inner).is_ok_and(|v| v.is_object()) =>
        {
            inner
        }
        _ => raw.to_string(),
    }
}

/// The surface's own top-level keys in `tools/call` arguments.
const SURFACE_KEYS: [&str; 4] = ["args", "place", CALL_FIELD, VIEW_FIELD];

/// Strip any untrusted top-level `"as"` field from tool arguments so it is never
/// folded into verb arguments; only the server seat key signs door calls.
fn strip_untrusted_as(raw: String) -> String {
    let Ok(mut fields) = serde_json::from_str::<serde_json::Map<String, Value>>(&raw) else {
        return raw;
    };
    if fields.remove("as").is_none() {
        return raw;
    }
    Value::Object(fields).to_string()
}

/// Parse `tools/call` arguments after text unwrapping, untrusted-`as` stripping and projection.
/// Any JSON object containing none of [`SURFACE_KEYS`] (`args`, `place`, `call`, `view`) is taken directly
/// as the verb's `args` input at the server's default place with no `call` idempotency name, in the
/// session's view; an object containing any surface key parses as [`CallArguments`] unchanged.
fn parse_call_arguments(tool: &str, text: String) -> Result<CallArguments, Failed> {
    let bad = |e: serde_json::Error| (-32602, format!("the arguments of {tool} do not read: {e}"));
    let value: Value = serde_json::from_str(&text).map_err(bad)?;
    if let Value::Object(fields) = &value
        && !SURFACE_KEYS.iter().any(|key| fields.contains_key(*key))
    {
        return Ok(CallArguments {
            args: Some(RawValue::from_string(text).map_err(bad)?),
            place: None,
            call: None,
            view: None,
        });
    }
    serde_json::from_str(&text).map_err(bad)
}

/// The cursor `reply_more` was given: `{"cursor": ...}`, or the same in `args` as a verb's tool takes it.
fn cursor_of(arguments: Option<&RawValue>) -> String {
    let given: Value = arguments
        .and_then(|raw| serde_json::from_str(raw.get()).ok())
        .unwrap_or(Value::Null);
    let given = match given.get("args") {
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or(Value::Null),
        Some(args) if given.get("cursor").is_none() => args.clone(),
        _ => given,
    };
    match given.get("cursor") {
        Some(Value::String(cursor)) => cursor.trim().to_string(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

/// The tool a lead asks the Owner with, and the one it makes a request with (row m3-lead-sees-answers-and-knows-requests):
/// the server's words name both.
const ASK_TOOL: &str = "talk_turn_post";
const REQUEST_TOOL: &str = "notes_create";

/// The turn the door's own start opened in the seat's room: the `hook start` that opened it (its program, door, key
/// folder and place) and its session; `hook end` of the same ends it.
struct DoorEnd {
    program: PathBuf,
    envs: Vec<(OsString, Option<OsString>)>,
    session: String,
}

/// The door's own start of this process, while its turn stands open.
static DOOR_OPEN: std::sync::Mutex<Option<DoorEnd>> = std::sync::Mutex::new(None);

/// THE SERVER'S END (row m3-hooked-seat-gets-one-start): the turn its own start opened is ended by `hook end` of its
/// session, as a hook end does, saying the server ended; once (the input's end and a signal may both come).
pub fn end_door_start() {
    let mut open = DOOR_OPEN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(DoorEnd {
        program,
        envs,
        session,
    }) = open.take()
    else {
        return;
    };
    // a hook start took this start's turn as its session's (row m3-door-start-joins-the-seats-open-turn): it took the
    // mark away, and its end keeps that turn; the server ends none
    let folder = envs
        .iter()
        .find(|(k, _)| k.as_os_str() == AS_VAR)
        .and_then(|(_, v)| v.clone())
        .map(PathBuf::from);
    if folder.is_some_and(|folder| !host_node::hook::still_open(&folder, &session)) {
        return;
    }
    let mut end = Command::new(program);
    end.args(["hook", "end", "--session", &session]);
    for (k, v) in envs {
        match v {
            Some(v) => end.env(k, v),
            None => end.env_remove(k),
        };
    }
    let said = "asked: the start at the door\ndone and said: the door's MCP server ended (its input closed, or it was signalled to end), and with it the session its own start opened\n";
    match end
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(mut child) => {
            if let Some(mut input) = child.stdin.take() {
                let _ = input.write_all(said.as_bytes());
            }
            match child.wait_with_output() {
                // a hook end says what it could not do on the standard error, and exits 0 all the same
                Ok(out) if out.status.success() && out.stderr.trim_ascii().is_empty() => {}
                Ok(out) => eprintln!(
                    "host.mcp: the end of the door's own start {session}: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
                Err(e) => eprintln!(
                    "host.mcp: the end of the door's own start {session} did not run: {e}"
                ),
            }
        }
        Err(e) => eprintln!("host.mcp: the end of the door's own start {session} did not run: {e}"),
    }
}

/// THE SERVER'S BEAT (row m3-killed-start-is-closed-at-the-next): while the turn its own start opened stands open, the
/// server renews that turn's mark in the seat's key folder every [`host_node::hook::BEAT_SECONDS`], so a start of the
/// seat on another machine, which cannot look at this process, closes it only when the beat is older than
/// [`host_node::hook::BEAT_BOUND_SECONDS`]. On this machine a start looks at the process itself.
fn beats(folder: Option<PathBuf>) {
    let Some(folder) = folder else { return };
    let _ = std::thread::Builder::new()
        .name("door-beat".into())
        .spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(
                    host_node::hook::BEAT_SECONDS,
                ));
                let open = DOOR_OPEN.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(DoorEnd { session, .. }) = open.as_ref() {
                    host_node::hook::beat(&folder, session);
                }
                drop(open);
                // and the marks of the hook starts it took as its harness's (row m3-killed-hook-start-is-closed-at-next)
                host_node::hook::beat_kept(&folder);
            }
        });
}

/// SIGTERM, SIGINT and SIGHUP end the server as its input's end does: one thread waits for them (blocked in every
/// other), ends the door's own start and exits. Linux only; elsewhere a signal ends the server as before.
#[cfg(target_os = "linux")]
fn ends_on_signal() {
    // the C library's own calls (the workspace keeps no libc crate); a set of signals is 1,024 bits there
    type SigSet = [u64; 16];
    unsafe extern "C" {
        fn sigemptyset(set: *mut SigSet) -> i32;
        fn sigaddset(set: *mut SigSet, signal: i32) -> i32;
        fn pthread_sigmask(how: i32, set: *const SigSet, old: *mut SigSet) -> i32;
        fn sigwait(set: *const SigSet, signal: *mut i32) -> i32;
    }
    const SIG_BLOCK: i32 = 0;
    /// The three signals blocked in this thread (and so in every thread it starts after); `None` when not.
    #[allow(unsafe_code)] // three calls of the C library on a set this function owns; a child's mask is reset at its start
    fn blocked() -> Option<SigSet> {
        let mut set: SigSet = [0; 16];
        // SAFETY: `set` lives across each call and none keeps it; SIGHUP, SIGINT and SIGTERM are 1, 2 and 15 on Linux.
        let done = unsafe {
            sigemptyset(&mut set) == 0
                && [1, 2, 15].iter().all(|s| sigaddset(&mut set, *s) == 0)
                && pthread_sigmask(SIG_BLOCK, &set, std::ptr::null_mut()) == 0
        };
        done.then_some(set)
    }
    /// The next of the signals in `set`.
    #[allow(unsafe_code)] // one call of the C library on the set made above
    fn waited(set: &SigSet) -> i32 {
        let mut signal = 0;
        // SAFETY: `set` and `signal` live across the call, which keeps neither.
        while unsafe { sigwait(set, &mut signal) } != 0 {}
        signal
    }
    let Some(set) = blocked() else { return };
    let _ = std::thread::Builder::new()
        .name("door-end".into())
        .spawn(move || {
            let signal = waited(&set);
            end_door_start();
            std::process::exit(128 + signal);
        });
}

#[cfg(not(target_os = "linux"))]
fn ends_on_signal() {}

/// The start as the door gives it (`start`, what `hook start` printed): one line that says how many of its characters
/// follow, of how many, then they: in the instructions (`twice`) the first [`START_SHOWN`], or all of a start no
/// longer; in a tool reply alone, all of it.
pub fn door_start_text(start: &str, twice: bool) -> String {
    let whole = start.chars().count();
    // THE NOTICE WHOLE (row hole-own-live-start-mark-is-not-closed): a start given in a tool reply alone is given whole
    // (a reply over the budget carries on what does not stand in its first part by reply_more, [`start_carried`]); the
    // instructions, which nothing reads on, hold its first START_SHOWN characters, and the first reply after them the same
    let shown: String = if twice {
        start.chars().take(START_SHOWN).collect()
    } else {
        start.to_string()
    };
    let said = if whole <= START_SHOWN || !twice {
        format!("its {whole} characters, whole")
    } else {
        format!(
            "its first {START_SHOWN} of {whole} characters, cut here by the door; the head in them names every part with its length and the ONE call that reads it: read each part past them by its call"
        )
    };
    let given = if twice {
        "once in the instructions and once in the first tool reply"
    } else {
        "once, in this first tool reply"
    };
    format!(
        "{DOOR_START} (no hook gave this session its start; the door gives it {given}): {said}:\n{shown}"
    )
}

fn ordinary_tools() -> String {
    format!(
        "The vault's door. Each tool is a verb of the vault, called as the person whose \
            key this server holds; its arguments are {{\"args\": <the verb's input form as \
            JSON>, \"place\": <a place as JSON>, \"call\": <your own name for the call>}}; \
            a write sent again under the same call name with the same args makes no second \
            write and answers with the first answer. Every refusal is the Gate's, in its \
            own words."
    )
}

fn lead_instructions() -> String {
    format!(
        " A company's lead ASKS the Owner with {ASK_TOOL} in its room, a turn addressed \
            to him (\"addressed\": [{{\"Person\": <the Owner>}}]), and makes a REQUEST \
            with {REQUEST_TOOL}: a note of kind observation tagged request and \
            request-<kind>, the kind one of fetch, job, queue-order, publish, picture (the \
            same as tools/m3/company_asks.sh ask and request). The Owner's answer to \
            either is a turn of his in the lead's room addressed to the lead, its first \
            line \"answer to ask <id> (<kind>): ...\" or \"answer to request <id> \
            (<kind>): ...\"; hook start shows each, whole, in a block of its own until a \
            turn of the lead begun after it has ended."
    )
}

/// What `initialize` answers; `start`, the start at the door, after the server's words.
fn initialized(
    asked: Option<&str>,
    budget: usize,
    mut instructions: String,
    start: Option<&str>,
) -> Value {
    let version = PROTOCOL_VERSIONS
        .iter()
        .copied()
        .find(|v| Some(*v) == asked)
        .unwrap_or(PROTOCOL_VERSIONS[0]);
    if budget > 0 {
        instructions += &format!(
            " A reply longer than {budget} bytes as it is sent (its structured copy \
            counted) comes back in parts: the first line of each says how many bytes are \
            left and names a cursor, and the tool {MORE_TOOL} with that cursor gives the \
            next part."
        );
    }
    if let Some(start) = start {
        instructions += &format!("\n\n{start}");
    }
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "oneiron", "version": env!("CARGO_PKG_VERSION")},
        "instructions": instructions,
    })
}

/// A verb's tool name: its name with each `.` written `_`.
pub fn tool_name(verb: &str) -> String {
    verb.replace('.', "_")
}

/// The schema of the input form of `verb` (one verb of a listing `pack.list_verbs` answered), read off the form's type in
/// `forms`; `None` when this program walked no such form.
fn input_schema(verb: &Value, forms: &Forms) -> Option<Value> {
    verb.get("input")
        .and_then(Value::as_str)
        .and_then(host_node::forms::form_name)
        .and_then(|form| forms.schema(&form))
}

/// Whether a form's schema is that of a form that takes nothing: a unit (null) or an object without fields (row
/// hole-mcp-no-args-empty-object). A map, or a form this program did not walk, takes something.
pub fn takes_nothing(schema: &Value) -> bool {
    match schema.get("type").and_then(Value::as_str) {
        Some("null") => true,
        Some("object") => {
            schema.get("additionalProperties").is_none()
                && schema
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_none_or(|fields| fields.is_empty())
        }
        _ => false,
    }
}

/// Whether the args given are no args: null, or an object with no field (also as a text that holds one).
fn no_args(raw: &str) -> bool {
    match serde_json::from_str::<Value>(&args_text(raw)) {
        Ok(Value::Null) => true,
        Ok(Value::Object(fields)) => fields.is_empty(),
        _ => false,
    }
}

/// The verbs of a listing that the caller's Grant can call: each the Gate marked `granted`. A listing that says
/// nothing of it (a host older than the mark) is kept whole.
pub fn granted(verbs: &[Value]) -> Vec<Value> {
    verbs
        .iter()
        .filter(|v| v.get("granted").and_then(Value::as_bool).unwrap_or(true))
        .cloned()
        .collect()
}

/// The verb of each tool name, over the verbs `pack.list_verbs` answered. Two verbs whose names would meet keep
/// their own dotted names.
pub fn names_of(verbs: &[Value]) -> BTreeMap<String, String> {
    let names: Vec<&str> = verbs
        .iter()
        .filter_map(|v| v.get("name").and_then(Value::as_str))
        .collect();
    names
        .iter()
        .map(|name| {
            (
                if names
                    .iter()
                    .filter(|n| tool_name(n) == tool_name(name))
                    .count()
                    > 1
                {
                    (*name).to_string()
                } else {
                    tool_name(name)
                },
                (*name).to_string(),
            )
        })
        .collect()
}

/// The tools of `verbs` (verbs `pack.list_verbs` answered), by name: each with the schema of its input form, read
/// off the form's type in `forms`. A form this program walked no type for keeps the form's name alone.
pub fn tools_of(verbs: &[Value], forms: &Forms) -> BTreeMap<String, Value> {
    let tool_names: BTreeMap<String, String> = names_of(verbs)
        .into_iter()
        .map(|(tool, verb)| (verb, tool))
        .collect();
    let mut tools = BTreeMap::new();
    for verb in verbs {
        let Some(name) = verb.get("name").and_then(Value::as_str) else {
            continue;
        };
        let tool = tool_names
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_string());
        let text = |field: &str| {
            verb.get(field)
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_string()
        };
        let writes = verb.get("writes").and_then(Value::as_bool).unwrap_or(false);
        let description = format!(
            "{}The verb {name} of {} ({}; power {}): args is the JSON of its input form {}; a done call gives its output form {} and the receipt.",
            not_here_says(verb),
            text("owner"),
            if writes { "writes" } else { "reads" },
            text("power"),
            text("input"),
            text("output"),
        );
        let mut args = input_schema(verb, forms).unwrap_or_else(|| json!({}));
        // A verb that takes nothing needs no args: its schema requires none, so a harness sends {} (row
        // hole-mcp-no-args-empty-object).
        let nothing = takes_nothing(&args);
        let description = description
            + &fields_named(&args)
            + &fields_said(&args)
            + reply_says(name)
            + if nothing { NOTHING_SAYS } else { "" };
        if let Some(fields) = args.as_object_mut() {
            let own = fields
                .get("description")
                .and_then(Value::as_str)
                .map(|says| format!(": {says}"))
                .unwrap_or_default();
            let none = if nothing {
                "; it takes nothing: leave args out, or give null or {}"
            } else {
                ""
            };
            fields.insert(
                "description".into(),
                json!(format!(
                    "the input of {name}: the JSON of the form {}{own}{none}",
                    text("input")
                )),
            );
        }
        let mut input = json!({
            "type": "object",
            "properties": {
                "args": args,
                "place": {"type": "object", "description": "the place the call is made at, as the door's `id` prints it (default: the server's)"},
                CALL_FIELD: {"type": "string", "description": CALL_SAYS},
                VIEW_FIELD: View::schema(),
            },
        });
        if !nothing {
            input["required"] = json!(["args"]);
        }
        tools.insert(
            tool.clone(),
            json!({
                "name": tool,
                "description": description,
                "inputSchema": input,
                "annotations": {"readOnlyHint": !writes},
                "_meta": {"verb": name, "power": text("power"), "input": text("input")},
            }),
        );
    }
    tools
}

/// The first sentence of the description of a listed verb that does not run here (the listing's `not_here`; row
/// hole-verbs-listed-when-passed-on: ja-ocr's lead saw every talk_ tool vanish while talk stood under another
/// declaration, and could not tell a pack that waits from one that is missing). Empty for a verb that runs here.
fn not_here_says(verb: &Value) -> String {
    let Some(not_here) = verb.get("not_here").filter(|v| v.is_object()) else {
        return String::new();
    };
    let owner = verb.get("owner").and_then(Value::as_str).unwrap_or("-");
    let version = |field: &str| {
        let v = not_here.get(field)?;
        let part = |p: &str| v.get(p).and_then(Value::as_u64);
        Some(format!(
            " ({}.{}.{})",
            part("major")?,
            part("minor")?,
            part("patch")?
        ))
    };
    match not_here.get("waits_on").and_then(Value::as_str) {
        Some(act) => format!(
            "NOT AVAILABLE HERE YET: the pack {owner} is in force under another declaration{} than the one this program links{}, and waits on the Owner's {act}; until the Owner takes it, a call is refused gate.not_available_here. ",
            version("in_force").unwrap_or_default(),
            version("linked").unwrap_or_default(),
        ),
        None => format!(
            "NOT AVAILABLE HERE: no body of the pack {owner} that matches its declaration in force is on this machine; a call is refused gate.not_available_here. "
        ),
    }
}

/// What the description of a verb that takes nothing says of its args.
const NOTHING_SAYS: &str = " It takes nothing: call it with {} (args left out), or with args null or {}; each gives the same answer.";

/// What a verb's reply says that saves a seat a call, for the tool's description (row hole-edit-reply-around: ja-ocr's
/// lead read its whole plan back after every edit to see that it took).
fn reply_says(verb: &str) -> &'static str {
    match verb {
        "memory.edit_document" => {
            " Its reply says that the edit took: pin (the version written), chars and bytes (the length of the whole new text), around (the new head's text around the edit: from and to, the edited span in characters, and up to 200 characters before and after it; for a whole replace its first and last 200), base (the pin the edit was made on) and stale (true when that base was not the head: the edit was carried to the head by its characters and what was written since stands). A seat need not read the whole document back after an edit."
        }
        _ => "",
    }
}

/// The input form's fields by name, and which of them a call needs, for the tool's description: a harness (or an agent
/// that reads the description alone) knows every field to send, e.g. that a turn is read by its room AND its id.
fn fields_named(args: &Value) -> String {
    let Some(fields) = args
        .get("properties")
        .and_then(Value::as_object)
        .filter(|f| !f.is_empty())
    else {
        return String::new();
    };
    let names: Vec<&str> = fields.keys().map(String::as_str).collect();
    let required: Vec<&str> = args
        .get("required")
        .and_then(Value::as_array)
        .map(|r| r.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let needed = match (required.len(), names.len()) {
        (0, _) => "none of them required".to_string(),
        (r, n) if r == n => format!("every one required ({})", required.join(", ")),
        _ => format!("required: {}", required.join(", ")),
    };
    format!(
        " Its args are an object of the fields {}; {needed}.",
        names.join(", ")
    )
}

/// What the input form's own fields say of themselves (a field that takes more than one kind of value says which, and
/// what it does), each named, for the tool's description: a harness that shows the description alone shows them too.
fn fields_said(args: &Value) -> String {
    let Some(fields) = args.get("properties").and_then(Value::as_object) else {
        return String::new();
    };
    let says = |field: &Value| -> Option<String> {
        let own = field.get("description").and_then(Value::as_str);
        let inner = || {
            field
                .get("anyOf")?
                .as_array()?
                .iter()
                .find_map(|sub| sub.get("description").and_then(Value::as_str))
        };
        own.or_else(inner).map(str::to_string)
    };
    fields
        .iter()
        .filter_map(|(name, field)| says(field).map(|said| format!(" The field {name}: {said}.")))
        .collect()
}

/// The arguments' text as the door reads them: a text that holds an object or a list (a harness that sends its
/// arguments as text) is that object or list; anything else as it came.
fn args_text(raw: &str) -> String {
    if let Ok(Value::String(inner)) = serde_json::from_str::<Value>(raw)
        && let Ok(held) = serde_json::from_str::<&RawValue>(&inner)
        && matches!(
            held.get().trim_start().as_bytes().first(),
            Some(b'{' | b'[')
        )
    {
        return held.get().to_string();
    }
    raw.to_string()
}

/// The door's answer to a call as a tool's result.
fn tool_result(answer: Value) -> Value {
    if let Some(mut result) = answer.get("result").cloned() {
        if let Some(fields) = result.as_object_mut()
            && fields.get("output").is_some_and(|o| !o.is_null())
        {
            fields.remove("output_raw");
        }
        with_lengths(&mut result);
        return json!({"content": [{"type": "text", "text": result.to_string()}], "structuredContent": result, "isError": false});
    }
    let error = answer.get("error").cloned().unwrap_or(Value::Null);
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("the door gave no answer")
        .to_string();
    refused_result(&message, error)
}

/// An output that gives a document's text (its field `text`) gives the length of that whole text beside it, `chars`
/// and `bytes` (UTF-8), where its own form does not already (row hole-doc-replace: a seat checks what it wrote without
/// reading it back; a reply cut into parts still says the length of the whole).
fn with_lengths(result: &mut Value) {
    let Some(output) = result.get_mut("output").and_then(Value::as_object_mut) else {
        return;
    };
    let Some((chars, bytes)) = output
        .get("text")
        .and_then(Value::as_str)
        .map(|text| (text.chars().count(), text.len()))
    else {
        return;
    };
    output.entry("chars").or_insert(json!(chars));
    output.entry("bytes").or_insert(json!(bytes));
}

fn refused_result(message: &str, error: Value) -> Value {
    json!({"content": [{"type": "text", "text": message}], "structuredContent": {"error": error}, "isError": true})
}

fn error(id: Value, (code, message): Failed) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Server {
        Server {
            door: PathBuf::from("/nonexistent/door"),
            key: None,
            folder: None,
            place: None,
            forms: Forms::walked(&[]),
        }
    }

    #[test]
    fn initialize_answers_the_asked_revision_or_the_newest() {
        let s = server();
        let a: Value = serde_json::from_str(&s.answer(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{}}}"#).unwrap()).unwrap();
        assert_eq!(a["result"]["protocolVersion"], "2025-06-18");
        assert!(a["result"]["capabilities"]["tools"].is_object());
        let a: Value = serde_json::from_str(&s.answer(r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#).unwrap()).unwrap();
        assert_eq!(a["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        assert!(
            s.answer(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .is_none(),
            "a notification is answered by nothing"
        );
    }

    #[test]
    fn a_tool_is_a_verb_of_the_listing_named_without_dots() {
        let verbs = vec![
            json!({"name": "notes.create", "owner": "notes", "input": "notes.form.create_args", "output": "notes.form.created", "writes": true, "power": "memory.write"}),
            json!({"name": "a.b_c", "owner": "a"}),
            json!({"name": "a_b.c", "owner": "a"}),
        ];
        let tools = tools_of(&verbs, &Forms::walked(&[]));
        assert_eq!(tools["notes_create"]["_meta"]["verb"], "notes.create");
        assert_eq!(tools["notes_create"]["annotations"]["readOnlyHint"], false);
        assert!(
            tools.contains_key("a.b_c") && tools.contains_key("a_b.c"),
            "verbs whose names would meet keep their own: {:?}",
            tools.keys()
        );
        assert_eq!(names_of(&verbs)["notes_create"], "notes.create");
    }

    /// Row hole-edit-reply-around: the edit's tool says what its reply tells, and that the document need not be read back.
    #[test]
    fn the_edit_tool_says_its_reply_spares_a_read_back() {
        let verbs = vec![
            json!({"name": "memory.edit_document", "owner": "core", "input": "memory.document_edit", "output": "memory.document_edited", "writes": true, "power": "memory.write"}),
        ];
        let said = tools_of(&verbs, &Forms::walked(&[]))["memory_edit_document"]["description"]
            .as_str()
            .unwrap()
            .to_string();
        for word in [
            "around",
            "base",
            "stale",
            "need not read the whole document back",
        ] {
            assert!(said.contains(word), "{word}: {said}");
        }
    }

    /// Row hole-verbs-listed-when-passed-on: a verb whose pack stands under another declaration is listed, its
    /// description starting with the one sentence that it waits on the Owner's pack.accept_upgrade; a verb that runs
    /// here says nothing of it.
    #[test]
    fn a_verb_whose_pack_waits_on_the_owner_is_listed_and_says_so_first() {
        let v = |major, minor, patch| json!({"major": major, "minor": minor, "patch": patch});
        let verbs = vec![
            json!({"name": "talk.read.room", "owner": "talk", "input": "talk.read_room", "output": "talk.room_page", "writes": false, "power": "talk.read", "granted": true, "not_here": {"in_force": v(0, 3, 0), "linked": v(0, 4, 0), "waits_on": "pack.accept_upgrade"}}),
            json!({"name": "mail.send", "owner": "mail", "input": "mail.send", "output": "mail.sent", "writes": true, "power": "mail.send", "granted": true, "not_here": {"in_force": null, "linked": null, "waits_on": null}}),
            json!({"name": "notes.create", "owner": "notes", "input": "notes.create", "output": "notes.created", "writes": true, "power": "notes.write", "granted": true, "not_here": null}),
        ];
        let tools = tools_of(&granted(&verbs), &Forms::walked(&[]));
        let said = |tool: &str| tools[tool]["description"].as_str().unwrap().to_string();
        let first = said("talk_read_room");
        let sentence = first.split(". ").next().unwrap();
        assert!(sentence.starts_with("NOT AVAILABLE HERE YET: the pack talk is in force under another declaration (0.3.0)"), "{first}");
        assert!(
            sentence.contains("(0.4.0)")
                && sentence.contains("waits on the Owner's pack.accept_upgrade"),
            "{first}"
        );
        assert!(
            first.contains("gate.not_available_here")
                && first.contains("The verb talk.read.room of talk"),
            "{first}"
        );
        assert!(
            said("mail_send").starts_with("NOT AVAILABLE HERE: no body of the pack mail"),
            "{}",
            said("mail_send")
        );
        assert!(
            said("notes_create").starts_with("The verb notes.create of notes"),
            "{}",
            said("notes_create")
        );
    }

    /// The list is the verbs the Gate marked granted, each with the fields of its form and the required ones; a verb
    /// that is not granted is still found by its name, for the Gate to judge its call.
    #[test]
    fn the_list_is_the_granted_verbs_each_with_the_fields_of_its_form() {
        let verbs = vec![
            json!({"name": "grant.give_role", "owner": "grant", "input": "grant.role_args", "output": "grant.grant_id", "writes": true, "power": "grant.give", "granted": false}),
            json!({"name": "grant.show", "owner": "grant", "input": "grant.holder", "output": "grant.shown", "writes": false, "power": "memory.read", "granted": true}),
        ];
        let tools = tools_of(&granted(&verbs), &Forms::walked(&[]));
        assert_eq!(
            tools.keys().collect::<Vec<_>>(),
            ["grant_show"],
            "the verb the Grant does not give is not listed"
        );
        assert_eq!(
            names_of(&verbs)["grant_give_role"],
            "grant.give_role",
            "and is still found by its name"
        );
        let whole = tools_of(&verbs, &Forms::walked(&[]));
        let args = &whole["grant_give_role"]["inputSchema"]["properties"]["args"];
        let fields: Vec<&String> = args["properties"]
            .as_object()
            .expect("the fields of grant.role_args")
            .keys()
            .collect();
        assert_eq!(fields, ["holder", "reach", "role"]);
        assert_eq!(args["required"], json!(["holder", "role", "reach"]));
        assert_eq!(
            whole["grant_give_role"]["inputSchema"]["required"],
            json!(["args"])
        );
    }

    /// Row hole-doc-replace: an output with a document's text says the length of the whole text; one that says it
    /// already keeps its own.
    #[test]
    fn an_output_with_a_text_says_its_length() {
        let done = tool_result(
            json!({"result": {"answer": "done", "output": {"text": "\u{8a2d}\u{8a08} plan", "pin": "ab"}}}),
        );
        assert_eq!(done["structuredContent"]["output"]["chars"], 7);
        assert_eq!(done["structuredContent"]["output"]["bytes"], 11);
        let own = tool_result(
            json!({"result": {"answer": "done", "output": {"text": "abc", "chars": 3, "bytes": 3}}}),
        );
        assert_eq!(
            own["structuredContent"]["output"],
            json!({"text": "abc", "chars": 3, "bytes": 3})
        );
        let none = tool_result(json!({"result": {"answer": "done", "output": "a text alone"}}));
        assert_eq!(none["structuredContent"]["output"], "a text alone");
    }

    /// The parts of a long reply joined, each without its first line, are the text byte for byte; each part is within
    /// the budget and ends on a character's edge; the first line of each says the bytes left and names the cursor.
    fn read_all(replies: &Replies, first: &Value) -> (String, Vec<String>) {
        let (mut joined, mut parts, mut text) = (
            String::new(),
            Vec::new(),
            first["content"][0]["text"].as_str().unwrap().to_string(),
        );
        let mut asked = 1;
        let first_line = line_of(&json!(asked), first).len();
        assert!(
            first_line <= replies.budget,
            "a first part's line of {first_line} bytes over the budget {}",
            replies.budget
        );
        loop {
            assert!(
                text.len() <= replies.budget,
                "a part of {} bytes over the budget {}",
                text.len(),
                replies.budget
            );
            let (line, body) = text.split_once('\n').unwrap();
            joined.push_str(body);
            parts.push(line.to_string());
            let cursor = line
                .split(", cursor ")
                .nth(1)
                .unwrap()
                .split(':')
                .next()
                .unwrap()
                .to_string();
            let left: usize = line
                .trim_start_matches("[reply_more: ")
                .split(' ')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            if cursor == "none" {
                assert_eq!(left, 0);
                return (joined, parts);
            }
            asked += 1;
            let next = replies.more(&json!(asked), &cursor);
            assert_eq!(next["isError"], false, "{next}");
            let sent = line_of(&json!(asked), &next).len();
            assert!(
                sent <= replies.budget,
                "a part's line of {sent} bytes over the budget {}",
                replies.budget
            );
            text = next["content"][0]["text"].as_str().unwrap().to_string();
        }
    }

    fn reply(text: &str) -> Value {
        json!({"content": [{"type": "text", "text": text}], "structuredContent": {"output": text}, "isError": false})
    }

    #[test]
    fn a_long_reply_comes_in_parts_that_join_to_it_byte_for_byte() {
        let text: String = (0..4000)
            .map(|i| format!("{i}: ページの行 {}\n", "x".repeat(i % 7)))
            .collect();
        for budget in [300, 1000, 12_000] {
            let replies = Replies::new(budget);
            let first = replies.budgeted(&json!(1), reply(&text));
            assert!(
                first.get("structuredContent").is_none(),
                "the whole reply is not carried beside its part"
            );
            let (joined, parts) = read_all(&replies, &first);
            assert_eq!(joined, text, "budget {budget}");
            assert!(
                parts[0].starts_with("[reply_more: ")
                    && parts[0].contains(" bytes left, cursor r1-"),
                "{}",
                parts[0]
            );
            assert!(
                parts.len() > 1 && parts.last().unwrap().contains("cursor none"),
                "{parts:?}"
            );
        }
        let small = reply("short and sweet");
        assert_eq!(
            Replies::new(12_000).budgeted(&json!(1), small.clone()),
            small,
            "a reply within the budget is unchanged"
        );
        assert_eq!(
            Replies::new(0).budgeted(&json!(1), reply(&text)),
            reply(&text),
            "budget 0 turns it off"
        );
        assert!(
            part("r1-x", "あい", 0, 1).ends_with("\nあ"),
            "a part holds one character at least: {}",
            part("r1-x", "あい", 0, 1)
        );
        assert!(part("r1-x", "あい", 3, 1).ends_with("cursor none: this part ends the reply]\nい"));
    }

    /// Row hole-doc-read-inline: the budget counts the reply as it is sent, with its escapes and the structured copy
    /// beside it. Row hole-room-newest-door-red-on-head: a text within the budget whose line is over it only by that
    /// copy comes whole as its text, the copy left out, no reply_more line; a text whose own line is over the budget
    /// comes in parts, each part's whole line within it.
    #[test]
    fn the_budget_counts_the_whole_line_with_its_structured_copy() {
        let text: String = (0..250)
            .map(|i| format!("{i}: \"quoted\" \u{8a2d}\u{8a08}\n"))
            .collect();
        let result = tool_result(
            json!({"result": {"answer": "done", "output": {"text": text}, "receipt": {"actor": "a"}}}),
        );
        let content = result["content"][0]["text"].as_str().unwrap().len();
        let sent = line_of(&json!(7), &result).len();
        assert!(
            content < DEFAULT_BUDGET && sent > DEFAULT_BUDGET,
            "the text alone {content} bytes, its line {sent}"
        );
        let replies = Replies::new(DEFAULT_BUDGET);
        let first = replies.budgeted(&json!(7), result.clone());
        assert!(first.get("structuredContent").is_none());
        assert_eq!(
            first["content"].as_array().unwrap().len(),
            1,
            "one text: {first}"
        );
        assert_eq!(
            content_text(&first),
            content_text(&result),
            "the reply is its text whole"
        );
        assert!(
            !content_text(&first).starts_with("[reply_more: "),
            "no reply_more line"
        );
        let whole = line_of(&json!(7), &first).len();
        assert!(
            whole <= DEFAULT_BUDGET,
            "its line of {whole} bytes within the budget {DEFAULT_BUDGET}"
        );
        // a text whose own line is over the budget comes in parts
        let text: String = (0..500)
            .map(|i| format!("{i}: \"quoted\" \u{8a2d}\u{8a08}\n"))
            .collect();
        let result = tool_result(
            json!({"result": {"answer": "done", "output": {"text": text}, "receipt": {"actor": "a"}}}),
        );
        let mut alone = result.clone();
        alone.as_object_mut().unwrap().remove("structuredContent");
        let own = line_of(&json!(7), &alone).len();
        assert!(own > DEFAULT_BUDGET, "the text's own line {own} bytes");
        let first = replies.budgeted(&json!(7), result.clone());
        assert!(first.get("structuredContent").is_none());
        let (joined, parts) = read_all(&replies, &first);
        assert_eq!(
            joined,
            content_text(&result),
            "the parts joined are the text"
        );
        assert!(
            !parts.is_empty() && parts.last().unwrap().contains("cursor none"),
            "{parts:?}"
        );
        let short =
            tool_result(json!({"result": {"answer": "done", "output": {"text": "a short plan"}}}));
        assert_eq!(
            replies.budgeted(&json!(8), short.clone()),
            short,
            "a short reply keeps its structured copy"
        );
    }

    /// Row m3-sol-door-start-keeps-its-turn: the start the door gives in a first reply stands after the reply's own text
    /// and in its structured copy, beside the answer's own fields, which stay as they were.
    #[test]
    fn the_start_at_the_door_stands_in_the_text_and_the_structured_copy() {
        let short =
            tool_result(json!({"result": {"answer": "done", "output": {"text": "a short plan"}}}));
        let start = format!("{DOOR_START} (no hook gave this session its start): the recall");
        let first =
            Replies::new(DEFAULT_BUDGET).budgeted_with(&json!(9), short.clone(), Some(&start));
        assert_eq!(
            first["content"][0], short["content"][0],
            "the reply's own text is as before"
        );
        assert_eq!(first["content"][1]["text"], start.as_str());
        assert_eq!(first["structuredContent"][START_FIELD], start.as_str());
        assert_eq!(
            first["structuredContent"]["output"],
            short["structuredContent"]["output"]
        );
        assert_eq!(first["structuredContent"]["answer"], "done");
    }

    /// Row mcp-shows-vault-ids-for-models: the start at the door is told the view of its session's replies, whatever
    /// this server's own environment says (its command line wins over that).
    #[test]
    fn the_start_at_the_door_is_told_the_sessions_view() {
        for view in [View::Whole, View::Model] {
            let mut replies = Replies::new(0);
            replies.view = view;
            let start = server().hook_start("oneiron".into(), &replies);
            let told = start
                .get_envs()
                .find(|(name, _)| *name == REPLY_VIEW_VAR)
                .and_then(|(_, word)| word?.to_str());
            assert_eq!(told, Some(view.word()));
        }
    }

    /// Row hole-reply-budget-with-the-door-start: a first reply over the budget with the start comes in parts whose
    /// first is ONE text alone within the budget, the start inside it on its first line (as one JSON string, whole when
    /// it stands there, else its first characters and the line says so); the parts joined are the reply byte for byte.
    #[test]
    fn a_long_first_reply_holds_the_start_inside_its_one_first_text() {
        let text: String = (0..4000)
            .map(|i| format!("{i}: ページの行 \"{}\"\n", "x".repeat(i % 7)))
            .collect();
        let start = door_start_text(
            "turn started with the vault's recall\n- a note: \"quoted\" 設計\n- the table: one row",
            false,
        );
        for budget in [1200, 8000] {
            let replies = Replies::new(budget);
            let first = replies.budgeted_with(&json!(3), reply(&text), Some(&start));
            assert_eq!(
                first["content"].as_array().unwrap().len(),
                1,
                "part 1 is one text alone: {first}"
            );
            assert!(first.get("structuredContent").is_none());
            let (line, _) = first["content"][0]["text"]
                .as_str()
                .unwrap()
                .split_once('\n')
                .unwrap();
            let (words, said) = line.split_once("] ").unwrap();
            assert!(
                words.starts_with("[reply_more: ") && said.starts_with(DOOR_START),
                "{line}"
            );
            let shown: String =
                serde_json::from_str(said.split_once("written \\n): ").unwrap().1).unwrap();
            assert_eq!(
                shown,
                start.split_once('\n').unwrap().1,
                "the start whole, budget {budget}"
            );
            let (joined, parts) = read_all(&replies, &first);
            assert_eq!(joined, text, "budget {budget}");
            assert!(
                parts.len() > 1 && parts[1..].iter().all(|p| !p.contains(DOOR_START)),
                "no later part carries the start"
            );
        }
        // row hole-own-live-start-mark-is-not-closed: a start that does not stand whole on the line is cut there only
        // at a line's edge, and its rest comes by reply_more from the cursor the line names: joined, the start whole
        let long: String = (0..60).map(|i| format!("- note {i}: 設計の行\n")).collect();
        let start = door_start_text(&long, false);
        assert!(
            start.ends_with("- note 59: 設計の行\n"),
            "a start in a reply alone is given whole"
        );
        let replies = Replies::new(1200);
        let first = replies.budgeted_with(&json!(3), reply(&text), Some(&start));
        let line = first["content"][0]["text"]
            .as_str()
            .unwrap()
            .split_once('\n')
            .unwrap()
            .0
            .to_string();
        assert!(line.contains("whole lines; the rest, "), "{line}");
        let (said, shown) = line.split_once("until 0 bytes are left: ").unwrap();
        let shown: String = serde_json::from_str(shown).unwrap();
        assert!(
            shown.is_empty() || shown.ends_with('\n'),
            "only whole lines on the line: {shown:?}"
        );
        let cursor = said
            .rsplit_once("{\"cursor\":\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap()
            .to_string();
        let rest = read_all(&replies, &replies.more(&json!(1), &cursor)).0;
        assert_eq!(
            format!("{shown}{rest}"),
            start.split_once('\n').unwrap().1,
            "the start whole once its rest is joined"
        );
        assert_eq!(
            read_all(&replies, &first).0,
            text,
            "a small budget: the start carried on, the reply whole"
        );
    }

    /// Row m3-door-start-no-hook-starts-once: a session whose instructions gave the start gets it in a long first
    /// reply as the second text after the first part's own, word for word, the line within the budget; the parts joined
    /// are the reply byte for byte; a budget too small for it beside a part takes the start inside the one text.
    #[test]
    fn a_long_first_reply_after_the_instructions_holds_the_start_beside_its_own() {
        let text: String = (0..4000)
            .map(|i| format!("{i}: ページの行 \"{}\"\n", "x".repeat(i % 7)))
            .collect();
        let long: String = (0..400)
            .map(|i| format!("- note {i}: 設計の行 \"quoted\"\n"))
            .collect();
        let start = door_start_text(&long, true);
        for budget in [4000, 8000] {
            let replies = Replies::new(budget);
            let first = replies.budgeted_beside(&json!(3), reply(&text), &start);
            let texts = first["content"].as_array().unwrap();
            assert_eq!(
                texts.len(),
                2,
                "the part's own text, then the start: {first}"
            );
            assert_eq!(
                texts[1]["text"],
                start.as_str(),
                "the start word for word, budget {budget}"
            );
            assert!(!texts[0]["text"].as_str().unwrap().contains(DOOR_START));
            assert!(first.get("structuredContent").is_none());
            let (joined, parts) = read_all(&replies, &first);
            assert_eq!(joined, text, "budget {budget}");
            assert!(
                parts.len() > 1 && parts.iter().all(|p| !p.contains(DOOR_START)),
                "no part's line carries the start"
            );
        }
        let short = reply("a short answer");
        let first = Replies::new(DEFAULT_BUDGET).budgeted_beside(&json!(3), short, &start);
        assert_eq!(
            first["content"][1]["text"],
            start.as_str(),
            "a reply within the budget: the start after its own, as before"
        );
        let replies = Replies::new(1200);
        let first = replies.budgeted_beside(&json!(3), reply(&text), &start);
        assert_eq!(
            first["content"].as_array().unwrap().len(),
            1,
            "a budget too small for the start beside a part: one text"
        );
        assert!(
            first["content"][0]["text"]
                .as_str()
                .unwrap()
                .split_once('\n')
                .unwrap()
                .0
                .contains(DOOR_START)
        );
        assert_eq!(
            read_all(&replies, &first).0,
            text,
            "a small budget: the reply whole"
        );
    }

    fn content_text(result: &Value) -> String {
        result["content"][0]["text"].as_str().unwrap().to_string()
    }

    #[test]
    fn the_eight_newest_long_replies_are_held_and_an_older_cursor_is_refused() {
        let replies = Replies::new(600);
        let long = "y".repeat(3000);
        let firsts: Vec<Value> = (0..9)
            .map(|_| replies.budgeted(&json!(1), reply(&long)))
            .collect();
        let cursor_of_part = |v: &Value| {
            v["content"][0]["text"]
                .as_str()
                .unwrap()
                .split(", cursor ")
                .nth(1)
                .unwrap()
                .split(':')
                .next()
                .unwrap()
                .to_string()
        };
        let gone = replies.more(&json!(2), &cursor_of_part(&firsts[0]));
        assert_eq!(gone["isError"], true);
        assert!(
            gone["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Call the tool again"),
            "{gone}"
        );
        assert_eq!(
            read_all(&replies, &firsts[1]).0,
            long,
            "the eighth newest is held"
        );
        let again = replies.more(&json!(2), &cursor_of_part(&firsts[1]));
        assert_eq!(
            again,
            replies.more(&json!(2), &cursor_of_part(&firsts[1])),
            "a cursor read twice gives the same part"
        );
        assert_eq!(replies.more(&json!(2), "nonsense")["isError"], true);
        assert_eq!(
            replies.more(
                &json!(2),
                &format!(
                    "{}@{}",
                    cursor_of_part(&firsts[1]).split('@').next().unwrap(),
                    5000
                )
            )["isError"],
            true
        );
    }

    #[test]
    fn reply_more_reads_its_cursor_as_given_or_in_args() {
        let raw = |text: &str| serde_json::from_str::<Box<RawValue>>(text).unwrap();
        assert_eq!(
            cursor_of(Some(&raw(r#"{"cursor":"r1-ab@12"}"#))),
            "r1-ab@12"
        );
        assert_eq!(
            cursor_of(Some(&raw(r#"{"args":{"cursor":"r1-ab@12"}}"#))),
            "r1-ab@12"
        );
        assert_eq!(
            cursor_of(Some(&raw(r#"{"args":"{\"cursor\":\"r1-ab@12\"}"}"#))),
            "r1-ab@12"
        );
        assert_eq!(cursor_of(None), "");
    }

    #[test]
    fn arguments_sent_as_text_are_read_as_the_object_they_hold() {
        assert_eq!(
            args_text(r#""{\"words\":\"lane\"}""#),
            r#"{"words":"lane"}"#
        );
        assert_eq!(
            args_text(r#""vault.crypto_policy""#),
            r#""vault.crypto_policy""#
        );
        assert_eq!(
            args_text(r#"{"z":1,"a":2}"#),
            r#"{"z":1,"a":2}"#,
            "the order of the fields is kept"
        );
    }

    /// A door that answers each line with `done` and hands the test each line it was told.
    fn recording_door(name: &str) -> (PathBuf, std::sync::mpsc::Receiver<Value>) {
        use std::os::unix::net::UnixListener;
        let at = std::env::temp_dir().join(format!("host-mcp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&at);
        let listener = UnixListener::bind(&at).unwrap();
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let mut line = String::new();
                if io::BufReader::new(&stream).read_line(&mut line).is_err() {
                    return;
                }
                // The client's beat before each request (row hole-call-is-told-the-path-is-down) is answered, not told.
                let request = serde_json::from_str::<Value>(&line).unwrap();
                if request["method"] != "beat" {
                    let _ = tell.send(request);
                }
                let mut out = &stream;
                let _ = writeln!(
                    out,
                    "{}",
                    json!({"jsonrpc": "2.0", "id": 1, "result": {"answer": "done", "output": {"note": "n1"}}})
                );
            }
        });
        (at, told)
    }

    /// Row hole-write-retry-once (M2-12): the caller's own name for a call reaches the door as the call's name, so a
    /// call sent again under it is the same call to the Gate; a call that names none is told with no name, as before.
    #[test]
    fn the_callers_name_for_a_call_reaches_the_door() {
        let (at, told) = recording_door("call-name");
        let s = Server {
            door: at.clone(),
            ..server()
        };
        let call = |arguments: &str| -> Value {
            let line = format!(
                r#"{{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{{"name":"notes.create","arguments":{arguments}}}}}"#
            );
            serde_json::from_str(&s.answer(&line).unwrap()).unwrap()
        };
        let a = call(r#"{"args":{"text":"x"},"call":"test-one-result"}"#);
        assert_eq!(a["result"]["isError"], false, "{a}");
        let request = told.recv().unwrap();
        assert_eq!(request["method"], "call");
        assert_eq!(request["params"]["call"], "test-one-result", "{request}");
        assert_eq!(request["params"]["verb"], "notes.create");
        assert_eq!(request["params"]["args"], json!({"text": "x"}));
        call(r#"{"args":{"text":"x"},"call":12}"#);
        assert_eq!(
            told.recv().unwrap()["params"]["call"],
            "12",
            "a number names the call by its digits"
        );
        for none in [
            r#"{"args":{"text":"x"}}"#,
            r#"{"args":{"text":"x"},"call":null}"#,
            r#"{"args":{"text":"x"},"call":" "}"#,
        ] {
            call(none);
            assert!(
                told.recv().unwrap()["params"].get("call").is_none(),
                "{none}: no name, a call of its own"
            );
        }
        let refused = call(r#"{"args":{"text":"x"},"call":{"a":1}}"#);
        assert!(
            refused["error"]["message"]
                .as_str()
                .unwrap()
                .contains("a text; it was given an object"),
            "{refused}"
        );
        assert!(
            told.try_recv().is_err(),
            "a call whose name does not read reaches no door"
        );
        let _ = std::fs::remove_file(&at);
    }

    /// With a key, the name the door is told is the seat's own: under the key's id, so two seats' names never meet.
    #[test]
    fn a_seats_name_for_a_call_is_under_its_key() {
        let folder = std::env::temp_dir().join(format!("host-mcp-seat-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let key = OwnKey::make(&folder).unwrap();
        let id = key.public().id().to_hex();
        let s = Server {
            key: Some(key),
            ..server()
        };
        assert_eq!(
            s.call_name(&json!("write-plan")).unwrap(),
            Some(format!("mcp:{id}:write-plan"))
        );
        assert_eq!(
            server().call_name(&json!("write-plan")).unwrap(),
            Some("write-plan".to_string())
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Row hole-mcp-no-args-empty-object: a verb whose form takes nothing (a unit, or an object without fields) lists
    /// no required args, and its call with the args left out, null or {} tells the door no args; a verb with fields
    /// keeps args required and its args as given.
    #[test]
    fn a_verb_that_takes_nothing_takes_no_args_null_or_an_empty_object() {
        use std::os::unix::net::UnixListener;
        let listing = json!([
            {"name": "pack.list_catalogue", "owner": "pack", "input": "pack.nothing", "output": "pack.catalogue", "writes": false, "power": "memory.read"},
            {"name": "grant.give_role", "owner": "grant", "input": "grant.role_args", "output": "grant.nothing", "writes": true, "power": "grant.give"},
        ]);
        let tools = tools_of(listing.as_array().unwrap(), &Forms::walked(&[]));
        assert!(
            tools["pack_list_catalogue"]["inputSchema"]
                .get("required")
                .is_none(),
            "{}",
            tools["pack_list_catalogue"]["inputSchema"]
        );
        assert_eq!(
            tools["grant_give_role"]["inputSchema"]["required"],
            json!(["args"])
        );
        assert!(
            takes_nothing(&json!({"type": "object", "properties": {}, "required": []}))
                && takes_nothing(&json!({"type": "null"}))
        );
        assert!(
            !takes_nothing(&json!({"type": "object", "additionalProperties": {"type": "string"}}))
                && !takes_nothing(&json!({}))
        );

        let at = std::env::temp_dir().join(format!("host-mcp-nothing-{}", std::process::id()));
        let _ = std::fs::remove_file(&at);
        let listener = UnixListener::bind(&at).unwrap();
        let (tell, told) = std::sync::mpsc::channel();
        let answer = listing.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let mut line = String::new();
                if io::BufReader::new(&stream).read_line(&mut line).is_err() {
                    return;
                }
                let request: Value = serde_json::from_str(&line).unwrap();
                let output = if request["params"]["verb"] == LIST_VERBS {
                    answer.clone()
                } else {
                    json!({"seen": true})
                };
                // The client's beat before each request (row hole-call-is-told-the-path-is-down) is answered, not told.
                if request["params"]["verb"] != LIST_VERBS && request["method"] != "beat" {
                    let _ = tell.send(request);
                }
                let mut out = &stream;
                let _ = writeln!(
                    out,
                    "{}",
                    json!({"jsonrpc": "2.0", "id": 1, "result": {"answer": "done", "output": output}})
                );
            }
        });
        let s = Server {
            door: at.clone(),
            ..server()
        };
        let call = |params: &str| -> Value {
            let line =
                format!(r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{params}}}"#);
            serde_json::from_str(&s.answer(&line).unwrap()).unwrap()
        };
        for params in [
            r#"{"name":"pack_list_catalogue"}"#,
            r#"{"name":"pack_list_catalogue","arguments":{}}"#,
            r#"{"name":"pack_list_catalogue","arguments":{"args":null}}"#,
            r#"{"name":"pack_list_catalogue","arguments":{"args":{}}}"#,
            r#"{"name":"pack.list_catalogue","arguments":{"args":{}}}"#,
            r#"{"name":"pack_list_catalogue","arguments":"{\"args\":\"{}\"}"}"#,
        ] {
            let a = call(params);
            assert_eq!(a["result"]["isError"], false, "{params}: {a}");
            let request = told.recv().unwrap();
            assert_eq!(request["params"]["verb"], "pack.list_catalogue");
            assert!(
                request["params"].get("args").is_none(),
                "{params}: the door is told no args: {request}"
            );
        }
        call(r#"{"name":"grant_give_role","arguments":{"args":{}}}"#);
        assert_eq!(
            told.recv().unwrap()["params"]["args"],
            json!({}),
            "a verb with fields is told its args as given"
        );
        call(r#"{"name":"grant_give_role","arguments":{"args":null}}"#);
        assert_eq!(told.recv().unwrap()["params"]["args"], Value::Null);
        let _ = std::fs::remove_file(&at);
    }

    #[test]
    fn every_tool_names_the_call_field() {
        let verbs = vec![
            json!({"name": "notes.create", "owner": "notes", "input": "notes.form.create_args", "writes": true}),
        ];
        let tools = tools_of(&verbs, &Forms::walked(&[]));
        let field = &tools["notes_create"]["inputSchema"]["properties"][CALL_FIELD];
        assert_eq!(field["type"], "string");
        assert!(
            field["description"]
                .as_str()
                .unwrap()
                .contains("same name and the same args")
        );
        assert_eq!(
            tools["notes_create"]["inputSchema"]["required"],
            json!(["args"]),
            "the name is optional"
        );
    }

    /// Row hole-mcp-shapes (M2-37): no JSON is -32700; JSON that is no request is -32600 naming what is wrong; params of
    /// tools/call of the wrong shape are -32602 naming the field.
    #[test]
    fn a_wrong_shape_is_named_as_a_wrong_shape() {
        let s = server();
        let code = |line: &str| -> (i64, String) {
            let a: Value = serde_json::from_str(&s.answer(line).expect("an answer")).unwrap();
            (
                a["error"]["code"].as_i64().unwrap_or(0),
                a["error"]["message"].as_str().unwrap_or("").to_string(),
            )
        };
        assert_eq!(code("{not json").0, -32700);
        assert_eq!(code("true").0, -32600);
        assert_eq!(code("[1,2]").0, -32600);
        let (c, m) = code(r#"{"jsonrpc":"2.0","id":1,"method":5}"#);
        assert!(c == -32600 && m.contains("method"), "{c} {m}");
        let (c, m) = code(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":5}}"#);
        assert!(c == -32602 && m.contains("params.name"), "{c} {m}");
        let (c, m) =
            code(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"arguments":{}}}"#);
        assert!(c == -32602 && m.contains("params.name"), "{c} {m}");
        let (c, m) = code(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"notes.create","arguments":true}}"#,
        );
        assert!(c == -32602 && m.contains("params.arguments"), "{c} {m}");
        let a: Value = serde_json::from_str(&s.answer(r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"notes.create","arguments":"{\"args\":{}}"}}"#).unwrap()).unwrap();
        assert_eq!(
            a["result"]["isError"], true,
            "arguments sent as a text that holds an object reach the door: {a}"
        );
    }

    #[test]
    fn a_door_that_does_not_answer_is_the_tools_error_and_no_list() {
        let s = server();
        let a: Value = serde_json::from_str(&s.answer(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"notes.create","arguments":{"args":{}}}}"#).unwrap()).unwrap();
        assert_eq!(a["result"]["isError"], true);
        let a: Value = serde_json::from_str(
            &s.answer(r#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#)
                .unwrap(),
        )
        .unwrap();
        assert!(
            a["error"]["message"]
                .as_str()
                .unwrap()
                .contains("host.door")
        );
    }

    #[test]
    fn bare_object_arguments_forward_as_verb_args_at_servers_place() {
        let (at, told) = recording_door("bare-args");
        let default_place = r#"{"World":"01"}"#;
        let s = Server {
            door: at.clone(),
            place: Some(default_place.into()),
            ..server()
        };
        let call = |name: &str, arguments: &str| -> String {
            let line = format!(
                r#"{{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{{"name":"{name}","arguments":{arguments}}}}}"#
            );
            s.answer(&line).unwrap()
        };
        let next_call = || -> Value {
            loop {
                let req = told
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .expect("expected door call");
                let verb = req["params"]["verb"].as_str().unwrap_or("");
                if verb != "board.frame.build" && verb != LIST_VERBS {
                    return req;
                }
            }
        };

        // Bare object with none of args/place/call forwards verbatim as verb args at self.place.
        let bare_reply = call("notes.brief.view", r#"{"note":"01abc"}"#);
        let bare_json: Value = serde_json::from_str(&bare_reply).unwrap();
        assert_eq!(bare_json["result"]["isError"], false, "{bare_reply}");
        let req = next_call();
        assert_eq!(req["params"]["verb"], "notes.brief.view");
        assert_eq!(req["params"]["place"], json!({"World": "01"}));
        assert_eq!(req["params"]["args"], json!({"note": "01abc"}));
        assert!(req["params"].get("call").is_none());

        // Wrapped form yields the exact same response bytes and door payload.
        let wrapped_reply = call("notes.brief.view", r#"{"args":{"note":"01abc"}}"#);
        assert_eq!(wrapped_reply, bare_reply);
        let wrapped_req = next_call();
        assert_eq!(wrapped_req, req);

        // Nested printed start call shape and stringified-JSON bare arguments work too.
        call(
            "memory.read_document_at",
            r#"{"document":{"entity":"01doc","fork":null},"at":null}"#,
        );
        let req = next_call();
        assert_eq!(
            req["params"]["args"],
            json!({"document": {"entity": "01doc", "fork": null}, "at": null})
        );
        assert_eq!(req["params"]["place"], json!({"World": "01"}));

        let str_reply = call("notes.brief.view", r#""{\"note\":\"02str\"}""#);
        assert_eq!(
            serde_json::from_str::<Value>(&str_reply).unwrap()["result"]["isError"],
            false,
            "{str_reply}"
        );
        let req = next_call();
        assert_eq!(req["params"]["args"], json!({"note": "02str"}));

        // Untrusted top-level `as` is stripped before bare classification.
        call(
            "notes.brief.view",
            r#"{"note":"03safe","as":{"key":"deadbeef"}}"#,
        );
        let req = next_call();
        assert_eq!(req["params"]["args"], json!({"note": "03safe"}));
        assert!(req["params"].get("as").is_none());

        // Untrusted top-level `as` alone strips to `{}` (never forwarded as verb args).
        call("notes.list", r#"{"as":{"key":"deadbeef"}}"#);
        let req = next_call();
        assert_eq!(req["params"]["verb"], "notes.list");
        assert_eq!(req["params"]["args"], json!({}));

        // Empty object passes `{}` for verbs that do not take nothing.
        call("notes.list", r#"{}"#);
        let req = next_call();
        assert_eq!(req["params"]["verb"], "notes.list");
        assert_eq!(req["params"]["place"], json!({"World": "01"}));
        assert_eq!(req["params"]["args"], json!({}));

        let _ = std::fs::remove_file(&at);
    }

    #[test]
    fn surface_key_collisions_stay_wrapped_and_wrapped_calls_are_unchanged() {
        let (at, told) = recording_door("surface-keys");
        let s = Server {
            door: at.clone(),
            place: Some(r#"{"World":"01"}"#.into()),
            ..server()
        };
        let call = |name: &str, arguments: &str| -> Value {
            let line = format!(
                r#"{{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{{"name":"{name}","arguments":{arguments}}}}}"#
            );
            serde_json::from_str(&s.answer(&line).unwrap()).unwrap()
        };
        let next_call = || -> Value {
            loop {
                let req = told.recv().unwrap();
                if req["params"]["verb"] != "board.frame.build" {
                    return req;
                }
            }
        };

        // Top-level `place` is parsed as the surface key, not folded into bare verb args.
        call(
            "setting.set",
            r#"{"key":"k","place":{"World":"02"},"value":{"Int":1}}"#,
        );
        let req = next_call();
        assert_eq!(req["params"]["place"], json!({"World": "02"}));
        assert!(
            req["params"].get("args").is_none(),
            "top-level place stays a surface key: {req}"
        );

        // Top-level `call` is parsed as the surface key, not folded into bare verb args.
        call("notes.brief.view", r#"{"call":"idemp-1","note":"01"}"#);
        let req = next_call();
        assert_eq!(req["params"]["call"], "idemp-1");
        assert!(
            req["params"].get("args").is_none(),
            "top-level call stays a surface key: {req}"
        );

        // Top-level `args` is parsed as the surface key, preserving exact wrapped behavior.
        call(
            "setting.set",
            r#"{"args":{"key":"k","place":"Vault","value":{"Int":1}},"place":{"World":"03"},"call":"idemp-2"}"#,
        );
        let req = next_call();
        assert_eq!(req["params"]["call"], "idemp-2");
        assert_eq!(req["params"]["place"], json!({"World": "03"}));
        assert_eq!(
            req["params"]["args"],
            json!({"key": "k", "place": "Vault", "value": {"Int": 1}})
        );

        let _ = std::fs::remove_file(&at);
    }
}
