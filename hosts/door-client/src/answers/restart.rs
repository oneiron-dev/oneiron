//! A held door connection that outlives the host's restarts. Each call is proved afresh by the key
//! its folder holds at that moment, over the challenge the host gave on the connection it is told on.

use super::{RawAnswer, object, raw_output, with_first};
use crate::connection::{Connection, SILENT_AFTER, fresh_name};
use crate::keys::OwnKey;
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::json;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The core verbs that only read (the Gate's own test holds each to answering no batch): a call of
/// one of them whose reply was lost is told again. Every other verb is taken for a write.
const READS: [&str; 4] = ["people.read", "grant.show", "machine.read", "vault.read"];

/// How long a call waits before it tries a door that went again.
const AGAIN_AFTER: Duration = Duration::from_millis(50);

/// Calls through one held connection to the door at `door`, each proved by the key in `folder`.
/// When the host closes the connection (it stopped, restarted or cut a reply short), the next
/// telling opens it again. No key, proof or answer of the Grant is kept from one telling to the
/// next: the folder is read for each, and its key signs the challenge the host gives for it.
pub struct Restarting {
    door: PathBuf,
    folder: PathBuf,
    held: Option<Connection>,
}

impl Restarting {
    /// Opens a held connection to the door at `door`, for calls proved from `folder`. A folder
    /// that does not name a key it keeps fails with [`io::ErrorKind::InvalidInput`] before the door
    /// is opened.
    pub fn connect(door: impl AsRef<Path>, folder: impl AsRef<Path>) -> io::Result<Self> {
        let folder = folder.as_ref().to_path_buf();
        own_key(&folder)?;
        let door = door.as_ref().to_path_buf();
        let held = Connection::connect(&door)?;
        Ok(Restarting {
            door,
            folder,
            held: Some(held),
        })
    }

    /// One named call: `params` as the door's `call` takes them (`verb`, `call`, `args` or
    /// `args_raw`, `place`), with no `as`: the call is proved here. A name is drawn when `call` is
    /// absent.
    ///
    /// A connection that went before the call was written is opened again and the call proved
    /// afresh. A read whose reply was lost is told again under its name, proved afresh, while the
    /// door's budget ([`SILENT_AFTER`] from the first loss) lasts. A write whose reply was lost may
    /// have been applied: it is [`RawAnswer::NotReached`] and never told again here. A refusal is
    /// the host's answer like every other, given once. `Reached.line` is the line the host wrote,
    /// every byte with its LF.
    pub fn call(&mut self, params: &str) -> io::Result<RawAnswer> {
        let call = Call::of(params)?;
        let mut until = None;
        loop {
            match self.tell(&call)? {
                Telling::Answered(line) => {
                    let output = raw_output(&line, None)?;
                    return Ok(RawAnswer::Reached { line, output });
                }
                Telling::Lost if !call.reads => break,
                Telling::Lost | Telling::NotSent => {}
            }
            // The first try again is at once: a host that restarted is likely back already. Later
            // tries wait a moment, until the budget is spent.
            let now = Instant::now();
            match until {
                None => until = Some(now + SILENT_AFTER),
                Some(at) if now < at => std::thread::sleep((at - now).min(AGAIN_AFTER)),
                Some(_) => break,
            }
        }
        Ok(RawAnswer::NotReached { call: call.name })
    }

    /// One telling of `call` on the held connection, opened again when it went. A connection is
    /// kept only while it answers.
    fn tell(&mut self, call: &Call) -> io::Result<Telling> {
        let key = own_key(&self.folder)?;
        let held = match self.held.take() {
            Some(held) => held,
            None => match Connection::connect(&self.door) {
                Ok(held) => held,
                Err(_) => return Ok(Telling::NotSent),
            },
        };
        let told = tell_on(&held, &key, call);
        if let Ok(Telling::Answered(_)) = told {
            self.held = Some(held);
        }
        told
    }
}

/// How one telling of a call ended.
enum Telling {
    /// The whole line the host wrote for the call.
    Answered(Vec<u8>),
    /// The connection went before the call was written: nothing of it reached the host.
    NotSent,
    /// The call was written and no whole reply came: the host may have applied it.
    Lost,
}

/// A call as its caller wrote it: its name, its params with that name, and whether it only reads.
struct Call {
    name: String,
    params: String,
    reads: bool,
}

impl Call {
    fn of(params: &str) -> io::Result<Call> {
        // Deserialize the fields directly: a Value would hide a second spelling of the same key.
        #[derive(Deserialize)]
        struct Named {
            #[serde(default, deserialize_with = "a_name")]
            call: Option<String>,
            verb: Option<String>,
            #[serde(default, rename = "as", deserialize_with = "present")]
            proved: bool,
        }
        let invalid = |why: &str| io::Error::new(ErrorKind::InvalidInput, why.to_owned());
        let named: Named = object(params, ErrorKind::InvalidInput)?;
        if named.proved {
            return Err(invalid(
                "the call is proved from the key folder: its params carry no `as`",
            ));
        }
        let reads = named
            .verb
            .is_some_and(|verb| READS.contains(&verb.as_str()));
        let (name, params) = match named.call {
            Some(name) if name.is_empty() => return Err(invalid("empty call name")),
            Some(name) => (name, params.to_owned()),
            None => {
                let name = fresh_name();
                let params = with_first(&json!({"call": name}), params);
                (name, params)
            }
        };
        Ok(Call {
            name,
            params,
            reads,
        })
    }
}

fn a_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

/// Whether a field is there at all, whatever it holds.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    IgnoredAny::deserialize(d).map(|_| true)
}

/// The key `folder` holds now, read afresh.
fn own_key(folder: &Path) -> io::Result<OwnKey> {
    OwnKey::open(folder).map_err(|why| io::Error::new(ErrorKind::InvalidInput, why))
}

/// `call` told on `held`: the folder's `key` signs the challenge the host gives for the call there,
/// and the call goes with that proof first.
fn tell_on(held: &Connection, key: &OwnKey, call: &Call) -> io::Result<Telling> {
    let asked = match held.ask("challenge", &json!({"call": call.name}).to_string()) {
        Ok(asked) => asked,
        Err(e) if went(&e) => return Ok(Telling::NotSent),
        Err(e) => return Err(e),
    };
    let proof = key
        .prove(&asked["result"]["challenge"])
        .map_err(|why| io::Error::new(ErrorKind::InvalidData, why))?;
    let params = with_first(&json!({"as": proof}), &call.params);
    match held.ask_reply_line("call", &params) {
        Ok(line) => Ok(Telling::Answered(line)),
        Err(e) if went(&e) => Ok(Telling::Lost),
        Err(e) => Err(e),
    }
}

/// Whether the connection went under `e` (the host closed it, cut a line short or is gone),
/// rather than answering what does not read.
fn went(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        ErrorKind::UnexpectedEof
            | ErrorKind::BrokenPipe
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::NotConnected
    )
}
