//! A job's code and inputs become one read-only mirror under its key, each file the one its pin names.

use core_base::{Id, Purpose};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use host_node::outside::job_journal::Error;
use host_node::outside::job_journal::stage::{Grants, Host, Input, Manifest, materialise};
use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::io::{Cursor, Read};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use tempfile::TempDir;

const ENTRY: &[u8] = b"#!/bin/sh\n";
const A: &[u8] = b"alpha";
const B: &[u8] = b"beta";
const ALL: Grants = Grants {
    execution: true,
    source: true,
    destination: true,
};

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
}

/// Changes something in a folder that is read-only again afterwards.
fn within(folder: &Path, change: impl FnOnce()) {
    chmod(folder, 0o700);
    change();
    chmod(folder, 0o500);
}

/// A folder that goes away whatever modes its mirrors have.
struct Root(TempDir);

impl Root {
    fn new() -> Root {
        Root(tempfile::tempdir().unwrap())
    }

    /// Every entry below: its path, its mode, and a file's bytes or a link's target.
    fn all(&self) -> Vec<(PathBuf, u32, Vec<u8>)> {
        let (mut seen, mut folders) = (Vec::new(), vec![self.0.path().to_owned()]);
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let (path, meta) = (
                    entry.as_ref().unwrap().path(),
                    entry.unwrap().metadata().unwrap(),
                );
                let bytes = match (meta.is_dir(), meta.is_symlink()) {
                    (true, _) => Vec::new(),
                    (_, true) => fs::read_link(&path)
                        .unwrap()
                        .into_os_string()
                        .into_encoded_bytes(),
                    _ => fs::read(&path).unwrap(),
                };
                if meta.is_dir() {
                    folders.push(path.clone());
                }
                seen.push((path, meta.permissions().mode(), bytes));
            }
        }
        seen.sort();
        seen
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = Command::new("chmod")
            .args(["-R", "u+w"])
            .arg(self.0.path())
            .output();
    }
}

type Then = Option<Box<dyn FnOnce() + Send>>;

/// Where the files come from, and who hears that a mirror stands.
struct Source {
    grants: Mutex<Grants>,
    code: Mutex<Vec<u8>>,
    data: Mutex<BTreeMap<ContentHash, Vec<u8>>>,
    accepts: Mutex<Result<(), Error>>,
    on_data: Mutex<Then>,
    on_publish: Mutex<Then>,
    reads: Mutex<usize>,
    published: Mutex<Vec<PathBuf>>,
}

impl Host for Source {
    fn grants(&self, _request: &Manifest) -> Grants {
        *self.grants.lock().unwrap()
    }
    fn code(&self, _commit: &str, _path: &Path) -> Result<Box<dyn Read>, Error> {
        *self.reads.lock().unwrap() += 1;
        Ok(Box::new(Cursor::new(self.code.lock().unwrap().clone())))
    }
    fn data(&self, digest: ContentHash) -> Result<Box<dyn Read>, Error> {
        *self.reads.lock().unwrap() += 1;
        if let Some(then) = self.on_data.lock().unwrap().take() {
            then();
        }
        let bytes = self.data.lock().unwrap().get(&digest).cloned();
        Ok(Box::new(Cursor::new(bytes.ok_or(Error::Io)?)))
    }
    fn published(&self, mirror: &Path) -> Result<(), Error> {
        self.published.lock().unwrap().push(mirror.to_owned());
        if let Some(then) = self.on_publish.lock().unwrap().take() {
            then();
        }
        *self.accepts.lock().unwrap()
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
        grants: Mutex::new(ALL),
        code: Mutex::new(ENTRY.to_vec()),
        data: Mutex::new(
            [A, B]
                .map(|bytes| (ContentHash::of(bytes), bytes.to_vec()))
                .into(),
        ),
        accepts: Mutex::new(Ok(())),
        on_data: Mutex::default(),
        on_publish: Mutex::default(),
        reads: Mutex::default(),
        published: Mutex::default(),
    };
    (manifest, source)
}

impl Source {
    /// How many files were read and how many mirrors were told of since the last question.
    fn did(&self) -> (usize, usize) {
        (
            std::mem::take(&mut self.reads.lock().unwrap()),
            std::mem::take(&mut *self.published.lock().unwrap()).len(),
        )
    }

    /// Refused before anything is read, told or changed.
    fn refuses(&self, root: &Root, manifest: &Manifest, why: Error) {
        self.did();
        let before = root.all();
        assert_eq!(
            materialise(root.0.path(), manifest, self),
            Err(why),
            "{manifest:?}"
        );
        assert_eq!((self.did(), root.all()), ((0, 0), before), "{manifest:?}");
    }
}

/// Only with all three grants; the mirror is read-only, is told of until that is accepted, and is found again without a
/// read. Another pin under the same key is a conflict.
#[test]
fn mirror_matches_pin() {
    let (root, (manifest, source)) = (Root::new(), job("one"));
    for lacking in [
        Grants {
            execution: false,
            ..ALL
        },
        Grants {
            source: false,
            ..ALL
        },
        Grants {
            destination: false,
            ..ALL
        },
    ] {
        *source.grants.lock().unwrap() = lacking;
        source.refuses(&root, &manifest, Error::Authority);
    }
    *source.grants.lock().unwrap() = ALL;
    *source.accepts.lock().unwrap() = Err(Error::Io);
    for reads in [3, 0] {
        assert_eq!(
            materialise(root.0.path(), &manifest, &source),
            Err(Error::Io)
        );
        assert_eq!(source.did(), (reads, 1));
    }
    *source.accepts.lock().unwrap() = Ok(());
    let mirror = materialise(root.0.path(), &manifest, &source).unwrap();
    assert_eq!(source.did(), (0, 1));
    assert_eq!(
        materialise(root.0.path(), &manifest, &source),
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
        root.all()
            .iter()
            .filter(|(path, ..)| path.starts_with(&mirror))
            .all(|(_, mode, _)| mode & 0o222 == 0)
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
    *source.grants.lock().unwrap() = Grants {
        destination: false,
        ..ALL
    };
    source.refuses(&root, &manifest, Error::Authority);
}

/// The bytes are the pin's or nothing stands; no path leaves the mirror; a mirror that was touched is not used again.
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
        let ((_, bad), pin) = (job("one"), manifest.inputs[0].digest);
        if is_entry {
            *bad.code.lock().unwrap() = bytes.to_vec()
        } else {
            drop(bad.data.lock().unwrap().insert(pin, bytes.to_vec()))
        }
        assert_eq!(materialise(root.0.path(), &manifest, &bad), Err(Error::Pin));
        assert_eq!((bad.did().1, root.all()), (0, vec![]));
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
    assert!(materialise(root.0.path(), &over, &source).is_err());
    let outside = Root::new();
    symlink(outside.0.path(), root.0.path().join("link")).unwrap();
    for folder in ["link", "link/below"] {
        assert_eq!(
            materialise(&root.0.path().join(folder), &manifest, &source),
            Err(Error::Invalid)
        );
    }
    assert_eq!((source.did(), outside.all()), ((0, 0), vec![]));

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
        // A mirror whose publication was accepted, and one that is still to be told of.
        for accepts in [Ok(()), Err(Error::Io)] {
            let (root, outside, (manifest, source)) = (Root::new(), Root::new(), job(what));
            *source.accepts.lock().unwrap() = accepts;
            let _ = materialise(root.0.path(), &manifest, &source);
            touch(&source.published.lock().unwrap()[0], outside.0.path());
            source.refuses(&root, &manifest, Error::Pin);
        }
    }
}

/// While a mirror is told of, the job of another key is staged. Two runs of one job tell of it once, two pins that race
/// for one key give one mirror, and a folder that becomes read-only at any step loses no answer and repeats none.
#[test]
fn published_callback_stages_unrelated_key_without_deadlock() {
    let (root, (manifest, source)) = (Root::new(), job("one"));
    let folder = root.0.path().to_owned();
    let inner = folder.clone();
    *source.on_publish.lock().unwrap() = Some(Box::new(move || {
        let (other, its) = job("two");
        materialise(&inner, &other, &its).unwrap();
    }));
    materialise(&folder, &manifest, &source).unwrap();
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);

    let (manifest, source) = job("told twice");
    *source.accepts.lock().unwrap() = Err(Error::Io);
    materialise(&folder, &manifest, &source).unwrap_err();
    source.did();
    *source.accepts.lock().unwrap() = Ok(());
    *source.on_publish.lock().unwrap() =
        Some(Box::new(|| thread::sleep(Duration::from_millis(40))));
    thread::scope(|both| {
        [(); 2]
            .map(|()| both.spawn(|| materialise(&folder, &manifest, &source).unwrap()))
            .map(|run| run.join().unwrap())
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
    assert_eq!(its.did().1 + others.did().1, 1);

    for (on_data, accepts, told, again) in [
        (true, Ok(()), 0, 1),
        (false, Err(Error::Io), 1, 1),
        (false, Ok(()), 1, 0),
    ] {
        let (root, (manifest, source)) = (Root::new(), job("read-only"));
        let folder = root.0.path().to_owned();
        let closed = folder.clone();
        *source.accepts.lock().unwrap() = accepts;
        let at = if on_data {
            &source.on_data
        } else {
            &source.on_publish
        };
        *at.lock().unwrap() = Some(Box::new(move || chmod(&closed, 0o500)));
        assert_eq!(materialise(&folder, &manifest, &source), Err(Error::Io));
        assert_eq!(source.did().1, told);
        chmod(&folder, 0o700);
        *source.accepts.lock().unwrap() = Ok(());
        materialise(&folder, &manifest, &source).unwrap();
        materialise(&folder, &manifest, &source).unwrap();
        assert_eq!(source.did().1, again);
    }
}
