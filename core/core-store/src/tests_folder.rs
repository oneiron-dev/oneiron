//! Need G38, the erase's side of a materialized folder: the proof over the folders a build that
//! laid them left on the disk. Nothing in this crate lays one, so each test writes the tree and
//! its manifest as that build did.

use crate::folder::FolderEntry;
use crate::tests::*;
use crate::*;
use core_base::fingerprint::Id;
use core_secret::FileKey;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn lease(row: &str) -> FolderLease {
    FolderLease {
        row: key(row),
        machine: Id::of(P, &[b"machine-1"]),
        attempt: Id::of(P, &[b"try-1"]),
    }
}

fn put_op(k: &str) -> Op {
    let d = draft(k, k);
    Op::Put {
        key: d.key.clone(),
        row: Row::new(d.kind, d.place, stamp(), d.body),
    }
}

/// Puts the row `k` with a blob of `bytes` it uses, and gives the folder entry laid from it at `path`.
fn source(w: &mut WriteHandle, k: &str, path: &str, bytes: &[u8]) -> FolderEntry {
    let hash = w.stage_blob(bytes).unwrap();
    ops(w, vec![put_op(k), Op::UseBlobFor { key: key(k), hash }]).unwrap();
    FolderEntry {
        relative_path: path.to_string(),
        row: key(k),
        hash,
    }
}

/// The manifest of a folder, by the names it has on the disk.
#[derive(serde::Serialize)]
struct Manifest {
    lease: FolderLease,
    entries: Vec<FolderEntry>,
}

fn manifest(dir: &Path, lease: &FolderLease, state: &str) -> PathBuf {
    dir.join("folders")
        .join(format!("{}.{state}", lease.id().to_hex()))
}

/// Writes the folder of `lease` with the files of `laid` beside the closed store in `dir`: live
/// (`state` is `lease`) or with its removal owed (`owed`). Gives the place of its tree.
fn left_on_disk(
    dir: &Path,
    lease: &FolderLease,
    state: &str,
    laid: &[(&FolderEntry, &[u8])],
) -> PathBuf {
    let tree = dir.join("folders").join(lease.id().to_hex());
    std::fs::create_dir_all(&tree).unwrap();
    for (entry, bytes) in laid {
        std::fs::write(tree.join(&entry.relative_path), bytes).unwrap();
    }
    let entries = laid.iter().map(|(entry, _)| (*entry).clone()).collect();
    let stored = core_rows::form::encode(&Manifest {
        lease: lease.clone(),
        entries,
    })
    .unwrap();
    std::fs::write(manifest(dir, lease, state), stored).unwrap();
    tree
}

fn named(w: &WriteHandle, row: &str) -> Vec<FolderLease> {
    let mut leases = w.folder_copies_of(&key(row)).unwrap();
    leases.sort_by_key(|l| l.row.key.clone());
    leases
}

/// The promise of the erase: a delete of a source row revokes every lease laid from it, whole. The
/// proof names those leases and every other lease live at the erase, also after a reopen, and a
/// live folder is not touched; a delete of a folder's own row revokes that folder the same way. A
/// folder whose removal is owed goes whole at the open, also where its holder took the rights
/// away; the proof is empty once the last such folder is gone.
#[test]
fn g38_after_an_erase_no_byte_of_the_erased_row_stays_in_any_folder() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let erased: &[u8] = b"erased-bytes-0001";
    let folders = dir.path().join("folders");
    let [one, two, ended] = ["area-1", "area-2", "area-3"].map(lease);
    let (a, b);
    {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        a = source(&mut w, "src-a", "a.txt", erased);
        b = source(&mut w, "src-b", "b.txt", b"bytes of b");
        ops(&mut w, vec![put_op("area-1"), put_op("area-2")]).unwrap();
    }
    left_on_disk(
        dir.path(),
        &one,
        "lease",
        &[(&a, erased), (&b, b"bytes of b")],
    );
    left_on_disk(dir.path(), &two, "lease", &[(&b, b"bytes of b")]);
    let gone = left_on_disk(dir.path(), &ended, "owed", &[(&a, erased)]);
    std::fs::create_dir(gone.join("shut")).unwrap();
    std::fs::write(gone.join("shut/note.txt"), b"unsaved").unwrap();
    std::fs::set_permissions(gone.join("shut"), PermissionsExt::from_mode(0o500)).unwrap();
    {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        assert!(
            !gone.exists(),
            "the open left a folder whose removal was owed"
        );
        assert_eq!(named(&w, "src-a"), vec![one.clone()]);
        ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
        assert_eq!(
            named(&w, "src-a"),
            vec![one.clone(), two.clone()],
            "a lease live at the erase may hold a copy"
        );
        assert_eq!(
            ops(
                &mut w,
                vec![Op::UseBlobFor {
                    key: key("area-1"),
                    hash: a.hash
                }]
            )
            .unwrap_err()
            .word,
            words::BLOB_MISSING,
            "no commit binds them"
        );
    }
    {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        assert_eq!(
            named(&w, "src-a"),
            vec![one.clone(), two.clone()],
            "a reopen forgets no part of the erase"
        );
        assert!(
            any_file_holds(&folders, erased),
            "a folder whose holder may run was touched"
        );
        ops(&mut w, vec![Op::Delete { key: key("area-2") }]).unwrap();
        assert_eq!(named(&w, "area-2"), vec![two.clone()]);
    }
    // An end of a lease is this one rename of its manifest.
    for l in [&one, &two] {
        std::fs::rename(
            manifest(dir.path(), l, "lease"),
            manifest(dir.path(), l, "owed"),
        )
        .unwrap();
    }
    let (_store, w) = JOURNAL.open(dir.path(), &fk);
    assert_eq!((named(&w, "src-a"), named(&w, "area-2")), (vec![], vec![]));
    assert_eq!(
        std::fs::read_dir(&folders).unwrap().count(),
        0,
        "no tree, no manifest, no debt is left"
    );
}

/// The door of the hold at an erase: the erase takes nothing from an act that staged the same
/// bytes itself; the act's hold keeps their file until the act gives it back, and then they go.
#[test]
fn g38_an_erase_never_takes_back_an_acts_hold() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let a = source(
        &mut JOURNAL.open(dir.path(), &fk).1,
        "src-a",
        "a.txt",
        b"bytes of a",
    );
    left_on_disk(dir.path(), &lease("area"), "lease", &[(&a, b"bytes of a")]);
    let file = dir.path().join("blobs").join(a.hash.to_hex());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    assert_eq!(w.stage_blob(b"bytes of a").unwrap(), a.hash);
    ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
    assert!(file.exists(), "the erase took the act's own hold");
    w.unstage_blob(&a.hash).unwrap();
    assert!(!file.exists(), "the bytes outlive the act's hold");
}

/// The wait of a holder the Store cannot name: a live manifest that cannot be read at the open
/// leaves its tree on the disk (its holder may run) and the proof of every erase refused.
#[test]
fn g38_a_tree_whose_live_manifest_cannot_be_read_stays_and_refuses_every_proof() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let a = source(
        &mut JOURNAL.open(dir.path(), &fk).1,
        "src-a",
        "a.txt",
        b"bytes of a",
    );
    let tree = left_on_disk(dir.path(), &lease("area"), "lease", &[(&a, b"bytes of a")]);
    std::fs::write(
        manifest(dir.path(), &lease("area"), "lease"),
        b"not a manifest",
    )
    .unwrap();
    let (_store, w) = JOURNAL.open(dir.path(), &fk);
    assert!(
        tree.join("a.txt").exists(),
        "the open removed a tree whose holder may run"
    );
    assert_eq!(
        w.folder_copies_of(&key("src-a")).unwrap_err().word,
        folder_words::ERASE_OWED
    );
}

// Leftover erased bytes must not bind again without an act staging them.
#[test]
fn bytes_owed_by_an_erase_bind_only_under_an_acts_staging() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let a = {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
        ops(&mut w, vec![put_op("area")]).unwrap();
        a
    };
    left_on_disk(dir.path(), &lease("area"), "lease", &[(&a, b"bytes of a")]);
    let blob = dir.path().join("blobs").join(a.hash.to_hex());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let saved = std::fs::read(&blob).unwrap();
    ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
    assert!(!blob.exists(), "the erase removed the staged file");
    // The file is left on disk again, as after a removal that failed.
    std::fs::write(&blob, &saved).unwrap();
    assert_eq!(
        ops(
            &mut w,
            vec![Op::UseBlobFor {
                key: key("area"),
                hash: a.hash
            }]
        )
        .unwrap_err()
        .word,
        words::BLOB_MISSING,
        "bytes owed by the erase bind with no act staging"
    );
    assert_eq!(w.stage_blob(b"bytes of a").unwrap(), a.hash);
    ops(
        &mut w,
        vec![Op::UseBlobFor {
            key: key("area"),
            hash: a.hash,
        }],
    )
    .unwrap();
}

/// Files whose stat of large bytes fails while `fail` stands; every other call goes to the folder.
struct BlobStatsFailFiles {
    inner: FolderFiles,
    fail: std::sync::atomic::AtomicBool,
}

impl BlobStatsFailFiles {
    fn new(dir: &Path) -> BlobStatsFailFiles {
        BlobStatsFailFiles {
            inner: FolderFiles::new(dir),
            fail: std::sync::atomic::AtomicBool::new(true),
        }
    }
}

impl StoreFiles for BlobStatsFailFiles {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.inner.read(name)
    }
    fn exists(&self, name: &str) -> std::io::Result<bool> {
        if self.fail.load(std::sync::atomic::Ordering::SeqCst) && name.starts_with("blobs/") {
            Err(std::io::Error::other("a stat that fails"))
        } else {
            self.inner.exists(name)
        }
    }
    fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.inner.list(under)
    }
    fn make_folder(&self, under: &str) -> std::io::Result<()> {
        self.inner.make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.inner.write_new(name, bytes)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.inner.append(name, bytes)
    }
    fn flush(&self, name: &str) -> std::io::Result<()> {
        self.inner.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> std::io::Result<()> {
        self.inner.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        self.inner.rename(from, to)
    }
    fn remove(&self, name: &str) -> std::io::Result<()> {
        self.inner.remove(name)
    }
    fn flush_folder(&self, under: &str) -> std::io::Result<()> {
        self.inner.flush_folder(under)
    }
    fn list_folders(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.inner.list_folders(under)
    }
    fn remove_tree(&self, under: &str) -> std::io::Result<()> {
        self.inner.remove_tree(under)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, core_base::register::Refusal> {
        self.inner.lock_writer()
    }
    fn lock_writer_beside_another(&self) -> Result<LockTaken, core_base::register::Refusal> {
        self.inner.lock_writer_beside_another()
    }
    fn folder(&self) -> Option<&Path> {
        self.inner.folder()
    }
}

// Guards against an erase being reported done while its sealed bytes are still on disk.
#[test]
fn an_erase_debt_stays_while_a_stat_of_its_bytes_fails() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let a = source(
        &mut JOURNAL.open(dir.path(), &fk).1,
        "src-a",
        "a.txt",
        b"bytes an erase takes",
    );
    let area = lease("area");
    left_on_disk(dir.path(), &area, "lease", &[(&a, b"bytes an erase takes")]);
    let blob = dir.path().join("blobs").join(a.hash.to_hex());
    let sealed = std::fs::read(&blob).unwrap();
    {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
    }
    std::fs::rename(
        manifest(dir.path(), &area, "lease"),
        manifest(dir.path(), &area, "owed"),
    )
    .unwrap();
    std::fs::write(&blob, &sealed).unwrap();
    let files = Arc::new(BlobStatsFailFiles::new(dir.path()));
    let (_store, mut w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();
    assert_eq!(
        w.folder_copies_of(&key("src-a")).unwrap_err().word,
        folder_words::ERASE_OWED,
        "a stat that fails reads as a file still there"
    );
    files.fail.store(false, std::sync::atomic::Ordering::SeqCst);
    w.reach_folders();
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
}

/// Requirement (d), need G38 for a listed (moved) large file: erasing its row switches the head
/// durably and removes its copy while leaving the folder lease owed; its bytes bind only under an
/// act's own staging; and an act's existing staging hold is never taken back by the erase.
#[test]
fn g38_erased_listed_large_bytes_bind_only_under_an_acts_staging_and_leave_no_copy() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let cool = CopyPair {
        packing: CopyPacking::new(PackCodec::Zstd, 3, CopyPacking::SMALLEST_PIECE, false).unwrap(),
        place: CopyPlace::Folder,
    };
    let bytes_a = b"erased-listed-a-".repeat(256);
    let bytes_b = b"erased-listed-b-".repeat(256);
    let (a, b);
    {
        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        a = source(&mut w, "src-a", "a.txt", &bytes_a);
        b = source(&mut w, "src-b", "b.txt", &bytes_b);
        ops(&mut w, vec![put_op("area")]).unwrap();
        w.move_large(&a.hash, &[cool], core_rows::scope::Moment(1))
            .unwrap();
        w.move_large(&b.hash, &[cool], core_rows::scope::Moment(2))
            .unwrap();
        assert!(store.large_kept(&a.hash).unwrap().listed);
        assert!(store.large_kept(&b.hash).unwrap().listed);
    }
    left_on_disk(
        dir.path(),
        &lease("area"),
        "lease",
        &[(&a, &bytes_a), (&b, &bytes_b)],
    );

    let (store, mut w) = JOURNAL.open(dir.path(), &fk);
    let copy_a = store
        .large_list_on_disk()
        .unwrap()
        .unwrap()
        .into_iter()
        .find(|e| e.hash == a.hash)
        .unwrap()
        .copies[0]
        .file
        .clone()
        .unwrap();
    let copy_b = store
        .large_list_on_disk()
        .unwrap()
        .unwrap()
        .into_iter()
        .find(|e| e.hash == b.hash)
        .unwrap()
        .copies[0]
        .file
        .clone()
        .unwrap();

    // Hold an act staging on b before deleting src-b; no act hold on a.
    assert_eq!(w.stage_blob(&bytes_b).unwrap(), b.hash);
    ops(
        &mut w,
        vec![
            Op::Delete { key: key("src-a") },
            Op::Delete { key: key("src-b") },
        ],
    )
    .unwrap();
    // a is dropped from head and its copy removed; b stays because an act holds it staged.
    assert!(!dir.path().join(&copy_a).exists());
    assert!(dir.path().join(&copy_b).exists());
    assert_eq!(
        store.large_list_in_memory(),
        store.large_list_on_disk().unwrap()
    );
    // Neither a (gone) nor an un-held re-use can bind without an act staging.
    assert_eq!(
        ops(
            &mut w,
            vec![Op::UseBlobFor {
                key: key("area"),
                hash: a.hash,
            }]
        )
        .unwrap_err()
        .word,
        words::BLOB_MISSING
    );
    // Staging a under an act allows binding it again.
    assert_eq!(w.stage_blob(&bytes_a).unwrap(), a.hash);
    ops(
        &mut w,
        vec![Op::UseBlobFor {
            key: key("area"),
            hash: a.hash,
        }],
    )
    .unwrap();
    // Giving back the act's hold on b drops b from head durably and removes its copy.
    w.unstage_blob(&b.hash).unwrap();
    assert!(!dir.path().join(&copy_b).exists());
    assert_eq!(
        store.large_list_in_memory(),
        store.large_list_on_disk().unwrap()
    );
    assert!(
        !store
            .large_list_on_disk()
            .unwrap()
            .unwrap()
            .iter()
            .any(|e| e.hash == b.hash)
    );
}

#[test]
fn p29_split_volume_lease_and_two_volume_erase_debt_settles_on_restart() {
    let vault = tempfile::tempdir().unwrap();
    let disk = tempfile::tempdir().unwrap();
    let build = disk.path().join("mount");
    std::fs::create_dir(&build).unwrap();
    let fk = Arc::new(FileKey::generate());
    let area = lease("builder");
    let id = area.id();
    let held = WorkspaceJournal::acquire(vault.path(), id).unwrap();
    let mut slot = MaterializationLeaseV1::new(
        area.clone(),
        id,
        area.machine,
        VolumePlacement::probe(vault.path(), &build).unwrap(),
    );
    let root = slot.root();
    let debt = vault.path().join("folders/erase-debt");
    let bytes = b"bytes in both generations";
    {
        let (_store, mut w) = JOURNAL.open(vault.path(), &fk);
        let old = source(&mut w, "erased", "src/old", bytes);
        let file = MaterializedFile {
            source: old.row,
            hash: old.hash,
            mtime_ns: 50,
        };
        slot.record([(old.relative_path, file)].into()).unwrap();
        held.publish(&slot).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir(root.join("target")).unwrap();
        std::fs::write(root.join("target/object"), bytes).unwrap();
        std::fs::write(held.reservoir(), bytes).unwrap();
        // The erased path is not in this generation. Its compiled descendant remains.
        let next = source(&mut w, "kept", "current", b"new");
        let file = MaterializedFile {
            source: next.row,
            hash: next.hash,
            mtime_ns: 60,
        };
        slot.record([(next.relative_path, file)].into()).unwrap();
        slot.state = WorkspaceState::Clean;
        held.publish(&slot).unwrap();
        std::fs::write(root.join("src/current"), b"new").unwrap();
        ops(&mut w, vec![Op::Delete { key: key("erased") }]).unwrap();
        assert_eq!(named(&w, "erased"), [area.clone()]);
        assert!(debt.exists() && root.starts_with(&build));
        assert!(held.reservoir().starts_with(vault.path()));
    }
    let saved = disk.path().join("unmounted");
    std::fs::rename(&build, &saved).unwrap();
    drop(held);
    {
        let (_store, w) = JOURNAL.open(vault.path(), &fk);
        assert_eq!(named(&w, "erased"), [area.clone()]);
        assert!(debt.exists());
        // Neither the blob nor the build mount is available to this reader.
        let seen = MaterializationLeaseV1::metadata(vault.path(), id)
            .unwrap()
            .unwrap();
        assert_eq!(seen.schema_version, 1);
        assert_eq!(seen, slot);
    }
    std::fs::rename(saved, &build).unwrap();
    let rescue = WorkspaceJournal::acquire(vault.path(), id)
        .unwrap()
        .reservoir();
    std::fs::remove_file(&rescue).unwrap();
    std::fs::create_dir(&rescue).unwrap();
    {
        let (_store, w) = JOURNAL.open(vault.path(), &fk);
        assert!(!root.exists() && debt.exists());
        assert_eq!(named(&w, "erased"), [area]);
    }
    std::fs::remove_dir(&rescue).unwrap();
    let (_store, w) = JOURNAL.open(vault.path(), &fk);
    assert!(named(&w, "erased").is_empty());
    assert!(!debt.exists() && !root.exists() && !rescue.exists());
    assert_eq!(
        MaterializationLeaseV1::metadata(vault.path(), id).unwrap(),
        None
    );
}

#[test]
fn p29_store_remove_build_handles_readonly_guest_dir_without_following_symlinks() {
    use std::os::unix::fs::symlink;

    let vault = tempfile::tempdir().unwrap();
    let disk = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let build = disk.path().join("mount");
    std::fs::create_dir(&build).unwrap();

    let outside_file = outside.path().join("secret.txt");
    std::fs::write(&outside_file, b"keep-outside-file").unwrap();
    std::fs::set_permissions(&outside_file, std::fs::Permissions::from_mode(0o400)).unwrap();

    let outside_dir = outside.path().join("protected-dir");
    std::fs::create_dir(&outside_dir).unwrap();
    std::fs::write(outside_dir.join("precious"), b"keep-outside-dir").unwrap();
    std::fs::set_permissions(&outside_dir, std::fs::Permissions::from_mode(0o555)).unwrap();

    let fk = Arc::new(FileKey::generate());
    let area = lease("ro-builder");
    let id = area.id();
    let placement = VolumePlacement::probe(vault.path(), &build).unwrap();
    let held = WorkspaceJournal::acquire(vault.path(), id).unwrap();
    let mut slot = MaterializationLeaseV1::new(area.clone(), id, area.machine, placement.clone());
    let root = slot.root();

    // Direct WorkspaceJournal::remove_build on 0555 and 0000 guest directories + symlinks.
    for sub in [
        "run/src/ro_src",
        "run/src/ro_src/zero",
        "run/home/ro_home",
        "run/target/ro_target",
    ] {
        std::fs::create_dir_all(root.join(sub)).unwrap();
        std::fs::write(root.join(sub).join("artifact"), b"guest-data").unwrap();
    }
    symlink(&outside_file, root.join("run/src/escape_file")).unwrap();
    symlink(&outside_dir, root.join("run/home/escape_dir")).unwrap();
    std::fs::set_permissions(
        root.join("run/src/ro_src/zero"),
        std::fs::Permissions::from_mode(0o000),
    )
    .unwrap();
    for sub in ["run/src/ro_src", "run/home/ro_home", "run/target/ro_target"] {
        std::fs::set_permissions(root.join(sub), std::fs::Permissions::from_mode(0o555)).unwrap();
    }

    held.remove_build(&placement).unwrap();
    assert!(!root.exists());
    assert_eq!(std::fs::read(&outside_file).unwrap(), b"keep-outside-file");
    assert_eq!(
        std::fs::metadata(&outside_file)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o400
    );
    assert_eq!(
        std::fs::metadata(&outside_dir)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o555
    );
    assert_eq!(
        std::fs::read(outside_dir.join("precious")).unwrap(),
        b"keep-outside-dir"
    );

    // Erase settlement via Store::open (settle_workspaces) removes 0555 guest trees cleanly.
    {
        let (_store, mut w) = JOURNAL.open(vault.path(), &fk);
        let entry = source(&mut w, "erased", "src/file", b"secret-bytes");
        let file = MaterializedFile {
            source: entry.row,
            hash: entry.hash,
            mtime_ns: 10,
        };
        slot.record([(entry.relative_path, file)].into()).unwrap();
        slot.state = WorkspaceState::Clean;
        held.publish(&slot).unwrap();
        std::fs::create_dir_all(root.join("run/src/ro_erase")).unwrap();
        std::fs::write(root.join("run/src/ro_erase/item"), b"secret-bytes").unwrap();
        symlink(&outside_file, root.join("run/src/ro_erase/out")).unwrap();
        std::fs::set_permissions(
            root.join("run/src/ro_erase"),
            std::fs::Permissions::from_mode(0o555),
        )
        .unwrap();
        ops(&mut w, vec![Op::Delete { key: key("erased") }]).unwrap();
        assert_eq!(named(&w, "erased"), [area.clone()]);
    }
    drop(held);

    let (_store, w) = JOURNAL.open(vault.path(), &fk);
    assert!(named(&w, "erased").is_empty());
    assert!(!vault.path().join("folders/erase-debt").exists());
    assert!(!root.exists());
    assert_eq!(
        MaterializationLeaseV1::metadata(vault.path(), id).unwrap(),
        None
    );
    assert_eq!(
        std::fs::metadata(&outside_file)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o400
    );
    assert_eq!(
        std::fs::metadata(&outside_dir)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o555
    );

    std::fs::set_permissions(&outside_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn p29_store_volume_identity_markers_survive_remount_and_reject_swap() {
    use std::os::unix::fs::MetadataExt;

    let vault = tempfile::tempdir().unwrap();
    let disk = tempfile::tempdir().unwrap();
    let build = disk.path().join("mount");
    std::fs::create_dir(&build).unwrap();

    let placement = VolumePlacement::probe(vault.path(), &build).unwrap();
    let vault_marker = vault.path().join("workspaces/.volume-id");
    let build_marker = build.join(".oneiron-volume-id");
    assert!(vault_marker.is_file());
    assert!(build_marker.is_file());
    let marker_bytes = std::fs::read(&build_marker).unwrap();

    // Re-probing returns the same persistent volume IDs.
    let second = VolumePlacement::probe(vault.path(), &build).unwrap();
    assert_eq!(second, placement);

    // Simulate remount onto a new directory (different st_ino, same persistent marker).
    let remount = disk.path().join("remount");
    std::fs::create_dir(&remount).unwrap();
    std::fs::write(remount.join(".oneiron-volume-id"), &marker_bytes).unwrap();
    let old_ino = std::fs::metadata(&build).unwrap().ino();
    let new_ino = std::fs::metadata(&remount).unwrap().ino();
    assert_ne!(old_ino, new_ino);

    let saved = disk.path().join("original");
    std::fs::rename(&build, &saved).unwrap();
    std::fs::rename(&remount, &build).unwrap();
    placement.verify(vault.path()).unwrap();

    // Missing build directory fails closed without creating anything.
    let gone = disk.path().join("gone");
    std::fs::rename(&build, &gone).unwrap();
    let err = placement.verify(vault.path()).unwrap_err();
    assert!(err.to_string().contains("workspace volume changed"));
    assert!(!build.exists());

    // Fresh empty directory fails closed and verify NEVER creates a marker file.
    std::fs::create_dir(&build).unwrap();
    let err = placement.verify(vault.path()).unwrap_err();
    assert!(err.to_string().contains("workspace volume changed"));
    assert!(!build_marker.exists());

    // Swapped directory carrying a different volume marker fails closed.
    let other_vault = tempfile::tempdir().unwrap();
    let swapped = VolumePlacement::probe(other_vault.path(), &build).unwrap();
    assert_ne!(swapped.build_volume, placement.build_volume);
    let err = placement.verify(vault.path()).unwrap_err();
    assert!(err.to_string().contains("workspace volume changed"));

    // Restoring original build directory succeeds again.
    std::fs::remove_dir_all(&build).unwrap();
    std::fs::rename(&saved, &build).unwrap();
    placement.verify(vault.path()).unwrap();

    // Removing vault marker fails closed without recreating it, then restoring succeeds.
    let vault_bytes = std::fs::read(&vault_marker).unwrap();
    std::fs::remove_file(&vault_marker).unwrap();
    let err = placement.verify(vault.path()).unwrap_err();
    assert!(err.to_string().contains("workspace volume changed"));
    assert!(!vault_marker.exists());
    std::fs::write(&vault_marker, &vault_bytes).unwrap();
    placement.verify(vault.path()).unwrap();
}

#[test]
fn p29_store_open_finishes_interrupted_retire_without_folders_dir() {
    let vault = tempfile::tempdir().unwrap();
    let disk = tempfile::tempdir().unwrap();
    let build = disk.path().join("mount");
    std::fs::create_dir(&build).unwrap();
    let fk = Arc::new(FileKey::generate());

    // Initialize the Store with no `folders/` directory.
    {
        let (_store, _w) = JOURNAL.open(vault.path(), &fk);
    }
    assert!(!vault.path().join("folders").exists());

    let area = lease("interrupted-retire");
    let id = area.id();
    let placement = VolumePlacement::probe(vault.path(), &build).unwrap();
    let held = WorkspaceJournal::acquire(vault.path(), id).unwrap();
    let mut slot = MaterializationLeaseV1::new(area, id, id, placement);
    let root = slot.root();
    std::fs::create_dir_all(root.join("run/src")).unwrap();
    std::fs::write(root.join("run/src/file"), b"leftover").unwrap();
    let rescue = held.reservoir();
    let reserve = rescue.with_extension("reserve");
    std::fs::write(&rescue, b"rescue-bytes").unwrap();
    std::fs::write(&reserve, vec![0u8; 64]).unwrap();

    slot.state = WorkspaceState::Clean;
    held.publish(&slot).unwrap();
    assert!(held.finish_retired(&slot).is_err());

    // Unpublished Retired state must be rejected by finish_retired.
    let mut unpublished = slot.clone();
    unpublished.state = WorkspaceState::Retired;
    assert!(held.finish_retired(&unpublished).is_err());

    // Simulate crash after publishing Retired and before calling finish().
    slot.state = WorkspaceState::Retired;
    held.publish(&slot).unwrap();
    drop(held);

    assert!(!vault.path().join("folders").exists());
    assert!(root.exists() && rescue.exists() && reserve.exists());
    assert_eq!(
        MaterializationLeaseV1::metadata(vault.path(), id)
            .unwrap()
            .unwrap()
            .state,
        WorkspaceState::Retired
    );

    // Reopening Store alone settles the interrupted Retired slot even with no `folders/`.
    let (_store, _w) = JOURNAL.open(vault.path(), &fk);
    assert!(!root.exists());
    assert!(!rescue.exists());
    assert!(!reserve.exists());
    assert_eq!(
        MaterializationLeaseV1::metadata(vault.path(), id).unwrap(),
        None
    );
    assert!(!vault.path().join("folders").exists());
}
