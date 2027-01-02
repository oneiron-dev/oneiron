//! The base host: the one program that carries calls to the Gate (the design, chapter 2, "Ports the core declares and
//! works without", and chapter 16).
//!
//! A host does five things and decides nothing: it opens a vault in a folder on disk ([`Host::open`]), carries a call
//! in and its answer out ([`Host::call`]), ticks with the time it reads ([`Host::tick`]), carries the exchange with
//! the other machines of the vault ([`Host::receive`], [`Host::send_to`]), and closes ([`Host::close`]).
//! [`Host::run`] is the one loop: each turn takes what arrived, ticks, and hands each machine what the Gate says it
//! is owed, through the path handed in at open ([`Carriage`] bounds a turn). Admission, intent, settlement and what
//! is sent to whom stay the Gate's; no rule of a notion is here.
//!
//! Everything the engine reads from outside itself is a value handed in at open ([`Opening`]): the two folders, the
//! clock, the random numbers, the path between machines, the network and the Gate's other ports. [`outside`] holds
//! the values of this machine. A host whose network reaches a destination fills every port through which a declared
//! request leaves with its one HTTP port ([`outside::HttpPort`]), read from the declarations it is handed: no list
//! of ports is kept here. A host that reaches nothing fills none, and the Gate says "not available here" at the
//! call. [`door`] carries any verb by name and names none; [`program`] is the command line of a host program, the
//! base host's (`host-node`, no pack) and a host crate's that links packs (`hosts/home`, the program `oneiron`).
//! [`child`] is the supervisor of the processes the host starts (an organ, a guest's runner), and [`runner`] the
//! runner of guests inside this program.

mod challenges;
// The boxed company turn names this crate by its own name: its test includes that file from outside.
extern crate self as host_node;

pub mod ask_notifier;
pub mod child;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod clock;
pub mod code_mode_guide;
pub mod code_mode_help;
pub mod code_weave;
pub mod corpus_watch;
pub mod detached;
pub mod door;
pub mod fenced_code;
mod fenced_component;
pub mod fenced_js;
pub mod fenced_wasm;
pub mod forms;
pub mod git_organ;
mod handover;
pub mod heap;
pub mod hook;
mod host_install;
mod launchd;
pub mod library_job;
pub mod local_models;
pub mod native_job;
pub mod native_serving;
pub mod organ_host;
pub mod outside;
pub mod pool;
pub mod pool_io;
pub mod program;
mod progress;
pub mod rental;
mod report_intake;
pub mod runner;
pub mod sandbox_run;
pub mod secret_hands;
pub mod session_redaction;
pub mod shape;
pub mod ts_compile;
pub mod typecheck;
pub mod update;
mod vault_ids;
pub mod wants;
pub mod ws;

use core_base::register::{Name, Refusal};
use core_gate::Gate;
use core_gate::core_body::part_b::effects::OUTSIDE_USE;
use core_gate::core_body::part_b::machine::REDEEM;
use core_gate::effect::OutsidePort;
use core_gate::open::{FreshSource, OpenArgs, RecoveryRoot, Start, StoreAt};
use core_gate::receive::{JudgedBy, Pass, ReceiveReport, RetentionMark};
use core_gate::tick::{TickBudget, TickReport};
use core_gate::types::{CallAnswer, CallId, CallReq, Clock, Ports, Times};
use core_machine::MachineId;
use core_machine::pairing::{ChallengeBoundPin, PairingAnswer};
use core_pack_api::{CompiledBody, Declaration, PortOperation};
use core_people::Challenge;
use core_replica::path::Port;
use core_rows::scope::{Moment, Place};
use core_run::{TryRow, TryState};
use core_secret::Keystore;
use handover::Carry;
use outside::{HttpPort, Network, NoPath, OsRandom, SharedPath, SteadyStd, SystemClock};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// What a host is handed at open: where the vault is on this machine's disk, and every value through which the engine
/// reaches outside itself.
pub struct Opening {
    /// The Store's folder. One writer at a time: a second open is refused with the Store's word.
    pub data: PathBuf,
    /// The keystore's folder, outside the Store's folder and outside every backup.
    pub keys: PathBuf,
    /// How the vault starts, read only when the Store's folder is empty.
    pub start: Start,
    /// The name shown for the first person, read only when the Store's folder is empty.
    pub first_person: String,
    /// The packs compiled into this build: their declarations and their bodies.
    pub compiled: Vec<Declaration>,
    pub bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
    /// The forms of the packs compiled into this build, one walk each (a pack's `forms::<Forms>`): the door reads a
    /// verb's arguments as JSON text through them. The core's forms are walked always.
    pub forms: Vec<forms::WalkForms>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub random: Arc<dyn FreshSource>,
    pub path: SharedPath,
    /// Where each destination's name leads on the network, who is asked for the addresses of a name that is
    /// resolved when a request leaves, and the two bounds of every request that leaves.
    pub network: Network,
    /// The Gate's other ports. Without overrides, the host buffers ask notices, lends into memory or a
    /// private file below `keys/lent-secrets`, and holds reveals in memory for one take. Its `clock`
    /// and `path` are set from the fields above. An outside port handed in under a declared name is
    /// kept; when `network` reaches at least one destination, every other declared port through which
    /// a request leaves is filled with the host's HTTP port over it. A steady clock handed in is
    /// kept; else it is this machine's.
    pub ports: Ports,
    /// The gate on the raise of the policy's signature line (`core_gate::open::OpenExtra::line_raise_allowed`): false
    /// in the base host, so no act here or from elsewhere raises the line above format 1 while the pins of a second
    /// key are not built.
    pub line_raise_allowed: bool,
    /// The bounds of what one turn of the loop carries to the other machines of the vault.
    pub carriage: Carriage,
    /// Where the Owner says the recovery kit goes when this open makes the vault (start A on an empty Store's
    /// folder): each file named is made new, readable by its owner alone, and holds the kit's text
    /// ([`RECOVERY_KIT_HEAD`]). The kit's seed gives the two keys of the vault's first recovery root, and this
    /// program keeps it on no disk: not in the keystore's folder, not in the Store's. With no file named, the kit's
    /// text is [`Host::take_recovery_kit`]'s alone, for the opener to hand to the Owner.
    pub recovery_kit: Vec<PathBuf>,
    /// The outside ports handed in under `ports` whose sends run beside the host's loop once it serves
    /// ([`outside::Beside`]): a port whose far side takes minutes (a program that runs on this machine).
    pub beside: Vec<Name>,
    /// Who each key speaks for, kept current by the host for the ports that read it (the process port carries a
    /// key folder into a seat's run only for the person its key speaks for: row carriage-carries-own-key-only).
    pub speakers: outside::Speakers,
    /// How long the commit of a plain read may wait for the disk ([`core_store::DEFAULT_READ_WAIT`] on this machine);
    /// zero: no read's commit waits. The bound is kept by the turns of this host's loop ([`Host::turn`], [`Host::run`],
    /// the door's loop, which wake for it): a host driven by `call` alone, with no turn, keeps no age bound, and its
    /// reads' commits reach the disk with the next commit that must be durable, before anything leaves the machine,
    /// or at `stop` and the close.
    pub read_wait: Duration,
    /// The programs that serve the vault's embedder on this machine, one for each provider the role
    /// `retrieval_embedder` of the model routes may lead to ([`outside::home_embedder`]). Even with none, the host
    /// still installs [`outside::home_embedder::HomeEmbedder`] when `ports.embedder` is `None`, so remote HTTPS
    /// embedders named by the role are served; an embedder handed in under `ports` is kept, and these are then not read.
    pub embedders: outside::home_embedder::Programs,
    /// What a native builder's turn may do through this host's ports ([`native_serving`]); none: this host serves no
    /// local scope, and nothing here is a native builder's.
    pub native: Option<Arc<native_serving::NativeServing>>,
}

pub use host_door_client::RECOVERY_KIT_HEAD;

/// The host's word when a file the Owner named for the recovery kit was not written; nothing was made.
pub const RECOVERY_KIT_NOT_WRITTEN: Name = Name::new("host.recovery_kit_not_written");

/// The file of a host's keys folder that keeps the turns that came in from another machine (row
/// m3-carried-answer-recalled-after-restart; q160 (i)): the Gate's list of them ([`core_gate::Gate::turns_came_in`]),
/// so a reader's start after a restart still finds an answer carried in late by its arrival. A DERIVED cache beside
/// the store, never the store and never carried: a line `from <commit>` (it holds every turn that came in after that
/// commit), then for each receive that took in commits a line `<commit> <the turn row's key in hex>` a turn and a line
/// `through <commit>`. Appended after each receive, read back at open and written whole again then, cut to the newest
/// [`core_gate::CAME_IN_MOST`]. Missing, cut short or of another store: the host opens as with none (the reader then
/// reads the room back once).
pub const CAME_IN_FILE: &str = "turns-came-in";

fn kit_text(seed: &[u8; 32]) -> Zeroizing<String> {
    let mut text = Zeroizing::new(String::with_capacity(RECOVERY_KIT_HEAD.len() + 66));
    text.push_str(RECOVERY_KIT_HEAD);
    text.push('\n');
    core_base::hex::encode_into(seed, &mut text);
    text.push('\n');
    text
}

/// The kit files an open made: removed again when it ends without having made the vault with that kit.
#[derive(Default)]
struct KitFiles {
    made: Vec<PathBuf>,
    keep: bool,
}

impl Drop for KitFiles {
    fn drop(&mut self) {
        if !self.keep {
            self.made
                .iter()
                .for_each(|at| drop(std::fs::remove_file(at)));
        }
    }
}

/// Writes the kit's text to a new file at `at`, readable by its owner alone. A file that is there is left as it is.
fn write_kit(at: &Path, text: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(at)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// The bounds of what one turn of [`Host::run`] carries between machines. Set at open ([`Opening::carriage`]); the
/// base host keeps [`Carriage::default`]. What one machine is handed in a turn is the Gate's (`Gate::units_for`), and
/// a piece of large bytes is bounded by the Gate's Setting for the bytes of one staging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Carriage {
    /// The machines one turn looks at, at most (each costs at most one `Gate::units_for` and one send); the others
    /// are looked at in the next turns, in turn.
    pub machines_a_turn: usize,
    /// The pause after the path refused a machine, in milliseconds of the host's clock: the first one, doubled with
    /// each refusal in a row up to [`Carriage::longest_pause_ms`]. While it lasts, no turn tries that machine.
    pub first_pause_ms: u64,
    /// Also how long the other machine's word for a lot of a large hand-over is waited for at first.
    pub longest_pause_ms: u64,
}

impl Default for Carriage {
    /// 16 machines a turn; a pause of 1 s after the path refused, doubled up to 60 s.
    fn default() -> Carriage {
        Carriage {
            machines_a_turn: 16,
            first_pause_ms: 1_000,
            longest_pause_ms: 60_000,
        }
    }
}

/// What travels on the path between two hosts: each message is one frame, a kind byte and its bytes. A unit is the
/// Gate's (`Gate::units_for`); an ask for a piece of the large bytes a row names and its answer are the carriage of
/// `Gate::receive_asking` between two loops; the commit a hand-over was made at and the receiver's word that it
/// applied that hand-over are the loop's own. The Gate's own sends through the path (a retry, an erase's marks) are
/// framed as units by [`UnitFrames`]. A message of no kind known here is handed to the Gate as a unit, as it came:
/// the Gate refuses it with its own word.
mod frame {
    pub const UNIT: u8 = 0;
    pub const ASK: u8 = 1;
    /// The answer to an ask: the ask's length (4 bytes, little-endian), the ask, the piece.
    pub const PIECE: u8 = 2;
    /// Before the units of one hand-over: the sender's commit number they were handed at (8 bytes, little-endian).
    pub const AT: u8 = 3;
    /// The receiver's word for one hand-over: its Gate applied the units handed at that commit number of the sender
    /// (8 bytes, little-endian). The sender's progress moves on this word alone.
    pub const APPLIED: u8 = 4;
    /// The receiver's word that its Gate refused units of one hand-over (beside the ones it took): the sender's
    /// commit number (8 bytes, little-endian) and the number refused (4 bytes, little-endian). It goes before the
    /// [`APPLIED`] of the same hand-over, and the sender owes the receiver the whole vault at a following commit.
    pub const REFUSED: u8 = 5;
    /// A unit of a split hand-over: commit and offset (two little-endian u64s), then the unit. Those of one send are
    /// a lot, which the receiver applies when it comes.
    pub const PART: u8 = 6;
    /// Closes that hand-over: commit and total number of units, in the same form.
    pub const END: u8 = 7;
    /// The receiver's word for a lot of a split hand-over that goes on: commit and the number of its units up to the
    /// end of that lot, in the same form. Its Gate applied all of them, and the sender may hand it the next lot. The
    /// last lot has [`APPLIED`] for its word: the sender's progress moves on no other.
    pub const LOT_APPLIED: u8 = 8;
    /// Before a `Beyond` hand-over: commit (u64) + receiver [`RetentionMark`] (`boot` [32] + `evictions` u64)
    /// that must still hold on the receiver for skipped held rows to remain sound.
    pub const BEYOND: u8 = 9;
    /// The receiver's word that its [`RetentionMark`] no longer matches a `Beyond` hand-over's
    /// precondition (e.g. after a local RP-7 eviction or reopen): sender clears `applied_by` and
    /// immediately falls back to a full pass without advancing `applied`.
    pub const BEYOND_STALE: u8 = 10;

    pub fn of(kind: u8, bytes: &[u8]) -> Vec<u8> {
        [&[kind][..], bytes].concat()
    }
    pub fn commit(kind: u8, commit: u64) -> Vec<u8> {
        of(kind, &commit.to_le_bytes())
    }
    /// The commit number of an [`AT`], [`APPLIED`] (legacy), or [`BEYOND_STALE`] frame.
    pub fn commit_of(rest: &[u8]) -> Option<u64> {
        rest.try_into().ok().map(u64::from_le_bytes)
    }
    fn encode_commit_mark(kind: u8, commit: u64, mark: super::RetentionMark) -> Vec<u8> {
        [
            &[kind][..],
            &commit.to_le_bytes(),
            &mark.boot.to_stored(),
            &mark.evictions.to_le_bytes(),
        ]
        .concat()
    }
    fn decode_commit_mark(rest: &[u8]) -> Option<(u64, super::RetentionMark)> {
        let (commit, rest) = rest.split_first_chunk::<8>()?;
        let (boot, evictions) = rest.split_first_chunk::<33>()?;
        let evictions: [u8; 8] = evictions.try_into().ok()?;
        Some((
            u64::from_le_bytes(*commit),
            super::RetentionMark {
                boot: core_base::fingerprint::Id::from_stored(boot)?,
                evictions: u64::from_le_bytes(evictions),
            },
        ))
    }
    pub fn applied_retained(commit: u64, mark: super::RetentionMark) -> Vec<u8> {
        encode_commit_mark(APPLIED, commit, mark)
    }
    /// Parses either legacy 8-byte `APPLIED(commit)` (`retained = None`) or 48-byte `APPLIED(commit, RetentionMark)`.
    pub fn applied_of(rest: &[u8]) -> Option<(u64, Option<super::RetentionMark>)> {
        if rest.len() == 8 {
            return commit_of(rest).map(|c| (c, None));
        }
        decode_commit_mark(rest).map(|(c, m)| (c, Some(m)))
    }
    pub fn beyond(commit: u64, mark: super::RetentionMark) -> Vec<u8> {
        encode_commit_mark(BEYOND, commit, mark)
    }
    pub fn beyond_of(rest: &[u8]) -> Option<(u64, super::RetentionMark)> {
        decode_commit_mark(rest)
    }
    pub fn refused(commit: u64, count: usize) -> Vec<u8> {
        let count = u32::try_from(count).unwrap_or(u32::MAX).to_le_bytes();
        [&[REFUSED][..], &commit.to_le_bytes(), &count].concat()
    }
    /// The commit number and the count of a [`REFUSED`] frame (after its kind byte).
    pub fn refused_of(rest: &[u8]) -> Option<(u64, u32)> {
        let (commit, count) = rest.split_first_chunk::<8>()?;
        Some((
            u64::from_le_bytes(*commit),
            u32::from_le_bytes(count.try_into().ok()?),
        ))
    }
    pub fn piece(ask: &[u8], piece: &[u8]) -> Vec<u8> {
        let len = u32::try_from(ask.len()).unwrap_or(u32::MAX).to_le_bytes();
        [&[PIECE][..], &len, ask, piece].concat()
    }
    /// The ask and the piece of a piece's frame (after its kind byte); `None` when the length does not fit.
    pub fn split_piece(rest: &[u8]) -> Option<(&[u8], &[u8])> {
        let (len, rest) = rest.split_first_chunk::<4>()?;
        let len = usize::try_from(u32::from_le_bytes(*len)).ok()?;
        rest.split_at_checked(len)
    }
    /// The ask of an ask's frame.
    pub fn ask_of(frame: &[u8]) -> Option<&[u8]> {
        frame.strip_prefix(&[ASK])
    }
    /// True for the frame of a piece that answers `ask`.
    pub fn answers(frame: &[u8], ask: &[u8]) -> bool {
        let piece = frame.strip_prefix(&[PIECE]).and_then(split_piece);
        piece.is_some_and(|(of, _)| of == ask)
    }
}

/// The loop's answer to an ask of the Gate that no piece kept here answers yet: the ask goes to the machine that sent
/// the row, and the row waits for its answer.
const PIECE_ASKED: &str =
    "asked the machine that sent the row for its large bytes: the piece comes back in a later turn";

/// Why a machine is owed the whole vault: the hand-over it applied left rows out.
const LEFT_OUT_OWES: &str = "a hand-over left rows out: their large bytes could not be read here";
/// Why a machine is owed the whole vault: it said it refused units of a hand-over.
const REFUSED_OWES: &str = "the other machine refused units of a hand-over";

/// The mesh intake budget for one turn. A single larger frame can still make progress.
const MAX_INBOUND_TAKE_BYTES: usize = 8 * 1024 * 1024;
/// Yield between runs or peers once a line at the door has waited through a slice.
const HANDOVER_SLICE: Duration = Duration::from_millis(20);
/// How long an ask may go without progress before asking again.
const ASK_IN_FLIGHT_TIMEOUT: Duration = Duration::from_secs(30);
/// The bytes a second that a slow path carries, and the most large bytes asked of one machine at a time (one piece may
/// be larger): the rows of one lot can name far more than either machine should hold in memory.
const SLOW_PATH_BYTES: u64 = 64 * 1024;
const PIECES_ASKED_BYTES: u64 = 8 * 1024 * 1024;

fn bulk_piece_key(ask: &[u8]) -> [u8; 32] {
    core_base::fingerprint::file_hash(ask)
}

fn asked_bytes(ask: &[u8]) -> u64 {
    core_replica::decode_ask(ask).map_or(0, |ask| ask.len)
}

/// What one machine is asked for by the rows that wait here: the asks on their way to it, those owed to it, and the
/// large bytes that both ask for.
struct Asking<'a> {
    on_the_way: &'a BTreeMap<Vec<u8>, Instant>,
    owed: &'a mut Vec<Vec<u8>>,
    bytes: u64,
}

impl<'a> Asking<'a> {
    fn of(on_the_way: &'a BTreeMap<Vec<u8>, Instant>, owed: &'a mut Vec<Vec<u8>>) -> Asking<'a> {
        let queued = owed.iter().filter_map(|frame| frame::ask_of(frame));
        let bytes = on_the_way
            .keys()
            .map(Vec::as_slice)
            .chain(queued)
            .fold(0u64, |sum, ask| sum.saturating_add(asked_bytes(ask)));
        Asking {
            on_the_way,
            owed,
            bytes,
        }
    }

    /// Owes `ask` to that machine, unless it is asked already or enough bytes are.
    fn add(&mut self, ask: &[u8]) {
        let message = frame::of(frame::ASK, ask);
        let with_this = self.bytes.saturating_add(asked_bytes(ask));
        if !self.on_the_way.contains_key(ask)
            && !self.owed.contains(&message)
            && (self.bytes == 0 || with_this <= PIECES_ASKED_BYTES)
        {
            self.owed.push(message);
            self.bytes = with_this;
        }
    }
}

/// Notes the asks among `frames`, which the path took now. Their answers come one behind the other, so each is on its
/// way from the moment a slow path has carried the bytes asked for before it and its own.
fn note_asks(on_the_way: &mut BTreeMap<Vec<u8>, Instant>, frames: &[Vec<u8>]) {
    let now = Instant::now();
    let mut bytes = on_the_way
        .keys()
        .fold(0u64, |sum, ask| sum.saturating_add(asked_bytes(ask)));
    for ask in frames.iter().filter_map(|frame| frame::ask_of(frame)) {
        bytes = bytes.saturating_add(asked_bytes(ask));
        let carried = Duration::from_secs(bytes / SLOW_PATH_BYTES);
        on_the_way.insert(ask.to_vec(), now + carried);
    }
}

/// True for a refusal that stands for good: the row was deleted or erased here, or a removed machine wrote it. Its
/// sender has nothing to hand over again. Any other may pass at a later hand-over.
fn is_settled(refusal: &Refusal) -> bool {
    [
        core_memory::words::ROW_DELETED,
        core_memory::words::ROW_ERASED,
        core_replica::words::WRITTEN_AFTER_REMOVAL,
    ]
    .contains(&refusal.word)
}

/// The log's line for the units of `from` that the Gate refused: how many, and each word with its count. A refusal's
/// `why` is left out, because it may tell of what a row holds.
fn refusals_told(from: MachineId, refused: &[Refusal]) -> String {
    let mut words = BTreeMap::new();
    for refusal in refused {
        let kind = if is_settled(refusal) {
            "settled"
        } else {
            "retryable"
        };
        *words.entry((kind, refusal.word.as_str())).or_insert(0) += 1;
    }
    let words: Vec<_> = words
        .iter()
        .map(|((kind, word), count)| format!("{kind} {word}={count}"))
        .collect();
    format!(
        "host.receive: refused {} units of the machine {}: {}",
        refused.len(),
        &from.0.to_hex()[..12],
        words.join(", ")
    )
}

/// The path as the Gate holds it: what the Gate sends itself (Replica's retry of an exchange, an erase's marks) leaves
/// framed as units. The Gate takes nothing from the path; the host takes and hands in.
struct UnitFrames(SharedPath);

impl Port for UnitFrames {
    fn send(&mut self, from: MachineId, to: MachineId, units: Vec<Vec<u8>>) -> Result<(), Refusal> {
        self.0.send(
            from,
            to,
            units
                .iter()
                .map(|unit| frame::of(frame::UNIT, unit))
                .collect(),
        )
    }
    fn take(&mut self, _at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        Vec::new()
    }
}

impl Opening {
    /// The base host on this machine: its clock, its random numbers, no path to another machine, a network that
    /// reaches no destination, no pack, and a vault whose Owner holds the key on this machine when the
    /// folder is empty.
    pub fn on_this_machine(data: PathBuf, keys: PathBuf) -> Opening {
        Opening {
            data,
            keys,
            start: Start::OwnersKey,
            first_person: String::new(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            forms: Vec::new(),
            clock: Arc::new(SystemClock),
            random: Arc::new(OsRandom),
            path: SharedPath::new(NoPath),
            network: Network::reaching_nothing(),
            ports: Ports::default(),
            line_raise_allowed: false,
            carriage: Carriage::default(),
            recovery_kit: Vec::new(),
            beside: Vec::new(),
            speakers: outside::Speakers::default(),
            read_wait: core_store::DEFAULT_READ_WAIT,
            embedders: BTreeMap::new(),
            native: None,
        }
    }
}

/// Fills every declared port that has an operation which leaves the vault, and the core's own port of a login's use,
/// with `port`; a name the opener filled keeps the opener's value. The names are read from the declarations handed
/// in: no list of ports is kept by hand. A port with an awaited send (the act that sends waits for the far side's
/// answer: a model call) sends its effects beside the host's loop ([`outside::Beside`]) once that loop serves
/// (`serving`), so the loop serves the door and the other machines while the far side works.
fn fill_leaving_ports(
    outside: &mut BTreeMap<Name, Arc<dyn OutsidePort + Send + Sync>>,
    compiled: &[Declaration],
    port: Arc<dyn OutsidePort + Send + Sync>,
    serving: &Arc<AtomicBool>,
    allow_linux_scope_http: bool,
) {
    let beside: Arc<dyn OutsidePort + Send + Sync> =
        Arc::new(outside::Beside::new(port.clone(), serving.clone()));
    let leaving = compiled.iter().flat_map(|d| &d.ports_offered).filter(|p| {
        (allow_linux_scope_http || p.name.as_str() != "linux-scope.host")
            && p.operations.iter().any(PortOperation::leaves_vault)
    });
    for (name, awaited) in leaving
        .map(|p| {
            (
                p.name.clone(),
                p.operations.iter().any(PortOperation::is_awaited_send),
            )
        })
        .chain([(OUTSIDE_USE, false)])
    {
        outside.entry(name).or_insert_with(|| {
            if awaited {
                beside.clone()
            } else {
                port.clone()
            }
        });
    }
}

/// One open vault on this machine, and the values the host reads the world through.
/// Where the kept file of the turns that came in stands ([`CAME_IN_FILE`]).
#[derive(Default)]
struct CameInFile {
    file: PathBuf,
    /// The commit the file is written through.
    through: u64,
    /// The commit its first line names.
    from: u64,
    /// The turn lines it holds.
    lines: usize,
}

/// What a kept file of the turns that came in holds ([`CAME_IN_FILE`]): the commit after which it holds every turn
/// that came in, the commit it is written through, and the turns, each with the commit that took it in. Read up to
/// its last whole `through` line: a file cut short gives what stands before the cut; one that does not begin with a
/// whole `from` line gives nothing.
fn read_came_in(file: &Path) -> Option<(u64, u64, Vec<(u64, core_rows::store::RowKey)>)> {
    let text = std::fs::read_to_string(file).ok()?;
    let mut lines = text.split_inclusive('\n');
    let from: u64 = lines
        .next()?
        .strip_suffix('\n')?
        .strip_prefix("from ")?
        .parse()
        .ok()?;
    let (mut through, mut kept, mut pending) = (from, Vec::new(), Vec::new());
    for line in lines {
        // a line with no end is cut short: what stands before it is read
        let Some(line) = line.strip_suffix('\n') else {
            break;
        };
        if let Some(at) = line.strip_prefix("through ") {
            let Ok(at) = at.parse() else { break };
            through = at;
            kept.append(&mut pending);
        } else {
            let Some((seq, key)) = line.split_once(' ') else {
                break;
            };
            let (Ok(seq), Some(key)) = (seq.parse(), core_base::hex::decode_vec_any_case(key))
            else {
                break;
            };
            pending.push((
                seq,
                core_rows::store::RowKey::new(core_rows::conversation::TABLE_TURN, key),
            ));
        }
    }
    Some((from, through, kept))
}

pub struct Host {
    gate: Gate,
    ask_notifier: Option<Arc<ask_notifier::AskNotifier>>,
    secret_hands: secret_hands::SecretHands,
    native: Option<Arc<native_serving::NativeServing>>,
    started_as: Option<door::inherited::Run>,
    clock: Arc<dyn Clock + Send + Sync>,
    path: SharedPath,
    /// The moment each challenge handed out was made for, until its call comes in or its window ends.
    asked: challenges::HostChallenges,
    /// Close direct admission before draining workers and handing over the door.
    stopping: Arc<AtomicBool>,
    /// While a door stops, and at no other time: the challenges it handed out behind its stop, oldest first, each
    /// with when. A supplied door waits a while for their proofs (`Host::awaits_proof` of [`door`]).
    asked_behind_stop: Option<Vec<(CallId, Instant)>>,
    /// The verbs whose place is read from their input (`PlaceFrom::Input`), from the core's declaration and the
    /// ones handed in: the door puts the call's place in such a call's frame, as the core's own calls do.
    place_from_input: BTreeSet<Name>,
    /// The declarations of the packs this program links (`Opening::compiled`): linked, not installed.
    linked: Vec<Declaration>,
    /// The forms the door reads a verb's arguments and output through, walked once at open.
    forms: Arc<forms::Forms>,
    vault_ids: vault_ids::VaultIds,
    report_intake: Option<report_intake::State>,
    carriage: Carriage,
    /// The machines the loop offers this machine's units to (the stand-in beside `meet_paired`).
    met: BTreeSet<MachineId>,
    /// For each machine met: the commit it said it applied this machine's units of, the commit they were last handed
    /// at while that word is not in, and the pause after the path refused it.
    handed: BTreeMap<MachineId, Handed>,
    /// The frames owed to a machine with the next hand-over: this machine's asks for large bytes, and this machine's
    /// answers to that machine's asks. Kept while the path refuses that machine.
    owed: BTreeMap<MachineId, Vec<Vec<u8>>>,
    /// The pieces each machine answered this machine's asks with, by ask, kept until the run they serve lands.
    pieces: BTreeMap<MachineId, BTreeMap<Vec<u8>, Vec<u8>>>,
    /// The asks the path took whose piece is not here yet, by the machine asked, each with the moment it is on its way
    /// from ([`ASK_IN_FLIGHT_TIMEOUT`]). An ask that did not leave yet is in `owed` alone.
    asks_in_flight: BTreeMap<MachineId, BTreeMap<Vec<u8>, Instant>>,
    /// For a run waiting on bulk: bytes received from its peer and when the count last advanced.
    peer_bulk_progress: BTreeMap<MachineId, (u64, Instant)>,
    /// For each sender, its last run whose rows wait for a piece asked of it (with the sender's commit it was handed
    /// at, when named): handed in again in the turn its pieces arrive, and replaced by its next run. A lot that goes
    /// on with the same hand-over replaces nothing: it is added when it waits too.
    waiting: BTreeMap<MachineId, Run>,
    /// Runs not handed in before yielding to the door, ahead of the next turn's arrivals.
    pending_runs: VecDeque<Run>,
    /// Waiting runs still due a turn, even if their peer answered only one of several asks.
    pending_again: BTreeSet<MachineId>,
    /// How far each machine's split hand-over came. A lot that does not follow the one before it gives no run to the
    /// Gate.
    incoming: handover::Incoming,
    /// What arrived while a turn yielded to the door and waits, in its order, for a whole one: bulk
    /// ([`handover::few_of`]). And what came of a machine behind the end of its split hand-over, for the next turn.
    kept_back: Vec<(MachineId, Vec<u8>)>,
    /// Where the next turn's hand-overs start among the machines met.
    next: usize,
    /// What other machines hand to this machine's door, when the host hears them there ([`Host::hear_at_door`]).
    given: Option<outside::Given>,
    /// Whether to try stating the machine's keys, and the commit it last tried at.
    /// An open-only unit must not generate a receiving key on first use.
    keys_pending: bool,
    keys_tried_at: Option<(u64, core_base::fingerprint::Id)>,
    /// The text of the recovery kit of the vault this open made, until the opener takes it.
    kit: Option<Zeroizing<String>>,
    /// Only while serving: slice hand-overs and send awaited effects beside the loop.
    serving: Arc<AtomicBool>,
    /// The kept file of the turns that came in ([`CAME_IN_FILE`]); with the commit it is written through, the commit
    /// its first line names, and the turn lines it holds.
    came_in: CameInFile,
    /// Who each key speaks for, as the Gate's People's part stands: written when the commit moved, before each tick
    /// and each call ([`Host::speakers_now`]).
    speakers: outside::Speakers,
    /// The step profile's observer the opener handed the Gate (`Ports::steps`; row step-profile-of-notes-find-and-create):
    /// the door takes a handle of it for each line it reads and says each recorded call's steps
    /// ([`door::STEP_PROFILE_VAR`]). `None` where the host has no steady clock.
    steps: Option<Arc<core_rows::time::StepObserver>>,
    /// The step profile was on from the first instant of the start ([`door::STEP_PROFILE_VAR`]).
    profile_from_start: bool,
    /// The calls of the `calls` line now answered, recorded by the step profile.
    items: Vec<core_rows::time::StepHandle>,
    outside_ports: Vec<Arc<dyn OutsidePort + Send + Sync>>,
    /// Bound address of the live WebSocket door while serving, if bound.
    ws_bound: Option<String>,
    /// Bound loopback address of the live HTTP MCP door while serving, if bound.
    mcp_http_bound: Option<String>,
    /// Keys directory of this host (holds `waiting_pairings.json` when pairing answers wait for
    /// an Owner press).
    keys_dir: PathBuf,
    /// Dynamic door-to-door peer path when the opener gave a `DoorPath` (`Host::use_door_path`).
    door_path: Option<outside::DoorPath>,
    /// The paths that admit peers by the vault's live machine roster (`Host::follow_roster`): each is handed the Gate
    /// at the start of every turn, judges its peers by it and cuts the ones that fell out.
    roster_followers: Vec<Box<dyn outside::FollowsRoster>>,
    #[cfg(feature = "iroh")]
    iroh_join: Option<door::ws_machine::JoinDesk>,
    /// Absolute path of this host's own Owner Unix door while serving, returned to newly joined
    /// machines over the outside door so the two link over their doors without a restart.
    owner_door_path: Option<PathBuf>,
    /// What serves the vault's embedder (local supervised or remote HTTPS), whenever `ports.embedder` was not supplied
    /// directly: it follows the role before each tick, so that the tick fills through what the role names now.
    home_embedder: Option<Arc<outside::home_embedder::HomeEmbedder>>,
}

/// The bytes live on this program's heap ([`heap::live_and_peak`]), as the step profile's phases read them.
fn heap_live() -> u64 {
    heap::live_and_peak().0
}

/// A hand-over whose word is not in yet ([`Handed::flying`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PassKind {
    Full,
    Changes,
    Beyond(RetentionMark),
}

struct Flown {
    wants: Option<core_base::fingerprint::Id>,
    owes: Option<&'static str>,
    by: Option<Arc<JudgedBy>>,
    kind: PassKind,
}

/// What the loop knows of its hand-overs to one machine. Its progress with that machine is `applied`, and that moves
/// on the other machine's own word alone: a path that took the units says only that they left.
#[derive(Default)]
struct Handed {
    sending: Option<handover::Sending>,
    /// A new link to that machine came up: what was asked on the one before it is answered by nobody.
    relinked: bool,
    /// Latest commit announced, including a partial lot the path refused.
    handing: Option<u64>,
    /// The commit number of this machine up to which the other machine holds what it is handed: the hand-over it
    /// said its Gate applied ([`frame::APPLIED`]), or a commit at which the Gate handed it nothing.
    applied: Option<u64>,
    /// The mark of the other machine's wants at `applied` (`core_replica::wants_mark`): while it holds, the next
    /// hand-over is only what changed since `applied` (`Gate::units_since`).
    applied_wants: Option<core_base::fingerprint::Id>,
    /// What the units of the hand-over at `applied` were judged by, when it left in lots: once only the wants moved,
    /// the pass over the whole vault leaves out what the other machine holds from it.
    applied_by: Option<Arc<JudgedBy>>,
    /// Receiver's [`RetentionMark`] confirmed when it applied `applied`. Required alongside
    /// `applied_by` before `outgoing_beyond` may skip held rows.
    applied_retained: Option<RetentionMark>,
    /// What the other machine is owed beyond the rows changed since `applied`, and why: the hand-over it applied left
    /// rows out (their large bytes could not be read here) or it said it refused units of it ([`frame::REFUSED`]).
    /// While it stands, the next hand-over passes over the whole vault, until one is applied that owes nothing.
    applied_owes: Option<&'static str>,
    /// The hand-overs the path took whose word is not in yet, by the commit they were handed at (the newest is at
    /// `sent`): the mark of the wants their units were judged by, what each leaves owed and why, and the wants. The other
    /// machine's word for any of them moves `applied` there with these (each hand-over holds every row changed
    /// since `applied` when it left): under a stream of commits a newer one has left before the word for an older
    /// one is in. At most [`FLYING_KEPT`], the newest.
    flying: BTreeMap<u64, Flown>,
    /// The commit number this machine's units were last handed at and the path took them; none since the path last
    /// refused.
    sent: Option<u64>,
    /// While the other machine's word for `sent` is not in: the wait until the same units are handed again (doubled
    /// with each hand-over in a row at one commit, as the pause below), and the moment it ends.
    again_ms: u64,
    again_at: u64,
    /// The pause after the path's last refusal (0: it did not refuse the last try), and the moment of the next try.
    pause_ms: u64,
    retry_at: u64,
    /// How many hand-overs of a few changes in a row held the loop longer than the door's quiet lasts. From
    /// [`handover::SLOW`] on (the other machine's door is far away, or the few widened to a large lot) the next few
    /// wait as a large lot does, so that a line at the door does not wait behind each of them.
    slow: u8,
}

/// The hand-overs to one machine kept while its word for them is not in ([`Handed::flying`]): a word for an older one
/// moves nothing, as a word for no hand-over.
const FLYING_KEPT: usize = 64;

impl Handed {
    /// The moment the loop turns for this machine again with no new commit: the end of the pause after a refusal, or
    /// of the wait for the other machine's word for a lot or at `commit`.
    fn next_try(&self, commit: u64) -> Option<Moment> {
        if let Some(lot) = &self.sending {
            return Some(Moment(lot.next_try()));
        }
        match self.sent {
            None => (self.retry_at > 0).then_some(Moment(self.retry_at)),
            Some(sent) => (self.applied < Some(sent) && self.applied != Some(commit))
                .then_some(Moment(self.again_at)),
        }
    }
}

/// One run that arrived: its sender, the sender's commit number it was handed at (when the sender named one), and
/// its units.
struct Run {
    from: MachineId,
    at: Option<u64>,
    units: Vec<Vec<u8>>,
    split: bool,
    beyond: Option<RetentionMark>,
    /// Receiver's [`RetentionMark`] sampled when this run first entered `take_in` (survives
    /// waiting-for-piece retries so mid-run evictions never produce a trusted retention mark).
    start_mark: Option<Option<RetentionMark>>,
}

/// What one turn of the loop did.
#[derive(Clone, Debug)]
pub struct Turn {
    pub received: Vec<(MachineId, ReceiveReport)>,
    pub tick: TickReport,
    /// What the turn handed each machine: the number of units, or the path's refusal. A machine that was owed
    /// nothing, or whose pause after a refusal lasts, is not named.
    pub sent: Vec<(MachineId, Result<usize, Refusal>)>,
    /// How each hand-over of the turn was found: only the rows changed since the commit that machine applied, or a
    /// pass over the whole vault and why, with the rows passed over (`core_gate::receive::Pass`).
    pub passes: Vec<(MachineId, Pass)>,
    /// How long each part of the turn took: carrying in what other machines handed, the tick, carrying out.
    pub took: [Duration; 3],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenMode {
    MakeOnEmpty,
    ExistingOnly,
}

impl Host {
    /// Opens the vault in the folders given; on an empty folder, makes it.
    pub fn open(opening: Opening) -> Result<Host, Refusal> {
        Self::open_with_forms(opening, OpenMode::MakeOnEmpty, |_, _| {})
    }

    // Let code mode use the same forms as the door, before the Gate takes its ports.
    fn open_with_forms(
        opening: Opening,
        mode: OpenMode,
        configure: impl FnOnce(&mut Ports, Arc<forms::Forms>),
    ) -> Result<Host, Refusal> {
        let Opening {
            data,
            keys,
            start,
            first_person,
            compiled,
            bodies,
            forms,
            clock,
            random,
            path,
            network,
            mut ports,
            line_raise_allowed,
            carriage,
            recovery_kit,
            beside,
            speakers,
            read_wait,
            embedders,
            native,
        } = opening;
        let mut keystore = Keystore::open(&keys)?;
        // The first recovery root of a vault this open makes (start A) is a kit's. Its seed is drawn here; its two
        // keys are held in memory for the rooting's proof of possession and are in no file of the keystore; its text
        // is written where the Owner said before anything is made.
        let kit = matches!((mode, &start), (OpenMode::MakeOnEmpty, Start::OwnersKey))
            .then(|| Zeroizing::new(random.draw(b"recovery kit")));
        let (mut recovery_root, mut kit_key, mut files) =
            (RecoveryRoot::MadeHere, None, KitFiles::default());
        if let Some(seed) = &kit {
            let (root, second) = keystore.hold_kit(seed);
            (recovery_root, kit_key) =
                (RecoveryRoot::Held { root, second }, keystore.public(&root));
            for at in recovery_kit {
                write_kit(&at, &kit_text(seed)).map_err(|e| {
                    Refusal::new(
                        RECOVERY_KIT_NOT_WRITTEN,
                        format!(
                            "the recovery kit was not written to {}: {e}; no vault was made",
                            at.display()
                        ),
                    )
                })?;
                files.made.push(at);
            }
        }
        let core = core_gate::tables::core_decl()?;
        let place_from_input = core
            .verbs
            .iter()
            .chain(compiled.iter().flat_map(|d| &d.verbs))
            .filter(|v| v.place == core_pack_api::PlaceFrom::Input)
            .map(|v| v.name.clone())
            .collect();
        let vault_ids = vault_ids::VaultIds::default();
        let forms = Arc::new(vault_ids.bind(forms::Forms::of(&core, &compiled, &forms)));
        configure(&mut ports, forms.clone());
        let ask_notifier = ports.notifier.is_none().then(|| {
            let notifier = Arc::new(ask_notifier::AskNotifier::new());
            ports.notifier = Some(notifier.clone());
            notifier
        });
        let secret_hands = secret_hands::SecretHands::new(&keys, &data, clock.clone());
        ports
            .sandbox
            .get_or_insert_with(|| Box::new(secret_hands.sandbox()));
        ports
            .reveal_recipient
            .get_or_insert_with(|| Box::new(secret_hands.reveal_recipient()));
        let home_embedder = ports.embedder.is_none().then(|| {
            Arc::new(outside::home_embedder::HomeEmbedder::of(
                embedders,
                network.clone(),
            ))
        });
        if let Some(home) = &home_embedder {
            ports.embedder = Some(home.clone());
        }
        ports.clock = Some(clock.clone());
        ports.path = Some(Box::new(UnitFrames(path.clone())));
        ports
            .steady
            .get_or_insert_with(|| Arc::new(SteadyStd::started_now()));
        // The step profile's observer is always there; it reads the clock only while the profile is on
        // ([`door::STEP_PROFILE_VAR`] from the first instant, the Setting `machine.step_profile` from then on).
        if ports.steps.is_none() {
            ports.observe_steps_and_heap(Some(heap_live));
            if let Some(steps) = &ports.steps {
                steps.switch(false, None);
            }
        }
        let steps = ports.steps.clone();
        ports.phase("host_ports");
        let serving = Arc::new(AtomicBool::new(false));
        // The ports the opener names for it send beside the loop as well (a program that runs on this machine).
        for name in beside {
            if let Some(port) = ports.outside.remove(&name) {
                ports
                    .outside
                    .insert(name, Arc::new(outside::Beside::new(port, serving.clone())));
            }
        }
        // A host that reaches no destination fills no leaving port: the Gate then refuses a verb that needs one at
        // the call ("not available here"), before anything is journalled.
        if !network.leads_to.is_empty() {
            let allow_linux_scope_http = network.leads_to.contains_key("linux-scope.host");
            fill_leaving_ports(
                &mut ports.outside,
                &compiled,
                Arc::new(HttpPort::new(network).with_native(native.clone())),
                &serving,
                allow_linux_scope_http,
            );
        }
        let outside_ports: Vec<Arc<dyn OutsidePort + Send + Sync>> =
            ports.outside.values().cloned().collect();
        let linked = compiled.clone();
        let request = OpenArgs::new(StoreAt::Folder(data), keystore, clock.now())
            .compiled(compiled)
            .bodies(bodies)
            .ports(ports)
            .start(start)
            .first_person(first_person)
            .fresh(random)
            .recovery_root(recovery_root)
            .line_raise_allowed(line_raise_allowed);
        let gate = match mode {
            OpenMode::MakeOnEmpty => request.open(),
            OpenMode::ExistingOnly => Gate::open_existing(request),
        }?;
        // The kit is this vault's only when this open rooted the vault with it; over a vault that was there, the
        // files just made hold a seed of nothing and go.
        files.keep = kit_key.is_some() && gate.first_recovery_root() == kit_key;
        let kit = kit.filter(|_| files.keep).map(|seed| kit_text(&seed));
        let (met, handed, owed, pieces, waiting) = Default::default();
        let came_in = CameInFile {
            file: keys.join(CAME_IN_FILE),
            ..CameInFile::default()
        };
        vault_ids.refresh(&gate);
        let mut host = Host {
            gate,
            ask_notifier,
            secret_hands,
            native,
            vault_ids,
            report_intake: None,
            asked: challenges::HostChallenges::left_in(&keys, clock.clone()),
            stopping: Arc::default(),
            clock,
            path,
            started_as: None,
            asked_behind_stop: None,
            place_from_input,
            linked,
            forms,
            carriage,
            met,
            handed,
            owed,
            pieces,
            asks_in_flight: BTreeMap::new(),
            peer_bulk_progress: BTreeMap::new(),
            pending_runs: VecDeque::new(),
            pending_again: BTreeSet::new(),
            waiting,
            incoming: Default::default(),
            kept_back: Vec::new(),
            next: 0,
            given: None,
            keys_pending: mode == OpenMode::MakeOnEmpty,
            keys_tried_at: None,
            kit,
            serving,
            speakers,
            came_in,
            steps,
            profile_from_start: false,
            items: Vec::new(),
            outside_ports,
            ws_bound: None,
            mcp_http_bound: None,
            keys_dir: keys,
            door_path: None,
            roster_followers: Vec::new(),
            #[cfg(feature = "iroh")]
            iroh_join: None,
            owner_door_path: None,
            home_embedder,
        };
        host.gate.wait_reads_for(read_wait);
        host.take_back_came_in();
        host.speakers_now();
        Ok(host)
    }

    /// At open: the turns that came in before, as the kept file holds them, handed back to the Gate
    /// ([`core_gate::Gate::take_back_came_in`]), and the file written whole again from the Gate's list.
    fn take_back_came_in(&mut self) {
        if let Some((from, through, kept)) = read_came_in(&self.came_in.file) {
            self.gate.take_back_came_in(from, through, kept);
        }
        self.write_came_in();
    }

    /// The kept file written whole from the Gate's list of the turns that came in (written, then moved in place).
    fn write_came_in(&mut self) {
        let (from, list) = self.gate.came_in_after(0);
        // The last commit on the disk: a plain read's commit that waits is named by no mark outside the Store.
        let through = self.gate.durable_seq();
        let mut text = format!("from {from}\n");
        for (seq, key) in &list {
            text.push_str(&format!("{seq} {}\n", core_base::hex::encode(&key.key)));
        }
        text.push_str(&format!("through {through}\n"));
        let new = self
            .came_in
            .file
            .with_extension(format!("{}.new", std::process::id()));
        if std::fs::write(&new, text).is_ok() && std::fs::rename(&new, &self.came_in.file).is_ok() {
            self.came_in = CameInFile {
                file: self.came_in.file.clone(),
                through,
                from,
                lines: list.len(),
            };
        } else {
            let _ = std::fs::remove_file(&new);
        }
    }

    /// After a receive: the turns that came in since the kept file was written through, appended with the commit now.
    /// The Gate's list cut since, the file over [`core_gate::CAME_IN_MOST`] lines, or an append that fails: written
    /// whole again.
    fn keep_came_in(&mut self) {
        self.vault_ids.refresh(&self.gate);
        // The last commit on the disk: a plain read's commit that waits is named by no mark outside the Store.
        let through = self.gate.durable_seq();
        if through == self.came_in.through {
            return;
        }
        let (from, new) = self.gate.came_in_after(self.came_in.through);
        if from != self.came_in.from || self.came_in.lines + new.len() > core_gate::CAME_IN_MOST {
            self.write_came_in();
            return;
        }
        let mut text = String::new();
        for (seq, key) in &new {
            text.push_str(&format!("{seq} {}\n", core_base::hex::encode(&key.key)));
        }
        text.push_str(&format!("through {through}\n"));
        let appended = std::fs::OpenOptions::new()
            .append(true)
            .open(&self.came_in.file)
            .and_then(|mut f| f.write_all(text.as_bytes()));
        match appended {
            Ok(()) => {
                self.came_in.through = through;
                self.came_in.lines += new.len();
            }
            Err(_) => self.write_came_in(),
        }
    }

    /// The text of the recovery kit of the vault this open made, once: the kit's seed is in no file this program
    /// chose, so the opener hands this text to the Owner (or names files at open, [`Opening::recovery_kit`]).
    /// `None` when this open made no vault with an Owner's key, and after the first take.
    pub fn take_recovery_kit(&mut self) -> Option<Zeroizing<String>> {
        self.kit.take()
    }

    /// The challenge a caller's key signs for the call `call`. The moment it is made for is kept for that call, until
    /// it comes in or the challenge's window ends ([`challenges`]): the proof is checked against the challenge of that
    /// moment.
    // TRIAL[host-4]: the Gate keeps nothing between a host's two steps (the mark gate-g6-1 of `core-gate`), so the host keeps the moment of each challenge until its call comes in; brief 22 (the Gate's entries) moves this behind `call`.
    pub fn challenge(&mut self, call: CallId) -> Challenge {
        let times = self.clock.now();
        self.asked.insert(call, times);
        if let Some(handed_out) = &mut self.asked_behind_stop {
            handed_out.push((call, Instant::now()));
        }
        self.gate.challenge_for(call, times)
    }

    /// Carries one call in and its answer out. The clock is read here, at the dispatch: the Gate judges the call and
    /// dates its rows and its receipt at this moment. The moment its challenge was made for (when one was asked)
    /// names only the challenge its proof is checked against.
    pub fn call(&mut self, req: CallReq) -> CallAnswer {
        self.dispatch(req, false).0
    }

    /// Objective 52: the core asks its port `store.tier_of` of the page `asked` and tells `mover` what it was told, at
    /// this moment of the clock (`Gate::ask_tier_of`): how many things the mover was told of.
    pub fn ask_tier_of(
        &mut self,
        asked: &core_pack_api::tier_of::Asked,
        mover: &mut dyn core_gate::tier_of::Mover,
    ) -> Result<usize, Refusal> {
        let times = self.clock.now();
        self.gate.ask_tier_of(asked, mover, times)
    }

    /// Objective 52: the vault's word index is let go with `one_by_one_most` the most documents an ask reads one by
    /// one while it is away (`Gate::let_go_of_word_index`, the laboratory's way to the answer above that limit): the
    /// bytes let go.
    #[doc(hidden)]
    pub fn let_go_of_word_index(&mut self, one_by_one_most: u64) -> Result<u64, Refusal> {
        self.gate.let_go_of_word_index(one_by_one_most)
    }

    /// Submit a quote-bound metered effect at the Gate check-in boundary.
    pub fn call_quoted(
        &mut self,
        req: CallReq,
        quoted: &core_gate::meter::QuotedEffect,
    ) -> CallAnswer {
        let times = self.clock.now();
        let asked = self.asked.remove(&req.call).unwrap_or(times);
        self.speakers_now();
        self.gate.call_quoted_asked_at(req, quoted, asked, times)
    }

    /// Reserve an issuer-local metered hold directly at the Gate.
    pub fn reserve_metered(
        &mut self,
        req: &CallReq,
        quote: &core_gate::meter::Quote,
    ) -> Result<core_gate::meter::Admission, Refusal> {
        let times = self.clock.now();
        self.gate.reserve_metered(req, quote, times)
    }

    /// Close a metered hold with verified measured or non-send evidence.
    pub fn finish_metered(
        &mut self,
        lease: &core_gate::meter::Lease,
        end: &core_gate::meter::End,
    ) -> Result<core_gate::types::Receipt, Refusal> {
        let times = self.clock.now();
        self.gate.finish_metered(lease, end, times)
    }

    /// Read the current metered state of `effect`, when a reservation exists.
    pub fn read_metered(
        &self,
        effect: core_base::fingerprint::Id,
    ) -> Result<Option<core_gate::meter::Reading>, Refusal> {
        let times = self.clock.now();
        self.gate.read_metered(effect, times)
    }

    /// The door's adjacent, separately proved reads. No read can change the
    /// speaking keys or redeem a pairing. Only the answered prefix consumes
    /// challenges; the door dispatches the rest after any nested call.
    pub fn recall_reads<F: FnOnce()>(
        &mut self,
        requests: &[CallReq],
        span: &(impl Fn(CallId, &Name) -> F + Sync),
    ) -> Option<Vec<CallAnswer>> {
        self.speakers_now();
        let answers = self.gate.recall_reads(
            requests,
            |call| {
                let now = self.clock.now();
                (self.asked.remove(&call).unwrap_or(now), now)
            },
            span,
        );
        self.vault_ids.refresh(&self.gate);
        answers
    }

    /// The acts the Gate asked the device of the caller of `call` to sign ([`core_gate::Gate::acts_to_sign`]), read by
    /// that caller alone: `presented` is its key's proof over the challenge THIS host made for `call`
    /// ([`Host::challenge`]), checked against that challenge's moment as a call's proof is.
    pub fn acts_to_sign(
        &mut self,
        call: CallId,
        presented: &core_people::Presented,
    ) -> Vec<core_vault::ActBody> {
        let asked = self.asked.remove(&call).unwrap_or_else(|| self.clock.now());
        self.gate.acts_to_sign(call, presented, asked)
    }

    /// One call proved by the key this machine signs with (the Owner's key on the Owner's own machine). `None`: this
    /// machine keeps no such key.
    // TRIAL[host-5]: `open` makes the Owner's key inside the keystore the host handed over and gives no handle back (the mark gate-j1-12 of `core-gate`), so only the Gate can sign with it; brief 22 says how a host holds the caller's key.
    pub fn call_with_this_machines_key(
        &mut self,
        call: CallId,
        verb: Name,
        input: Vec<u8>,
        place: Place,
    ) -> Option<CallAnswer> {
        let times = self.clock.now();
        let presented = self.gate.present_signing_key(call, times)?;
        self.speakers_now();
        let answer = self.gate.call(
            CallReq {
                call,
                verb: verb.clone(),
                input,
                presented,
                for_whom: None,
                place,
            },
            times,
        );
        self.vault_ids.refresh(&self.gate);
        self.meet_paired(&verb, &answer);
        self.follow_embedder_if_secret_changed(&verb, &answer);
        Some(answer)
    }

    /// Brings the Owner's own archive (`files`, as `replica.export` gave them) into this machine's empty copy, one
    /// opened to join later (`Start::Joining`): the Gate's own door (`Gate::bring_in_archive`), passed through.
    /// `presented` is the Owner's key over the challenge THIS host made for `call` ([`Host::challenge`]), and the
    /// bring-in runs at that challenge's moment. The host judges nothing: the Gate refuses a copy that holds a vault,
    /// a proof that is no key's signature over this copy's challenge, and an archive that is not that Owner's.
    pub fn bring_in_archive(
        &mut self,
        files: BTreeMap<String, Vec<u8>>,
        call: CallId,
        presented: &core_people::Presented,
    ) -> Result<core_replica::copies::BringInReport, Refusal> {
        let times = self.asked.remove(&call).unwrap_or_else(|| self.clock.now());
        let report = self.gate.bring_in_archive(files, call, presented, times);
        self.vault_ids.refresh(&self.gate);
        self.lend_peer_proof();
        report
    }

    /// The joining machine's side of a pairing: the offer shown on a machine of the vault is carried in, this machine's
    /// answer is carried out, to be redeemed there.
    // TRIAL[host-6]: the pairing's answer is a door of the Gate beside its four entries (`Gate::answer_pairing`), and without it no second machine ever holds the vault; brief 22 says whether it becomes a verb of `call` or stays a door.
    pub fn answer_pairing(&mut self, offer: &ChallengeBoundPin) -> Result<PairingAnswer, Refusal> {
        let answer = self.gate.answer_pairing(offer, self.clock.now())?;
        self.vault_ids.refresh(&self.gate);
        self.lend_peer_proof();
        self.met.insert(offer.shown_on);
        self.lend_peer_proof();
        Ok(answer)
    }

    /// The joining machine's side of a pairing using an existing key handle already stored in
    /// this host's keystore (e.g. the key proved on the outside door before opening the store).
    pub fn answer_pairing_with_key(
        &mut self,
        offer: &ChallengeBoundPin,
        key: core_secret::KeyHandle,
        device: core_machine::DeviceClass,
    ) -> Result<PairingAnswer, Refusal> {
        let answer = self
            .gate
            .answer_pairing_with_key(offer, key, device, self.clock.now())?;
        self.vault_ids.refresh(&self.gate);
        self.met.insert(offer.shown_on);
        self.lend_peer_proof();
        Ok(answer)
    }

    /// Registers the live door-to-door path so machines paired at the outside door can be reached
    /// immediately without restarting this host.
    pub fn use_door_path(&mut self, path: outside::DoorPath) {
        self.door_path = Some(path);
    }

    /// Hands a path that admits peers by the vault's live machine roster the Gate at the start of every turn from now
    /// on (the iroh path, OF-535: its handshake judges a peer by the roster, and a machine that falls out of it is cut
    /// in the turn after the commit that removed it).
    pub fn follow_roster(&mut self, follower: Box<dyn outside::FollowsRoster>) {
        self.roster_followers.push(follower);
        self.follow_rosters();
    }

    /// Each path that follows the roster judges its peers by the Gate; a machine a link to came up is met and handed
    /// what it is owed from the start, as a WebSocket peer link that installs is (a machine that dialed this one
    /// after this host opened again is in no list of this host's).
    fn follow_rosters(&mut self) {
        let mut linked = Vec::new();
        for follower in &self.roster_followers {
            linked.extend(follower.follow(&self.gate));
        }
        for machine in linked {
            self.meet(machine);
            self.handed.entry(machine).or_default().reset_for_relink();
        }
    }

    /// Registers (or updates) a peer machine's Unix door path, clears any stale unreachable
    /// backoff for it, and meets it so the next turn hands over immediately.
    pub fn register_peer_door(&mut self, machine: MachineId, door: PathBuf) {
        if let Some(path) = &self.door_path {
            path.peer(machine, door);
        }
        self.handed.remove(&machine);
        self.asks_in_flight.remove(&machine);
        self.peer_bulk_progress.remove(&machine);
        self.meet(machine);
    }

    /// True when this host's keystore holds a signing key that speaks for an Owner of the vault
    /// and can therefore sign `machine.redeem` directly without waiting for an Owner press.
    pub fn can_sign_redeem_here(&self) -> bool {
        self.gate.can_sign_owner_acts_here()
    }

    /// Secret-scrubbed diagnostic lines recorded by the host's index embedder.
    pub fn embedder_diagnostics(&self) -> Vec<String> {
        self.home_embedder
            .as_ref()
            .map_or_else(Vec::new, |home| home.diagnostics())
    }

    pub(crate) fn follow_embedder_if_secret_changed(&mut self, verb: &Name, answer: &CallAnswer) {
        if matches!(answer, CallAnswer::Done { .. })
            && matches!(
                verb.as_str(),
                "secret.take_back" | "secret.erase" | "secret.rotate"
            )
            && let Some(home) = &self.home_embedder
        {
            home.follow(&mut self.gate);
        }
    }

    /// One tick at the time the host reads.
    pub fn tick(&mut self, budget: TickBudget) -> TickReport {
        self.speakers_now();
        if let Some(home) = &self.home_embedder {
            home.follow(&mut self.gate);
        }
        // A lot waits for the end of the tick, on both machines: beside a hand-over what is due goes in slices.
        let hands_over = self.incoming.goes_on_now()
            || self.handed.values().any(|handed| handed.sending.is_some());
        self.gate
            .slice_what_is_due(hands_over.then_some(HANDOVER_SLICE));
        let report = self.gate.tick(self.clock.now(), budget);
        if let Some(native) = &self.native {
            native.keep_receipts(&report.receipts);
        }
        self.reconcile_report_intake();
        report
    }

    /// Applies any pending person-signed `gpu.machine.switch` request targeting THIS machine
    /// using this machine's own key (never ambient Owner authority).
    pub fn drive_machine_switch(&mut self) -> crate::outside::machine_switch::SwitchDriveOutcome {
        crate::outside::machine_switch::drive_pending(&mut self.gate, self.clock.now())
    }

    pub(crate) fn reconcile_report_intake(&mut self) {
        if self.report_intake.is_none() {
            self.report_intake = report_intake::State::load(&self.keys_dir);
        }
        if let Some(state) = &mut self.report_intake {
            state.reconcile(&mut self.gate, self.clock.as_ref());
        }
        self.vault_ids.refresh(&self.gate);
    }

    /// Effective value of `sandbox.unproven_fence.disclaim_responsibility` on this machine (`false`
    /// by default or when the sandbox pack is not installed).
    pub fn unproven_fence_disclaim_responsibility(&self) -> bool {
        matches!(
            self.gate.machine_setting_in_force(
                &pack_sandbox_runner::keys::UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY
            ),
            Some(core_pack_api::decls::setting::Value::Bool(true))
        )
    }

    /// Who each key speaks for and the effective `sandbox.unproven_fence.disclaim_responsibility`
    /// setting, read again from the Gate when its commit moved since the last read: a port that
    /// sends in this tick or call reads the vault as it stands.
    fn speakers_now(&self) {
        let seq = self.gate.seq();
        let machine = self.gate.machine();
        if self.speakers.stale_for(seq, machine) {
            let disclaim = self.unproven_fence_disclaim_responsibility();
            self.speakers
                .set_for_machine(seq, machine, self.gate.speaking_keys(), disclaim);
        }
    }

    /// Hands what has arrived for this machine to the Gate: one `receive` for each run of units of one sender, in the
    /// order they arrived. This entry has no way to the sending machine: a row that names large bytes this machine
    /// lacks waits (`ReceiveReport::waiting`), nothing of it written, until [`Host::receive_asking`] takes it.
    pub fn receive(&mut self) -> Vec<(MachineId, ReceiveReport)> {
        let arrived = self.arrived(Carry::All).0;
        let received = std::mem::take(&mut self.pending_runs)
            .into_iter()
            .chain(arrived)
            .map(|run| {
                if run.split {
                    // R3-01: Direct receive bypasses `take_in` retention-mark and wait tracking.
                    // Discard the split cut so later nonzero offsets or `END` on a subsequent
                    // `turn()` cannot certify an untracked prefix or skip unresolved waits.
                    self.incoming.discard(run.from);
                }
                (
                    run.from,
                    self.gate.receive(run.from, run.units, self.clock.now()),
                )
            })
            .collect();
        self.keep_came_in();
        self.lend_peer_proof();
        received
    }

    /// [`Host::receive`], with the way to the sending machine for the large bytes its rows name: `ask` carries one
    /// encoded ask to the machine named and gives back that machine's encoded piece ([`Host::piece_for`] there). A
    /// row then lands with its bytes in one commit or not at all; the Gate checks every piece, the carrier moves
    /// bytes only.
    pub fn receive_asking(
        &mut self,
        ask: &mut dyn FnMut(MachineId, &[u8]) -> Result<Vec<u8>, Refusal>,
    ) -> Vec<(MachineId, ReceiveReport)> {
        let arrived = self.arrived(Carry::All).0;
        let received = std::mem::take(&mut self.pending_runs)
            .into_iter()
            .chain(arrived)
            .map(|run| {
                let from = run.from;
                if run.split {
                    // R3-01: Direct receive bypasses `take_in` retention-mark and wait tracking.
                    self.incoming.discard(from);
                }
                let report =
                    self.gate
                        .receive_asking(from, run.units, self.clock.now(), &mut |bytes| {
                            ask(from, bytes)
                        });
                (from, report)
            })
            .collect();
        self.keep_came_in();
        self.lend_peer_proof();
        received
    }

    /// This machine's answer to one encoded ask of `peer` for a piece of the large bytes of a row: the Gate judges
    /// it on what this machine sends that peer now. The caller has proved `peer`, as for the machine it sends units to.
    pub fn piece_for(&self, peer: MachineId, ask: &[u8]) -> Result<Vec<u8>, Refusal> {
        self.gate.piece_for(peer, ask, self.clock.now())
    }

    /// Takes what the path holds for this machine: the units, as runs of one sender in the order they arrived (a run
    /// is named by the last commit its sender handed units of it at), and the senders whose pieces arrived. An ask of
    /// another machine is answered here by the Gate ([`Host::piece_for`]) and its piece is owed to that machine (a
    /// refused ask is answered with nothing); a piece is kept for the ask it answers only from a machine whose run
    /// waits for one here. Another machine's word that it applied a hand-over moves this machine's progress with it,
    /// when it names a hand-over that waits for that word and is newer than the one applied. What came of a split
    /// hand-over is one run of its machine, whether its end came or not. In a turn that yields to the door bulk is
    /// kept back for a whole turn ([`handover::few_of`]).
    fn arrived(&mut self, carry: Carry) -> (Vec<Run>, BTreeSet<MachineId>) {
        let now = self.clock.now();
        let mut runs: Vec<Run> = Vec::new();
        let mut answered = BTreeSet::new();
        let mut messages = std::mem::take(&mut self.kept_back);
        messages.extend(self.path.take_up_to(self.machine(), MAX_INBOUND_TAKE_BYTES));
        if carry == Carry::Few {
            (messages, self.kept_back) = handover::few_of(messages);
        }
        for (from, message) in messages {
            // A pending lot still needs its own end offset for LOT_APPLIED. Do not advance its
            // cut, or start the next hand-over, before the Gate sees that lot.
            if !handover::is_word(&message)
                && self
                    .pending_runs
                    .iter()
                    .chain(&runs)
                    .any(|run| run.split && run.from == from)
            {
                self.kept_back.push((from, message));
                continue;
            }
            match message.split_first() {
                Some((&frame::PART, rest)) => {
                    self.incoming.push(from, rest);
                    // A returning peer need not finish its own lot before ours starts.
                    if let Some(handed) = self.handed.get_mut(&from) {
                        handed.retry_at = 0;
                    }
                }
                Some((&frame::END, rest)) => {
                    runs.extend(self.incoming.end(from, rest));
                }
                Some((&frame::BEYOND, rest)) => {
                    if let Some((at, mark)) = frame::beyond_of(rest) {
                        self.incoming.note_beyond(from, at, mark);
                    }
                }
                Some((&frame::AT, at)) => {
                    self.incoming.discard(from);
                    let at_commit = frame::commit_of(at);
                    let beyond = at_commit.and_then(|c| self.incoming.take_beyond(from, c));
                    match runs.last_mut() {
                        Some(last) if !last.split && last.from == from => {
                            last.at = at_commit.or(last.at);
                            if beyond.is_some() {
                                last.beyond = beyond;
                            }
                        }
                        _ => runs.push(Run {
                            from,
                            at: at_commit,
                            units: Vec::new(),
                            split: false,
                            beyond,
                            start_mark: None,
                        }),
                    }
                }
                Some((&frame::APPLIED, rest)) => {
                    if let Some(handed) = self.handed.get_mut(&from)
                        && let Some((at, retained)) = frame::applied_of(rest)
                        && handed.accept_applied(at, retained)
                    {
                        self.gate.hold_feed_for(from, handed.applied, now.recording);
                        door::trace_commit("applied", from, at);
                    }
                }
                Some((&frame::BEYOND_STALE, rest)) => {
                    if let Some(handed) = self.handed.get_mut(&from)
                        && let Some(at) = frame::commit_of(rest)
                    {
                        handed.beyond_stale(at);
                    }
                }
                Some((&frame::LOT_APPLIED, rest)) => {
                    if let Some(handed) = self.handed.get_mut(&from) {
                        handed.lot_applied(rest, now);
                    }
                }
                Some((&frame::REFUSED, rest)) => {
                    if let Some(handed) = self.handed.get_mut(&from)
                        && let Some((at, _count)) = frame::refused_of(rest)
                    {
                        handed.refused(at);
                    }
                }
                Some((&frame::ASK, ask)) => self.answer_ask(from, ask, now),
                Some((&frame::PIECE, rest)) => {
                    if let Some((ask, piece)) = frame::split_piece(rest) {
                        if let Some(asks) = self.asks_in_flight.get_mut(&from) {
                            asks.remove(ask);
                        }
                        if self.waiting.contains_key(&from) {
                            let pieces = self.pieces.entry(from).or_default();
                            pieces.insert(ask.to_vec(), piece.to_vec());
                            answered.insert(from);
                        }
                    }
                }
                _ => {
                    let unit = match message.split_first() {
                        Some((&frame::UNIT, unit)) => unit.to_vec(),
                        _ => message,
                    };
                    match runs.last_mut() {
                        Some(last) if !last.split && last.from == from => last.units.push(unit),
                        _ => runs.push(Run {
                            from,
                            at: None,
                            units: vec![unit],
                            split: false,
                            beyond: None,
                            start_mark: None,
                        }),
                    }
                }
            }
        }
        runs.extend(self.incoming.lots());
        (runs, answered)
    }

    /// Owes `peer` the piece it asks for, when the Gate gives it one. An ask that came twice is answered once.
    fn answer_ask(&mut self, peer: MachineId, ask: &[u8], now: Times) {
        if self.path.is_bulk_in_flight(peer, bulk_piece_key(ask)) {
            return;
        }
        let owed = self.owed.entry(peer).or_default();
        if owed.iter().any(|frame| frame::answers(frame, ask)) {
            return;
        }
        if let Ok(piece) = self.gate.piece_for(peer, ask, now) {
            if let Some(handed) = self.handed.get_mut(&peer) {
                handed.gave_piece(now, piece.len());
            }
            owed.push(frame::piece(ask, &piece));
        }
    }

    /// The loop's side of `receive_asking`: each run that arrived, and each run held back whose sender's pieces
    /// arrived, is handed to the Gate with the pieces kept. An ask no kept piece answers is owed to the sender, the
    /// Gate is told the piece comes later (the row is not written), and the run is held back until the piece arrives.
    /// Once the Gate applied a run (it took or knew a unit of it, or refused one for good, and no row of it waits for a
    /// piece), this machine's word for it is owed to its sender: for the commit the run was handed at, or for a lot
    /// that is not its hand-over's last. What only waits here in memory is not said to be applied, so a sender hands it
    /// again to a machine that stopped before its Gate had it.
    fn carry_in(
        &mut self,
        carry: Carry,
        waiting: &impl Fn() -> bool,
    ) -> Vec<(MachineId, ReceiveReport)> {
        let slice_began = Instant::now();
        for (peer, handed) in &mut self.handed {
            if std::mem::take(&mut handed.relinked) {
                self.asks_in_flight.remove(peer);
                self.peer_bulk_progress.remove(peer);
            }
        }
        let (runs, answered) = self.arrived(carry);
        self.pending_runs.extend(runs);
        self.pending_again.extend(answered);
        if carry == Carry::All {
            let again = std::mem::take(&mut self.pending_again);
            self.pending_again = self.to_hand_in_again(again);
        } else if self.pending_runs.is_empty() {
            return Vec::new();
        }
        let now = self.clock.now();
        let mut received = Vec::new();
        let mut processed = 0usize;
        while !self.pending_runs.is_empty()
            || (carry == Carry::All && !self.pending_again.is_empty())
        {
            if processed >= 1 && waiting() && slice_began.elapsed() >= HANDOVER_SLICE {
                break;
            }
            let run = if let Some(run) = self.pending_runs.pop_front() {
                // A new hand-over supersedes the waiting run, but not another lot of it or
                // units handed beside it (an erase's marks).
                let beside = self.waiting.get(&run.from).is_some_and(|waits| {
                    waits.split && (run.at.is_none() || self.incoming.goes_on(&run))
                });
                if !beside {
                    self.waiting.remove(&run.from);
                    self.pending_again.remove(&run.from);
                }
                run
            } else {
                // Only after the new lots: a lot's word speaks for all that came before its end.
                let Some(from) = self.pending_again.pop_first() else {
                    break;
                };
                let Some(run) = self.waiting.remove(&from) else {
                    continue;
                };
                run
            };
            received.push(self.take_in(run, now));
            processed += 1;
        }
        self.owed.retain(|_, frames| !frames.is_empty());
        let waiting = &self.waiting;
        self.asks_in_flight
            .retain(|from, asks| !asks.is_empty() && waiting.contains_key(from));
        self.peer_bulk_progress
            .retain(|from, _| waiting.contains_key(from));
        self.keep_came_in();
        received
    }

    fn peer_bulk_making_progress(&mut self, peer: MachineId, now: Instant) -> bool {
        let bytes_in = self.path.peer_bulk_bytes_in(peer);
        let (prev_bytes, progressed_at) = self
            .peer_bulk_progress
            .get(&peer)
            .copied()
            .unwrap_or((0, now));
        if bytes_in > prev_bytes {
            self.peer_bulk_progress.insert(peer, (bytes_in, now));
            return true;
        }
        bytes_in > 0
            && bytes_in == prev_bytes
            && now.saturating_duration_since(progressed_at) < ASK_IN_FLIGHT_TIMEOUT
    }

    /// The machines whose run that waits here is handed in again: the ones that `answered`, and each that is to be
    /// asked again, because an answer is late or no ask of it is on its way any more (its link is a new one).
    fn to_hand_in_again(&mut self, mut answered: BTreeSet<MachineId>) -> BTreeSet<MachineId> {
        let now = Instant::now();
        for peer in self.waiting.keys().copied().collect::<Vec<_>>() {
            let asked = match self.asks_in_flight.get(&peer) {
                Some(asks) if !asks.is_empty() => {
                    let fresh = asks
                        .values()
                        .all(|sent| now.saturating_duration_since(*sent) < ASK_IN_FLIGHT_TIMEOUT);
                    self.peer_bulk_making_progress(peer, now) || fresh
                }
                _ => self
                    .owed
                    .get(&peer)
                    .is_some_and(|owed| owed.iter().any(|f| frame::ask_of(f).is_some())),
            };
            if !asked {
                answered.insert(peer);
            }
        }
        answered
    }

    /// Hands `run` to the Gate. It is kept when rows of it wait for a piece; else its sender is owed the word for it.
    fn take_in(&mut self, mut run: Run, now: Times) -> (MachineId, ReceiveReport) {
        let from = run.from;
        let mark_before = *run
            .start_mark
            .get_or_insert_with(|| self.gate.retention_mark());
        self.incoming.note_start_mark(&run, mark_before);
        if let Some(required) = run.beyond
            && mark_before != Some(required)
        {
            self.incoming.discard(from);
            self.waiting.remove(&from);
            if let Some(at) = run.at {
                let stale = frame::commit(frame::BEYOND_STALE, at);
                let owed = self.owed.entry(from).or_default();
                if !owed.contains(&stale) {
                    owed.push(stale);
                }
            }
            return (from, ReceiveReport::default());
        }
        let (report, waits) = self.receive_run(&run, now);
        let mark_after = self.gate.retention_mark();
        if let Some(required) = run.beyond
            && mark_after != Some(required)
        {
            self.incoming.discard(from);
            self.waiting.remove(&from);
            if let Some(at) = run.at {
                let stale = frame::commit(frame::BEYOND_STALE, at);
                let owed = self.owed.entry(from).or_default();
                if !owed.contains(&stale) {
                    owed.push(stale);
                }
            }
            return (from, report);
        }
        if !report.refused.is_empty() {
            eprintln!("{}", refusals_told(from, &report.refused));
        }
        let settled = report.refused.iter().filter(|r| is_settled(r)).count();
        let handled = report.taken + report.known + settled > 0
            || (run.beyond.is_some() && run.units.is_empty());
        let handled_by_now = self.incoming.handled(&run, handled);
        let consistent_mark = self.incoming.observe_mark(&run, mark_before, mark_after);
        let mut words = Vec::new();
        // The units refused beside the ones taken are named to the sender before its word that the run is applied: the
        // sender owes them again (its hand-overs are only what changed since).
        if let Some(at) = run.at
            && !waits
            && report.refused.len() > settled
        {
            words.push(frame::refused(at, report.refused.len() - settled));
        }
        if consistent_mark.is_none() {
            run.start_mark = Some(None);
        }
        match self.waiting.get_mut(&from) {
            Some(before) if waits => {
                before.units.extend(run.units);
                if before.beyond.is_none() {
                    before.beyond = run.beyond;
                }
                if consistent_mark.is_none() || before.start_mark != run.start_mark {
                    before.start_mark = Some(None);
                }
            }
            Some(_) => {}
            None if waits => {
                self.waiting.insert(from, run);
            }
            None if handled_by_now => {
                words.extend(self.incoming.words_retained(&run, consistent_mark));
            }
            None => {}
        }
        let owed = self.owed.entry(from).or_default();
        for word in words {
            if !owed.contains(&word) {
                owed.push(word);
            }
        }
        // TRIAL[cw-c-hostloop-1] (beside `meet_paired`): a sender is met once the Gate took or knew a unit of it, or
        // refused one for good: its word leaves only to a machine met.
        if handled {
            self.met.insert(from);
        }
        // A machine whose units arrive is reached again: the pause after the path last refused it ends.
        if let Some(handed) = self.handed.get_mut(&from)
            && handed.retry_at > 0
        {
            handed.retry_at = 0;
        }
        (from, report)
    }

    /// `receive_asking` of one run, with the pieces kept of its sender. An ask none of them answers is owed to that
    /// machine, unless one for the same piece is on its way or enough bytes are asked for already. True when a row
    /// waits for its piece.
    fn receive_run(&mut self, run: &Run, now: Times) -> (ReceiveReport, bool) {
        let from = run.from;
        let instant = Instant::now();
        let progressing = self.peer_bulk_making_progress(from, instant);
        let (pieces, asks, owed) = (
            self.pieces.entry(from).or_default(),
            self.asks_in_flight.entry(from).or_default(),
            self.owed.entry(from).or_default(),
        );
        if !progressing {
            asks.retain(|_, sent| instant.saturating_duration_since(*sent) < ASK_IN_FLIGHT_TIMEOUT);
        }
        let mut asking = Asking::of(asks, owed);
        let (mut used, mut missed) = (BTreeSet::new(), BTreeSet::new());
        let mut report = handover::receive(&mut self.gate, run, now, &mut |ask| {
            if let Some(piece) = pieces.get(ask) {
                used.insert(ask.to_vec());
                return Ok(piece.clone());
            }
            asking.add(ask);
            missed.insert(ask.to_vec());
            Err(Refusal::new(
                core_replica::words::PEER_UNREACHABLE,
                PIECE_ASKED,
            ))
        });
        // `receive_asking` has no answer "the piece comes later" (LEAD.md): the loop's own refusal above is a row
        // that waits, nothing of it written, and is counted so.
        let refused = report.refused.len();
        report.refused.retain(|refusal| {
            !(refusal.word == core_replica::words::PEER_UNREACHABLE && refusal.why == PIECE_ASKED)
        });
        report.waiting += refused - report.refused.len();
        // Unless lots before it wait, this run was all there is to ask for: what it did not miss is not asked for any
        // more, and what it did not use is not kept.
        if !self.waiting.contains_key(&from) {
            asks.retain(|ask, _| missed.contains(ask));
            owed.retain(|frame| frame::ask_of(frame).is_none_or(|ask| missed.contains(ask)));
            pieces.retain(|ask, _| !missed.is_empty() && used.contains(ask));
        }
        (report, !missed.is_empty())
    }

    /// Sends `peer` what the Gate says this machine may send it now; gives the number of units sent. The commits of the
    /// plain reads that wait are written first: when that write fails, nothing is sent.
    pub fn send_to(&mut self, peer: MachineId) -> Result<usize, Refusal> {
        self.gate.drain_waiting()?;
        let units = self.gate.units_for(peer, self.clock.now());
        let sent = units.len();
        self.path
            .send(
                self.machine(),
                peer,
                units
                    .iter()
                    .map(|unit| frame::of(frame::UNIT, unit))
                    .collect(),
            )
            .map(|()| sent)
    }

    /// Rotate among ready peers. The path accepting a pass does not advance the
    /// applied base. Only a peer acknowledgement can do that. A refused interactive
    /// send retains all frames, while a full bulk lane defers only its pieces.
    fn carry_out(
        &mut self,
        carry: Carry,
        passes: &mut Vec<(MachineId, Pass)>,
        waiting: &impl Fn() -> bool,
    ) -> Vec<(MachineId, Result<usize, Refusal>)> {
        let (me, now, commit, carriage) = (
            self.machine(),
            self.clock.now(),
            self.gate.seq(),
            self.carriage,
        );
        let (machines, mut sent) = self.machines_to_carry_to(me, now, carry);
        let serving = self.serving.load(std::sync::atomic::Ordering::SeqCst);
        // Even a succession of turns that yield to the door must rotate among ready peers.
        let start = self.next % machines.len().max(1);
        let mut looked = 0;
        let slice_began = Instant::now();
        for peer in machines
            .iter()
            .cycle()
            .skip(start)
            .take(machines.len().min(carriage.machines_a_turn))
        {
            if looked >= 1 && waiting() && slice_began.elapsed() >= HANDOVER_SLICE {
                break;
            }
            looked += 1;
            let handed = self.handed.entry(*peer).or_default();
            if now.authority.0 < handed.retry_at {
                continue;
            }
            // A fresh commit can send a small delta while the last pass awaits its
            // acknowledgement. Re-sending a backlog must wait for the deadline.
            let ack = handed.ack(now);
            let few = ack == handover::Ack::Waiting || carry == Carry::Few;
            let due = self.met.contains(peer)
                && handed.applied != Some(commit)
                && (!few
                    || (handed.sent != Some(commit) && handed.owes_few(&self.gate, *peer, now)));
            let began = Instant::now();
            let pause_ms = handed.pause_ms;
            if let Err(refusal) = handed.reconnect(&mut self.path, me, *peer, serving) {
                handed.back_off(now, carriage.doubled(pause_ms));
                sent.push((*peer, Err(refusal)));
                continue;
            }
            let part = if !due && (carry == Carry::Few || handed.sending.is_none()) {
                None
            } else if serving {
                let wait_ms = carriage.longest_pause_ms;
                handed.part(&self.gate, *peer, now, few, wait_ms, passes)
            } else {
                Some(handed.whole(&self.gate, *peer, now, passes))
            };
            let (interactive_owed, bulk_owed) = handover::owed_now(&mut self.owed, *peer, carry);
            if let Some(part) = part.as_ref().filter(|part| part.empty_pass()) {
                // Only an entirely empty pass is current, never a filtered slice.
                handed.note_empty(*peer, part);
                self.gate
                    .hold_feed_for(*peer, handed.applied, now.recording);
            }
            let count = part.as_ref().map_or(0, |p| p.units.len());
            let has_interactive = !interactive_owed.is_empty()
                || part.as_ref().is_some_and(handover::Part::has_frames);
            if !has_interactive && bulk_owed.is_empty() {
                continue;
            }
            if has_interactive {
                let result = handover::send_interactive(
                    &mut self.path,
                    me,
                    *peer,
                    part.as_ref(),
                    &interactive_owed,
                );
                if serving {
                    handed.held_the_loop(count, began.elapsed());
                }
                if let Err(refusal) = result {
                    handed.back_off(now, carriage.doubled(pause_ms));
                    let owed = self.owed.entry(*peer).or_default();
                    owed.extend(interactive_owed);
                    owed.extend(bulk_owed);
                    sent.push((*peer, Err(refusal)));
                    continue;
                }
                (handed.pause_ms, handed.retry_at) = (0, 0);
                if interactive_owed
                    .iter()
                    .any(|frame| frame::ask_of(frame).is_some())
                {
                    note_asks(
                        self.asks_in_flight.entry(*peer).or_default(),
                        &interactive_owed,
                    );
                }
                door::trace_sent(*peer, count, began.elapsed());
                // Without an applied base after open, retain the changes
                // made during this lot for the next pass. This moves no
                // progress: only the peer's word may set `applied`.
                if serving
                    && handed.applied.is_none()
                    && let Some(first) = part.as_ref().filter(|p| p.starts_lot())
                {
                    self.gate
                        .hold_feed_for(*peer, Some(first.at), now.recording);
                }
                if let Some(end) = part.filter(|p| p.finished && !p.empty_pass()) {
                    handed.note_sent(end, ack, now, carriage);
                }
                sent.push((*peer, Ok(count)));
            }

            let mut pieces = VecDeque::from(bulk_owed);
            let before = pieces.len();
            let refused = handover::send_pieces(&mut self.path, me, *peer, &mut pieces);
            let progressed = pieces.len() < before;
            if !pieces.is_empty() {
                self.owed.entry(*peer).or_default().extend(pieces);
            }
            // Interactive progress wins over a blocked bulk lane. Otherwise a partial
            // send reports both the refusal and the progress, keeping its backoff.
            if !has_interactive {
                if let Some((refusal, size)) = refused {
                    if self.path.bulk_outbound_fits(*peer, size) {
                        handed.back_off(now, carriage.doubled(pause_ms));
                        sent.push((*peer, Err(refusal)));
                    }
                } else if progressed {
                    (handed.pause_ms, handed.retry_at) = (0, 0);
                }
                if progressed {
                    sent.push((*peer, Ok(0)));
                }
            }
        }
        if carry == Carry::All || looked < machines.len() {
            self.next = start + looked;
        }
        sent
    }

    /// The machines met, other than this one, that a turn of `carry_out` may hand something to, and what it tells the
    /// others; of a turn that yields to the door, those it has a little for ([`Host::has_few_for`]). Nothing leaves
    /// this machine before the commits of the plain reads that wait are on its disk ([`Gate::drain_waiting`]): when
    /// that write fails, no machine is handed anything, each is told the refusal, and no machine's progress moves.
    fn machines_to_carry_to(
        &mut self,
        me: MachineId,
        now: Times,
        carry: Carry,
    ) -> (Vec<MachineId>, Vec<(MachineId, Result<usize, Refusal>)>) {
        let mut candidates: BTreeSet<MachineId> = self.met.iter().copied().collect();
        // R2-06: A reopened receiver rejecting a stale `Beyond` handover must still deliver
        // `BEYOND_STALE` back to the sender before meeting it through a handled unit.
        for (peer, owed) in &self.owed {
            if owed
                .iter()
                .any(|f| matches!(f.first(), Some(&frame::BEYOND_STALE)))
            {
                candidates.insert(*peer);
            }
        }
        let machines: Vec<MachineId> = candidates
            .into_iter()
            .filter(|machine| *machine != me)
            .filter(|machine| carry == Carry::All || self.has_few_for(*machine, now))
            .collect();
        if machines.is_empty() {
            return (machines, Vec::new());
        }
        match self.gate.drain_waiting() {
            Ok(()) => (machines, Vec::new()),
            Err(refusal) => {
                let told = machines
                    .into_iter()
                    .map(|machine| (machine, Err(refusal.clone())));
                (Vec::new(), told.collect())
            }
        }
    }

    /// Whether a turn that yields to the door has something for `peer`: words for it, or the changes of a few commits
    /// it was not handed. Never on a path that refused the last try or is slow. A commit that is not on the disk
    /// yet (a plain read's alone) is not asked for here: those reach the disk as one group, not one a turn.
    fn has_few_for(&self, peer: MachineId, now: Times) -> bool {
        let has_stale = self.owed.get(&peer).is_some_and(|owed| {
            owed.iter()
                .any(|f| matches!(f.first(), Some(&frame::BEYOND_STALE)))
        });
        let Some(handed) = self.handed.get(&peer) else {
            return has_stale;
        };
        if has_stale && handed.pause_ms == 0 {
            return true;
        }
        if handed.pause_ms > 0 || handed.is_slow() {
            return false;
        }
        let words = self
            .owed
            .get(&peer)
            .is_some_and(|owed| owed.iter().any(|message| !handover::is_piece(message)));
        words
            || (handed.sent.max(handed.applied) < Some(self.gate.durable_seq())
                && handed.owes_few(&self.gate, peer, now))
    }

    /// How long the loop may sleep before the oldest commit of a plain read that waits reaches its bound
    /// ([`Opening::read_wait`]): the next turn writes it. No bound while none waits.
    fn reads_wait_left(&self) -> Duration {
        self.gate.reads_due_in().unwrap_or(Duration::MAX)
    }

    // TRIAL[cw-c-hostloop-1]: the Gate has no call that names the machines this machine exchanges with (LEAD.md, NEED-NOW `Gate::peers`); until it has one, the loop offers units to the machines met at the doors it carries: the machine a redeem on this machine paired, the machine whose offer this machine answered, and every machine a unit of which the Gate took or knew in the loop. They are kept in memory only: after a close, a machine is met again when the other's units arrive. The Gate judges every hand-over (`units_for`, `piece_for`): a machine that is not in the vault, or was removed, is handed nothing.
    /// Meets `machine`: the loop offers it this machine's units from the next turn on (the Gate judges each hand-over).
    /// The opener names the machines it set a path to (`--peer`), so that they are met after a close.
    pub fn meet(&mut self, machine: MachineId) {
        self.met.insert(machine);
    }

    /// Meets the machine a redeem on this machine paired, read from the Gate's answer to `machine.redeem`.
    fn meet_paired(&mut self, verb: &Name, answer: &CallAnswer) {
        if *verb == REDEEM
            && let CallAnswer::Done { output, .. } = answer
            && let Ok(machine) = postcard::from_bytes::<MachineId>(output)
        {
            self.met.insert(machine);
            if let Some(peer_door) =
                door::ws_machine::take_waiting_for_machine(&self.keys_dir, machine)
            {
                self.register_peer_door(machine, peer_door);
            }
        }
    }

    /// One turn of the loop: the commits of the plain reads that wait are written when the oldest reached its bound,
    /// what arrived is handed in, one tick, then each machine is handed what it is owed.
    pub fn turn(&mut self, budget: TickBudget) -> Turn {
        self.turn_yielding(budget, || false, None)
    }

    // Each phase of the carriage asks for itself whether a line waits. Then it carries the changes of a
    // few commits and the words alone (`Carry::Few`): what a commit owes another machine leaves in the turn
    // after it, however busy the door is. Bulk is left as it stands for the next whole turn.
    fn turn_yielding(
        &mut self,
        budget: TickBudget,
        waiting: impl Fn() -> bool,
        read_pool: Option<&door::read_pool::ReadPool>,
    ) -> Turn {
        let began = Instant::now();
        let carry = || if waiting() { Carry::Few } else { Carry::All };
        // A write that fails stops the Store: every later commit of this host is refused with its word.
        let _ = self.gate.drain_waiting_if_due();
        #[cfg(feature = "iroh")]
        if let Some(mut desk) = self.iroh_join.take() {
            desk.serve(self);
            self.iroh_join = Some(desk);
        }
        self.follow_rosters();
        let receive = |host: &mut Self| host.carry_in(carry(), &waiting);
        let received = match read_pool {
            Some(pool) => pool.publish_receive(self, receive),
            None => receive(self),
        };
        let carried_in = Instant::now();
        let _ = self.drive_machine_switch();
        let tick = self.tick(budget);
        let ticked = Instant::now();
        let mut passes = Vec::new();
        let sent = self.carry_out(carry(), &mut passes, &waiting);
        let took = [carried_in - began, ticked - carried_in, ticked.elapsed()];
        Turn {
            received,
            tick,
            sent,
            passes,
            took,
        }
    }

    /// This machine states its keys to the vault (`Gate::state_this_machines_keys`: the key it receives sealed things
    /// with, `machine.receiving_key`, and the key its receipts are signed with), once after each open, as soon as it
    /// can: a joining copy can once its join has arrived. Until then it is tried again after each new commit; a vault
    /// that holds both stated already is not written to, and one that holds the receiving key without the pin (a
    /// vault from before the pin) is (`Gate::states_its_keys`). Until a machine has stated its receiving key nothing can be
    /// sealed for it. The door calls it before it opens and after each turn of its loop.
    pub fn state_keys_once(&mut self) {
        let key = (self.gate.seq(), self.gate.machine());
        if !self.keys_pending || self.keys_tried_at == Some(key) {
            return;
        }
        self.keys_tried_at = Some(key);
        self.keys_pending = !self.gate.states_its_keys()
            && self
                .gate
                .state_this_machines_keys(self.clock.now())
                .is_err();
        self.vault_ids.refresh(&self.gate);
    }

    /// The one loop: a turn, then a sleep until the next moment something is due or the path may be tried again
    /// (never longer than `longest_sleep`), for as long as `go_on` says so after each turn. No sleep while the tick's
    /// budget ran out or the Gate says that work is owed at once (`Gate::owes_work`): a host that drives calls itself
    /// turns again after a call the same way.
    pub fn run(
        &mut self,
        budget: TickBudget,
        longest_sleep: Duration,
        mut go_on: impl FnMut(&Turn) -> bool,
    ) {
        loop {
            let turn = self.turn(budget);
            if !go_on(&turn) {
                return;
            }
            if !turn.tick.more && !self.gate.owes_work() {
                let commit = self.gate.seq();
                let retry = self
                    .handed
                    .values()
                    .filter_map(|handed| handed.next_try(commit))
                    .min();
                let wake = self.until(turn.tick.next_wake.into_iter().chain(retry).min());
                let scope_cap = if self.outside_ports.iter().any(|p| p.has_live_work()) {
                    longest_sleep.min(Duration::from_secs(1))
                } else {
                    longest_sleep
                };
                std::thread::sleep(wake.min(scope_cap).min(self.reads_wait_left()));
            }
        }
    }

    /// Closes the vault: the Store's writer lock and the keystore's lock are let go, and another process may open the
    /// folders. The last uses of things that wait are written first, in one batch (objective 52,
    /// `Gate::write_last_uses`). The commits of the plain reads that wait are written once as the Store's write
    /// handle goes; a write that fails is not said ([`Host::close_durably`] says it).
    pub fn close(mut self) {
        let _ = self.gate.write_last_uses(self.clock.now());
    }

    /// [`Host::close`], after the commits of the plain reads that wait are written ([`Gate::drain_waiting`]): a write
    /// that fails is given back, and the vault is closed all the same, its Store writing nothing more.
    ///
    /// Under the step profile the close is told by phase, as the start is (`host.stop:`): the last commits written
    /// (`stop_commits`), then the Gate and its store let go (`stop_let_go`: an image still written beside is waited for).
    pub fn close_durably(mut self) -> Result<(), Refusal> {
        let steps = self.steps.clone();
        let phase = |name| {
            if let Some(steps) = &steps {
                steps.phase(name);
            }
        };
        phase("stop_commits");
        // The last uses that wait are a batch of the core's own: one the Store refuses is lost, as at a stop.
        let _ = self.gate.write_last_uses(self.clock.now());
        let written = self.gate.drain_waiting();
        phase("stop_let_go");
        drop(self);
        door::say_phases("host.stop", steps.as_deref());
        written
    }

    /// The declarations of the packs this program links. Linked is not installed: the Owner's `pack.install` of one
    /// brings its verbs into force.
    pub fn linked(&self) -> &[Declaration] {
        &self.linked
    }

    /// The local notice buffer, absent when the opener supplied its own notifier.
    pub fn ask_notifier(&self) -> Option<&ask_notifier::AskNotifier> {
        self.ask_notifier.as_deref()
    }

    /// Access to bytes held in memory by the default ports only.
    pub fn secret_hands(&self) -> &secret_hands::SecretHands {
        &self.secret_hands
    }

    /// The open Gate, to read from: its commit number, its report of the open, this machine's id.
    pub fn gate(&self) -> &Gate {
        &self.gate
    }

    /// Startup / live status of the ML-DSA-87 provider serving on this host.
    pub fn mldsa87_provider_status(&self) -> &core_secret::signing::MlDsa87ProviderStatus {
        self.gate.mldsa87_provider_status()
    }

    /// The forms the door reads arguments and outputs through.
    pub fn forms(&self) -> &forms::Forms {
        &self.forms
    }

    fn machine(&self) -> MachineId {
        MachineId(self.gate.machine())
    }

    /// True when a stop now cuts no work short: no worker holds a try of this machine, and no port has live work of its
    /// own. A restart ends every try a worker held (`core_run::after_restart`); one that waits for a worker, for an
    /// answer or for a word on how it ended is after it as it was, and so is a person's claim. Any other state counts
    /// as in flight, also one this host does not know yet.
    fn idle(&self) -> bool {
        let machine = self.machine();
        let held = |open: &TryRow| {
            open.machine() == machine
                && !matches!(
                    open.state(),
                    TryState::Ready | TryState::Parked | TryState::Unconfirmed
                )
                && open.holder().is_none_or(|holder| !holder.person)
        };
        !core_run::open_tries(&self.gate.store_snapshot())
            .iter()
            .any(held)
            && !self.outside_ports.iter().any(|port| port.has_live_work())
    }

    /// How long from now until `wake`, on the clock the tick judges what is due by (the authority clock); with nothing
    /// due, as long as can be said.
    fn until(&self, wake: Option<Moment>) -> Duration {
        wake.map_or(Duration::MAX, |wake| {
            Duration::from_millis(wake.0.saturating_sub(self.clock.now().authority.0))
        })
    }
}

#[cfg(test)]
mod guest_tests;
#[cfg(test)]
mod test_door;

#[cfg(test)]
mod tests {
    use super::*;
    use core_gate::core_body::part_b::machine::{ResidenceArgs, SET_RESIDENCE};
    use core_pack_api::{PortDecl, Reach, Version};
    use proofs_host::{Build, Machine, Vault, log_place};

    fn port(name: &'static str, reaches: &[Reach]) -> PortDecl {
        let operation = |reach: &Reach| {
            PortOperation::new(
                Name::new("p.op"),
                *reach,
                Name::new("p.in"),
                Name::new("p.out"),
            )
        };
        PortDecl {
            name: Name::new(name),
            input: Name::new("p.in"),
            output: Name::new("p.out"),
            operations: reaches.iter().map(operation).collect(),
        }
    }

    #[test]
    fn the_ports_that_leave_the_vault_are_filled_from_the_declarations() {
        let mut pack = Declaration::new(Name::new("p"), Version::new(1, 0, 0));
        pack.ports_offered = vec![
            port("p.wire", &[Reach::Inside, Reach::EffectOutside]),
            port("p.reads", &[Reach::ReadOutside]),
            port("p.inside", &[Reach::Inside]),
            port("p.whole", &[]),
        ];
        let mine: Arc<dyn OutsidePort + Send + Sync> =
            Arc::new(HttpPort::new(Network::reaching_nothing()));
        let hosts: Arc<dyn OutsidePort + Send + Sync> =
            Arc::new(HttpPort::new(Network::reaching_nothing()));
        let mut outside = BTreeMap::from([(Name::new("p.reads"), mine.clone())]);
        fill_leaving_ports(&mut outside, &[pack], hosts.clone(), &Arc::default(), false);
        assert_eq!(
            outside.keys().map(Name::as_str).collect::<Vec<_>>(),
            ["p.reads", "p.wire", OUTSIDE_USE.as_str()]
        );
        assert!(
            Arc::ptr_eq(&outside[&Name::new("p.reads")], &mine)
                && Arc::ptr_eq(&outside[&Name::new("p.wire")], &hosts)
        );
    }

    // Guards against an unsolicited piece being kept and later handed to the Gate for an ask.
    #[test]
    fn a_piece_is_kept_only_from_a_machine_whose_run_waits_here_for_a_piece() {
        let machine = Machine::new();
        let wire = Wire::default();
        let mut host = wire.host(&machine);
        let from = MachineId::of(&[b"sender"]);
        let other = MachineId::of(&[b"other"]);
        let ask = b"the ask".to_vec();
        let piece = frame::piece(&ask, b"the piece");
        let send = |host: &mut Host, peer| {
            wire.lanes().arrivals.push((peer, piece.clone()));
            host.receive();
            host.pieces
                .get(&peer)
                .and_then(|map| map.get(&ask).cloned())
        };
        assert_eq!(send(&mut host, from), None);
        host.waiting.insert(
            from,
            Run {
                from,
                at: None,
                units: vec![],
                split: false,
                beyond: None,
                start_mark: None,
            },
        );
        assert_eq!(send(&mut host, other), None);
        assert_eq!(
            send(&mut host, from).as_deref(),
            Some(b"the piece".as_slice())
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_recovery_kit_file_is_readable_by_its_owner_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("kit.txt");
        write_kit(&at, "kit text\n").unwrap();
        assert_eq!(
            std::fs::metadata(&at).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "kit text\n");
    }

    type Frames = Vec<(MachineId, Vec<u8>)>;

    fn paired(build: Build, units: usize) -> [Vault; 2] {
        let mut owner = Vault::open(build);
        for pack in owner.build.compiled.clone() {
            owner.install(&pack);
        }
        let mut copy = owner.pair_a_second_machine();
        let machine = MachineId(copy.host().gate().machine());
        let level = ResidenceArgs {
            machine,
            level: core_machine::ResidenceLevel::FullCopy,
        };
        let set = owner.owner_answer(SET_RESIDENCE, &level, log_place());
        proofs_host::done(set, &SET_RESIDENCE);
        for step in 0.. {
            let now = owner.machine.opening().clock.now();
            if owner.host().gate().units_for(machine, now).len() >= units {
                break;
            }
            for n in 0..10 {
                let text = format!("record {n} of step {step}");
                owner.keep_record(&text, log_place());
            }
        }
        [owner, copy]
    }

    struct Two {
        a: Host,
        b: Host,
        wire: SharedPath,
        /// The passes that `a` began.
        passes: Vec<(MachineId, Pass)>,
        /// Their folders, and the clock they share.
        vaults: [Vault; 2],
    }

    impl Two {
        fn of(vaults: [Vault; 2]) -> Two {
            let wire = SharedPath::new(core_replica::path::MemoryPort::new());
            let [(mut a, of_a), (mut b, of_b)] = vaults.map(|mut vault| {
                vault.close();
                let opening = vault.machine.opening();
                let host = Host::open(Opening {
                    path: wire.clone(),
                    clock: opening.clock,
                    compiled: vault.build.compiled.clone(),
                    bodies: vault.build.bodies.clone(),
                    ..Opening::on_this_machine(opening.data, opening.keys)
                });
                let host = host.unwrap();
                host.serving
                    .store(true, std::sync::atomic::Ordering::SeqCst);
                (host, vault)
            });
            a.meet(b.machine());
            b.handed.entry(a.machine()).or_default();
            Two {
                a,
                b,
                wire,
                passes: Vec::new(),
                vaults: [of_a, of_b],
            }
        }

        /// What `a` hands `b` next, taken off the wire. None while it waits for a word, or owes nothing.
        fn lot(&mut self) -> Frames {
            let peer = self.b.machine();
            loop {
                self.a.carry_out(Carry::All, &mut self.passes, &|| false);
                let lot = self.wire.take(peer);
                // Rows local to `a` can leave this slice empty.
                let now = self.a.clock.now().authority;
                let next = self.a.handed[&peer].next_try(self.a.gate.seq());
                if !lot.is_empty() || next.is_none_or(|next| next > now) {
                    return lot;
                }
            }
        }

        fn answers(&mut self) -> Frames {
            self.b.carry_out(Carry::Few, &mut Vec::new(), &|| false);
            self.wire.take(self.a.machine())
        }
    }

    fn give(host: &mut Host, frames: Frames) -> Vec<(MachineId, ReceiveReport)> {
        host.kept_back.extend(frames);
        host.carry_in(Carry::All, &|| false)
    }

    fn units_of(lot: &Frames) -> (Vec<Vec<u8>>, bool) {
        let parts = lot.iter().filter(|(_, frame)| frame[0] == frame::PART);
        let units = parts.map(|(_, frame)| frame[17..].to_vec()).collect();
        (units, lot.last().unwrap().1[0] == frame::END)
    }

    fn word(at: u64, through: usize, last: bool) -> Vec<u8> {
        if last {
            return frame::commit(frame::APPLIED, at);
        }
        let through = (through as u64).to_le_bytes();
        [&[frame::LOT_APPLIED][..], &at.to_le_bytes(), &through].concat()
    }

    fn words_for(gate: &Gate, at: u64, through: usize, last: bool) -> Vec<Vec<u8>> {
        if last {
            return vec![
                frame::applied_retained(at, gate.retention_mark().unwrap()),
                frame::commit(frame::APPLIED, at),
            ];
        }
        vec![word(at, through, false)]
    }

    #[derive(Default)]
    struct Lanes {
        arrivals: Frames,
        interactive: Frames,
        bulk: Vec<([u8; 32], Vec<u8>)>,
        in_flight: Option<(MachineId, [u8; 32])>,
        full: bool,
        refuse_after: Option<usize>,
        received: BTreeMap<MachineId, u64>,
    }

    #[derive(Clone, Default)]
    struct Wire(Arc<std::sync::Mutex<Lanes>>);

    impl Wire {
        fn lanes(&self) -> std::sync::MutexGuard<'_, Lanes> {
            self.0.lock().unwrap()
        }

        fn host(&self, machine: &Machine) -> Host {
            let opening = machine.opening();
            Host::open(Opening {
                path: SharedPath::new(self.clone()),
                clock: opening.clock,
                first_person: opening.first_person,
                ..Opening::on_this_machine(opening.data, opening.keys)
            })
            .unwrap()
        }

        fn open(peers: &[MachineId]) -> (Machine, Self, Host) {
            let machine = Machine::new();
            let wire = Self::default();
            let mut host = wire.host(&machine);
            for &peer in peers {
                host.meet(peer);
                host.handed.entry(peer).or_default().applied = Some(host.gate.seq());
            }
            (machine, wire, host)
        }
    }

    impl Port for Wire {
        fn take(&mut self, _: MachineId) -> Frames {
            panic!("unbounded take")
        }
        fn take_up_to(&mut self, _: MachineId, max_bytes: usize) -> Frames {
            assert_eq!(max_bytes, 8 * 1024 * 1024);
            std::mem::take(&mut self.lanes().arrivals)
        }
        fn send(
            &mut self,
            _: MachineId,
            to: MachineId,
            units: Vec<Vec<u8>>,
        ) -> Result<(), Refusal> {
            self.lanes()
                .interactive
                .extend(units.into_iter().map(|f| (to, f)));
            Ok(())
        }
        fn is_bulk_in_flight(&self, to: MachineId, key: [u8; 32]) -> bool {
            self.lanes().in_flight == Some((to, key))
        }
        fn bulk_outbound_fits(&self, _: MachineId, _: usize) -> bool {
            !self.lanes().full
        }
        fn send_bulk_keyed(
            &mut self,
            _: MachineId,
            to: MachineId,
            key: [u8; 32],
            frame: Vec<u8>,
        ) -> Result<bool, Refusal> {
            let mut lanes = self.lanes();
            assert!(!lanes.full);
            if lanes.refuse_after == Some(lanes.bulk.len()) {
                return Err(Refusal::new(core_replica::words::PEER_UNREACHABLE, "cut"));
            }
            lanes.bulk.push((key, frame));
            Ok(lanes.in_flight != Some((to, key)))
        }
        fn peer_bulk_bytes_in(&self, from: MachineId) -> u64 {
            self.lanes().received.get(&from).copied().unwrap_or(0)
        }
    }

    fn asking_for_files() -> (Two, Frames) {
        let (pack, body) = proofs_host::large_files::filing();
        let build = Build::default().with_pack(pack, body);
        let [mut owner, copy] = paired(build, 0);
        for name in ["a", "b"] {
            owner.file(name, name.as_bytes(), log_place());
        }
        let mut two = Two::of([owner, copy]);
        let (from, peer) = (two.a.machine(), two.b.machine());
        two.a.send_to(peer).unwrap();
        assert_eq!(two.b.carry_in(Carry::All, &|| false)[0].1.waiting, 2);
        two.b.path = SharedPath::new(NoPath);
        two.answers();
        assert!(two.b.asks_in_flight.is_empty());
        two.b.path = two.wire.clone();
        two.b.handed.get_mut(&from).unwrap().reset_for_relink();
        give(&mut two.b, Frames::new());
        let asks = two.answers();
        assert!(asks.iter().all(|(_, frame)| frame[0] == frame::ASK));
        assert!(asks.len() == 2 && asks[0] != asks[1]);

        (two, asks)
    }

    #[test]
    fn iroh_wireup_skips_an_in_flight_ask_and_accepts_a_duplicate_at_send() {
        let (mut two, asks) = asking_for_files();
        let (peer, message) = &asks[0];
        let ask = frame::ask_of(message).unwrap();
        let key = core_base::fingerprint::file_hash(ask);
        let wire = Wire::default();
        let host = &mut two.a;
        host.path = SharedPath::new(wire.clone());
        let at = host.gate.seq();
        host.handed.entry(*peer).or_default().applied = Some(at);
        wire.lanes().in_flight = Some((*peer, key));
        give(host, vec![asks[0].clone()]);
        assert!(host.owed.is_empty());
        // A normal turn can commit unrelated tick work and start a new handover.
        let send = |host: &mut Host| host.carry_out(Carry::All, &mut Vec::new(), &|| false);
        assert!(send(host).is_empty());
        assert!(wire.lanes().bulk.is_empty());

        // The same valid ask needs a piece once the writer finishes. Another writer wins
        // between preparing that piece and queuing it on the path.
        wire.lanes().in_flight = None;
        give(host, vec![asks[0].clone()]);
        assert!(frame::answers(&host.owed[peer][0], ask));
        wire.lanes().in_flight = Some((*peer, key));
        assert_eq!(send(host), [(*peer, Ok(0))]);
        assert_eq!(wire.lanes().bulk[0].0, key);
        assert!(host.owed.is_empty());
        assert_eq!(host.handed[peer].retry_at, 0);
    }

    #[test]
    fn a_full_bulk_lane_keeps_pieces_while_control_frames_pass() {
        let peer = MachineId::of(&[b"peer"]);
        let (_machine, wire, mut host) = Wire::open(&[peer]);
        let pieces = [frame::piece(b"one", b"a"), frame::piece(b"two", b"b")];
        let words = [
            word(1, 1, true),
            word(2, 3, false),
            frame::commit(frame::AT, 3),
            frame::of(frame::PART, b"part"),
            frame::of(frame::ASK, b"ask"),
        ];
        host.owed
            .insert(peer, [pieces.to_vec(), words.to_vec()].concat());
        wire.lanes().full = true;
        assert_eq!(host.turn(TickBudget::default()).sent, [(peer, Ok(0))]);
        assert_eq!(wire.lanes().interactive, words.map(|f| (peer, f)));
        assert_eq!(host.owed[&peer], pieces);
        assert_eq!(host.handed[&peer].pause_ms, 0);
        wire.lanes().full = false;
        assert_eq!(host.turn(TickBudget::default()).sent, [(peer, Ok(0))]);
        let [one, two] = pieces;
        let key = core_base::fingerprint::file_hash;
        assert_eq!(wire.lanes().bulk, [(key(b"one"), one), (key(b"two"), two)]);
        assert!(host.owed.is_empty());
    }

    #[test]
    fn a_partial_send_retries_only_the_suffix_and_backs_off_only_without_control_progress() {
        let peer = MachineId::of(&[b"peer"]);
        let (machine, wire, mut host) = Wire::open(&[peer]);
        let pause = host.carriage.first_pause_ms;
        let pieces = [
            frame::piece(b"a", b"1"),
            frame::piece(b"b", b"2"),
            frame::piece(b"c", b"3"),
        ];
        let control = word(1, 1, true);
        let mut owed = pieces.to_vec();
        owed.insert(0, control.clone());
        host.owed.insert(peer, owed.clone());
        let send = |host: &mut Host| {
            host.turn(TickBudget::default())
                .sent
                .into_iter()
                .map(|(to, result)| {
                    assert_eq!(to, peer);
                    result.map_err(|r| r.word)
                })
                .collect::<Vec<_>>()
        };
        let retry = |host: &mut Host| {
            let state = &host.handed[&peer];
            let retry = Moment(state.retry_at);
            assert_eq!(state.pause_ms, pause);
            assert_eq!(state.next_try(host.gate.seq()), Some(retry));
            assert!(retry.0 > machine.now());
            host.owed.entry(peer).or_default().push(control.clone());
            assert!(!host.has_few_for(peer, host.clock.now()));
            host.owed.get_mut(&peer).unwrap().pop();
            machine.later(pause);
        };
        let cut = Err(core_replica::words::PEER_UNREACHABLE);
        host.path = SharedPath::new(NoPath);
        assert!(matches!(send(&mut host).as_slice(), [Err(_)]));
        assert_eq!(host.owed[&peer], owed);
        retry(&mut host);
        host.path = SharedPath::new(wire.clone());
        wire.lanes().refuse_after = Some(1);
        assert_eq!(send(&mut host), [Ok(0)]);
        assert_eq!(host.owed[&peer], pieces[1..]);
        assert_eq!(wire.lanes().interactive, [(peer, control.clone())]);
        assert_eq!(host.handed[&peer].pause_ms, 0);

        assert_eq!(send(&mut host), [cut.clone()]);
        assert_eq!(host.owed[&peer], pieces[1..]);
        retry(&mut host);
        wire.lanes().refuse_after = None;
        assert_eq!(send(&mut host), [Ok(0)]);
        let state = &host.handed[&peer];
        assert_eq!((state.pause_ms, state.retry_at), (0, 0));
        assert_eq!(state.next_try(host.gate.seq()), None);
        assert!(host.owed.is_empty());
        assert!(wire.lanes().bulk.iter().map(|(_, f)| f).eq(&pieces));
        host.owed.insert(peer, vec![control.clone()]);
        assert!(host.has_few_for(peer, host.clock.now()));

        host.owed.insert(peer, pieces[..2].to_vec());
        wire.lanes().refuse_after = Some(4);
        assert_eq!(send(&mut host), [cut, Ok(0)]);
        assert_eq!(wire.lanes().bulk.len(), 4);
        assert_eq!(wire.lanes().bulk[3].1, pieces[0]);
        assert_eq!(host.owed[&peer], pieces[1..2]);
        retry(&mut host);
    }

    #[test]
    fn iroh_wireup_a_streaming_piece_stays_asked_until_progress_stalls() {
        let (mut two, asks) = asking_for_files();
        let (from, peer) = (two.a.machine(), two.b.machine());
        give(&mut two.a, [asks.clone(), asks.clone()].concat());
        let mut pieces = two.a.owed.remove(&peer).unwrap();
        assert_eq!(pieces.len(), 2, "one piece per distinct ask");

        let wire = Wire::default();
        two.b.path = SharedPath::new(wire.clone());
        let late = Instant::now() - ASK_IN_FLIGHT_TIMEOUT - Duration::from_secs(1);
        for sent in two.b.asks_in_flight.get_mut(&from).unwrap().values_mut() {
            *sent = late;
        }
        wire.lanes().received.insert(from, 10);
        assert!(give(&mut two.b, Frames::new()).is_empty());
        two.b.peer_bulk_progress.get_mut(&from).unwrap().1 = late;
        wire.lanes().received.insert(from, 20);
        assert!(give(&mut two.b, Frames::new()).is_empty());

        // Yield before retrying the waiting run. The first answer must still trigger
        // receive_run next turn while the other piece is streaming.
        let other = MachineId::of(&[b"other"]);
        wire.lanes().arrivals = vec![
            (other, frame::commit(frame::AT, 1)),
            (from, pieces.remove(0)),
        ];
        let first = two.b.carry_in(Carry::All, &line_waits);
        assert!(first.len() == 1 && first[0].0 == other);
        assert!(two.b.waiting.contains_key(&from));
        assert_eq!(give(&mut two.b, Frames::new())[0].1.waiting, 1);
        assert_eq!(two.b.asks_in_flight[&from].len(), 1);
        assert!(two.b.owed.is_empty());

        two.b.peer_bulk_progress.get_mut(&from).unwrap().1 = late;
        give(&mut two.b, Frames::new());
        two.b.path = two.wire.clone();
        assert_eq!(two.answers(), asks[1..]);
        give(&mut two.b, Frames::new());
        assert!(two.answers().is_empty());
        for sent in two.b.asks_in_flight.get_mut(&from).unwrap().values_mut() {
            *sent -= ASK_IN_FLIGHT_TIMEOUT;
        }
        give(&mut two.b, Frames::new());
        assert_eq!(two.answers(), asks[1..]);
        two.b.handed.get_mut(&from).unwrap().reset_for_relink();
        give(&mut two.b, Frames::new());
        assert_eq!(two.answers(), asks[1..]);

        two.b.path = SharedPath::new(wire);
        give(&mut two.b, Frames::new());
        assert!(two.b.peer_bulk_progress.contains_key(&from));
        let report = give(&mut two.b, vec![(from, pieces.remove(0))]).remove(0).1;
        assert!(report.taken > 0 && report.waiting == 0);
        assert!(two.b.asks_in_flight.is_empty() && two.b.waiting.is_empty());
        assert!(two.b.peer_bulk_progress.is_empty());
    }

    // Called between work items: the budget is spent before this returns, independent of
    // how fast the Gate was. No assumption about an upper bound on scheduling latency.
    fn line_waits() -> bool {
        std::thread::sleep(HANDOVER_SLICE);
        true
    }

    #[test]
    fn iroh_wireup_carry_out_resumes_at_the_next_peer_after_a_slice() {
        let mut peers = [MachineId::of(&[b"a"]), MachineId::of(&[b"b"])];
        peers.sort();
        let (_machine, _wire, mut host) = Wire::open(&peers);
        for peer in peers {
            host.owed.insert(peer, vec![word(1, 1, true)]);
        }
        let mut passes = Vec::new();
        assert_eq!(
            host.carry_out(Carry::All, &mut passes, &line_waits),
            [(peers[0], Ok(0))]
        );
        assert_eq!(host.next, 1);
        host.owed.insert(peers[0], vec![word(2, 1, true)]);
        assert_eq!(
            host.carry_out(Carry::Few, &mut passes, &line_waits),
            [(peers[1], Ok(0))]
        );
        assert!(host.owed.contains_key(&peers[0]));
    }

    #[test]
    fn iroh_wireup_carry_in_preserves_order_across_slices_and_direct_receives() {
        let (_machine, wire, mut host) = Wire::open(&[]);
        let [a, b, c, d] = [1, 2, 3, 4].map(|n| MachineId::of(&[&[n]]));
        let frames = [a, b, c].map(|from| (from, frame::commit(frame::AT, 1)));
        wire.lanes().arrivals.extend(frames.clone());
        let first = host.carry_in(Carry::All, &line_waits);
        assert!(first.len() == 1 && first[0].0 == a);
        assert!(host.pending_runs.iter().map(|r| r.from).eq([b, c]));
        wire.lanes().arrivals.push((d, frame::commit(frame::AT, 2)));
        let second = host.carry_in(Carry::Few, &line_waits);
        assert!(second.len() == 1 && second[0].0 == b);
        assert!(host.receive().iter().map(|r| r.0).eq([c, d]));
        wire.lanes().arrivals.extend(frames);
        host.carry_in(Carry::All, &line_waits);
        let rest = host.receive_asking(&mut |_, _| unreachable!());
        assert!(rest.iter().map(|r| r.0).eq([b, c]));
        assert!(host.pending_runs.is_empty());
    }

    #[test]
    fn handover_lots_are_applied_and_answered_one_by_one_and_the_last_word_moves_the_progress() {
        let mut two = Two::of(paired(Default::default(), 1_500));
        let (cut, peer) = (two.a.gate.seq(), two.b.machine());
        let mut whole = two.a.gate.units_for(peer, two.a.clock.now());
        let (mut all, mut on_its_way) = (Vec::new(), Frames::new());
        loop {
            let lot = two.lot();
            let (units, last) = units_of(&lot);
            let most = if all.is_empty() {
                handover::FIRST
            } else {
                handover::MAX_LOT_UNITS
            };
            let bytes: usize = units.iter().map(Vec::len).sum();
            assert!(units.len() <= most && bytes <= handover::MAX_LOT_BYTES);
            let before = two.b.gate.seq();
            if all.is_empty() {
                // A gap, a short prefix and an end for another cut must never reach the Gate.
                let part = |i: usize| lot[i].1.clone();
                let end =
                    |at: u64| [&[frame::END][..], &at.to_le_bytes(), &2u64.to_le_bytes()].concat();
                for broken in [
                    vec![part(0), end(cut)],
                    vec![part(0), part(2), end(cut)],
                    vec![part(0), part(1), end(cut + 1)],
                ] {
                    two.wire.send(two.a.machine(), peer, broken).unwrap();
                    assert!(two.b.receive().is_empty());
                    assert_eq!(two.b.gate.seq(), before);
                }
            }
            let report = give(&mut two.b, lot).remove(0).1;
            assert!(report.refused.is_empty());
            assert!(units.is_empty() || (report.taken > 0 && two.b.gate.seq() > before));
            all.extend(units);
            let answer = two.answers();
            assert_eq!(
                answer,
                words_for(&two.b.gate, cut, all.len(), last)
                    .into_iter()
                    .map(|w| (peer, w))
                    .collect::<Vec<_>>()
            );
            if !on_its_way.is_empty() {
                assert!(two.lot().is_empty(), "a third lot under way");
            }
            if !last {
                // A word for a lot that did not leave, and one for a whole that did not: they say nothing.
                let early = [word(cut, all.len() + 1, false), word(cut, 0, true)];
                give(&mut two.a, early.map(|word| (peer, word)).to_vec());
                assert!(on_its_way.is_empty() || two.lot().is_empty());
            }
            give(&mut two.a, std::mem::replace(&mut on_its_way, answer));
            assert_eq!(two.a.handed[&peer].applied, None);
            if last {
                let end = [
                    &[frame::END][..],
                    &cut.to_le_bytes(),
                    &(all.len() as u64).to_le_bytes(),
                ]
                .concat();
                two.wire.send(two.a.machine(), peer, vec![end]).unwrap();
                assert!(two.b.receive().is_empty());
                break;
            }
        }
        give(&mut two.a, on_its_way);
        assert_eq!(two.a.handed[&peer].applied, Some(cut));
        assert!(two.lot().is_empty() && two.passes.len() == 1);
        all.sort();
        whole.sort();
        assert!(all.len() >= 1_500 && all == whole);
    }

    #[test]
    fn handover_with_an_erased_row_is_settled_by_its_first_pass() {
        let [mut owner, mut copy] = paired(Default::default(), 0);
        let key = owner.keep_record("erased while the copy was away", log_place());
        owner.exchange_with(&mut copy);
        owner.erase(&key, log_place());
        let mut two = Two::of([copy, owner]);
        let (cut, peer) = (two.a.gate.seq(), two.b.machine());
        let mut refused = Vec::new();
        loop {
            let lot = two.lot();
            if lot.is_empty() {
                break;
            }
            for (_, report) in give(&mut two.b, lot) {
                refused.extend(report.refused);
            }
            let answers = two.answers();
            assert!(answers.iter().all(|(_, word)| word[0] != frame::REFUSED));
            give(&mut two.a, answers);
        }
        assert!(!refused.is_empty() && refused.iter().all(is_settled));
        let handed = &two.a.handed[&peer];
        assert_eq!((handed.applied, handed.applied_owes), (Some(cut), None));
        let later = two.a.carriage.longest_pause_ms * 10;
        two.vaults[0].machine.later(later);
        assert!(two.lot().is_empty() && two.passes.len() == 1);
    }

    #[test]
    fn handover_with_units_refused_for_now_ends_and_is_owed_again() {
        let vaults = paired(Default::default(), 2 * handover::FIRST);
        let mut two = Two::of(vaults);
        let (cut, peer) = (two.a.gate.seq(), two.b.machine());
        let mut through = 0;
        for unreadable in [1, usize::MAX] {
            let mut lot = two.lot();
            let (units, last) = units_of(&lot);
            assert_eq!(last, through > 0);
            through += units.len();
            let refused = unreadable.min(units.len());
            for (_, part) in &mut lot[..refused] {
                part.truncate(18);
            }
            let report = give(&mut two.b, lot).remove(0).1;
            assert_eq!(report.refused.len(), refused);
            let answers = two.answers();
            let mut words = vec![frame::refused(cut, refused)];
            words.extend(words_for(&two.b.gate, cut, through, last));
            assert_eq!(
                answers,
                words
                    .into_iter()
                    .map(|word| (peer, word))
                    .collect::<Vec<_>>()
            );
            give(&mut two.a, answers);
        }
        let handed = &two.a.handed[&peer];
        let owed = (Some(cut), Some(REFUSED_OWES));
        assert_eq!((handed.applied, handed.applied_owes), owed);
    }

    #[test]
    fn handover_without_a_word_goes_on_one_lot_a_wait_and_then_begins_again() {
        let units = handover::FIRST + handover::MAX_LOT_UNITS + 1;
        let mut two = Two::of(paired(Default::default(), units));
        let (cut, peer) = (two.a.gate.seq(), two.b.machine());
        let (first_ms, patience) = (two.a.carriage.longest_pause_ms, handover::PATIENCE as u64);
        let mut passes = Vec::new();
        // The waits of a pass that begins again are twice as long: a slow path is not filled with copies.
        for wait_ms in [first_ms, 2 * first_ms] {
            let mut pass = vec![two.lot(), two.lot()];
            for waits in [1, patience - 1] {
                assert!(two.lot().is_empty());
                two.vaults[0].machine.later(waits * wait_ms - 1);
                assert!(two.lot().is_empty());
                two.vaults[0].machine.later(1);
                if waits == 1 {
                    pass.push(two.lot());
                }
            }
            assert!(units_of(&pass[2]).1);
            passes.push(pass);
        }
        assert!(passes[0] == passes[1]);
        // Its word for the whole comes at last.
        give(&mut two.a, vec![(peer, word(cut, 0, true))]);
        assert_eq!(two.a.handed[&peer].applied, Some(cut));
        assert!(two.lot().is_empty() && two.passes.len() == 2);
    }

    #[test]
    fn handover_asks_for_so_many_large_bytes_at_a_time_and_waits_as_long_as_they_take() {
        let [large, small, next] = [(1, 5), (2, 2), (3, 5)].map(|(hash, mib)| {
            core_replica::encode_ask(&core_replica::PieceAsk {
                row: core_rows::store::RowKey::new(Name::new("test.file"), [hash]),
                hash: core_rows::store::BlobHash([hash; 32]),
                from: 0,
                len: mib << 20,
            })
        });
        let owed = |on_the_way: &BTreeMap<Vec<u8>, Instant>, missed: &[&Vec<u8>]| {
            let mut owed = Vec::new();
            let mut asking = Asking::of(on_the_way, &mut owed);
            missed.iter().for_each(|ask| asking.add(ask));
            owed
        };
        let ask = |ask: &Vec<u8>| frame::of(frame::ASK, ask);
        let mut on_the_way = BTreeMap::new();
        let first = owed(&on_the_way, &[&large, &small, &next, &large]);
        assert_eq!(first, [ask(&large), ask(&small)]);
        let now = Instant::now();
        note_asks(&mut on_the_way, &first);
        assert!(on_the_way[&large] >= now + Duration::from_secs(80));
        assert!(on_the_way[&small] >= now + Duration::from_secs(80 + 32));
        assert!(owed(&on_the_way, &[&large, &small, &next]).is_empty());
        // The large one came.
        on_the_way.remove(&large);
        assert_eq!(owed(&on_the_way, &[&small, &next]), [ask(&next)]);
    }

    #[test]
    fn handover_says_no_word_for_a_lot_behind_one_that_waits_for_a_piece() {
        let (pack, body) = proofs_host::large_files::filing();
        let build = Build::default().with_pack(pack, body);
        let units = handover::FIRST + handover::MAX_LOT_UNITS + 1;
        let [mut owner, copy] = paired(build, units);
        owner.file("a", b"the file", log_place());
        let mut two = Two::of([owner, copy]);
        let (cut, peer) = (two.a.gate.seq(), two.b.machine());
        let mut through = 0;
        let ask = loop {
            let lot = two.lot();
            through += units_of(&lot).0.len();
            give(&mut two.b, lot);
            let answers = two.answers();
            if !two.b.waiting.is_empty() {
                break answers;
            }
            give(&mut two.a, answers);
        };
        assert!(ask.len() == 1 && ask[0].1[0] == frame::ASK);
        let behind = two.lot();
        let (units, last) = units_of(&behind);
        through += units.len();
        let report = give(&mut two.b, behind).remove(0).1;
        assert!(report.taken > 0 && report.waiting == 0);
        assert!(two.answers().is_empty() && two.lot().is_empty());
        let next = |two: &Two| two.a.handed[&peer].next_try(cut).unwrap().0;
        let without = next(&two);
        give(&mut two.a, ask);
        let carried_ms = 1_000 * PIECES_ASKED_BYTES / SLOW_PATH_BYTES;
        assert_eq!(next(&two), without + carried_ms);
        let piece = two.lot();
        assert_eq!(give(&mut two.b, piece)[0].1.waiting, 0);
        assert_eq!(
            two.answers(),
            words_for(&two.b.gate, cut, through, last)
                .into_iter()
                .map(|w| (peer, w))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn handover_refusals_are_told_by_word_and_count_with_no_text_of_a_row() {
        let from = MachineId::of(&[b"sender"]);
        let refused = [
            core_memory::words::ROW_ERASED,
            core_replica::words::UNIT_UNREADABLE,
            core_replica::words::WRITTEN_AFTER_REMOVAL,
            core_memory::words::ROW_ERASED,
        ]
        .map(|word| Refusal::new(word, "a line of the diary"));
        assert_eq!(
            refusals_told(from, &refused),
            format!(
                "host.receive: refused 4 units of the machine {}: retryable replica.unit_unreadable=1, \
                 settled memory.row_erased=2, settled replica.written_after_removal=1",
                &from.0.to_hex()[..12]
            )
        );
    }
    #[test]
    fn r2_06_reopened_receiver_delivers_beyond_stale_and_sender_recovers_full_pass() {
        let mut two = Two::of(paired(Default::default(), 4));
        let (sender_id, peer) = (two.a.machine(), two.b.machine());
        let cut = two.a.gate.seq();

        // 1) Initial full pass completes; A records B's retention mark m0.
        loop {
            let lot = two.lot();
            if lot.is_empty() {
                break;
            }
            let (_, last) = units_of(&lot);
            let _ = give(&mut two.b, lot);
            let ans = two.answers();
            give(&mut two.a, ans);
            if last {
                break;
            }
        }
        let m0 = two.b.gate.retention_mark().unwrap();
        assert_eq!(two.a.handed[&peer].applied, Some(cut));
        assert_eq!(two.a.handed[&peer].applied_retained, Some(m0));
        assert!(two.a.handed[&peer].applied_by.is_some());

        // 2) Simulate B reopening: B has a fresh boot id (different from m0) and has NOT met A yet!
        two.b.met.clear();
        two.b.handed.clear();
        let stale_mark = RetentionMark {
            boot: core_base::fingerprint::Id::of(
                core_base::fingerprint::Purpose::new("test.r2_06.old_boot"),
                &[b"pre-reopen-boot"],
            ),
            evictions: m0.evictions,
        };
        assert!(!two.b.gate.retains(stale_mark));

        // 3) A sends a Beyond(next_commit, stale_mark) pass to B.
        let next_commit = cut + 1;
        two.a.handed.get_mut(&peer).unwrap().applied_retained = Some(stale_mark);
        let beyond_frames = vec![
            (sender_id, frame::beyond(next_commit, stale_mark)),
            (sender_id, frame::commit(frame::AT, next_commit)),
        ];
        let _ = give(&mut two.b, beyond_frames);

        // 4) Even though B.met is EMPTY (reopened with no explicit meet), BOTH Carry::Few and
        //    Carry::All MUST select A to deliver BEYOND_STALE back to A without emitting units!
        assert!(
            two.b.has_few_for(sender_id, two.b.clock.now()),
            "Carry::Few must deliver queued BEYOND_STALE to unmet sender"
        );
        let stale_reply = two.answers();
        assert_eq!(
            stale_reply,
            vec![(peer, frame::commit(frame::BEYOND_STALE, next_commit))],
            "reopened receiver must deliver BEYOND_STALE even with empty met set"
        );
        assert!(
            !two.b.met.contains(&sender_id),
            "delivering BEYOND_STALE must not prematurely mark unmet peer as met"
        );

        // 5) Deliver BEYOND_STALE to A: A clears applied_by/applied_retained so its next pass
        //    is a non-Beyond full pass!
        give(&mut two.a, stale_reply);
        assert!(two.a.handed[&peer].applied_by.is_none());
        assert!(two.a.handed[&peer].applied_retained.is_none());
    }

    #[test]
    fn r3_01_direct_receive_discards_split_cut_so_later_turn_cannot_certify_prefix() {
        let mut two = Two::of(paired(Default::default(), 1_500));
        let (sender_id, peer) = (two.a.machine(), two.b.machine());
        let lot1 = two.lot();
        assert!(!lot1.is_empty());
        assert_ne!(lot1.last().unwrap().1[0], frame::END, "need multi-lot pass");

        // 1) Consume Lot 1 via direct `Host::receive()` (bypasses `take_in` bookkeeping).
        let raw_lot1: Vec<Vec<u8>> = lot1.into_iter().map(|(_, f)| f).collect();
        two.wire.send(sender_id, peer, raw_lot1).unwrap();
        let direct = two.b.receive();
        assert!(!direct.is_empty() && direct[0].1.taken > 0);
        // Split cut must have been discarded immediately.
        assert!(two.answers().is_empty());

        // 2) Send Lot 2 (nonzero offset) + END into `take_in` (`give`): because the prefix was
        //    consumed directly without retention/wait tracking, `Incoming` must reject the
        //    continuation and emit NO `APPLIED` word!
        let lot2 = two.lot();
        assert!(!lot2.is_empty());
        let _ = give(&mut two.b, lot2);
        assert!(
            two.answers().is_empty(),
            "continuation of directly-consumed split cut must never emit APPLIED"
        );
    }
}
