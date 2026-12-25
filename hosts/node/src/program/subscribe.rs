//! `<program> [--as <folder>] subscribe [--pace-secs <n>]`: one caller's live reads, held on one connection to the
//! WebSocket door and spoken as JSON lines, for an app that cannot carry the client crate and would else ask again
//! and again.
//!
//! The connection is opened once, through the client crate's own opening, as the key in the folder proves, at the
//! address the serving host wrote beside its door (`<keys>/ws-door`). At a network address it is opened sealed,
//! whatever the address is, and only to the machine that the host's own door names (the `machine` of its `status`):
//! to any other, nothing of the caller's proof is sent. On a Unix path, which reaches this machine alone, it is opened
//! plain, as the door serves it there. The connection is held until the standard input ends or the door is gone, and
//! never opened again: the holder starts the command once more and opens its reads anew, and the first line of each is
//! the whole answer as it stands then.
//!
//! Each line in is one frame, as the door takes it. A new `id` for each opening keeps an answer that was still on its
//! way for a closed read apart from it:
//!
//! ```text
//! {"type":"sub.open","id":1,"payload":{"verb":"people.read","args":null,"place":<a place>}}
//! {"type":"sub.close","id":1}
//! ```
//!
//! Each line out is one event, whole and flushed before the next, however long the door's answer is:
//!
//! ```text
//! {"type":"sub.data","id":1,"payload":<the door's answer as it came: a result or an error, and its commit>}
//! {"type":"refused","word":"host.door_frame","why":<text>}   a line in that was not sent
//! {"type":"quiet"}                                            a whole pace went by without another line
//! {"type":"end","word":<word>,"why":<text>}                   the last line
//! ```
//!
//! The last line's word is `host.door_gone` when the connection ended, `door.path_silent` when the door answered
//! nothing, no beat either, for a whole pace, and `host.ws_door_machine_mismatch` when what answers at a network
//! address is not that machine. The exit code behind it is 3. It is 0 when the standard input ended, 1 when the door
//! did not open for another reason (the standard error says why) or nobody takes the lines, and 2 when the command
//! line does not read.

use super::{bad, no_door};
use crate::door::ws_client::sub::{Beat, Event};
use crate::door::ws_client::{SealedStream, TimeoutStream, Wire};
use crate::door::{self, OwnKey, PATH_SILENT, SILENT_AFTER, WS_DOOR_MACHINE_MISMATCH, WsRefusal};
use crate::forms::DOOR_FRAME;
use crate::outside::SteadyStd;
use core_base::fingerprint::Id;
use core_gate::types::SteadyClock;
use serde::Deserialize;
use serde_json::json;
use serde_json::value::RawValue;
use std::borrow::Cow;
use std::io::{self, BufRead, ErrorKind, Write};
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

/// The pace when `--pace-secs` names none: how long every client lets the path to the door be silent.
const PACE: Duration = SILENT_AFTER;

/// How long the opening waits for each answer of the door.
const OPENING: Duration = Duration::from_secs(30);

/// How long one look at the door lasts. A line that comes in meanwhile waits for its end.
const LOOK: Duration = Duration::from_millis(50);

/// The most lines in that are read ahead, and that are taken between two looks at the door: a holder that floods its
/// own input waits at its own pipe, and still hears the door.
const AHEAD: usize = 64;

/// The word of the last line when the connection ended.
const DOOR_GONE: &str = "host.door_gone";

/// The exit code behind the last line.
const DOOR_ENDED: u8 = 3;

/// Holds the reads the standard input opens, as the key of `--as` proves, else that of `ONEIRON_AS`: this door lets
/// nobody in unproved.
pub(super) fn main(as_folder: Option<&str>, rest: &[&str]) -> ExitCode {
    let pace = match rest {
        [] => PACE,
        ["--pace-secs", secs] => match secs.parse::<NonZeroU32>() {
            Ok(secs) => Duration::from_secs(secs.get().into()),
            Err(e) => return bad(&format!("--pace-secs takes whole seconds: {e}")),
        },
        _ => return bad("subscribe takes [--pace-secs <n>]"),
    };
    let folder = as_folder.map(str::to_string).or_else(|| {
        std::env::var(crate::hook::AS_VAR)
            .ok()
            .filter(|f| !f.trim().is_empty())
    });
    let Some(folder) = folder else {
        return bad("subscribe takes the key of --as <folder>, or of ONEIRON_AS");
    };
    let Some(at) = door::found_door() else {
        return no_door();
    };
    let ended = OwnKey::open(Path::new(&folder)).and_then(|key| {
        let beside = at.display();
        through(&at, &key, pace)
            .map_err(|e| format!("host.door: the WebSocket door beside {beside} did not open: {e}"))
    });
    ended.unwrap_or_else(|why| {
        eprintln!("{why}");
        ExitCode::from(1)
    })
}

/// Opens the WebSocket door of the host whose own door is at `at`, and speaks through it until one side ends. A
/// network address is opened sealed, whatever it is (what the door calls loopback is the door's to judge), to the
/// machine that the host's own door names. A Unix path reaches this machine alone and is opened plain, as the door
/// serves it there.
fn through(at: &Path, key: &OwnKey, pace: Duration) -> io::Result<ExitCode> {
    let address = door::read_ws_door(at.parent().unwrap_or(at))?;
    let (beat, wait) = (Some(Beat::new(pace)?), Some(OPENING));
    let Ok(place) = address.parse::<SocketAddr>() else {
        let stream = UnixStream::connect(&address)?;
        stream.set_read_timeout(wait)?;
        stream.set_write_timeout(wait)?;
        let opened = Wire::open_with_beat(stream, "ws://localhost/door", None, key, None, beat);
        return speak(opened, key, pace);
    };
    let status = door::ask(at, "status", &json!({}))?;
    let machine: Id = serde_json::from_value(status["result"]["machine"].clone())?;
    let uri = format!("wss://{place}/door");
    let opened =
        Wire::connect_sealed_with_beat(&address, wait, &uri, None, machine, key, None, beat);
    speak(opened, key, pace)
}

/// A stream the command speaks through: a sealed one, or a Unix socket's, which only a Unix path opens and which
/// reaches this machine alone. A plain stream over TCP is neither, so a plain opening of a network address does not
/// compile here.
pub trait SealedOrUnix: TimeoutStream {}

impl<S: TimeoutStream> SealedOrUnix for SealedStream<S> {}

impl SealedOrUnix for UnixStream {}

/// Holds the `opened` connection for whoever is at the standard streams, by this machine's steady clock. A door that is
/// not the machine it was opened to ends in a last line, and nothing of the caller's proof has left; why another did
/// not open is the error.
fn speak<S: SealedOrUnix>(
    opened: io::Result<Wire<S>>,
    key: &OwnKey,
    pace: Duration,
) -> io::Result<ExitCode> {
    let (to, clock) = (io::stdout().lock(), SteadyStd::started_now());
    let ended = match opened {
        Ok(mut wire) => {
            let ended = hold(&mut wire, key, &lines_in(), to, pace, &clock);
            if let Ok(End::Input) = ended {
                let _ = wire.close();
            }
            ended
        }
        Err(e) => match e.get_ref().and_then(|e| e.downcast_ref::<WsRefusal>()) {
            Some(other) if other.word() == WS_DOOR_MACHINE_MISMATCH => {
                let (clock, last) = (&clock, clock.micros());
                Out { to, clock, last }.end(other.word(), other.why())
            }
            _ => return Err(e),
        },
    };
    Ok(match ended {
        Ok(End::Input) => ExitCode::SUCCESS,
        Ok(End::Door) => ExitCode::from(DOOR_ENDED),
        // Nobody takes the lines any more, so nobody is left to tell.
        Err(_) => ExitCode::from(1),
    })
}

/// The standard input's lines, read beside the door: a read of it waits for as long as the holder says nothing.
fn lines_in() -> Receiver<Vec<u8>> {
    let (read, lines) = mpsc::sync_channel(AHEAD);
    std::thread::spawn(move || {
        for line in io::stdin().lock().split(b'\n').map_while(Result::ok) {
            if read.send(line).is_err() {
                return;
            }
        }
    });
    lines
}

/// What one line in may ask of the door, and nothing else: no call and no write has a shape here.
enum Frame<'a> {
    Open(u64, &'a str),
    Close(u64),
}

/// A line in as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written<'a> {
    #[serde(borrow, rename = "type")]
    kind: Cow<'a, str>,
    id: u64,
    #[serde(borrow)]
    payload: Option<&'a RawValue>,
}

impl<'a> Frame<'a> {
    /// The frame that `line` is. Why it is none quotes nothing of it, which may hold a secret.
    fn read(line: &'a [u8]) -> Result<Frame<'a>, &'static str> {
        const NEITHER: &str =
            "the line is neither sub.open (type, id, payload) nor sub.close (type, id)";
        let written: Written<'a> = serde_json::from_slice(line).map_err(|e| {
            if e.is_data() {
                NEITHER
            } else {
                "the line is no JSON"
            }
        })?;
        // A list is read as the fields in their order.
        if !line.trim_ascii_start().starts_with(b"{") {
            return Err(NEITHER);
        }
        match (&*written.kind, written.payload) {
            ("sub.open", Some(payload)) => Ok(Frame::Open(written.id, payload.get())),
            ("sub.close", None) => Ok(Frame::Close(written.id)),
            _ => Err(NEITHER),
        }
    }
}

/// Why a held connection was let go.
#[derive(Debug, PartialEq, Eq)]
pub enum End {
    /// The lines in ended.
    Input,
    /// The door is gone or the path to it is silent, as the last line says.
    Door,
}

/// Holds `wire`, opened as `key` proves, until the `lines` in end or the door is gone. A line in is sent or refused,
/// an answer of the door is a line `out` as it came, and so is each whole `pace` by `clock` without another line. An
/// error is one of `out` alone.
pub fn hold<S: SealedOrUnix>(
    wire: &mut Wire<S>,
    key: &OwnKey,
    lines: &Receiver<Vec<u8>>,
    out: impl Write,
    pace: Duration,
    clock: &dyn SteadyClock,
) -> io::Result<End> {
    let mut out = Out {
        to: out,
        clock,
        last: clock.micros(),
    };
    loop {
        for _ in 0..AHEAD {
            let line = match lines.try_recv() {
                Ok(line) => line,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(End::Input),
            };
            let sent = match Frame::read(&line) {
                Ok(Frame::Open(id, payload)) => wire.open_sub(key, id, payload.as_bytes()),
                Ok(Frame::Close(id)) => wire.close_sub(id),
                Err(why) => Err(io::Error::new(ErrorKind::InvalidInput, why)),
            };
            match sent {
                Ok(()) => {}
                // No frame, or one that opens an id that is open: the wire sent nothing of it and is whole.
                Err(e) if e.kind() == ErrorKind::InvalidInput => {
                    out.tell("refused", DOOR_FRAME, &e.to_string())?;
                }
                Err(e) => return out.end(DOOR_GONE, &e.to_string()),
            }
        }
        match wire.next_timeout(LOOK) {
            Ok(Some(Event::Sub(update))) => {
                let head = format!(r#"{{"type":"sub.data","id":{},"payload":"#, update.id);
                out.say(&[head.as_bytes(), update.line.trim_ascii_end(), b"}"])?;
            }
            Ok(Some(Event::Silent)) => {
                return out.end(PATH_SILENT, "the door answered no beat for a whole pace");
            }
            // No call leaves here, so the answer to one never comes.
            Ok(Some(Event::Rpc { .. }) | None) => {}
            Err(e) => return out.end(DOOR_GONE, &e.to_string()),
        }
        if Duration::from_micros(clock.micros().saturating_sub(out.last)) >= pace {
            out.say(&[br#"{"type":"quiet"}"#])?;
        }
    }
}

/// The lines out, and the moment of the last one.
struct Out<'a, W> {
    to: W,
    clock: &'a dyn SteadyClock,
    last: u64,
}

impl<W: Write> Out<'_, W> {
    /// One line, whole and flushed. Its moment is taken before it leaves: whoever hears it may act on it at once.
    fn say(&mut self, parts: &[&[u8]]) -> io::Result<()> {
        self.last = self.clock.micros();
        for part in parts {
            self.to.write_all(part)?;
        }
        self.to.write_all(b"\n")?;
        self.to.flush()
    }

    /// A line of the command's own, with its word.
    fn tell(&mut self, kind: &str, word: &str, why: &str) -> io::Result<()> {
        let line = json!({"type": kind, "word": word, "why": why}).to_string();
        self.say(&[line.as_bytes()])
    }

    /// The last line.
    fn end(mut self, word: &str, why: &str) -> io::Result<End> {
        self.tell("end", word, why)?;
        Ok(End::Door)
    }
}
