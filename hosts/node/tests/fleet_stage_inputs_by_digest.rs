//! Integration tests for `host_node::outside::job_journal::stage`.

use core_base::{Id, Purpose};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use host_node::outside::job_journal::Error;
use host_node::outside::job_journal::stage::{Grants, Host, Input, Manifest, materialise};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, Permissions};
use std::io::{Cursor, Read};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::thread;
use std::time::Duration;
use tempfile::TempDir;

fn key(tag: &[u8]) -> Id {
    Id::of(Purpose::new("test.fleet.stage"), &[tag])
}

fn machine(tag: &[u8]) -> MachineId {
    MachineId::of(&[tag])
}

fn input(path: &str, bytes: &[u8]) -> Input {
    Input {
        path: PathBuf::from(path),
        digest: ContentHash::of(bytes),
        bytes: bytes.len() as u64,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Dir,
    File(Vec<u8>),
    Symlink(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NodeSnap {
    kind: Kind,
    mode: u32,
}

fn snapshot_tree(root: &Path) -> BTreeMap<PathBuf, NodeSnap> {
    let mut out = BTreeMap::new();
    record_snap(root, Path::new(""), &mut out);
    out
}

fn record_snap(root: &Path, rel: &Path, out: &mut BTreeMap<PathBuf, NodeSnap>) {
    let path = if rel.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    let meta = fs::symlink_metadata(&path).unwrap();
    let mode = meta.permissions().mode() & 0o7777;
    let ft = meta.file_type();
    if ft.is_symlink() {
        out.insert(
            rel.to_path_buf(),
            NodeSnap {
                kind: Kind::Symlink(fs::read_link(&path).unwrap()),
                mode,
            },
        );
    } else if ft.is_dir() {
        out.insert(
            rel.to_path_buf(),
            NodeSnap {
                kind: Kind::Dir,
                mode,
            },
        );
        let mut entries: Vec<_> = fs::read_dir(&path)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        entries.sort();
        for name in entries {
            let child = if rel.as_os_str().is_empty() {
                PathBuf::from(name)
            } else {
                rel.join(name)
            };
            record_snap(root, &child, out);
        }
    } else {
        out.insert(
            rel.to_path_buf(),
            NodeSnap {
                kind: Kind::File(fs::read(&path).unwrap()),
                mode,
            },
        );
    }
}

fn make_writable_tree(root: &Path) {
    let Ok(meta) = fs::symlink_metadata(root) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    if meta.file_type().is_dir() {
        let _ = fs::set_permissions(root, Permissions::from_mode(0o700));
        if let Ok(entries) = fs::read_dir(root) {
            for entry in entries.flatten() {
                make_writable_tree(&entry.path());
            }
        }
    } else if meta.file_type().is_file() {
        let _ = fs::set_permissions(root, Permissions::from_mode(0o600));
    }
}

struct CleanDir(TempDir);

impl CleanDir {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for CleanDir {
    fn drop(&mut self) {
        make_writable_tree(self.0.path());
    }
}

struct FakeHost {
    grants: RefCell<Grants>,
    grants_queue: RefCell<VecDeque<Grants>>,
    code_store: RefCell<BTreeMap<(String, PathBuf), Result<Vec<u8>, Error>>>,
    data_store: RefCell<BTreeMap<ContentHash, Result<Vec<u8>, Error>>>,
    revoke_destination_on_data: Cell<bool>,
    publish_result: Cell<Result<(), Error>>,
    grants_calls: Cell<usize>,
    code_calls: Cell<usize>,
    data_calls: Cell<usize>,
    published_paths: RefCell<Vec<PathBuf>>,
}

impl FakeHost {
    fn new() -> Self {
        Self {
            grants: RefCell::new(Grants {
                execution: true,
                source: true,
                destination: true,
            }),
            grants_queue: RefCell::new(VecDeque::new()),
            code_store: RefCell::new(BTreeMap::new()),
            data_store: RefCell::new(BTreeMap::new()),
            revoke_destination_on_data: Cell::new(false),
            publish_result: Cell::new(Ok(())),
            grants_calls: Cell::new(0),
            code_calls: Cell::new(0),
            data_calls: Cell::new(0),
            published_paths: RefCell::new(Vec::new()),
        }
    }

    fn put_code(&self, commit: &str, path: &str, bytes: &[u8]) {
        self.code_store.borrow_mut().insert(
            (commit.to_string(), PathBuf::from(path)),
            Ok(bytes.to_vec()),
        );
    }

    fn put_code_err(&self, commit: &str, path: &str, err: Error) {
        self.code_store
            .borrow_mut()
            .insert((commit.to_string(), PathBuf::from(path)), Err(err));
    }

    fn put_data(&self, digest: ContentHash, bytes: &[u8]) {
        self.data_store
            .borrow_mut()
            .insert(digest, Ok(bytes.to_vec()));
    }

    fn put_data_err(&self, digest: ContentHash, err: Error) {
        self.data_store.borrow_mut().insert(digest, Err(err));
    }

    fn reset_counts(&self) {
        self.grants_calls.set(0);
        self.code_calls.set(0);
        self.data_calls.set(0);
        self.published_paths.borrow_mut().clear();
    }

    fn total_reads(&self) -> usize {
        self.code_calls.get() + self.data_calls.get()
    }
}

impl Host for FakeHost {
    fn grants(&self, _request: &Manifest) -> Grants {
        self.grants_calls.set(self.grants_calls.get() + 1);
        if let Some(next) = self.grants_queue.borrow_mut().pop_front() {
            return next;
        }
        *self.grants.borrow()
    }

    fn code(&self, commit: &str, path: &Path) -> Result<Box<dyn Read>, Error> {
        self.code_calls.set(self.code_calls.get() + 1);
        match self
            .code_store
            .borrow()
            .get(&(commit.to_string(), path.to_path_buf()))
        {
            Some(Ok(bytes)) => Ok(Box::new(Cursor::new(bytes.clone()))),
            Some(Err(err)) => Err(*err),
            None => Err(Error::Invalid),
        }
    }

    fn data(&self, digest: ContentHash) -> Result<Box<dyn Read>, Error> {
        self.data_calls.set(self.data_calls.get() + 1);
        if self.revoke_destination_on_data.get() {
            self.grants.borrow_mut().destination = false;
        }
        match self.data_store.borrow().get(&digest) {
            Some(Ok(bytes)) => Ok(Box::new(Cursor::new(bytes.clone()))),
            Some(Err(err)) => Err(*err),
            None => Err(Error::Invalid),
        }
    }

    fn published(&self, mirror: &Path) -> Result<(), Error> {
        self.published_paths.borrow_mut().push(mirror.to_path_buf());
        self.publish_result.get()
    }
}

fn base_fixture() -> (Manifest, FakeHost) {
    let entry_bytes = b"#!/bin/sh\necho pinned entry\n";
    let data_a = b"alpha-input-bytes";
    let data_b = b"beta-nested-payload-12345";
    let entry = input("code/run.sh", entry_bytes);
    let in_a = input("data/a.bin", data_a);
    let in_b = input("data/sub/b.bin", data_b);
    let total = entry.bytes + in_a.bytes + in_b.bytes;

    let manifest = Manifest {
        key: key(b"job-1"),
        issuer: machine(b"issuer-1"),
        target: machine(b"target-1"),
        commit: "commit-abc123".to_string(),
        entry: entry.clone(),
        inputs: vec![in_a.clone(), in_b.clone()],
        cwd: PathBuf::from("work/nested"),
        allowance: total,
    };

    let host = FakeHost::new();
    host.put_code(&manifest.commit, "code/run.sh", entry_bytes);
    host.put_data(in_a.digest, data_a);
    host.put_data(in_b.digest, data_b);
    (manifest, host)
}

#[test]
fn mirror_matches_pin() {
    let root = CleanDir::new();
    let (m, host) = base_fixture();

    // Missing any individual grant (or compute-only) is refused on cold root without reads.
    let empty_before = snapshot_tree(root.path());
    for bad in [
        Grants {
            execution: false,
            source: true,
            destination: true,
        },
        Grants {
            execution: true,
            source: false,
            destination: true,
        },
        Grants {
            execution: true,
            source: true,
            destination: false,
        },
        Grants {
            execution: true,
            source: false,
            destination: false,
        },
    ] {
        *host.grants.borrow_mut() = bad;
        host.reset_counts();
        assert_eq!(materialise(root.path(), &m, &host), Err(Error::Authority));
        assert_eq!(host.grants_calls.get(), 1);
        assert_eq!(host.total_reads(), 0);
        assert!(host.published_paths.borrow().is_empty());
        assert_eq!(snapshot_tree(root.path()), empty_before);
    }

    // Revoking destination during acquisition aborts before atomic publish with root untouched.
    *host.grants.borrow_mut() = Grants {
        execution: true,
        source: true,
        destination: true,
    };
    host.revoke_destination_on_data.set(true);
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Authority));
    assert!(host.grants_calls.get() >= 2);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), empty_before);
    host.revoke_destination_on_data.set(false);

    // Cold authorized staging succeeds with exact digests, immutable permissions, and one publish.
    *host.grants.borrow_mut() = Grants {
        execution: true,
        source: true,
        destination: true,
    };
    host.reset_counts();
    let mirror = materialise(root.path(), &m, &host).unwrap();
    assert!(mirror.is_absolute());
    assert!(mirror.starts_with(root.path()));
    assert!(mirror.file_name().unwrap().len() <= 255);
    assert!(host.grants_calls.get() >= 2);
    assert_eq!(host.code_calls.get(), 1);
    assert_eq!(host.data_calls.get(), 2);
    assert_eq!(host.published_paths.borrow().len(), 1);
    assert_eq!(
        fs::canonicalize(&host.published_paths.borrow()[0]).unwrap(),
        fs::canonicalize(&mirror).unwrap()
    );

    // Verify exact staged bytes, nested cwd directories, immutable modes, and single links.
    let mirror_meta = fs::symlink_metadata(&mirror).unwrap();
    assert!(mirror_meta.is_dir());
    assert_eq!(mirror_meta.permissions().mode() & 0o222, 0);
    for cwd_dir in ["work", "work/nested"] {
        let dir_meta = fs::symlink_metadata(mirror.join(cwd_dir)).unwrap();
        assert!(dir_meta.is_dir());
        assert_eq!(dir_meta.permissions().mode() & 0o222, 0);
    }
    for (rel, want_digest, want_len) in [
        (&m.entry.path, m.entry.digest, m.entry.bytes),
        (&m.inputs[0].path, m.inputs[0].digest, m.inputs[0].bytes),
        (&m.inputs[1].path, m.inputs[1].digest, m.inputs[1].bytes),
    ] {
        let p = mirror.join(rel);
        let meta = fs::symlink_metadata(&p).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.nlink(), 1);
        assert_eq!(meta.permissions().mode() & 0o333, 0);
        let bytes = fs::read(&p).unwrap();
        assert_eq!(bytes.len() as u64, want_len);
        assert_eq!(ContentHash::of(&bytes), want_digest);
    }

    // Mirror folder can be renamed to an unused sibling name and back.
    let sibling = mirror.parent().unwrap().join("unused-sibling-check");
    fs::rename(&mirror, &sibling).unwrap();
    fs::rename(&sibling, &mirror).unwrap();

    // Warm lookup returns exact PathBuf == with zero source reads and no second publish.
    host.reset_counts();
    let warm = materialise(root.path(), &m, &host).unwrap();
    assert_eq!(warm, mirror);
    assert_eq!(host.grants_calls.get(), 1);
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());

    // Withdrawal of destination authority when warm returns Authority without modifying mirror.
    let warm_snap = snapshot_tree(root.path());
    *host.grants.borrow_mut() = Grants {
        execution: true,
        source: true,
        destination: false,
    };
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Authority));
    assert_eq!(host.grants_calls.get(), 1);
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), warm_snap);

    // Same key with any altered pin field returns Conflict without touching root.
    *host.grants.borrow_mut() = Grants {
        execution: true,
        source: true,
        destination: true,
    };
    let mut diff_commit = m.clone();
    diff_commit.commit = "commit-other".to_string();
    let mut diff_entry_digest = m.clone();
    let alt_entry = b"#!/bin/sh\necho ALTEREDXXXXX\n";
    assert_eq!(alt_entry.len() as u64, m.entry.bytes);
    diff_entry_digest.entry.digest = ContentHash::of(alt_entry);
    let mut diff_input_digest = m.clone();
    diff_input_digest.inputs[0].digest = ContentHash::of(b"alpha-input-OTHER");
    let mut diff_input_longer = m.clone();
    diff_input_longer.inputs[0] = input("data/a.bin", b"alpha-input-bytes-longer-than-allowance");
    let mut diff_issuer = m.clone();
    diff_issuer.issuer = machine(b"issuer-2");
    let mut diff_target = m.clone();
    diff_target.target = machine(b"target-2");
    let mut diff_cwd = m.clone();
    diff_cwd.cwd = PathBuf::from("other-cwd");

    for conflicting in [
        diff_commit,
        diff_entry_digest,
        diff_input_digest,
        diff_input_longer,
        diff_issuer,
        diff_target,
        diff_cwd,
    ] {
        host.reset_counts();
        assert_eq!(
            materialise(root.path(), &conflicting, &host),
            Err(Error::Conflict)
        );
        assert_eq!(host.total_reads(), 0);
        assert!(host.published_paths.borrow().is_empty());
        assert_eq!(snapshot_tree(root.path()), warm_snap);
    }

    // Lost `published()` acknowledgement retries published() without re-reading sources until
    // acknowledged once, then stays silent and leaves root untouched on subsequent replays.
    let ack_root = CleanDir::new();
    let (m_ack, host_ack) = base_fixture();
    host_ack.publish_result.set(Err(Error::Io));
    assert_eq!(
        materialise(ack_root.path(), &m_ack, &host_ack),
        Err(Error::Io)
    );
    assert_eq!(host_ack.code_calls.get(), 1);
    assert_eq!(host_ack.data_calls.get(), 2);
    assert_eq!(host_ack.published_paths.borrow().len(), 1);
    let first_published = host_ack.published_paths.borrow()[0].clone();

    // Withdrawing destination while acknowledgement is pending refuses without publishing.
    let pending_snap = snapshot_tree(ack_root.path());
    host_ack.grants.borrow_mut().destination = false;
    host_ack.reset_counts();
    assert_eq!(
        materialise(ack_root.path(), &m_ack, &host_ack),
        Err(Error::Authority)
    );
    assert_eq!(host_ack.grants_calls.get(), 1);
    assert_eq!(host_ack.total_reads(), 0);
    assert!(host_ack.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(ack_root.path()), pending_snap);
    host_ack.grants.borrow_mut().destination = true;

    // A second lost acknowledgement still re-asks published() without re-reading sources.
    host_ack.reset_counts();
    assert_eq!(
        materialise(ack_root.path(), &m_ack, &host_ack),
        Err(Error::Io)
    );
    assert_eq!(host_ack.grants_calls.get(), 1);
    assert_eq!(host_ack.total_reads(), 0);
    assert_eq!(host_ack.published_paths.borrow().len(), 1);
    assert_eq!(
        fs::canonicalize(&host_ack.published_paths.borrow()[0]).unwrap(),
        fs::canonicalize(&first_published).unwrap()
    );

    // Once published() succeeds, replay asks published() once (zero reads) and clears pending state.
    host_ack.publish_result.set(Ok(()));
    host_ack.reset_counts();
    let recovered = materialise(ack_root.path(), &m_ack, &host_ack).unwrap();
    assert_eq!(
        fs::canonicalize(&recovered).unwrap(),
        fs::canonicalize(&first_published).unwrap()
    );
    assert_eq!(host_ack.grants_calls.get(), 1);
    assert_eq!(host_ack.total_reads(), 0);
    assert_eq!(host_ack.published_paths.borrow().len(), 1);
    assert_eq!(
        fs::canonicalize(&host_ack.published_paths.borrow()[0]).unwrap(),
        fs::canonicalize(&recovered).unwrap()
    );
    assert!(
        fs::symlink_metadata(recovered.join("work/nested"))
            .unwrap()
            .is_dir()
    );

    // After accepted acknowledgement, later replays do zero reads, zero published() calls, and
    // leave root completely untouched.
    let acked_snap = snapshot_tree(ack_root.path());
    host_ack.reset_counts();
    let warm_after_ack = materialise(ack_root.path(), &m_ack, &host_ack).unwrap();
    assert_eq!(warm_after_ack, recovered);
    assert_eq!(host_ack.grants_calls.get(), 1);
    assert_eq!(host_ack.total_reads(), 0);
    assert!(host_ack.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(ack_root.path()), acked_snap);

    // Host errors from code()/data() propagate cleanly with root untouched.
    let err_root = CleanDir::new();
    let (m_err, host_err) = base_fixture();
    let before_err = snapshot_tree(err_root.path());
    host_err.put_code_err(&m_err.commit, "code/run.sh", Error::Invalid);
    assert_eq!(
        materialise(err_root.path(), &m_err, &host_err),
        Err(Error::Invalid)
    );
    assert_eq!(snapshot_tree(err_root.path()), before_err);

    let (m_err2, host_err2) = base_fixture();
    host_err2.put_data_err(m_err2.inputs[1].digest, Error::Io);
    assert_eq!(
        materialise(err_root.path(), &m_err2, &host_err2),
        Err(Error::Io)
    );
    assert_eq!(snapshot_tree(err_root.path()), before_err);

    // Empty inputs and zero-byte entry with exact zero allowance succeed.
    let zero_root = CleanDir::new();
    let zero_entry = input("run", b"");
    let m_zero = Manifest {
        key: key(b"zero"),
        issuer: machine(b"issuer-1"),
        target: machine(b"target-1"),
        commit: "rev-0".to_string(),
        entry: zero_entry,
        inputs: Vec::new(),
        cwd: PathBuf::from("work"),
        allowance: 0,
    };
    let host_zero = FakeHost::new();
    host_zero.put_code("rev-0", "run", b"");
    let zero_mirror = materialise(zero_root.path(), &m_zero, &host_zero).unwrap();
    assert_eq!(fs::read(zero_mirror.join("run")).unwrap(), b"");

    // Empty cwd succeeds and warm-reuses cleanly; raw "." cwd is rejected before any read.
    let empty_cwd_root = CleanDir::new();
    let (mut m_empty_cwd, host_empty_cwd) = base_fixture();
    m_empty_cwd.cwd = PathBuf::from("");
    let empty_cwd_mirror =
        materialise(empty_cwd_root.path(), &m_empty_cwd, &host_empty_cwd).unwrap();
    host_empty_cwd.reset_counts();
    assert_eq!(
        materialise(empty_cwd_root.path(), &m_empty_cwd, &host_empty_cwd).unwrap(),
        empty_cwd_mirror
    );
    assert_eq!(host_empty_cwd.total_reads(), 0);
    assert!(host_empty_cwd.published_paths.borrow().is_empty());

    let dot_cwd_root = CleanDir::new();
    let dot_before = snapshot_tree(dot_cwd_root.path());
    let (mut m_dot, host_dot) = base_fixture();
    m_dot.cwd = PathBuf::from(".");
    host_dot.reset_counts();
    assert_eq!(
        materialise(dot_cwd_root.path(), &m_dot, &host_dot),
        Err(Error::Invalid)
    );
    assert_eq!(host_dot.total_reads(), 0);
    assert!(host_dot.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(dot_cwd_root.path()), dot_before);

    assert_warm_and_pending_require_readonly();
    assert_durable_pending_and_serialized_replay();
    assert_missing_root_concurrent_conflict();
    assert_reentrant_publish_for_unrelated_key();
}

#[test]
fn reject_outside_input() {
    let outside = CleanDir::new();
    let outside_file = outside.path().join("secret.txt");
    let outside_bytes = b"outside-immutable-sentinel";
    fs::write(&outside_file, outside_bytes).unwrap();

    // 1. Byte-flipped, short, and oversize streams on entry and inputs fail with Error::Pin,
    // leave root untouched with zero published() calls, and succeed after source repair.
    let root = CleanDir::new();
    let before_empty = snapshot_tree(root.path());
    let (m, host) = base_fixture();

    let mut flipped_entry = b"#!/bin/sh\necho pinned entry\n".to_vec();
    flipped_entry[0] ^= 0xff;
    host.put_code(&m.commit, "code/run.sh", &flipped_entry);
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), before_empty);

    host.put_code(&m.commit, "code/run.sh", b"short");
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), before_empty);

    let mut oversize_entry = b"#!/bin/sh\necho pinned entry\n".to_vec();
    oversize_entry.push(b'X');
    host.put_code(&m.commit, "code/run.sh", &oversize_entry);
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), before_empty);

    // Repair entry, now corrupt input (flipped, short, oversize).
    host.put_code(&m.commit, "code/run.sh", b"#!/bin/sh\necho pinned entry\n");
    let mut flipped_in = b"alpha-input-bytes".to_vec();
    flipped_in[3] ^= 0x01;
    host.put_data(m.inputs[0].digest, &flipped_in);
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), before_empty);

    host.put_data(m.inputs[0].digest, b"alpha");
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), before_empty);

    let mut oversize_in = b"alpha-input-bytes".to_vec();
    oversize_in.push(b'!');
    host.put_data(m.inputs[0].digest, &oversize_in);
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), before_empty);

    // Repair input: retry re-reads cleanly and succeeds with nested cwd present.
    host.put_data(m.inputs[0].digest, b"alpha-input-bytes");
    host.reset_counts();
    let mirror = materialise(root.path(), &m, &host).unwrap();
    assert_eq!(host.code_calls.get(), 1);
    assert_eq!(host.data_calls.get(), 2);
    assert_eq!(host.published_paths.borrow().len(), 1);
    assert!(fs::symlink_metadata(mirror.join("work")).unwrap().is_dir());
    assert!(
        fs::symlink_metadata(mirror.join("work/nested"))
            .unwrap()
            .is_dir()
    );

    // 2. Path traversal, absolute paths, raw dotted segments (. / tree/.), and duplicates
    // are refused BEFORE any code()/data() read with root and outside files untouched.
    let path_root = CleanDir::new();
    let path_before = snapshot_tree(path_root.path());
    let bad_file_paths = [
        "",
        ".",
        "..",
        "../outside",
        "a/../b",
        "tree/.",
        "./run.sh",
        "a/./b",
        "/etc/passwd",
        "/",
        "a//b",
        "a/",
        "a\\b",
    ];
    for bad in bad_file_paths {
        let mut bad_entry = m.clone();
        bad_entry.entry.path = PathBuf::from(bad);
        host.reset_counts();
        assert!(materialise(path_root.path(), &bad_entry, &host).is_err());
        assert_eq!(host.total_reads(), 0);
        assert!(host.published_paths.borrow().is_empty());
        assert_eq!(snapshot_tree(path_root.path()), path_before);

        let mut bad_input = m.clone();
        bad_input.inputs[0].path = PathBuf::from(bad);
        host.reset_counts();
        assert!(materialise(path_root.path(), &bad_input, &host).is_err());
        assert_eq!(host.total_reads(), 0);
        assert!(host.published_paths.borrow().is_empty());
        assert_eq!(snapshot_tree(path_root.path()), path_before);
    }
    for bad_cwd in [
        ".",
        "..",
        "../escape",
        "a/../b",
        "tree/.",
        "./work",
        "/abs",
        "a//b",
        "a/",
        "a\\b",
    ] {
        let mut bad_m = m.clone();
        bad_m.cwd = PathBuf::from(bad_cwd);
        host.reset_counts();
        assert_eq!(
            materialise(path_root.path(), &bad_m, &host),
            Err(Error::Invalid)
        );
        assert_eq!(host.total_reads(), 0);
        assert!(host.published_paths.borrow().is_empty());
        assert_eq!(snapshot_tree(path_root.path()), path_before);
    }
    // Duplicate and prefix-colliding targets.
    let mut dup_target = m.clone();
    dup_target.inputs[0].path = dup_target.entry.path.clone();
    host.reset_counts();
    assert_eq!(
        materialise(path_root.path(), &dup_target, &host),
        Err(Error::Invalid)
    );
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(path_root.path()), path_before);

    let mut prefix_collision = m.clone();
    prefix_collision.inputs[1].path = PathBuf::from("data/a.bin/child");
    host.reset_counts();
    assert_eq!(
        materialise(path_root.path(), &prefix_collision, &host),
        Err(Error::Invalid)
    );
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(path_root.path()), path_before);

    let mut cwd_on_file = m.clone();
    cwd_on_file.cwd = cwd_on_file.entry.path.clone();
    host.reset_counts();
    assert_eq!(
        materialise(path_root.path(), &cwd_on_file, &host),
        Err(Error::Invalid)
    );
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(path_root.path()), path_before);

    // 3. Allowance + 1 over-budget manifest is refused before any read; exact allowance succeeds.
    let mut over_budget = m.clone();
    over_budget.allowance = m.allowance - 1;
    host.reset_counts();
    assert!(materialise(path_root.path(), &over_budget, &host).is_err());
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(path_root.path()), path_before);

    // 4. Symlink root and symlink ancestors (including existing child and nested missing child)
    // are refused without reads, published callbacks, or altering outside directories.
    let outside_existing = outside.path().join("existing-sub");
    fs::create_dir(&outside_existing).unwrap();
    fs::write(outside_existing.join("keep.txt"), b"keep-outside-child").unwrap();
    let link_holder = CleanDir::new();
    let link_root = link_holder.path().join("escape-root");
    symlink(outside.path(), &link_root).unwrap();
    let link_holder_before = snapshot_tree(link_holder.path());
    let outside_before = snapshot_tree(outside.path());
    for candidate in [
        link_root.clone(),
        link_root.join("missing-sub"),
        link_root.join("existing-sub"),
        link_root.join("existing-sub/missing-grandchild"),
    ] {
        host.reset_counts();
        assert_eq!(materialise(&candidate, &m, &host), Err(Error::Invalid));
        assert_eq!(host.total_reads(), 0);
        assert!(host.published_paths.borrow().is_empty());
        assert_eq!(snapshot_tree(link_holder.path()), link_holder_before);
        assert_eq!(snapshot_tree(outside.path()), outside_before);
    }

    // 5. Symlink escape replacing warm mirror with identical outside tree is refused, then
    // restoring the original renamed mirror allows warm reuse again.
    let outside_clone = outside.path().join("identical-mirror");
    copy_tree(&mirror, &outside_clone);
    let aside = mirror.parent().unwrap().join("saved-mirror");
    fs::rename(&mirror, &aside).unwrap();
    symlink(&outside_clone, &mirror).unwrap();
    let symlink_snap = snapshot_tree(root.path());
    let outside_clone_snap = snapshot_tree(&outside_clone);
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), symlink_snap);
    assert_eq!(snapshot_tree(&outside_clone), outside_clone_snap);
    fs::remove_file(&mirror).unwrap();
    fs::rename(&aside, &mirror).unwrap();
    assert_eq!(materialise(root.path(), &m, &host).unwrap(), mirror);
    assert!(
        fs::symlink_metadata(mirror.join("work/nested"))
            .unwrap()
            .is_dir()
    );

    // Removing or replacing the nested cwd directory with a symlink is refused with Error::Pin.
    let work_dir = mirror.join("work");
    let nested_cwd = work_dir.join("nested");
    let outside_cwd = outside.path().join("outside-cwd");
    fs::create_dir(&outside_cwd).unwrap();
    fs::write(outside_cwd.join("marker.txt"), b"outside-cwd-sentinel").unwrap();
    fs::set_permissions(&work_dir, Permissions::from_mode(0o700)).unwrap();
    fs::remove_dir(&nested_cwd).unwrap();
    fs::set_permissions(&work_dir, Permissions::from_mode(0o500)).unwrap();
    let missing_cwd_snap = snapshot_tree(root.path());
    let outside_cwd_snap = snapshot_tree(&outside_cwd);
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), missing_cwd_snap);
    assert_eq!(snapshot_tree(&outside_cwd), outside_cwd_snap);

    fs::set_permissions(&work_dir, Permissions::from_mode(0o700)).unwrap();
    symlink(&outside_cwd, &nested_cwd).unwrap();
    fs::set_permissions(&work_dir, Permissions::from_mode(0o500)).unwrap();
    let linked_cwd_snap = snapshot_tree(root.path());
    let outside_cwd_snap = snapshot_tree(&outside_cwd);
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), linked_cwd_snap);
    assert_eq!(snapshot_tree(&outside_cwd), outside_cwd_snap);

    fs::set_permissions(&work_dir, Permissions::from_mode(0o700)).unwrap();
    fs::remove_file(&nested_cwd).unwrap();
    fs::create_dir(&nested_cwd).unwrap();
    fs::set_permissions(&nested_cwd, Permissions::from_mode(0o500)).unwrap();
    fs::set_permissions(&work_dir, Permissions::from_mode(0o500)).unwrap();
    assert_eq!(materialise(root.path(), &m, &host).unwrap(), mirror);

    // 6. Symlink inside warm mirror pointing to outside file with identical bytes is refused.
    let outside_identical = outside.path().join("a.bin");
    fs::write(&outside_identical, b"alpha-input-bytes").unwrap();
    fs::set_permissions(&outside_identical, Permissions::from_mode(0o400)).unwrap();
    let data_dir = mirror.join("data");
    let staged_a = data_dir.join("a.bin");
    fs::set_permissions(&data_dir, Permissions::from_mode(0o700)).unwrap();
    fs::remove_file(&staged_a).unwrap();
    symlink(&outside_identical, &staged_a).unwrap();
    fs::set_permissions(&data_dir, Permissions::from_mode(0o500)).unwrap();
    let linked_in_root_snap = snapshot_tree(root.path());
    let outside_identical_snap = snapshot_tree(&outside_identical);
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), linked_in_root_snap);
    assert_eq!(snapshot_tree(&outside_identical), outside_identical_snap);

    // 7. Hard-link escape to outside file with identical bytes is also refused.
    fs::set_permissions(&data_dir, Permissions::from_mode(0o700)).unwrap();
    fs::remove_file(&staged_a).unwrap();
    fs::hard_link(&outside_identical, &staged_a).unwrap();
    fs::set_permissions(&data_dir, Permissions::from_mode(0o500)).unwrap();
    let hardlink_root_snap = snapshot_tree(root.path());
    let outside_hardlink_snap = snapshot_tree(&outside_identical);
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), hardlink_root_snap);
    assert_eq!(snapshot_tree(&outside_identical), outside_hardlink_snap);

    // Restore clean file, then add an extra warm file and verify refusal.
    fs::set_permissions(&data_dir, Permissions::from_mode(0o700)).unwrap();
    fs::remove_file(&staged_a).unwrap();
    fs::write(&staged_a, b"alpha-input-bytes").unwrap();
    fs::set_permissions(&staged_a, Permissions::from_mode(0o400)).unwrap();
    let extra = data_dir.join("unexpected.txt");
    fs::write(&extra, b"sneaky").unwrap();
    fs::set_permissions(&extra, Permissions::from_mode(0o400)).unwrap();
    fs::set_permissions(&data_dir, Permissions::from_mode(0o500)).unwrap();
    let extra_snap = snapshot_tree(root.path());
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), extra_snap);

    // Remove extra file, flip one byte in warm file, and verify Error::Pin.
    fs::set_permissions(&data_dir, Permissions::from_mode(0o700)).unwrap();
    fs::remove_file(&extra).unwrap();
    fs::set_permissions(&staged_a, Permissions::from_mode(0o600)).unwrap();
    fs::write(&staged_a, b"alpha-input-byteS").unwrap();
    fs::set_permissions(&staged_a, Permissions::from_mode(0o400)).unwrap();
    fs::set_permissions(&data_dir, Permissions::from_mode(0o500)).unwrap();
    let flipped_snap = snapshot_tree(root.path());
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), flipped_snap);

    // Outside sentinel file was never altered.
    assert_eq!(fs::read(&outside_file).unwrap(), outside_bytes);
}

fn copy_tree(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&src_path).unwrap();
        if meta.is_dir() {
            copy_tree(&src_path, &dst_path);
            fs::set_permissions(&dst_path, Permissions::from_mode(0o500)).unwrap();
        } else {
            fs::copy(&src_path, &dst_path).unwrap();
            fs::set_permissions(&dst_path, Permissions::from_mode(0o400)).unwrap();
        }
    }
    fs::set_permissions(dst, Permissions::from_mode(0o500)).unwrap();
}

fn assert_writable_mirror_entries_refused(
    root: &Path,
    mirror: &Path,
    m: &Manifest,
    host: &FakeHost,
) {
    let staged_file = mirror.join("data/a.bin");
    fs::set_permissions(&staged_file, Permissions::from_mode(0o600)).unwrap();
    let file_snap = snapshot_tree(root);
    host.reset_counts();
    assert_eq!(materialise(root, m, host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root), file_snap);
    fs::set_permissions(&staged_file, Permissions::from_mode(0o400)).unwrap();

    let subdir = mirror.join("work/nested");
    fs::set_permissions(&subdir, Permissions::from_mode(0o700)).unwrap();
    let subdir_snap = snapshot_tree(root);
    host.reset_counts();
    assert_eq!(materialise(root, m, host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root), subdir_snap);
    fs::set_permissions(&subdir, Permissions::from_mode(0o500)).unwrap();

    fs::set_permissions(mirror, Permissions::from_mode(0o700)).unwrap();
    let mirror_snap = snapshot_tree(root);
    host.reset_counts();
    assert_eq!(materialise(root, m, host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root), mirror_snap);
    fs::set_permissions(mirror, Permissions::from_mode(0o500)).unwrap();
}

fn assert_warm_and_pending_require_readonly() {
    let warm_root = CleanDir::new();
    let (m, host) = base_fixture();
    let mirror = materialise(warm_root.path(), &m, &host).unwrap();
    assert_writable_mirror_entries_refused(warm_root.path(), &mirror, &m, &host);
    host.reset_counts();
    assert_eq!(materialise(warm_root.path(), &m, &host).unwrap(), mirror);
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());

    let pending_root = CleanDir::new();
    let (m_pend, host_pend) = base_fixture();
    host_pend.publish_result.set(Err(Error::Io));
    assert_eq!(
        materialise(pending_root.path(), &m_pend, &host_pend),
        Err(Error::Io)
    );
    let pending_mirror = host_pend.published_paths.borrow()[0].clone();
    host_pend.publish_result.set(Ok(()));
    assert_writable_mirror_entries_refused(
        pending_root.path(),
        &pending_mirror,
        &m_pend,
        &host_pend,
    );
    host_pend.reset_counts();
    assert_eq!(
        materialise(pending_root.path(), &m_pend, &host_pend).unwrap(),
        pending_mirror
    );
    assert_eq!(host_pend.total_reads(), 0);
    assert_eq!(host_pend.published_paths.borrow().len(), 1);
}

struct ChmodHookHost {
    inner: FakeHost,
    chmod_on_data: RefCell<Option<PathBuf>>,
    chmod_on_publish: RefCell<Option<PathBuf>>,
}

impl ChmodHookHost {
    fn new(inner: FakeHost) -> Self {
        Self {
            inner,
            chmod_on_data: RefCell::new(None),
            chmod_on_publish: RefCell::new(None),
        }
    }
}

impl Host for ChmodHookHost {
    fn grants(&self, request: &Manifest) -> Grants {
        self.inner.grants(request)
    }

    fn code(&self, commit: &str, path: &Path) -> Result<Box<dyn Read>, Error> {
        self.inner.code(commit, path)
    }

    fn data(&self, digest: ContentHash) -> Result<Box<dyn Read>, Error> {
        if let Some(dir) = self.chmod_on_data.borrow_mut().take() {
            fs::set_permissions(dir, Permissions::from_mode(0o500)).unwrap();
        }
        self.inner.data(digest)
    }

    fn published(&self, mirror: &Path) -> Result<(), Error> {
        if let Some(dir) = self.chmod_on_publish.borrow_mut().take() {
            fs::set_permissions(dir, Permissions::from_mode(0o500)).unwrap();
        }
        self.inner.published(mirror)
    }
}

struct SyncHost {
    code_store: BTreeMap<(String, PathBuf), Vec<u8>>,
    data_store: BTreeMap<ContentHash, Vec<u8>>,
    data_delay: Duration,
    publish_delay: Duration,
    chmod_on_publish: Mutex<Option<PathBuf>>,
    publish_result: Mutex<Result<(), Error>>,
    code_calls: AtomicUsize,
    data_calls: AtomicUsize,
    publish_calls: AtomicUsize,
    in_flight: AtomicUsize,
    max_in_flight: AtomicUsize,
}

impl SyncHost {
    fn from_fixture(m: &Manifest) -> Self {
        let entry_bytes = b"#!/bin/sh\necho pinned entry\n".to_vec();
        let data_a = b"alpha-input-bytes".to_vec();
        let data_b = b"beta-nested-payload-12345".to_vec();
        let mut code_store = BTreeMap::new();
        code_store.insert((m.commit.clone(), m.entry.path.clone()), entry_bytes);
        let mut data_store = BTreeMap::new();
        data_store.insert(m.inputs[0].digest, data_a);
        data_store.insert(m.inputs[1].digest, data_b);
        Self {
            code_store,
            data_store,
            data_delay: Duration::ZERO,
            publish_delay: Duration::ZERO,
            chmod_on_publish: Mutex::new(None),
            publish_result: Mutex::new(Ok(())),
            code_calls: AtomicUsize::new(0),
            data_calls: AtomicUsize::new(0),
            publish_calls: AtomicUsize::new(0),
            in_flight: AtomicUsize::new(0),
            max_in_flight: AtomicUsize::new(0),
        }
    }

    fn total_reads(&self) -> usize {
        self.code_calls.load(Ordering::SeqCst) + self.data_calls.load(Ordering::SeqCst)
    }
}

impl Host for SyncHost {
    fn grants(&self, _request: &Manifest) -> Grants {
        Grants {
            execution: true,
            source: true,
            destination: true,
        }
    }

    fn code(&self, commit: &str, path: &Path) -> Result<Box<dyn Read>, Error> {
        self.code_calls.fetch_add(1, Ordering::SeqCst);
        match self
            .code_store
            .get(&(commit.to_string(), path.to_path_buf()))
        {
            Some(bytes) => Ok(Box::new(Cursor::new(bytes.clone()))),
            None => Err(Error::Invalid),
        }
    }

    fn data(&self, digest: ContentHash) -> Result<Box<dyn Read>, Error> {
        self.data_calls.fetch_add(1, Ordering::SeqCst);
        if !self.data_delay.is_zero() {
            thread::sleep(self.data_delay);
        }
        match self.data_store.get(&digest) {
            Some(bytes) => Ok(Box::new(Cursor::new(bytes.clone()))),
            None => Err(Error::Invalid),
        }
    }

    fn published(&self, _mirror: &Path) -> Result<(), Error> {
        let active = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_in_flight.fetch_max(active, Ordering::SeqCst);
        self.publish_calls.fetch_add(1, Ordering::SeqCst);
        if !self.publish_delay.is_zero() {
            thread::sleep(self.publish_delay);
        }
        if let Some(dir) = self.chmod_on_publish.lock().unwrap().take() {
            fs::set_permissions(dir, Permissions::from_mode(0o500)).unwrap();
        }
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        *self.publish_result.lock().unwrap()
    }
}

fn assert_durable_pending_and_serialized_replay() {
    // 1. Failing to record unacknowledged state (root made read-only before publish) fails
    // cleanly without publishing a mirror, so replay stages and calls published() once.
    let ro_data_root = CleanDir::new();
    let (m1, base1) = base_fixture();
    let hook1 = ChmodHookHost::new(base1);
    *hook1.chmod_on_data.borrow_mut() = Some(ro_data_root.path().to_path_buf());
    assert_eq!(
        materialise(ro_data_root.path(), &m1, &hook1),
        Err(Error::Io)
    );
    assert!(hook1.inner.published_paths.borrow().is_empty());
    fs::set_permissions(ro_data_root.path(), Permissions::from_mode(0o700)).unwrap();
    let has_mirror = fs::read_dir(ro_data_root.path())
        .unwrap()
        .any(|e| e.unwrap().file_name().to_string_lossy().starts_with("m-"));
    assert!(!has_mirror);
    hook1.inner.reset_counts();
    let staged1 = materialise(ro_data_root.path(), &m1, &hook1.inner).unwrap();
    assert_eq!(hook1.inner.published_paths.borrow().len(), 1);
    assert!(staged1.is_dir());

    // 2. Root made read-only during a failing published() still leaves unacknowledged state
    // durably recorded from before published(), so replay calls published() once with 0 reads.
    let ro_pub_root = CleanDir::new();
    let (m2, base2) = base_fixture();
    base2.publish_result.set(Err(Error::Io));
    let hook2 = ChmodHookHost::new(base2);
    *hook2.chmod_on_publish.borrow_mut() = Some(ro_pub_root.path().to_path_buf());
    assert_eq!(materialise(ro_pub_root.path(), &m2, &hook2), Err(Error::Io));
    fs::set_permissions(ro_pub_root.path(), Permissions::from_mode(0o700)).unwrap();
    hook2.inner.publish_result.set(Ok(()));
    hook2.inner.reset_counts();
    let recovered2 = materialise(ro_pub_root.path(), &m2, &hook2.inner).unwrap();
    assert_eq!(hook2.inner.total_reads(), 0);
    assert_eq!(hook2.inner.published_paths.borrow().len(), 1);
    hook2.inner.reset_counts();
    assert_eq!(
        materialise(ro_pub_root.path(), &m2, &hook2.inner).unwrap(),
        recovered2
    );
    assert_eq!(hook2.inner.total_reads(), 0);
    assert!(hook2.inner.published_paths.borrow().is_empty());

    // 3. Root made read-only during a succeeding published() durably records acceptance and fails
    // clearing pending with Error::Io. Retries while still read-only, cleanup recovery once
    // writable, and subsequent warm reuse must not invoke published() a second time.
    let ro_clear_root = CleanDir::new();
    let (m3, base3) = base_fixture();
    let hook3 = ChmodHookHost::new(base3);
    *hook3.chmod_on_publish.borrow_mut() = Some(ro_clear_root.path().to_path_buf());
    assert_eq!(
        materialise(ro_clear_root.path(), &m3, &hook3),
        Err(Error::Io)
    );
    assert_eq!(hook3.inner.published_paths.borrow().len(), 1);
    let initial_published3 = hook3.inner.published_paths.borrow()[0].clone();
    let reads_after_initial3 = hook3.inner.total_reads();
    assert_eq!(
        materialise(ro_clear_root.path(), &m3, &hook3.inner),
        Err(Error::Io)
    );
    assert_eq!(hook3.inner.total_reads(), reads_after_initial3);
    assert_eq!(hook3.inner.published_paths.borrow().len(), 1);
    fs::set_permissions(ro_clear_root.path(), Permissions::from_mode(0o700)).unwrap();
    let recovered3 = materialise(ro_clear_root.path(), &m3, &hook3.inner).unwrap();
    assert_eq!(
        fs::canonicalize(&recovered3).unwrap(),
        fs::canonicalize(&initial_published3).unwrap()
    );
    assert_eq!(hook3.inner.total_reads(), reads_after_initial3);
    assert_eq!(hook3.inner.published_paths.borrow().len(), 1);
    let warm_snap3 = snapshot_tree(ro_clear_root.path());
    assert_eq!(
        materialise(ro_clear_root.path(), &m3, &hook3.inner).unwrap(),
        recovered3
    );
    assert_eq!(hook3.inner.total_reads(), reads_after_initial3);
    assert_eq!(hook3.inner.published_paths.borrow().len(), 1);
    assert_eq!(snapshot_tree(ro_clear_root.path()), warm_snap3);

    // 4. Two concurrent replays of an unacknowledged mirror serialize under the lock so only
    // one invokes published() and zero source reads happen.
    let conc_root = CleanDir::new();
    let (m4, seed_host) = base_fixture();
    seed_host.publish_result.set(Err(Error::Io));
    assert_eq!(
        materialise(conc_root.path(), &m4, &seed_host),
        Err(Error::Io)
    );
    let mut shared = SyncHost::from_fixture(&m4);
    shared.publish_delay = Duration::from_millis(40);
    let shared = Arc::new(shared);
    let barrier = Arc::new(Barrier::new(2));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let root_path = conc_root.path().to_path_buf();
        let m_clone = m4.clone();
        let h_clone = Arc::clone(&shared);
        let b_clone = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            b_clone.wait();
            materialise(&root_path, &m_clone, h_clone.as_ref())
        }));
    }
    let first = handles.remove(0).join().unwrap().unwrap();
    let second = handles.remove(0).join().unwrap().unwrap();
    assert_eq!(first, second);
    assert_eq!(shared.total_reads(), 0);
    assert_eq!(shared.publish_calls.load(Ordering::SeqCst), 1);
    assert_eq!(shared.max_in_flight.load(Ordering::SeqCst), 1);

    // 5. Two concurrent replays where the first published() succeeds and root becomes read-only
    // before pending cleanup both return Error::Io, but accepted state is persisted before
    // releasing the per-key lock so the waiting replay and later recovery never accept twice.
    let conc_ro_root = CleanDir::new();
    let (m5, seed_host5) = base_fixture();
    seed_host5.publish_result.set(Err(Error::Io));
    assert_eq!(
        materialise(conc_ro_root.path(), &m5, &seed_host5),
        Err(Error::Io)
    );
    let mut shared5 = SyncHost::from_fixture(&m5);
    shared5.publish_delay = Duration::from_millis(40);
    *shared5.chmod_on_publish.lock().unwrap() = Some(conc_ro_root.path().to_path_buf());
    let shared5 = Arc::new(shared5);
    let barrier5 = Arc::new(Barrier::new(2));
    let mut handles5 = Vec::new();
    for _ in 0..2 {
        let root_path = conc_ro_root.path().to_path_buf();
        let m_clone = m5.clone();
        let h_clone = Arc::clone(&shared5);
        let b_clone = Arc::clone(&barrier5);
        handles5.push(thread::spawn(move || {
            b_clone.wait();
            materialise(&root_path, &m_clone, h_clone.as_ref())
        }));
    }
    assert_eq!(handles5.remove(0).join().unwrap(), Err(Error::Io));
    assert_eq!(handles5.remove(0).join().unwrap(), Err(Error::Io));
    assert_eq!(shared5.total_reads(), 0);
    assert_eq!(shared5.publish_calls.load(Ordering::SeqCst), 1);
    assert_eq!(shared5.max_in_flight.load(Ordering::SeqCst), 1);
    fs::set_permissions(conc_ro_root.path(), Permissions::from_mode(0o700)).unwrap();
    let recovered5 = materialise(conc_ro_root.path(), &m5, shared5.as_ref()).unwrap();
    assert_eq!(shared5.total_reads(), 0);
    assert_eq!(shared5.publish_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        materialise(conc_ro_root.path(), &m5, shared5.as_ref()).unwrap(),
        recovered5
    );
    assert_eq!(shared5.total_reads(), 0);
    assert_eq!(shared5.publish_calls.load(Ordering::SeqCst), 1);
    let entries5: Vec<_> = fs::read_dir(conc_ro_root.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(
        entries5,
        vec![recovered5.file_name().unwrap().to_os_string()]
    );
}

fn assert_missing_root_concurrent_conflict() {
    let holder = CleanDir::new();
    let missing_root = holder.path().join("shared-missing-root");
    let (mut m1, _) = base_fixture();
    m1.commit = "commit-race-one".to_string();
    let mut m2 = m1.clone();
    m2.commit = "commit-race-two".to_string();

    let mut h1 = SyncHost::from_fixture(&m1);
    h1.data_delay = Duration::from_millis(25);
    let mut h2 = SyncHost::from_fixture(&m2);
    h2.data_delay = Duration::from_millis(25);
    let h1 = Arc::new(h1);
    let h2 = Arc::new(h2);
    let barrier = Arc::new(Barrier::new(2));

    let t1 = {
        let root = missing_root.clone();
        let m = m1.clone();
        let h = Arc::clone(&h1);
        let b = Arc::clone(&barrier);
        thread::spawn(move || {
            b.wait();
            materialise(&root, &m, h.as_ref())
        })
    };
    let t2 = {
        let root = missing_root.clone();
        let m = m2.clone();
        let h = Arc::clone(&h2);
        let b = Arc::clone(&barrier);
        thread::spawn(move || {
            b.wait();
            materialise(&root, &m, h.as_ref())
        })
    };

    let r1 = t1.join().unwrap();
    let r2 = t2.join().unwrap();
    let (winner, winner_m, winner_host, loser_host) = match (r1, r2) {
        (Ok(p), Err(Error::Conflict)) => (p, &m1, &h1, &h2),
        (Err(Error::Conflict), Ok(p)) => (p, &m2, &h2, &h1),
        other => panic!("expected one Ok and one Conflict, got {other:?}"),
    };
    assert_eq!(winner_host.publish_calls.load(Ordering::SeqCst), 1);
    assert_eq!(loser_host.total_reads(), 0);
    assert_eq!(loser_host.publish_calls.load(Ordering::SeqCst), 0);

    let entries: Vec<_> = fs::read_dir(&missing_root)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(entries, vec![winner.file_name().unwrap().to_os_string()]);

    let verify_host = SyncHost::from_fixture(winner_m);
    assert_eq!(
        materialise(&missing_root, winner_m, &verify_host).unwrap(),
        winner
    );
    assert_eq!(verify_host.total_reads(), 0);
    assert_eq!(verify_host.publish_calls.load(Ordering::SeqCst), 0);
}

struct ReentrantPublishHost {
    root: PathBuf,
    nested_manifest: Manifest,
    code_store: BTreeMap<(String, PathBuf), Vec<u8>>,
    data_store: BTreeMap<ContentHash, Vec<u8>>,
    nested_triggered: AtomicBool,
    nested_result: Mutex<Option<Result<PathBuf, Error>>>,
    code_calls: AtomicUsize,
    data_calls: AtomicUsize,
    published_paths: Mutex<Vec<PathBuf>>,
}

impl ReentrantPublishHost {
    fn total_reads(&self) -> usize {
        self.code_calls.load(Ordering::SeqCst) + self.data_calls.load(Ordering::SeqCst)
    }
}

impl Host for ReentrantPublishHost {
    fn grants(&self, _request: &Manifest) -> Grants {
        Grants {
            execution: true,
            source: true,
            destination: true,
        }
    }

    fn code(&self, commit: &str, path: &Path) -> Result<Box<dyn Read>, Error> {
        self.code_calls.fetch_add(1, Ordering::SeqCst);
        match self
            .code_store
            .get(&(commit.to_string(), path.to_path_buf()))
        {
            Some(bytes) => Ok(Box::new(Cursor::new(bytes.clone()))),
            None => Err(Error::Invalid),
        }
    }

    fn data(&self, digest: ContentHash) -> Result<Box<dyn Read>, Error> {
        self.data_calls.fetch_add(1, Ordering::SeqCst);
        match self.data_store.get(&digest) {
            Some(bytes) => Ok(Box::new(Cursor::new(bytes.clone()))),
            None => Err(Error::Invalid),
        }
    }

    fn published(&self, mirror: &Path) -> Result<(), Error> {
        self.published_paths
            .lock()
            .unwrap()
            .push(mirror.to_path_buf());
        if !self.nested_triggered.swap(true, Ordering::SeqCst) {
            let res = materialise(&self.root, &self.nested_manifest, self);
            let ok = res.is_ok();
            *self.nested_result.lock().unwrap() = Some(res);
            if !ok {
                return Err(Error::Io);
            }
        }
        Ok(())
    }
}

fn assert_reentrant_publish_for_unrelated_key() {
    let root = CleanDir::new();
    let entry_a = b"#!/bin/sh\necho job-a\n";
    let data_a = b"payload-for-job-a";
    let entry_b = b"#!/bin/sh\necho job-b\n";
    let data_b = b"payload-for-job-b-nested";

    let in_entry_a = input("code/a.sh", entry_a);
    let in_data_a = input("data/a.bin", data_a);
    let manifest_a = Manifest {
        key: key(b"reentrant-key-a"),
        issuer: machine(b"issuer-1"),
        target: machine(b"target-1"),
        commit: "commit-a".to_string(),
        entry: in_entry_a.clone(),
        inputs: vec![in_data_a.clone()],
        cwd: PathBuf::from("work-a"),
        allowance: in_entry_a.bytes + in_data_a.bytes,
    };

    let in_entry_b = input("code/b.sh", entry_b);
    let in_data_b = input("data/b.bin", data_b);
    let manifest_b = Manifest {
        key: key(b"reentrant-key-b"),
        issuer: machine(b"issuer-1"),
        target: machine(b"target-1"),
        commit: "commit-b".to_string(),
        entry: in_entry_b.clone(),
        inputs: vec![in_data_b.clone()],
        cwd: PathBuf::from("work-b"),
        allowance: in_entry_b.bytes + in_data_b.bytes,
    };

    let mut code_store = BTreeMap::new();
    code_store.insert(
        ("commit-a".to_string(), PathBuf::from("code/a.sh")),
        entry_a.to_vec(),
    );
    code_store.insert(
        ("commit-b".to_string(), PathBuf::from("code/b.sh")),
        entry_b.to_vec(),
    );
    let mut data_store = BTreeMap::new();
    data_store.insert(in_data_a.digest, data_a.to_vec());
    data_store.insert(in_data_b.digest, data_b.to_vec());

    let host = Arc::new(ReentrantPublishHost {
        root: root.path().to_path_buf(),
        nested_manifest: manifest_b.clone(),
        code_store,
        data_store,
        nested_triggered: AtomicBool::new(false),
        nested_result: Mutex::new(None),
        code_calls: AtomicUsize::new(0),
        data_calls: AtomicUsize::new(0),
        published_paths: Mutex::new(Vec::new()),
    });

    let (tx, rx) = mpsc::channel();
    let root_path = root.path().to_path_buf();
    let m_a_clone = manifest_a.clone();
    let host_clone = Arc::clone(&host);
    let worker = thread::spawn(move || {
        let res = materialise(&root_path, &m_a_clone, host_clone.as_ref());
        let _ = tx.send(res);
    });

    let mirror_a = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("re-entrant materialise for unrelated key deadlocked")
        .unwrap();
    worker.join().unwrap();

    let mirror_b = host
        .nested_result
        .lock()
        .unwrap()
        .take()
        .expect("nested publish callback did not run")
        .unwrap();
    assert_ne!(mirror_a, mirror_b);
    assert_eq!(fs::read(mirror_a.join("code/a.sh")).unwrap(), entry_a);
    assert_eq!(fs::read(mirror_a.join("data/a.bin")).unwrap(), data_a);
    assert_eq!(fs::read(mirror_b.join("code/b.sh")).unwrap(), entry_b);
    assert_eq!(fs::read(mirror_b.join("data/b.bin")).unwrap(), data_b);

    let published = host.published_paths.lock().unwrap().clone();
    assert_eq!(published.len(), 2);
    assert_eq!(
        fs::canonicalize(&published[0]).unwrap(),
        fs::canonicalize(&mirror_a).unwrap()
    );
    assert_eq!(
        fs::canonicalize(&published[1]).unwrap(),
        fs::canonicalize(&mirror_b).unwrap()
    );

    let mut entries: Vec<_> = fs::read_dir(root.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    entries.sort();
    let mut expected_entries = vec![
        mirror_a.file_name().unwrap().to_os_string(),
        mirror_b.file_name().unwrap().to_os_string(),
    ];
    expected_entries.sort();
    assert_eq!(entries, expected_entries);

    let reads_before_warm = host.total_reads();
    assert_eq!(
        materialise(root.path(), &manifest_a, host.as_ref()).unwrap(),
        mirror_a
    );
    assert_eq!(
        materialise(root.path(), &manifest_b, host.as_ref()).unwrap(),
        mirror_b
    );
    assert_eq!(host.total_reads(), reads_before_warm);
    assert_eq!(host.published_paths.lock().unwrap().len(), 2);
}

#[test]
fn published_callback_stages_unrelated_key_without_deadlock() {
    assert_reentrant_publish_for_unrelated_key();
}

enum FailMode {
    None,
    CodeBadBytes,
    CodeIoError,
    RevokeGrantAtCall(usize),
}

struct GateHost {
    code_store: BTreeMap<(String, PathBuf), Vec<u8>>,
    data_store: BTreeMap<ContentHash, Vec<u8>>,
    fail_mode: FailMode,
    pause_on_code: Option<(Mutex<Option<mpsc::Sender<()>>>, Mutex<mpsc::Receiver<()>>)>,
    pause_on_grant_call: Option<(
        usize,
        Mutex<Option<mpsc::Sender<()>>>,
        Mutex<mpsc::Receiver<()>>,
    )>,
    grant_calls: AtomicUsize,
    code_calls: AtomicUsize,
    data_calls: AtomicUsize,
    publish_calls: AtomicUsize,
}

impl GateHost {
    fn from_manifest(m: &Manifest, entry_bytes: &[u8], data_bytes: &[u8]) -> Self {
        let mut code_store = BTreeMap::new();
        code_store.insert(
            (m.commit.clone(), m.entry.path.clone()),
            entry_bytes.to_vec(),
        );
        let mut data_store = BTreeMap::new();
        for item in &m.inputs {
            data_store.insert(item.digest, data_bytes.to_vec());
        }
        Self {
            code_store,
            data_store,
            fail_mode: FailMode::None,
            pause_on_code: None,
            pause_on_grant_call: None,
            grant_calls: AtomicUsize::new(0),
            code_calls: AtomicUsize::new(0),
            data_calls: AtomicUsize::new(0),
            publish_calls: AtomicUsize::new(0),
        }
    }

    fn total_reads(&self) -> usize {
        self.code_calls.load(Ordering::SeqCst) + self.data_calls.load(Ordering::SeqCst)
    }
}

impl Host for GateHost {
    fn grants(&self, _request: &Manifest) -> Grants {
        let call = self.grant_calls.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some((target_call, entered_tx, release_rx)) = &self.pause_on_grant_call {
            if call == *target_call {
                if let Some(tx) = entered_tx.lock().unwrap().take() {
                    let _ = tx.send(());
                }
                let _ = release_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5));
            }
        }
        if let FailMode::RevokeGrantAtCall(target_call) = self.fail_mode {
            if call == target_call {
                return Grants {
                    execution: true,
                    source: true,
                    destination: false,
                };
            }
        }
        Grants {
            execution: true,
            source: true,
            destination: true,
        }
    }

    fn code(&self, commit: &str, path: &Path) -> Result<Box<dyn Read>, Error> {
        self.code_calls.fetch_add(1, Ordering::SeqCst);
        if let Some((entered_tx, release_rx)) = &self.pause_on_code {
            if let Some(tx) = entered_tx.lock().unwrap().take() {
                let _ = tx.send(());
            }
            let _ = release_rx
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5));
        }
        match self.fail_mode {
            FailMode::CodeBadBytes => {
                Ok(Box::new(Cursor::new(b"corrupted-entry-payload".to_vec())))
            }
            FailMode::CodeIoError => Err(Error::Io),
            FailMode::None | FailMode::RevokeGrantAtCall(_) => match self
                .code_store
                .get(&(commit.to_string(), path.to_path_buf()))
            {
                Some(bytes) => Ok(Box::new(Cursor::new(bytes.clone()))),
                None => Err(Error::Invalid),
            },
        }
    }

    fn data(&self, digest: ContentHash) -> Result<Box<dyn Read>, Error> {
        self.data_calls.fetch_add(1, Ordering::SeqCst);
        match self.data_store.get(&digest) {
            Some(bytes) => Ok(Box::new(Cursor::new(bytes.clone()))),
            None => Err(Error::Invalid),
        }
    }

    fn published(&self, _mirror: &Path) -> Result<(), Error> {
        self.publish_calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn manifest_for_rollback_test(
    key_tag: &[u8],
    commit: &str,
    entry_bytes: &[u8],
    data_bytes: &[u8],
) -> Manifest {
    let entry = input("code/run.sh", entry_bytes);
    let data = input("data/in.bin", data_bytes);
    Manifest {
        key: key(key_tag),
        issuer: machine(b"issuer-rollback"),
        target: machine(b"target-rollback"),
        commit: commit.to_string(),
        allowance: entry.bytes + data.bytes,
        entry,
        inputs: vec![data],
        cwd: PathBuf::from("work"),
    }
}

fn wait_until_dir_empty(dir: &Path, timeout: Duration) {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match fs::read_dir(dir) {
            Ok(mut entries) => {
                if entries.next().is_none() {
                    return;
                }
            }
            Err(err) => panic!("root disappeared while dir_lock was held: {err}"),
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for temp staging dir to be removed"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

fn assert_verified_mirror_only(
    root: &Path,
    mirror: &Path,
    manifest: &Manifest,
    entry_bytes: &[u8],
    data_bytes: &[u8],
) {
    assert_eq!(
        fs::read(mirror.join(&manifest.entry.path)).unwrap(),
        entry_bytes
    );
    assert_eq!(
        fs::read(mirror.join(&manifest.inputs[0].path)).unwrap(),
        data_bytes
    );
    assert_eq!(
        fs::symlink_metadata(mirror).unwrap().permissions().mode() & 0o777,
        0o500
    );
    assert_eq!(
        fs::symlink_metadata(mirror.join(&manifest.entry.path))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o400
    );
    assert_eq!(
        fs::symlink_metadata(mirror.join(&manifest.inputs[0].path))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o400
    );
    let entries: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(entries, vec![mirror.file_name().unwrap().to_os_string()]);

    let replay_host = GateHost::from_manifest(manifest, entry_bytes, data_bytes);
    assert_eq!(materialise(root, manifest, &replay_host).unwrap(), mirror);
    assert_eq!(replay_host.total_reads(), 0);
    assert_eq!(replay_host.publish_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn missing_root_rollback_respects_dir_lock_and_concurrent_caller() {
    let entry_a = b"#!/bin/sh\necho rollback-a\n";
    let data_a = b"rollback-payload-a";
    let entry_b = b"#!/bin/sh\necho rollback-b\n";
    let data_b = b"rollback-payload-b";

    let manifest_a = manifest_for_rollback_test(b"rollback-key-a", "commit-rb-a", entry_a, data_a);
    let manifest_b = manifest_for_rollback_test(b"rollback-key-b", "commit-rb-b", entry_b, data_b);

    // 1. Deterministic dir_lock exclusion: while an external caller holds flock on a newly created
    // nested root, caller A's RootGuard rollback must block on dir_lock instead of unlinking root,
    // and then cleanly remove both root and its newly created parent once dir_lock is released.
    {
        let holder = CleanDir::new();
        let nested_parent = holder.path().join("missing-parent");
        let missing_root = nested_parent.join("missing-root");
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();

        let mut host_a = GateHost::from_manifest(&manifest_a, entry_a, data_a);
        host_a.fail_mode = FailMode::CodeBadBytes;
        host_a.pause_on_code = Some((Mutex::new(Some(entered_tx)), Mutex::new(release_rx)));
        let host_a = Arc::new(host_a);

        let root_a = missing_root.clone();
        let m_a = manifest_a.clone();
        let h_a = Arc::clone(&host_a);
        let worker_a = thread::spawn(move || {
            let res = materialise(&root_a, &m_a, h_a.as_ref());
            let _ = done_tx.send(res);
        });

        entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("caller A did not enter populate_temp_dir");
        let lock_file = fs::File::open(&missing_root).expect("missing_root must exist");
        lock_file
            .try_lock()
            .expect("dir_lock must not be held during populate_temp_dir");
        let before_meta = fs::symlink_metadata(&missing_root).unwrap();
        let before_id = (before_meta.dev(), before_meta.ino());

        release_tx.send(()).unwrap();
        wait_until_dir_empty(&missing_root, Duration::from_secs(5));
        thread::sleep(Duration::from_millis(40));

        assert!(
            matches!(done_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
            "caller A completed rollback without waiting for dir_lock"
        );
        let during_meta = fs::symlink_metadata(&missing_root)
            .expect("caller A unlinked root out from under held dir_lock");
        assert_eq!((during_meta.dev(), during_meta.ino()), before_id);

        drop(lock_file);
        assert_eq!(
            done_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("caller A hung after dir_lock release"),
            Err(Error::Pin)
        );
        worker_a.join().unwrap();
        assert_eq!(host_a.publish_calls.load(Ordering::SeqCst), 0);
        assert!(!missing_root.exists());
        assert!(!nested_parent.exists());
    }

    // 2. Deterministic concurrent caller B entering materialise while caller A fails in
    // populate_temp_dir on the same newly created root: root identity stays intact and B succeeds.
    {
        let holder = CleanDir::new();
        let missing_root = holder.path().join("concurrent-populate-root");
        let (a_entered_tx, a_entered_rx) = mpsc::channel();
        let (a_release_tx, a_release_rx) = mpsc::channel();
        let (b_entered_tx, b_entered_rx) = mpsc::channel();
        let (b_release_tx, b_release_rx) = mpsc::channel();

        let mut host_a = GateHost::from_manifest(&manifest_a, entry_a, data_a);
        host_a.fail_mode = FailMode::CodeBadBytes;
        host_a.pause_on_code = Some((Mutex::new(Some(a_entered_tx)), Mutex::new(a_release_rx)));
        let host_a = Arc::new(host_a);

        let mut host_b = GateHost::from_manifest(&manifest_b, entry_b, data_b);
        host_b.pause_on_code = Some((Mutex::new(Some(b_entered_tx)), Mutex::new(b_release_rx)));
        let host_b = Arc::new(host_b);

        let worker_a = {
            let root = missing_root.clone();
            let m = manifest_a.clone();
            let h = Arc::clone(&host_a);
            thread::spawn(move || materialise(&root, &m, h.as_ref()))
        };

        a_entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("caller A did not enter populate_temp_dir");
        let initial_meta = fs::symlink_metadata(&missing_root).unwrap();
        let initial_id = (initial_meta.dev(), initial_meta.ino());

        let worker_b = {
            let root = missing_root.clone();
            let m = manifest_b.clone();
            let h = Arc::clone(&host_b);
            thread::spawn(move || materialise(&root, &m, h.as_ref()))
        };

        b_entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("caller B did not enter populate_temp_dir");

        a_release_tx.send(()).unwrap();
        assert_eq!(worker_a.join().unwrap(), Err(Error::Pin));
        assert_eq!(host_a.publish_calls.load(Ordering::SeqCst), 0);

        let after_a_meta = fs::symlink_metadata(&missing_root)
            .expect("caller A rollback unlinked root while caller B was staging");
        assert_eq!((after_a_meta.dev(), after_a_meta.ino()), initial_id);

        b_release_tx.send(()).unwrap();
        let mirror_b = worker_b.join().unwrap().unwrap();
        assert_eq!(host_b.publish_calls.load(Ordering::SeqCst), 1);
        assert_verified_mirror_only(&missing_root, &mirror_b, &manifest_b, entry_b, data_b);
    }

    // 3. Direct dir_lock handoff on an empty root between caller A's RootGuard rollback (after
    // failing in populate_temp_dir or post-populate require_grants) and concurrent caller B.
    for round in 0..12 {
        let holder = CleanDir::new();
        let missing_root = holder.path().join(format!("handoff-root-{round}"));
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();

        let mut host_a = GateHost::from_manifest(&manifest_a, entry_a, data_a);
        let expected_err = match round % 3 {
            0 => {
                host_a.fail_mode = FailMode::CodeBadBytes;
                host_a.pause_on_code = Some((Mutex::new(Some(entered_tx)), Mutex::new(release_rx)));
                Error::Pin
            }
            1 => {
                host_a.fail_mode = FailMode::CodeIoError;
                host_a.pause_on_code = Some((Mutex::new(Some(entered_tx)), Mutex::new(release_rx)));
                Error::Io
            }
            _ => {
                // Call 1: initial require_grants; Call 2: input loop; Call 3: post-populate.
                host_a.fail_mode = FailMode::RevokeGrantAtCall(3);
                host_a.pause_on_grant_call =
                    Some((3, Mutex::new(Some(entered_tx)), Mutex::new(release_rx)));
                Error::Authority
            }
        };
        let host_a = Arc::new(host_a);
        let host_b = Arc::new(GateHost::from_manifest(&manifest_b, entry_b, data_b));

        let worker_a = {
            let root = missing_root.clone();
            let m = manifest_a.clone();
            let h = Arc::clone(&host_a);
            thread::spawn(move || materialise(&root, &m, h.as_ref()))
        };

        entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("caller A did not reach failure point");
        let lock_file = fs::File::open(&missing_root).expect("missing_root must exist");
        lock_file
            .try_lock()
            .expect("dir_lock must be unlocked before failure point");
        let before_meta = fs::symlink_metadata(&missing_root).unwrap();

        release_tx.send(()).unwrap();
        wait_until_dir_empty(&missing_root, Duration::from_secs(5));
        let during_meta =
            fs::symlink_metadata(&missing_root).expect("root unlinked while dir_lock was held");
        assert_eq!(
            (during_meta.dev(), during_meta.ino()),
            (before_meta.dev(), before_meta.ino())
        );

        let worker_b = {
            let root = missing_root.clone();
            let m = manifest_b.clone();
            let h = Arc::clone(&host_b);
            thread::spawn(move || materialise(&root, &m, h.as_ref()))
        };
        thread::sleep(Duration::from_millis(5));
        drop(lock_file);

        assert_eq!(worker_a.join().unwrap(), Err(expected_err));
        assert_eq!(host_a.publish_calls.load(Ordering::SeqCst), 0);
        let mirror_b = worker_b
            .join()
            .unwrap()
            .expect("concurrent caller B failed with ENOENT/Error::Io during caller A rollback");
        assert_eq!(host_b.publish_calls.load(Ordering::SeqCst), 1);
        assert_verified_mirror_only(&missing_root, &mirror_b, &manifest_b, entry_b, data_b);
    }

    // 4. Un-gated barrier race across missing roots: caller A fails in populate_temp_dir or
    // post-populate require_grants while concurrent caller B stages an unrelated key.
    for round in 0..16 {
        let holder = CleanDir::new();
        let missing_root = holder.path().join(format!("barrier-race-root-{round}"));
        let mut host_a = GateHost::from_manifest(&manifest_a, entry_a, data_a);
        let expected_err = if round % 2 == 0 {
            host_a.fail_mode = FailMode::CodeBadBytes;
            Error::Pin
        } else {
            host_a.fail_mode = FailMode::RevokeGrantAtCall(3);
            Error::Authority
        };
        let host_a = Arc::new(host_a);
        let host_b = Arc::new(GateHost::from_manifest(&manifest_b, entry_b, data_b));
        let barrier = Arc::new(Barrier::new(2));

        let worker_a = {
            let root = missing_root.clone();
            let m = manifest_a.clone();
            let h = Arc::clone(&host_a);
            let b = Arc::clone(&barrier);
            thread::spawn(move || {
                b.wait();
                materialise(&root, &m, h.as_ref())
            })
        };
        let worker_b = {
            let root = missing_root.clone();
            let m = manifest_b.clone();
            let h = Arc::clone(&host_b);
            let b = Arc::clone(&barrier);
            thread::spawn(move || {
                b.wait();
                materialise(&root, &m, h.as_ref())
            })
        };

        assert_eq!(worker_a.join().unwrap(), Err(expected_err));
        assert_eq!(host_a.publish_calls.load(Ordering::SeqCst), 0);
        let mirror_b = worker_b
            .join()
            .unwrap()
            .expect("concurrent caller B must succeed cleanly");
        assert_eq!(host_b.publish_calls.load(Ordering::SeqCst), 1);
        assert_verified_mirror_only(&missing_root, &mirror_b, &manifest_b, entry_b, data_b);
    }
}
