//! The set-up every pack's tests through the Gate share: what a pack or a host would see is tested through the real
//! Gate on a vault in a temporary folder, opened by the base host.
//!
//! A pack's tests name this crate for their set-up and write none of it again:
//!
//! ```text
//! let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
//! vault.install(&declaration());
//! let put: PutOutput = vault.owner(verbs::PUT, &PutArgs { text: "buy seeds".into() }, home);
//! ```
//!
//! - [`Machine`]: one machine's two folders and the clock a test sets; what a test of the host itself opens.
//! - [`Vault`]: a machine with its ROOTED vault opened through the base host, and every call a test makes: the
//!   Owner's ([`Vault::owner`]), a person's on a device ([`Vault::call_as`]), the ticks, close and reopen, the
//!   install of a pack, the Owner's confirm of a held act, a Setting, the erase, the scan of every stored row.
//! - [`Vault::let_in`]: a second person, invited and accepted the real way, with a role.
//! - [`Vault::pair_a_second_machine`]: a second machine of the same vault with a host of its own, so that a call
//!   "as a machine" exists ([`Vault::as_this_machine`]).
//! - [`calling_pack`]: a small pack whose one verb calls a verb it is given by name, so that a call "as another
//!   pack" exists.
//! - [`linking_pack`]: a small pack of entities linked by edges of its own, so that a walk of the graph index has
//!   links to follow.
//! - [`running_pack`]: a small pack whose run makes one call for the agent who started it, so that an agent's narrowed
//!   run exists.
//! - [`long_turns`]: ten thousand long turns of a working conversation and forty questions about them, put in a vault
//!   the program serves ([`program::Home::put_long_turns`]): the fill the bars at ten thousand turns are measured on.
//! - [`Steered`]: a pack's body with one step of the test's in front of it, for a race or a row of an earlier build.
//! - The stand-in service of `proofs-outside-service` ([`Service`], [`Route`], [`Answer`]) and
//!   [`Build::reaching`], which leads a destination's name to it; over TLS, with a throw-away [`Authority`],
//!   [`Build::reaching_over_tls`].
//!
//! Nothing here writes a row by hand, gives a Grant by hand or lifts a hold by hand: every step is a verb of the
//! core's, called as the Owner, or a tick.

mod archive;
pub mod between;
pub mod calling_pack;
pub mod read_pair;
pub mod cards;
pub mod copies;
pub mod embedder;
pub mod grant_history;
pub mod http;
pub mod javascript;
pub mod joined;
mod kept_login;
pub mod kit;
mod large_bytes;
pub mod linking_pack;
pub mod long_turns;
pub mod models;
pub mod native;
pub mod openings;
pub mod mcp;
mod people;
pub mod program;
pub mod projects;
pub mod running_pack;
pub mod seats;
pub mod large_files;
pub mod texts;
pub mod threads;
mod second_machine;
pub mod sessions;
mod signed_set_at;
pub mod stage;
mod started_project;
mod steered;
pub mod tier_of;
mod vault;

pub use core_checkin::port::{
    Delivery as NoticeDelivery, Notice as CheckinNotice, Notifier as CheckinNotifier,
};
pub use core_checkin::{ProofKind, Reply, TABLE_ASK, WORK_NOTICE};
pub use core_grant::{
    ActPowerJudgement, ActPowerSource, Giver, Grant, GrantId, Reach, setting_key_power,
};
pub use core_secret::KeyHandle;
pub use core_vault::log::log_place;
pub use core_line::{LineId, Unit, UnitClass};
pub use core_setting::SettingPlace;
pub use host_node::outside::{Address, HttpPort, Network, Reached, Resolver};
pub use host_node::{Host, Opening};
pub use people::{LetIn, host_account};
pub use proofs_harness::recording::holds;
pub use proofs_outside_service::{Answer, Authority, Certified, Mode, Route, Seen, Service, an_address_that_refuses};
pub use steered::{Aside, KEPT_ASIDE, Steered, SteeredCall, Steps};
pub use vault::{Build, DeviceKeys, Vault};

use core_gate::open::FORMAT_STAMP;
use core_gate::types::{CallAnswer, CallId, Clock, Receipt, SteadyClock, Times};
use core_pack_api::ActInput;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Row, RowKey};
use core_secret::{FileKey, Keystore};
use core_store::Store;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

/// Written while a process that a test started runs, read while a test opens a keystore or a vault. A started
/// process holds, from its start until a moment after it runs its own program, a copy of every lock file the
/// tests of this process have open: a keystore or a Store that a test closes inside that moment stays locked, and
/// its next open is refused ("another process holds this keystore"). The system lets the starter go on before
/// the copies are closed, so the lock is kept until the process has ended: an open that waits here starts after.
static NO_STARTED_PROCESS_RUNS: RwLock<()> = RwLock::new(());

/// Does `work`, which starts programs; no test of this process opens a keystore or a vault before it is done.
pub fn while_none_opens<T>(work: impl FnOnce() -> T) -> T {
    let _it_runs = NO_STARTED_PROCESS_RUNS.write().unwrap_or_else(PoisonError::into_inner);
    work()
}

/// Runs `program` to its end, as `Command::output` does; no test of this process opens a keystore or a vault
/// before it has ended.
pub fn output_of(program: &mut Command) -> Output {
    while_none_opens(|| program.output().expect("the program runs"))
}

/// How long the open of a CLOSED vault's folder waits for a started process to let go of its copy of their lock.
const A_STARTED_COPY_LETS_GO: Duration = Duration::from_secs(10);

/// Runs `open` again while it is refused with `locked`, for at most [`A_STARTED_COPY_LETS_GO`]. A process that is
/// started outside [`output_of`] (a host or a client a test of this binary runs, a host's own child, an outside
/// program, a sandbox) holds, as [`NO_STARTED_PROCESS_RUNS`] says, a copy of every lock file open here until a
/// moment after it runs its own program: the keystore or the Store that a test has just closed is refused for that
/// moment. The vault was closed, so that copy is the only other holder and lets go. A lock that is still held
/// after the bound is refused as before.
fn once_a_started_copy_lets_go<T>(locked: Name, mut open: impl FnMut() -> Result<T, Refusal>) -> Result<T, Refusal> {
    let since = Instant::now();
    loop {
        match open() {
            Err(refusal) if refusal.word == locked && since.elapsed() < A_STARTED_COPY_LETS_GO => std::thread::sleep(Duration::from_millis(10)),
            opened => return opened,
        }
    }
}

/// The keystore of a CLOSED vault, opened again at `keys` by a test (the host is closed first: one writer). The
/// caller holds [`NO_STARTED_PROCESS_RUNS`] for reading while it is open.
pub(crate) fn keystore_again(keys: &Path) -> Keystore {
    once_a_started_copy_lets_go(core_secret::words::KEYSTORE_LOCKED, || Keystore::open(keys)).expect("the keystore opens again")
}

/// A clock the test sets: the host reads its time from the value it is handed.
pub struct SetClock(AtomicU64);

impl Clock for SetClock {
    fn now(&self) -> Times {
        let now = Moment(self.0.load(Ordering::SeqCst));
        Times { recording: now, authority: now }
    }
}

/// A steady clock on which a millisecond passes with each look at it, and at no other time. An act's deadline of `n` ms
/// then ends its reads at the `n`th look they take, on a fast machine and on a slow one. A host reads its time from it
/// when it is handed in as the opening's `ports.steady` ([`Build::opening_with`]).
#[derive(Default)]
pub struct MillisecondALook(AtomicU64);

impl SteadyClock for MillisecondALook {
    fn micros(&self) -> u64 {
        self.0.fetch_add(1_000, Ordering::SeqCst)
    }
}

/// A steady clock that stands still however often it is looked at, and moves when the test moves it
/// ([`MovedByHand::later`]): the time of an act is then over at the very step of it the test moves the clock in. Its
/// clones are one clock: the host reads its time from the one it is handed as the opening's `ports.steady`
/// ([`Build::opening_with`]), and the test moves another.
#[derive(Clone, Default)]
pub struct MovedByHand(Arc<AtomicU64>);

impl MovedByHand {
    /// `ms` milliseconds pass.
    pub fn later(&self, ms: u64) {
        self.0.fetch_add(ms * 1_000, Ordering::SeqCst);
    }
}

impl SteadyClock for MovedByHand {
    fn micros(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// One machine: its two folders in a temporary directory, and its clock (1,000 ms at the start).
pub struct Machine {
    dir: tempfile::TempDir,
    clock: Arc<SetClock>,
}

impl Default for Machine {
    fn default() -> Machine {
        Machine::new()
    }
}

/// A temporary folder whose path is short: a door's socket stands in it, and the system takes 107 bytes for the path of one.
/// Where the runner's own temporary folder is deep, `/tmp` holds it.
pub(crate) fn a_folder() -> tempfile::TempDir {
    let own = std::env::temp_dir();
    let short = if own.as_os_str().len() > 40 { Path::new("/tmp") } else { &own };
    tempfile::tempdir_in(short).expect("a temporary folder")
}

/// Copies a folder's files and folders, each as private as it was; a door's socket is left out.
fn copied(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    std::fs::set_permissions(to, std::fs::metadata(from)?.permissions())?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (kind, at) = (entry.file_type()?, to.join(entry.file_name()));
        if kind.is_dir() {
            copied(&entry.path(), &at)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), at)?;
        }
    }
    Ok(())
}

impl Machine {
    pub fn new() -> Machine {
        Machine { dir: a_folder(), clock: Arc::new(SetClock(AtomicU64::new(1_000))) }
    }

    /// Another machine with folders of its own that reads the same clock: one test's time for both.
    pub fn beside(other: &Machine) -> Machine {
        Machine { dir: a_folder(), clock: other.clock.clone() }
    }

    /// The temporary directory that holds the two folders.
    pub fn folder(&self) -> &Path {
        self.dir.path()
    }

    /// The Store's folder.
    pub fn data(&self) -> PathBuf {
        self.dir.path().join("vault")
    }

    /// The keystore's folder.
    pub fn keys(&self) -> PathBuf {
        self.dir.path().join("keys")
    }

    /// The base host's opening on these folders with this clock: a rooted vault whose first person is "Ann", no
    /// pack, a network that reaches nothing.
    pub fn opening(&self) -> Opening {
        Opening { clock: self.clock.clone(), first_person: "Ann".to_string(), ..Opening::on_this_machine(self.data(), self.keys()) }
    }

    /// Opens the vault of these folders with the base host as it stands.
    pub fn open(&self) -> Host {
        open(self.opening())
    }

    /// Sets the clock.
    pub fn at(&self, ms: u64) {
        self.clock.0.store(ms, Ordering::SeqCst);
    }

    /// The clock, `ms` later.
    pub fn later(&self, ms: u64) {
        self.clock.0.fetch_add(ms, Ordering::SeqCst);
    }

    pub fn now(&self) -> u64 {
        self.clock.0.load(Ordering::SeqCst)
    }

    /// The Store of the CLOSED vault: its folder opened again with the machine's keystore (no verb shows every
    /// row). The host must be closed first: the folder has one writer.
    pub fn closed_store(&self) -> Store {
        self.closed_store_with_writer().0
    }

    /// Like [`Machine::closed_store`], keeping the [`core_store::WriteHandle`] for tests that
    /// seed legacy on-disk rows before starting the host.
    pub fn closed_store_with_writer(&self) -> (Store, core_store::WriteHandle) {
        let _no_started_process_runs =
            NO_STARTED_PROCESS_RUNS.read().unwrap_or_else(PoisonError::into_inner);
        let mut keystore = keystore_again(&self.keys());
        let (_, key) = keystore
            .file_key_for_folder(&self.data())
            .expect("the Store's file key, found by the folder");
        let key: Arc<FileKey> = Arc::new(key);
        once_a_started_copy_lets_go(core_store::words::WRITER_LOCKED, || {
            Store::open(&self.data(), key.clone(), FORMAT_STAMP)
        })
        .expect("the Store opens again")
    }

    /// Every row of the closed vault as it is stored: the scan behind "no token in any row" and "no content after
    /// the erase".
    pub fn stored_rows(&self) -> Vec<(RowKey, Row)> {
        self.closed_store().snapshot().raw_rows().map(|(key, row)| (key.clone(), row.clone())).collect()
    }

    /// The files of the CLOSED vault's Store, opened with the folder's key and unpacked: the files of rows the
    /// journal's head names, a compaction's among them. The host must be closed first.
    pub fn unpacked(&self) -> core_store::Unpacked {
        let mut keystore = keystore_again(&self.keys());
        let (_, key) = keystore
            .file_key_for_folder(&self.data())
            .expect("the Store's file key, found by the folder");
        let files = core_store::FolderFiles::new(&self.data());
        core_store::unpack(&files, &key).expect("the Store's files unpack")
    }

    /// Every row that is on the disk while a host serves the vault, for a test whose act keeps the door from answering:
    /// read from a copy of the two folders. `None`: the copy was made in the middle of a write; the next one may read.
    pub fn rows_so_far(&self) -> Option<Vec<(RowKey, Row)>> {
        let copy = Machine::beside(self);
        copied(&self.data(), &copy.data()).ok()?;
        copied(&self.keys(), &copy.keys()).ok()?;
        let _no_started_process_runs = NO_STARTED_PROCESS_RUNS
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let mut keystore = Keystore::open(&copy.keys()).ok()?;
        let (_, key) = keystore.file_key_for_folder(&copy.data()).ok()?;
        let (store, _) = Store::open(&copy.data(), Arc::new(key), FORMAT_STAMP).ok()?;
        let rows = store.snapshot();
        let rows = rows.raw_rows();
        Some(rows.map(|(key, row)| (key.clone(), row.clone())).collect())
    }

    /// True when a row of the closed vault holds `value`, in its body or in its key: for "no row holds the login".
    pub fn a_stored_row_holds(&self, value: &[u8]) -> bool {
        self.stored_rows().iter().any(|(key, row)| holds(&row.body, value) || holds(&key.key, value))
    }

    /// True when the BODY of a row of the closed vault holds `value`: for "the pack kept the answer", which a
    /// row's key alone does not prove.
    pub fn a_stored_body_holds(&self, value: &[u8]) -> bool {
        self.stored_rows().iter().any(|(_, row)| holds(&row.body, value))
    }
}

/// Opens a vault with the base host; a refusal fails the test with its words.
pub fn open(opening: Opening) -> Host {
    let _no_started_process_runs = NO_STARTED_PROCESS_RUNS.read().unwrap_or_else(PoisonError::into_inner);
    Host::open(opening).unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"))
}

/// The frame of a call around a verb's own arguments.
pub fn frame(args: Vec<u8>) -> Vec<u8> {
    frame_of_bytes(args).encode()
}

fn frame_of_bytes(args: Vec<u8>) -> ActInput {
    ActInput { args, ..ActInput::default() }
}

/// The one place a verb's arguments become the frame of a call.
pub(crate) fn frame_of<T: Serialize>(args: &T) -> ActInput {
    frame_of_bytes(postcard::to_allocvec(args).expect("plain data"))
}

/// One call of the Owner on a HOST A TEST HOLDS ITSELF (no [`Vault`]), proved by the key this machine signs with,
/// at the place of the vault's own rows: the Gate's answer as it is. `name` makes the call's id.
pub fn owner_answer_on_host<T: Serialize>(host: &mut Host, name: &str, verb: &'static str, args: &T) -> CallAnswer {
    host.call_with_this_machines_key(CallId::of(&[name.as_bytes()]), Name::new(verb), frame_of(args).encode(), core_vault::log::log_place()).expect("this machine keeps the Owner's key")
}

/// The same call, which must be done: its output and its receipt.
pub fn owner_call<T: Serialize>(host: &mut Host, name: &str, verb: &'static str, args: &T) -> (Vec<u8>, Receipt) {
    done(owner_answer_on_host(host, name, verb, args), &Name::new(verb))
}

/// An output read as its form.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).unwrap_or_else(|e| panic!("the output reads as its form: {e}"))
}

/// The rows the Store's snapshots of this process handed out so far (`core_store::rows_read`), the Store's own count
/// of what reads cost: one read's cost is the difference over it, where nothing else of the process reads meanwhile.
pub fn rows_read() -> u64 {
    core_store::rows_read()
}

/// The output and the receipt of a call that must be done.
#[track_caller]
pub fn done(answer: CallAnswer, verb: &Name) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the call of {verb} is done: {other:?}"),
    }
}

/// The refusal of a call that must be refused.
#[track_caller]
pub fn refused(answer: CallAnswer) -> Refusal {
    refused_with_receipt(answer).0
}

/// The refusal of a call that must be refused, with the receipt the Gate wrote of it when it wrote one.
#[track_caller]
pub fn refused_with_receipt(answer: CallAnswer) -> (Refusal, Option<Receipt>) {
    match answer {
        CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
        other => panic!("the call is refused: {other:?}"),
    }
}
