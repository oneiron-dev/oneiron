//! seat-unit-dies-at-its-own-bound: the production launch plan, the order of enforcement and the
//! collection of the one end, through `JobControl` with a controlled host and a pinned CPU input.
//! The controlled host keeps the evidence protocol of every backend (the crate's documentation):
//! its armed recorder writes `<recorder>/<unit>.release` once the whole unit is empty. The run on
//! a disposable Linux host is the qualification program's, not this file's.

use core_pack_api::base::{Id, Purpose};
use core_pack_api::{ContentHash, rows::scope::Moment};
use host_job_unit::{Backend, Bounds, Cause, End, Error, JobControl, Observation, Plan, Request};
use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tempfile::TempDir;

const KEYS: Purpose = Purpose::new("test.host.job.unit");
/// The pinned entry: it leaves a descendant that ignores TERM.
const ENTRY: &[u8] = b"#!/bin/sh\nsh -c 'trap \"\" TERM; while :; do sleep 1; done' &\n";
const INPUT: &[u8] = b"a pinned CPU input\n";
const NOW: Moment = Moment(1_797_000_000_000);
const MAXIMUM_MS: u64 = 10_000;
const GRACE_MS: u64 = 2_000;

/// A mirror, a scratch folder and a protected journal, disjoint, in one temporary folder.
struct Place {
    root: TempDir,
    mirror: PathBuf,
    scratch: PathBuf,
    journal: PathBuf,
}

fn place() -> Place {
    let root = tempfile::tempdir().unwrap();
    let mirror = root.path().join("mirror");
    let scratch = root.path().join("scratch");
    let journal = root.path().join("journal");
    fs::create_dir_all(mirror.join("bin")).unwrap();
    fs::create_dir(&scratch).unwrap();
    fs::create_dir(&journal).unwrap();
    fs::set_permissions(&journal, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(mirror.join("bin/job"), ENTRY).unwrap();
    fs::write(mirror.join("input.txt"), INPUT).unwrap();
    Place {
        root,
        mirror,
        scratch,
        journal,
    }
}

fn key(n: u8) -> Id {
    Id::of(KEYS, &[&[n]])
}

fn request(place: &Place, n: u8) -> Request {
    Request {
        key: key(n),
        mirror: place.mirror.clone(),
        entry: PathBuf::from("bin/job"),
        pin: ContentHash::of(ENTRY),
        args: vec!["--once".to_string()],
        inputs: vec![(PathBuf::from("input.txt"), ContentHash::of(INPUT))],
        scratch: place.scratch.join(format!("job-{n}")),
        outputs: vec![PathBuf::from("out/result.txt")],
        account: "oneiron-job".to_string(),
        bounds: Bounds {
            memory_bytes: 64 << 20,
            tasks: 16,
            disk_bytes: 1 << 20,
            device: None,
            maximum_ms: MAXIMUM_MS,
            grace_ms: GRACE_MS,
        },
    }
}

/// Every path below `dir` with its length and its modification time.
fn listing(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut seen = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        seen.push((path.clone(), meta.len(), meta.modified().unwrap()));
        if meta.is_dir() {
            seen.extend(listing(&path));
        }
    }
    seen.sort();
    seen
}

fn files(dir: &Path, suffix: &str) -> usize {
    let names = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name());
    names
        .filter(|name| name.to_str().unwrap().ends_with(suffix))
        .count()
}

/// A controlled host. It keeps every call in order and runs the unit on a clock the test moves:
/// the entry leaves a descendant that ignores TERM, so the TERM its armed cutoff sends at `term`
/// leaves the unit live; its KILL lands `kill_after_term_ms` later and empties the whole unit,
/// and then its armed recorder writes the release evidence into the recorder directory.
struct Host {
    calls: RefCell<Vec<(&'static str, Plan)>>,
    recorder: RefCell<Option<PathBuf>>,
    refuse: Option<&'static str>,
    clock: Cell<u64>,
    kill_after_term_ms: u64,
}

impl Host {
    fn new(kill_after_term_ms: u64) -> Host {
        Host {
            calls: RefCell::new(Vec::new()),
            recorder: RefCell::new(None),
            refuse: None,
            clock: Cell::new(0),
            kill_after_term_ms,
        }
    }

    fn refusing(phase: &'static str) -> Host {
        Host {
            refuse: Some(phase),
            ..Host::new(GRACE_MS / 2)
        }
    }

    fn names(&self) -> Vec<&'static str> {
        self.calls.borrow().iter().map(|(name, _)| *name).collect()
    }

    fn observed(&self) -> usize {
        self.names()
            .iter()
            .filter(|name| **name == "observe")
            .count()
    }

    fn release(plan: &Plan) -> Id {
        Id::of(KEYS, &[b"release", plan.unit.as_bytes()])
    }

    fn empty_at(&self, plan: &Plan) -> u64 {
        plan.term.0 + self.kill_after_term_ms
    }

    fn ran(&self) -> bool {
        self.names().contains(&"exec")
    }

    /// Moves the host's clock; once the whole unit is empty, its recorder writes the evidence.
    fn advance(&self, plan: &Plan, to: u64) {
        self.clock.set(to);
        let recorder = self.recorder.borrow().clone().expect("armed");
        let evidence = recorder.join(format!("{}.release", plan.unit));
        if self.ran() && to >= self.empty_at(plan) && !evidence.exists() {
            let facts = format!("{}\ncause cutoff\n", Host::release(plan).to_hex());
            fs::write(evidence, facts).unwrap();
        }
    }

    fn step(&self, name: &'static str, plan: &Plan, refusal: Error) -> Result<(), Error> {
        self.calls.borrow_mut().push((name, plan.clone()));
        if self.refuse == Some(name) {
            Err(refusal)
        } else {
            Ok(())
        }
    }
}

impl Backend for Host {
    fn isolate(&self, plan: &Plan) -> Result<(), Error> {
        self.step("isolate", plan, Error::Isolation)
    }

    fn arm(&self, plan: &Plan, recorder: &Path) -> Result<(), Error> {
        *self.recorder.borrow_mut() = Some(recorder.to_path_buf());
        self.step("arm", plan, Error::Arm)
    }

    fn exec(&self, plan: &Plan) -> Result<(), Error> {
        assert_eq!(
            self.names(),
            ["isolate", "arm"],
            "exec before isolation and arming"
        );
        self.step("exec", plan, Error::Io)
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, Error> {
        self.calls.borrow_mut().push(("observe", plan.clone()));
        if !self.ran() {
            return Ok(Observation::Unknown);
        }
        if self.clock.get() < self.empty_at(plan) {
            return Ok(Observation::Live);
        }
        Ok(Observation::Empty(End {
            key: plan.request.key,
            unit: plan.unit.clone(),
            start: plan.start,
            empty: Moment(self.empty_at(plan)),
            cause: Cause::Cutoff,
            exit: None,
            release: Host::release(plan),
        }))
    }

    fn stop(&self, _plan: &Plan) -> Result<(), Error> {
        Ok(())
    }
}

/// A host that answers one fixed observation, whatever the unit does.
struct Says(Result<Observation, Error>);

impl Backend for Says {
    fn isolate(&self, _: &Plan) -> Result<(), Error> {
        Ok(())
    }
    fn arm(&self, _: &Plan, _: &Path) -> Result<(), Error> {
        Ok(())
    }
    fn exec(&self, _: &Plan) -> Result<(), Error> {
        Ok(())
    }
    fn observe(&self, _: &Plan) -> Result<Observation, Error> {
        self.0.clone()
    }
    fn stop(&self, _: &Plan) -> Result<(), Error> {
        Ok(())
    }
}

fn refused(control: &JobControl, req: &Request, change: impl FnOnce(&mut Request), error: Error) {
    let mut changed = req.clone();
    change(&mut changed);
    assert_eq!(control.plan(&changed, NOW), Err(error), "{changed:?}");
}

#[test]
fn pinned_launch_plan() {
    let place = place();
    let control = JobControl::open(&place.journal).unwrap();
    let req = request(&place, 1);
    let before = listing(place.root.path());
    let plan = control.plan(&req, NOW).unwrap();
    assert_eq!(
        listing(place.root.path()),
        before,
        "planning changed the filesystem"
    );
    assert_eq!(plan.request, req);
    assert_eq!(plan.unit, format!("oneiron-job-{}", req.key.to_hex()));
    assert_eq!(plan.unit.len(), "oneiron-job-".len() + 66);
    assert_eq!(plan.start, NOW);
    assert_eq!(plan.deadline, Moment(NOW.0 + MAXIMUM_MS));
    assert_eq!(plan.term, Moment(NOW.0 + MAXIMUM_MS - GRACE_MS));
    assert!(!plan.network);
    assert!(plan.file_wall);
    assert_eq!(
        control.plan(&req, NOW),
        Ok(plan),
        "a plan is a function of its request"
    );
    let mut device = req.clone();
    for name in ["/dev/accel0", "card-1"] {
        device.bounds.device = Some(name.to_string());
        assert_eq!(
            control.plan(&device, NOW).map(|plan| plan.request),
            Ok(device.clone())
        );
    }

    refused(&control, &req, |r| r.bounds.memory_bytes = 0, Error::Bounds);
    refused(&control, &req, |r| r.bounds.tasks = 0, Error::Bounds);
    refused(&control, &req, |r| r.bounds.disk_bytes = 0, Error::Bounds);
    refused(&control, &req, |r| r.bounds.grace_ms = 0, Error::Bounds);
    refused(
        &control,
        &req,
        |r| r.bounds.grace_ms = MAXIMUM_MS,
        Error::Bounds,
    );
    refused(&control, &req, |r| r.bounds.maximum_ms = 0, Error::Bounds);
    refused(
        &control,
        &req,
        |r| r.bounds.device = Some(String::new()),
        Error::Bounds,
    );
    refused(
        &control,
        &req,
        |r| r.bounds.device = Some("/etc/passwd".into()),
        Error::Bounds,
    );
    refused(
        &control,
        &req,
        |r| r.bounds.device = Some("/dev/../etc".into()),
        Error::Bounds,
    );
    let late = Moment(u64::MAX - MAXIMUM_MS + 1);
    assert_eq!(
        control.plan(&req, late),
        Err(Error::Bounds),
        "the deadline overflows"
    );

    refused(
        &control,
        &req,
        |r| r.entry = place.mirror.join("bin/job"),
        Error::Path,
    );
    refused(
        &control,
        &req,
        |r| r.entry = "bin/../bin/job".into(),
        Error::Path,
    );
    refused(
        &control,
        &req,
        |r| r.entry = "./bin/job".into(),
        Error::Path,
    );
    refused(&control, &req, |r| r.entry = "bin".into(), Error::Path);
    refused(
        &control,
        &req,
        |r| r.entry = "bin/missing".into(),
        Error::Path,
    );
    refused(
        &control,
        &req,
        |r| r.inputs[0].0 = "../mirror/input.txt".into(),
        Error::Path,
    );
    refused(
        &control,
        &req,
        |r| r.inputs.push(r.inputs[0].clone()),
        Error::Path,
    );
    refused(
        &control,
        &req,
        |r| r.inputs[0].0 = "bin/job".into(),
        Error::Path,
    );
    refused(&control, &req, |r| r.mirror = "mirror".into(), Error::Path);
    refused(
        &control,
        &req,
        |r| r.scratch = r.mirror.join("scratch"),
        Error::Path,
    );
    refused(
        &control,
        &req,
        |r| r.scratch = place.journal.clone(),
        Error::Path,
    );
    refused(
        &control,
        &req,
        |r| r.scratch = place.root.path().to_path_buf(),
        Error::Path,
    );
    refused(
        &control,
        &req,
        |r| r.outputs = vec!["../escape".into()],
        Error::Path,
    );
    refused(
        &control,
        &req,
        |r| r.outputs = vec!["/tmp/escape".into()],
        Error::Path,
    );
    symlink(place.mirror.join("bin/job"), place.mirror.join("job-link")).unwrap();
    refused(&control, &req, |r| r.entry = "job-link".into(), Error::Path);
    symlink(&place.journal, place.root.path().join("alias")).unwrap();
    refused(
        &control,
        &req,
        |r| r.scratch = place.root.path().join("alias"),
        Error::Path,
    );
    fs::create_dir(&req.scratch).unwrap();
    symlink(&place.journal, req.scratch.join("out")).unwrap();
    refused(&control, &req, |_| {}, Error::Path);
    fs::remove_file(req.scratch.join("out")).unwrap();

    refused(
        &control,
        &req,
        |r| r.pin = ContentHash::of(b"another entry"),
        Error::Pin,
    );
    refused(
        &control,
        &req,
        |r| r.inputs[0].1 = ContentHash::of(b"another input"),
        Error::Pin,
    );

    refused(
        &control,
        &req,
        |r| r.account = String::new(),
        Error::Account,
    );
    refused(
        &control,
        &req,
        |r| r.account = "root".into(),
        Error::Account,
    );
    refused(
        &control,
        &req,
        |r| r.account = "Job Account".into(),
        Error::Account,
    );
    refused(
        &control,
        &req,
        |r| r.account = "1job".into(),
        Error::Account,
    );

    assert_eq!(
        control.plan(&req, NOW).map(|plan| plan.unit),
        Ok(plan_unit(&req))
    );
    assert_eq!(files(&place.journal, ""), 0, "planning claimed nothing");
}

fn plan_unit(req: &Request) -> String {
    format!("oneiron-job-{}", req.key.to_hex())
}

#[test]
fn enforce_before_exec() {
    let place = place();
    let control = JobControl::open(&place.journal).unwrap();
    let req = request(&place, 2);
    let host = Host::new(GRACE_MS / 2);
    let plan = control.launch(&req, NOW, &host).unwrap();
    assert_eq!(control.plan(&req, NOW), Ok(plan.clone()));
    assert_eq!(host.names(), ["isolate", "arm", "exec"]);
    assert!(
        host.calls.borrow().iter().all(|(_, seen)| *seen == plan),
        "one plan throughout"
    );
    let journal = place.journal.canonicalize().unwrap();
    assert_eq!(host.recorder.borrow().as_deref(), Some(journal.as_path()));
    assert!(!plan.request.args.iter().any(|arg| arg.contains("journal")));

    let again = Host::new(GRACE_MS / 2);
    assert_eq!(control.launch(&req, NOW, &again), Err(Error::Exists));
    assert!(again.names().is_empty(), "a claimed key reaches no host");

    for (n, phase, error, reached) in [
        (3, "isolate", Error::Isolation, &["isolate"][..]),
        (4, "arm", Error::Arm, &["isolate", "arm"][..]),
        (5, "exec", Error::Io, &["isolate", "arm", "exec"][..]),
    ] {
        let req = request(&place, n);
        let host = Host::refusing(phase);
        assert_eq!(control.launch(&req, NOW, &host), Err(error), "{phase}");
        assert_eq!(host.names(), reached, "{phase} stops the sequence");
        let retry = Host::new(GRACE_MS / 2);
        assert_eq!(
            control.launch(&req, NOW, &retry),
            Err(Error::Exists),
            "{phase}"
        );
        assert!(retry.names().is_empty());
        let uncertain = Says(Ok(Observation::Unknown));
        assert_eq!(
            control.collect(req.key, &uncertain),
            Err(Error::Unknown),
            "{phase}"
        );
        assert_eq!(
            control.end(req.key),
            Ok(None),
            "an uncertain unit is never taken for gone"
        );
    }

    let req = request(&place, 6);
    let host = Host::new(GRACE_MS / 2);
    control.plan(&req, NOW).unwrap();
    fs::write(place.mirror.join("bin/job"), b"#!/bin/sh\nexit 0\n").unwrap();
    assert_eq!(
        control.launch(&req, NOW, &host),
        Err(Error::Pin),
        "launch plans again"
    );
    assert!(host.names().is_empty());
    fs::write(place.mirror.join("bin/job"), ENTRY).unwrap();
    assert_eq!(
        control.launch(&req, NOW, &host).map(|plan| plan.request),
        Ok(req.clone())
    );
    assert_eq!(host.names(), ["isolate", "arm", "exec"]);
}

#[test]
fn whole_tree_deadline() {
    let place = place();
    let control = JobControl::open(&place.journal).unwrap();
    let req = request(&place, 7);
    let host = Host::new(GRACE_MS - 250);
    let plan = control.launch(&req, NOW, &host).unwrap();
    let evidence = place.journal.join(format!("{}.release", plan.unit));
    for at in [
        plan.start.0,
        plan.term.0 - 1,
        plan.term.0,
        host.empty_at(&plan) - 1,
    ] {
        host.advance(&plan, at);
        assert_eq!(
            control.collect(req.key, &host),
            Ok(None),
            "live at {at}: TERM is ignored"
        );
        assert!(!evidence.exists());
    }
    host.advance(&plan, host.empty_at(&plan));
    assert!(
        evidence.exists(),
        "the host recorder wrote without a collector"
    );
    assert_eq!(control.end(req.key), Ok(None), "end does not probe");
    let end = control.collect(req.key, &host).unwrap().expect("final");
    assert_eq!(end.key, req.key);
    assert_eq!(end.unit, plan.unit);
    assert_eq!(end.start, plan.start);
    assert_eq!(end.cause, Cause::Cutoff);
    assert!(
        plan.term <= end.empty && end.empty <= plan.deadline,
        "{end:?}"
    );
    assert_eq!(end.empty, Moment(plan.deadline.0 - 250));
    assert_eq!(end.release, Host::release(&plan));

    assert_eq!(
        control.collect(key(99), &host),
        Err(Error::Unknown),
        "an unknown key"
    );
    let req = request(&place, 8);
    let plan = control
        .launch(&req, NOW, &Says(Ok(Observation::Live)))
        .unwrap();
    assert_eq!(
        control.collect(req.key, &Says(Ok(Observation::Live))),
        Ok(None)
    );
    assert_eq!(
        control.collect(req.key, &Says(Ok(Observation::Unknown))),
        Err(Error::Unknown)
    );
    assert_eq!(
        control.collect(req.key, &Says(Err(Error::Io))),
        Err(Error::Unknown)
    );
    let honest = End {
        key: req.key,
        unit: plan.unit.clone(),
        start: plan.start,
        empty: Moment(plan.term.0 + 10),
        cause: Cause::Cutoff,
        exit: None,
        release: Host::release(&plan),
    };
    let says = |end: &End| Says(Ok(Observation::Empty(end.clone())));
    let wrong: [fn(&mut End); 5] = [
        |end| end.key = key(98),
        |end| end.unit.push('x'),
        |end| end.start = Moment(end.start.0 + 1),
        |end| end.empty = Moment(end.start.0 - 1),
        |end| end.release = end.key,
    ];
    for change in wrong {
        let mut forged = honest.clone();
        change(&mut forged);
        assert_eq!(
            control.collect(req.key, &says(&forged)),
            Err(Error::InvalidEnd),
            "{forged:?}"
        );
        assert_eq!(control.end(req.key), Ok(None), "wrong evidence is not kept");
    }
    let release = format!("{}\n", Host::release(&plan).to_hex());
    fs::write(
        place.journal.join(format!("{}.release", plan.unit)),
        release,
    )
    .unwrap();
    let mut unrecorded = honest.clone();
    unrecorded.release = key(97);
    assert_eq!(
        control.collect(req.key, &says(&unrecorded)),
        Err(Error::InvalidEnd),
        "not the release the host recorder wrote"
    );
    assert_eq!(control.end(req.key), Ok(None));
    assert_eq!(
        control.collect(req.key, &says(&honest)),
        Ok(Some(honest.clone()))
    );

    let req = request(&place, 12);
    let plan = control
        .launch(&req, NOW, &Says(Ok(Observation::Live)))
        .unwrap();
    let observed = End {
        key: req.key,
        unit: plan.unit.clone(),
        start: plan.start,
        empty: plan.deadline,
        cause: Cause::Exited,
        exit: Some(0),
        release: key(96),
    };
    assert_eq!(
        control.collect(req.key, &says(&observed)),
        Ok(Some(observed.clone())),
        "no recorder file: the host's observation is the evidence"
    );

    let req = request(&place, 9);
    let host = Host::new(GRACE_MS + 1);
    let plan = control.launch(&req, NOW, &host).unwrap();
    host.advance(&plan, host.empty_at(&plan));
    assert_eq!(
        control.collect(req.key, &host),
        Err(Error::Late),
        "empty after the deadline"
    );
    let kept = control
        .end(req.key)
        .unwrap()
        .expect("late evidence is kept");
    assert_eq!(kept.empty, Moment(plan.deadline.0 + 1));
    let observed = host.observed();
    assert_eq!(control.collect(req.key, &host), Err(Error::Late));
    assert_eq!(host.observed(), observed, "a final end is not probed again");
}

#[test]
fn durable_single_end() {
    let place = place();
    let control = JobControl::open(&place.journal).unwrap();
    let req = request(&place, 10);
    let host = Host::new(GRACE_MS / 2);
    assert_eq!(control.end(req.key), Ok(None));
    let plan = control.launch(&req, NOW, &host).unwrap();
    assert_eq!(control.end(req.key), Ok(None));
    host.advance(&plan, host.empty_at(&plan));
    assert_eq!(control.end(req.key), Ok(None), "None until recorded");
    assert_eq!(files(&place.journal, ".end"), 0);

    let end = control.collect(req.key, &host).unwrap().expect("final");
    assert_eq!(end.cause, Cause::Cutoff);
    assert_eq!(end.empty, Moment(plan.term.0 + GRACE_MS / 2));
    assert_eq!(control.end(req.key), Ok(Some(end.clone())));
    let observed = host.observed();
    assert_eq!(control.collect(req.key, &host), Ok(Some(end.clone())));
    assert_eq!(
        host.observed(),
        observed,
        "repeats return the recorded end without probing"
    );
    let other = End {
        cause: Cause::Exited,
        exit: Some(0),
        ..end.clone()
    };
    assert_eq!(
        control.collect(req.key, &Says(Ok(Observation::Empty(other)))),
        Ok(Some(end.clone()))
    );
    let second = JobControl::open(&place.journal).unwrap();
    assert_eq!(second.collect(req.key, &host), Ok(Some(end.clone())));
    drop(second);
    drop(control);

    let reopened = JobControl::open(&place.journal).unwrap();
    assert_eq!(
        reopened.end(req.key),
        Ok(Some(end.clone())),
        "the end survives a reopen"
    );
    assert_eq!(
        reopened.collect(req.key, &Says(Err(Error::Io))),
        Ok(Some(end.clone()))
    );
    assert_eq!(files(&place.journal, ".end"), 1, "exactly one end");
    assert_eq!(files(&place.journal, ".claim"), 1);
    assert_eq!(files(&place.journal, ".release"), 1);
    assert_eq!(
        listing(&place.journal).len(),
        3,
        "nothing staged is left behind"
    );
    let other = request(&place, 11);
    assert_eq!(reopened.end(other.key), Ok(None));
    assert_eq!(
        reopened.launch(&req, NOW, &host),
        Err(Error::Exists),
        "a key runs once"
    );
    let fresh = place.root.path().join("fresh-journal");
    let opened = JobControl::open(&fresh).unwrap();
    assert_eq!(
        opened.end(req.key),
        Ok(None),
        "another journal knows no end of this key"
    );
    let mode = fs::metadata(&fresh).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700, "a journal it makes is protected");
    let not_a_journal = place.root.path().join("journal-file");
    fs::write(&not_a_journal, b"").unwrap();
    assert_eq!(
        JobControl::open(&not_a_journal).map(|_| ()),
        Err(Error::Path)
    );
    symlink(&place.journal, place.root.path().join("journal-link")).unwrap();
    assert_eq!(
        JobControl::open(&place.root.path().join("journal-link")).map(|_| ()),
        Err(Error::Path),
        "a link is no journal"
    );
}
