//! `Gate::open_existing`: the open of a vault made and rooted before, which makes nothing. A folder
//! that keeps no vault, a store that holds no commit and a first commit with no root are refused,
//! the store's folder and the keystore's folder left byte for byte as they were; a rooted vault
//! opens with its identity and its commit number. The ordinary `Gate::open` still makes a vault in
//! an empty folder, opens it again, and roots a vault whose rooting an earlier open left undone.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_gate::open::{FORMAT_STAMP, OpenArgs, OpenRequest, RecoveryRoot, Start, StoreAt};
use core_gate::words::CANNOT_OPEN;
use core_gate::{Gate, Times};
use core_rows::scope::Moment;
use core_rows::store::View;
use core_secret::{FILE_KEY_NAME_FILE, FileKeyName, KeyHandle, Keystore};
use core_vault::VaultId;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Every folder and file found under some folders, with the bytes of each file.
type OnDisk = BTreeMap<PathBuf, Option<Vec<u8>>>;

/// A store's folder and a keystore's folder, side by side in a temporary folder.
struct Fixture {
    _dir: tempfile::TempDir,
    vault: PathBuf,
    keys: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let (vault, keys) = (dir.path().join("vault"), dir.path().join("keys"));
        Fixture {
            _dir: dir,
            vault,
            keys,
        }
    }

    /// An open of the store's folder with the keystore in `keys`; start C unless set.
    fn args_with(&self, keys: &Path) -> OpenArgs {
        let keystore = Keystore::open(keys).expect("the keystore opens");
        let times = Times {
            authority: Moment(1000),
            recording: Moment(1000),
        };
        OpenArgs::new(StoreAt::Folder(self.vault.clone()), keystore, times).first_person("Anne")
    }

    fn args(&self) -> OpenArgs {
        self.args_with(&self.keys)
    }

    /// What the store's folder and the keystore's folder hold.
    fn on_disk(&self) -> OnDisk {
        on_disk(&[&self.vault, &self.keys])
    }

    /// The store's commit number and the vault it holds, read by the Store alone (no Gate).
    fn store_state(&self) -> (u64, Option<VaultId>) {
        let text = std::fs::read_to_string(self.vault.join(FILE_KEY_NAME_FILE)).expect("a name");
        let name = FileKeyName::from_text(&text).expect("the name reads");
        let keystore = Keystore::open(&self.keys).expect("the keystore opens");
        let key = keystore
            .file_key_named(&name)
            .expect("the key is kept here");
        let (store, _handle) =
            core_store::Store::open(&self.vault, key, FORMAT_STAMP).expect("the store opens");
        let view = store.snapshot();
        (
            view.seq(),
            core_vault::log::identity(&view).map(|identity| identity.vault),
        )
    }
}

fn on_disk(folders: &[&Path]) -> OnDisk {
    let mut found = OnDisk::new();
    for folder in folders {
        walk(folder, &mut found);
    }
    found
}

fn walk(folder: &Path, found: &mut OnDisk) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    found.insert(folder.to_path_buf(), None);
    for entry in entries {
        let path = entry.expect("a folder entry").path();
        if path.is_dir() {
            walk(&path, found);
        } else {
            let bytes = std::fs::read(&path).expect("the file reads");
            found.insert(path, Some(bytes));
        }
    }
}

/// No folder or file came, went or changed.
fn assert_unchanged(before: &OnDisk, after: &OnDisk, case: &str) {
    let mut changed: Vec<&PathBuf> = before.keys().chain(after.keys()).collect();
    changed.retain(|path| before.get(*path) != after.get(*path));
    assert!(changed.is_empty(), "{case}: changed on disk: {changed:?}");
}

fn open_existing(args: OpenArgs) -> Result<Gate, Refusal> {
    Gate::open_existing(OpenRequest::from(args))
}

/// The refusal of an open that must be refused.
fn refused(opened: Result<Gate, Refusal>) -> Refusal {
    match opened {
        Ok(_) => panic!("the open was not refused"),
        Err(refusal) => refusal,
    }
}

#[test]
fn a_rooted_vault_reopens_with_its_identity_and_commit_number() {
    let f = Fixture::new();
    let made = Gate::open(f.args().start(Start::OwnersKey)).expect("the vault is made, rooted");
    let made_report = made.open_report().expect("the report of the open");
    assert!(
        made_report.rooted && made_report.vault.is_some(),
        "the fixture is a rooted vault"
    );
    let (vault, storage, seq) = (made_report.vault, made_report.storage, made.seq());
    drop(made);
    assert_eq!(
        f.store_state(),
        (seq, vault),
        "the store as the making open left it"
    );

    for round in 1..=2 {
        let opened = open_existing(f.args()).expect("the rooted vault opens");
        let report = opened.open_report().expect("the report of the open");
        assert!(report.rooted, "open {round}: rooted");
        assert_eq!(report.vault, vault, "open {round}: the same vault");
        assert_eq!(report.storage, storage, "open {round}: the same copy");
        assert_eq!(opened.seq(), seq, "open {round}: the same commit number");
    }
    assert_eq!(f.store_state(), (seq, vault), "the opens wrote no commit");
}

#[test]
fn a_folder_that_keeps_no_vault_is_refused_and_nothing_is_made() {
    let f = Fixture::new();
    drop(Keystore::open(&f.keys).expect("the keystore is made"));

    // No folder: no file key's name, so no key is looked up or made, and no store is opened.
    let before = f.on_disk();
    let refusal = refused(open_existing(f.args().start(Start::OwnersKey)));
    assert_eq!(refusal.word, CANNOT_OPEN, "{refusal}");
    assert_unchanged(&before, &f.on_disk(), "no folder");
    assert!(!f.vault.exists(), "no folder is made");

    // An empty folder: the same, and it stays empty.
    std::fs::create_dir(&f.vault).expect("an empty folder");
    let before = f.on_disk();
    let refusal = refused(open_existing(f.args().start(Start::OwnersKey)));
    assert_eq!(refusal.word, CANNOT_OPEN, "{refusal}");
    assert_unchanged(&before, &f.on_disk(), "an empty folder");

    // A store in memory holds nothing made before.
    let times = Times {
        authority: Moment(1000),
        recording: Moment(1000),
    };
    let args = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), times);
    let refusal = refused(open_existing(args.start(Start::OwnersKey)));
    assert_eq!(refusal.word, CANNOT_OPEN, "{refusal}");
}

#[test]
fn a_store_with_no_commit_is_refused_under_the_writer_lock_and_left_as_it_is() {
    let f = Fixture::new();
    // A store made and never written: its file key, the name beside it, the Store's own files.
    let mut keystore = Keystore::open(&f.keys).expect("the keystore opens");
    let (_, key) = keystore
        .file_key_for_folder(&f.vault)
        .expect("a file key is made");
    drop(keystore);
    let (store, handle) = core_store::Store::open(&f.vault, key, FORMAT_STAMP).expect("a store");
    assert_eq!(store.snapshot().seq(), 0, "the store holds no commit");

    // While another writer holds the store, the open does not judge it from outside the lock.
    let refusal = refused(open_existing(f.args()));
    assert_eq!(
        refusal.word,
        core_rows::store::words::WRITER_LOCKED,
        "{refusal}"
    );
    drop((store, handle));

    let before = f.on_disk();
    let refusal = refused(open_existing(f.args().start(Start::OwnersKey)));
    assert_eq!(refusal.word, CANNOT_OPEN, "{refusal}");
    assert_unchanged(&before, &f.on_disk(), "a store with no commit");
    assert_eq!(f.store_state(), (0, None), "no first commit, no vault");
}

#[test]
fn a_vault_started_with_no_root_is_refused_and_left_as_it_is() {
    let f = Fixture::new();
    let made = Gate::open(f.args()).expect("start C: the first commit alone");
    let report = made.open_report().expect("the report of the open");
    assert!(
        !report.rooted && report.vault.is_none(),
        "the fixture has no root"
    );
    let seq = made.seq();
    drop(made);
    let before = f.on_disk();

    let refusal = refused(open_existing(f.args()));
    assert_eq!(refusal.word, CANNOT_OPEN, "{refusal}");
    assert_unchanged(&before, &f.on_disk(), "a vault with no root yet");
    assert_eq!(
        f.store_state(),
        (seq, None),
        "no commit written, no root made"
    );
}

#[test]
fn a_rooting_left_undone_is_refused_and_not_finished() {
    let f = Fixture::new();
    let unavailable = KeyHandle(Id::of(Purpose::new("test.missing"), &[b"not enrolled"]));
    let held = RecoveryRoot::Held {
        root: unavailable,
        second: unavailable,
    };
    let first = f.args().start(Start::OwnersKey).recovery_root(held).open();
    assert!(
        first.is_err(),
        "the rooting is refused after the first commit"
    );
    let (seq, vault) = f.store_state();
    assert!(
        seq > 0 && vault.is_none(),
        "a first commit and no root: {seq} {vault:?}"
    );
    let before = f.on_disk();

    // Asked with start A, whose ordinary open would root the vault now.
    let refusal = refused(open_existing(f.args().start(Start::OwnersKey)));
    assert_eq!(refusal.word, CANNOT_OPEN, "{refusal}");
    assert_unchanged(&before, &f.on_disk(), "a rooting left undone");
    assert_eq!(
        f.store_state(),
        (seq, None),
        "no rooting, the commit number as it was"
    );

    // The ordinary open retried with start A roots it as before; then it opens existing-only.
    let rooted = Gate::open(f.args().start(Start::OwnersKey)).expect("the retry roots the vault");
    let report = rooted.open_report().expect("the report of the open");
    assert!(
        report.rooted && report.vault.is_some(),
        "rooted by the ordinary open"
    );
    let (vault, seq) = (report.vault, rooted.seq());
    drop(rooted);
    let opened = open_existing(f.args()).expect("the rooted vault opens");
    assert_eq!(
        opened.open_report().expect("the report of the open").vault,
        vault
    );
    assert_eq!(opened.seq(), seq, "the same commit number");
}

#[test]
fn a_vault_whose_file_key_is_not_kept_here_is_refused_and_no_key_is_made() {
    let f = Fixture::new();
    drop(Gate::open(f.args().start(Start::OwnersKey)).expect("a rooted vault"));
    // Another machine's keystore: the name beside the store names a key it does not keep.
    let other = Fixture::new();
    drop(Keystore::open(&other.keys).expect("another keystore is made"));
    let before = on_disk(&[&f.vault, &other.keys]);

    let refusal = refused(open_existing(f.args_with(&other.keys)));
    assert_eq!(
        refusal.word,
        core_secret::words::FILE_KEY_UNKNOWN,
        "{refusal}"
    );
    assert_unchanged(
        &before,
        &on_disk(&[&f.vault, &other.keys]),
        "a key kept elsewhere",
    );
}

#[test]
fn the_ordinary_open_still_makes_and_reopens_a_vault() {
    // Start A in an empty folder: the file key and its name made, the vault made and rooted.
    let f = Fixture::new();
    let made = Gate::open(f.args().start(Start::OwnersKey)).expect("the open makes a vault");
    let report = made.open_report().expect("the report of the open");
    assert!(report.rooted && report.vault.is_some(), "made and rooted");
    assert!(
        f.vault.join(FILE_KEY_NAME_FILE).is_file(),
        "the file key's name beside the store"
    );
    let (vault, storage, seq) = (report.vault, report.storage, made.seq());
    drop(made);
    let again = Gate::open(f.args().start(Start::OwnersKey)).expect("the open opens it again");
    let report = again.open_report().expect("the report of the open");
    assert!(report.rooted, "still rooted");
    assert_eq!(
        (report.vault, report.storage),
        (vault, storage),
        "the same vault and copy"
    );
    assert_eq!(again.seq(), seq, "the same commit number");
    drop(again);

    // Start C in an empty folder: made with no root, and opened again with none.
    let c = Fixture::new();
    let made = Gate::open(c.args()).expect("start C makes a vault with no root");
    assert!(
        !made.open_report().expect("the report of the open").rooted,
        "no root yet"
    );
    drop(made);
    let again = Gate::open(c.args()).expect("start C opens it again");
    assert!(
        !again.open_report().expect("the report of the open").rooted,
        "still no root"
    );
}
