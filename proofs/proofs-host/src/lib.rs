//! Pack proofs run against a temporary vault opened by the base host. Install, grant, hold and
//! approval all go through the Gate. Use [`Machine`] when the test drives the host itself.
//!
//! ```text
//! let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
//! vault.install(&declaration());
//! let put: PutOutput = vault.owner(verbs::PUT, &PutArgs { text: "buy seeds".into() }, home);
//! ```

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

// A fork inherits open keystore and Store descriptors until exec has closed them.
// The parent can resume first, so the write lock must span the whole command (ph-10).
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

// Hosts, clients and sandboxes can also start children outside output_of.
// Retry only a *closed* vault's transient inherited locks, never a different refusal.
const A_STARTED_COPY_LETS_GO: Duration = Duration::from_secs(10);

fn once_a_started_copy_lets_go<T>(locked: Name, mut open: impl FnMut() -> Result<T, Refusal>) -> Result<T, Refusal> {
    let since = Instant::now();
    loop {
        match open() {
            Err(refusal) if refusal.word == locked && since.elapsed() < A_STARTED_COPY_LETS_GO => std::thread::sleep(Duration::from_millis(10)),
            opened => return opened,
        }
    }
}

fn opening_files() -> std::sync::RwLockReadGuard<'static, ()> {
    NO_STARTED_PROCESS_RUNS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
}

fn with_keys<T>(path: &Path, read: impl FnOnce(Keystore) -> T) -> T {
    let _guard = opening_files();
    let keys =
        once_a_started_copy_lets_go(core_secret::words::KEYSTORE_LOCKED, || Keystore::open(path))
            .expect("the keystore opens again");
    read(keys)
}

/// A clock the test sets: the host reads its time from the value it is handed.
pub struct SetClock(AtomicU64);

impl Clock for SetClock {
    fn now(&self) -> Times {
        let now = Moment(self.0.load(Ordering::SeqCst));
        Times { recording: now, authority: now }
    }
}

/// Advances a millisecond per read, so a deadline allows the same number of reads on every host.
#[derive(Default)]
pub struct MillisecondALook(AtomicU64);

impl SteadyClock for MillisecondALook {
    fn micros(&self) -> u64 {
        self.0.fetch_add(1_000, Ordering::SeqCst)
    }
}

/// Clones share one steady clock. Only [`MovedByHand::later`] advances it.
#[derive(Clone, Default)]
pub struct MovedByHand(Arc<AtomicU64>);

impl MovedByHand {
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

/// Leave room for door sockets and give workers a real path even where /tmp is a symlink.
pub(crate) fn a_folder() -> tempfile::TempDir {
    let root = std::env::temp_dir().canonicalize().expect("the temporary root");
    let root = if root.as_os_str().len() > 40 {
        Path::new("/tmp").canonicalize().expect("the short temporary root")
    } else {
        root
    };
    tempfile::tempdir_in(root).expect("a temporary folder")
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

    pub fn folder(&self) -> &Path {
        self.dir.path()
    }

    pub fn data(&self) -> PathBuf {
        self.dir.path().join("vault")
    }

    pub fn keys(&self) -> PathBuf {
        self.dir.path().join("keys")
    }

    /// The base host's opening on these folders with this clock: a rooted vault whose first person is "Ann", no
    /// pack, a network that reaches nothing.
    pub fn opening(&self) -> Opening {
        Opening { clock: self.clock.clone(), first_person: "Ann".to_string(), ..Opening::on_this_machine(self.data(), self.keys()) }
    }

    pub fn open(&self) -> Host {
        open(self.opening())
    }

    pub fn at(&self, ms: u64) {
        self.clock.0.store(ms, Ordering::SeqCst);
    }

    pub fn later(&self, ms: u64) {
        self.clock.0.fetch_add(ms, Ordering::SeqCst);
    }

    pub fn now(&self) -> u64 {
        self.clock.0.load(Ordering::SeqCst)
    }

    /// Only after closing the host. The keystore and Store both require a single writer.
    pub fn closed_store(&self) -> Store {
        self.closed_store_with_writer().0
    }

    pub fn closed_store_with_writer(&self) -> (Store, core_store::WriteHandle) {
        self.open_closed_store(|key| Store::open(&self.data(), key, FORMAT_STAMP))
    }

    fn with_store_key<T>(&self, read: impl FnOnce(Arc<FileKey>) -> T) -> T {
        with_keys(&self.keys(), |mut keys| {
            let (_, key) = keys
                .file_key_for_folder(&self.data())
                .expect("the Store's file key, found by the folder");
            read(Arc::new(key))
        })
    }

    fn open_closed_store<T>(&self, open: impl Fn(Arc<FileKey>) -> Result<T, Refusal>) -> T {
        self.with_store_key(|key| {
            once_a_started_copy_lets_go(core_store::words::WRITER_LOCKED, || open(key.clone()))
                .expect("the Store opens again")
        })
    }

    /// Every row of the closed vault as it is stored: the scan behind "no token in any row" and "no content after
    /// the erase".
    pub fn stored_rows(&self) -> Vec<(RowKey, Row)> {
        self.closed_store().snapshot().raw_rows().map(|(key, row)| (key.clone(), row.clone())).collect()
    }

    /// The files of the CLOSED vault's Store, opened with the folder's key and unpacked: the files of rows the
    /// journal's head names, a compaction's among them. The host must be closed first.
    pub fn unpacked(&self) -> core_store::Unpacked {
        self.with_store_key(|key| {
            let files = core_store::FolderFiles::new(&self.data());
            core_store::unpack(&files, &key).expect("the Store's files unpack")
        })
    }

    /// Every row that is on the disk while a host serves the vault, for a test whose act keeps the door from answering:
    /// read from a copy of the two folders. `None`: the copy was made in the middle of a write; the next one may read.
    pub fn rows_so_far(&self) -> Option<Vec<(RowKey, Row)>> {
        let copy = Machine::beside(self);
        copied(&self.data(), &copy.data()).ok()?;
        copied(&self.keys(), &copy.keys()).ok()?;
        let _guard = opening_files();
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
    let _guard = opening_files();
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

/// The call waits for somebody's yes (`CallAnswer::Held`): the held act. The test stops at any other answer.
#[track_caller]
pub fn held(answer: CallAnswer) -> core_gate::HeldId {
    match answer {
        CallAnswer::Held { held, .. } => held,
        other => panic!("the call is not held: {other:?}"),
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
