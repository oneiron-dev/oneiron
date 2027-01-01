//! Controlled host used by launch, admission and tail tests. Its clock
//! models a descendant ignoring TERM until KILL empties the unit.
use core_pack_api::{
    ContentHash,
    base::{Id, Purpose},
    rows::scope::Moment,
};
use host_job_unit::{Backend, Bounds, Cause, End, Error, Observation, Plan, Request};
use std::{
    cell::{Cell, OnceCell, RefCell},
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use tempfile::TempDir;
const KEYS: Purpose = Purpose::new("test.host.job.unit");
/// The pinned entry: it leaves a descendant that ignores TERM.
pub const ENTRY: &[u8] = b"#!/bin/sh\nsh -c 'trap \"\" TERM; while :; do sleep 1; done' &\n";
const INPUT: &[u8] = b"a pinned CPU input\n";
pub const NOW: Moment = Moment(1_797_000_000_000);
pub const MAXIMUM_MS: u64 = 10_000;
pub const GRACE_MS: u64 = 2_000;

/// A mirror, a scratch folder and a protected journal, disjoint, in one temporary folder.
pub struct Place {
    pub root: TempDir,
    pub mirror: PathBuf,
    pub scratch: PathBuf,
    pub journal: PathBuf,
}

pub fn place() -> Place {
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

pub fn key(n: u8) -> Id {
    Id::of(KEYS, &[&[n]])
}

pub fn request(place: &Place, n: u8) -> Request {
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

#[derive(Default)]
pub struct Host {
    fixed: Option<Result<Observation, Error>>,
    pub doubts: Cell<usize>,
    calls: RefCell<Vec<&'static str>>,
    pub plan: OnceCell<Plan>,
    pub recorder: OnceCell<PathBuf>,
    refuse: Option<&'static str>,
    clock: Cell<u64>,
    kill_after_term_ms: u64,
}

impl Host {
    pub fn new(kill_after_term_ms: u64) -> Host {
        Self {
            kill_after_term_ms,
            ..Self::default()
        }
    }

    pub fn says(answer: Result<Observation, Error>) -> Self {
        Self {
            fixed: Some(answer),
            ..Self::default()
        }
    }

    pub fn refusing(phase: &'static str) -> Host {
        Host {
            refuse: Some(phase),
            ..Host::new(GRACE_MS / 2)
        }
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.calls.borrow().clone()
    }

    pub fn observed(&self) -> usize {
        self.calls
            .borrow()
            .iter()
            .filter(|name| **name == "observe")
            .count()
    }

    pub fn release(plan: &Plan) -> Id {
        Id::of(KEYS, &[b"release", plan.unit.as_bytes()])
    }

    pub fn empty_at(&self, plan: &Plan) -> u64 {
        plan.term.0 + self.kill_after_term_ms
    }

    fn ran(&self) -> bool {
        self.calls.borrow().contains(&"exec")
    }

    /// Moves the host's clock; once the whole unit is empty, its recorder writes the evidence.
    pub fn advance(&self, plan: &Plan, to: u64) {
        self.clock.set(to);
        let recorder = self.recorder.get().expect("armed");
        let evidence = recorder.join(format!("{}.release", plan.unit));
        if self.ran() && to >= self.empty_at(plan) && !evidence.exists() {
            let facts = format!("{}\ncause cutoff\n", Host::release(plan).to_hex());
            fs::write(evidence, facts).unwrap();
        }
    }

    fn step(&self, name: &'static str, plan: &Plan, refusal: Error) -> Result<(), Error> {
        assert_eq!(self.plan.get_or_init(|| plan.clone()), plan, "{name}");
        self.calls.borrow_mut().push(name);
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
        self.recorder.set(recorder.to_path_buf()).unwrap();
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
        self.step("observe", plan, Error::Unknown)?;
        if let Some(fixed) = &self.fixed {
            return fixed.clone();
        }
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

    fn stop(&self, plan: &Plan) -> Result<(), Error> {
        self.step("stop", plan, Error::Unknown)
    }

    fn disarm(&self, plan: &Plan) -> Result<(), Error> {
        self.step("disarm", plan, Error::Unknown)?;
        let left = self.doubts.get();
        self.doubts.set(left.saturating_sub(1));
        if left == 0 {
            Ok(())
        } else {
            Err(Error::Unknown)
        }
    }
}
