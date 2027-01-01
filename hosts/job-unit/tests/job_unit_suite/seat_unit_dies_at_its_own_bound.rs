//! Public CPU contract. The disposable Linux host has a separate qualification program.
use super::support::*;
use core_pack_api::{ContentHash, rows::scope::Moment};
use host_job_unit::{Bounds, Cause, End, Error, JobControl, Observation, Request};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    time::SystemTime,
};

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

fn refused(control: &JobControl, req: &Request, change: impl FnOnce(&mut Request), error: Error) {
    let mut changed = req.clone();
    change(&mut changed);
    assert_eq!(control.plan(&changed, NOW), Err(error), "{changed:?}");
}

fn rejected_plans(control: &JobControl, req: &Request, place: &Place) {
    let bad_bounds: &[fn(&mut Bounds)] = &[
        |b| b.memory_bytes = 0,
        |b| b.tasks = 0,
        |b| b.disk_bytes = 0,
        |b| b.grace_ms = 0,
        |b| b.grace_ms = MAXIMUM_MS,
        |b| b.maximum_ms = 0,
    ];
    for change in bad_bounds {
        refused(control, req, |r| change(&mut r.bounds), Error::Bounds);
    }
    for name in ["", "/etc/passwd", "/dev/../etc"] {
        refused(
            control,
            req,
            |r| r.bounds.device = Some(name.into()),
            Error::Bounds,
        );
    }
    let last = u64::MAX - MAXIMUM_MS;
    assert_eq!(
        control.plan(req, Moment(last)).unwrap().deadline,
        Moment(u64::MAX)
    );
    assert_eq!(control.plan(req, Moment(last + 1)), Err(Error::Bounds));

    for entry in [
        place.mirror.join("bin/job"),
        "bin/../bin/job".into(),
        "./bin/job".into(),
        "bin".into(),
        "bin/missing".into(),
    ] {
        refused(control, req, |r| r.entry = entry, Error::Path);
    }
    for path in ["../mirror/input.txt", "bin/job"] {
        refused(control, req, |r| r.inputs[0].0 = path.into(), Error::Path);
    }
    refused(
        control,
        req,
        |r| r.inputs.push(r.inputs[0].clone()),
        Error::Path,
    );
    refused(control, req, |r| r.mirror = "mirror".into(), Error::Path);
    for scratch in [
        req.mirror.join("scratch"),
        place.journal.clone(),
        place.root.path().to_owned(),
    ] {
        refused(control, req, |r| r.scratch = scratch, Error::Path);
    }
    for output in ["../escape", "/tmp/escape"] {
        refused(
            control,
            req,
            |r| r.outputs = vec![output.into()],
            Error::Path,
        );
    }

    symlink(place.mirror.join("bin/job"), place.mirror.join("job-link")).unwrap();
    refused(control, req, |r| r.entry = "job-link".into(), Error::Path);
    let alias = place.root.path().join("alias");
    symlink(&place.journal, &alias).unwrap();
    refused(control, req, |r| r.scratch = alias, Error::Path);
    fs::create_dir(&req.scratch).unwrap();
    symlink(&place.journal, req.scratch.join("out")).unwrap();
    refused(control, req, |_| {}, Error::Path);
    fs::remove_file(req.scratch.join("out")).unwrap();

    refused(
        control,
        req,
        |r| r.pin = ContentHash::of(b"another entry"),
        Error::Pin,
    );
    refused(
        control,
        req,
        |r| r.inputs[0].1 = ContentHash::of(b"another input"),
        Error::Pin,
    );
    for account in ["", "root", "Job Account", "1job"] {
        refused(control, req, |r| r.account = account.into(), Error::Account);
    }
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
    assert_eq!(control.plan(&req, NOW), Ok(plan));
    let mut device = req.clone();
    for name in ["/dev/accel0", "card-1"] {
        device.bounds.device = Some(name.to_string());
        assert_eq!(control.plan(&device, NOW).unwrap().request, device);
    }

    rejected_plans(&control, &req, &place);
    assert_eq!(control.plan(&req, NOW).unwrap().request, req);
    assert_eq!(files(&place.journal, ""), 0);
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
    assert_eq!(host.plan.get(), Some(&plan));
    let journal = place.journal.canonicalize().unwrap();
    assert_eq!(host.recorder.get(), Some(&journal));
    assert!(!plan.request.args.iter().any(|arg| arg.contains("journal")));

    let claimed = |req: &Request| {
        let retry = Host::default();
        assert_eq!(control.launch(req, NOW, &retry), Err(Error::Exists));
        assert!(retry.names().is_empty(), "a claimed key reaches no host");
    };
    claimed(&req);
    let phases = ["isolate", "arm", "exec"];
    for (index, error) in [Error::Isolation, Error::Arm, Error::Io]
        .into_iter()
        .enumerate()
    {
        let phase = phases[index];
        let n = 3 + index as u8;
        let req = request(&place, n);
        let host = Host::refusing(phase);
        assert_eq!(control.launch(&req, NOW, &host), Err(error), "{phase}");
        assert_eq!(host.names(), phases[..=index]);
        claimed(&req);
        let uncertain = Host::says(Ok(Observation::Unknown));
        assert_eq!(control.collect(req.key, &uncertain), Err(Error::Unknown));
        assert_eq!(control.end(req.key), Ok(None));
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
    assert_eq!(control.launch(&req, NOW, &host).unwrap().request, req);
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

    assert_eq!(control.collect(key(99), &host), Err(Error::Unknown));
    let req = request(&place, 8);
    let plan = control.launch(&req, NOW, &Host::default()).unwrap();

    for (observed, expected) in [
        (Ok(Observation::Live), Ok(None)),
        (Ok(Observation::Unknown), Err(Error::Unknown)),
        (Err(Error::Io), Err(Error::Unknown)),
    ] {
        assert_eq!(control.collect(req.key, &Host::says(observed)), expected);
        assert_eq!(control.end(req.key), Ok(None));
    }
    let honest = End {
        key: req.key,
        unit: plan.unit.clone(),
        start: plan.start,
        empty: Moment(plan.term.0 + 10),
        cause: Cause::Cutoff,
        exit: None,
        release: Host::release(&plan),
    };
    let says = |end: &End| Host::says(Ok(Observation::Empty(end.clone())));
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
    let plan = control.launch(&req, NOW, &Host::default()).unwrap();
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
    let other = End {
        cause: Cause::Exited,
        exit: Some(0),
        ..end.clone()
    };
    let kept = Ok(Some(end));
    let replay = |journal: &JobControl, backend: &Host| {
        let before = backend.observed();
        assert_eq!(journal.end(req.key), kept);
        assert_eq!(journal.collect(req.key, backend), kept);
        assert_eq!(
            backend.observed(),
            before,
            "a final end is never probed again"
        );
    };
    replay(&control, &host);
    replay(&control, &Host::says(Ok(Observation::Empty(other))));
    replay(&JobControl::open(&place.journal).unwrap(), &host);
    drop(control);

    let reopened = JobControl::open(&place.journal).unwrap();
    replay(&reopened, &Host::says(Err(Error::Io)));
    for suffix in [".end", ".claim", ".release"] {
        assert_eq!(files(&place.journal, suffix), 1, "{suffix}");
    }
    assert_eq!(
        listing(&place.journal).len(),
        3,
        "staging files left behind"
    );
    assert_eq!(reopened.end(key(11)), Ok(None));
    assert_eq!(reopened.launch(&req, NOW, &host), Err(Error::Exists));
    let fresh = place.root.path().join("fresh-journal");
    let opened = JobControl::open(&fresh).unwrap();
    assert_eq!(opened.end(req.key), Ok(None));
    let mode = fs::metadata(&fresh).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700, "a journal it makes is protected");
    let file = place.root.path().join("journal-file");
    let link = place.root.path().join("journal-link");
    fs::write(&file, b"").unwrap();
    symlink(&place.journal, &link).unwrap();
    for invalid in [file, link] {
        assert_eq!(JobControl::open(&invalid).err(), Some(Error::Path));
    }
}
