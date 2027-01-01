//! The door: a host that stays up behind a Unix socket, and the client side a program uses to call any verb through
//! it (the host's door, run 1, pieces 1a and 1b; run 3, piece 3b: a caller's own key).
//!
//! The socket is `<keys folder>/door`; a client finds it by `ONEIRON_DOOR`. On it, one JSON object per line in the
//! shape of JSON-RPC 2.0 (`{"jsonrpc":"2.0","id":..,"method":..,"params":{..}}`), one answer per line. Its methods:
//!
//! - `status`: the vault, this machine, the commit number and the first person; and `built_from`, the stamp of the
//!   sources the program is built from, where the program told it ([`install_built_from`]).
//! - `whole_count` (row the-store-tells-each-tables-whole-count-and-digest-when-asked): how many rows each table has,
//!   counted by one walk over the whole store at one commit (`commit`), never by a number kept beside the rows.
//!   `tables` holds for each table that has rows its name (`table`), its `rows`, how many of them are of a kind that
//!   stays on one machine (`stay`) and, on the Owner's side alone, their `digest` in hex
//!   ([`core_store::TableCount::digest`]). A table with a row that could not be read has `not_counted` (`word`, `why`)
//!   and no number; then `whole` is false, and `unread` holds each stretch of tables that was not read (`from`, `to`,
//!   each `null` where it has no end, and `not_counted`): a table within one that is named nowhere may have rows all
//!   the same. `made_again` holds the rows of the word index apart, which each machine makes itself. `commit_at_end` is
//!   the vault's commit once the walk was over: where it is not `commit`, nothing of what was committed meanwhile is
//!   counted. It is answered on the thread of its connection beside the host's loop, one at a time
//!   (`host.whole_count_running`), and a stop cuts it short (`host.whole_count_cut_short`). The run log says of each
//!   `host.whole_count: commit=<n> tables=<n> not_counted=<n> rows=<n> ms=<n>`.
//! - `challenge` (`call`: the call's name): the challenge a caller's key signs for that call, and its `message`.
//!   With `calls` (a list of names) in place of `call`: `challenges`, one for each name in their order, in one answer.
//!   It waits for its call within a window ([`crate::challenges`]), also over a change of the host behind listeners
//!   the trusted host supplied.
//! - `call` (`verb`; `args` as the JSON of the verb's input form (`crate::forms`), or `args_raw` in hex; `stdin`: the
//!   field of `args` the caller filled from its standard input; `place` as the JSON of a place; `call`: the call's name;
//!   `as`: `"this_machine"` or none for the key this machine signs with, else `{key, signature}`, a key's signature
//!   over the challenge of that call): one call through the Gate. A done call gives its output as the JSON of the
//!   verb's output form (`output`) and in hex (`output_raw`), and its receipt. `omit_raw: true` or
//!   `wire: "compact"` omits the hex field, for this call or for every item when set on `calls`.
//!   With `id_view: "model"`, a typed result also has `model_output` with short vault
//!   references. A held call has its hold; a refused one is
//!   an error whose `data` is the refusal. Arguments that are not the form are refused at the door
//!   (`host.door_frame`, with the form's name, the field and serde's sentence without the value) and never reach the
//!   Gate. No answer of the door quotes a value a line gave that it could not read ([`crate::forms::unquoted`]).
//!   A native builder's ask of its model, told again, is answered with what the serving host keeps of it beside the
//!   Gate's own answer (`native`: the send it waits for, then its receipt and output). With `taken` (`true`) beside its
//!   `call`, that telling is its taker's word that it holds them, and the host lets them go
//!   ([`crate::native_serving`]).
//! - `calls` (`calls`: a list, each item the params of one `call`): each is one call through the Gate, told in the
//!   order of the list; `answers` holds for each what `call` would have answered, as `{"result": ..}` or
//!   `{"error": ..}`. One request and one answer carry them all: a hook's recall is one line at the door. With
//!   `arrived` (the params of `arrived`), that is answered after them in the same line, as `arrived` in the answer.
//! - `acts_to_sign` (`call`; `as`: `{key, signature}`, the caller's key's signature over the challenge of that call,
//!   as `call` takes it): the acts the Gate asked that key to sign after it answered that call
//!   `gate.sign_this_first`, as JSON (`acts`) and as the bytes that are signed (`acts_raw`, postcard in hex). The
//!   readout is the asking seat's alone: with no `as`, or another key's, the answer is empty, as for any other call.
//! - `hand_signed_acts` (`call`, `acts_raw`: each signed act, postcard in hex): handed to the Gate for the next telling
//!   of that call.
//! - `linked`: the packs this program links (`packs`: each one's `name`, `version` and `declaration_raw`, the
//!   declaration's canonical bytes in hex, which are the arguments of the Owner's `pack.install`). Linked is not
//!   installed: a linked pack's verb is no verb of the vault until that install.
//! - `form_schema` (`form`: a form's name): the name and its JSON Schema, or `null` for the schema if this host
//!   walked no such form.
//! - `beat`: the door's heartbeat, answered on the door's own thread beside the host's loop (`{"beat": true}`), so a
//!   slow call never makes the path look silent. The client beats once before each request and beside it while it
//!   waits ([`ask_raw`]; row hole-call-is-told-the-path-is-down): a path that answers no beat for [`SILENT_AFTER`]
//!   ends the request with [`PATH_SILENT`], `not sent` when the request was never written, else `not confirmed`.
//! - `started_as` (Owner only): for a supplied door, the `run` invocation and process id
//!   that `host update --now` needs to replace the serving program.
//! - `stop`: the host answers, stops serving, and closes the vault. On listeners the trusted host supplied
//!   ([`Host::serve_listeners`]) it is answered last, after every line told on a connection the door took; what still
//!   waits in their queue is left there, for the next host that serves them. With `pid` (as `started_as` gives it)
//!   it is for that process alone: a `stop` whose host ended before it took it stays in that queue, and the next host
//!   does not stop for it.
//! - `stop_if_idle` (Owner only): a `stop` that cuts no run short, for an update that nobody pressed. The host takes one
//!   more turn, which starts what the lines before this one asked for. When nothing is in flight then ([`Host::idle`])
//!   and the asker is still there to start the next host, it answers `{"stopping": true}` and stops as for `stop`: the
//!   vault is closed once every line it took is answered. Else, and when it stops on another's word already, it answers
//!   `{"stopping": false}`. It is a method and no parameter of `stop`: a host that does not know it refuses it and
//!   serves on.
//! - `answer_pairing` (`offer` as the JSON of the offer `machine.show_link` gave, or `offer_raw` in hex): the joining
//!   machine's answer to it, in the shape of a done call (`output`, `output_raw`), to be redeemed on the machine that
//!   showed the link.
//! - `seal_row` (`row`: a row's key as JSON, as `memory.read_row` takes it; `machine`: another machine of the vault, in
//!   hex): the row stored here sealed to the receiving key that machine states in the vault, under the crypto policy
//!   in force (`core_gate::Gate::seal_row_for`): `sealed`, the capsule in hex, with the row's key, the machine and the
//!   registration's `capsule` and `epoch`. Nothing is written.
//! - `open_sealed_row` (`row`, `sealed`: what `seal_row` answered on another machine): the capsule opened with this
//!   machine's key under the policy it reads (`core_gate::Gate::open_sealed_row`): the row (`opened`), its body in its
//!   kind's open form where this host has one. Both are the Owner's side's alone, as `answer_pairing`.
//! - `give` (`from`: a machine; `units`: each in hex): another machine hands this one what the path carries
//!   ([`crate::outside::DoorPath`]). It is answered on the door's own thread, beside the host's loop, so that two
//!   hosts that hand each other units at the same moment never wait on each other.
//! - `prove` (`from`: a machine; `nonce`: in hex): this machine proves it is itself to a machine about to hand it
//!   units, on the connection the `give` then comes on: its key (the one its id is made from) signs the nonce under
//!   Replica's peer proof (`machine`, `key`, `signature`). Answered on the door's own thread, as `give`.
//!
//! One door, two sides. The OWNER'S SIDE is `<keys>/door`, reached by whoever may read the keys folder: there `as`
//! may be this machine's key, and only there are `stop` and `stop_if_idle` taken. The SEATS' SIDE is a second socket
//! at a path the opener names, for a harness fenced away from the keys folder: a call there is proved by the caller's
//! own key or not carried (`host.door_not_the_owners_side`). The door keeps no session and no table of who may: it
//! fills what the caller presents, and every refusal of a call is the Gate's.
//!
//! ADMITTED WEBSOCKETS ([`ws_rpc`]): a connection upgraded and proved elsewhere is handed to the [`ws_rpc::Route`]
//! that [`Host::serve_with_sockets`] gives out. Pure reads can go straight to the bounded read pool; other calls
//! wait in the same queue as lines. It is no third side: there is no method and no `as` on it. Its caller is the key
//! the Gate bound and nobody else, and a call is answered as `call` is.
//!
//! THE DOOR'S LOG (row door-logs-each-call-with-its-connection): always, with or without [`TURN_TRACE_VAR`], the door
//! says on its standard error (the unit's log) who called. Every connection that brings a line other than a beat, a
//! `give` or a `prove` gets a number of its own for this run of the host, at that first line (a client's beat
//! connection before its request gets none), and the door says `door.open: <ms since 1970 it was accepted>
//! <connection> <owners|seats> <person|machine|pack ..> <id>` (the actor its first answer's receipt names, `-` when that
//! answer has none: a challenge), then for each call of each line `door.call: <ms> <connection> <method> <verb|-> <act|read|->`
//! (act: the call's receipt changed a row or appended an act; `-`: no receipt), with the actor at its end when it is
//! not the connection's, and at its end `door.close: <ms> <connection> <lines>`. No argument, no content of a row, no
//! key and no host's name. A thread of its own writes the lines, so that a log that cannot take them never holds a
//! line of the door: what it could not take is dropped and said (`door.dropped:`).

use crate::Host;
use crate::forms::{Forms, unquoted};
use crate::outside::Given;
use crate::ws;
mod batch;
mod company_frame;
mod consent;
pub mod inherited;
pub mod read_pool;
mod vault_ids;
mod whole_count;
mod ws_invitee;
pub(crate) mod ws_listener;
pub(crate) mod ws_machine;
pub mod ws_rpc;
mod ws_sub;

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::tick::TickBudget;
use core_gate::types::CallReq;
use core_gate::types::{CallAnswer, CallId};
use core_people::Presented;
use core_rows::scope::Place;
use core_rows::time::{GuestPhase, ReadKind, Step, StepHandle, StepObserver};
use core_vault::SignedAct;
use host_door_client::{BEAT, Caller, fresh_bytes};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub use host_door_client::answers::RawAnswer;
pub use host_door_client::connection::Connection as ClientConnection;
pub use host_door_client::ws as ws_client;
pub use core_machine::{
    KEY_MCP_HTTP_LISTEN, KEY_WS_ADDRESS, KEY_WS_PLAIN_BEYOND_LOOPBACK, LoopbackListen,
};
pub use host_door_client::invite;
pub use host_door_client::machine;
pub use host_door_client::{
    DOOR_VAR, INVITE_ADDRESS_MISSING, INVITE_LINE_PREFIX, INVITE_LINE_UNREADABLE,
    INVITE_PROOF_HEADER, INVITE_TLS_UNSUPPORTED, INVITE_WRONG_DOOR, InviteError, InviteLine,
    JoinedByLine, MACHINE_ADDRESS_MISSING, MACHINE_JOIN_PROOF_HEADER, MACHINE_JOIN_WAITING,
    MACHINE_LINE_PREFIX, MACHINE_LINE_UNREADABLE, MACHINE_TLS_UNSUPPORTED, MACHINE_WRONG_DOOR,
    MachineDoorTarget, MachineJoinError, MachineJoinProof, MachineJoinRedeemResult, MachineLine,
    MachineStream, OWN_KEY_FILE, OwnKey, PATH_SILENT, PURPOSE_MACHINE_JOIN_PROOF, REFUSAL_HEADER,
    SIGN_THIS_FIRST, SILENT_AFTER, WS_DOOR_CANNOT_PROVE, WS_DOOR_MACHINE_MISMATCH,
    WS_PLAIN_BEYOND_LOOPBACK_REFUSED, WsRefusal, arrived, ask, ask_batch, ask_batch_raw, ask_calls,
    ask_calls_with, ask_calls_with_moments, ask_raw, ask_waiting, call_as, calls_with_arrivals,
    connect_machine_join, door_in, found_door, fresh_name, fresh_proofs_as,
    fresh_proofs_as_with_moments, join_by_invite_line, machine_join_challenge_message,
    mcp_books_in, mcp_http_door_in, parse_machine_door_address, plain_bytes, proofs_as,
    read_mcp_http_door, read_ws_door, refusal_word, resolve_machine_door_target,
    submit_machine_redeem, ws_door_in,
};

/// Host-supplied manager for the loopback HTTP MCP door, installed by the home program (`oneiron`).
/// Starts nothing unless `machine.mcp_http_listen` names a valid loopback socket address.
pub trait McpHttpController: Send {
    fn initialized(&self) -> bool;
    fn reconcile(&mut self, configured: &str);
    fn bound(&self) -> Option<&str>;
    fn stop_accepting(&mut self);
    fn shutdown(&mut self);
}

/// Factory creating one [`McpHttpController`] for a serving host's doors and linked forms.
pub type McpHttpFactory = fn(
    owner_door: &Path,
    seats_door: Option<&Path>,
    forms: Arc<Forms>,
) -> Box<dyn McpHttpController>;

static MCP_HTTP_FACTORY: std::sync::OnceLock<McpHttpFactory> = std::sync::OnceLock::new();

/// Installs the home program's loopback HTTP MCP door controller factory for this process.
pub fn install_mcp_http(factory: McpHttpFactory) {
    MCP_HTTP_FACTORY
        .set(factory)
        .expect("one MCP HTTP door controller per host");
}

fn mcp_http_factory() -> Option<McpHttpFactory> {
    MCP_HTTP_FACTORY.get().copied()
}

static BUILT_FROM: std::sync::OnceLock<&str> = std::sync::OnceLock::new();

/// Installs the stamp of the sources the home program is built from, which `status` tells from then on.
pub fn install_built_from(stamp: &'static str) {
    BUILT_FROM.set(stamp).expect("one stamp per host");
}

static STOCK_PACKS: std::sync::OnceLock<&'static [&'static str]> = std::sync::OnceLock::new();

/// Installs the home program's ordered list of stock packs, which `status` checks against the
/// vault's catalogue (`stock_packs_not_in_force`) and which `make --stock`, `host init` and
/// `install --stock` install.
pub fn install_stock_packs(packs: &'static [&'static str]) {
    STOCK_PACKS.set(packs).expect("one stock list per host");
}

/// The stock packs installed for this program, if any (`&[]` for the base host).
pub(crate) fn stock_packs() -> &'static [&'static str] {
    STOCK_PACKS.get().copied().unwrap_or(&[])
}

/// What the home program has made once its door serves, on a thread of its own: work that the first call needing it
/// would otherwise do inside its act (row the-first-recall-ask-after-a-start-answers-under-its-deadline: Recall's
/// table of tokens). The open does not wait for it and the door answers while it runs; a call that needs what it makes
/// before it is made waits for the rest of it, never for more than the whole. Once it is made, the run log says
/// `host.warm_up: began=<ms since 1970> ended=<ms since 1970> heap=<bytes>`: the heap held then less the heap held
/// before, what other threads allocated meanwhile among it.
pub type WarmUp = fn();

static WARM_UP: std::sync::OnceLock<WarmUp> = std::sync::OnceLock::new();

/// Installs the home program's warm-up for this process.
pub fn install_warm_up(warm_up: WarmUp) {
    WARM_UP.set(warm_up).expect("one warm-up per host");
}

/// Starts the program's warm-up beside the door, which serves already. A program that installed none has none.
fn start_warm_up() {
    let Some(warm_up) = WARM_UP.get().copied() else {
        return;
    };
    let warms = move || {
        let (began, (before, _)) = (unix_ms(), crate::heap::live_and_peak());
        warm_up();
        let (ended, (after, _)) = (unix_ms(), crate::heap::live_and_peak());
        let heap = i128::from(after) - i128::from(before);
        // One write for the whole line, its end with it: a reader of the log never takes a part of it for the whole.
        let line = format!("host.warm_up: began={began} ended={ended} heap={heap}\n");
        let _ = io::stderr().lock().write_all(line.as_bytes());
    };
    if let Err(e) = std::thread::Builder::new()
        .name("warm-up".into())
        .spawn(warms)
    {
        eprintln!("host.warm_up: not started: {e}");
    }
}

/// THE LOOP'S OWN CLOCK (row m3-seat-answered-while-six-others-call): with this variable set (to anything) at `run`,
/// the door's loop says on its standard error, after each turn, `host.turn: <end, ms since 1970> <ms> in=<ms>
/// tick=<ms> out=<ms> keys=<ms>` (the turn's three parts, then the statement of keys and the proof lent after it), and
/// after each line it answered, `host.line: <end> <ms answering> <ms it waited from its arrival> <method> <verb> <write
/// parts> took=<us> waited=<us> rows=<rows the store read for it>`, and
/// after each call of a line of several (`calls`), `host.call: <end> <ms> <rows the store read> <verb>`, and after each
/// line `host.linerows: <method> <verb> <rows the store read>` (row m3-hook-reads-flat-with-the-companies), and after a
/// turn that handed another machine units, `host.sent: <end> <machine> units=<units> out=<ms>`. It
/// changes no answer and no turn: tools/m3/seat_answered_while_others_call.sh reads it to say what a slow call waited for.
pub const TURN_TRACE_VAR: &str = "ONEIRON_TURN_TRACE";

/// THE STEP PROFILE (row step-profile-of-notes-find-and-create; every verb, the start, the stop and the memory: row
/// the-step-profile-covers-every-verb-the-start-the-stop-and-memory). It is OFF unless this variable is present (set to
/// anything) when `run` starts, or the Setting `machine.step_profile` of this machine says `all` or names verbs: the
/// Setting turns it on and off while the host runs, the variable has it on from the first instant of the start. Off, no
/// step reads the clock for a profile. It changes no answer and no receipt, and no line of it holds a key, an id, a
/// place or a text. Its lines go to the run log (the host's standard error):
///
/// - `host.steps: empty_span_ns=<n>`, once each time it is turned on: what one probe costs here
///   (`core_rows::time::StepObserver::empty_span_ns`).
/// - `host.start: whole=<us> <phase>=<us> ... | heap <phase>=<bytes grown> ... | <count>=<n> ...`, once as the door is
///   ready: the phases of the start from the process's start on (`process`, `host_open`, `host_ports`, `store_files`,
///   `store_image`, `store_index`, `store_journal`, `store_sweep`, `gate_tables`, `gate_indexes`, `gate_kinds`,
///   `gate_fold`, `gate_upkeep`, `host_ready`, `host_door`), which sum to the whole. `host.stop:` likewise for the
///   close.
/// - `host.memory: resident=<bytes> heap=<bytes> <part>=<bytes> ... not_attributed=<bytes>` after the start's line and
///   whenever `memory_by_part` is asked at the Owner's side of the door ([`memory_parts`]).
/// - for each call on a line of the Owner's side (a `call`, or an item of `calls`) whose body ran for the actor the
///   Gate proved to be the Owner and that was answered done (a repeat answered from its kept receipt runs no body),
///   once its reply was written and flushed and before the next line of that connection is read: `host.steps: <verb>
///   whole=<us> queue=<us> parse=<us> admission=<us> pack_body=<us> memory_reads=<us> commit_prepare=<us>
///   store_build=<us> journal_append=<us> journal_sync=<us> publish=<us> receipt_view=<us> reply=<us> reads=<count>`,
///   the twelve steps of `core_rows::time::Step` and the whole span from the queue's mark to the reply's end, in
///   microseconds. An item of `calls` begins when the door takes it up and ends when its answer is made; the one write
///   of the commits that waited for the line's end comes after its last item and is in no item's record. The reads of a
///   line that are recorded are answered one after another, never beside each other: each record is of its own call.
/// - `host.reads: <verb> rows=<us> words=<us> vector=<us> time=<us> walk=<us>` behind the record of a call that read
///   more than rows: what its `memory_reads` was made of (`core_rows::time::ReadKind`).
/// - `host.guest: <verb> runs=<n> view_call=<us> pack_input=<us> prepare=<us> list_verbs=<us> surface=<us> runner=<us>
///   wasm_start=<us> wasm_run=<us> wasm_drop=<us>` behind the record of a call that ran a code guest: what its
///   code-guest work inside `pack_body` was made of (`core_rows::time::GuestPhase`).
///
/// `tools/stopwatch.sh --probes` and `tools/vault_at_size.py` read it.
pub const STEP_PROFILE_VAR: &str = "ONEIRON_STEP_PROFILE";

/// The longest the host sleeps between two looks at its door when no work is due.
const LONGEST_SLEEP: Duration = Duration::from_millis(50);

/// The longest the door's loop lets its ticks yield to lines that wait before one tick runs whole again. What came while
/// a turn ran is answered before the next one all the same, however long that turn was: a line waits for one turn.
const WHOLE_TICK_AT_LEAST: Duration = Duration::from_millis(500);

/// How long the door must have been quiet before the loop goes on with its background work and its bulk: while lines
/// keep coming, a tick does its markers only, no large lot crosses to or from another machine, and the next line is never
/// answered behind a heard job, a firing or a whole vault. The changes of a few commits do not wait for it
/// (`Host::turn_yielding`).
pub(crate) const DOOR_QUIET: Duration = Duration::from_millis(50);

/// How long an acceptor pauses before it looks again at a listener that had no connection for it.
/// A supplied listener is looked at without blocking, so that the stop is seen with no knock at the
/// supplier's path ([`supplied`]); the pause keeps that acceptor from spinning.
const ACCEPT_LOOK: Duration = Duration::from_millis(10);

/// How long a connection of a supplied door must have been quiet at the stop before the door ends
/// it: a caller between two lines of one act (a challenge, then the call it proves) tells the
/// second one here too, on the same connection or on another ([`Host::awaits_proof`]).
const TALK_QUIET: Duration = Duration::from_millis(250);

/// Reads `machine.door_stop_wait_ms` in force on this machine: `None` when absent, and never else
/// (no deadline cutting live work or proved calls), `Some(duration)` when the Owner configured a
/// cap. A cap of zero or below is the strictest one: no wait.
fn door_stop_wait_from_value(value: &core_pack_api::decls::setting::Value) -> Option<Duration> {
    match value {
        core_pack_api::decls::setting::Value::Absent => None,
        core_pack_api::decls::setting::Value::Int(ms) if *ms <= 0 => Some(Duration::ZERO),
        core_pack_api::decls::setting::Value::Int(ms) => Some(Duration::from_millis(*ms as u64)),
        _ => Some(Duration::ZERO),
    }
}

/// Whether the proof of a challenge handed out behind the stop may still come to a door that last
/// looked at its listeners at `looked`. `handed_out` is each one that is still out, oldest first,
/// with when: it lapses [`TALK_QUIET`] behind that. One handed out after another had lapsed is not
/// waited for, so callers that prove nothing, one after the other, hold no stop up.
fn proof_may_come(handed_out: &[(CallId, Instant)], looked: Instant) -> bool {
    let first_lapses = handed_out.first().map(|(_, at)| *at + TALK_QUIET);
    handed_out
        .iter()
        .any(|(_, at)| looked < *at + TALK_QUIET && Some(*at) < first_lapses)
}

/// The flag is shared with outside ports. Even an early return from bind must
/// put the host back into synchronous, whole-turn mode.
struct Serving(Arc<AtomicBool>);

impl Drop for Serving {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// The word of a call the seats' side does not carry: it asks for this machine's key, or for a method of the
/// Owner's side.
pub const NOT_THE_OWNERS_SIDE: &str = "host.door_not_the_owners_side";

/// The side of the door a line came in at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    /// `<keys>/door`: whoever may read the keys folder, who may lend this machine's key.
    Owners,
    /// The socket the opener named for seats: a caller proves itself with its own key.
    Seats,
}

/// A listener of the door and its side, with the path the host bound it at itself (its socket is
/// removed at the stop), or none when the trusted host supplied it ([`supplied`]).
type Listening = (Option<PathBuf>, UnixListener, Side);

/// One piece of work that came in at the door, and where its answer goes.
struct Asked {
    what: What,
    reply: Reply,
    /// When the line came in at the door (the loop's clock, `TURN_TRACE_VAR`).
    came: Instant,
    /// The step profile's handle of the line, taken as the door's reader returned it ([`STEP_PROFILE_VAR`]).
    steps: Option<StepHandle>,
    /// The handles of the line's own calls when it is a `calls`, each ended with its answer.
    items: Vec<StepHandle>,
}

/// The writer owns the head of this FIFO. Stop looking ahead at the first item we cannot
/// offload: it may be a write, and its successors must see its publication.
struct DoorQueue<'a> {
    asked: &'a mpsc::Receiver<Asked>,
    pending: &'a mpsc::Sender<()>,
    deferred: VecDeque<Asked>,
}

impl DoorQueue<'_> {
    fn drain_waiting_reads(&mut self, host: &mut Host, pool: &read_pool::ReadPool) {
        if !self.deferred.is_empty() || pool.queue_capacity() == 0 {
            return;
        }
        pool.sync_view(&host.gate);
        let limit = pool
            .queue_capacity()
            .max(read_pool::DEFAULT_MIN_QUEUE_CAPACITY);
        for _ in 0..limit {
            let Ok(one) = self.asked.try_recv() else {
                break;
            };
            if let Err(one) = pool.try_offload(host, one, self.pending) {
                self.deferred.push_back(one);
                break;
            }
        }
    }

    fn before_inline(&mut self, host: &mut Host, pool: &read_pool::ReadPool, one: &Asked) {
        if one.what.allows_read_ahead() {
            self.drain_waiting_reads(host, pool);
        }
    }

    fn next_fallback(&mut self, host: &mut Host, pool: &read_pool::ReadPool) -> Option<Asked> {
        let fallback = pool.try_recv_fallback()?;
        self.drain_waiting_reads(host, pool);
        if let Some((call, at)) = fallback.restored_asked {
            host.asked.restore(call, at);
        }
        Some(fallback.one)
    }

    fn next_after_line(
        &mut self,
        host: &mut Host,
        pool: &read_pool::ReadPool,
        came_in_the_turn: bool,
        whole_at: Instant,
    ) -> Option<Asked> {
        // Work that waited through a turn never waits through two. Once the budget expires,
        // give the writer back to the tick, but let snapshot reads run alongside it.
        if came_in_the_turn || whole_at.elapsed() < WHOLE_TICK_AT_LEAST {
            self.deferred
                .pop_front()
                .or_else(|| self.asked.try_recv().ok())
        } else {
            self.drain_waiting_reads(host, pool);
            None
        }
    }
}

/// The Owner's word to stop, which is not answered as its line is taken up.
struct Stop {
    /// The id of its request.
    id: Value,
    /// `stop_if_idle`, judged after the next turn. Otherwise `stop`, which is answered last.
    if_idle: bool,
}

/// The work the door's loop takes, in the order it came.
enum What {
    /// One line, and the side it came in at.
    Line {
        line: String,
        side: Side,
        meta: AnswerMeta,
    },
    /// One typed call of an admitted WebSocket, whose caller is the key its connection proved.
    Rpc(Box<ws_rpc::Call>),
    /// One batched typed RPC + optional inline subscription open frame on an admitted WebSocket.
    RpcBatch(Box<ws_rpc::RpcBatch>),
    /// Prepare step of an invitee-scoped WebSocket connection (`people.accept_invite` only).
    InviteePrepare(Box<ws_invitee::InviteePrepare>),
    /// Land step of an invitee-scoped WebSocket connection (`people.accept_invite` only).
    InviteeLand(Box<ws_invitee::InviteeLand>),
    /// Single redeem step of a joining-machine WebSocket connection (`machine.redeem` only).
    MachineJoinRedeem(Box<ws_machine::MachineJoinRedeem>),
    /// A live WebSocket read subscription opened on an admitted connection.
    SubOpen(Box<ws_sub::SubOpen>),
    /// A batch of live WebSocket read subscriptions opened on an admitted connection.
    SubOpenBatch(Box<ws_sub::SubOpenBatch>),
    /// A live WebSocket subscription closed by its connection.
    SubClose(ws_sub::SubClose),
    /// A batch of live WebSocket subscriptions closed by their connection.
    SubCloseBatch(ws_sub::SubCloseBatch),
    /// An explicit flush barrier for all dirty debounced subscriptions on a connection.
    SubFlush(ws_sub::ConnId),
    /// Cleanup of all subscriptions held by a disconnected WebSocket connection.
    WsConnClosed(ws_sub::ConnId),
    /// Internal WebSocket upgrade challenge/bind request handled on the door's loop.
    WsAuth(ws_listener::WsAuth),
    /// Connection-verified `peer_read` payload from another machine of this vault.
    PeerRead {
        meta: AnswerMeta,
        id: Value,
        from: core_machine::MachineId,
        req_bytes: Vec<u8>,
    },
    /// Atomically checks that `peer` (with proved key `key`) is standing in the Gate right now,
    /// installs its link into `PeerLinks::active`, and registers it with the door loop.
    PeerLinkInstall {
        peer: core_machine::MachineId,
        key: core_secret::PublicKey,
        commit: crate::outside::door_path::link::PeerInstallAction,
        reply: mpsc::Sender<Option<u64>>,
    },
    /// Coalesced wakeup from a network peer link after units arrived in `Given`.
    PeerWake,
    /// On-demand shallow/thin `peer_read` carried over an authenticated network peer link.
    PeerFetch {
        from: core_machine::MachineId,
        req_bytes: Vec<u8>,
        reply: crate::outside::door_path::link::PeerFetchReply,
    },
    /// The store's moment now, for a walk on the thread of a connection ([`whole_count`]).
    Moment(mpsc::Sender<Result<core_store::Snapshot, core_base::register::Refusal>>),
}

impl What {
    // Treat an inline call that could change the view as a FIFO barrier too, even once
    // popped from `deferred`. In particular, a pipelined RPC cannot pass its own write.
    fn allows_read_ahead(&self) -> bool {
        match self {
            What::Line { line, .. } => serde_json::from_str::<Request<'_>>(line).is_ok_and(|r| {
                matches!(
                    r.method.as_deref(),
                    Some(
                        "status"
                            | "rows_read"
                            | "memory_by_part"
                            | "group_commit_status"
                            | "linked"
                            | "form_schema"
                            | "started_as"
                    )
                )
            }),
            What::Rpc(_)
            | What::RpcBatch(_)
            | What::InviteePrepare(_)
            | What::InviteeLand(_)
            | What::MachineJoinRedeem(_) => false,
            _ => true,
        }
    }

    /// The method and the verb, as the trace says them.
    fn method_and_verb(&self) -> (String, String) {
        match self {
            What::Line { meta, .. } => (meta.method.clone(), meta.verbs.join("+")),
            What::Rpc(call) => (ws_rpc::METHOD.into(), call.verb().to_string()),
            What::RpcBatch(batch) => (ws_rpc::METHOD_BATCH.into(), batch.verbs()),
            What::InviteePrepare(_) => (
                ws_invitee::METHOD_PREPARE.into(),
                core_gate::core_body::part_b::people::ACCEPT_INVITE.to_string(),
            ),
            What::InviteeLand(_) => (
                ws_invitee::METHOD_LAND.into(),
                core_gate::core_body::part_b::people::ACCEPT_INVITE.to_string(),
            ),
            What::MachineJoinRedeem(_) => (
                ws_machine::METHOD_REDEEM.into(),
                core_gate::core_body::part_b::machine::REDEEM.to_string(),
            ),
            What::SubOpen(open) => (ws_sub::METHOD_OPEN.into(), open.verb().to_string()),
            What::SubOpenBatch(batch) => (ws_sub::METHOD_OPEN_BATCH.into(), batch.verbs()),
            What::SubClose(_) => (ws_sub::METHOD_CLOSE.into(), "-".into()),
            What::SubCloseBatch(_) => (ws_sub::METHOD_CLOSE_BATCH.into(), "-".into()),
            What::SubFlush(_) => (ws_sub::METHOD_FLUSH.into(), "-".into()),
            What::WsConnClosed(_) => ("ws.close".into(), "-".into()),
            What::WsAuth(_) => ("ws.auth".into(), "-".into()),
            What::PeerRead { .. } => ("peer_read".into(), String::new()),
            What::PeerLinkInstall { .. } => ("peer.link_install".into(), "-".into()),
            What::PeerWake => ("peer.wake".into(), "-".into()),
            What::PeerFetch { .. } => ("peer.fetch".into(), "-".into()),
            What::Moment(_) => (whole_count::METHOD.into(), "-".into()),
        }
    }
}

/// Where an answer goes. Work that is dropped unanswered ends the connection it came on.
enum Reply {
    /// To the conversation its line came on, which writes it on that connection.
    Line(mpsc::Sender<Answer>, Arc<UnixStream>),
    /// To the WebSocket its call came on, under the call's id.
    Rpc(ws::Complete<ws::Answer>),
    /// No door reply (used for internal `What::WsAuth`, which carries its own reply channel).
    None,
}

/// What ends once an answer is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ends {
    Nothing,
    /// The WebSocket the call came on: its key no longer speaks for the caller it was bound to.
    Connection,
    /// The host, at the Owner's word to stop.
    Host,
}

impl Host {
    /// What other machines hand to this machine's door from now on is kept in `given`, which the path the host was
    /// opened with takes from (`outside::DoorPath::given`). A host that hears nothing at its door refuses a `give`.
    pub fn hear_at_door(&mut self, given: Given) {
        self.given = Some(given);
        self.lend_peer_proof();
    }

    /// The door proves this machine with the key its id is made from (`Gate::peer_signer`), lent
    /// again whenever the machine or signer key it proves differs from the Gate's own.
    pub(crate) fn lend_peer_proof(&mut self) {
        let want_key = self.gate.machine_signer_key();
        if let Some(given) = &self.given {
            if given.proves_key() != want_key {
                given.lend(self.gate.peer_signer());
            }
            if given.proves_ws_door_key() != want_key {
                given.lend_ws_door(self.gate.ws_door_signer());
            }
        }
    }
}

/// The store's write parts since `before` ([`core_store::write_times`]), for the loop's clock: microseconds and counts of
/// the changes built, the records appended with their sync, the moments published and the images written.
fn write_parts(before: [u64; 8]) -> String {
    let now = core_store::write_times();
    let d: Vec<u64> = now
        .iter()
        .zip(before)
        .map(|(n, b)| n.saturating_sub(b))
        .collect();
    format!(
        "build={}us/{} append={}us/{} publish={}us/{} image={}us/{}",
        d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

/// The tick's steps that took a millisecond or more since `before` ([`core_gate::tick::step_times`]), for the loop's clock.
fn step_parts(before: &[(&'static str, u64)]) -> String {
    core_gate::tick::step_times()
        .iter()
        .zip(before)
        .map(|((name, now), (_, was))| (name, now.saturating_sub(*was)))
        .filter(|(_, us)| *us >= 1000)
        .map(|(name, us)| format!(" {name}={us}us"))
        .collect()
}

/// A stop or a potential profile record holds a token from dispatch until the conversation
/// finishes the line (including any record after the flush) or the write fails.
struct Answer {
    line: String,
    meta: AnswerMeta,
    /// The step profile's calls of this line, each kept under its verb.
    profile: Vec<StepHandle>,
    _written: Option<mpsc::Sender<()>>,
}

impl Asked {
    fn line(
        what: What,
        stream: &Arc<UnixStream>,
        came: Instant,
        steps: Option<StepHandle>,
    ) -> (Self, mpsc::Receiver<Answer>) {
        let (reply, answer) = mpsc::channel();
        let one = Self {
            what,
            reply: Reply::Line(reply, Arc::clone(stream)),
            came,
            steps,
            items: Vec::new(),
        };
        (one, answer)
    }

    fn rpc(what: What, complete: ws::Complete<ws::Answer>, came: Instant) -> Self {
        Self {
            what,
            reply: Reply::Rpc(complete),
            came,
            steps: None,
            items: Vec::new(),
        }
    }

    /// Whether the asker still waits for the answer: one that gave up, or ended, closed its side of the connection.
    fn is_awaited(&self) -> bool {
        let stream = match &self.reply {
            Reply::Line(_, stream) => stream,
            // A typed call brings no word to stop: nothing stops for one.
            Reply::Rpc(_) | Reply::None => return false,
        };
        let mut next = 0u8;
        let look = libc::MSG_PEEK | libc::MSG_DONTWAIT;
        // SAFETY: at most one byte is copied into the one-byte buffer, from a socket that `stream` keeps open.
        let read = unsafe { libc::recv(stream.as_raw_fd(), (&raw mut next).cast(), 1, look) };
        read != 0
    }

    /// The answer to a `stop_if_idle`: whether the door stops on it.
    fn answer_if_idle(self, stop: Stop, stopping: bool, pending: &mpsc::Sender<()>) {
        let line = result(stop.id, json!({"stopping": stopping}));
        let ends = if stopping { Ends::Host } else { Ends::Nothing };
        self.answer(line, ends, pending);
    }

    fn answer_ws(self, answer: ws::Answer) {
        if let Reply::Rpc(complete) = self.reply {
            let _ = complete(answer);
        }
    }

    fn answer(self, line: String, ends: Ends, pending: &mpsc::Sender<()>) {
        self.answer_with(line, ends, Some(pending));
    }

    fn answer_with(self, line: String, ends: Ends, pending: Option<&mpsc::Sender<()>>) {
        let reply = match self.reply {
            Reply::Line(reply, _) => reply,
            Reply::Rpc(complete) => {
                let answer = line.into_bytes();
                let _ = complete(match ends {
                    Ends::Connection => ws::Answer::last(answer),
                    Ends::Nothing | Ends::Host => answer.into(),
                });
                return;
            }
            Reply::None => return,
        };
        let mut profile = self.items;
        profile.extend(self.steps.filter(|steps| steps.kept().is_some()));
        let meta = match self.what {
            What::Line { meta, .. } | What::PeerRead { meta, .. } => meta,
            _ => unreachable!("only a line or peer read is answered on the stream"),
        };
        let _ = reply.send(Answer {
            line,
            meta,
            _written: pending
                .filter(|_| ends == Ends::Host || !profile.is_empty())
                .cloned(),
            profile,
        });
    }
}

/// One bound for the stop answer and all pending step records together.
const STOP_ANSWER_WAIT: Duration = Duration::from_secs(5);

impl Host {
    /// Serves the door until a `stop` comes in, answering lines between turns of the loop.
    /// A socket that no host answers is taken over; one a living host answers is refused;
    /// anything else at the door's path stays, and the error says what it is.
    pub fn serve(&mut self, door: &Path) -> io::Result<()> {
        self.serve_with_seats(door, None)
    }

    fn wait_after_turn(&self, quiet_since: Option<Instant>, turn: &crate::Turn) -> Duration {
        let wait = match quiet_since {
            Some(at) => DOOR_QUIET.saturating_sub(at.elapsed()),
            // A connection made during the first send may still be on its way
            // from accept to the loop. Give it a quiet window, not just a poll.
            None if self.handed.values().any(crate::Handed::starting) => DOOR_QUIET,
            None if turn.tick.more || self.gate.owes_work() => Duration::ZERO,
            None => {
                let commit = self.gate.seq();
                let retry = self
                    .handed
                    .values()
                    .filter_map(|h| h.next_try(commit))
                    .min();
                self.until(turn.tick.next_wake.into_iter().chain(retry).min())
                    .min(LONGEST_SLEEP)
            }
        };
        let wait = wait.min(self.reads_wait_left());
        match self.gate.group_commit_due_in(self.clock.now()) {
            Some(due) => wait.min(due),
            None => wait,
        }
    }

    /// [`Host::serve`], with the seats' side of the door at `seats` when it is named.
    pub fn serve_with_seats(&mut self, door: &Path, seats: Option<&Path>) -> io::Result<()> {
        self.serve_with_sockets(door, seats, |_| Ok(()))
    }

    /// [`Host::serve_with_seats`], for a program that admits WebSockets beside the door. `sockets` is handed the
    /// [`ws_rpc::Route`] into this door's queue before a path is bound, keeps it (or a clone) and returns; it serves
    /// each connection from a thread of its own ([`ws_rpc::Route::serve`]). The host opens no listener for them and
    /// admits nobody. An error of `sockets` is this one's, with nothing served.
    pub fn serve_with_sockets(
        &mut self,
        door: &Path,
        seats: Option<&Path>,
        sockets: impl FnOnce(ws_rpc::Route) -> io::Result<()>,
    ) -> io::Result<()> {
        let sides = door_sides(door, seats);
        // The host binds each path itself once it serves, and removes at the stop what it bound.
        self.serve_on(door, seats, |route| {
            sockets(route)?;
            sides
                .into_iter()
                .map(|(at, side)| Ok((Some(at.to_path_buf()), bind(at)?, side)))
                .collect()
        })
    }

    /// [`Host::serve_with_seats`] on Unix sockets the trusted host already bound and listens on,
    /// handed over by value in any order: the Owner's side at `owner` (`<keys>/door`), the seats'
    /// side at `seats` when it is named. Each listener goes to the side whose path its own address
    /// names, and the whole set is checked before anything is served ([`supplied`]): a set that is
    /// not one listener at each path, each path absolute and a socket of mode 0600, is refused
    /// (`InvalidInput`) and the host stays as it was. The supplier owns the paths: the host never
    /// binds, connects to, changes or removes them, at the stop or on an error, and lets the
    /// listeners go when it stops. A supplier that keeps a copy of them swaps the host behind them
    /// with no caller refused: this host answers all it took ([`Host::drain`]), a connection it did
    /// not take waits in the queue for the next, and so do the challenges whose calls did not come
    /// ([`crate::challenges`]).
    /// [`Host::serve_with_seats`] with the Owner's door listener already bound before serving
    /// (used by `machine join` so the newly joined machine's peer door is listening before the
    /// redeem RPC reaches the showing machine). The host takes ownership of the path and removes
    /// it when serving stops.
    pub fn serve_with_prebound_door(
        &mut self,
        owner: &Path,
        listener: UnixListener,
        seats: Option<&Path>,
    ) -> io::Result<()> {
        self.serve_on(owner, seats, |_| {
            let mut listeners = vec![(Some(owner.to_path_buf()), listener, Side::Owners)];
            if let Some(seats) = seats {
                listeners.push((Some(seats.to_path_buf()), bind(seats)?, Side::Seats));
            }
            Ok(listeners)
        })
    }

    pub fn serve_listeners(
        &mut self,
        owner: &Path,
        seats: Option<&Path>,
        listeners: Vec<UnixListener>,
    ) -> io::Result<()> {
        let supplied = supplied(owner, seats, listeners)?;
        self.serve_on(owner, seats, |_| Ok(supplied))
    }

    /// The door's one loop, whoever made the listeners: `listening` gives them once it serves, and is handed the way
    /// of an admitted WebSocket into the loop's queue.
    fn serve_on(
        &mut self,
        owner_door: &Path,
        seats_door: Option<&Path>,
        listening: impl FnOnce(ws_rpc::Route) -> io::Result<Vec<Listening>>,
    ) -> io::Result<()> {
        self.stopping = Arc::default();
        self.start_phase("host_ready");
        if self.steps.as_ref().is_some_and(|steps| steps.is_on()) {
            say_probe_cost(self.steps.as_deref());
        }
        // Before the door opens: what a caller reads at the door is never changed under it by this statement.
        self.state_keys_once();
        // From here a loop serves: a model call is sent beside it, and the door answers while the model works.
        self.serving.store(true, Ordering::SeqCst);
        let _serving = Serving(self.serving.clone());
        // Raised by a conversation when it hands the loop a line, lowered by the loop before it looks for lines: a turn's
        // tick that sees it raised leaves its background work for the next turn (row m3-write-cost-flat-in-a-big-store).
        let waiting = Arc::new(AtomicBool::new(false));
        let (send, asked) = mpsc::channel::<Asked>();
        let mut subs = ws_sub::SubBook::default();
        let mut subs_seq = self.gate.seq();
        let commit_seq = Arc::new(AtomicU64::new(subs_seq));
        let peer_wake_pending = Arc::new(AtomicBool::new(false));
        let mut read_pool = read_pool::ReadPool::start(
            read_pool::active_config(),
            self.gate.read_view(),
            &*self,
            self.linked.clone(),
            send.clone(),
            waiting.clone(),
            Arc::clone(&peer_wake_pending),
            tracing(),
        );
        let route = ws_rpc::Route::with_commit(
            send.clone(),
            waiting.clone(),
            self.forms.clone(),
            Arc::clone(&commit_seq),
        )
        .with_read_pool(read_pool.handle());
        // Bind the WebSocket door and publish `<keys>/ws-door` BEFORE binding the Unix door
        // sockets, so any client observing `<keys>/door` / `<keys>/seats` already sees
        // `<keys>/ws-door` and `status["ws_door"]` ready (order owned by construction).
        let mut ws_manager = ws_listener::Manager::new(
            owner_door,
            route.clone(),
            send.clone(),
            waiting.clone(),
            self.given.clone(),
        )?;
        let mut ws_sync: Option<WsListenerSync> = None;
        self.lend_peer_proof();
        if let Some(given) = self.given.clone() {
            given.set_peer_redial_ms(self.peer_redial_ms_setting());
            let hook = make_peer_door_hook(
                send.clone(),
                waiting.clone(),
                Arc::clone(&peer_wake_pending),
            );
            given.start_peer_links(hook);
        }
        self.sync_ws_listener(&mut ws_manager, &mut ws_sync);
        let listeners = listening(route)?;
        let abs_owner_door = std::fs::canonicalize(owner_door).unwrap_or_else(|_| {
            if owner_door.is_absolute() {
                owner_door.to_path_buf()
            } else {
                std::env::current_dir()
                    .map(|cwd| cwd.join(owner_door))
                    .unwrap_or_else(|_| owner_door.to_path_buf())
            }
        });
        self.owner_door_path = Some(abs_owner_door);
        let mut mcp_http =
            mcp_http_factory().map(|f| f(owner_door, seats_door, self.forms.clone()));
        let mut mcp_http_sync: Option<McpHttpSync> = None;
        self.sync_mcp_http_listener(mcp_http.as_mut(), &mut mcp_http_sync);
        let supplied = listeners.iter().all(|(at, _, _)| at.is_none());
        let talks = Arc::new(Talks::default());
        let mut accepting = Vec::new();
        for (at, listener, side) in listeners {
            let given = (side == Side::Owners).then(|| self.given.clone()).flatten();
            let (send, talks, waiting) = (send.clone(), talks.clone(), waiting.clone());
            let steps = self.steps_at(side);
            let read_pool = Some(read_pool.handle());
            let accepts = move || {
                Acceptor {
                    listener,
                    side,
                    send,
                    talks,
                    given,
                    waiting,
                    steps,
                    read_pool,
                }
                .run()
            };
            accepting.push((at, std::thread::spawn(accepts)));
        }
        drop(send);
        self.profile_from_start = self.steps.as_ref().is_some_and(|steps| steps.is_on());
        say_phases("host.start", self.steps.as_deref());
        if self.profile_from_start {
            self.say_memory();
        }
        // The door serves and its start is said: the program's warm-up begins beside it, in no step of the start.
        start_warm_up();
        let mut profile_sync: Option<(u64, Id)> = None;
        self.sync_step_profile(&mut profile_sync);
        let mut last_mldsa87_status = self.gate.mldsa87_provider_status().clone();
        let budget = TickBudget::default();
        let trace = tracing();
        if trace {
            // The store's image writes in the same trace (`store.image: ...`), beside the loop's turns.
            core_store::trace_images(true);
        }
        let (pending, written) = mpsc::channel();
        let mut stops = Vec::new();
        // A `stop_if_idle` that was taken up, until the turn after it is over.
        let mut if_idle: Option<(Asked, Stop)> = None;
        let mut quiet = crate::heap::Quiet::default();
        // The last turn whose tick no line cut short: a tick yields to the door only while one ran whole within
        // WHOLE_TICK_AT_LEAST, so that a door that is never quiet still leaves the background work its turns.
        let mut whole_at = Instant::now();
        // When the last line was answered: within DOOR_QUIET of it a turn yields as if a line waited.
        let mut line_at: Option<Instant> = None;
        // Set once a tick leaves nothing more and the Gate owes no work: until then every tick runs whole, a line that
        // comes is answered between two ticks, and the work the start owed is done before a line sees the commit.
        let mut started = false;
        let mut lines = DoorQueue {
            asked: &asked,
            pending: &pending,
            deferred: VecDeque::new(),
        };
        read_pool.sync_view(&self.gate);
        while stops.is_empty() {
            let began = Instant::now();
            let parts_before = core_store::write_times();
            let steps_before = core_gate::tick::step_times();
            let yields = started && whole_at.elapsed() < WHOLE_TICK_AT_LEAST;
            let quiet_since = line_at.filter(|at| yields && at.elapsed() < DOOR_QUIET);
            if quiet_since.is_some() {
                waiting.store(true, Ordering::SeqCst);
            } else if subs.has_dirty() {
                // Commit-quiet flush before running background turn/tick work so pending client
                // commit updates flush deterministically ahead of unrelated background ticks.
                self.flush_all_subscriptions(&mut subs, &mut subs_seq, &commit_seq);
            }
            self.gate.yield_to_door(yields.then(|| waiting.clone()));
            let turn = self.turn_yielding(
                budget,
                || yields && waiting.load(Ordering::SeqCst),
                Some(&read_pool),
            );
            read_pool.sync_view(&self.gate);
            if !yields || !waiting.load(Ordering::SeqCst) {
                whole_at = Instant::now();
            }
            started = started || (!turn.tick.more && !self.gate.owes_work());
            let kept = Instant::now();
            self.state_keys_once();
            self.lend_peer_proof();
            self.sync_ws_listener(&mut ws_manager, &mut ws_sync);
            self.sync_mcp_http_listener(mcp_http.as_mut(), &mut mcp_http_sync);
            self.notify_subscriptions(&mut subs, &mut subs_seq, &commit_seq);
            read_pool.sync_view(&self.gate);
            read_pool.log_metrics_if_changed();
            self.sync_step_profile(&mut profile_sync);
            let current_mldsa87 = self.gate.mldsa87_provider_status();
            if current_mldsa87 != &last_mldsa87_status {
                last_mldsa87_status = current_mldsa87.clone();
                eprintln!("host.crypto: {}", last_mldsa87_status.summary());
            }
            quiet.after_turn(self.gate.seq());
            if trace {
                let [came_in, ticked, went_out] = turn.took.map(|took| took.as_millis());
                eprintln!(
                    "host.turn: {} {} in={came_in} tick={ticked} out={went_out} keys={} {} took={}us{}",
                    unix_ms(),
                    began.elapsed().as_millis(),
                    kept.elapsed().as_millis(),
                    write_parts(parts_before),
                    began.elapsed().as_micros(),
                    step_parts(&steps_before)
                );
            }
            // A machine the path did not reach is said once per try, with the path's word (its next try waits out a pause).
            for (machine, refusal) in turn
                .sent
                .iter()
                .filter_map(|(machine, sent)| sent.as_ref().err().map(|refusal| (machine, refusal)))
            {
                eprintln!(
                    "host.path: the machine {} was not reached: {}: {}",
                    machine.0.to_hex(),
                    refusal.word.as_str(),
                    refusal.why
                );
            }
            // No line came between the turn and this look: what the lines before asked for is started and seen.
            if let Some((one, stop)) = if_idle.take() {
                let stopping = self.idle() && read_pool.is_idle() && one.is_awaited();
                one.answer_if_idle(stop, stopping, &pending);
                if stopping {
                    break;
                }
            }
            let wait = self.wait_after_turn(quiet_since, &turn);
            let wait = match subs.next_flush_in(Instant::now()) {
                Some(due) => wait.min(due),
                None => wait,
            };
            let turned = Instant::now();
            waiting.store(false, Ordering::SeqCst);
            let mut next = if let Some(one) = lines.deferred.pop_front() {
                Some(one)
            } else {
                match asked.recv_timeout(wait) {
                    Ok(one) => Some(one),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            };
            'lines: while let Some(one) = next {
                if matches!(one.what, What::PeerWake) {
                    peer_wake_pending.store(false, Ordering::SeqCst);
                }
                if subs.has_dirty() {
                    self.flush_due_subscriptions(&mut subs, &mut subs_seq, &commit_seq);
                }
                let mut is_ws_internal = matches!(
                    one.what,
                    What::WsAuth(_)
                        | What::SubClose(_)
                        | What::SubCloseBatch(_)
                        | What::SubFlush(_)
                        | What::WsConnClosed(_)
                        | What::PeerLinkInstall { .. }
                        | What::PeerWake
                        | What::PeerFetch { .. }
                );
                let came_in_the_turn = one.came <= turned;
                let mut inline = read_pool.try_offload(self, one, &pending).err();
                if let Some(one) = &inline {
                    lines.before_inline(self, &read_pool, one);
                }
                // A fallback has already been tried against a snapshot. Run it exactly once
                // on the writer. All paths, including a sustained burst of accepted reads,
                // pass through the same between-line timers. Direct submissions can keep
                // replenishing the fallback channel, so bound each visit to it too.
                let mut fallbacks_left = read_pool.queue_capacity();
                loop {
                    if let Some(one) = inline
                        && let Some((one, stop)) = self.take_up(
                            one,
                            trace,
                            &pending,
                            Some((&mut ws_manager, &mut ws_sync)),
                            mcp_http.as_mut().map(|m| (m, &mut mcp_http_sync)),
                            Some((&mut subs, &mut subs_seq, &commit_seq)),
                            Some(&read_pool),
                        )
                    {
                        if stop.if_idle {
                            if_idle = Some((one, stop));
                        } else {
                            stops.push((one, stop));
                        }
                        break 'lines;
                    }
                    if !is_ws_internal {
                        line_at = Some(Instant::now());
                    }
                    waiting.store(false, Ordering::SeqCst);
                    let _ = self.gate.drain_waiting_if_due();
                    let _ = self.gate.flush_group_commit_if_due(self.clock.now());
                    self.flush_due_subscriptions(&mut subs, &mut subs_seq, &commit_seq);
                    read_pool.sync_view(&self.gate);
                    if fallbacks_left == 0
                        || (!came_in_the_turn && whole_at.elapsed() >= WHOLE_TICK_AT_LEAST)
                    {
                        read_pool.wake_for_fallbacks();
                        break;
                    }
                    let Some(one) = lines.next_fallback(self, &read_pool) else {
                        break;
                    };
                    fallbacks_left -= 1;
                    is_ws_internal = false;
                    inline = Some(one);
                }
                next = lines.next_after_line(self, &read_pool, came_in_the_turn, whole_at);
            }
            self.flush_due_subscriptions(&mut subs, &mut subs_seq, &commit_seq);
            self.sync_ws_listener(&mut ws_manager, &mut ws_sync);
            self.sync_mcp_http_listener(mcp_http.as_mut(), &mut mcp_http_sync);
            self.sync_step_profile(&mut profile_sync);
        }
        // Close the connection-thread path before draining the queue. From here
        // on, challenges must go through Host::challenge for the stop handover.
        self.stopping.store(true, Ordering::Release);
        self.start_phase("stop_door");
        ws_manager.stop_accepting();
        self.ws_bound = None;
        if let Some(controller) = mcp_http.as_mut() {
            controller.stop_accepting();
        }
        self.mcp_http_bound = None;
        read_pool.shutdown_draining(|fallback| {
            if let Some((call, at)) = fallback.restored_asked {
                self.asked.restore(call, at);
            }
            if let Some(stop) = self.take_up(
                fallback.one,
                trace,
                &pending,
                Some((&mut ws_manager, &mut ws_sync)),
                mcp_http.as_mut().map(|m| (m, &mut mcp_http_sync)),
                Some((&mut subs, &mut subs_seq, &commit_seq)),
                None,
            ) {
                stops.push(stop);
            }
        });
        if supplied {
            talks.stopped.store(true, Ordering::SeqCst);
            let sides: Vec<_> = accepting
                .drain(..)
                .filter_map(|(_, a)| a.join().ok())
                .collect();
            self.drain(&asked, &talks, &mut stops, trace, &pending, &sides);
        }
        // Orderly close barrier: flush queued group writes, pending archival signatures, and any
        // dirty debounced subscriptions deterministically before shutting down sockets.
        let _ = self.gate.orderly_close_group_commit(self.clock.now());
        self.flush_all_subscriptions(&mut subs, &mut subs_seq, &commit_seq);
        self.answer_stops(stops, &pending);
        // No further answers. Only outstanding lines hold senders, never idle connections.
        // The last drop disconnects the channel; a blocked writer cannot extend the bound.
        drop(pending);
        let _ = written.recv_timeout(STOP_ANSWER_WAIT);
        self.gate.yield_to_door(None);
        // An unfinished lot never moved the base. A later driver starts afresh.
        for handed in self.handed.values_mut() {
            handed.sending = None;
        }
        // What the door's log was handed is written before the host ends (the `stop` line's open and call among it).
        log_written(STOP_ANSWER_WAIT);
        talks.stopped.store(true, Ordering::SeqCst);
        for (at, thread) in accepting {
            end_accepting(at.as_deref(), thread);
        }
        // Drop `asked` before shutting down WebSocket/peer threads so any in-flight `WsAuth` or
        // `CheckPeer` reply receiver wakes immediately rather than waiting on a dead door loop.
        drop(asked);
        if let Some(given) = &self.given {
            given.stop_peer_links();
        }
        self.owner_door_path = None;
        ws_manager.shutdown();
        if let Some(controller) = mcp_http.as_mut() {
            controller.shutdown();
        }
        Ok(())
    }

    /// A phase of the start or of the stop begins, for the step profile.
    fn start_phase(&self, name: &'static str) {
        if let Some(steps) = &self.steps {
            steps.phase(name);
        }
    }

    /// The step profile as the Setting `machine.step_profile` asks for it, read again whenever the
    /// store's commit or this machine's identity changes. A host started with [`STEP_PROFILE_VAR`]
    /// records every verb until the Setting names some.
    fn sync_step_profile(&mut self, seen: &mut Option<(u64, Id)>) {
        let key = (self.gate.seq(), self.gate.machine());
        let Some(steps) = self.steps.as_ref().filter(|_| *seen != Some(key)) else {
            return;
        };
        *seen = Some(key);
        let value = self
            .gate
            .machine_setting_in_force(&core_machine::KEY_STEP_PROFILE);
        let asked = match value.as_ref().map(core_machine::StepProfile::of_value) {
            Some(core_machine::StepProfile::Verbs(verbs)) => Some(Some(verbs)),
            Some(core_machine::StepProfile::All) => Some(None),
            _ => self.profile_from_start.then_some(None),
        };
        let was = steps.is_on();
        steps.switch(asked.is_some(), asked.flatten());
        if steps.is_on() && !was {
            say_probe_cost(Some(steps));
        }
    }

    /// What this process holds in memory, by part ([`memory_parts`]), said in the run log and given back.
    fn say_memory(&self) -> Value {
        let parts = memory_parts(self.gate.held_by_holder());
        let mut line = String::from("host.memory:");
        for (name, bytes) in &parts {
            line.push_str(&format!(" {name}={bytes}"));
        }
        let _ = writeln!(io::stderr().lock(), "{line}");
        Value::Object(parts.into_iter().map(|(name, bytes)| (name.into(), json!(bytes))).collect())
    }

    fn ws_listen_setting(&self) -> String {
        self.gate
            .machine_setting_in_force(&core_machine::KEY_WS_LISTEN)
            .and_then(|value| value.as_text().map(str::to_owned))
            .unwrap_or_else(|| core_machine::DEFAULT_WS_LISTEN.to_owned())
    }

    fn ws_address_setting(&self) -> Option<String> {
        self.gate
            .machine_setting_in_force(&core_machine::KEY_WS_ADDRESS)
            .and_then(|value| value.as_text().map(str::trim).map(str::to_owned))
            .filter(|text| {
                !text.is_empty() && !text.chars().any(|c| c.is_whitespace() || c.is_control())
            })
    }

    fn ws_plain_beyond_loopback_setting(&self) -> bool {
        self.gate
            .machine_setting_in_force(&core_machine::KEY_WS_PLAIN_BEYOND_LOOPBACK)
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
    }

    fn peer_redial_ms_setting(&self) -> u64 {
        self.gate
            .machine_setting_in_force(&core_machine::KEY_PEER_REDIAL_MS)
            .and_then(|value| value.as_int())
            .and_then(|ms| u64::try_from(ms).ok())
            .filter(|&ms| ms > 0)
            .unwrap_or(core_machine::PEER_REDIAL_DEFAULT_MS as u64)
    }

    fn sync_ws_listener(
        &mut self,
        ws: &mut ws_listener::Manager,
        seen: &mut Option<WsListenerSync>,
    ) {
        let key = WsListenerSync {
            seq: self.gate.seq(),
            machine: self.gate.machine(),
            signer: self.gate.machine_signer_key(),
        };
        if *seen == Some(key) && ws.initialized() {
            return;
        }
        *seen = Some(key);
        let configured = self.ws_listen_setting();
        let allow_plain = self.ws_plain_beyond_loopback_setting();
        let door_signer = self.gate.ws_door_signer();
        ws.reconcile(&configured, allow_plain, door_signer);
        self.ws_bound = ws.bound().map(str::to_owned);
        if let Some(given) = self.given.clone() {
            given.set_peer_redial_ms(self.peer_redial_ms_setting());
            for peer in given.links.connected_peers() {
                if !self.gate.is_peer_machine_standing(peer) {
                    given.links.disconnect(peer);
                    given.drop_from(peer);
                    self.met.remove(&peer);
                    self.handed.remove(&peer);
                    self.owed.remove(&peer);
                    self.waiting.remove(&peer);
                    self.pieces.remove(&peer);
                    self.incoming.discard(peer);
                }
            }
        }
    }

    /// Renews the outside door listener before replying whenever the Gate's machine id or door
    /// signing key changed, with zero Store reads on the unchanged fast path.
    fn sync_ws_door_identity(
        &mut self,
        ws: &mut ws_listener::Manager,
        seen: &mut Option<WsListenerSync>,
    ) {
        let machine = self.gate.machine();
        let signer = self.gate.machine_signer_key();
        if seen.is_some_and(|s| s.machine == machine && s.signer == signer) && ws.initialized() {
            return;
        }
        self.sync_ws_listener(ws, seen);
    }

    fn mcp_http_listen_setting(&self) -> String {
        self.gate
            .machine_setting_in_force(&core_machine::KEY_MCP_HTTP_LISTEN)
            .and_then(|value| value.as_text().map(str::to_owned))
            .unwrap_or_default()
    }

    fn sync_mcp_http_listener(
        &mut self,
        controller: Option<&mut Box<dyn McpHttpController>>,
        seen: &mut Option<McpHttpSync>,
    ) {
        let Some(controller) = controller else {
            return;
        };
        let key = McpHttpSync {
            seq: self.gate.seq(),
            machine: self.gate.machine(),
        };
        if *seen == Some(key) && controller.initialized() {
            return;
        }
        *seen = Some(key);
        let configured = self.mcp_http_listen_setting();
        controller.reconcile(&configured);
        self.mcp_http_bound = controller.bound().map(str::to_owned);
    }

    fn answer_ws_auth(&mut self, auth: ws_listener::WsAuth) {
        match auth {
            ws_listener::WsAuth::Challenge { call, reply } => {
                let _ = reply.send(self.challenge(call));
            }
            ws_listener::WsAuth::Bind {
                call,
                presented,
                reply,
            } => {
                let _ = reply.send(ws::upgrade::bind_connection_key(self, call, &presented));
            }
            ws_listener::WsAuth::BindInvitee {
                call,
                proof,
                channel_binding,
                reply,
            } => {
                let _ = reply.send(ws_invitee::bind_invitee_connection(
                    self,
                    call,
                    proof,
                    channel_binding,
                ));
            }
            ws_listener::WsAuth::BindPeer {
                call,
                binding,
                salt,
                proof,
                reply,
            } => {
                let _ = reply.send(ws_listener::bind_peer_connection(
                    self, call, &binding, &salt, &proof,
                ));
            }
            ws_listener::WsAuth::CheckPeer { peer, key, reply } => {
                let res = self
                    .gate
                    .verify_peer_membership(peer, &key)
                    .map_err(|r| r.to_string());
                let _ = reply.send(res);
            }
            ws_listener::WsAuth::BindMachineJoin {
                call,
                proof,
                channel_binding,
                reply,
            } => {
                let _ = reply.send(ws_machine::bind_machine_join_connection(
                    self,
                    call,
                    proof,
                    channel_binding,
                ));
            }
            ws_listener::WsAuth::DropChallenge { call } => {
                self.asked.remove(&call);
            }
        }
    }

    /// Takes one piece of work up and answers it. The Owner's word to stop is given back, to be
    /// answered later.
    #[allow(clippy::too_many_arguments)]
    fn take_up(
        &mut self,
        mut one: Asked,
        trace: bool,
        pending: &mpsc::Sender<()>,
        ws: Option<(&mut ws_listener::Manager, &mut Option<WsListenerSync>)>,
        mcp_http: Option<(&mut Box<dyn McpHttpController>, &mut Option<McpHttpSync>)>,
        mut subs: Option<(&mut ws_sub::SubBook, &mut u64, &AtomicU64)>,
        read_pool: Option<&read_pool::ReadPool>,
    ) -> Option<(Asked, Stop)> {
        enum AnswerOut {
            Text(String),
            Ws(ws::Answer),
        }

        match one.what {
            What::WsAuth(auth) => {
                self.answer_ws_auth(auth);
                return None;
            }
            What::SubOpen(open) => {
                if let Some((book, seq, commit_seq)) = subs {
                    self.answer_sub_open(*open, book, seq, commit_seq);
                }
                return None;
            }
            What::SubOpenBatch(batch) => {
                if let Some((book, seq, commit_seq)) = subs {
                    self.answer_sub_open_batch(*batch, book, seq, commit_seq);
                }
                return None;
            }
            What::SubClose(close) => {
                if let Some((book, _, _)) = subs {
                    book.remove_sub(close);
                }
                return None;
            }
            What::SubCloseBatch(batch) => {
                if let Some((book, _, _)) = subs {
                    book.remove_subs(batch);
                }
                return None;
            }
            What::SubFlush(conn) => {
                if let Some((book, seq, commit_seq)) = subs {
                    self.flush_conn_subscriptions(conn, book, seq, commit_seq);
                }
                return None;
            }
            What::WsConnClosed(conn) => {
                if let Some((book, _, _)) = subs {
                    book.remove_conn(conn);
                }
                return None;
            }
            What::PeerLinkInstall {
                peer,
                key,
                commit,
                reply,
            } => {
                let installed = if self.gate.is_peer_machine_standing(peer)
                    && self.gate.verify_peer_membership(peer, &key).is_ok()
                {
                    let id = commit();
                    if id.is_some() {
                        self.meet(peer);
                        self.handed.entry(peer).or_default().reset_for_relink();
                    }
                    id
                } else {
                    None
                };
                let _ = reply.send(installed);
                return None;
            }
            What::PeerWake => {
                return None;
            }
            What::PeerFetch {
                from,
                req_bytes,
                reply,
            } => {
                let res = match postcard::from_bytes::<core_gate::host::PeerReadRequest>(&req_bytes)
                {
                    Ok(req) => self
                        .gate
                        .serve_peer_read(from, req, self.clock.now())
                        .map(|resp| postcard::to_allocvec(&resp).expect("PeerReadResponse encodes"))
                        .map_err(|r| r.to_string()),
                    Err(e) => Err(format!("peer_read request does not decode: {e}")),
                };
                reply(res);
                return None;
            }
            What::Moment(reply) => {
                // The commit a count names is kept outside the Store, to compare it by: the commits of the plain
                // reads that wait are written first.
                let written = self.gate.drain_waiting();
                let _ = reply.send(written.map(|()| self.gate.store_snapshot()));
                return None;
            }
            _ => {}
        }
        // The step profile: the loop takes the line up, and the line's parse begins.
        Step::Parse.begins(one.steps.as_ref());
        let before = core_store::rows_read();
        let answering = Instant::now();
        let parts_before = core_store::write_times();
        let (answer, ends, stop) = match &mut one.what {
            What::Line { line, side, meta } => {
                let (answer, stop) =
                    self.answer_line(line, *side, Some((meta, one.steps.as_ref())));
                (AnswerOut::Text(answer), Ends::Nothing, stop)
            }
            What::Rpc(call) => {
                let (answer, ends) = self.answer_rpc(call);
                (AnswerOut::Text(answer), ends, None)
            }
            What::RpcBatch(batch) => {
                let subs_ref = match &mut subs {
                    Some((book, seq, commit_seq)) => Some((&mut **book, &mut **seq, *commit_seq)),
                    None => None,
                };
                let (answer, ends) = self.answer_rpc_batch(batch, subs_ref);
                (AnswerOut::Ws(answer), ends, None)
            }
            What::InviteePrepare(prep) => {
                let (answer, ends) = self.answer_invitee_prepare(prep);
                (AnswerOut::Text(answer), ends, None)
            }
            What::InviteeLand(land) => {
                let (answer, ends) = self.answer_invitee_land(land);
                (AnswerOut::Text(answer), ends, None)
            }
            What::MachineJoinRedeem(req) => {
                let (answer, ends) = self.answer_machine_redeem(req);
                (AnswerOut::Text(answer), ends, None)
            }
            What::WsAuth(_)
            | What::SubOpen(_)
            | What::SubOpenBatch(_)
            | What::SubClose(_)
            | What::SubCloseBatch(_)
            | What::SubFlush(_)
            | What::WsConnClosed(_)
            | What::PeerLinkInstall { .. }
            | What::PeerWake
            | What::PeerFetch { .. }
            | What::Moment(_) => unreachable!(),
            What::PeerRead {
                id,
                from,
                req_bytes,
                ..
            } => (
                AnswerOut::Text(self.answer_peer_read(id.clone(), *from, req_bytes)),
                Ends::Nothing,
                None,
            ),
        };
        one.items = std::mem::take(&mut self.items);
        let rows = core_store::rows_read().saturating_sub(before);
        DOOR_ROWS_READ.fetch_add(rows, Ordering::Relaxed);
        if trace {
            let (method, verb) = one.what.method_and_verb();
            eprintln!(
                "host.line: {} {} {} {method} {verb} {} took={}us waited={}us rows={rows}",
                unix_ms(),
                answering.elapsed().as_millis(),
                answering.duration_since(one.came).as_millis(),
                write_parts(parts_before),
                answering.elapsed().as_micros(),
                answering.duration_since(one.came).as_micros()
            );
            // Row m3-hook-reads-flat-with-the-companies: each line's rows read, `host.linerows: <method> <verb> <rows>`.
            eprintln!("host.linerows: {method} {verb} {rows}");
        }
        if let Some(stop) = stop {
            return Some((one, stop));
        }
        self.lend_peer_proof();
        if may_change_ws_setting(&one.what) {
            if let Some((ws_manager, ws_sync)) = ws {
                self.sync_ws_listener(ws_manager, ws_sync);
            }
            if let Some((controller, mcp_sync)) = mcp_http {
                self.sync_mcp_http_listener(Some(controller), mcp_sync);
            }
        } else if let Some((ws_manager, ws_sync)) = ws {
            self.sync_ws_door_identity(ws_manager, ws_sync);
        }
        // Push affected subscription updates BEFORE replying to the committing call so causal
        // ordering (`sub.data` / `sub.batch` before `rpc.response` / `rpc.batch.response`) holds
        // on the committing connection, and revocations evict bound keys immediately.
        if let Some((book, seq, commit_seq)) = subs {
            let committing_conn = match &one.what {
                What::Rpc(call) => call.conn(),
                What::RpcBatch(batch) => Some(batch.conn()),
                _ => None,
            };
            let force_immediate = !book.is_empty() && may_revoke_bound_key(&one.what);
            self.notify_subscriptions_after(
                book,
                seq,
                commit_seq,
                committing_conn,
                force_immediate,
            );
        }
        // Another connection can submit directly as soon as this reply is visible.
        if let Some(pool) = read_pool {
            pool.sync_view(&self.gate);
        }
        match answer {
            AnswerOut::Text(line) => one.answer(line, ends, pending),
            AnswerOut::Ws(ws_answer) => one.answer_ws(ws_answer),
        }
        None
    }

    fn door_stop_wait_in_force(&self) -> Option<Duration> {
        self.gate
            .machine_setting_in_force(&core_machine::KEY_DOOR_STOP_WAIT_MS)
            .and_then(|value| door_stop_wait_from_value(&value))
    }

    /// The end of a door on supplied listeners, whose queue the next host serves: every line that
    /// came on a connection this door took is answered, and each connection is ended without a line
    /// being lost on it ([`Talks::end`]). Left open are the callers of `stops`, answered after this,
    /// and any live line (bounded only when `machine.door_stop_wait_ms` is set). A challenge that
    /// is out holds the stop up only while its proof may still come ([`Host::awaits_proof`]). One
    /// whose proof did not is left to the next host, which takes it as this one would
    /// ([`crate::challenges`]).
    fn drain(
        &mut self,
        asked: &mpsc::Receiver<Asked>,
        talks: &Talks,
        stops: &mut Vec<(Asked, Stop)>,
        trace: bool,
        pending: &mpsc::Sender<()>,
        sides: &[Acceptor],
    ) {
        let grace = self.door_stop_wait_in_force();
        let began = Instant::now();
        let mut until = grace.map(|limit| began + 2 * limit);
        let mut looked = began;
        self.asked_behind_stop = Some(Vec::new());
        while until.is_none_or(|u| Instant::now() < u) {
            // `call_as` may send the proof of a challenge on a second connection.
            // This process can answer it at once. While one is outstanding, look for
            // its continuation, even for a challenge taken just behind the stop.
            // An abandoned challenge must not keep the old program alive.
            if self.started_as.is_some() && self.awaits_proof(began, looked, grace) {
                looked = Instant::now();
                for side in sides {
                    while side.take_one().is_ok() && looked.elapsed() < ACCEPT_LOOK {}
                }
            } else if talks.end(began, grace) <= stops.len() {
                break;
            }
            if let Ok(one) = asked.recv_timeout(ACCEPT_LOOK) {
                match self.take_up(one, trace, pending, None, None, None, None) {
                    // The door stops on another's word: this asker is not the one to start the next host.
                    Some((one, stop)) if stop.if_idle => one.answer_if_idle(stop, false, pending),
                    stop => stops.extend(stop),
                }
                if let Some(limit) = grace {
                    until = until.map(|u| u.max(Instant::now() + limit));
                }
            }
        }
        self.asked_behind_stop = None;
        // Nobody this door took is left who could prove what is still out: such a proof comes to
        // the next host, which opens these keys once this one closed them.
        if let Err(e) = self.asked.lock().leave() {
            log_line(format!(
                "host.door: the challenges that wait for their calls were not left to the next host: {e}"
            ));
        }
    }

    /// Whether a supplied door whose stop `began` then looks at its listeners again, after its last
    /// look at `looked`, for the proof of a challenge that is out: for as long as `grace` when
    /// `machine.door_stop_wait_ms` is set. When it is not, a challenge that was out at the stop
    /// lapses [`TALK_QUIET`] behind it, and one handed out since as long behind its hand-out
    /// ([`proof_may_come`]). That is measured at the last look and not now: a proof that came in
    /// time, while a slow line was answered, is still taken. One whose window ended is let go first
    /// and never waited for: its proof is refused whenever it comes.
    fn awaits_proof(&mut self, began: Instant, looked: Instant, grace: Option<Duration>) -> bool {
        let mut asked = self.asked.lock();
        asked.run_out();
        let Some(handed_out) = &mut self.asked_behind_stop else {
            return false;
        };
        handed_out.retain(|(call, _)| asked.contains_key(call));
        match grace {
            Some(limit) => !asked.is_empty() && began.elapsed() < limit,
            None if looked < began + TALK_QUIET => !asked.is_empty(),
            None => proof_may_come(handed_out, looked),
        }
    }

    /// Answers the Owner's `stop`, after every other line: the commits of the plain reads that wait
    /// are written before the answer. When that write fails, `stop` is answered with the refusal,
    /// never as done, and the door stops all the same.
    fn answer_stops(&mut self, stops: Vec<(Asked, Stop)>, pending: &mpsc::Sender<()>) {
        let written = self.gate.drain_waiting();
        for (one, Stop { id, .. }) in stops {
            let answer = match &written {
                Ok(()) => result(id, json!({"stopping": true, "commit": self.gate.seq()})),
                Err(refusal) => {
                    let (code, message, data) = refused(refusal.clone());
                    error(id, code, &message, data)
                }
            };
            one.answer(answer, Ends::Host, pending);
        }
    }

    /// An immediate reply, or no reply yet and the Owner's word to stop.
    fn answer_line(
        &mut self,
        line: &str,
        side: Side,
        context: Option<(&mut AnswerMeta, Option<&StepHandle>)>,
    ) -> (String, Option<Stop>) {
        let mut unlogged = AnswerMeta::default();
        let (meta, steps) = context.unwrap_or((&mut unlogged, None));
        if line.trim_start().starts_with('[') {
            return self.answer_batch_line(line, side, meta, steps);
        }
        let request: Request = match serde_json::from_str(line) {
            Ok(request) => request,
            Err(e) => {
                let raw: Value = serde_json::from_str(line).unwrap_or(Value::Null);
                *meta = AnswerMeta::fallback(raw["method"].as_str(), &raw["params"]);
                let why = format!("the line is no request: {}", unquoted(&e.to_string(), &raw));
                return (error(Value::Null, -32700, &why, None), None);
            }
        };
        let id = request.id.unwrap_or(Value::Null);
        let params: Params = match request
            .params
            .as_deref()
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose()
        {
            Ok(params) => params.unwrap_or_default(),
            Err(e) => {
                let params = request.params.map_or("", RawValue::get);
                let raw = serde_json::from_str(params).unwrap_or(Value::Null);
                *meta = AnswerMeta::fallback(request.method.as_deref(), &raw);
                let why = format!("the params do not read: {}", unquoted(&e.to_string(), &raw));
                return (error(id, -32602, &why, None), None);
            }
        };
        meta.method = log_name(request.method.as_deref());
        if meta.method != "calls" || params.calls.is_none() {
            meta.verbs.push(log_name(params.verb.as_deref()));
        } else if params.calls.as_ref().is_some_and(Vec::is_empty) {
            meta.verbs.push("-".into());
        }
        let Some(method) = request.method else {
            return (error(id, -32600, "the request names no method", None), None);
        };
        let answered = match method.as_str() {
            "status" => Ok(self.door_status()),
            "started_as" if side == Side::Owners => Ok(json!(self.started_as)),
            "started_as" => Err(not_the_owners_side("only a caller on the Owner's side of the door (its socket) asks how the program started")),
            // The store's own count of the rows its reads handed out while this host answered lines at its door (its
            // own turns between two lines not counted): what a read costs, measured as the difference around it
            // (tools/m2/room_read_flat.sh), never by a clock.
            "memory_by_part" if side == Side::Owners => Ok(self.say_memory()),
            "rows_read" => Ok(json!({"rows_read": DOOR_ROWS_READ.load(Ordering::Relaxed)})),
            "presence" => self.door_presence(&params),
            "group_commit_status" => Ok(self.door_group_commit_status()),
            "group_commit_flush" if side == Side::Owners => self.door_group_commit_flush(&params),
            "group_commit_flush" => Err(not_the_owners_side(
                "group_commit_flush is taken on the Owner's side of the door alone",
            )),
            "challenge" => self.door_challenge(&params),
            "arrived" => self.door_arrived(&params, side),
            "detached_facts" => self.door_detached_facts(&params, side),
            "report_intake_for" => self.door_report_intake_for(&params, side),
            "linked" => Ok(self.door_linked()),
            "form_schema" => self.door_form_schema(&params),
            "call" => self.door_call_stepped(params, side, steps),
            "calls" => self.door_calls(&params, side, &mut meta.verbs),
            "host_moment" => self.door_host_moment(params, side),
            "acts_to_sign" => self.door_acts_to_sign(&params),
            "hand_signed_acts" => self.door_hand_signed_acts(params),
            "answer_pairing" if side == Side::Owners => self.door_answer_pairing(&params),
            "waiting_pairings" if side == Side::Owners => Ok(self.door_waiting_pairings()),
            "waiting_pairings" => Err(not_the_owners_side(
                "waiting_pairings is taken on the Owner's side of the door alone",
            )),
            "seal_row" if side == Side::Owners => self.door_seal_row(&params),
            "open_sealed_row" if side == Side::Owners => self.door_open_sealed_row(&params),
            "seal_row" | "open_sealed_row" => Err(not_the_owners_side("seal_row and open_sealed_row are taken on the Owner's side of the door alone")),
            "project_frame" if side == Side::Owners => self.door_project_frame(request.params),
            "project_frame" => Err(not_the_owners_side(
                "project_frame is taken on the Owner's side of the door alone",
            )),
            "give" if side == Side::Owners => Err((-32001, "this host hears no other machine at its door: it was opened with no path door to door".into(), None)),
            "prove" if side == Side::Owners => Err((-32001, "this host hears no other machine at its door: it proves no machine to one".into(), None)),
            "fetch_challenge" | "peer_read" if side == Side::Owners => Err((-32001, "this host hears no other machine at its door: it was opened with no path door to door".into(), None)),
            "answer_pairing" | "give" | "prove" | "fetch_challenge" | "peer_read" => Err(not_the_owners_side("answer_pairing, give, prove, fetch_challenge and peer_read are taken on the Owner's side of the door alone")),
            "stop" if side == Side::Owners && params.pid.is_some_and(|pid| pid != std::process::id()) => {
                Err((-32001, "this stop is for another process: this host serves on".into(), None))
            }
            "stop" | "stop_if_idle" if side == Side::Owners => {
                let if_idle = method == "stop_if_idle";
                return (String::new(), Some(Stop { id, if_idle }));
            }
            "stop" => Err(not_the_owners_side("stop is taken on the Owner's side of the door alone")),
            "stop_if_idle" => Err(not_the_owners_side("stop_if_idle is taken on the Owner's side of the door alone")),
            other => Err((-32601, format!("no method {other} at the door"), None)),
        };
        let reply = match answered {
            Ok(value) => {
                meta.result(&value);
                result(id, value)
            }
            Err((code, message, data)) => {
                meta.receipts.push(data.as_ref().and_then(LogReceipt::of));
                error(id, code, &message, data)
            }
        };
        (reply, None)
    }

    fn answer_peer_read(
        &mut self,
        id: Value,
        from: core_machine::MachineId,
        req_bytes: &[u8],
    ) -> String {
        let req: core_gate::host::PeerReadRequest = match postcard::from_bytes(req_bytes) {
            Ok(req) => req,
            Err(e) => {
                return error(
                    id,
                    -32602,
                    &format!("peer_read request does not decode: {e}"),
                    None,
                );
            }
        };
        match self.gate.serve_peer_read(from, req, self.clock.now()) {
            Ok(resp) => {
                let bytes = postcard::to_allocvec(&resp).expect("PeerReadResponse encodes");
                result(id, json!({ "response": core_base::hex::encode(&bytes) }))
            }
            Err(refusal) => {
                let (code, message, data) = refused(refusal);
                error(id, code, &message, data)
            }
        }
    }

    fn door_status(&self) -> Value {
        let standing = self.gate.standing();
        let (heap_live, heap_peak) = crate::heap::live_and_peak();
        let stock = STOCK_PACKS.get().copied();
        let (packs_changed, stock_missing) = self.gate.pack_status(stock.unwrap_or(&[]));
        let mut status = json!({
            "vault": standing.vault.map(|v| v.0.to_hex()),
            "machine": self.gate.machine().to_hex(),
            "commit": self.gate.seq(),
            // The journal's bytes this process appended, by kind (row m3-an-act-is-small-in-the-vault): [kind, steps, bytes].
            "journal_by_kind": core_store::journal_bytes_by_kind().into_iter().map(|(k, n, b)| json!([k, n, b])).collect::<Vec<Value>>(),
            // What the store holds in memory by holder, and the heap as the program's allocator counts it (row
            // m3-an-act-is-small-in-memory): [holder, entries, bytes, spare capacity among them].
            "held_by_holder": self.gate.held_by_holder().into_iter().map(|(h, n, b, s)| json!([h, n, b, s])).collect::<Vec<Value>>(),
            "heap": {"live": heap_live, "peak": heap_peak},
            "first_person": self.gate.first_person().map(|p| serde_json::to_value(p).unwrap_or(Value::Null)),
            "joined": standing.joined,
            "rooted": standing.rooted,
            "ws_door": self.ws_bound,
            "mcp_http_door": self.mcp_http_bound,
            "packs_changed": packs_changed.iter().map(|c| json!({
                "pack": c.pack.as_str(),
                "in_force": c.in_force.to_string(),
                "linked": c.linked.to_string(),
                "asks": serde_json::to_value(&c.asks).unwrap_or(Value::Null),
                "act": core_pack::verbs::ACCEPT_UPGRADE.as_str(),
            })).collect::<Vec<Value>>(),
        });
        if let Some(stamp) = BUILT_FROM.get() {
            status["built_from"] = json!(stamp);
        }
        if stock.is_some() {
            status["stock_packs_not_in_force"] = json!(stock_missing);
        }
        self.with_host_moments(status)
    }

    /// Advertise only installed observers, on replies a start already needs.
    fn with_host_moments(&self, reply: Value) -> Value {
        with_host_moments(reply, self.gate.active_host_moments())
    }

    /// Ephemeral presence/cursor lane at the door: pure in-memory routing with ZERO Store mutations,
    /// ZERO receipts, and ZERO signatures.
    fn door_presence(&mut self, params: &Params) -> Result<Value, (i64, String, Option<Value>)> {
        let action = params.action.as_deref().unwrap_or_else(|| {
            if params.actor.is_some() || params.cursor.is_some() || params.state.is_some() {
                "update"
            } else {
                "list"
            }
        });
        let now_ms = self.clock.now().recording.0;
        let result = match action {
            "update" => {
                let room = params.room.clone().unwrap_or_else(|| "default".to_string());
                let actor = params.actor.clone().ok_or_else(|| {
                    (
                        -32602,
                        "`actor` is required for presence update".to_string(),
                        None,
                    )
                })?;
                let cursor = params.cursor.clone().unwrap_or_default();
                let state = params.state.clone().unwrap_or_else(|| "active".to_string());
                let entry = self
                    .gate
                    .update_ephemeral_presence(room, actor, cursor, state, now_ms);
                json!({
                    "ephemeral": true,
                    "store_mutated": false,
                    "commit": self.gate.seq(),
                    "entry": entry,
                    "events": self.gate.group_commit_telemetry().ephemeral_presence_events,
                    "active": self.gate.ephemeral_presence_count(),
                })
            }
            "list" => {
                let entries = self.gate.list_ephemeral_presence(params.room.as_deref());
                json!({
                    "ephemeral": true,
                    "store_mutated": false,
                    "commit": self.gate.seq(),
                    "events": self.gate.group_commit_telemetry().ephemeral_presence_events,
                    "active": self.gate.ephemeral_presence_count(),
                    "entries": entries,
                })
            }
            "clear" => {
                let room = params.room.as_deref().unwrap_or("default");
                let actor = params.actor.as_deref().ok_or_else(|| {
                    (
                        -32602,
                        "`actor` is required for presence clear".to_string(),
                        None,
                    )
                })?;
                let cleared = self.gate.clear_ephemeral_presence(room, actor);
                json!({
                    "ephemeral": true,
                    "store_mutated": false,
                    "commit": self.gate.seq(),
                    "cleared": cleared,
                    "active": self.gate.ephemeral_presence_count(),
                })
            }
            other => {
                return Err((
                    -32602,
                    format!("unknown presence action `{other}` (expected update, list, or clear)"),
                    None,
                ));
            }
        };
        Ok(result)
    }

    /// Visible N4=B group-commit telemetry, policy binding, and ephemeral presence counts.
    fn door_group_commit_status(&self) -> Value {
        let policy = self.gate.group_commit_policy();
        let t = self.gate.group_commit_telemetry();
        let group_summary = t.group_summary();
        let direct_summary = t.direct_summary();
        json!({
            "commit": self.gate.seq(),
            "term_or_cut": self.gate.group_commit_term(),
            "policy": {
                "commit_window_ms": policy.commit_window_ms,
                "suite": policy.suite.as_str(),
                "batch_eligibility": policy.eligibility.as_str(),
                "retention": policy.retention.as_str(),
                "opt_out": policy.opt_out,
                "policy_revision": policy.policy_revision,
                "valid": policy.valid,
            },
            "queued_entries": t.queued_entries,
            "queued_bytes": t.queued_bytes,
            "pending_archival_batches": t.pending_archival_batches,
            "group_commits": t.group_commits,
            "group_entries": t.group_entries,
            "group_signatures": t.group_signatures,
            "archival_signatures": t.archival_signatures,
            "group_bytes": t.group_bytes,
            "direct_commits": t.direct_commits,
            "direct_signatures": t.direct_signatures,
            "direct_bytes": t.direct_bytes,
            "ephemeral_presence_events": t.ephemeral_presence_events,
            "active_presence_entries": self.gate.ephemeral_presence_count(),
            "p50_queue_delay_ms": group_summary.p50_queue_delay_ms,
            "p95_queue_delay_ms": group_summary.p95_queue_delay_ms,
            "group_bytes_per_write": group_summary.bytes_per_write,
            "direct_bytes_per_write": direct_summary.bytes_per_write,
            "last_flush_reason": t.last_flush_reason.map(|r| r.as_str()),
            "last_proof_status": t.last_proof_status.map(|s| s.as_str()),
        })
    }

    /// Explicit non-blocking flush of queued group writes (and optional CL-4=A archival barrier).
    fn door_group_commit_flush(
        &mut self,
        params: &Params,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let now = self.clock.now();
        let report = if params.barrier == Some(true) {
            self.gate.publish_push_release_barrier(now)
        } else {
            self.gate
                .flush_group_commit(core_gate::commit::FlushReason::ExplicitFlush, now)
        }
        .map_err(refused)?;
        Ok(json!({
            "flush_reason": report.reason.as_str(),
            "batch_seq": report.batch_seq,
            "committed_seq": report.committed_seq,
            "outcomes": report.outcomes.len(),
            "archival_flushed": report.archival_flushed,
            "status": self.door_group_commit_status(),
        }))
    }

    /// The turns of a room that came in from another machine after a commit (row m3-late-carried-answer-is-recalled):
    /// the Gate notes each turn row its commits took in from another machine, in the order of receipt
    /// ([`core_gate::Gate::turns_came_in`]); of them, the turns of `room` after `after`, by id, so a turn carried in
    /// late, at a moment older than what a reader read last, is found by its arrival. With them `commit`, the store's
    /// commit now (the `after` of the next read), and `kept`: false when this open does not hold every turn that came
    /// in after `after` (a host that started since): then no turn is named, and the reader reads the room back once.
    ///
    /// An id is told only to a caller who may read that turn (row m3-arrived-ids-held-to-the-roster): each is read by
    /// `talk.read.turn` at `place` as the caller, by the same call a reader makes ([`Host::door_call`]), and kept only
    /// when that read gives the turn, so the room's roster and a row's holders judge it as they judge the read. The
    /// caller is proved by `calls`, its proofs for calls of its own names (`[{"call": <name>, "as": <proof>}]`, as
    /// `challenge` with `calls` gives them to sign): the first for its read of the room (row
    /// m3-arrived-count-held-to-the-roster), then one for each turn read in turn. None given: on the Owner's side
    /// the key this machine signs with reads; on the seats' side nobody is proved and no id is told. A caller told
    /// no id is answered as for a room where nothing came in; its cursor moves past the ids all the same. A caller who
    /// reads the room, with more turns than proofs left: no id, `kept` false, and the reader reads the room back once.
    /// A caller who does not read the room is never told how many turns came in.
    fn door_arrived(
        &mut self,
        params: &Params,
        side: Side,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let asked = params
            .room
            .as_deref()
            .and_then(core_base::hex::decode_vec_any_case)
            .and_then(|room| Id::from_stored(&room))
            .ok_or_else(|| {
                (
                    -32602,
                    "`room` of arrived is a room's id in hex".to_string(),
                    None,
                )
            })?;
        let mut told = Vec::new();
        for one in params.calls.iter().flatten() {
            let one: Told = serde_json::from_str(one.get()).map_err(|_| {
                (
                    -32602,
                    "`calls` of arrived is a list of a call's name and its proof (`call`, `as`)"
                        .to_string(),
                    None,
                )
            })?;
            told.push(one);
        }
        // A room's turns are kept under its conversation's key (pack-talk's `conversation_of`).
        let room = Id::of(TALK_CONVERSATION, &[asked.to_stored().as_slice()]).to_stored();
        let after = params.after.unwrap_or(0);
        // The commit this answer names is kept outside the Store (a reader's mark of the room): the commits of the
        // plain reads that wait are written first.
        self.gate.drain_waiting().map_err(refused)?;
        let came_in = self.gate.turns_came_in(&room, after);
        let answer = match came_in {
            None => json!({"commit": self.gate.seq(), "kept": false, "turns": []}),
            Some((last, keys)) => {
                // Whether the caller reads the room at all is decided first (row m3-arrived-count-held-to-the-roster):
                // by its own read of the room's newest turn, with its first proof. A caller that read does not give the
                // room is answered as for a room where nothing came in, however many turns came in, and spends no
                // further proof; a caller who reads the room is told the ids as before, by the proofs left.
                let mut proofs = told.iter();
                let reads_room = keys.is_empty()
                    || told.is_empty()
                    || {
                        let args = json!({"room": asked.to_hex(), "after": null, "rows": 1, "order": "NewestFirst"});
                        self.read_as(params, side, proofs.next(), READ_ROOM, &args)
                            .is_some_and(|read| {
                                read.pointer("/output/head").is_some_and(|h| !h.is_null())
                                    || read
                                        .pointer("/output/turns")
                                        .and_then(Value::as_array)
                                        .is_some_and(|t| !t.is_empty())
                            })
                    };
                let proofs: Vec<&Told> = proofs.collect();
                if !reads_room {
                    json!({"commit": last, "kept": true, "turns": []})
                } else if !told.is_empty() && proofs.len() < keys.len() {
                    json!({"commit": last, "kept": false, "turns": []})
                } else {
                    let ids: Vec<Id> = keys
                        .iter()
                        .filter_map(|key| Id::from_stored(key.key.get(room.len()..)?))
                        .collect();
                    let mut turns = Vec::new();
                    for (i, turn) in ids.iter().enumerate() {
                        let proof = proofs.get(i).copied();
                        if proof.is_none() && side == Side::Seats {
                            break;
                        }
                        let args = json!({"room": asked.to_hex(), "turn": turn.to_hex()});
                        if self
                            .read_as(params, side, proof, READ_TURN, &args)
                            .is_some_and(|read| {
                                read.pointer("/output/turn").is_some_and(|t| !t.is_null())
                            })
                        {
                            turns.push(turn.to_hex());
                        }
                    }
                    json!({"commit": last, "kept": true, "turns": turns})
                }
            }
        };
        // The challenges asked for proofs no read used are let go.
        for one in &told {
            if let Some(name) = &one.call {
                self.asked.remove(&CallId::of(&[name.as_bytes()]));
            }
        }
        Ok(answer)
    }

    /// One read `arrived` makes as the caller: `verb` on `args` at the place `arrived` names, proved by `proof` (none:
    /// this machine's key on the Owner's side), by the same call a reader makes ([`Host::door_call`]). `None` when
    /// it is refused.
    fn read_as(
        &mut self,
        params: &Params,
        side: Side,
        proof: Option<&Told>,
        verb: &str,
        args: &Value,
    ) -> Option<Value> {
        let one = Params {
            omit_raw: false,
            wire: None,
            verb: Some(verb.to_string()),
            args: RawValue::from_string(args.to_string()).ok(),
            place: params.place.clone(),
            call: proof.and_then(|p| p.call.clone()),
            as_: proof.and_then(|p| p.as_.clone()),
            ..Params::default()
        };
        self.door_call(one, side).ok()
    }

    fn run_detached_call(
        &mut self,
        place: &Value,
        side: Side,
        proof: Option<&Told>,
        verb: &str,
        args_bytes: &[u8],
    ) -> Result<CallAnswer, (i64, String, Option<Value>)> {
        let params = Params {
            omit_raw: false,
            wire: None,
            verb: Some(verb.to_string()),
            args_raw: Some(core_base::hex::encode(args_bytes)),
            place: Some(place.clone()),
            call: proof.and_then(|p| p.call.clone()),
            as_: proof.and_then(|p| p.as_.clone()),
            ..Params::default()
        };
        let (call, verb, input, place, presented) = self.call_parts(params, side)?;
        match presented {
            Some(presented) => Ok(self.call(CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            })),
            None => self
                .call_with_this_machines_key(call, verb, input, place)
                .ok_or_else(|| {
                    (
                        -32001,
                        "this machine keeps no key it signs with".into(),
                        None,
                    )
                }),
        }
    }

    fn release_challenges(&mut self, told: &[Told]) {
        for one in told {
            if let Some(name) = &one.call {
                self.asked.remove(&CallId::of(&[name.as_bytes()]));
            }
        }
    }

    /// Caller-proved facts for `oneiron --as FOLDER job authorize`: checks an existing accepted
    /// binding through `gpu.order.for_ticket` before reading `model.roles` and `model.offers`
    /// through the real Gate under the same caller proof and place.
    fn door_detached_facts(
        &mut self,
        params: &Params,
        side: Side,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        use core_pack_api::decls::grant::Holder;
        use core_pack_api::decls::setting::{SlotStanding, Source, ValueInForce};
        use core_rows::store::{RowKey, View};
        use pack_gpu_jobs::forms::JobTicket;
        use pack_model_routing::forms::{Bind, CallKind, OffersAsked, read_whole};
        use pack_model_routing::{keys as model_keys, verbs as model_verbs};

        #[derive(serde::Deserialize)]
        struct Query {
            ticket: Id,
            lead: Id,
            role: Option<String>,
            difficulty: Option<String>,
            need: Option<String>,
            max_ms: Option<u64>,
            existing_only: bool,
        }
        #[derive(serde::Deserialize, serde::Serialize)]
        struct StoredBinding {
            ticket: JobTicket,
            authorised_by: Id,
            placed: bool,
        }

        let place_val = params.place.clone().ok_or_else(|| {
            (
                -32602,
                "`place` of detached_facts is required".to_string(),
                None,
            )
        })?;
        let place = self.forms.outer_place(place_val.clone()).map_err(|why| {
            (
                -32602,
                format!("`place` of detached_facts is invalid: {why}"),
                None,
            )
        })?;
        let raw_args = params.args.as_deref().ok_or_else(|| {
            (
                -32602,
                "`args` of detached_facts is required".to_string(),
                None,
            )
        })?;
        let query: Query = serde_json::from_str(raw_args.get()).map_err(|_| {
            (
                -32602,
                "`args` of detached_facts is invalid".to_string(),
                None,
            )
        })?;
        let mut told = Vec::new();
        for one in params.calls.iter().flatten() {
            let one: Told = serde_json::from_str(one.get()).map_err(|_| {
                (
                    -32602,
                    "`calls` of detached_facts is invalid".to_string(),
                    None,
                )
            })?;
            told.push(one);
        }

        let is_auth_word = |w: &str| {
            w.starts_with("grant.")
                || w.starts_with("scope.")
                || w.starts_with("people.")
                || w.starts_with("host.door_not_the_owners_side")
                || matches!(
                    w,
                    "gate.not_signed" | "gate.direct_only" | "gate.wrong_place" | "gate.no_proof"
                )
        };

        let failed_call = |data: Option<Value>| {
            let word = data
                .as_ref()
                .and_then(|d| d.get("word"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let status = if is_auth_word(word) || side == Side::Seats {
                "denied"
            } else {
                "no_answer"
            };
            json!({"status": status, "word": word})
        };

        let result: Value = (|| {
            // Step 1: Check existing accepted binding via `gpu.order.for_ticket` before planning anew.
            let ticket_args = postcard::to_allocvec(&query.ticket).unwrap_or_default();
            match self.run_detached_call(
                &place_val,
                side,
                told.first(),
                pack_gpu_jobs::verbs::ORDER_FOR_TICKET.as_str(),
                &ticket_args,
            ) {
                Ok(CallAnswer::Done { receipt, .. }) => {
                    let caller = receipt.for_whom.person_id();
                    if caller != Some(query.lead)
                        || receipt.actor != Holder::person(query.lead)
                        || self.gate.is_owner_person(query.lead)
                    {
                        return json!({"status": "denied"});
                    }
                    let snapshot = self.gate.store_snapshot();
                    let tkey = RowKey::new(
                        pack_gpu_jobs::kinds::TICKET,
                        postcard::to_allocvec(&(place, query.ticket)).unwrap_or_default(),
                    );
                    let stored_ticket = snapshot
                        .get(&tkey)
                        .and_then(|r| r.read_in_form::<Id>().ok())
                        .and_then(|order_id| {
                            let mut bkey_bytes = order_id.to_stored().to_vec();
                            bkey_bytes.push(b'/');
                            let bkey = RowKey::new(pack_gpu_jobs::kinds::BINDING, bkey_bytes);
                            snapshot
                                .get(&bkey)
                                .and_then(|r| r.read_in_form::<StoredBinding>().ok())
                        })
                        .filter(|b| {
                            b.ticket.target.place == place
                                && b.ticket.target.lead == query.lead
                                && b.ticket.ticket == query.ticket
                        })
                        .map(|b| b.ticket);
                    return match stored_ticket {
                        Some(ticket) => json!({"status": "existing", "ticket": ticket}),
                        None => json!({"status": "no_answer"}),
                    };
                }
                Ok(CallAnswer::Held { .. }) => return json!({"status": "held"}),
                Ok(CallAnswer::Refused { refusal, receipt }) => {
                    if let Some(r) = &receipt
                        && (r.for_whom.person_id() != Some(query.lead)
                            || r.actor != Holder::person(query.lead)
                            || self.gate.is_owner_person(query.lead))
                    {
                        return json!({"status": "denied"});
                    }
                    let w = refusal.word.as_str();
                    if w != pack_gpu_jobs::words::INVALID_BINDING.as_str() {
                        if is_auth_word(w) {
                            return json!({"status": "denied", "word": w});
                        }
                        return json!({"status": "no_answer", "word": w});
                    }
                }
                Err((_, _, data)) => return failed_call(data),
            }

            if query.existing_only {
                return json!({"status": "none"});
            }

            // Step 2: Caller-bound `setting.read("model.roles")` through the Gate.
            let roles_key_bytes = postcard::to_allocvec(&model_keys::ROLES).unwrap_or_default();
            let (at, person, vif) = match self.run_detached_call(
                &place_val,
                side,
                told.get(1),
                "setting.read",
                &roles_key_bytes,
            ) {
                Ok(CallAnswer::Done { output, receipt }) => {
                    let Some(person) = receipt.for_whom.person_id() else {
                        return json!({"status": "denied"});
                    };
                    if person != query.lead
                        || receipt.actor != Holder::person(person)
                        || self.gate.is_owner_person(person)
                    {
                        return json!({"status": "denied"});
                    }
                    let Ok((vif, [])) = postcard::take_from_bytes::<ValueInForce>(&output) else {
                        return json!({"status": "no_answer"});
                    };
                    (receipt.at, person, vif)
                }
                Ok(CallAnswer::Held { .. }) => return json!({"status": "held"}),
                Ok(CallAnswer::Refused { refusal, .. }) => {
                    let w = refusal.word.as_str();
                    if is_auth_word(w) {
                        return json!({"status": "denied", "word": w});
                    }
                    return json!({"status": "no_answer", "word": w});
                }
                Err((_, _, data)) => return failed_call(data),
            };

            // Check if this caller's `job-authorize/<ticket hex>` is currently held.
            let auth_call = format!("job-authorize/{}", query.ticket.to_hex());
            if self
                .gate
                .call_is_held_for(&auth_call, place, Holder::person(person))
            {
                return json!({"status": "held"});
            }

            if vif.key != model_keys::ROLES || vif.standing != SlotStanding::Settled {
                return json!({"status": "no_answer"});
            }
            let Source::Row(setting_place) = vif.source else {
                return json!({"status": "no_answer"});
            };
            let Some(rule_revision) = self
                .gate
                .setting_slot_revision(&model_keys::ROLES, setting_place)
            else {
                return json!({"status": "no_answer"});
            };

            // Step 3: Caller-bound `model.offers` through the Gate.
            let (Some(role), Some(diff), Some(need), Some(max_ms)) = (
                query.role.as_deref(),
                query.difficulty.as_deref(),
                query.need.as_deref(),
                query.max_ms,
            ) else {
                return json!({"status": "no_answer"});
            };
            let role_key = format!("{role}.{diff}");
            let asked = OffersAsked {
                bind: Bind::Role(role_key),
                kind: CallKind::Generate,
            };
            let asked_bytes = postcard::to_allocvec(&asked).unwrap_or_default();
            let shown_bytes = match self.run_detached_call(
                &place_val,
                side,
                told.get(2),
                model_verbs::OFFERS.as_str(),
                &asked_bytes,
            ) {
                Ok(CallAnswer::Done { output, .. }) => {
                    let Some(shown) = read_whole(&output) else {
                        return json!({"status": "no_answer"});
                    };
                    // `shown_raw` stays the offers on their routes alone: a program from before the
                    // contexts takes no byte after them.
                    postcard::to_allocvec(&shown).unwrap_or_default()
                }
                Ok(CallAnswer::Held { .. }) => return json!({"status": "held"}),
                Ok(CallAnswer::Refused { refusal, .. }) => {
                    let w = refusal.word.as_str();
                    if is_auth_word(w) {
                        return json!({"status": "denied", "word": w});
                    }
                    return json!({"status": "no_answer", "word": w});
                }
                Err((_, _, data)) => return failed_call(data),
            };

            let snapshot = self.gate.store_snapshot();
            let offers =
                crate::detached::live_offer_facts_from_view(&snapshot, place, need, max_ms);
            // Of the offers this caller was just shown, and of no other.
            let able: Vec<String> = pack_model_routing::forms::read_whole(&shown_bytes)
                .map(|shown| shown.offers.able)
                .unwrap_or_default()
                .into_iter()
                .map(|offer| offer.offer)
                .collect();
            let pins = crate::detached::live_pins_from_view(&snapshot, place, &able);
            type OfferWire = (
                String,
                String,
                Id,
                bool,
                Vec<String>,
                u64,
                u32,
                String,
                Option<String>,
                Option<(u64, u32, u32)>,
                u64,
            );
            let offers_wire: Vec<OfferWire> = offers
                .into_iter()
                .map(|(k, f)| {
                    (
                        k,
                        f.account,
                        f.revision,
                        f.gate_open,
                        f.allowed_needs,
                        f.quota_left,
                        f.model_room,
                        f.family,
                        f.reviewer,
                        f.subscription
                            .map(|s| (s.seconds_left, s.in_use, s.concurrent_cap)),
                        f.cost_micro_usd,
                    )
                })
                .collect();
            let roles_raw =
                core_base::hex::encode(&postcard::to_allocvec(&vif.value).unwrap_or_default());
            let shown_raw = core_base::hex::encode(&shown_bytes);
            let offers_raw =
                core_base::hex::encode(&postcard::to_allocvec(&offers_wire).unwrap_or_default());
            json!({
                "status": "facts",
                "at": at.0,
                "person": person.to_hex(),
                "roles_raw": roles_raw,
                "rule_revision": rule_revision.to_hex(),
                "shown_raw": shown_raw,
                "offers_raw": offers_raw,
                "pins": pins,
            })
        })();

        self.release_challenges(&told);
        Ok(result)
    }

    /// Reconciles durably completed kit openings on this home host, then runs `gpu.report.page`
    /// under the caller's signed proof and returns `(report, order, intake)` ONLY for reports
    /// currently in `ReportState::Received` on the requested page, plus the `next` cursor so
    /// callers can reconcile pending acks beyond the first 64-item page.
    fn door_report_intake_for(
        &mut self,
        params: &Params,
        side: Side,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        use pack_gpu_jobs::forms::{ReportPageAsk, ReportPageSeen, ReportState};

        let ask = match &params.args_raw {
            Some(raw) => {
                let bytes = core_base::hex::decode_vec_any_case(raw).ok_or_else(|| {
                    (
                        -32602,
                        "`args_raw` of report_intake_for is not hex".to_string(),
                        None,
                    )
                })?;
                postcard::from_bytes::<ReportPageAsk>(&bytes).map_err(|_| {
                    (
                        -32602,
                        "`args_raw` of report_intake_for is invalid".to_string(),
                        None,
                    )
                })?
            }
            None => ReportPageAsk {
                after: None,
                limit: 64,
            },
        };
        if ask.after.is_none() {
            self.reconcile_report_intake();
        }
        let place_val = params.place.clone().ok_or_else(|| {
            (
                -32602,
                "`place` of report_intake_for is required".to_string(),
                None,
            )
        })?;
        let mut told = Vec::new();
        for one in params.calls.iter().flatten() {
            let one: Told = serde_json::from_str(one.get()).map_err(|_| {
                (
                    -32602,
                    "`calls` of report_intake_for is invalid".to_string(),
                    None,
                )
            })?;
            told.push(one);
        }
        let ask_bytes = postcard::to_allocvec(&ask).unwrap_or_default();
        let result = match self.run_detached_call(
            &place_val,
            side,
            told.first(),
            pack_gpu_jobs::verbs::REPORT_PAGE.as_str(),
            &ask_bytes,
        ) {
            Ok(CallAnswer::Done { output, .. }) => {
                match postcard::from_bytes::<ReportPageSeen>(&output) {
                    Ok(page) => {
                        let snapshot = self.gate.store_snapshot();
                        let mut items = Vec::new();
                        for item in page.items {
                            if matches!(item.state, ReportState::Received(_))
                                && let Some(intake) = crate::report_intake::intake_act_for(
                                    &snapshot,
                                    item.order,
                                    item.report,
                                )
                            {
                                items.push(json!({
                                    "report": item.report.to_hex(),
                                    "order": item.order.to_hex(),
                                    "intake": intake.to_hex(),
                                }));
                            }
                        }
                        let next = page.next.map(|(at, report)| json!([at.0, report.to_hex()]));
                        json!({"status": "ok", "items": items, "next": next})
                    }
                    Err(_) => json!({"status": "denied"}),
                }
            }
            _ => json!({"status": "denied"}),
        };
        self.release_challenges(&told);
        Ok(result)
    }

    fn door_linked(&self) -> Value {
        let packs: Vec<Value> = self
            .linked
            .iter()
            .map(|d| json!({"name": d.name.as_str(), "version": d.version.to_string(), "declaration_raw": core_base::hex::encode(&d.encode())}))
            .collect();
        json!({"packs": packs})
    }

    fn door_form_schema(&self, params: &Params) -> Result<Value, (i64, String, Option<Value>)> {
        let Some(form) = params.form.as_deref() else {
            return Err((-32602, "form_schema names no form".into(), None));
        };
        let schema = crate::forms::form_name(form).and_then(|name| self.forms.schema(&name));
        Ok(json!({"form": form, "schema": schema}))
    }

    fn door_answer_pairing(
        &mut self,
        params: &Params,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let bad = |message: String| (-32602, message, None);
        let offer: core_machine::pairing::ChallengeBoundPin =
            match (&params.offer_raw, &params.offer) {
                (Some(text), _) => {
                    let bytes = core_base::hex::decode_vec_any_case(text)
                        .ok_or_else(|| bad("offer_raw is not hex".into()))?;
                    postcard::from_bytes(&bytes)
                        .map_err(|e| bad(format!("offer_raw is no offer: {e}")))?
                }
                (None, Some(offer)) => serde_json::from_value(offer.clone()).map_err(|e| {
                    bad(format!(
                        "the offer does not read: {}",
                        unquoted(&e.to_string(), offer)
                    ))
                })?,
                (None, None) => return Err(bad("answer_pairing names no offer".into())),
            };
        match self.answer_pairing(&offer) {
            Ok(answer) => Ok(json!({
                "answer": "done",
                "machine": self.gate.machine().to_hex(),
                "output": serde_json::to_value(&answer).unwrap_or(Value::Null),
                "output_raw": core_base::hex::encode(&postcard::to_allocvec(&answer).unwrap_or_default()),
            })),
            Err(refusal) => Err((
                1,
                refusal.to_string(),
                Some(json!({"word": refusal.word.as_str(), "why": refusal.why})),
            )),
        }
    }

    fn door_seal_row(&mut self, params: &Params) -> Result<Value, (i64, String, Option<Value>)> {
        let key = row_key_of(params)?;
        let text = params
            .machine
            .as_deref()
            .ok_or_else(|| (-32602, "seal_row names no machine".to_string(), None))?;
        let machine = core_base::hex::decode_vec_any_case(text)
            .and_then(|bytes| Id::from_stored(&bytes))
            .map(core_machine::MachineId)
            .ok_or_else(|| {
                (
                    -32602,
                    "the machine is no machine id in hex".to_string(),
                    None,
                )
            })?;
        let (sealed, registration) = self
            .gate
            .seal_row_for(&machine, &key, self.clock.now())
            .map_err(refused)?;
        Ok(json!({
            "row": serde_json::to_value(&key).unwrap_or(Value::Null),
            "machine": machine.0.to_hex(),
            "sealed": core_base::hex::encode(sealed.as_bytes()),
            "capsule": registration.capsule.to_hex(),
            "epoch": registration.epoch,
        }))
    }

    fn door_open_sealed_row(
        &mut self,
        params: &Params,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let key = row_key_of(params)?;
        let text = params.sealed.as_deref().ok_or_else(|| {
            (
                -32602,
                "open_sealed_row names no sealed capsule".to_string(),
                None,
            )
        })?;
        let sealed = core_base::hex::decode_vec_any_case(text)
            .and_then(core_secret::Envelope::from_bytes)
            .ok_or_else(|| (-32602, "sealed is no capsule in hex".to_string(), None))?;
        let row = self
            .gate
            .open_sealed_row(&key, &sealed, self.clock.now())
            .map_err(refused)?;
        let mut opened = serde_json::to_value(&row).unwrap_or(Value::Null);
        match self.forms.open_body(&row.kind, &row.body) {
            Some(open) => opened["body"] = open,
            // A kind with no open form here: its bytes as text too, so that the words a body holds read.
            None => {
                opened["body_text"] = Value::String(String::from_utf8_lossy(&row.body).into_owned())
            }
        }
        Ok(
            json!({"row": serde_json::to_value(&key).unwrap_or(Value::Null), "machine": self.gate.machine().to_hex(), "opened": opened}),
        )
    }

    fn door_challenge(&mut self, params: &Params) -> Result<Value, (i64, String, Option<Value>)> {
        let reply = challenge_reply(params, |call| self.challenge(call))?;
        Ok(self.with_host_moments(reply))
    }

    /// A line of `calls` ([`Host::calls_of_line`]), whose acts reach the disk together (row
    /// the-calls-of-one-line-reach-the-disk-together): none is answered before the line's end wrote them, and when
    /// that write fails its refusal answers the whole line.
    fn door_calls(
        &mut self,
        params: &Params,
        side: Side,
        verbs: &mut Vec<String>,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        self.gate.begin_line();
        let answers = self.calls_of_line(params, side, verbs);
        self.gate.end_line().map_err(refused)?;
        answers
    }

    /// Each item of `calls` told as one `call`, in their order: what each was answered.
    fn calls_of_line(
        &mut self,
        params: &Params,
        side: Side,
        verbs: &mut Vec<String>,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let mut answers = Vec::new();
        let omit_raw = params.omits_raw();
        let trace = tracing();
        let wrap = |answer: Result<Value, (i64, String, Option<Value>)>| match answer {
            Ok(value) => object([("result", value)]),
            Err((code, message, data)) => {
                let mut error = json!({"code": code, "message": message});
                if let Some(data) = data {
                    error["data"] = data;
                }
                object([("error", error)])
            }
        };
        let trace_call = |began: Instant, before, verb: &str| {
            if trace {
                let ms = began.elapsed().as_millis();
                let rows = core_store::rows_read().saturating_sub(before);
                eprintln!("host.call: {} {ms} {rows} {verb}", unix_ms());
            }
        };
        // Global row counts on overlapping calls cover the shared interval. The
        // extra body spans distinguish worker time from the serial part of that run.
        let span = |_, verb: &Name| {
            let start = trace.then(|| (Instant::now(), verb.clone()));
            move || {
                if let Some((at, verb)) = start {
                    let us = at.elapsed().as_micros();
                    eprintln!("host.read: {} {verb} body={us}us", unix_ms());
                }
            }
        };
        // Only a consecutive run of named calls with their own proofs. A write,
        // malformed item or machine signature is a barrier, not a hole to skip.
        // So is a read the step profile records: it goes alone, under a handle of
        // its own (`door_item`), and its record is of that one call.
        let profile = self.steps_at(side).filter(|steps| steps.is_on());
        let mut rest = params.calls.as_deref().unwrap_or_default();
        while let Some((one, tail)) = rest.split_first() {
            let began = Instant::now();
            let before = core_store::rows_read();
            let (reads, views): (Vec<_>, Vec<_>) = rest
                .iter()
                .take(core_gate::Gate::MAX_RECALL_READS)
                .take_while(|_| !tail.is_empty())
                .map_while(|raw| {
                    let p = serde_json::from_str::<Params>(raw.get()).ok()?;
                    p.call.as_ref()?;
                    let named = p.verb.as_deref()?;
                    if profile.as_ref().is_some_and(|steps| steps.records(named)) {
                        return None;
                    }
                    let view = (p.model_view(), omit_raw || p.omits_raw());
                    let (call, verb, input, place, presented) = self.call_parts(p, side).ok()?;
                    self.gate.recall_read(&verb).then_some((
                        CallReq {
                            call,
                            verb,
                            input,
                            place,
                            presented: presented?,
                            for_whom: None,
                        },
                        view,
                    ))
                })
                .unzip();
            if reads.len() > 1 {
                if reads.iter().any(|r| needs_report_reconcile(&r.verb)) {
                    self.reconcile_report_intake();
                }
                if let Some(done) = self.recall_reads(&reads, &span) {
                    rest = &rest[done.len()..];
                    for ((req, (model, omit_raw)), answer) in reads.into_iter().zip(views).zip(done)
                    {
                        verbs.push(log_name(Some(req.verb.as_str())));
                        trace_call(began, before, req.verb.as_str());
                        answers.push(wrap(self.answer_in_view(req.verb, answer, model, omit_raw)));
                    }
                    continue;
                }
            }
            rest = tail;
            let answered = match serde_json::from_str::<Params>(one.get()) {
                Ok(one) => {
                    verbs.push(log_name(one.verb.as_deref()));
                    let verb = trace.then(|| one.verb.clone().unwrap_or_else(|| "-".into()));
                    let answered = self.door_item(one, side, omit_raw);
                    if let Some(verb) = verb {
                        trace_call(began, before, &verb);
                    }
                    answered
                }
                Err(e) => {
                    let raw = serde_json::from_str(one.get()).unwrap_or(Value::Null);
                    verbs.push(AnswerMeta::item_verb(&raw));
                    let why = unquoted(&e.to_string(), &raw);
                    Err((-32602, format!("the params do not read: {why}"), None))
                }
            };
            answers.push(wrap(answered));
        }
        // THE ARRIVED IN THE SAME LINE (row hole-hook-start-time-red-on-head): a hook's start asks what came into its
        // room after its calls, in their line, so the start is three lines at the door.
        let answers = Value::Array(answers);
        let Some(arrived) = &params.arrived else {
            return Ok(self.with_host_moments(object([("answers", answers)])));
        };
        let arrived = match serde_json::from_str::<Params>(arrived.get()) {
            Ok(one) => self.door_arrived(&one, side),
            Err(e) => Err((
                -32602,
                format!(
                    "the params of arrived do not read: {}",
                    unquoted_text(&e, arrived.get())
                ),
                None,
            )),
        };
        let arrived = match arrived {
            Ok(value) => object([("result", value)]),
            Err((code, message, data)) => {
                json!({"error": {"code": code, "message": message, "data": data}})
            }
        };
        Ok(self.with_host_moments(object([("answers", answers), ("arrived", arrived)])))
    }

    /// The frames of a call, for the key that proves it is theirs: `as` is read as `call` reads it. With no key
    /// presented (none, or this machine's), nothing is read: the frames are never this machine's key's to sign.
    fn door_acts_to_sign(
        &mut self,
        params: &Params,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let acts = match presented_of(params)? {
            Some(presented) => self.acts_to_sign(call_id(params), &presented),
            None => Vec::new(),
        };
        let raw: Vec<String> = acts
            .iter()
            .map(|act| {
                core_base::hex::encode(&postcard::to_allocvec(act).expect("an act body encodes"))
            })
            .collect();
        Ok(json!({"acts": serde_json::to_value(&acts).unwrap_or(Value::Null), "acts_raw": raw}))
    }

    fn door_hand_signed_acts(
        &mut self,
        params: Params,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let call = call_id(&params);
        let acts = signed_acts(params.acts_raw.unwrap_or_default())?;
        let handed = acts.len();
        self.gate.hand_signed_acts(call, acts);
        Ok(json!({"handed": handed}))
    }

    /// The step profile's observer at the door's side `side`: the profile reads the Owner's side alone.
    fn steps_at(&self, side: Side) -> Option<Arc<StepObserver>> {
        self.steps.clone().filter(|_| side == Side::Owners)
    }

    /// [`Host::door_call`], under the step profile when the line has a handle ([`STEP_PROFILE_VAR`]): the handle armed
    /// for the one call the line makes (the Gate takes it as the call enters), and the call's record kept under its verb
    /// when the profile records that verb and the answer is done. Whether its body ran for the proved Owner is the
    /// Gate's marks' to say.
    fn door_call_stepped(
        &mut self,
        params: Params,
        side: Side,
        steps: Option<&StepHandle>,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let (Some(steps), Some(observer)) = (steps, self.steps.clone()) else {
            return self.door_call(params, side);
        };
        let verb = params.verb.clone();
        let verb = verb.filter(|verb| observer.records(verb));
        observer.arm(steps.clone());
        let answered = self.door_call(params, side);
        // A call refused at the door never entered the Gate: its handle is taken back here.
        let _ = observer.take_armed();
        if let (Some(verb), Ok(value)) = (verb, &answered)
            && value.get("answer").and_then(Value::as_str) == Some("done")
        {
            steps.keep(&verb);
        }
        answered
    }

    /// One call of a `calls` line, under a handle of its own while the profile is on: it begins as the door takes the
    /// item up and ends with its answer; its record is said with the line's, after the reply.
    fn door_item(
        &mut self,
        mut params: Params,
        side: Side,
        omit_raw: bool,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        params.omit_raw |= omit_raw;
        let handle = self.steps_at(side).and_then(|observer| observer.line_read_when_on());
        Step::Parse.begins(handle.as_ref());
        let answered = self.door_call_stepped(params, side, handle.as_ref());
        if let Some(handle) = handle {
            handle.end();
            if handle.kept().is_some() {
                self.items.push(handle);
            }
        }
        answered
    }

    fn call_parts(
        &self,
        params: Params,
        side: Side,
    ) -> Result<(CallId, Name, Vec<u8>, Place, Option<Presented>), (i64, String, Option<Value>)>
    {
        call_parts_with(&self.forms, &self.place_from_input, params, side)
    }

    /// The arguments in the frame the Gate reads, with the call's place in it for a verb that takes it from there.
    fn framed(&self, verb: &Name, args: Vec<u8>, place: Place) -> Vec<u8> {
        frame_input(&self.place_from_input, verb, args, place)
    }

    /// One call of `verb`, with what reports handed in taken up around it: before a verb that reads or changes what they
    /// tell, and after a turn is posted.
    fn with_report_intake<E>(
        &mut self,
        verb: &Name,
        call: impl FnOnce(&mut Self) -> Result<CallAnswer, E>,
    ) -> Result<CallAnswer, E> {
        if needs_report_reconcile(verb) {
            self.reconcile_report_intake();
        }
        let answer = call(self)?;
        if verb.as_str() == "talk.turn.post" && matches!(answer, CallAnswer::Done { .. }) {
            self.reconcile_report_intake();
        }
        Ok(answer)
    }

    /// Fires a host lifecycle moment directly through this host's Gate at the current clock time.
    pub fn fire_host_moment(
        &mut self,
        req: core_gate::HostMomentReq,
    ) -> Result<core_gate::HostMomentOutcome, core_base::register::Refusal> {
        let times = self.clock.now();
        self.gate.fire_host_moment(req, times)
    }

    fn door_host_moment(
        &mut self,
        params: Params,
        side: Side,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        use core_pack_api::decls::grant::Holder;

        let (call, presented) = params.call_parts(side)?;
        let times = self.clock.now();
        let moment = match params.moment.as_deref() {
            Some("turn_generate") => core_pack_api::HostMoment::TurnGenerate,
            Some("session_open") => core_pack_api::HostMoment::SessionOpen,
            Some("session_close") => core_pack_api::HostMoment::SessionClose,
            Some("compact") => core_pack_api::HostMoment::Compact,
            Some("wake") => core_pack_api::HostMoment::Wake,
            Some("budget_hit") => core_pack_api::HostMoment::BudgetHit,
            Some(other) => {
                return Err((-32602, format!("unknown host moment {other}"), None));
            }
            None => {
                return Err((-32602, "host_moment names no moment".into(), None));
            }
        };
        let phase = match params.phase.as_deref() {
            None | Some("after") => core_pack_api::Phase::After,
            Some("before") => core_pack_api::Phase::Before,
            Some(other) => {
                return Err((-32602, format!("unknown host moment phase {other}"), None));
            }
        };
        let place = place_of(&self.forms, params.place)?;
        let verb_name = core_gate::host_moment_verb(moment);
        let actor = match presented {
            Some(presented) => {
                let asked = self.asked.remove(&call).unwrap_or(times);
                self.gate
                    .prove_host_moment_actor(call, verb_name, place, presented, asked, times)
                    .map_err(refused)?
            }
            None => {
                debug_assert_eq!(side, Side::Owners);
                if let Some(presented) = self.gate.present_signing_key(call, times) {
                    self.gate
                        .prove_host_moment_actor(call, verb_name, place, presented, times, times)
                        .unwrap_or_else(|_| {
                            self.gate
                                .first_person()
                                .map(Holder::person)
                                .unwrap_or_else(|| Holder::machine(self.gate.machine()))
                        })
                } else {
                    self.gate
                        .first_person()
                        .map(Holder::person)
                        .unwrap_or_else(|| Holder::machine(self.gate.machine()))
                }
            }
        };
        // NEVER let a caller spoof another actor's Holder.
        if let Some(claimed) = params.actor.as_deref()
            && claimed != actor.id.to_hex()
        {
            return Err((
                -32001,
                "a caller may not spoof another actor on host_moment".into(),
                Some(json!({"word": NOT_THE_OWNERS_SIDE})),
            ));
        }
        let args = match params.args {
            Some(raw) if raw.get() != "null" => raw.get().as_bytes().to_vec(),
            _ => b"{}".to_vec(),
        };
        let result = match params.result {
            Some(raw) if raw.get() != "null" => Some(raw.get().as_bytes().to_vec()),
            _ => None,
        };
        let req = core_gate::HostMomentReq {
            moment,
            phase,
            place,
            actor,
            for_whom: actor,
            call_tag: call.0.to_stored().to_vec(),
            args,
            result,
        };
        let outcome = self.gate.fire_host_moment(req, times).map_err(refused)?;
        let rewritten_args = outcome.rewritten_args.as_deref().map(|bytes| {
            serde_json::from_slice::<Value>(bytes)
                .unwrap_or_else(|_| Value::String(core_base::hex::encode(bytes)))
        });
        Ok(json!({
            "receipt": outcome.receipt.map(|r| serde_json::to_value(r).unwrap_or(Value::Null)),
            "skipped": outcome.skipped,
            "notes": serde_json::to_value(&outcome.notes).unwrap_or(Value::Array(Vec::new())),
            "enqueued": outcome.enqueued,
            "rewritten_args": rewritten_args,
        }))
    }

    fn door_call(
        &mut self,
        params: Params,
        side: Side,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let model = params.model_view();
        let omit_raw = params.omits_raw();
        let taken = params.taken == Some(true);
        let (call, verb, mut input, place, presented) = self.call_parts(params, side)?;
        let consent = consent::Consent::prepare(&verb, &mut input);
        let called = verb.clone();
        let answer = self.with_report_intake(&called, |host| match presented {
            // No challenge is a pre-proof refusal, not a call proved at the current clock.
            Some(_) if !host.asked.reserve(call) => Ok(CallAnswer::Refused {
                refusal: core_base::register::Refusal::new(
                    core_people::words::BAD_PROOF,
                    "the signature over the challenge does not verify",
                ),
                receipt: None,
            }),
            Some(presented) => Ok(host.call(CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            })),
            None => host
                .call_with_this_machines_key(call, verb, input, place)
                .ok_or_else(|| {
                    (
                        -32001,
                        "this machine keeps no key it signs with".into(),
                        None,
                    )
                }),
        })?;
        let answer = match consent {
            Some(code) => code.deliver(answer),
            None => answer,
        };
        // What this host knows of a native builder's model ask beside the Gate's own answer to it: the Gate answered
        // this caller for this very act, so it is told to nobody else, and nobody else's word lets it go.
        let told = match &answer {
            CallAnswer::Done { output, receipt } if output.is_empty() => Some((receipt.call, true)),
            CallAnswer::Held { receipt, .. } => Some((receipt.call, false)),
            _ => None,
        };
        let told = told.filter(|_| called == pack_model_routing::verbs::ATTEMPT_FREE_UNKEPT);
        let mut answered = self.answer_in_view(called, answer, model, omit_raw);
        if let (Ok(value), Some((call, ended)), Some(native)) = (&mut answered, told, &self.native)
        {
            if taken {
                native.let_go(call);
            }
            value["native"] = native.told(call, ended);
        }
        answered
    }

    #[cfg(test)]
    fn call_answer(
        &self,
        called: Name,
        answer: CallAnswer,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        self.call_answer_with(called, answer, Forms::output)
    }

    /// Lists live pairing answers waiting on this machine for one press of the Owner.
    fn door_waiting_pairings(&self) -> Value {
        let snap = self.gate.store_snapshot();
        let waiting = ws_machine::list_live_waiting(&self.keys_dir, &snap);
        json!({ "waiting": waiting })
    }

    /// WebSocket calls include the original bytes beside the JSON output.
    fn call_answer_with(
        &self,
        called: Name,
        answer: CallAnswer,
        output_of: impl FnOnce(&Forms, &Name, &[u8]) -> Option<Value>,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        self.call_answer_with_raw(called, answer, output_of, false)
    }

    /// The one construction of a call's answer, on a line and on a WebSocket. `output_of` reads a done call's bytes as
    /// the JSON of the verb's output form. Compact replies need only that form, never a hex copy of the bytes.
    fn call_answer_with_raw(
        &self,
        called: Name,
        answer: CallAnswer,
        output_of: impl FnOnce(&Forms, &Name, &[u8]) -> Option<Value>,
        omit_raw: bool,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        match answer {
            CallAnswer::Done { output, receipt } => {
                let partial = receipt.partial;
                let mut map = serde_json::Map::new();
                map.insert("answer".into(), "done".into());
                if called == core_gate::core_body::part_b::people::INVITE
                    && let Some((invited_bytes, invited, secret)) =
                        decode_invite_link_output(&output)
                {
                    map.insert(
                        "output".into(),
                        output_of(&self.forms, &called, &invited_bytes).unwrap_or(Value::Null),
                    );
                    let address = self.ws_address_setting();
                    let line = InviteLine::new(
                        address.clone(),
                        self.gate.standing().vault,
                        self.gate.machine(),
                        invited.invitation,
                        *secret,
                    )
                    .encode();
                    map.insert("invite_line".into(), Value::String(line));
                    if address.is_none() {
                        map.insert(
                            "invite_address_missing".into(),
                            Value::String(INVITE_ADDRESS_MISSING.into()),
                        );
                    }
                } else if called == core_gate::core_body::part_b::machine::SHOW_LINK
                    && let Ok(offer) =
                        postcard::from_bytes::<core_machine::pairing::ChallengeBoundPin>(&output)
                {
                    map.insert(
                        "output".into(),
                        output_of(&self.forms, &called, &output).unwrap_or(Value::Null),
                    );
                    let address = self.ws_address_setting();
                    // This field has no WS target, even when a WS address is also configured.
                    #[cfg(feature = "iroh")]
                    if let Some(ticket) = self
                        .iroh_join
                        .as_ref()
                        .and_then(|desk| desk.ticket(offer.shown_on))
                    {
                        let direct = MachineLine::new(Some(ticket), offer.clone()).encode();
                        map.insert("iroh_machine_line".into(), Value::String(direct));
                    }
                    let line = MachineLine::new(address.clone(), offer).encode();
                    map.insert("machine_line".into(), Value::String(line));
                    if address.is_none() {
                        map.insert(
                            "machine_address_missing".into(),
                            Value::String(MACHINE_ADDRESS_MISSING.into()),
                        );
                    }
                } else {
                    map.insert(
                        "output".into(),
                        output_of(&self.forms, &called, &output).unwrap_or(Value::Null),
                    );
                }
                if !omit_raw {
                    map.insert("output_raw".into(), core_base::hex::encode(&output).into());
                }
                if partial {
                    map.insert("partial".into(), Value::Bool(true));
                }
                map.insert(
                    "receipt".into(),
                    serde_json::to_value(receipt).unwrap_or(Value::Null),
                );
                Ok(Value::Object(map))
            }
            CallAnswer::Held { held, receipt } => Ok(json!({
                "answer": "held",
                "held": serde_json::to_value(held).unwrap_or(Value::Null),
                "receipt": serde_json::to_value(receipt).unwrap_or(Value::Null),
            })),
            CallAnswer::Refused { refusal, receipt } => Err(refused_call_for_declared(
                &called,
                refusal,
                receipt,
                |key| self.key_admitted_by_known_decl(&called, key),
            )),
        }
    }

    fn key_admitted_by_known_decl(&self, called: &Name, key: &Name) -> bool {
        if let Some(decl) = self
            .linked
            .iter()
            .find(|d| d.verbs.iter().any(|v| v.name == *called))
        {
            return decl.keys.iter().any(|k| k.name == *key);
        }
        if let Ok(core) = core_gate::tables::core_decl()
            && core.verbs.iter().any(|v| v.name == *called)
        {
            return core.keys.iter().any(|k| k.name == *key);
        }
        true
    }
}

fn with_host_moments(
    mut reply: Value,
    active: Vec<(core_pack_api::HostMoment, core_pack_api::Phase)>,
) -> Value {
    use core_pack_api::{HostMoment, Phase};

    if !active.is_empty() {
        let keys = active.into_iter().map(|(moment, phase)| {
            let moment = match moment {
                HostMoment::TurnGenerate => "turn_generate",
                HostMoment::SessionOpen => "session_open",
                HostMoment::SessionClose => "session_close",
                HostMoment::Compact => "compact",
                HostMoment::Wake => "wake",
                HostMoment::BudgetHit => "budget_hit",
            };
            let phase = match phase {
                Phase::Before => "before",
                Phase::After => "after",
            };
            Value::String(format!("{moment}:{phase}"))
        });
        reply["host_moments"] = Value::Array(keys.collect());
    }
    reply
}

/// The writer and connection thread use the same call ids and wire format.
fn challenge_reply(
    params: &Params,
    mut issue: impl FnMut(CallId) -> core_people::Challenge,
) -> Result<Value, (i64, String, Option<Value>)> {
    let mut challenge_of = |call| {
        let challenge = issue(call);
        json!({
            "call": serde_json::to_value(call).unwrap_or(Value::Null),
            "message": core_base::hex::encode(&challenge.message()),
            "challenge": serde_json::to_value(challenge).unwrap_or(Value::Null),
        })
    };
    let Some(names) = &params.calls else {
        return Ok(challenge_of(call_id(params)));
    };
    let mut challenges = Vec::with_capacity(names.len());
    for name in names {
        let name: String = serde_json::from_str(name.get()).map_err(|_| {
            (
                -32602,
                "`calls` of a challenge is a list of the calls' names".to_string(),
                None,
            )
        })?;
        challenges.push(challenge_of(CallId::of(&[name.as_bytes()])));
    }
    Ok(json!({"challenges": challenges}))
}

/// Frame a Unix call identically on a connection thread and on the writer.
pub(super) fn call_parts_with(
    forms: &Forms,
    place_from_input: &BTreeSet<Name>,
    params: Params,
    side: Side,
) -> Result<(CallId, Name, Vec<u8>, Place, Option<Presented>), (i64, String, Option<Value>)> {
    let bad = |message: String| (-32602, message, None);
    let (call, presented) = params.call_parts(side)?;
    let model = params.model_view();
    let verb = params
        .verb
        .ok_or_else(|| bad("the call names no verb".into()))?;
    let verb = Name::parse(&verb).map_err(|e| bad(format!("the verb {verb} is no name: {e:?}")))?;
    let args = match (params.args_raw, params.args) {
        (Some(text), _) => core_base::hex::decode_vec_any_case(&text)
            .ok_or_else(|| bad("args_raw is not hex".into()))?,
        (None, Some(args)) => {
            match forms.args_in_view(&verb, args.get(), params.stdin.as_deref(), model) {
                Some(Ok(bytes)) => bytes,
                Some(Err(not)) => return Err(not_the_form(&not)),
                None => plain_bytes(args.get()).map_err(bad)?,
            }
        }
        (None, None) => Vec::new(),
    };
    let place = place_of(forms, params.place)?;
    let input = frame_input(place_from_input, &verb, args, place);
    Ok((call, verb, input, place, presented))
}

fn frame_input(
    place_from_input: &BTreeSet<Name>,
    verb: &Name,
    args: Vec<u8>,
    place: Place,
) -> Vec<u8> {
    core_pack_api::ActInput {
        place: place_from_input.contains(verb).then_some(place),
        args,
        ..core_pack_api::ActInput::default()
    }
    .encode()
}

/// Unwraps the Gate's one-time [`core_gate::call::HandedValue`] returned beside `people.invite`
/// by a link (`by_link: true`). Returns `None` for plain invites and for repeated kept answers
/// (which carry only `Invited`, never the secret).
pub(super) fn decode_invite_link_output(
    bytes: &[u8],
) -> Option<(
    Vec<u8>,
    core_gate::core_body::part_b::people::Invited,
    zeroize::Zeroizing<[u8; 32]>,
)> {
    let (mut handed, rest) =
        postcard::take_from_bytes::<core_gate::call::HandedValue>(bytes).ok()?;
    if !rest.is_empty() || handed.value.len() != 32 {
        zeroize::Zeroize::zeroize(&mut handed.value);
        return None;
    }
    let (invited, inv_rest) = postcard::take_from_bytes::<
        core_gate::core_body::part_b::people::Invited,
    >(&handed.answer)
    .ok()?;
    if !inv_rest.is_empty() {
        zeroize::Zeroize::zeroize(&mut handed.value);
        return None;
    }
    let mut secret = zeroize::Zeroizing::new([0u8; 32]);
    secret.copy_from_slice(&handed.value);
    zeroize::Zeroize::zeroize(&mut handed.value);
    Some((handed.answer, invited, secret))
}

/// One request at the door.
#[derive(serde::Deserialize)]
struct Request<'a> {
    id: Option<Value>,
    method: Option<String>,
    #[serde(borrow)]
    params: Option<&'a RawValue>,
}

/// The params of every method; each reads the ones it needs.
#[derive(serde::Deserialize, Default)]
pub(super) struct Params {
    verb: Option<String>,
    #[serde(default)]
    omit_raw: bool,
    #[serde(default)]
    wire: Option<String>,
    id_view: Option<Value>,
    args: Option<Box<RawValue>>,
    args_raw: Option<String>,
    place: Option<Value>,
    call: Option<String>,
    /// `call`, a native builder's ask of its model told again: its taker holds the answer that it was handed.
    taken: Option<bool>,
    /// `challenge`: the names of several calls; `calls`: the params of several calls.
    calls: Option<Vec<Box<RawValue>>>,
    #[serde(rename = "as")]
    as_: Option<Value>,
    acts_raw: Option<Vec<String>>,
    offer: Option<Value>,
    offer_raw: Option<String>,
    /// The field of `args` the caller filled from its standard input, as a text.
    stdin: Option<String>,
    /// The form's name (`form_schema`).
    form: Option<String>,
    /// A row's key as JSON (`seal_row`, `open_sealed_row`).
    row: Option<Value>,
    /// A machine of the vault, in hex (`seal_row`).
    machine: Option<String>,
    /// A sealed capsule, in hex (`open_sealed_row`).
    sealed: Option<String>,
    /// A room's id in hex (`arrived`).
    room: Option<String>,
    /// A commit number of this host's store (`arrived`: the turns that came in after it).
    after: Option<u64>,
    /// `calls`: the params of an `arrived` answered in the same line, after the calls (row
    /// hole-hook-start-time-red-on-head).
    arrived: Option<Box<RawValue>>,
    /// The process a `stop` is for, when it is not for whichever host hears it.
    pid: Option<u32>,
    /// Ephemeral presence/cursor lane fields (`presence`).
    action: Option<String>,
    actor: Option<String>,
    cursor: Option<String>,
    state: Option<String>,
    /// Optional CL-4=A publish/push/release archival barrier flag (`group_commit_flush`).
    barrier: Option<bool>,
    /// Host lifecycle moment fields (`host_moment`).
    moment: Option<String>,
    phase: Option<String>,
    result: Option<Box<RawValue>>,
}

impl Params {
    /// Read the caller and call identity before unpacking any arguments. A Seats
    /// request must bring its own proof, even if the verb or arguments are bad.
    fn call_parts(
        &self,
        side: Side,
    ) -> Result<(CallId, Option<Presented>), (i64, String, Option<Value>)> {
        let presented = presented_of(self)?;
        if presented.is_none() && side == Side::Seats {
            return Err(not_the_owners_side(
                "the seats' side of the door never lends this machine's key: a call here is proved by the caller's own key (`as`)",
            ));
        }
        Ok((call_id(self), presented))
    }

    fn omits_raw(&self) -> bool {
        self.omit_raw || self.wire.as_deref() == Some("compact")
    }
}

/// One proof `arrived` reads a turn with: a call's name and the caller's proof over its challenge.
#[derive(serde::Deserialize)]
struct Told {
    call: Option<String>,
    #[serde(rename = "as")]
    as_: Option<Value>,
}

/// The caller a line presents in `as`: `None` for none or `"this_machine"`, else a key and its signature.
fn presented_of(params: &Params) -> Result<Option<Presented>, (i64, String, Option<Value>)> {
    match params.as_.as_ref() {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(this)) if this == "this_machine" => Ok(None),
        Some(caller) => {
            let caller: Caller = serde_json::from_value(caller.clone()).map_err(|e| {
                (
                    -32602,
                    format!(
                        "`as` is neither \"this_machine\" nor a key and its signature: {}",
                        unquoted(&e.to_string(), caller)
                    ),
                    None,
                )
            })?;
            Ok(Some(match caller.second {
                // The recovery kit: its authority key and its second key both signed the challenge (People's proof).
                Some(second) => Presented::Kit {
                    key: caller.key,
                    signature: caller.signature,
                    second,
                },
                None => Presented::Key {
                    key: caller.key,
                    signature: caller.signature,
                },
            }))
        }
    }
}

/// The row's key a line names.
fn row_key_of(params: &Params) -> Result<core_rows::store::RowKey, (i64, String, Option<Value>)> {
    let row = params
        .row
        .clone()
        .ok_or_else(|| (-32602, "the line names no row".to_string(), None))?;
    serde_json::from_value(row.clone()).map_err(|e| {
        (
            -32602,
            format!(
                "the row is no row's key: {}",
                unquoted(&e.to_string(), &row)
            ),
            None,
        )
    })
}

/// Serde's sentence for a `text` that does not read, without a word of what the text's fields hold.
fn unquoted_text(e: &serde_json::Error, text: &str) -> String {
    unquoted(
        &e.to_string(),
        &serde_json::from_str(text).unwrap_or(Value::Null),
    )
}

/// The Gate's refusal, as the door gives every refusal: the word and the why in `data`.
fn refused(refusal: core_base::register::Refusal) -> (i64, String, Option<Value>) {
    (
        1,
        refusal.to_string(),
        Some(json!({"word": refusal.word.as_str(), "why": refusal.why})),
    )
}

fn opening_key_for_refusal(
    called: &Name,
    refusal: &core_base::register::Refusal,
    receipt: Option<&core_gate::types::Receipt>,
) -> Option<Name> {
    let key = core_gate::call::opening_key(refusal, called)?;
    let receipt_matches = receipt.is_none_or(|r| {
        r.verb == *called && r.word.as_ref() == Some(&core_gate::words::OPENING_REQUIRED)
    });
    receipt_matches.then_some(key)
}

/// A refused call, as the door gives it: the word, the why and the receipt in `data`; and for
/// `gate.opening_required`, `opening_key`: the Setting key that opens the branch, made from the
/// word and the verb called alone (`core_gate::call::opening_key`), as a request takes it.
#[cfg(test)]
fn refused_call(
    called: &Name,
    refusal: core_base::register::Refusal,
    receipt: Option<core_gate::types::Receipt>,
) -> (i64, String, Option<Value>) {
    refused_call_for_declared(called, refusal, receipt, |_| true)
}

fn refused_call_for_declared(
    called: &Name,
    refusal: core_base::register::Refusal,
    receipt: Option<core_gate::types::Receipt>,
    is_declared: impl FnOnce(&Name) -> bool,
) -> (i64, String, Option<Value>) {
    let key = opening_key_for_refusal(called, &refusal, receipt.as_ref()).filter(is_declared);
    let message = refusal.to_string();
    let receipt = receipt.map(|r| serde_json::to_value(r).unwrap_or(Value::Null));
    let mut data = json!({"word": refusal.word.as_str(), "why": refusal.why, "receipt": receipt});
    if let Some(key) = key {
        data["opening_key"] = key.as_str().into();
    }
    (1, message, Some(data))
}

/// The carriage's refusal of a call the seats' side does not take: nothing reaches the Gate.
fn not_the_owners_side(why: &str) -> (i64, String, Option<Value>) {
    (
        1,
        format!("{NOT_THE_OWNERS_SIDE}: {why}"),
        Some(json!({"word": NOT_THE_OWNERS_SIDE, "why": why})),
    )
}

/// The carriage's refusal of arguments that are not the verb's form: nothing reaches the Gate.
fn not_the_form(not: &crate::forms::NotTheForm) -> (i64, String, Option<Value>) {
    let mut data = json!({"word": crate::forms::DOOR_FRAME, "verb": not.verb.as_str(), "form": not.form.as_str(), "why": not.why});
    if let Some((at, wants)) = &not.wants {
        data["at"] = json!(at);
        data["wants"] = wants.clone();
    }
    (-32602, not.to_string(), Some(data))
}

/// Binds a Unix door socket at `at` (mode 0600, clearing any stale socket of a dead host).
pub fn bind_door(at: &Path) -> io::Result<UnixListener> {
    bind(at)
}

/// Binds the socket at `at`. Only a socket that no host answers is a stale door, and it is taken over; a socket a
/// living host answers is refused. Anything else at the path (a file, a folder, a link) stays as it is, and the
/// error says what is in the way.
fn bind(at: &Path) -> io::Result<UnixListener> {
    if let Ok(found) = std::fs::symlink_metadata(at) {
        let kind = found.file_type();
        if !kind.is_socket() {
            let what = if kind.is_file() {
                "an ordinary file"
            } else if kind.is_dir() {
                "a folder"
            } else if kind.is_symlink() {
                "a link"
            } else {
                "something that is no socket"
            };
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!(
                    "{what} is in the way of the door at {}: it is no door of a host, so it stays as it is; move it away and start again",
                    at.display()
                ),
            ));
        }
        if UnixStream::connect(at).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                format!("a host already serves the door {}", at.display()),
            ));
        }
        std::fs::remove_file(at)?;
    }
    UnixListener::bind(at)
}

/// The listeners the trusted host supplied ([`Host::serve_listeners`]), each on the side of the
/// configured path its own address names, byte for byte: never by its place in the list, its last
/// name, its number or where its descriptor came from. The set is checked whole before anything
/// serves, and nothing at a path is bound, connected to, changed or removed. `InvalidInput`: a
/// configured path that is not absolute or is the other side's; a listener with no path, at no
/// configured path, or at one another listener is at; a configured path no listener is at; an
/// entry there that is a link, no socket or not of mode 0600. What the system refuses to show is
/// its own error. Each is then looked at without blocking ([`accept`]).
fn supplied(
    owner: &Path,
    seats: Option<&Path>,
    listeners: Vec<UnixListener>,
) -> io::Result<Vec<Listening>> {
    let sides = door_sides(owner, seats);
    if let Some((at, _)) = sides.iter().find(|(at, _)| !at.is_absolute()) {
        return Err(not_supplied(at.display(), "is no absolute path"));
    }
    if seats.is_some_and(|seats| seats.as_os_str() == owner.as_os_str()) {
        return Err(not_supplied(owner.display(), "is the path of both sides"));
    }
    let mut taken: Vec<Option<UnixListener>> = sides.iter().map(|_| None).collect();
    for listener in listeners {
        let address = listener.local_addr()?;
        let Some(name) = address.as_pathname() else {
            return Err(not_supplied("a listener", "has no path"));
        };
        let named = |(at, _): &(&Path, Side)| at.as_os_str() == name.as_os_str();
        let Some(n) = sides.iter().position(named) else {
            return Err(not_supplied(name.display(), "is no path of this door"));
        };
        if taken[n].replace(listener).is_some() {
            return Err(not_supplied(name.display(), "has two listeners"));
        }
    }
    let mut found = Vec::new();
    for ((at, side), listener) in sides.into_iter().zip(taken) {
        let Some(listener) = listener else {
            return Err(not_supplied(at.display(), "has no listener"));
        };
        let entry = socket_entry(at)?;
        let same = (entry.dev(), entry.ino());
        if found.iter().any(|(was, _, _)| *was == same) {
            return Err(not_supplied(at.display(), "is the other side's socket too"));
        }
        found.push((same, listener, side));
    }
    let looked_at = |(_, listener, side): (_, UnixListener, Side)| {
        listener.set_nonblocking(true)?;
        Ok((None, listener, side))
    };
    found.into_iter().map(looked_at).collect()
}

/// The door's configured paths with their sides: the Owner's, then the seats' when it is named.
fn door_sides<'a>(owner: &'a Path, seats: Option<&'a Path>) -> Vec<(&'a Path, Side)> {
    let mut sides = vec![(owner, Side::Owners)];
    sides.extend(seats.map(|at| (at, Side::Seats)));
    sides
}

/// The entry at a supplied path, when it is a socket of mode 0600 itself (not a link to one).
fn socket_entry(at: &Path) -> io::Result<std::fs::Metadata> {
    // The entry itself: a link stands there as a link, which is no socket.
    let entry = std::fs::symlink_metadata(at)?;
    if !entry.file_type().is_socket() {
        return Err(not_supplied(at.display(), "is a link or no socket"));
    }
    let mode = entry.mode() & 0o7777;
    if mode != 0o600 {
        let why = format!("is of mode {mode:o}, not 600");
        return Err(not_supplied(at.display(), &why));
    }
    Ok(entry)
}

/// The refusal of a supplied set: nothing was served, and the host is as it was.
fn not_supplied(what: impl std::fmt::Display, why: &str) -> io::Error {
    let why = format!("the supplied listeners are refused, nothing was served: {what} {why}");
    io::Error::new(io::ErrorKind::InvalidInput, why)
}

pub(super) fn tracing() -> bool {
    static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TRACE.get_or_init(|| std::env::var_os(TURN_TRACE_VAR).is_some())
}

pub(super) fn trace_commit(event: &str, peer: core_machine::MachineId, at: u64) {
    if tracing() {
        eprintln!("host.{event}: {} {} at={at}", unix_ms(), peer.0.to_hex());
    }
}

pub(super) fn trace_sent(peer: core_machine::MachineId, units: usize, took: Duration) {
    if tracing() {
        let out = took.as_millis();
        eprintln!(
            "host.sent: {} {} units={units} out={out}",
            unix_ms(),
            peer.0.to_hex()
        );
    }
}

/// Now, in milliseconds since 1970 (the trace's clock, which a check compares with its own).
fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

fn make_peer_door_hook(
    send: mpsc::Sender<Asked>,
    waiting: Arc<AtomicBool>,
    wake_pending: Arc<AtomicBool>,
) -> crate::outside::door_path::link::PeerDoorHook {
    let send_install = send.clone();
    let waiting_install = waiting.clone();
    let send_wake = send.clone();
    let send_fetch = send.clone();
    crate::outside::door_path::link::PeerDoorHook {
        install_if_standing: Arc::new(move |peer, key, commit| {
            let (tx, rx) = mpsc::channel();
            send_install
                .send(Asked {
                    what: What::PeerLinkInstall {
                        peer,
                        key,
                        commit,
                        reply: tx,
                    },
                    reply: Reply::None,
                    came: Instant::now(),
                    steps: None,
                    items: Vec::new(),
                })
                .ok()?;
            waiting_install.store(true, Ordering::SeqCst);
            rx.recv().ok().flatten()
        }),
        wake_loop: Arc::new(move || {
            if !wake_pending.swap(true, Ordering::SeqCst) {
                let _ = send_wake.send(Asked {
                    what: What::PeerWake,
                    reply: Reply::None,
                    came: Instant::now(),
                    steps: None,
                    items: Vec::new(),
                });
            }
        }),
        serve_fetch: Arc::new(move |from, req_bytes, reply| {
            let _ = send_fetch.send(Asked {
                what: What::PeerFetch {
                    from,
                    req_bytes,
                    reply,
                },
                reply: Reply::None,
                came: Instant::now(),
                steps: None,
                items: Vec::new(),
            });
        }),
        verify_peer: Arc::new(move |peer, key| {
            let (tx, rx) = mpsc::channel();
            send.send(Asked {
                what: What::WsAuth(ws_listener::WsAuth::CheckPeer {
                    peer,
                    key,
                    reply: tx,
                }),
                reply: Reply::None,
                came: Instant::now(),
                steps: None,
                items: Vec::new(),
            })
            .map_err(|_| "the door has stopped".to_string())?;
            waiting.store(true, Ordering::SeqCst);
            rx.recv()
                .unwrap_or_else(|_| Err("the door has stopped".to_string()))
        }),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct WsListenerSync {
    seq: u64,
    machine: Id,
    signer: Option<core_secret::PublicKey>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct McpHttpSync {
    seq: u64,
    machine: Id,
}

/// Fast check for requests that may update outside-door settings (`machine.ws_listen`,
/// `machine.ws_plain_beyond_loopback`, `machine.mcp_http_listen`, `machine.peer_redial_ms`),
/// machine membership (`machine.remove`, `machine.redeem`), or this machine's identity and door
/// signer (`answer_pairing`), so the live listener renews before the reply goes out without
/// reading Settings on unrelated verbs.
fn may_change_ws_setting(what: &What) -> bool {
    let matches_verb = |verb: &str| {
        matches!(
            verb,
            "setting.set"
                | "setting.clear"
                | "checkin.answer"
                | "machine.remove"
                | "machine.redeem"
                | "vault.delete"
                | "vault.erase"
                | "vault.end"
                | "vault.root"
        )
    };
    match what {
        What::Rpc(call) => matches_verb(call.verb().as_str()),
        What::RpcBatch(batch) => batch.any_call_verb(matches_verb),
        What::Line { line, .. } => {
            line.contains("setting.set")
                || line.contains("setting.clear")
                || line.contains("checkin.answer")
                || line.contains("answer_pairing")
                || line.contains("machine.remove")
                || line.contains("machine.redeem")
                || line.contains("vault.delete")
                || line.contains("vault.erase")
                || line.contains("vault.end")
                || line.contains("vault.root")
        }
        What::WsAuth(_)
        | What::InviteePrepare(_)
        | What::InviteeLand(_)
        | What::MachineJoinRedeem(_)
        | What::SubOpen(_)
        | What::SubOpenBatch(_)
        | What::SubClose(_)
        | What::SubCloseBatch(_)
        | What::SubFlush(_)
        | What::WsConnClosed(_)
        | What::PeerRead { .. }
        | What::PeerLinkInstall { .. }
        | What::PeerWake
        | What::PeerFetch { .. }
        | What::Moment(_) => false,
    }
}

/// Fast check for requests that may revoke a bound WebSocket caller key or end vault membership,
/// triggering an immediate (zero-debounce) subscription re-evaluation & eviction pass.
fn may_revoke_bound_key(what: &What) -> bool {
    let matches_verb = |verb: &str| {
        matches!(
            verb,
            "people.remove_key"
                | "people.put_out"
                | "people.remove"
                | "machine.remove"
                | "vault.delete"
                | "vault.erase"
                | "vault.end"
                | "checkin.answer"
        )
    };
    match what {
        What::Rpc(call) => matches_verb(call.verb().as_str()),
        What::RpcBatch(batch) => batch.any_call_verb(matches_verb),
        What::Line { line, .. } => {
            line.contains("people.remove_key")
                || line.contains("people.put_out")
                || line.contains("people.remove")
                || line.contains("machine.remove")
                || line.contains("vault.delete")
                || line.contains("vault.erase")
                || line.contains("vault.end")
                || line.contains("checkin.answer")
        }
        _ => false,
    }
}

/// The call's id: from its name when the caller gives one, else fresh.
fn call_id(params: &Params) -> CallId {
    call_named(params.call.as_deref())
}

/// The name of a native builder's model ask gives the parts its id is made of ([`crate::native_serving`]); every other
/// name is taken whole, as the names in a list of challenges are: those are reads'.
fn call_named(name: Option<&str>) -> CallId {
    match name {
        Some(name) => {
            crate::native_serving::id_of_ask(name).unwrap_or_else(|| CallId::of(&[name.as_bytes()]))
        }
        None => CallId::of(&[&fresh_bytes()]),
    }
}

/// The place a call is made at, as its JSON or its short reference; with none, the place of the vault's log.
fn place_of(forms: &Forms, place: Option<Value>) -> Result<Place, (i64, String, Option<Value>)> {
    match place {
        Some(place) if !place.is_null() => forms
            .outer_place(place)
            .map_err(|why| (-32602, format!("the place does not read: {why}"), None)),
        _ => Ok(core_vault::log::log_place()),
    }
}

/// The acts a caller's own device signed, each its postcard in hex, as they were signed.
fn signed_acts(texts: Vec<String>) -> Result<Vec<SignedAct>, (i64, String, Option<Value>)> {
    let read = |text: String| {
        let bytes = core_base::hex::decode_vec_any_case(&text)
            .ok_or_else(|| (-32602, "a signed act is not hex".to_string(), None))?;
        postcard::from_bytes::<SignedAct>(&bytes)
            .map_err(|e| (-32602, format!("a signed act does not read: {e}"), None))
    };
    texts.into_iter().map(read).collect()
}

/// A new world's place, as the JSON a call's `place` takes.
pub fn new_world_place() -> String {
    let place = Place::whole_world(Id::of(Purpose::new("host.door.world"), &[&fresh_bytes()]));
    serde_json::to_string(&place).expect("a place is plain data")
}

// Move completed values into their envelopes. Passing a Value to json! rebuilds
// the entire tree, including every entry of a verb listing, at each level.
fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn result(id: Value, result: Value) -> String {
    object([("jsonrpc", "2.0".into()), ("id", id), ("result", result)]).to_string()
}

fn error(id: Value, code: i64, message: &str, data: Option<Value>) -> String {
    let mut error = json!({"code": code, "message": message});
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string()
}

/// The rows the store's reads handed out while the host's loop answered a line at its door, since it started: the
/// host's own turns between two lines are not counted (row hole-room-read-flat).
/// The purpose a room's conversation id is drawn under (pack-talk's `kept_forms::PURPOSE_CONVERSATION`): the door's
/// `arrived` finds a room's turns under its conversation's key.
const TALK_CONVERSATION: Purpose = Purpose::new("talk.conversation");

/// `arrived` reads each turn it may name by this verb, as the caller.
const READ_TURN: &str = "talk.read.turn";

/// `arrived` reads the room's newest turn by this verb, as the caller, to learn whether it reads the room at all.
const READ_ROOM: &str = "talk.read.room";

static DOOR_ROWS_READ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The number the door's log gives the next connection (its first line that is not a beat), from 1 in a run.
static CONNECTIONS: AtomicU64 = AtomicU64::new(0);

/// The longest method or verb the door's log names; a longer one is said `-`.
const NAME_MOST: usize = 120;

/// The most lines of the door's log that wait for its thread; past it a line is dropped, and said.
const LOG_WAITING: usize = 10_000;

/// What the door's log thread is handed: a line, or a token it drops once every line before it is written.
enum Logged {
    Line(String),
    Written(mpsc::Sender<()>),
}

/// The door's log: its thread, and the lines it could not take since it last said so.
struct DoorLog {
    send: mpsc::SyncSender<Logged>,
    dropped: AtomicU64,
}

fn door_log() -> &'static DoorLog {
    static LOG: std::sync::OnceLock<DoorLog> = std::sync::OnceLock::new();
    LOG.get_or_init(|| {
        let (send, lines) = mpsc::sync_channel::<Logged>(LOG_WAITING);
        std::thread::spawn(move || {
            for logged in lines {
                match logged {
                    Logged::Line(line) => {
                        let dropped = door_log().dropped.swap(0, Ordering::Relaxed);
                        let mut err = io::stderr().lock();
                        if dropped > 0 {
                            let _ = writeln!(err, "door.dropped: {} {dropped} lines of the door's log it could not take", unix_ms());
                        }
                        let _ = writeln!(err, "{line}");
                    }
                    Logged::Written(token) => drop(token),
                }
            }
        });
        DoorLog { send, dropped: AtomicU64::new(0) }
    })
}

/// One line of the door's log, handed to its thread: never waited on.
fn log_line(line: String) {
    let log = door_log();
    if log.send.try_send(Logged::Line(line)).is_err() {
        log.dropped.fetch_add(1, Ordering::Relaxed);
    }
}

/// Waits at most `wait` for the door's log to write what it was handed (the host ends after it).
fn log_written(wait: Duration) {
    let (token, written) = mpsc::channel::<()>();
    if door_log().send.try_send(Logged::Written(token)).is_ok() {
        let _ = written.recv_timeout(wait);
    }
}

/// Ends the acceptor of one side once the door stopped. The acceptor of a socket the host bound at
/// `at` waits in `accept`: one knock lets it see the stop. A supplied listener's acceptor (no `at`)
/// sees it at its next look and lets the listener go: no knock at the supplier's path, no removal.
fn end_accepting(at: Option<&Path>, acceptor: std::thread::JoinHandle<Acceptor>) {
    let _ = at.map(UnixStream::connect);
    let _ = acceptor.join();
    // The host removes the socket it bound, and nothing that came to stand at the path since.
    if let Some(at) = at
        && std::fs::symlink_metadata(at).is_ok_and(|found| found.file_type().is_socket())
    {
        let _ = std::fs::remove_file(at);
    }
}

/// The open connections of a door, by the number it took each under: the stream, and where it
/// stands.
type OpenTalks = BTreeMap<u64, (Arc<UnixStream>, Stands)>;

/// The connections this door took and did not end yet, and its word to its acceptors that it
/// stopped.
#[derive(Default)]
struct Talks {
    stopped: AtomicBool,
    taken: AtomicU64,
    open: Mutex<OpenTalks>,
    /// Held while a connection's `whole_count` walks the store ([`whole_count`]).
    counting: Mutex<()>,
}

/// Where an open connection stands.
#[derive(Clone, Copy)]
enum Stands {
    /// No line came on it yet, since it was taken then.
    Silent(Instant),
    /// A line that came on it is being answered.
    Busy,
    /// Its last answer was written then.
    Quiet(Instant),
    /// This door ended it: what came before is read, and nothing after.
    Ended,
}

impl Talks {
    fn open(&self) -> MutexGuard<'_, OpenTalks> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts `stream` among the open connections, for as long as what this gives is kept.
    fn take(self: &Arc<Self>, stream: UnixStream) -> Talk {
        let (number, stream) = (self.taken.fetch_add(1, Ordering::Relaxed), Arc::new(stream));
        let silent = Stands::Silent(Instant::now());
        self.open().insert(number, (stream.clone(), silent));
        let talks = self.clone();
        Talk {
            talks,
            number,
            stream,
        }
    }

    /// Ends the connections that were quiet for [`TALK_QUIET`], idle silent connections after
    /// [`TALK_QUIET`] (from the stop, or from when they were taken behind it) when `grace` is
    /// absent (no deadline cutting live `Busy` work), and every one once `grace` has elapsed when
    /// `machine.door_stop_wait_ms` is configured; returns how many are still open. Shutting the
    /// reading side is one step for both ends: a line that came whole before it is still read and
    /// answered, and of a later one nothing is taken.
    fn end(&self, began: Instant, grace: Option<Duration>) -> usize {
        let late = grace.is_some_and(|limit| began.elapsed() >= limit);
        let mut open = self.open();
        for (stream, stands) in open.values_mut() {
            let ends = match stands {
                Stands::Ended => false,
                Stands::Quiet(since) => late || since.elapsed() >= TALK_QUIET,
                Stands::Silent(taken) => {
                    let since = began.max(*taken);
                    late || (grace.is_none() && since.elapsed() >= TALK_QUIET)
                }
                Stands::Busy => late,
            };
            if ends {
                let _ = stream.shutdown(Shutdown::Read);
                *stands = Stands::Ended;
            }
        }
        open.len()
    }
}

/// One connection the door took, open until its conversation is over.
struct Talk {
    talks: Arc<Talks>,
    number: u64,
    stream: Arc<UnixStream>,
}

impl Talk {
    /// Says where the connection stands from now on, unless this door ended it.
    fn stands(&self, now: Stands) {
        if let Some((_, stands)) = self.talks.open().get_mut(&self.number)
            && !matches!(stands, Stands::Ended)
        {
            *stands = now;
        }
    }

    /// Whether this door ended the connection.
    fn ended(&self) -> bool {
        let open = self.talks.open();
        matches!(open.get(&self.number), Some((_, Stands::Ended)))
    }

    /// The next line, without its end; `None` once the caller or this door ended the connection. A
    /// line the door's end cut short is none: its caller was told that it did not go.
    fn next_line(&self, lines: &mut impl BufRead) -> Option<String> {
        let mut line = String::new();
        if lines.read_line(&mut line).ok()? == 0 {
            return None;
        }
        match line.strip_suffix('\n') {
            Some(whole) => Some(whole.strip_suffix('\r').unwrap_or(whole).to_owned()),
            None => (!self.ended()).then_some(line),
        }
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        self.talks.open().remove(&self.number);
    }
}

/// A supplied acceptor gives its listener back to the loop for the final drain.
struct Acceptor {
    listener: UnixListener,
    side: Side,
    send: mpsc::Sender<Asked>,
    talks: Arc<Talks>,
    given: Option<Given>,
    waiting: Arc<AtomicBool>,
    steps: Option<Arc<StepObserver>>,
    read_pool: Option<read_pool::ReadPoolHandle>,
}

#[derive(Debug, PartialEq, Eq)]
enum AcceptWait {
    None,
    Poll {
        events: libc::c_short,
        timeout_ms: libc::c_int,
    },
    Sleep(Duration),
}

fn accept_wait(result: io::Result<()>) -> AcceptWait {
    match result {
        Ok(()) => AcceptWait::None,
        Err(err) if err.kind() == io::ErrorKind::WouldBlock => AcceptWait::Poll {
            events: libc::POLLIN,
            timeout_ms: ACCEPT_LOOK.as_millis().min(libc::c_int::MAX as u128) as libc::c_int,
        },
        // With EMFILE the connection stays queued, so polling would wake immediately.
        Err(_) => AcceptWait::Sleep(ACCEPT_LOOK),
    }
}

impl Acceptor {
    #[allow(unsafe_code)] // one libc::poll call on a stack-allocated pollfd
    fn run(self) -> Self {
        while !self.talks.stopped.load(Ordering::SeqCst) {
            match accept_wait(self.take_one()) {
                AcceptWait::None => continue,
                _ if self.talks.stopped.load(Ordering::SeqCst) => break,
                AcceptWait::Sleep(delay) => std::thread::sleep(delay),
                AcceptWait::Poll { events, timeout_ms } => {
                    let mut pfd = libc::pollfd {
                        fd: self.listener.as_raw_fd(),
                        events,
                        revents: 0,
                    };
                    // SAFETY: `pfd` is initialized and valid for the duration of `poll`.
                    let _ = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
                }
            }
        }
        self
    }

    fn take_one(&self) -> io::Result<()> {
        let (stream, _) = self.listener.accept()?;
        // A listener looked at without blocking hands on that mode where it is inherited
        // (macOS): a conversation reads its lines blocking. Only WouldBlock from accept
        // means the listener has no connection ready.
        stream.set_nonblocking(false).map_err(io::Error::other)?;
        let talk = self.talks.take(stream);
        let (side, send, given) = (self.side, self.send.clone(), self.given.clone());
        let (waiting, steps) = (self.waiting.clone(), self.steps.clone());
        let read_pool = self.read_pool.clone();
        let accepted = unix_ms();
        std::thread::spawn(move || {
            converse(talk, side, send, given, waiting, accepted, steps, read_pool)
        });
        Ok(())
    }
}

/// A connection as the door's log names it: its number, and the actor its first answer named.
struct Connection {
    number: u64,
    actor: String,
    lines: u64,
}

/// Only what the log prints crosses back beside the wire answer. In particular it keeps no output or arguments.
#[derive(Default)]
struct AnswerMeta {
    method: String,
    verbs: Vec<String>,
    receipts: Vec<Option<LogReceipt>>,
}

struct LogReceipt {
    did: &'static str,
    actor: Option<String>,
}

impl LogReceipt {
    /// Read the receipt already in the result (or the refusal's data), before the envelope is encoded.
    fn of(data: &Value) -> Option<Self> {
        let receipt = data.get("receipt")?.as_object()?;
        let wrote = ["changed", "acts"].iter().any(|key| {
            receipt
                .get(*key)
                .and_then(Value::as_array)
                .is_some_and(|rows| !rows.is_empty())
        });
        let actor = receipt.get("actor").and_then(|actor| {
            let kind = actor["kind"].as_str()?.to_lowercase();
            let id = actor["id"].as_str()?;
            Some(format!("{kind} {id}"))
        });
        Some(Self {
            did: if wrote { "act" } else { "read" },
            actor,
        })
    }
}

/// One word of at most NAME_MOST bytes, else `-` (the log never carries what a line wrote).
fn log_name(text: Option<&str>) -> String {
    text.filter(|text| {
        !text.is_empty()
            && text.len() <= NAME_MOST
            && !text.contains(|c: char| c.is_whitespace() || c.is_control())
    })
    .unwrap_or("-")
    .to_string()
}

impl AnswerMeta {
    fn single(method: Option<&str>, verb: Option<&str>) -> Self {
        Self {
            method: log_name(method),
            verbs: vec![log_name(verb)],
            receipts: Vec::new(),
        }
    }

    /// Only malformed requests and the connection thread's immediate `whole_count` lack typed params.
    fn fallback(method: Option<&str>, params: &Value) -> Self {
        let mut meta = Self::single(method, params["verb"].as_str());
        if meta.method == "calls"
            && let Some(calls) = params["calls"].as_array()
        {
            meta.verbs = calls.iter().map(Self::item_verb).collect();
            if meta.verbs.is_empty() {
                meta.verbs.push("-".into());
            }
        }
        meta
    }

    /// An unreadable item can still name a verb, including a call given as JSON text.
    fn item_verb(item: &Value) -> String {
        let inner = item
            .as_str()
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        log_name(inner.as_ref().unwrap_or(item)["verb"].as_str())
    }

    fn result(&mut self, value: &Value) {
        if self.method == "calls"
            && let Some(answers) = value["answers"].as_array()
        {
            self.receipts = answers
                .iter()
                .map(|answer| {
                    let data = answer
                        .get("result")
                        .unwrap_or_else(|| &answer["error"]["data"]);
                    LogReceipt::of(data)
                })
                .collect();
        } else {
            self.receipts.push(LogReceipt::of(value));
        }
    }
}

/// The door's log of one line and its answer on a connection: its open at the first, then each call.
fn log_answered_meta(
    connection: &mut Option<Connection>,
    side: Side,
    accepted: u128,
    meta: AnswerMeta,
) {
    let AnswerMeta {
        method,
        verbs,
        receipts,
    } = meta;
    let at = unix_ms();
    let connection = connection.get_or_insert_with(|| {
        let number = CONNECTIONS.fetch_add(1, Ordering::Relaxed) + 1;
        let actor = receipts
            .iter()
            .flatten()
            .find_map(|receipt| receipt.actor.clone())
            .unwrap_or_else(|| "-".into());
        let side = match side {
            Side::Owners => "owners",
            Side::Seats => "seats",
        };
        log_line(format!("door.open: {accepted} {number} {side} {actor}"));
        Connection {
            number,
            actor,
            lines: 0,
        }
    });
    connection.lines += 1;
    for (n, verb) in verbs.iter().enumerate() {
        let receipt = receipts.get(n).and_then(Option::as_ref);
        let did = receipt.map_or("-", |receipt| receipt.did);
        let actor = receipt
            .and_then(|receipt| receipt.actor.as_deref())
            .filter(|actor| *actor != connection.actor)
            .map(|actor| format!(" {actor}"))
            .unwrap_or_default();
        log_line(format!(
            "door.call: {at} {} {method} {verb} {did}{actor}",
            connection.number
        ));
    }
}

/// The answer to a `give` or a `prove`, made on the door's thread when this host hears other machines at its door;
/// `None` for every other line.
fn given_here(line: &str, given: Option<&Given>) -> Option<String> {
    let given = given?;
    let request: Request = serde_json::from_str(line).ok()?;
    let id = request.id.unwrap_or(Value::Null);
    let answered = match request.method.as_deref()? {
        "give" => given.give_raw(request.params),
        "prove" => {
            let params = request
                .params
                .and_then(|raw| serde_json::from_str(raw.get()).ok());
            given.prove(params.as_ref())
        }
        _ => return None,
    };
    Some(match answered {
        Ok(taken) => result(id, taken),
        Err(why) => error(id, -32602, &why, None),
    })
}

/// Connection-thread gate for `fetch_challenge` and `peer_read` (Owner's side with `Given` only):
/// - `fetch_challenge`: draws a fresh one-shot nonce stored on THIS connection and replies immediately;
/// - `peer_read`: consumes the nonce, cryptographically verifies the requesting peer machine's signature
///   over `(from, to, nonce, hash(request))`, and either replies with an error immediately or hands the
///   verified `(id, from, req_bytes)` to the main loop.
fn peer_read_here(
    line: &str,
    side: Side,
    given: Option<&Given>,
    fetch_nonce: &mut Option<(core_machine::MachineId, [u8; 32])>,
) -> (Option<String>, Option<What>) {
    if side != Side::Owners {
        return (None, None);
    }
    let Some(given) = given else {
        return (None, None);
    };
    let Ok(request) = serde_json::from_str::<Request>(line) else {
        return (None, None);
    };
    let id = request.id.unwrap_or(Value::Null);
    let params = || {
        request
            .params
            .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok())
    };
    match request.method.as_deref() {
        Some("fetch_challenge") => match given.draw_fetch_challenge(params().as_ref()) {
            Ok((from, nonce, value)) => {
                *fetch_nonce = Some((from, nonce));
                (Some(result(id, value)), None)
            }
            Err(why) => (Some(error(id, -32602, &why, None)), None),
        },
        Some("peer_read") => {
            let params = params();
            match given.verify_peer_read(fetch_nonce.take(), params.as_ref()) {
                Ok((from, req_bytes)) => {
                    let verb = params.as_ref().and_then(|p| p["verb"].as_str());
                    let meta = AnswerMeta::single(Some("peer_read"), verb);
                    (
                        None,
                        Some(What::PeerRead {
                            meta,
                            id,
                            from,
                            req_bytes,
                        }),
                    )
                }
                Err(why) => (Some(error(id, -32602, &why, None)), None),
            }
        }
        _ => (None, None),
    }
}

/// The answer to a `beat`, made on the door's thread beside the host's loop; `None` for every other line.
fn beat_here(line: &str) -> Option<String> {
    if !line.contains(BEAT) {
        return None;
    }
    let request: Request = serde_json::from_str(line).ok()?;
    (request.method.as_deref() == Some(BEAT))
        .then(|| result(request.id.unwrap_or(Value::Null), json!({ "beat": true })))
}

#[allow(clippy::too_many_arguments)]
fn converse(
    talk: Talk,
    side: Side,
    send: mpsc::Sender<Asked>,
    given: Option<Given>,
    waiting: Arc<AtomicBool>,
    accepted: u128,
    steps: Option<Arc<StepObserver>>,
    read_pool: Option<read_pool::ReadPoolHandle>,
) {
    // The door's log names the connection at its first answered line and says its end.
    let mut connection: Option<Connection> = None;
    conversation(
        &talk,
        side,
        send,
        given,
        waiting,
        accepted,
        &mut connection,
        steps.as_deref(),
        read_pool,
    );
    if let Some(connection) = connection {
        log_line(format!(
            "door.close: {} {} {}",
            unix_ms(),
            connection.number,
            connection.lines
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn conversation(
    talk: &Talk,
    side: Side,
    send: mpsc::Sender<Asked>,
    given: Option<Given>,
    waiting: Arc<AtomicBool>,
    accepted: u128,
    connection: &mut Option<Connection>,
    observer: Option<&StepObserver>,
    read_pool: Option<read_pool::ReadPoolHandle>,
) {
    let (mut lines, mut out) = (BufReader::new(&*talk.stream), &*talk.stream);
    let mut fetch_nonce: Option<(core_machine::MachineId, [u8; 32])> = None;
    while let Some(line) = talk.next_line(&mut lines) {
        // The step profile: the line's handle, as the reader returned the line whole.
        let steps = observer.and_then(StepObserver::line_read_when_on);
        if line.trim().is_empty() {
            continue;
        }
        talk.stands(Stands::Busy);
        // An array belongs to the loop, never to a single-object shortcut on this thread.
        let batch = line.trim_start().starts_with('[');
        let (immediate, verified_peer_read) = if batch {
            (None, None)
        } else {
            let immediate = beat_here(&line)
                .or_else(|| given_here(&line, given.as_ref()))
                .or_else(|| {
                    let counted = whole_count::here(&line, side, &talk.talks, &send, &waiting)?;
                    let raw: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                    let meta = AnswerMeta::fallback(raw["method"].as_str(), &raw["params"]);
                    log_answered_meta(connection, side, accepted, meta);
                    Some(counted)
                });
            match immediate {
                Some(answer) => (Some(answer), None),
                None => peer_read_here(&line, side, given.as_ref(), &mut fetch_nonce),
            }
        };
        if let Some(mut answer) = immediate {
            answer.push('\n');
            if out
                .write_all(answer.as_bytes())
                .and_then(|()| out.flush())
                .is_err()
            {
                return;
            }
            talk.stands(Stands::Quiet(Instant::now()));
            continue;
        }
        // This conversation waits for each reply before reading the next line. A write's
        // reply follows publication, so a direct read can never overtake its own write.
        let came = Instant::now();
        let direct = if verified_peer_read.is_none()
            && steps.is_none()
            && !batch
            && let Some(pool) = &read_pool
        {
            pool.try_offload_direct_line(line, side, &talk.stream, came)
        } else {
            Err(line)
        };
        let answer_rx = match direct {
            Ok(answer_rx) => answer_rx,
            Err(line) => {
                let what = verified_peer_read.unwrap_or_else(|| What::Line {
                    line,
                    side,
                    meta: AnswerMeta::default(),
                });
                let (asked, answer) = Asked::line(what, &talk.stream, came, steps);
                if send.send(asked).is_err() {
                    return;
                }
                // The loop's tick yields to a line that waits (`Gate::yield_to_door`).
                waiting.store(true, Ordering::SeqCst);
                answer
            }
        };
        let Ok(mut answer) = answer_rx.recv() else {
            return;
        };
        // Said before the answer is written: the line a `stop` answers is in the log the host writes out before it ends.
        log_answered_meta(connection, side, accepted, answer.meta);
        if !answer.line.is_empty() {
            answer.line.push('\n');
            if out
                .write_all(answer.line.as_bytes())
                .and_then(|()| out.flush())
                .is_err()
            {
                return;
            }
        }
        talk.stands(Stands::Quiet(Instant::now()));
        for call in answer.profile {
            say_steps(&call);
        }
    }
}

/// What one probe of the step profile costs here, said once as the host starts serving ([`STEP_PROFILE_VAR`]).
fn say_probe_cost(steps: Option<&StepObserver>) {
    if let Some(steps) = steps {
        eprintln!("host.steps: empty_span_ns={}", steps.empty_span_ns());
    }
}

/// The step profile's record of a line's call ([`STEP_PROFILE_VAR`]), once its reply's flush returned: said when the
/// line has a handle, its call was kept and its chain of marks is whole; written whole before the conversation reads
/// its next line.
fn say_steps(steps: &StepHandle) {
    steps.end();
    let (Some(verb), Some(times)) = (steps.kept(), steps.profile_times()) else {
        return;
    };
    let mut record = format!("host.steps: {verb} whole={}", times.whole);
    for step in Step::ALL {
        record.push_str(&format!(" {}={}", step.name(), times.of(step)));
    }
    record.push_str(&format!(" reads={}", times.reads));
    // What `memory_reads` was made of, for a call that read more than rows: a line of its own, so that a record of
    // the steps keeps its one form.
    if times.by_kind[ReadKind::Words as usize..].iter().any(|us| *us > 0) {
        record.push_str(&format!("\nhost.reads: {verb}"));
        for (kind, us) in ReadKind::ALL.into_iter().zip(times.by_kind) {
            record.push_str(&format!(" {}={us}", kind.name()));
        }
    }
    if let Some(guest) = steps.guest_times() {
        record.push_str(&format!("\nhost.guest: {verb} runs={}", guest.runs));
        for phase in GuestPhase::ALL {
            record.push_str(&format!(" {}={}", phase.name(), guest.of(phase)));
        }
    }
    let _ = writeln!(io::stderr().lock(), "{record}");
}

/// The step profile's line of a start or a stop ([`STEP_PROFILE_VAR`]): its phases end here. Nothing when it is off.
pub(crate) fn say_phases(what: &str, steps: Option<&StepObserver>) {
    let Some(steps) = steps else { return };
    let (phases, counts) = steps.end_phases();
    if phases.is_empty() {
        return;
    }
    let whole: u64 = phases.iter().map(|phase| phase.micros).sum();
    let mut line = format!("{what}: whole={whole}");
    for phase in &phases {
        line.push_str(&format!(" {}={}", phase.name, phase.micros));
    }
    line.push_str(" | heap");
    for phase in &phases {
        line.push_str(&format!(" {}={}", phase.name, phase.heap));
    }
    line.push_str(" |");
    for (name, n) in counts {
        line.push_str(&format!(" {name}={n}"));
    }
    let _ = writeln!(io::stderr().lock(), "{line}");
}

/// THE MEMORY OF THE PROCESS BY PART, in bytes, in the order it is told: `resident` (what the machine gave it) and
/// `heap` (what the program's allocator counts live), then the parts the store counts of itself
/// ([`core_gate::Gate::held_by_holder`]) and `not_attributed`, what of the heap no part names: the fold, the packs'
/// tables, the forms and the runners. The parts and `not_attributed` sum to the heap; the resident memory beyond the
/// heap is the program's own pages and what the allocator keeps free.
///
/// `postings`, `word_documents`, `word_lists` and `word_counts` are the word index (a posting a word a row, a document
/// and a list a row, and the counts kept beside them), `vectors` the vector index, `records` the rows of Memory's own
/// shapes, `receipts` what the Gate keeps of each act, `other_rows` the rest; `commit_numbers`, `feed` and `buffers`
/// (markers, cursors, indexes in memory, commits that wait for the journal) are the store's own.
pub(crate) fn memory_parts(held: Vec<(String, u64, u64, u64)>) -> Vec<(&'static str, u64)> {
    const PARTS: [&str; 12] = [
        "records",
        "postings",
        "word_documents",
        "word_lists",
        "word_counts",
        "vectors",
        "receipts",
        "other_rows",
        "commit_numbers",
        "feed",
        "buffers",
        "not_attributed",
    ];
    let part_of = |holder: &str| match holder {
        "rows memory.index.words.posting" | "word postings" => "postings",
        "rows memory.index.words.document" => "word_documents",
        "rows memory.index.row" | "word lists" => "word_lists",
        "word counts" | "word links" | "word dictionary" => "word_counts",
        "commit of each row" => "commit_numbers",
        "feed kept" => "feed",
        rows if rows.starts_with("rows memory.index.vector") => "vectors",
        rows if rows.starts_with("rows memory.") => "records",
        rows if rows.starts_with("rows gate.") => "receipts",
        rows if rows.starts_with("rows ") => "other_rows",
        _ => "buffers",
    };
    let mut bytes: BTreeMap<&str, u64> = BTreeMap::new();
    for (holder, _, held, _) in &held {
        *bytes.entry(part_of(holder)).or_default() += held;
    }
    let heap = crate::heap_live();
    let named: u64 = bytes.values().sum();
    bytes.insert("not_attributed", heap.saturating_sub(named));
    let resident = crate::heap::resident().unwrap_or(0);
    let parts = PARTS.into_iter().map(|part| (part, bytes.get(part).copied().unwrap_or(0)));
    [("resident", resident), ("heap", heap)].into_iter().chain(parts).collect()
}

#[cfg(test)]
mod tests {
    use super::refused_call;
    use core_base::register::{Name, Refusal};
    use core_gate::words::{OPENING_REQUIRED, STALE};

    #[test]
    fn unix_door_acceptor_sleeps_on_non_wouldblock_accept_error() {
        use super::{ACCEPT_LOOK, AcceptWait, accept_wait};
        use std::io;

        assert_eq!(accept_wait(Ok(())), AcceptWait::None);
        assert_eq!(
            accept_wait(Err(io::ErrorKind::WouldBlock.into())),
            AcceptWait::Poll {
                events: libc::POLLIN,
                timeout_ms: ACCEPT_LOOK.as_millis() as libc::c_int,
            }
        );
        assert_eq!(
            accept_wait(Err(io::Error::from_raw_os_error(libc::EMFILE))),
            AcceptWait::Sleep(ACCEPT_LOOK)
        );
    }

    // Guards against a second host taking the door socket of a living host.
    #[test]
    fn binding_the_door_refuses_a_living_hosts_socket_but_takes_a_stale_one() {
        use super::bind;
        use std::os::unix::net::UnixListener;
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("door");
        let living = UnixListener::bind(&at).unwrap();
        assert!(matches!(bind(&at), Err(e) if e.kind() == std::io::ErrorKind::AddrInUse));
        assert!(at.exists());
        drop(living);
        assert!(bind(&at).is_ok());
    }

    /// Ruling 0015 at the door: a refused call's data carries `opening_key` for
    /// `gate.opening_required` alone, made from the word and the verb called, never from the why.
    #[test]
    fn a_closed_write_tells_its_opening_key_from_the_verb_called() {
        let called = Name::new("opening_probe.write");
        let why = "An Owner opening is required for opening_probe.owner_open.write.";
        let required = Refusal::new(OPENING_REQUIRED, why);
        let (code, message, data) = refused_call(&called, required.clone(), None);
        let data = data.expect("a refused call has data");
        assert_eq!((code, message), (1, required.to_string()));
        assert_eq!(data["word"], "gate.opening_required");
        assert_eq!(data["why"], why);
        assert_eq!(data["opening_key"], "opening_probe.owner_open.write");
        let named = Name::new("opening_probe.other");
        let (_, _, data) = refused_call(&named, required, None);
        let data = data.expect("a refused call has data");
        assert_eq!(data["opening_key"], "opening_probe.owner_open.other");
        let (_, _, data) = refused_call(&called, Refusal::new(STALE, why), None);
        let data = data.expect("a refused call has data");
        assert_eq!(data.get("opening_key"), None);
        assert_eq!(data["word"], "gate.stale");
    }

    // Guards against learning an opening key from an unrelated refusal receipt.
    #[test]
    fn an_opening_key_needs_a_matching_opening_required_receipt() {
        use core_gate::types::{Receipt, ReceiptEnd, ReceiptId};
        use core_pack_api::decls::grant::Holder;
        use core_rows::scope::Moment;
        use serde_json::json;
        use super::{CallId, Id, Place, Purpose};
        let person = Id::of(Purpose::new("test.door.opening_receipt"), &[b"person"]);
        let receipt = |verb: Name, word: Option<Name>| Receipt {
            versions_beside: Vec::new(),
            id: ReceiptId(person.clone()),
            call: CallId::of(&[b"a call"]),
            verb,
            actor: Holder::person(person.clone()),
            for_whom: Holder::person(person.clone()),
            place: Place::whole_world(person.clone()),
            at: Moment(1),
            machine: person.clone(),
            under: Vec::new(),
            end: ReceiptEnd::Refused,
            word,
            changed: Vec::new(),
            acts: Vec::new(),
            outer: None,
            proved: None,
            made_with: None,
            carried: None,
            cost: None,
            partial: false,
        };
        let called = Name::new("opening_probe.write");
        let why = "An Owner opening is required for opening_probe.owner_open.write.";
        let required = Refusal::new(OPENING_REQUIRED, why);
        let opening_key = |with: Option<Receipt>| {
            let (_, _, data) = refused_call(&called, required.clone(), with);
            data.expect("a refused call has data").get("opening_key").cloned()
        };
        assert_eq!(
            opening_key(Some(receipt(called.clone(), Some(OPENING_REQUIRED)))),
            Some(json!("opening_probe.owner_open.write"))
        );
        assert_eq!(
            opening_key(Some(receipt(Name::new("opening_probe.other"), Some(OPENING_REQUIRED)))),
            None
        );
        assert_eq!(
            opening_key(Some(receipt(called.clone(), Some(STALE)))),
            None
        );
        assert_eq!(opening_key(Some(receipt(called.clone(), None))), None);
    }

    // Guards against a seats caller sealing a row to its machine or speaking with the machine's key.
    #[test]
    fn the_seats_side_never_seals_a_row_or_lends_the_machines_key() {
        use crate::{Host, Opening};
        use serde_json::{Value, json};
        use super::Side;
        let dir = tempfile::tempdir().unwrap();
        let opening = Opening::on_this_machine(dir.path().join("data"), dir.path().join("keys"));
        let mut host = Host::open(Opening {
            first_person: "Ann".into(),
            ..opening
        })
        .unwrap();
        let mut ask = |method: &str, params: Value| {
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
            let (reply, stop) = host.answer_line(&line.to_string(), Side::Seats, None);
            assert!(stop.is_none());
            serde_json::from_str::<Value>(&reply).unwrap()
        };
        let sealed = ask("seal_row", json!({}));
        assert_eq!(sealed["error"]["data"]["word"], "host.door_not_the_owners_side", "{sealed}");
        assert!(
            sealed["error"]["message"].as_str().unwrap().contains("seal_row"),
            "{sealed}"
        );
        let called = ask("call", json!({"verb": "people.read_own", "call": "seats probe"}));
        assert_eq!(called["error"]["data"]["word"], "host.door_not_the_owners_side", "{called}");
        assert!(
            called["error"]["message"].as_str().unwrap().contains("never lends this machine's key"),
            "{called}"
        );
    }

    #[test]
    fn door_stop_wait_decodes_absent_as_unbounded_and_int_as_duration() {
        use super::{Duration, door_stop_wait_from_value};
        use core_pack_api::decls::setting::Value as SettingValue;
        assert_eq!(door_stop_wait_from_value(&SettingValue::Absent), None);
        assert_eq!(
            door_stop_wait_from_value(&SettingValue::Int(1_500)),
            Some(Duration::from_millis(1_500))
        );
        assert_eq!(
            door_stop_wait_from_value(&SettingValue::Int(0)),
            Some(Duration::ZERO)
        );
    }

    /// Smaller is stricter to the end: a wait below zero is no wait, and only an absent one has no
    /// deadline.
    #[test]
    fn a_door_stop_wait_below_zero_is_no_wait_and_never_no_deadline() {
        use super::{Duration, door_stop_wait_from_value};
        use core_pack_api::decls::setting::Value as SettingValue;
        for (set, wait) in [
            (SettingValue::Int(-10), Some(Duration::ZERO)),
            (SettingValue::Int(0), Some(Duration::ZERO)),
            (SettingValue::Int(250), Some(Duration::from_millis(250))),
            (SettingValue::Absent, None),
        ] {
            assert_eq!(door_stop_wait_from_value(&set), wait, "{set:?}");
        }
    }

    /// Behind its stop a door looks for a proof for as long as it may still come, however long ago
    /// the stop began; callers that prove nothing, one after the other, do not keep it looking.
    #[test]
    fn a_proof_is_looked_for_while_it_may_come_and_not_behind_a_lapsed_one() {
        use super::{CallId, Duration, Instant, proof_may_come};
        let stop = Instant::now();
        let behind = |ms| stop + Duration::from_millis(ms);
        for (handed_out, looked, may_come) in [
            (vec![], 300, false),
            (vec![3_000], 3_249, true),
            (vec![3_000], 3_250, false),
            (vec![0, 240], 489, true),
            (vec![0, 240, 260], 490, false),
        ] {
            let out: Vec<_> = handed_out
                .iter()
                .map(|ms| (CallId::of(&[b"call"]), behind(*ms)))
                .collect();
            assert_eq!(
                proof_may_come(&out, behind(looked)),
                may_come,
                "handed out at {handed_out:?}, last looked at {looked}"
            );
        }
    }

    // Guards against any local process reaching the Owner side through a world-accessible socket.
    #[test]
    fn a_supplied_door_listener_is_served_only_when_its_socket_is_mode_0600() {
        use super::supplied;
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::UnixListener;

        let dir = tempfile::tempdir().unwrap();
        let bind = |name: &str, mode: u32| {
            let at = dir.path().join(name);
            let listener = UnixListener::bind(&at).unwrap();
            std::fs::set_permissions(&at, std::fs::Permissions::from_mode(mode)).unwrap();
            (at, listener)
        };
        let (open_at, open_listener) = bind("door-open", 0o644);
        let refused = supplied(&open_at, None, vec![open_listener]);
        let why = refused.unwrap_err();
        assert_eq!(why.kind(), std::io::ErrorKind::InvalidInput, "{why}");
        assert!(why.to_string().contains("mode 644"), "{why}");
        let (right_at, right_listener) = bind("door-right", 0o600);
        let served = supplied(&right_at, None, vec![right_listener]).unwrap();
        assert_eq!(served.len(), 1);
    }

    // A take-back on unreconciled state leaves the revoked reader still reading.
    #[test]
    fn grant_take_back_reconciles_handed_in_reports_before_it_runs() {
        assert!(super::needs_report_reconcile(&Name::new("grant.take_back")));
        assert!(!super::needs_report_reconcile(&Name::new("notes.find")));
    }

    // A caller on the seats socket must not be able to stop the serving host.
    #[test]
    fn only_the_owners_side_may_stop_the_host() {
        use super::Side;
        use crate::{Host, Opening};
        use serde_json::{Value, json};
        let dir = tempfile::tempdir().unwrap();
        let opening = Opening::on_this_machine(dir.path().join("data"), dir.path().join("keys"));
        let mut host = Host::open(Opening {
            first_person: "Owner".into(),
            ..opening
        })
        .unwrap();
        for method in ["stop", "stop_if_idle"] {
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": method}).to_string();
            let (reply, stop) = host.answer_line(&line, Side::Seats, None);
            assert!(
                stop.is_none(),
                "{method} from the seats side must not stop the host"
            );
            let reply: Value = serde_json::from_str(&reply).unwrap();
            assert_eq!(
                reply["error"]["data"]["word"],
                super::NOT_THE_OWNERS_SIDE,
                "{method} from the seats side: {reply}"
            );
        }
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "stop"}).to_string();
        let (_, stop) = host.answer_line(&line, Side::Owners, None);
        assert!(stop.is_some(), "stop from the Owner's side is taken");
    }

    // A seats caller must not feed machine units or take this machine's peer proof.
    #[test]
    fn the_seats_side_has_no_give_or_prove_channel() {
        use crate::outside::Given;
        use crate::{Host, Opening};
        use serde_json::{Value, json};
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixStream;
        use std::path::Path;
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir().unwrap();
        let keys = dir.path().join("keys");
        let owner = super::door_in(&keys);
        let seats = dir.path().join("seats-door");
        let given = Given::default();
        let opening = Opening::on_this_machine(dir.path().join("data"), keys);
        let mut host = Host::open(Opening {
            first_person: "Owner".into(),
            ..opening
        })
        .unwrap();
        host.hear_at_door(given.clone());
        let (owner_at, seats_at) = (owner.clone(), seats.clone());
        let serving =
            std::thread::spawn(move || host.serve_with_seats(&owner_at, Some(&seats_at)));
        let open_by = Instant::now() + Duration::from_secs(10);
        while UnixStream::connect(&owner).is_err() || UnixStream::connect(&seats).is_err() {
            assert!(Instant::now() < open_by, "the doors did not open");
            std::thread::sleep(Duration::from_millis(10));
        }
        let ask = |at: &Path, method: &str, params: Value| -> Value {
            let mut stream = UnixStream::connect(at).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            writeln!(
                stream,
                "{}",
                json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
            )
            .unwrap();
            stream.flush().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(!line.is_empty(), "{method} got no answer");
            serde_json::from_str(&line).unwrap()
        };
        let from = core_machine::MachineId(core_base::fingerprint::Id::of(
            core_base::fingerprint::Purpose::new("test.peer"),
            &[b"sender"],
        ));
        let from = serde_json::to_value(from).unwrap();
        let units = json!({"from": from.clone(), "units": ["ab"]});
        let taken = ask(&owner, "give", units.clone());
        assert_eq!(taken["result"]["taken"], 1, "give on the Owner's side: {taken}");
        let _ = given.take();
        let refused = ask(&seats, "give", units);
        assert_eq!(
            refused["error"]["data"]["word"],
            super::NOT_THE_OWNERS_SIDE,
            "give on the seats side: {refused}"
        );
        assert!(given.take().is_empty(), "a seats give handed in units");
        let proof = ask(
            &seats,
            "prove",
            json!({"from": from, "nonce": "aa".repeat(32)}),
        );
        assert_eq!(
            proof["error"]["data"]["word"],
            super::NOT_THE_OWNERS_SIDE,
            "prove on the seats side: {proof}"
        );
        let stopped = ask(&owner, "stop", json!({}));
        assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
        let _ = serving.join();
    }

    // Guards against telling a caller to set a key no declaration admits for its verb.
    #[test]
    fn a_refused_call_tells_no_opening_key_no_declaration_admits_for_the_verb_called() {
        use core_pack_api::{BodyForm, Declaration, VerbDecl, Version};
        let dir = tempfile::tempdir().expect("tempdir");
        let write = Name::new("opening_probe.write");
        let nested = Name::new("opening_probe.nested");
        let mut decl = Declaration::new(Name::new("opening_probe"), Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        let tag = Name::new("opening_probe.tag");
        let out = Name::new("opening_probe.out");
        decl.verbs = vec![
            VerbDecl::read(write.clone(), tag.clone(), out.clone()),
            VerbDecl::read(nested.clone(), tag, out),
        ];
        decl.keys = vec![
            core_setting::KeyDecl::new(
                Name::new("opening_probe.owner_open.write"),
                core_setting::Value::Bool(false),
                core_setting::Value::Bool(false),
                core_setting::CompareRule::FalseIsStricter,
            )
            .at(&[core_setting::PlaceKind::Vault])
            .risky(),
        ];
        let host = crate::Host::open(crate::Opening {
            first_person: "Ann".into(),
            compiled: vec![decl],
            ..crate::Opening::on_this_machine(dir.path().join("data"), dir.path().join("keys"))
        })
        .expect("host opens");
        let refused = |verb: Name| {
            host.call_answer(
                verb,
                core_gate::types::CallAnswer::Refused {
                    refusal: Refusal::new(
                        OPENING_REQUIRED,
                        "An Owner opening is required for opening_probe.owner_open.write.",
                    ),
                    receipt: None,
                },
            )
            .expect_err("refused")
            .2
            .expect("data")
        };
        assert_eq!(
            refused(write)["opening_key"], "opening_probe.owner_open.write",
            "the key the verb's declaration admits"
        );
        assert_eq!(
            refused(nested).get("opening_key"),
            None,
            "a key no declaration admits for this verb"
        );
    }

    // Guards against a seats-side caller reaching the Owner-only sealed-row and pairing methods.
    #[test]
    fn open_sealed_row_and_answer_pairing_are_refused_on_the_seats_side_of_the_door() {
        use serde_json::{Value, json};
        let dir = tempfile::tempdir().expect("tempdir");
        let mut host = crate::Host::open(crate::Opening {
            first_person: "Ann".into(),
            ..crate::Opening::on_this_machine(dir.path().join("data"), dir.path().join("keys"))
        })
        .expect("host opens");
        for method in ["open_sealed_row", "answer_pairing"] {
            let line =
                json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": {}}).to_string();
            let (seats, _) = host.answer_line(&line, super::Side::Seats, None);
            let seats: Value = serde_json::from_str(&seats).expect("seats reply reads");
            assert_eq!(
                seats["error"]["data"]["word"].as_str(),
                Some(super::NOT_THE_OWNERS_SIDE),
                "{method} on the seats side: {seats}"
            );
            let (owners, _) = host.answer_line(&line, super::Side::Owners, None);
            let owners: Value = serde_json::from_str(&owners).expect("owners reply reads");
            assert_eq!(
                owners["error"]["code"], -32602,
                "{method} on the owners side reaches its params: {owners}"
            );
        }
    }

    #[test]
    fn p19_door_ephemeral_presence_lane_and_group_flush_status() {
        use super::{Side, ask, bind};
        use crate::{Host, Opening};
        use core_base::fingerprint::{Id, Purpose};
        use core_gate::commit::{GroupWriteRequest, SubmitOutcome, WriteClass};
        use core_gate::types::{ActHeader, CallId, CommitPlan, Origin, ReceiptEnd};
        use core_pack_api::decls::grant::Holder;
        use core_rows::scope::Moment;
        use core_rows::store::{Batch, Draft, Expected, RowKey};
        use serde_json::{Value, json};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{Duration, Instant};

        struct FakeClock(Arc<AtomicU64>);
        impl core_gate::types::Clock for FakeClock {
            fn now(&self) -> core_gate::types::Times {
                let m = Moment(self.0.load(Ordering::SeqCst));
                core_gate::types::Times {
                    authority: m,
                    recording: m,
                }
            }
        }

        let p = Purpose::new("test.door.p19");
        let clock_ms = Arc::new(AtomicU64::new(10_000));
        let dir = tempfile::tempdir().unwrap();
        let opening = Opening::on_this_machine(dir.path().join("data"), dir.path().join("keys"));
        let mut host = Host::open(Opening {
            first_person: "Ann".into(),
            clock: Arc::new(FakeClock(Arc::clone(&clock_ms))),
            line_raise_allowed: true,
            ..opening
        })
        .unwrap();

        // Enroll this machine's post-quantum pins (ML-DSA-87 + SLH-DSA-SHA2-256s) in the vault's
        // folded state via the canonical `people.enrol_key` verb so strict folded-pin verification
        // succeeds for both hot ML-DSA-87 and archival SLH-DSA-SHA2-256s signatures.
        {
            let machine = core_machine::MachineId(host.gate.machine());
            let machine_pub = host
                .gate
                .folded
                .machine
                .record(&machine)
                .expect("machine record")
                .key;
            let machine_handle = core_secret::KeyHandle(machine_pub.id());
            let vault = host.gate.folded.vault.vault().expect("rooted vault");
            let first = host
                .gate
                .folded
                .people
                .first_person()
                .expect("first person");
            let owner_key = host.gate.signing_key.expect("owner key");
            let owner_pub = host.gate.keystore.public(&owner_key).expect("owner pub");
            let pinned = core_vault::signer_pinned(&host.gate.keystore, &machine_handle, vault)
                .expect("machine PQ pins");
            let pos_msg = core_people::acts::possession_message(
                Some(vault),
                first,
                machine_pub,
                core_people::acts::KeyClass::Device,
            );
            let possession = host
                .gate
                .keystore
                .sign(
                    &machine_handle,
                    core_people::acts::PURPOSE_KEY_POSSESSION,
                    &pos_msg,
                )
                .expect("possession sig");
            let args = core_gate::core_body::part_b::people::EnrolPinnedKeyArgs {
                person: first,
                key: machine_pub,
                class: core_people::acts::KeyClass::Device,
                possession: Some(possession),
                pinned,
            };
            let enrol_call = CallId::of(&[b"p19-door-enroll-machine-pq-pins"]);
            let now = host.clock.now();
            let input = core_pack_api::ActInput {
                args: postcard::to_allocvec(&args).expect("args encode"),
                ..Default::default()
            }
            .encode();
            let call_as_owner = |gate: &mut core_gate::Gate,
                                 call: CallId,
                                 verb: core_base::register::Name,
                                 input: Vec<u8>| {
                let msg = gate.challenge_for(call, now).message();
                let sig = gate
                    .keystore
                    .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                    .expect("caller proof");
                gate.call(
                    core_gate::types::CallReq {
                        call,
                        verb,
                        input,
                        presented: core_people::Presented::Key {
                            key: owner_pub,
                            signature: sig,
                        },
                        for_whom: None,
                        place: core_vault::log::log_place(),
                    },
                    now,
                )
            };
            let first_ans = call_as_owner(
                &mut host.gate,
                enrol_call,
                core_gate::core_body::part_b::people::ENROL_KEY,
                input.clone(),
            );
            let final_ans = match first_ans {
                core_gate::types::CallAnswer::Done { .. } => first_ans,
                core_gate::types::CallAnswer::Held { .. } => {
                    let asks = core_checkin::open_asks(&host.gate.store.snapshot(), first);
                    for (idx, ask) in asks.into_iter().enumerate() {
                        let ans_args = core_gate::core_body::part_b::checkin::AnswerArgs {
                            ask: ask.id,
                            reply: core_checkin::Reply::ApproveOnce,
                            proof: core_checkin::ProofKind::ConfirmByHand,
                            effect: ask.effect,
                        };
                        let ans_input = core_pack_api::ActInput {
                            args: postcard::to_allocvec(&ans_args).expect("answer args encode"),
                            ..Default::default()
                        }
                        .encode();
                        let ans_call = CallId::of(&[
                            b"p19-door-approve-enrol",
                            &(idx as u64).to_le_bytes(),
                        ]);
                        let approved = call_as_owner(
                            &mut host.gate,
                            ans_call,
                            core_gate::core_body::part_b::checkin::ANSWER,
                            ans_input,
                        );
                        assert!(
                            matches!(approved, core_gate::types::CallAnswer::Done { .. }),
                            "approving enrol ask must succeed: {approved:?}"
                        );
                    }
                    call_as_owner(
                        &mut host.gate,
                        enrol_call,
                        core_gate::core_body::part_b::people::ENROL_KEY,
                        input,
                    )
                }
                other => other,
            };
            assert!(
                matches!(final_ans, core_gate::types::CallAnswer::Done { .. }),
                "machine PQ pin enrolment must succeed: {final_ans:?}"
            );
            assert!(
                host.gate.folded.vault.pins_of(&machine_pub).is_some(),
                "folded vault must hold enrolled machine PQ pins"
            );
        }
        host.state_keys_once();

        let rpc = |host: &mut Host, side: Side, method: &str, params: Value| -> Value {
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
            let (reply, stop) = host.answer_line(&line.to_string(), side, None);
            assert!(stop.is_none());
            serde_json::from_str::<Value>(&reply).unwrap()
        };

        // 1. Ephemeral presence/cursor lane: high-volume updates across both sides mutate ZERO Store rows.
        let seq_before = host.gate.seq();
        for i in 0..40u64 {
            let side = if i % 2 == 0 { Side::Owners } else { Side::Seats };
            let resp = rpc(
                &mut host,
                side,
                "presence",
                json!({
                    "action": "update",
                    "room": "room-alpha",
                    "actor": format!("user-{}", i % 4),
                    "cursor": format!("line:{i}:col:{}", i * 3),
                    "state": "typing",
                }),
            );
            assert_eq!(resp["result"]["ephemeral"], true, "{resp}");
            assert_eq!(resp["result"]["store_mutated"], false, "{resp}");
            assert_eq!(resp["result"]["commit"], seq_before, "{resp}");
        }
        assert_eq!(
            host.gate.seq(),
            seq_before,
            "ephemeral presence flood must cause ZERO Store commits"
        );
        let listed = rpc(
            &mut host,
            Side::Seats,
            "presence",
            json!({"action": "list", "room": "room-alpha"}),
        );
        assert_eq!(listed["result"]["active"], 4, "{listed}");
        assert_eq!(listed["result"]["events"], 40, "{listed}");
        assert_eq!(host.gate.seq(), seq_before);

        // 2. Submit compatible batch-eligible page_data writes without blocking on any timer.
        let place = core_gate::open::vault_place();
        let actor = Holder::machine(host.gate.machine());
        let make_req = |tag: u64, times: core_gate::types::Times| -> GroupWriteRequest {
            let key = RowKey::new(
                core_memory::TABLE_ENTITY,
                Id::of(p, &[b"page-key", &tag.to_le_bytes()]).to_stored().to_vec(),
            );
            let payload = format!("page-data-payload-{tag}").into_bytes();
            let draft = Draft::new(key.clone(), core_memory::KIND_CONTACT, place, payload);
            let batch = Batch::new().expect(key, Expected::Absent).put(draft);
            let call = CallId::of(&[b"p19-door-call", &tag.to_le_bytes()]);
            let plan = CommitPlan {
                header: ActHeader {
                    call,
                    verb: Name::new("gate.page_data.put"),
                    actor,
                    for_whom: actor,
                    place,
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch,
                clear: Vec::new(),
                keep_answer: None,
            };
            GroupWriteRequest {
                logical_write_id: Id::of(p, &[b"logical", &tag.to_le_bytes()]),
                request_digest: Id::of(p, &[b"req", &tag.to_le_bytes()]),
                plan,
                write_class: WriteClass::PageData,
                enqueued_at: times,
                payload_commitment: None,
            }
        };

        let t0 = host.clock.now();
        let enqueue_start = Instant::now();
        for tag in 1..=3u64 {
            let outcome = host
                .gate
                .submit_group_write(make_req(tag, t0))
                .expect("eligible page_data write queues cleanly");
            match outcome {
                SubmitOutcome::QueuedProvisional { persisted, .. } => {
                    assert!(
                        !persisted,
                        "provisional queue response must never report persisted=true"
                    );
                }
                other => panic!("expected QueuedProvisional, got {other:?}"),
            }
        }
        assert!(
            enqueue_start.elapsed() < Duration::from_millis(200),
            "enqueue must never block the writer waiting on the 250ms commit window"
        );
        assert_eq!(host.gate.seq(), seq_before, "unflushed volatile writes are not in Store yet");

        // Visible telemetry shows queued state accurately.
        let status_queued = rpc(&mut host, Side::Owners, "group_commit_status", json!({}));
        assert_eq!(status_queued["result"]["queued_entries"], 3, "{status_queued}");
        assert_eq!(status_queued["result"]["group_commits"], 0, "{status_queued}");
        assert_eq!(status_queued["result"]["ephemeral_presence_events"], 40, "{status_queued}");

        // Seats side cannot invoke group_commit_flush; Owner side flushes with CL-4=A barrier.
        let seats_flush = rpc(&mut host, Side::Seats, "group_commit_flush", json!({}));
        assert_eq!(
            seats_flush["error"]["data"]["word"],
            super::NOT_THE_OWNERS_SIDE,
            "{seats_flush}"
        );
        let flushed = rpc(
            &mut host,
            Side::Owners,
            "group_commit_flush",
            json!({"barrier": true}),
        );
        assert_eq!(
            flushed["result"]["flush_reason"],
            "publish_push_release_barrier",
            "{flushed}"
        );
        assert_eq!(flushed["result"]["outcomes"], 3, "{flushed}");
        assert_eq!(flushed["result"]["archival_flushed"], 1, "{flushed}");
        let st = &flushed["result"]["status"];
        assert_eq!(st["queued_entries"], 0, "{st}");
        assert_eq!(st["pending_archival_batches"], 0, "{st}");
        assert_eq!(st["group_commits"], 1, "{st}");
        assert_eq!(st["group_entries"], 3, "{st}");
        assert_eq!(st["group_signatures"], 1, "{st}");
        assert_eq!(st["archival_signatures"], 1, "{st}");
        assert_eq!(st["last_proof_status"], "group_v2_archival_sealed", "{st}");

        // Drain any background startup/feed-cursor upkeep before queuing step 3's writes so
        // WriterFence does not flush them during startup tick upkeep before orderly stop arrives.
        for _ in 0..8 {
            let turn = host.turn(core_gate::tick::TickBudget::default());
            if !turn.tick.more && !host.gate.owes_work() && turn.tick.receipts.is_empty() {
                break;
            }
        }

        // 3. Orderly close on live `serve_on` door loop flushes queued writes immediately without blocking on timer.
        let t1 = host.clock.now();
        for tag in 10..=11u64 {
            let outcome = host
                .gate
                .submit_group_write(make_req(tag, t1))
                .expect("queues before serve_on orderly close");
            assert!(matches!(
                outcome,
                SubmitOutcome::QueuedProvisional { persisted: false, .. }
            ));
        }
        assert_eq!(host.gate.pending_group_writes(), 2);

        let door_path = dir.path().join("door");
        let listener = bind(&door_path).expect("bind test door");
        let door_for_client = door_path.clone();
        let server = std::thread::spawn(move || {
            host.serve_with_prebound_door(&door_path, listener, None)
                .expect("serve_with_prebound_door exits cleanly");
            host
        });

        // Send ephemeral presence over live socket, check status, then send orderly stop.
        let live_pres = ask(
            &door_for_client,
            "presence",
            &json!({"action": "update", "room": "room-beta", "actor": "bob", "cursor": "0:5", "state": "viewing"}),
        )
        .expect("presence over socket");
        assert_eq!(live_pres["result"]["store_mutated"], false, "{live_pres}");

        let stop_start = Instant::now();
        let stopped = ask(&door_for_client, "stop", &json!({})).expect("stop over socket");
        assert!(stopped.get("error").is_none(), "{stopped}");
        let host = server.join().expect("door thread finishes");
        // Real archival signing can be slow in debug builds. Wall time only guards against stalls.
        assert!(
            stop_start.elapsed() < Duration::from_secs(30),
            "orderly close took {:?} (limit: 30s)",
            stop_start.elapsed()
        );

        // The commit window cannot expire while the clock is still at enqueue time.
        assert_eq!(host.clock.now(), t1);
        assert_eq!(host.gate.pending_group_writes(), 0, "orderly close flushed queued batch");
        assert_eq!(
            host.gate.pending_archival_batches(),
            0,
            "orderly close flushed archival SLH-DSA"
        );
        let final_t = host.gate.group_commit_telemetry();
        assert_eq!(final_t.group_commits, 2);
        assert_eq!(final_t.group_entries, 5);
        assert_eq!(final_t.group_signatures, 2);
        assert_eq!(final_t.archival_signatures, 2);
        assert_eq!(
            final_t.last_flush_reason,
            Some(core_gate::commit::FlushReason::OrderlyClose)
        );
        assert_eq!(final_t.ephemeral_presence_events, 41);
        for tag in [1u64, 2, 3, 10, 11] {
            let lid = Id::of(p, &[b"logical", &tag.to_le_bytes()]);
            assert!(
                host.gate.lookup_recovered_slot(&lid).is_some(),
                "logical write {tag} durably recovered after orderly close"
            );
        }
    }
}

fn needs_report_reconcile(verb: &Name) -> bool {
    matches!(
        verb.as_str(),
        "gpu.report.page"
            | "gpu.report.ack"
            | "gpu.report.handover"
            | "gpu.order.status"
            | "gpu.result.read"
            | "setting.set"
            | "scope.remove_from_room"
            | "grant.take_back"
            | "checkin.answer"
    )
}
