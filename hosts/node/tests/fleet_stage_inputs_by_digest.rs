//! A job's code and inputs become one read-only mirror under its key, each file the one its pin names.

use core_base::{Id, Purpose};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use host_node::outside::job_journal::Error;
use host_node::outside::job_journal::stage::{Grants, Host, Input, Manifest, materialise};
use proofs_host::program::PATIENCE;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::thread;
#[path = "support/readonly.rs"]
mod readonly;
use readonly::{Root, contents, mode as chmod};

const ENTRY: &[u8] = b"#!/bin/sh\n";
const A: &[u8] = b"alpha";
const B: &[u8] = b"beta";
const ALL: Grants = Grants {
    execution: true,
    source: true,
    destination: true,
};

fn within(folder: &Path, change: impl FnOnce()) {
    chmod(folder, 0o700);
    change();
    chmod(folder, 0o500);
}

#[derive(Default)]
struct Then(Mutex<Option<Box<dyn FnOnce() + Send>>>);

impl Then {
    fn set(&self, next: impl FnOnce() + Send + 'static) {
        *self.0.lock().unwrap() = Some(Box::new(next));
    }

    fn run(&self) {
        let next = self.0.lock().unwrap().take();
        if let Some(next) = next {
            next();
        }
    }
}

struct Source {
    grants: Grants,
    code: Vec<u8>,
    data: BTreeMap<ContentHash, Vec<u8>>,
    accepts: Result<(), Error>,
    on_grants: Then,
    on_data: Then,
    on_publish: Then,
    reads: AtomicUsize,
    published: Mutex<Vec<PathBuf>>,
}

impl Host for Source {
    fn grants(&self, _request: &Manifest) -> Grants {
        self.on_grants.run();
        self.grants
    }
    fn code(&self, _commit: &str, _path: &Path) -> Result<Box<dyn Read>, Error> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(Cursor::new(self.code.clone())))
    }
    fn data(&self, digest: ContentHash) -> Result<Box<dyn Read>, Error> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.on_data.run();
        let bytes = self.data.get(&digest).cloned();
        Ok(Box::new(Cursor::new(bytes.ok_or(Error::Io)?)))
    }
    fn published(&self, mirror: &Path) -> Result<(), Error> {
        self.published.lock().unwrap().push(mirror.to_owned());
        self.on_publish.run();
        self.accepts
    }
}

fn input(path: &str, bytes: &[u8]) -> Input {
    Input {
        path: path.into(),
        digest: ContentHash::of(bytes),
        bytes: bytes.len() as u64,
    }
}

fn job(key: &str) -> (Manifest, Source) {
    let manifest = Manifest {
        key: Id::of(Purpose::new("test.fleet.stage"), &[key.as_bytes()]),
        issuer: MachineId::of(&[b"issuer"]),
        target: MachineId::of(&[b"target"]),
        commit: "commit".into(),
        entry: input("code/run.sh", ENTRY),
        inputs: vec![input("data/a.bin", A), input("data/sub/b.bin", B)],
        cwd: "work/nested".into(),
        allowance: (ENTRY.len() + A.len() + B.len()) as u64,
    };
    let source = Source {
        grants: ALL,
        code: ENTRY.to_vec(),
        data: [A, B]
            .map(|bytes| (ContentHash::of(bytes), bytes.to_vec()))
            .into(),
        accepts: Ok(()),
        on_grants: Then::default(),
        on_data: Then::default(),
        on_publish: Then::default(),
        reads: AtomicUsize::default(),
        published: Mutex::default(),
    };
    (manifest, source)
}

impl Source {
    fn did(&self) -> (usize, usize) {
        (
            self.reads.swap(0, Ordering::Relaxed),
            std::mem::take(&mut *self.published.lock().unwrap()).len(),
        )
    }

    fn refuses(&self, root: &Root, manifest: &Manifest, why: Error) {
        self.did();
        let before = contents(root.path());
        assert_eq!(
            materialise(root.path(), manifest, self),
            Err(why),
            "{manifest:?}"
        );
        assert_eq!(
            (self.did(), contents(root.path())),
            ((0, 0), before),
            "{manifest:?}"
        );
    }
}

#[test]
fn mirror_matches_pin() {
    let (root, (manifest, mut source)) = (Root::new(), job("one"));
    for held in 0..7 {
        source.grants = Grants {
            execution: held & 1 != 0,
            source: held & 2 != 0,
            destination: held & 4 != 0,
        };
        source.refuses(&root, &manifest, Error::Authority);
    }
    source.grants = ALL;
    source.accepts = Err(Error::Io);
    for reads in [3, 0] {
        assert_eq!(materialise(root.path(), &manifest, &source), Err(Error::Io));
        assert_eq!(source.did(), (reads, 1));
    }
    source.accepts = Ok(());
    let mirror = materialise(root.path(), &manifest, &source).unwrap();
    assert_eq!(source.did(), (0, 1));
    assert_eq!(
        materialise(root.path(), &manifest, &source),
        Ok(mirror.clone())
    );
    assert_eq!(source.did(), (0, 0));
    for (path, bytes) in [
        ("code/run.sh", ENTRY),
        ("data/a.bin", A),
        ("data/sub/b.bin", B),
    ] {
        assert_eq!(fs::read(mirror.join(path)).unwrap(), bytes);
    }
    assert!(mirror.join("work/nested").is_dir());
    assert!(
        contents(root.path())
            .iter()
            .filter(|(path, ..)| path.starts_with(&mirror))
            .all(|(_, (_, mode, _))| mode & 0o222 == 0)
    );

    let changes: [fn(&mut Manifest); 6] = [
        |m| m.commit = "other".into(),
        |m| m.entry.digest = ContentHash::of(b"other"),
        |m| m.inputs[0] = input("data/a.bin", b"other"),
        |m| m.issuer = MachineId::of(&[b"other"]),
        |m| m.target = MachineId::of(&[b"other"]),
        |m| m.cwd = "other".into(),
    ];
    for change in changes {
        let mut other = manifest.clone();
        change(&mut other);
        source.refuses(&root, &other, Error::Conflict);
    }
    source.grants = Grants {
        destination: false,
        ..ALL
    };
    source.refuses(&root, &manifest, Error::Authority);
}

#[test]
fn reject_outside_input() {
    let (root, (manifest, source)) = (Root::new(), job("one"));
    for (is_entry, bytes) in [
        (true, &b"#!/bin/xx\n"[..]),
        (true, b"short"),
        (true, b"#!/bin/sh\n+"),
        (false, b"alphA"),
        (false, b"al"),
        (false, b"alpha+"),
    ] {
        let ((_, mut bad), pin) = (job("one"), manifest.inputs[0].digest);
        if is_entry {
            bad.code = bytes.to_vec()
        } else {
            assert!(bad.data.insert(pin, bytes.to_vec()).is_some())
        }
        assert_eq!(materialise(root.path(), &manifest, &bad), Err(Error::Pin));
        assert_eq!((bad.did().1, contents(root.path())), (0, BTreeMap::new()));
    }
    for path in [
        "",
        ".",
        "..",
        "../out",
        "a/../b",
        "tree/.",
        "./run",
        "/etc/passwd",
        "a//b",
        "a/",
        "a\\b",
        "data/a.bin/child",
        "data/sub/b.bin",
    ] {
        let mut bad = manifest.clone();
        bad.entry.path = path.into();
        source.refuses(&root, &bad, Error::Invalid);
        bad = manifest.clone();
        bad.cwd = path.into();
        if !path.is_empty() {
            source.refuses(&root, &bad, Error::Invalid);
        }
    }
    let over = Manifest {
        allowance: manifest.allowance - 1,
        ..manifest.clone()
    };
    assert!(materialise(root.path(), &over, &source).is_err());
    let outside = Root::new();
    symlink(outside.path(), root.path().join("link")).unwrap();
    for folder in ["link", "link/below"] {
        assert_eq!(
            materialise(&root.path().join(folder), &manifest, &source),
            Err(Error::Invalid)
        );
    }
    assert_eq!(
        (source.did(), contents(outside.path())),
        ((0, 0), BTreeMap::new())
    );

    let touches: [(&str, fn(&Path, &Path)); 10] = [
        ("a writable file", |mirror, _| {
            chmod(&mirror.join("data/a.bin"), 0o600)
        }),
        ("a writable folder", |mirror, _| {
            chmod(&mirror.join("work/nested"), 0o700)
        }),
        ("a writable mirror", |mirror, _| chmod(mirror, 0o700)),
        ("other bytes", |mirror, _| {
            let file = mirror.join("data/a.bin");
            chmod(&file, 0o600);
            fs::write(&file, "alphA").unwrap();
            chmod(&file, 0o400);
        }),
        ("one file more", |mirror, _| {
            within(&mirror.join("data"), || {
                fs::write(mirror.join("data/more"), "").unwrap();
                chmod(&mirror.join("data/more"), 0o400);
            })
        }),
        ("no working folder", |mirror, _| {
            within(&mirror.join("work"), || {
                fs::remove_dir(mirror.join("work/nested")).unwrap()
            })
        }),
        ("a linked working folder", |mirror, outside| {
            within(&mirror.join("work"), || {
                fs::remove_dir(mirror.join("work/nested")).unwrap();
                symlink(outside, mirror.join("work/nested")).unwrap();
            })
        }),
        ("a linked file", |mirror, outside| {
            within(&mirror.join("data"), || {
                fs::rename(mirror.join("data/a.bin"), outside.join("a.bin")).unwrap();
                symlink(outside.join("a.bin"), mirror.join("data/a.bin")).unwrap();
            })
        }),
        ("a file with a second name", |mirror, outside| {
            fs::hard_link(mirror.join("data/a.bin"), outside.join("a.bin")).unwrap()
        }),
        ("a linked mirror", |mirror, outside| {
            chmod(mirror, 0o700);
            fs::rename(mirror, outside.join("mirror")).unwrap();
            chmod(&outside.join("mirror"), 0o500);
            symlink(outside.join("mirror"), mirror).unwrap();
        }),
    ];
    for (what, touch) in touches {
        for accepts in [Ok(()), Err(Error::Io)] {
            let (root, outside, (manifest, mut source)) = (Root::new(), Root::new(), job(what));
            source.accepts = accepts;
            assert_eq!(
                materialise(root.path(), &manifest, &source).map(drop),
                accepts
            );
            touch(&source.published.lock().unwrap()[0], outside.path());
            source.refuses(&root, &manifest, Error::Pin);
        }
    }
}

#[test]
fn published_callback_stages_unrelated_key_without_deadlock() {
    let (root, (manifest, source)) = (Root::new(), job("one"));
    let folder = root.path().to_owned();
    let inner = folder.clone();
    source.on_publish.set(move || {
        let (other, its) = job("two");
        materialise(&inner, &other, &its).unwrap();
    });
    materialise(&folder, &manifest, &source).unwrap();
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);

    let (manifest, mut source) = job("told twice");
    source.accepts = Err(Error::Io);
    materialise(&folder, &manifest, &source).unwrap_err();
    source.did();
    source.accepts = Ok(());
    let (published, pending) = mpsc::channel();
    let (granted, retry) = mpsc::channel();
    source.on_publish.set(move || {
        published.send(()).unwrap();
        retry.recv_timeout(PATIENCE).unwrap();
    });
    thread::scope(|scope| {
        let staged = scope.spawn(|| materialise(&folder, &manifest, &source).unwrap());
        pending.recv_timeout(PATIENCE).unwrap();
        source.on_grants.set(move || granted.send(()).unwrap());
        let repeated = materialise(&folder, &manifest, &source).unwrap();
        assert_eq!(staged.join().unwrap(), repeated);
    });
    assert_eq!(source.did(), (0, 1));

    let missing = folder.join("not there yet");
    let ((one, its), (mut two, others)) = (job("race"), job("race"));
    two.commit = "other".into();
    let ends = thread::scope(|both| {
        [(&one, &its), (&two, &others)]
            .map(|(m, s)| both.spawn(|| materialise(&missing, m, s)))
            .map(|run| run.join().unwrap())
    });
    assert_eq!(
        ends.iter()
            .filter(|end| **end == Err(Error::Conflict))
            .count(),
        1
    );
    assert_eq!(ends.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(its.did().1 + others.did().1, 1);

    for (on_data, accepts, told, again) in [
        (true, Ok(()), 0, 1),
        (false, Err(Error::Io), 1, 1),
        (false, Ok(()), 1, 0),
    ] {
        let (root, (manifest, mut source)) = (Root::new(), job("read-only"));
        let folder = root.path().to_owned();
        let closed = folder.clone();
        source.accepts = accepts;
        let at = if on_data {
            &source.on_data
        } else {
            &source.on_publish
        };
        at.set(move || chmod(&closed, 0o500));
        assert_eq!(materialise(&folder, &manifest, &source), Err(Error::Io));
        assert_eq!(source.did().1, told);
        chmod(&folder, 0o700);
        source.accepts = Ok(());
        materialise(&folder, &manifest, &source).unwrap();
        materialise(&folder, &manifest, &source).unwrap();
        assert_eq!(source.did().1, again);
    }
}
