//! A start that is refused never runs: at whichever of its two askings, however long the host
//! cannot tell that the unit is gone, and across a journal opened again. Every such order, in small.

use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::{ContentHash, rows::scope::Moment};
use host_job_unit::{Backend, Bounds, Cause, Error, JobControl, Observation, Plan, Request};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};

const ENTRY: &[u8] = b"#!/bin/sh\n";
const NOW: Moment = Moment(1_797_000_000_000);
const WHY: Name = Name::new("test.too_busy");

/// Notes every step. A unit it never started it cannot call empty, as the service manager cannot.
#[derive(Default)]
struct Host {
    steps: RefCell<Vec<&'static str>>,
    /// How many of the next `disarm` calls cannot tell that the unit is gone.
    doubts: Cell<usize>,
}

impl Host {
    fn step(&self, name: &'static str) -> Result<(), Error> {
        self.steps.borrow_mut().push(name);
        Ok(())
    }
}

impl Backend for Host {
    fn isolate(&self, _: &Plan) -> Result<(), Error> {
        self.step("isolate")
    }
    fn arm(&self, _: &Plan, _: &Path) -> Result<(), Error> {
        self.step("arm")
    }
    fn exec(&self, _: &Plan) -> Result<(), Error> {
        self.step("exec")
    }
    fn observe(&self, _: &Plan) -> Result<Observation, Error> {
        Ok(Observation::Unknown)
    }
    fn stop(&self, _: &Plan) -> Result<(), Error> {
        self.step("stop")
    }
    fn disarm(&self, _: &Plan) -> Result<(), Error> {
        self.step("disarm")?;
        let left = self.doubts.get();
        self.doubts.set(left.saturating_sub(1));
        if left == 0 {
            Ok(())
        } else {
            Err(Error::Unknown)
        }
    }
}

fn place() -> (tempfile::TempDir, PathBuf, Request) {
    let root = tempfile::tempdir().unwrap();
    let mirror = root.path().join("mirror");
    fs::create_dir(&mirror).unwrap();
    fs::write(mirror.join("job"), ENTRY).unwrap();
    let request = Request {
        key: Id::of(Purpose::new("test.host.job.barred"), &[b"key"]),
        mirror,
        entry: PathBuf::from("job"),
        pin: ContentHash::of(ENTRY),
        args: Vec::new(),
        inputs: Vec::new(),
        scratch: root.path().join("scratch"),
        outputs: Vec::new(),
        account: "oneiron-job".to_string(),
        bounds: Bounds {
            memory_bytes: 64 << 20,
            tasks: 16,
            disk_bytes: 1 << 20,
            device: None,
            maximum_ms: 10_000,
            grace_ms: 2_000,
        },
    };
    let journal = root.path().join("journal");
    (root, journal, request)
}

#[test]
fn a_refused_start_never_runs_and_ends_once() {
    for refused_at in [1, 2] {
        for doubts in 0..4 {
            let (_root, journal, request) = place();
            let key = request.key;
            let host = Host::default();
            host.doubts.set(doubts);
            let asked = Cell::new(0);
            let admit = || {
                asked.set(asked.get() + 1);
                if asked.get() == refused_at {
                    Err(WHY)
                } else {
                    Ok(())
                }
            };
            let control = JobControl::open(&journal).unwrap();
            let refused = control.launch_when(&request, NOW, &host, &admit);
            let in_doubt = if doubts == 0 {
                Error::Barred
            } else {
                Error::Unknown
            };
            assert_eq!(refused.unwrap_err(), in_doubt);
            assert_eq!(control.barred(key).unwrap(), Some(WHY));

            // While the host cannot tell there is no end, so the key is nobody's to call gone.
            let reopened = JobControl::open(&journal).unwrap();
            for _ in 1..doubts {
                assert_eq!(reopened.end(key).unwrap(), None);
                assert_eq!(reopened.collect(key, &host), Err(Error::Unknown));
            }
            let end = reopened.collect(key, &host).unwrap().expect("one end");
            assert_eq!((end.key, end.cause, end.exit), (key, Cause::Barred, None));
            assert_eq!((end.start, end.empty), (NOW, NOW));
            assert_ne!(end.release, key);

            // It is the one end, and the key never starts again.
            let again = control.launch(&request, NOW, &host);
            assert_eq!(again.unwrap_err(), Error::Exists);
            assert_eq!(control.end(key).unwrap(), Some(end));
            let mut steps = match refused_at {
                1 => Vec::new(),
                _ => vec!["isolate", "arm"],
            };
            steps.extend(vec!["disarm"; doubts + 1]);
            assert_eq!(*host.steps.borrow(), steps);
        }
    }
}

#[test]
fn an_admitted_start_is_a_plain_launch() {
    let (_root, journal, request) = place();
    let (host, asked) = (Host::default(), RefCell::new(Vec::new()));
    let admit = || {
        asked.borrow_mut().push(host.steps.borrow().len());
        Ok(())
    };
    let control = JobControl::open(&journal).unwrap();
    let plan = control.launch_when(&request, NOW, &host, &admit).unwrap();
    assert_eq!(plan, control.plan(&request, NOW).unwrap());
    assert_eq!(*host.steps.borrow(), ["isolate", "arm", "exec"]);
    assert_eq!(
        *asked.borrow(),
        [0, 2],
        "before anything is made, and armed"
    );
    assert_eq!(control.barred(request.key).unwrap(), None);
    assert_eq!(control.end(request.key).unwrap(), None);
}
