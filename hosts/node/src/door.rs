//! The door: a host that stays up behind a Unix socket, and the client side a program uses to call any verb through
//! it (the host's door, run 1, pieces 1a and 1b; run 3, piece 3b: a caller's own key).
//!
//! The socket is `<keys folder>/door`; a client finds it by `ONEIRON_DOOR`. On it, one JSON object per line in the
//! shape of JSON-RPC 2.0 (`{"jsonrpc":"2.0","id":..,"method":..,"params":{..}}`), one answer per line. Its methods:
//!
//! - `status`: the vault, this machine, the commit number and the first person.
//! - `challenge` (`call`: the call's name): the challenge a caller's key signs for that call, and its `message`.
//!   With `calls` (a list of names) in place of `call`: `challenges`, one for each name in their order, in one answer.
//! - `call` (`verb`; `args` as the JSON of the verb's input form (`crate::forms`), or `args_raw` in hex; `stdin`: the
//!   field of `args` the caller filled from its standard input; `place` as the JSON of a place; `call`: the call's name;
//!   `as`: `"this_machine"` or none for the key this machine signs with, else `{key, signature}`, a key's signature
//!   over the challenge of that call): one call through the Gate. A done call gives its output as the JSON of the
//!   verb's output form (`output`) and in hex (`output_raw`), and its receipt; a held one its hold; a refused one is
//!   an error whose `data` is the refusal. Arguments that are not the form are refused at the door
//!   (`host.door_frame`, with the form's name, the field and serde's sentence without the value) and never reach the
//!   Gate. No answer of the door quotes a value a line gave that it could not read ([`crate::forms::unquoted`]).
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
//! - `beat`: the door's heartbeat, answered on the door's own thread beside the host's loop (`{"beat": true}`), so a
//!   slow call never makes the path look silent. The client beats once before each request and beside it while it
//!   waits ([`ask_raw`]; row hole-call-is-told-the-path-is-down): a path that answers no beat for [`SILENT_AFTER`]
//!   ends the request with [`PATH_SILENT`], `not sent` when the request was never written, else `not confirmed`.
//! - `stop`: the host answers, stops serving, and closes the vault.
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
//! may be this machine's key, and only there is `stop` taken. The SEATS' SIDE is a second socket at a path the
//! opener names, for a harness fenced away from the keys folder: a call there is proved by the caller's own key
//! or not carried (`host.door_not_the_owners_side`). The door keeps no session and no table of who may: it fills
//! what the caller presents, and every refusal of a call is the Gate's.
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
use crate::forms::unquoted;
use crate::outside::Given;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, CallId};
use core_gate::types::CallReq;
use core_people::Presented;
use core_rows::scope::Place;
use core_rows::time::{Step, StepHandle, StepObserver};
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use core_vault::{ActBody, SignedAct};
use serde::de;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The variable a client finds the door by.
pub const DOOR_VAR: &str = "ONEIRON_DOOR";

/// The door of the vault whose keystore is `keys`.
pub fn door_in(keys: &Path) -> PathBuf {
    keys.join("door")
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

/// THE STEP PROFILE (row step-profile-of-notes-find-and-create): with this variable present (set to anything) when
/// `run` starts, the host hands the Gate an observer over its steady clock (`core_gate::Ports::steps`), read once at
/// the start; without it, none, and no step reads the clock for a profile. At the start the run log (the host's
/// standard error) says once `host.steps: empty_span_ns=<n>`, what one probe costs here
/// (`core_rows::time::StepObserver::empty_span_ns`). Then, for each ONE `call` on a line of the Owner's side whose verb
/// is one of [`PROFILED_VERBS`], whose body ran for the actor the Gate proved to be the Owner and that was answered
/// done (a repeat answered from its kept receipt runs no body), once its reply was written and flushed and before the
/// next line of that connection is read: `host.steps: <verb> whole=<us> queue=<us> parse=<us> admission=<us>
/// pack_body=<us> memory_reads=<us> commit_prepare=<us> store_build=<us> journal_append=<us> journal_sync=<us>
/// publish=<us> receipt_view=<us> reply=<us> reads=<count>`, the twelve steps of `core_rows::time::Step` and the whole
/// span from the queue's mark to the reply's end, in microseconds. No key, id, place or text. An item of
/// `calls` gets no record. It changes no answer and no receipt: `tools/stopwatch.sh --probes` reads it.
pub const STEP_PROFILE_VAR: &str = "ONEIRON_STEP_PROFILE";

/// The verbs whose calls the step profile records, in this first cut.
pub const PROFILED_VERBS: [&str; 2] = ["notes.find", "notes.create"];

/// The longest the host sleeps between two looks at its door when no work is due.
const LONGEST_SLEEP: Duration = Duration::from_millis(50);

/// The longest the door's loop lets its ticks yield to lines that wait before one tick runs whole again.
const WHOLE_TICK_AT_LEAST: Duration = Duration::from_millis(500);

/// How long the door must have been quiet before the loop's ticks go on with their background work: while lines keep
/// coming, a tick does its markers only and the next line is never answered behind a heard job or a firing.
const DOOR_QUIET: Duration = Duration::from_millis(50);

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

/// The word the Gate answers a call with when the caller's own device must sign an act first.
pub const SIGN_THIS_FIRST: &str = "gate.sign_this_first";

/// The word a client ends a request with when the path to the door went silent under it, or was silent before it
/// (row hole-call-is-told-the-path-is-down): `not sent` when nothing of the request left, `not confirmed: read back
/// before you send again` when it had left. The same call told again under its own name (`call`) is applied once.
pub const PATH_SILENT: &str = "door.path_silent";

/// How long the path to the door may answer no beat before a request through it is told the path is silent. The
/// bound is on the path's silence alone: a slow call on a path that beats is never cut.
pub const SILENT_AFTER: Duration = Duration::from_secs(10);

/// How often the client beats beside a request it waits on, and how often it looks.
const BEAT_EVERY: Duration = Duration::from_secs(2);
const BEAT_LOOK: Duration = Duration::from_millis(250);

/// The door's heartbeat method.
const BEAT: &str = "beat";

/// The side of the door a line came in at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// `<keys>/door`: whoever may read the keys folder, who may lend this machine's key.
    Owners,
    /// The socket the opener named for seats: a caller proves itself with its own key.
    Seats,
}

/// One line that came in at the door, the side it came in at, and where its answer goes.
struct Asked {
    line: String,
    side: Side,
    reply: mpsc::Sender<Answer>,
    /// When the line came in at the door (the loop's clock, `TURN_TRACE_VAR`).
    came: Instant,
    /// The step profile's handle of the line, taken as the door's reader returned it ([`STEP_PROFILE_VAR`]).
    steps: Option<StepHandle>,
}

impl Host {
    /// What other machines hand to this machine's door from now on is kept in `given`, which the path the host was
    /// opened with takes from (`outside::DoorPath::given`). A host that hears nothing at its door refuses a `give`.
    pub fn hear_at_door(&mut self, given: Given) {
        self.given = Some(given);
        self.lend_peer_proof();
    }

    /// The door proves this machine with the key its id is made from (`Gate::peer_signer`), lent again whenever the
    /// machine it proves is no longer this machine's (a copy named by its pairing).
    fn lend_peer_proof(&mut self) {
        if let Some(given) = &self.given
            && given.proves() != Some(core_machine::MachineId(self.gate.machine()))
        {
            given.lend(self.gate.peer_signer());
        }
    }
}

/// The store's write parts since `before` ([`core_store::write_times`]), for the loop's clock: microseconds and counts of
/// the changes built, the records appended with their sync, the moments published and the images written.
fn write_parts(before: [u64; 8]) -> String {
    let now = core_store::write_times();
    let d: Vec<u64> = now.iter().zip(before).map(|(n, b)| n.saturating_sub(b)).collect();
    format!("build={}us/{} append={}us/{} publish={}us/{} image={}us/{}", d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7])
}

/// The tick's steps that took a millisecond or more since `before` ([`core_gate::tick::step_times`]), for the loop's clock.
fn step_parts(before: &[(&'static str, u64)]) -> String {
    core_gate::tick::step_times().iter().zip(before).map(|((name, now), (_, was))| (name, now.saturating_sub(*was))).filter(|(_, us)| *us >= 1000).map(|(name, us)| format!(" {name}={us}us")).collect()
}

/// A stop or a potential profile record holds a token from dispatch until the conversation
/// finishes the line (including any record after the flush) or the write fails.
struct Answer {
    line: String,
    profile: Option<(&'static str, StepHandle)>,
    _written: Option<mpsc::Sender<()>>,
}

impl Asked {
    fn answer(self, line: String, stops: bool, pending: &mpsc::Sender<()>) {
        let profile = self.steps.and_then(|steps| Some((steps.kept()?, steps)));
        let _ = self.reply.send(Answer {
            line,
            _written: (stops || profile.is_some()).then(|| pending.clone()),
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
                let retry = self.handed.values().filter_map(|h| h.next_try(commit)).min();
                self.until(turn.tick.next_wake.into_iter().chain(retry).min()).min(LONGEST_SLEEP)
            }
        };
        wait.min(self.reads_wait_left())
    }

    /// [`Host::serve`], with the seats' side of the door at `seats` when it is named.
    pub fn serve_with_seats(&mut self, door: &Path, seats: Option<&Path>) -> io::Result<()> {
        say_probe_cost(self.steps.as_deref());
        // Before the door opens: what a caller reads at the door is never changed under it by this statement.
        self.state_keys_once();
        // From here a loop serves: a model call is sent beside it, and the door answers while the model works.
        self.serving.store(true, Ordering::SeqCst);
        let _serving = Serving(self.serving.clone());
        let listeners = [Some((door, Side::Owners)), seats.map(|at| (at, Side::Seats))].into_iter().flatten().map(|(at, side)| bind(at).map(|l| (at.to_path_buf(), l, side))).collect::<io::Result<Vec<_>>>()?;
        let stopped = Arc::new(AtomicBool::new(false));
        // Raised by a conversation when it hands the loop a line, lowered by the loop before it looks for lines: a turn's
        // tick that sees it raised leaves its background work for the next turn (row m3-write-cost-flat-in-a-big-store).
        let waiting = Arc::new(AtomicBool::new(false));
        let (send, asked) = mpsc::channel::<Asked>();
        let mut accepting = Vec::new();
        for (at, listener, side) in listeners {
            let (send, stopped, given, waiting) = (send.clone(), stopped.clone(), (side == Side::Owners).then(|| self.given.clone()).flatten(), waiting.clone());
            let steps = self.steps_at(side);
            let accepts = move || accept(listener, side, send, stopped, given, waiting, steps);
            accepting.push((at, std::thread::spawn(accepts)));
        }
        drop(send);
        let budget = TickBudget::default();
        let trace = std::env::var_os(TURN_TRACE_VAR).is_some();
        if trace {
            // The store's image writes in the same trace (`store.image: ...`), beside the loop's turns.
            core_store::trace_images(true);
        }
        let (pending, written) = mpsc::channel();
        let mut stop = false;
        let mut quiet = crate::heap::Quiet::default();
        // The last turn whose tick no line cut short: a tick yields to the door only while one ran whole within
        // WHOLE_TICK_AT_LEAST, so that a door that is never quiet still leaves the background work its turns.
        let mut whole_at = Instant::now();
        // When the last line was answered: within DOOR_QUIET of it a tick runs as if a line waited.
        let mut line_at: Option<Instant> = None;
        // Set once a tick leaves nothing more and the Gate owes no work: until then every tick runs whole, a line that
        // comes is answered between two ticks, and the work the start owed is done before a line sees the commit.
        let mut started = false;
        while !stop {
            let began = Instant::now();
            let parts_before = core_store::write_times();
            let steps_before = core_gate::tick::step_times();
            let yields = started && whole_at.elapsed() < WHOLE_TICK_AT_LEAST;
            let quiet_since = line_at.filter(|at| yields && at.elapsed() < DOOR_QUIET);
            if quiet_since.is_some() {
                waiting.store(true, Ordering::SeqCst);
            }
            self.gate.yield_to_door(yields.then(|| waiting.clone()));
            let turn = self.turn_yielding(budget, || yields && waiting.load(Ordering::SeqCst));
            if !yields || !waiting.load(Ordering::SeqCst) {
                whole_at = Instant::now();
            }
            started = started || (!turn.tick.more && !self.gate.owes_work());
            let kept = Instant::now();
            self.state_keys_once();
            self.lend_peer_proof();
            quiet.after_turn(self.gate.seq());
            if trace {
                let [came_in, ticked, went_out] = turn.took.map(|took| took.as_millis());
                eprintln!("host.turn: {} {} in={came_in} tick={ticked} out={went_out} keys={} {} took={}us{}", unix_ms(), began.elapsed().as_millis(), kept.elapsed().as_millis(), write_parts(parts_before), began.elapsed().as_micros(), step_parts(&steps_before));
            }
            // A machine the path did not reach is said once per try, with the path's word (its next try waits out a pause).
            for (machine, refusal) in turn.sent.iter().filter_map(|(machine, sent)| sent.as_ref().err().map(|refusal| (machine, refusal))) {
                eprintln!("host.path: the machine {} was not reached: {}: {}", machine.0.to_hex(), refusal.word.as_str(), refusal.why);
            }
            let wait = self.wait_after_turn(quiet_since, &turn);
            waiting.store(false, Ordering::SeqCst);
            let mut next = match asked.recv_timeout(wait) {
                Ok(one) => Some(one),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            while let Some(one) = next {
                // The step profile: the loop takes the line up, and the line's parse begins.
                Step::Parse.begins(one.steps.as_ref());
                let before = core_store::rows_read();
                let answering = Instant::now();
                let parts_before = core_store::write_times();
                let (answer, stops) = self.answer_line(&one.line, one.side, one.steps.as_ref());
                let rows = core_store::rows_read().saturating_sub(before);
                DOOR_ROWS_READ.fetch_add(rows, Ordering::Relaxed);
                if trace {
                    let (method, verb) = method_and_verb(&one.line);
                    eprintln!("host.line: {} {} {} {method} {verb} {} took={}us waited={}us rows={rows}", unix_ms(), answering.elapsed().as_millis(), answering.duration_since(one.came).as_millis(), write_parts(parts_before), answering.elapsed().as_micros(), answering.duration_since(one.came).as_micros());
                    // Row m3-hook-reads-flat-with-the-companies: each line's rows read, `host.linerows: <method> <verb> <rows>`.
                    eprintln!("host.linerows: {method} {verb} {rows}");
                }
                one.answer(answer, stops, &pending);
                if stops {
                    stop = true;
                    break;
                }
                line_at = Some(Instant::now());
                waiting.store(false, Ordering::SeqCst);
                // Between two lines: the commits of the plain reads that wait are written once the oldest reached
                // its bound (a write that fails stops the Store: every later commit is refused with its word).
                let _ = self.gate.drain_waiting_if_due();
                // Even a continuously nonempty queue must give peers their full turn.
                next = (whole_at.elapsed() < WHOLE_TICK_AT_LEAST)
                    .then(|| asked.try_recv().ok())
                    .flatten();
            }
        }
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
        stopped.store(true, Ordering::SeqCst);
        for (at, thread) in accepting {
            // The acceptor waits in `accept`: one knock lets it see the stop.
            let _ = UnixStream::connect(&at);
            let _ = thread.join();
            // The host removes the socket it bound, and nothing that came to stand at the path since.
            if std::fs::symlink_metadata(&at).is_ok_and(|found| found.file_type().is_socket()) {
                let _ = std::fs::remove_file(&at);
            }
        }
        Ok(())
    }

    /// The answer to one line, and whether it stops the host. `steps`: the line's handle under the step profile.
    fn answer_line(
        &mut self,
        line: &str,
        side: Side,
        steps: Option<&StepHandle>,
    ) -> (String, bool) {
        let request: Request = match serde_json::from_str(line) {
            Ok(request) => request,
            Err(e) => return (error(Value::Null, -32700, &format!("the line is no request: {}", unquoted_text(&e, line)), None), false),
        };
        let id = request.id.unwrap_or(Value::Null);
        let params: Params = match request.params.as_deref().map(|raw| serde_json::from_str(raw.get())).transpose() {
            Ok(params) => params.unwrap_or_default(),
            Err(e) => return (error(id, -32602, &format!("the params do not read: {}", unquoted_text(&e, request.params.as_deref().map_or("", RawValue::get))), None), false),
        };
        let Some(method) = request.method else {
            return (error(id, -32600, "the request names no method", None), false);
        };
        let answered = match method.as_str() {
            "status" => Ok(self.door_status()),
            // The store's own count of the rows its reads handed out while this host answered lines at its door (its
            // own turns between two lines not counted): what a read costs, measured as the difference around it
            // (tools/m2/room_read_flat.sh), never by a clock.
            "rows_read" => Ok(json!({"rows_read": DOOR_ROWS_READ.load(Ordering::Relaxed)})),
            "challenge" => self.door_challenge(&params),
            "arrived" => self.door_arrived(&params, side),
            "linked" => Ok(self.door_linked()),
            "call" => self.door_call_stepped(params, side, steps),
            "calls" => self.door_calls(&params, side),
            "acts_to_sign" => self.door_acts_to_sign(&params),
            "hand_signed_acts" => self.door_hand_signed_acts(params),
            "answer_pairing" if side == Side::Owners => self.door_answer_pairing(&params),
            "seal_row" if side == Side::Owners => self.door_seal_row(&params),
            "open_sealed_row" if side == Side::Owners => self.door_open_sealed_row(&params),
            "seal_row" | "open_sealed_row" => Err(not_the_owners_side("seal_row and open_sealed_row are taken on the Owner's side of the door alone")),
            "give" if side == Side::Owners => Err((-32001, "this host hears no other machine at its door: it was opened with no path door to door".into(), None)),
            "prove" if side == Side::Owners => Err((-32001, "this host hears no other machine at its door: it proves no machine to one".into(), None)),
            "answer_pairing" | "give" | "prove" => Err(not_the_owners_side("answer_pairing, give and prove are taken on the Owner's side of the door alone")),
            "stop" if side == Side::Owners => return self.door_stop(id),
            "stop" => Err(not_the_owners_side("stop is taken on the Owner's side of the door alone")),
            other => Err((-32601, format!("no method {other} at the door"), None)),
        };
        match answered {
            Ok(value) => (result(id, value), false),
            Err((code, message, data)) => (error(id, code, &message, data), false),
        }
    }

    /// The Owner's `stop`: the commits of the plain reads that wait are written before the answer. When that write
    /// fails, `stop` is answered with the refusal, never as done, and the door stops all the same.
    fn door_stop(&mut self, id: Value) -> (String, bool) {
        match self.gate.drain_waiting() {
            Ok(()) => (result(id, json!({"stopping": true, "commit": self.gate.seq()})), true),
            Err(refusal) => {
                let (code, message, data) = refused(refusal);
                (error(id, code, &message, data), true)
            }
        }
    }

    fn door_status(&self) -> Value {
        // One open report: each is a walk of the vault's tables.
        let report = self.gate.open_report().ok();
        let (heap_live, heap_peak) = crate::heap::live_and_peak();
        json!({
            "vault": report.as_ref().and_then(|r| r.vault.as_ref()).map(|v| v.0.to_hex()),
            "machine": self.gate.machine().to_hex(),
            "commit": self.gate.seq(),
            // The journal's bytes this process appended, by kind (row m3-an-act-is-small-in-the-vault): [kind, steps, bytes].
            "journal_by_kind": core_store::journal_bytes_by_kind().into_iter().map(|(k, n, b)| json!([k, n, b])).collect::<Vec<Value>>(),
            // What the store holds in memory by holder, and the heap as the program's allocator counts it (row
            // m3-an-act-is-small-in-memory): [holder, entries, bytes, spare capacity among them].
            "held_by_holder": self.gate.held_by_holder().into_iter().map(|(h, n, b, s)| json!([h, n, b, s])).collect::<Vec<Value>>(),
            "heap": {"live": heap_live, "peak": heap_peak},
            "first_person": self.gate.first_person().map(|p| serde_json::to_value(p).unwrap_or(Value::Null)),
            "joined": report.as_ref().is_some_and(|r| r.joined),
            "rooted": report.as_ref().is_some_and(|r| r.rooted),
            "packs_changed": self.gate.changed_packs().iter().map(|c| json!({
                "pack": c.pack.as_str(),
                "in_force": c.in_force.to_string(),
                "linked": c.linked.to_string(),
                "asks": serde_json::to_value(&c.asks).unwrap_or(Value::Null),
                "act": core_pack::verbs::ACCEPT_UPGRADE.as_str(),
            })).collect::<Vec<Value>>(),
        })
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
    fn door_arrived(&mut self, params: &Params, side: Side) -> Result<Value, (i64, String, Option<Value>)> {
        let asked = params
            .room
            .as_deref()
            .and_then(core_base::hex::decode_vec_any_case)
            .and_then(|room| Id::from_stored(&room))
            .ok_or_else(|| (-32602, "`room` of arrived is a room's id in hex".to_string(), None))?;
        let mut told = Vec::new();
        for one in params.calls.iter().flatten() {
            let one: Told = serde_json::from_str(one.get()).map_err(|_| (-32602, "`calls` of arrived is a list of a call's name and its proof (`call`, `as`)".to_string(), None))?;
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
                let reads_room = keys.is_empty() || told.is_empty() || {
                    let args = json!({"room": asked.to_hex(), "after": null, "rows": 1, "order": "NewestFirst"});
                    self.read_as(params, side, proofs.next(), READ_ROOM, &args)
                        .is_some_and(|read| read.pointer("/output/head").is_some_and(|h| !h.is_null()) || read.pointer("/output/turns").and_then(Value::as_array).is_some_and(|t| !t.is_empty()))
                };
                let proofs: Vec<&Told> = proofs.collect();
                if !reads_room {
                    json!({"commit": last, "kept": true, "turns": []})
                } else if !told.is_empty() && proofs.len() < keys.len() {
                    json!({"commit": last, "kept": false, "turns": []})
                } else {
                    let ids: Vec<Id> = keys.iter().filter_map(|key| Id::from_stored(key.key.get(room.len()..)?)).collect();
                    let mut turns = Vec::new();
                    for (i, turn) in ids.iter().enumerate() {
                        let proof = proofs.get(i).copied();
                        if proof.is_none() && side == Side::Seats {
                            break;
                        }
                        let args = json!({"room": asked.to_hex(), "turn": turn.to_hex()});
                        if self.read_as(params, side, proof, READ_TURN, &args).is_some_and(|read| read.pointer("/output/turn").is_some_and(|t| !t.is_null())) {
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
    fn read_as(&mut self, params: &Params, side: Side, proof: Option<&Told>, verb: &str, args: &Value) -> Option<Value> {
        let one = Params {
            verb: Some(verb.to_string()),
            args: RawValue::from_string(args.to_string()).ok(),
            place: params.place.clone(),
            call: proof.and_then(|p| p.call.clone()),
            as_: proof.and_then(|p| p.as_.clone()),
            ..Params::default()
        };
        self.door_call(one, side).ok()
    }

    fn door_linked(&self) -> Value {
        let packs: Vec<Value> = self
            .linked
            .iter()
            .map(|d| json!({"name": d.name.as_str(), "version": d.version.to_string(), "declaration_raw": core_base::hex::encode(&d.encode())}))
            .collect();
        json!({"packs": packs})
    }

    fn door_answer_pairing(&mut self, params: &Params) -> Result<Value, (i64, String, Option<Value>)> {
        let bad = |message: String| (-32602, message, None);
        let offer: core_machine::pairing::ChallengeBoundPin = match (&params.offer_raw, &params.offer) {
            (Some(text), _) => {
                let bytes = core_base::hex::decode_vec_any_case(text).ok_or_else(|| bad("offer_raw is not hex".into()))?;
                postcard::from_bytes(&bytes).map_err(|e| bad(format!("offer_raw is no offer: {e}")))?
            }
            (None, Some(offer)) => serde_json::from_value(offer.clone()).map_err(|e| bad(format!("the offer does not read: {}", unquoted(&e.to_string(), offer))))?,
            (None, None) => return Err(bad("answer_pairing names no offer".into())),
        };
        match self.answer_pairing(&offer) {
            Ok(answer) => Ok(json!({
                "answer": "done",
                "machine": self.gate.machine().to_hex(),
                "output": serde_json::to_value(&answer).unwrap_or(Value::Null),
                "output_raw": core_base::hex::encode(&postcard::to_allocvec(&answer).unwrap_or_default()),
            })),
            Err(refusal) => Err((1, refusal.to_string(), Some(json!({"word": refusal.word.as_str(), "why": refusal.why})))),
        }
    }

    fn door_seal_row(&mut self, params: &Params) -> Result<Value, (i64, String, Option<Value>)> {
        let key = row_key_of(params)?;
        let text = params.machine.as_deref().ok_or_else(|| (-32602, "seal_row names no machine".to_string(), None))?;
        let machine = core_base::hex::decode_vec_any_case(text).and_then(|bytes| Id::from_stored(&bytes)).map(core_machine::MachineId).ok_or_else(|| (-32602, "the machine is no machine id in hex".to_string(), None))?;
        let (sealed, registration) = self.gate.seal_row_for(&machine, &key, self.clock.now()).map_err(refused)?;
        Ok(json!({
            "row": serde_json::to_value(&key).unwrap_or(Value::Null),
            "machine": machine.0.to_hex(),
            "sealed": core_base::hex::encode(sealed.as_bytes()),
            "capsule": registration.capsule.to_hex(),
            "epoch": registration.epoch,
        }))
    }

    fn door_open_sealed_row(&mut self, params: &Params) -> Result<Value, (i64, String, Option<Value>)> {
        let key = row_key_of(params)?;
        let text = params.sealed.as_deref().ok_or_else(|| (-32602, "open_sealed_row names no sealed capsule".to_string(), None))?;
        let sealed = core_base::hex::decode_vec_any_case(text).and_then(core_secret::Envelope::from_bytes).ok_or_else(|| (-32602, "sealed is no capsule in hex".to_string(), None))?;
        let row = self.gate.open_sealed_row(&key, &sealed, self.clock.now()).map_err(refused)?;
        let mut opened = serde_json::to_value(&row).unwrap_or(Value::Null);
        match self.forms.open_body(&row.kind, &row.body) {
            Some(open) => opened["body"] = open,
            // A kind with no open form here: its bytes as text too, so that the words a body holds read.
            None => opened["body_text"] = Value::String(String::from_utf8_lossy(&row.body).into_owned()),
        }
        Ok(json!({"row": serde_json::to_value(&key).unwrap_or(Value::Null), "machine": self.gate.machine().to_hex(), "opened": opened}))
    }

    fn door_challenge(&mut self, params: &Params) -> Result<Value, (i64, String, Option<Value>)> {
        let Some(names) = &params.calls else { return Ok(self.challenge_of(call_id(params))) };
        let mut challenges = Vec::new();
        for name in names {
            let name: String = serde_json::from_str(name.get()).map_err(|_| (-32602, "`calls` of a challenge is a list of the calls' names".to_string(), None))?;
            challenges.push(self.challenge_of(CallId::of(&[name.as_bytes()])));
        }
        Ok(json!({"challenges": challenges}))
    }

    fn challenge_of(&mut self, call: CallId) -> Value {
        let challenge = self.challenge(call);
        json!({
            "call": serde_json::to_value(call).unwrap_or(Value::Null),
            "message": core_base::hex::encode(&challenge.message()),
            "challenge": serde_json::to_value(challenge).unwrap_or(Value::Null),
        })
    }

    /// Each item of `calls` told as one `call`, in their order: what each was answered.
    fn door_calls(
        &mut self,
        params: &Params,
        side: Side,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let mut answers = Vec::new();
        let trace = std::env::var_os(TURN_TRACE_VAR).is_some();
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
        let mut rest = params.calls.as_deref().unwrap_or_default();
        while let Some((one, tail)) = rest.split_first() {
            let began = Instant::now();
            let before = core_store::rows_read();
            let reads: Vec<_> = rest
                .iter()
                .take(core_gate::Gate::MAX_RECALL_READS)
                .take_while(|_| !tail.is_empty())
                .map_while(|raw| {
                    let p = serde_json::from_str::<Params>(raw.get()).ok()?;
                    p.call.as_ref()?;
                    let (call, verb, input, place, presented) = self.call_parts(p, side).ok()?;
                    self.gate.recall_read(&verb).then_some(CallReq {
                        call,
                        verb,
                        input,
                        place,
                        presented: presented?,
                        for_whom: None,
                    })
                })
                .collect();
            if reads.len() > 1 && let Some(done) = self.recall_reads(&reads, &span) {
                rest = &rest[done.len()..];
                for (req, answer) in reads.into_iter().zip(done) {
                    trace_call(began, before, req.verb.as_str());
                    answers.push(wrap(self.call_answer(req.verb, answer)));
                }
                continue;
            }
            rest = tail;
            let answered = match serde_json::from_str::<Params>(one.get()) {
                Ok(one) => {
                    let verb = trace.then(|| one.verb.clone().unwrap_or_else(|| "-".into()));
                    let answered = self.door_call(one, side);
                    if let Some(verb) = verb {
                        trace_call(began, before, &verb);
                    }
                    answered
                }
                Err(e) => Err((
                    -32602,
                    format!("the params do not read: {}", unquoted_text(&e, one.get())),
                    None,
                )),
            };
            answers.push(wrap(answered));
        }
        // THE ARRIVED IN THE SAME LINE (row hole-hook-start-time-red-on-head): a hook's start asks what came into its
        // room after its calls, in their line, so the start is three lines at the door.
        let answers = Value::Array(answers);
        let Some(arrived) = &params.arrived else {
            return Ok(object([("answers", answers)]));
        };
        let arrived = match serde_json::from_str::<Params>(arrived.get()) {
            Ok(one) => self.door_arrived(&one, side),
            Err(e) => Err((-32602, format!("the params of arrived do not read: {}", unquoted_text(&e, arrived.get())), None)),
        };
        let arrived = match arrived {
            Ok(value) => object([("result", value)]),
            Err((code, message, data)) => json!({"error": {"code": code, "message": message, "data": data}}),
        };
        Ok(object([("answers", answers), ("arrived", arrived)]))
    }

    /// The frames of a call, for the key that proves it is theirs: `as` is read as `call` reads it. With no key
    /// presented (none, or this machine's), nothing is read: the frames are never this machine's key's to sign.
    fn door_acts_to_sign(&mut self, params: &Params) -> Result<Value, (i64, String, Option<Value>)> {
        let acts = match presented_of(params)? {
            Some(presented) => self.acts_to_sign(call_id(params), &presented),
            None => Vec::new(),
        };
        let raw: Vec<String> = acts.iter().map(|act| core_base::hex::encode(&postcard::to_allocvec(act).expect("an act body encodes"))).collect();
        Ok(json!({"acts": serde_json::to_value(&acts).unwrap_or(Value::Null), "acts_raw": raw}))
    }

    fn door_hand_signed_acts(&mut self, params: Params) -> Result<Value, (i64, String, Option<Value>)> {
        let call = call_id(&params);
        let mut acts = Vec::new();
        for text in params.acts_raw.unwrap_or_default() {
            let bytes = core_base::hex::decode_vec_any_case(&text).ok_or_else(|| (-32602, "a signed act is not hex".to_string(), None))?;
            acts.push(postcard::from_bytes::<SignedAct>(&bytes).map_err(|e| (-32602, format!("a signed act does not read: {e}"), None))?);
        }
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
    /// when the verb is one of [`PROFILED_VERBS`] and the answer is done. Whether its body ran for the proved Owner is
    /// the Gate's marks' to say.
    fn door_call_stepped(
        &mut self,
        params: Params,
        side: Side,
        steps: Option<&StepHandle>,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let (Some(steps), Some(observer)) = (steps, self.steps.clone()) else {
            return self.door_call(params, side);
        };
        let verb = params.verb.as_deref();
        let verb = PROFILED_VERBS.into_iter().find(|profiled| Some(*profiled) == verb);
        observer.arm(steps.clone());
        let answered = self.door_call(params, side);
        // A call refused at the door never entered the Gate: its handle is taken back here.
        let _ = observer.take_armed();
        if let (Some(verb), Ok(value)) = (verb, &answered)
            && value.get("answer").and_then(Value::as_str) == Some("done")
        {
            steps.keep(verb);
        }
        answered
    }

    fn call_parts(
        &self,
        params: Params,
        side: Side,
    ) -> Result<(CallId, Name, Vec<u8>, Place, Option<Presented>), (i64, String, Option<Value>)> {
        let bad = |message: String| (-32602, message, None);
        let presented = presented_of(&params)?;
        if presented.is_none() && side == Side::Seats {
            return Err(not_the_owners_side("the seats' side of the door never lends this machine's key: a call here is proved by the caller's own key (`as`)"));
        }
        let call = call_id(&params);
        let verb = params.verb.ok_or_else(|| bad("the call names no verb".into()))?;
        let verb = Name::parse(&verb).map_err(|e| bad(format!("the verb {verb} is no name: {e:?}")))?;
        let args = match (params.args_raw, params.args) {
            (Some(text), _) => core_base::hex::decode_vec_any_case(&text).ok_or_else(|| bad("args_raw is not hex".into()))?,
            (None, Some(args)) => match self.forms.args(&verb, args.get(), params.stdin.as_deref()) {
                Some(Ok(bytes)) => bytes,
                Some(Err(not)) => return Err(not_the_form(&not)),
                None => plain_bytes(args.get()).map_err(bad)?,
            },
            (None, None) => Vec::new(),
        };
        let place = match params.place {
            Some(place) if !place.is_null() => serde_json::from_value::<Place>(place.clone()).map_err(|e| bad(format!("the place does not read: {}", unquoted(&e.to_string(), &place))))?,
            _ => core_vault::log::log_place(),
        };
        let frame_place = self.place_from_input.contains(&verb).then_some(place);
        let input = core_pack_api::ActInput { place: frame_place, args, ..core_pack_api::ActInput::default() }.encode();
        Ok((call, verb, input, place, presented))
    }

    fn door_call(
        &mut self,
        params: Params,
        side: Side,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let (call, verb, input, place, presented) = self.call_parts(params, side)?;
        let called = verb.clone();
        let answer = match presented {
            Some(presented) => self.call(CallReq { call, verb, input, presented, for_whom: None, place }),
            None => match self.call_with_this_machines_key(call, verb, input, place) {
                Some(answer) => answer,
                None => return Err((-32001, "this machine keeps no key it signs with".into(), None)),
            },
        };
        self.call_answer(called, answer)
    }

    fn call_answer(
        &self,
        called: Name,
        answer: CallAnswer,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        match answer {
            CallAnswer::Done { output, receipt } => Ok(object([
                ("answer", "done".into()),
                ("output", self.forms.output(&called, &output).unwrap_or(Value::Null)),
                ("output_raw", core_base::hex::encode(&output).into()),
                ("receipt", serde_json::to_value(receipt).unwrap_or(Value::Null)),
            ])),
            CallAnswer::Held { held, receipt } => Ok(json!({
                "answer": "held",
                "held": serde_json::to_value(held).unwrap_or(Value::Null),
                "receipt": serde_json::to_value(receipt).unwrap_or(Value::Null),
            })),
            CallAnswer::Refused { refusal, receipt } => Err((
                1,
                refusal.to_string(),
                Some(json!({"word": refusal.word.as_str(), "why": refusal.why, "receipt": receipt.map(|r| serde_json::to_value(r).unwrap_or(Value::Null))})),
            )),
        }
    }
}

/// One request at the door.
#[derive(serde::Deserialize)]
struct Request {
    id: Option<Value>,
    method: Option<String>,
    params: Option<Box<RawValue>>,
}

/// The params of every method; each reads the ones it needs.
#[derive(serde::Deserialize, Default)]
struct Params {
    verb: Option<String>,
    args: Option<Box<RawValue>>,
    args_raw: Option<String>,
    place: Option<Value>,
    call: Option<String>,
    /// `challenge`: the names of several calls; `calls`: the params of several calls.
    calls: Option<Vec<Box<RawValue>>>,
    #[serde(rename = "as")]
    as_: Option<Value>,
    acts_raw: Option<Vec<String>>,
    offer: Option<Value>,
    offer_raw: Option<String>,
    /// The field of `args` the caller filled from its standard input, as a text.
    stdin: Option<String>,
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
            let caller: Caller = serde_json::from_value(caller.clone())
                .map_err(|e| (-32602, format!("`as` is neither \"this_machine\" nor a key and its signature: {}", unquoted(&e.to_string(), caller)), None))?;
            Ok(Some(match caller.second {
                // The recovery kit: its authority key and its second key both signed the challenge (People's proof).
                Some(second) => Presented::Kit { key: caller.key, signature: caller.signature, second },
                None => Presented::Key { key: caller.key, signature: caller.signature },
            }))
        }
    }
}

/// The row's key a line names.
fn row_key_of(params: &Params) -> Result<core_rows::store::RowKey, (i64, String, Option<Value>)> {
    let row = params.row.clone().ok_or_else(|| (-32602, "the line names no row".to_string(), None))?;
    serde_json::from_value(row.clone()).map_err(|e| (-32602, format!("the row is no row's key: {}", unquoted(&e.to_string(), &row)), None))
}

/// Serde's sentence for a `text` that does not read, without a word of what the text's fields hold.
fn unquoted_text(e: &serde_json::Error, text: &str) -> String {
    unquoted(&e.to_string(), &serde_json::from_str(text).unwrap_or(Value::Null))
}

/// The Gate's refusal, as the door gives every refusal: the word and the why in `data`.
fn refused(refusal: core_base::register::Refusal) -> (i64, String, Option<Value>) {
    (1, refusal.to_string(), Some(json!({"word": refusal.word.as_str(), "why": refusal.why})))
}

/// A caller proved by its own key: the key, and its signature over the challenge of the call. With `second`, the caller
/// is a recovery kit: `key` is its authority key, and `second` the kit's second key's signature over the same challenge.
#[derive(serde::Serialize, serde::Deserialize)]
struct Caller {
    key: PublicKey,
    signature: Signature,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    second: Option<Signature>,
}

/// The carriage's refusal of a call the seats' side does not take: nothing reaches the Gate.
fn not_the_owners_side(why: &str) -> (i64, String, Option<Value>) {
    (1, format!("{NOT_THE_OWNERS_SIDE}: {why}"), Some(json!({"word": NOT_THE_OWNERS_SIDE, "why": why})))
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
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{what} is in the way of the door at {}: it is no door of a host, so it stays as it is; move it away and start again", at.display())));
        }
        if UnixStream::connect(at).is_ok() {
            return Err(io::Error::new(io::ErrorKind::AddrInUse, format!("a host already serves the door {}", at.display())));
        }
        std::fs::remove_file(at)?;
    }
    UnixListener::bind(at)
}

pub(super) fn tracing() -> bool {
    std::env::var_os(TURN_TRACE_VAR).is_some()
}

pub(super) fn trace_commit(event: &str, peer: core_machine::MachineId, at: u64) {
    if tracing() {
        eprintln!("host.{event}: {} {} at={at}", unix_ms(), peer.0.to_hex());
    }
}

pub(super) fn trace_sent(peer: core_machine::MachineId, units: usize, took: Duration) {
    if std::env::var_os(TURN_TRACE_VAR).is_some() {
        let out = took.as_millis();
        eprintln!("host.sent: {} {} units={units} out={out}", unix_ms(), peer.0.to_hex());
    }
}

/// Now, in milliseconds since 1970 (the trace's clock, which a check compares with its own).
fn unix_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis())
}

/// A line's method and, for a `call`, its verb (for `calls`, the verbs of its calls joined by `+`), as the trace says them.
fn method_and_verb(line: &str) -> (String, String) {
    let Ok(request) = serde_json::from_str::<Value>(line) else { return ("-".into(), "-".into()) };
    let method = request["method"].as_str().unwrap_or("-").to_string();
    let verb_of = |params: &Value| params["verb"].as_str().map(str::to_string);
    let verb = match &request["params"] {
        Value::Object(_) if method == "calls" => request["params"]["calls"].as_array().map(|calls| {
            calls.iter().filter_map(|call| verb_of(call).or_else(|| call.as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()).and_then(|call| verb_of(&call)))).collect::<Vec<_>>().join("+")
        }),
        params => verb_of(params),
    };
    (method, verb.filter(|verb| !verb.is_empty()).unwrap_or_else(|| "-".into()))
}

/// The call's id: from its name when the caller gives one, else fresh.
fn call_id(params: &Params) -> CallId {
    match params.call.as_deref() {
        Some(name) => CallId::of(&[name.as_bytes()]),
        None => CallId::of(&[&fresh_bytes()]),
    }
}

fn fresh_bytes() -> [u8; 32] {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).expect("this machine's random numbers");
    bytes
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

/// Takes every connection to the door, each on a thread of its own that hands its lines to the host's loop.
fn accept(
    listener: UnixListener,
    side: Side,
    send: mpsc::Sender<Asked>,
    stopped: Arc<AtomicBool>,
    given: Option<Given>,
    waiting: Arc<AtomicBool>,
    steps: Option<Arc<StepObserver>>,
) {
    for stream in listener.incoming() {
        if stopped.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else { continue };
        let (send, given, waiting) = (send.clone(), given.clone(), waiting.clone());
        let steps = steps.clone();
        let accepted = unix_ms();
        std::thread::spawn(move || converse(stream, side, send, given, waiting, accepted, steps));
    }
}

/// A connection as the door's log names it: its number, and the actor its first answer named.
struct Connection {
    number: u64,
    actor: String,
    lines: u64,
}

/// The receipt of a call as the door's log reads it from the answer: its actor and whether it wrote.
#[derive(serde::Deserialize)]
struct HeardReceipt {
    actor: Option<HeardHolder>,
    #[serde(default)]
    changed: Vec<de::IgnoredAny>,
    #[serde(default)]
    acts: Vec<de::IgnoredAny>,
}

#[derive(serde::Deserialize)]
struct HeardHolder {
    id: String,
    kind: String,
}

#[derive(serde::Deserialize)]
struct Heard<'a> {
    #[serde(borrow)]
    result: Option<&'a RawValue>,
    #[serde(borrow)]
    error: Option<&'a RawValue>,
}

#[derive(serde::Deserialize)]
struct HeardResult<'a> {
    receipt: Option<HeardReceipt>,
    #[serde(borrow)]
    answers: Option<Vec<&'a RawValue>>,
}

#[derive(serde::Deserialize)]
struct HeardError<'a> {
    #[serde(borrow)]
    data: Option<&'a RawValue>,
}

#[derive(serde::Deserialize)]
struct HeardData {
    receipt: Option<HeardReceipt>,
}

impl HeardReceipt {
    fn did(&self) -> &'static str {
        if self.changed.is_empty() && self.acts.is_empty() { "read" } else { "act" }
    }
    fn actor(&self) -> String {
        self.actor.as_ref().map_or_else(|| "-".into(), |actor| format!("{} {}", actor.kind.to_lowercase(), actor.id))
    }
}

/// The receipt one answer (`{"result": ..}` or `{"error": ..}`) carries, when it carries one.
fn receipt_in(answer: &str) -> Option<HeardReceipt> {
    let heard: Heard = serde_json::from_str(answer).ok()?;
    match heard.result {
        Some(result) => serde_json::from_str::<HeardResult>(result.get()).ok()?.receipt,
        None => serde_json::from_str::<HeardData>(serde_json::from_str::<HeardError>(heard.error?.get()).ok()?.data?.get()).ok()?.receipt,
    }
}

/// The receipts of a `calls` answer, one for each call in its order; of any other answer, its one.
fn receipts_in(answer: &str, method: &str) -> Vec<Option<HeardReceipt>> {
    let answers = (method == "calls")
        .then(|| serde_json::from_str::<Heard>(answer).ok()?.result.and_then(|result| serde_json::from_str::<HeardResult>(result.get()).ok()?.answers))
        .flatten();
    match answers {
        Some(answers) => answers.iter().map(|one| receipt_in(one.get())).collect(),
        None => vec![receipt_in(answer)],
    }
}

/// A line's method and the verb of each of its calls (one for `call`, each for `calls`, `-` for none), for the door's log.
fn method_and_verbs(line: &str) -> (String, Vec<String>) {
    let Ok(request) = serde_json::from_str::<Value>(line) else { return ("-".into(), vec!["-".into()]) };
    // A name as the log says it: one word of at most NAME_MOST bytes, else `-` (the log never carries what a line wrote).
    let named = |text: Option<&str>| text.filter(|text| !text.is_empty() && text.len() <= NAME_MOST && !text.contains(|c: char| c.is_whitespace() || c.is_control())).unwrap_or("-").to_string();
    let method = named(request["method"].as_str());
    let verb_of = |params: &Value| named(params["verb"].as_str());
    let verbs = match request["params"]["calls"].as_array() {
        Some(calls) if method == "calls" => calls.iter().map(|call| match call.as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()) {
            Some(read) => verb_of(&read),
            None => verb_of(call),
        }).collect(),
        _ => vec![verb_of(&request["params"])],
    };
    (method, if verbs.is_empty() { vec!["-".into()] } else { verbs })
}

/// The door's log of one line and its answer on a connection: its open at the first, then each call.
fn log_answered(connection: &mut Option<Connection>, side: Side, accepted: u128, line: &str, answer: &str) {
    let (method, verbs) = method_and_verbs(line);
    let receipts = receipts_in(answer, &method);
    let at = unix_ms();
    let connection = connection.get_or_insert_with(|| {
        let number = CONNECTIONS.fetch_add(1, Ordering::Relaxed) + 1;
        let actor = receipts.iter().flatten().find(|receipt| receipt.actor.is_some()).map_or_else(|| "-".into(), HeardReceipt::actor);
        let side = match side {
            Side::Owners => "owners",
            Side::Seats => "seats",
        };
        log_line(format!("door.open: {accepted} {number} {side} {actor}"));
        Connection { number, actor, lines: 0 }
    });
    connection.lines += 1;
    for (n, verb) in verbs.iter().enumerate() {
        let receipt = receipts.get(n).and_then(Option::as_ref);
        let did = receipt.map_or("-", HeardReceipt::did);
        let actor = receipt.map(HeardReceipt::actor).filter(|actor| actor != "-" && *actor != connection.actor).map(|actor| format!(" {actor}")).unwrap_or_default();
        log_line(format!("door.call: {at} {} {method} {verb} {did}{actor}", connection.number));
    }
}

/// The answer to a `give` or a `prove`, made on the door's thread when this host hears other machines at its door;
/// `None` for every other line.
fn given_here(line: &str, given: Option<&Given>) -> Option<String> {
    let given = given?;
    let request: Request = serde_json::from_str(line).ok()?;
    let method = request.method.as_deref().filter(|method| ["give", "prove"].contains(method))?.to_string();
    let id = request.id.unwrap_or(Value::Null);
    let params = request.params.as_deref().and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok());
    let answered = if method == "give" { given.give(params.as_ref()) } else { given.prove(params.as_ref()) };
    Some(match answered {
        Ok(taken) => result(id, taken),
        Err(why) => error(id, -32602, &why, None),
    })
}

/// The answer to a `beat`, made on the door's thread beside the host's loop; `None` for every other line.
fn beat_here(line: &str) -> Option<String> {
    if !line.contains(BEAT) {
        return None;
    }
    let request: Request = serde_json::from_str(line).ok()?;
    (request.method.as_deref() == Some(BEAT)).then(|| result(request.id.unwrap_or(Value::Null), json!({ "beat": true })))
}

fn converse(
    stream: UnixStream,
    side: Side,
    send: mpsc::Sender<Asked>,
    given: Option<Given>,
    waiting: Arc<AtomicBool>,
    accepted: u128,
    steps: Option<Arc<StepObserver>>,
) {
    // The door's log names the connection at its first line the loop answers, and says its end when it had one.
    let mut connection: Option<Connection> = None;
    conversation(stream, side, send, given, waiting, accepted, &mut connection, steps.as_deref());
    if let Some(connection) = connection {
        log_line(format!("door.close: {} {} {}", unix_ms(), connection.number, connection.lines));
    }
}

#[allow(clippy::too_many_arguments)]
fn conversation(
    stream: UnixStream,
    side: Side,
    send: mpsc::Sender<Asked>,
    given: Option<Given>,
    waiting: Arc<AtomicBool>,
    accepted: u128,
    connection: &mut Option<Connection>,
    observer: Option<&StepObserver>,
) {
    let Ok(mut out) = stream.try_clone() else { return };
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        // The step profile: the line's handle, as the reader returned the line whole.
        let steps = observer.map(StepObserver::line_read);
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = beat_here(&line).or_else(|| given_here(&line, given.as_ref())) {
            if writeln!(out, "{answer}").and_then(|()| out.flush()).is_err() {
                return;
            }
            continue;
        }
        let (reply, answer) = mpsc::channel();
        let asked = Asked {
            line: line.clone(),
            side,
            reply,
            came: Instant::now(),
            steps,
        };
        if send.send(asked).is_err() {
            return;
        }
        // The loop's tick yields to a line that waits (`Gate::yield_to_door`).
        waiting.store(true, Ordering::SeqCst);
        let Ok(answer) = answer.recv() else { return };
        // Said before the answer is written: the line a `stop` answers is in the log the host writes out before it ends.
        log_answered(connection, side, accepted, &line, &answer.line);
        if writeln!(out, "{}", answer.line).and_then(|()| out.flush()).is_err() {
            return;
        }
        say_steps(answer.profile);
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
fn say_steps(profile: Option<(&'static str, StepHandle)>) {
    let Some((verb, steps)) = profile else { return };
    steps.end();
    let Some(times) = steps.profile_times() else { return };
    let mut record = format!("host.steps: {verb} whole={}", times.whole);
    for step in Step::ALL {
        record.push_str(&format!(" {}={}", step.name(), times.of(step)));
    }
    let _ = writeln!(io::stderr().lock(), "{record} reads={}", times.reads);
}

/// The client: one request through the door at `door`, and its answer as it came (`result` or `error`).
pub fn ask(door: &Path, method: &str, params: &Value) -> io::Result<Value> {
    ask_raw(door, method, &params.to_string())
}

/// The same, with the params as JSON text: the order of an object's fields is kept as written.
pub fn ask_raw(door: &Path, method: &str, params: &str) -> io::Result<Value> {
    ask_line(door, method, params, false)
}

/// The door this process heard last through its path, and when (row hole-hook-start-time-red-on-head): an answer
/// that came whole through the path within [`BEAT_EVERY`] is a beat heard, and the next request needs none before it.
static HEARD: std::sync::Mutex<Option<(PathBuf, Instant)>> = std::sync::Mutex::new(None);

fn heard_now(door: &Path) {
    if let Ok(mut heard) = HEARD.lock() {
        *heard = Some((door.to_path_buf(), Instant::now()));
    }
}

fn heard_lately(door: &Path) -> bool {
    HEARD.lock().ok().and_then(|heard| heard.as_ref().map(|(at, when)| at == door && when.elapsed() < BEAT_EVERY)).unwrap_or(false)
}

/// One request through the door; `fresh`: a challenge for names no call was told under before, which needs no beat
/// before it (nothing it does can be applied twice, and its names are never told again), and whose silent path says
/// its calls were `not sent`.
fn ask_line(door: &Path, method: &str, params: &str, fresh: bool) -> io::Result<Value> {
    serde_json::from_str::<&RawValue>(params).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("the params are no JSON: {e}")))?;
    // A request is one line. JSON that reads holds a line break only between its tokens, where a space reads the same.
    let params = params.replace(['\n', '\r'], " ");
    // The path is heard first, on a connection of its own opened and closed before the request's (a door may answer
    // one line a connection, one connection at a time): through a path that answers no beat, nothing is written. A
    // path that answered this process within a beat's interval was heard already (a hook's start is three lines).
    if !fresh && !heard_lately(door) && !beat_answered(door)? {
        return Err(path_silent(door, false));
    }
    let mut stream = UnixStream::connect(door).map_err(|e| io::Error::new(e.kind(), format!("no host answers at the door {}: {e}", door.display())))?;
    let mut answers = BufReader::new(stream.try_clone()?);
    let watch = Watch::beside(door, &stream);
    let written = writeln!(stream, "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":{},\"params\":{params}}}", json!(method)).and_then(|()| stream.flush());
    let mut line = Vec::new();
    let read = written.and_then(|()| answers.read_until(b'\n', &mut line));
    let silent = watch.end();
    // An answer that came whole stands, even when the watch spoke at the same moment.
    if !line.ends_with(b"\n") || read.is_err() {
        if silent {
            return Err(path_silent(door, !fresh));
        }
        read?;
    }
    heard_now(door);
    let line = String::from_utf8(line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("the door's answer is no text: {e}")))?;
    serde_json::from_str(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("the door's answer is no JSON: {e}")))
}

/// The refusal of a request whose path to `door` was silent: `left` when the request had been written.
fn path_silent(door: &Path, left: bool) -> io::Error {
    let secs = SILENT_AFTER.as_secs();
    let said = if left {
        format!("{PATH_SILENT}: not confirmed: read back before you send again: the request left, and the path to the door {} answered no beat for {secs} s before its answer came (a call told again under its own name `call` is applied once)", door.display())
    } else {
        format!("{PATH_SILENT}: not sent: the path to the door {} answered no beat for {secs} s, and nothing of the request was written", door.display())
    };
    io::Error::new(io::ErrorKind::TimedOut, said)
}

/// One beat on a connection of its own before the request: whether any answer came within [`SILENT_AFTER`] (a door
/// older than the beat answers it too, with its error for a method it does not know).
fn beat_answered(door: &Path) -> io::Result<bool> {
    let mut stream = UnixStream::connect(door).map_err(|e| io::Error::new(e.kind(), format!("no host answers at the door {}: {e}", door.display())))?;
    let mut answers = BufReader::new(stream.try_clone()?);
    stream.set_read_timeout(Some(SILENT_AFTER))?;
    stream.set_write_timeout(Some(SILENT_AFTER))?;
    let mut line = Vec::new();
    let heard = match writeln!(stream, "{}", json!({"jsonrpc": "2.0", "id": 0, "method": BEAT})).and_then(|()| stream.flush()) {
        Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => Ok(false),
        Err(e) => Err(e),
        Ok(()) => loop {
            match answers.read_until(b'\n', &mut line) {
                Ok(0) => break Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the door closed without an answer")),
                Ok(_) if line.ends_with(b"\n") => {
                    heard_now(door);
                    break Ok(true);
                }
                Ok(_) => continue,
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => break Ok(false),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => break Err(e),
            }
        },
    };
    heard
}

/// The heartbeat beside one request: a second connection to the same door, opened when the request was not answered
/// in [`BEAT_EVERY`], beats every [`BEAT_EVERY`]; when no beat
/// was answered for [`SILENT_AFTER`], the request's connection is shut so that its read ends, and the watch says so.
struct Watch {
    done: Arc<AtomicBool>,
    silent: Arc<AtomicBool>,
}

impl Watch {
    fn beside(door: &Path, call: &UnixStream) -> Watch {
        let (done, silent) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        if let Ok(call) = call.try_clone() {
            let (door, done, silent) = (door.to_path_buf(), done.clone(), silent.clone());
            std::thread::spawn(move || watch(&door, &call, &done, &silent));
        }
        Watch { done, silent }
    }
    /// The request is answered or failed: the watch stops; whether it found the path silent.
    fn end(self) -> bool {
        self.done.store(true, Ordering::SeqCst);
        self.silent.load(Ordering::SeqCst)
    }
}

fn watch(door: &Path, call: &UnixStream, done: &AtomicBool, silent: &AtomicBool) {
    let mut heard = Instant::now();
    let mut beat: Option<(UnixStream, BufReader<UnixStream>)> = None;
    let (mut waiting, mut next) = (false, Instant::now() + BEAT_EVERY);
    let mut line = Vec::new();
    while !done.load(Ordering::SeqCst) {
        if heard.elapsed() >= SILENT_AFTER {
            silent.store(true, Ordering::SeqCst);
            let _ = call.shutdown(std::net::Shutdown::Both);
            return;
        }
        let Some((stream, answers)) = beat.as_mut() else {
            let now = Instant::now();
            if now < next {
                std::thread::sleep((next - now).min(BEAT_LOOK));
                continue;
            }
            let opened = UnixStream::connect(door).and_then(|stream| {
                stream.set_read_timeout(Some(BEAT_LOOK))?;
                stream.set_write_timeout(Some(BEAT_LOOK))?;
                let answers = BufReader::new(stream.try_clone()?);
                Ok((stream, answers))
            });
            match opened {
                Ok(pair) => (beat, waiting) = (Some(pair), false),
                Err(_) => std::thread::sleep(BEAT_LOOK),
            }
            line.clear();
            continue;
        };
        if !waiting {
            let now = Instant::now();
            if now < next {
                std::thread::sleep((next - now).min(BEAT_LOOK));
                continue;
            }
            if writeln!(stream, "{}", json!({"jsonrpc": "2.0", "id": 0, "method": BEAT})).and_then(|()| stream.flush()).is_err() {
                beat = None;
                continue;
            }
            waiting = true;
        }
        match answers.read_until(b'\n', &mut line) {
            Ok(0) => {
                beat = None;
                std::thread::sleep(BEAT_LOOK);
            }
            Ok(_) if line.ends_with(b"\n") => {
                (heard, waiting, next) = (Instant::now(), false, Instant::now() + BEAT_EVERY);
                line.clear();
            }
            Ok(_) => {}
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => {}
            Err(_) => beat = None,
        }
    }
}

/// One request through the door at `door`, waiting at most `wait` to connect, write and read: the path's hand-over
/// to another machine's door, which must not hold the host's loop up for longer.
pub fn ask_waiting(door: &Path, method: &str, params: &Value, wait: Duration) -> io::Result<Value> {
    let mut stream = UnixStream::connect(door)?;
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(wait))?;
    writeln!(stream, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))?;
    stream.flush()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    if line.is_empty() {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the door closed without an answer"));
    }
    serde_json::from_str(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("the door's answer is no JSON: {e}")))
}

/// Where a client finds the door: `ONEIRON_DOOR`.
pub fn found_door() -> Option<PathBuf> {
    std::env::var_os(DOOR_VAR).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The file beside a caller's keystore that names its key (the public half: no secret).
pub const OWN_KEY_FILE: &str = "key.public";

/// A caller's own key: one signing key in a sealed keystore of its own folder (Secret's keystore: the key file at
/// 0600 in a folder at 0700), with the public half named in [`OWN_KEY_FILE`]. An agent's seat holds one; the Owner
/// enrols its public half for the agent with `people.enrol_key`, and the agent's calls are proved by it.
pub struct OwnKey {
    keystore: Keystore,
    handle: KeyHandle,
    public: PublicKey,
    /// The kit's second key, when this is a recovery kit's authority key ([`OwnKey::of_kit`]).
    second: Option<KeyHandle>,
}

impl OwnKey {
    /// Makes the key in `folder`. A folder that names a key already keeps it: nothing is made over it.
    pub fn make(folder: &Path) -> Result<OwnKey, String> {
        if folder.join(OWN_KEY_FILE).exists() {
            return Err(format!("host.key_here: {} holds a key already", folder.display()));
        }
        std::fs::create_dir_all(folder).map_err(|e| format!("host.key_folder: {}: {e}", folder.display()))?;
        let mut keystore = Keystore::open(folder).map_err(|r| r.to_string())?;
        let handle = keystore.try_generate().map_err(|r| r.to_string())?;
        let public = keystore.public(&handle).ok_or("host.key_folder: the keystore keeps no key it made")?;
        let named = serde_json::to_string(&public).map_err(|e| e.to_string())?;
        std::fs::write(folder.join(OWN_KEY_FILE), named + "\n").map_err(|e| format!("host.key_folder: {}: {e}", folder.display()))?;
        // The folder's lock is held for this write and no longer: the key is read back as every later use reads it.
        drop(keystore);
        OwnKey::open(folder)
    }

    /// Opens the key `make` made in `folder`, to sign with it. The folder is read and nothing of it is held
    /// (`Keystore::read`): the hooks, the MCP server and every call of one seat sign with its key at the same time.
    pub fn open(folder: &Path) -> Result<OwnKey, String> {
        let named = std::fs::read_to_string(folder.join(OWN_KEY_FILE)).map_err(|e| format!("host.no_key: {} names no key ({e}); `key new` makes one", folder.display()))?;
        let public: PublicKey = serde_json::from_str(named.trim()).map_err(|e| format!("host.no_key: {OWN_KEY_FILE} does not read: {e}"))?;
        let keystore = Keystore::read(folder).map_err(|r| r.to_string())?;
        let handle = KeyHandle(public.id());
        if keystore.public(&handle) != Some(public) {
            return Err(format!("host.no_key: the keystore in {} does not keep the key it names", folder.display()));
        }
        Ok(OwnKey { keystore, handle, public, second: None })
    }

    /// The recovery kit in the file `at`, as `make --recovery-kit` wrote it (its first line [`crate::RECOVERY_KIT_HEAD`],
    /// its second the seed): the kit's two keys, made from the seed in memory alone and kept in no file. A call proved
    /// by it presents the kit (both keys sign the challenge: People's `Presented::Kit`), and each act the Gate asks of it
    /// carries the kit's second signature. The way back in when every key of the Owner's own is lost: the kit enrols a
    /// fresh key (`people.enrol_key`). No word of the file's text is ever in an error.
    pub fn of_kit(at: &Path) -> Result<OwnKey, String> {
        let text = zeroize::Zeroizing::new(std::fs::read_to_string(at).map_err(|e| format!("host.no_kit: {} does not read: {}", at.display(), e.kind()))?);
        let mut lines = text.lines();
        if lines.next() != Some(crate::RECOVERY_KIT_HEAD) {
            return Err(format!("host.no_kit: {} is no recovery kit (its first line is not \"{}\")", at.display(), crate::RECOVERY_KIT_HEAD));
        }
        let seed = zeroize::Zeroizing::new(lines.next().and_then(|hex| core_base::hex::decode_vec_any_case(hex.trim())).unwrap_or_default());
        let Ok(seed) = <&[u8; 32]>::try_from(seed.as_slice()) else {
            return Err(format!("host.no_kit: the second line of {} is no seed of 64 hex characters", at.display()));
        };
        let mut keystore = Keystore::in_memory();
        let (handle, second) = keystore.hold_kit(seed);
        let public = keystore.public(&handle).ok_or("host.no_kit: the kit's keys were not made")?;
        Ok(OwnKey { keystore, handle, public, second: Some(second) })
    }

    pub fn public(&self) -> PublicKey {
        self.public
    }

    /// The arguments of `people.enrol_key` that bind this key to `person` in the vault `vault`, with this key's
    /// proof that it is held (People's possession statement).
    pub fn enrol_args(&self, vault: Option<core_vault::VaultId>, person: core_people::PersonId) -> core_gate::core_body::part_b::people::EnrolKeyArgs {
        use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
        let possession = self.keystore.sign(&self.handle, PURPOSE_KEY_POSSESSION, &possession_message(vault, person, self.public, KeyClass::Device));
        core_gate::core_body::part_b::people::EnrolKeyArgs { person, key: self.public, class: KeyClass::Device, possession }
    }

    /// This key's proof for a call: its signature over the challenge the door handed out (`challenge` as the door
    /// gave it), under People's caller-proof purpose. The message is made here from the challenge, never taken as
    /// bytes from the door.
    fn prove(&self, challenge: &Value) -> Result<Value, String> {
        let challenge: core_people::Challenge = serde_json::from_value(challenge.clone()).map_err(|e| format!("host.door: the challenge does not read: {e}"))?;
        let message = challenge.message();
        let signature = self.keystore.sign(&self.handle, core_people::proof::PURPOSE_CALLER_PROOF, &message).ok_or("host.no_key: the keystore does not sign with the key")?;
        let second = match self.second {
            None => None,
            Some(second) => Some(self.keystore.sign(&second, core_people::proof::PURPOSE_KIT_CALLER, &message).ok_or("host.no_kit: the kit's second key does not sign")?),
        };
        serde_json::to_value(Caller { key: self.public, signature, second }).map_err(|e| e.to_string())
    }
}

/// How many acts the Gate may ask this key to sign for one call: it asks one a round.
const ROUNDS: usize = 8;

/// One call through the door at `door`, proved by the caller's own `key`. `params` are the call's params as JSON
/// text (`verb`, `args`, `place`, ...; `call`, its name, is drawn when absent). The challenge for the call is asked
/// and signed, and the call told; while the Gate answers `gate.sign_this_first`, each act it asks of this key is
/// signed as it stands, handed in, and the SAME call told again. Signs nothing the Gate did not ask of this key.
/// Gives the last answer as it came, and the number of acts signed.
pub fn call_as(door: &Path, key: &OwnKey, params: &str) -> io::Result<(Value, usize)> {
    let invalid = |e: String| io::Error::new(io::ErrorKind::InvalidInput, e);
    let read: Value = serde_json::from_str(params).map_err(|e| invalid(format!("the params are no JSON: {e}")))?;
    let (name, rest) = match read.get("call").and_then(Value::as_str) {
        Some(name) => (name.to_string(), params.to_string()),
        None => {
            let name = fresh_name();
            (name.clone(), with_first(&json!({"call": name}), params))
        }
    };
    let mut signed = 0;
    for _round in 0..=ROUNDS {
        let asked = ask(door, "challenge", &json!({"call": name}))?;
        let proof = key.prove(&asked["result"]["challenge"]).map_err(invalid)?;
        let answer = ask_raw(door, "call", &with_first(&json!({"as": proof}), &rest))?;
        if answer.pointer("/error/data/word").and_then(Value::as_str) != Some(SIGN_THIS_FIRST) {
            return Ok((answer, signed));
        }
        // The frames are read as this key's own: proved over a fresh challenge of the same call.
        let asked = ask(door, "challenge", &json!({"call": name}))?;
        let proof = key.prove(&asked["result"]["challenge"]).map_err(invalid)?;
        let asked = ask(door, "acts_to_sign", &json!({"call": name, "as": proof}))?;
        let frames: Vec<String> = asked.pointer("/result/acts_raw").and_then(|raw| serde_json::from_value(raw.clone()).ok()).unwrap_or_default();
        if frames.is_empty() {
            return Ok((answer, signed));
        }
        let mut acts = Vec::new();
        for frame in frames {
            let mut body: ActBody = core_base::hex::decode_vec_any_case(&frame).and_then(|bytes| postcard::from_bytes(&bytes).ok()).ok_or_else(|| invalid(format!("an act to sign does not read: {frame}")))?;
            if body.signer != key.public {
                // The act is another key's to sign: the Gate's answer stands as it came.
                return Ok((answer, signed));
            }
            if let Some(second) = key.second {
                // The kit's act: its second key signs the frame and payload, added after the payload, before the authority key signs.
                let message = core_people::acts::kit_message(&body, &body.payload);
                let by_kit = key.keystore.sign(&second, core_people::acts::PURPOSE_KIT_SECOND, &message).ok_or_else(|| invalid("the kit's second key does not sign".into()))?;
                core_people::acts::kit_add_second(&mut body, &by_kit);
            }
            let act = SignedAct::sign(body, &key.keystore, &key.handle).ok_or_else(|| invalid("the keystore does not sign with the key".into()))?;
            acts.push(core_base::hex::encode(&postcard::to_allocvec(&act).expect("a signed act encodes")));
        }
        signed += acts.len();
        ask(door, "hand_signed_acts", &json!({"call": name, "acts_raw": acts}))?;
    }
    Err(io::Error::other(format!("the Gate asked this key to sign more than {ROUNDS} acts for one call")))
}

/// A name no call was told under before.
pub fn fresh_name() -> String {
    core_base::hex::encode(&fresh_bytes())
}

/// The proofs of `key` for the calls of `names`, in their order: their challenges are asked in ONE request at the door
/// and each is signed. A proof is what a call's `as` takes.
pub fn proofs_as(door: &Path, key: &OwnKey, names: &[String]) -> io::Result<Vec<Value>> {
    let asked = ask(door, "challenge", &json!({"calls": names}))?;
    match asked.pointer("/result/challenges").and_then(Value::as_array) {
        Some(challenges) if challenges.len() == names.len() => challenges.iter().map(|c| key.prove(&c["challenge"]).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))).collect(),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, format!("the door gave no challenge for each of {} calls: {}", names.len(), asked.pointer("/error/message").and_then(Value::as_str).unwrap_or("its answer names none")))),
    }
}

/// `n` calls' names, none told before, with the proofs of `key` for them: their challenges asked in ONE request at
/// the door, with no beat before it (row hole-hook-start-time-red-on-head): a challenge of fresh names applies
/// nothing and its names are never told again, so a path silent under it loses nothing (its calls were not sent).
pub fn fresh_proofs_as(door: &Path, key: &OwnKey, n: usize) -> io::Result<Vec<(String, Value)>> {
    let names: Vec<String> = (0..n).map(|_| fresh_name()).collect();
    let asked = ask_line(door, "challenge", &json!({"calls": names}).to_string(), true)?;
    match asked.pointer("/result/challenges").and_then(Value::as_array) {
        Some(challenges) if challenges.len() == names.len() => {
            names.into_iter().zip(challenges).map(|(name, c)| key.prove(&c["challenge"]).map(|proof| (name, proof)).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))).collect()
        }
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, format!("the door gave no challenge for each of {n} calls: {}", asked.pointer("/error/message").and_then(Value::as_str).unwrap_or("its answer names none")))),
    }
}

/// Several calls in ONE request at the door (`calls`): each item is the params of one call as JSON text. The answer to
/// each as it came (`result` or `error`), in their order.
pub fn ask_calls(door: &Path, calls: &[String]) -> io::Result<Vec<Value>> {
    ask_calls_with(door, calls, None).map(|(answers, _)| answers)
}

/// The same, with the door's `arrived` (its params, `room`, `after`, `place` and `calls`, its proofs) answered in the
/// same request after the calls (row hole-hook-start-time-red-on-head: a hook's start is three lines at the door):
/// its answer as it came (`result` or `error`), `None` from a door that does not answer it there.
pub fn ask_calls_with(door: &Path, calls: &[String], arrived: Option<&Value>) -> io::Result<(Vec<Value>, Option<Value>)> {
    let more = arrived.map(|a| format!(",\"arrived\":{a}")).unwrap_or_default();
    let asked = ask_raw(door, "calls", &format!("{{\"calls\":[{}]{more}}}", calls.join(",")))?;
    match asked.pointer("/result/answers").and_then(Value::as_array) {
        Some(answers) if answers.len() == calls.len() => Ok((answers.clone(), asked.pointer("/result/arrived").cloned())),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, format!("the door did not answer each of {} calls: {}", calls.len(), asked.pointer("/error/message").and_then(Value::as_str).unwrap_or("its answer names none")))),
    }
}

/// The JSON object `params` with the fields of `first` written before its own, in the order each is written.
fn with_first(first: &Value, params: &str) -> String {
    let first = first.to_string();
    let rest = params.trim().strip_prefix('{').unwrap_or("}").trim_start();
    if rest.starts_with('}') { first } else { format!("{},{rest}", &first[..first.len() - 1]) }
}

/// A verb's arguments written as JSON, in the plain bytes of the verb's form: an object's fields in the order they
/// are written, a number as a variable-length integer, a text and a list with their lengths, `null` as an absent
/// value, a list of numbers that is not a field as it reads.
// TRIAL[door-1]: a verb whose form this host has no line for (a pack that lists no `forms` yet, a verb it does not know) is read by its shape alone; `crate::forms` reads every verb whose form is walked.
pub fn plain_bytes(args_json: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut reader = serde_json::Deserializer::from_str(args_json);
    de::DeserializeSeed::deserialize(Plain(&mut out), &mut reader).map_err(|e| format!("the arguments do not read: {e}"))?;
    reader.end().map_err(|e| format!("the arguments do not read: {e}"))?;
    Ok(out)
}

/// Writes the value it reads, in the order it is written.
struct Plain<'a>(&'a mut Vec<u8>);

impl<'de> de::DeserializeSeed<'de> for Plain<'_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> de::Visitor<'de> for Plain<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        self.0.push(0);
        Ok(())
    }
    fn visit_bool<E>(self, b: bool) -> Result<(), E> {
        self.0.push(u8::from(b));
        Ok(())
    }
    fn visit_u64<E>(self, n: u64) -> Result<(), E> {
        varint(n, self.0);
        Ok(())
    }
    fn visit_i64<E>(self, i: i64) -> Result<(), E> {
        varint(((i << 1) ^ (i >> 63)) as u64, self.0);
        Ok(())
    }
    fn visit_f64<E>(self, x: f64) -> Result<(), E> {
        self.0.extend_from_slice(&x.to_le_bytes());
        Ok(())
    }
    fn visit_str<E>(self, s: &str) -> Result<(), E> {
        varint(s.len() as u64, self.0);
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut items: A) -> Result<(), A::Error> {
        let mut inner = Vec::new();
        let mut count = 0u64;
        while items.next_element_seed(Plain(&mut inner))?.is_some() {
            count += 1;
        }
        varint(count, self.0);
        self.0.extend_from_slice(&inner);
        Ok(())
    }
    fn visit_map<A: de::MapAccess<'de>>(self, mut fields: A) -> Result<(), A::Error> {
        while fields.next_key::<de::IgnoredAny>()?.is_some() {
            fields.next_value_seed(Plain(&mut *self.0))?;
        }
        Ok(())
    }
}

fn varint(mut n: u64, out: &mut Vec<u8>) {
    while n >= 0x80 {
        out.push((n as u8) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}
