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

    let dot_cwd_root = CleanDir::new();
    let (mut m_dot, host_dot) = base_fixture();
    m_dot.cwd = PathBuf::from(".");
    let dot_mirror = materialise(dot_cwd_root.path(), &m_dot, &host_dot).unwrap();
    assert_eq!(
        materialise(dot_cwd_root.path(), &m_dot, &host_dot).unwrap(),
        dot_mirror
    );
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
        assert!(materialise(path_root.path(), &bad_m, &host).is_err());
        assert_eq!(host.total_reads(), 0);
        assert_eq!(snapshot_tree(path_root.path()), path_before);
    }
    // Duplicate and prefix-colliding targets.
    let mut dup_target = m.clone();
    dup_target.inputs[0].path = dup_target.entry.path.clone();
    host.reset_counts();
    assert!(materialise(path_root.path(), &dup_target, &host).is_err());
    assert_eq!(host.total_reads(), 0);

    let mut prefix_collision = m.clone();
    prefix_collision.inputs[1].path = PathBuf::from("data/a.bin/child");
    host.reset_counts();
    assert!(materialise(path_root.path(), &prefix_collision, &host).is_err());
    assert_eq!(host.total_reads(), 0);

    let mut cwd_on_file = m.clone();
    cwd_on_file.cwd = cwd_on_file.entry.path.clone();
    host.reset_counts();
    assert!(materialise(path_root.path(), &cwd_on_file, &host).is_err());
    assert_eq!(host.total_reads(), 0);

    // 3. Allowance + 1 over-budget manifest is refused before any read; exact allowance succeeds.
    let mut over_budget = m.clone();
    over_budget.allowance = m.allowance - 1;
    host.reset_counts();
    assert!(materialise(path_root.path(), &over_budget, &host).is_err());
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(path_root.path()), path_before);

    // 4. Symlink root and symlink ancestor of an existing root are refused without reads or
    // altering outside directories.
    let link_holder = CleanDir::new();
    let link_root = link_holder.path().join("escape-root");
    symlink(outside.path(), &link_root).unwrap();
    host.reset_counts();
    assert!(materialise(&link_root, &m, &host).is_err());
    assert_eq!(host.total_reads(), 0);
    assert_eq!(fs::read(&outside_file).unwrap(), outside_bytes);

    host.reset_counts();
    assert!(materialise(&link_root.join("missing-sub"), &m, &host).is_err());
    assert_eq!(host.total_reads(), 0);

    // 5. Symlink escape replacing warm mirror with identical outside tree is refused, then
    // restoring the original renamed mirror allows warm reuse again.
    let outside_clone = outside.path().join("identical-mirror");
    copy_tree(&mirror, &outside_clone);
    let aside = mirror.parent().unwrap().join("saved-mirror");
    fs::rename(&mirror, &aside).unwrap();
    symlink(&outside_clone, &mirror).unwrap();
    let symlink_snap = snapshot_tree(root.path());
    host.reset_counts();
    assert!(materialise(root.path(), &m, &host).is_err());
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());
    assert_eq!(snapshot_tree(root.path()), symlink_snap);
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
    fs::set_permissions(&work_dir, Permissions::from_mode(0o700)).unwrap();
    fs::remove_dir(&nested_cwd).unwrap();
    fs::set_permissions(&work_dir, Permissions::from_mode(0o500)).unwrap();
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());

    fs::set_permissions(&work_dir, Permissions::from_mode(0o700)).unwrap();
    symlink(&outside_cwd, &nested_cwd).unwrap();
    fs::set_permissions(&work_dir, Permissions::from_mode(0o500)).unwrap();
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);
    assert!(host.published_paths.borrow().is_empty());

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
    host.reset_counts();
    assert!(materialise(root.path(), &m, &host).is_err());
    assert_eq!(host.total_reads(), 0);
    assert_eq!(fs::read(&outside_identical).unwrap(), b"alpha-input-bytes");

    // 7. Hard-link escape to outside file with identical bytes is also refused.
    fs::set_permissions(&data_dir, Permissions::from_mode(0o700)).unwrap();
    fs::remove_file(&staged_a).unwrap();
    fs::hard_link(&outside_identical, &staged_a).unwrap();
    fs::set_permissions(&data_dir, Permissions::from_mode(0o500)).unwrap();
    host.reset_counts();
    assert!(materialise(root.path(), &m, &host).is_err());
    assert_eq!(host.total_reads(), 0);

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
    host.reset_counts();
    assert_eq!(materialise(root.path(), &m, &host), Err(Error::Pin));
    assert_eq!(host.total_reads(), 0);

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
