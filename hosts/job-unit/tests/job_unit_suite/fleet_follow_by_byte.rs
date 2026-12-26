//! A controlled host supplies the only end. The reader's clock and access are checked together.

use core_pack_api::base::{Id, Purpose};
use core_pack_api::{ContentHash, rows::scope::Moment};
use host_job_unit::tail::{Access, Chunk, Settings, TailReply, capture, read};
use host_job_unit::{Backend, Bounds, Cause, End, Error, JobControl, Observation, Plan, Request};
use std::fs;
use std::path::Path;

fn key(n: u8) -> Id {
    Id::of(Purpose::new("test.job.tail"), &[&[n]])
}

fn access() -> Access {
    Access {
        job: key(1),
        attempt: key(2),
        grant: key(3),
    }
}

fn chunk(bytes: &[u8], next: u64, gap: Option<(u64, u64)>) -> Chunk {
    Chunk {
        bytes: bytes.to_vec(),
        next,
        gap,
    }
}

fn immediate(control: &JobControl, offsets: [u64; 2], now: u64) -> TailReply {
    read(control, access().attempt, offsets, 1_000, |delay| {
        assert_eq!(delay, 0);
        (Moment(now), Some(access()))
    })
    .unwrap()
}

#[test]
fn resume_each_stream() {
    let root = tempfile::tempdir().unwrap();
    let control = JobControl::open(root.path()).unwrap();
    let a = access();
    let settings = Settings {
        wait_ms: 125,
        ..Settings::default()
    };
    assert_eq!(settings.head + settings.tail, 64 << 20);
    assert_eq!(immediate(&control, [0, 0], 0), TailReply::Unavailable);
    capture(&control, a, settings, [b"", b""], None).unwrap();
    for wait in [0, 7, 500] {
        let mut steps = Vec::new();
        let answer = read(&control, a.attempt, [0, 0], wait, |delay| {
            steps.push(delay);
            (Moment(steps.iter().sum()), Some(a))
        })
        .unwrap();
        assert_eq!(steps[0], 0);
        assert!(steps[1..].iter().all(|&d| d > 0));
        assert_eq!(steps.iter().sum::<u64>(), wait.min(settings.wait_ms));
        assert_eq!(answer, TailReply::TimedOut([0, 0]));
    }

    capture(&control, a, settings, [b"\xff\0\xe2\x82", b"e\0\xfe"], None).unwrap();
    drop(control);
    let control = JobControl::open(root.path()).unwrap();
    for current in [
        Some(Access { job: key(4), ..a }),
        Some(Access {
            attempt: key(4),
            ..a
        }),
        Some(Access { grant: key(4), ..a }),
        None,
    ] {
        assert_eq!(
            read(&control, a.attempt, [0, 0], 0, |_| (Moment(1), current)),
            Ok(TailReply::Denied)
        );
    }
    assert_eq!(
        immediate(&control, [0, 0], 1),
        TailReply::Data {
            stdout: chunk(b"\xff\0\xe2\x82", 4, None),
            stderr: chunk(b"e\0\xfe", 3, None),
            end: None,
        }
    );
    let denied = read(&control, a.attempt, [4, 3], 100, |delay| {
        if delay == 0 {
            return (Moment(1), Some(a));
        }
        // Revocation races the arrival of new bytes at a different control.
        let writer = JobControl::open(root.path()).unwrap();
        capture(&writer, a, settings, [b"\xac!", b"\0"], None).unwrap();
        (Moment(1 + delay), None)
    });
    assert_eq!(denied, Ok(TailReply::Denied));
    drop(control);
    let control = JobControl::open(root.path()).unwrap();
    assert_eq!(
        immediate(&control, [4, 1], 200),
        TailReply::Data {
            stdout: chunk(b"\xac!", 6, None),
            stderr: chunk(b"\0\xfe\0", 4, None),
            end: None,
        }
    );
    assert_eq!(
        immediate(&control, [2, 4], 200),
        TailReply::Data {
            stdout: chunk(b"\xe2\x82\xac!", 6, None),
            stderr: chunk(b"", 4, None),
            end: None,
        }
    );
    assert_eq!(
        read(&control, a.attempt, [6, 4], 10, |d| (
            Moment(200 + d),
            Some(a)
        )),
        Ok(TailReply::TimedOut([6, 4]))
    );
}

struct Host;

impl Backend for Host {
    fn isolate(&self, _: &Plan) -> Result<(), Error> {
        Ok(())
    }
    fn arm(&self, _: &Plan, _: &Path) -> Result<(), Error> {
        Ok(())
    }
    fn exec(&self, _: &Plan) -> Result<(), Error> {
        Ok(())
    }
    fn observe(&self, plan: &Plan) -> Result<Observation, Error> {
        Ok(Observation::Empty(End {
            key: plan.request.key,
            unit: plan.unit.clone(),
            start: plan.start,
            empty: Moment(plan.start.0 + 10),
            cause: Cause::Exited,
            exit: Some(0),
            release: key(5),
        }))
    }
    fn stop(&self, _: &Plan) -> Result<(), Error> {
        Ok(())
    }
}

fn request(root: &Path) -> Request {
    let mirror = root.join("mirror");
    fs::create_dir(&mirror).unwrap();
    fs::write(mirror.join("entry"), b"job").unwrap();
    Request {
        key: access().attempt,
        mirror,
        entry: "entry".into(),
        pin: ContentHash::of(b"job"),
        args: vec![],
        inputs: vec![],
        scratch: root.join("scratch"),
        outputs: vec![],
        account: "oneiron-job".into(),
        bounds: Bounds {
            memory_bytes: 64 << 20,
            tasks: 4,
            disk_bytes: 1 << 20,
            device: None,
            maximum_ms: 1_000,
            grace_ms: 100,
        },
    }
}

#[test]
fn gap_and_explicit_end() {
    let root = tempfile::tempdir().unwrap();
    let journal = root.path().join("journal");
    let control = JobControl::open(&journal).unwrap();
    control
        .launch(&request(root.path()), Moment(0), &Host)
        .unwrap();
    let a = access();
    let settings = Settings {
        head: 4,
        tail: 3,
        wait_ms: 100,
        retain_ms: 40,
    };
    assert_eq!(immediate(&control, [0, 0], 0), TailReply::Unavailable);
    capture(&control, a, settings, [b"0123456", b"ab"], None).unwrap();
    capture(&control, a, settings, [b"789ABC", b"cdefghij"], None).unwrap();
    assert_eq!(
        immediate(&control, [0, 2], 1),
        TailReply::Data {
            stdout: chunk(b"0123ABC", 13, Some((4, 10))),
            stderr: chunk(b"cdhij", 10, Some((4, 7))),
            end: None,
        }
    );
    for start in 4..10 {
        assert_eq!(
            immediate(&control, [start, 7], 2),
            TailReply::Data {
                stdout: chunk(b"ABC", 13, Some((start, 10))),
                stderr: chunk(b"hij", 10, None),
                end: None,
            }
        );
    }
    drop(control);
    let control = JobControl::open(&journal).unwrap();
    capture(&control, a, settings, [b"DE", b"k"], None).unwrap();
    let end = control.collect(a.attempt, &Host).unwrap().unwrap();
    assert_eq!(
        immediate(&control, [10, 8], 11),
        TailReply::Data {
            stdout: chunk(b"CDE", 15, Some((10, 12))),
            stderr: chunk(b"ijk", 11, None),
            end: Some(end.clone()),
        }
    );
    capture(&control, a, settings, [b"", b""], Some(Moment(20))).unwrap();
    drop(control);
    let control = JobControl::open(&journal).unwrap();
    assert_eq!(
        immediate(&control, [13, 9], 21),
        TailReply::Data {
            stdout: chunk(b"DE", 15, None),
            stderr: chunk(b"jk", 11, None),
            end: Some(end.clone()),
        }
    );
    assert_eq!(
        immediate(&control, [15, 11], 59),
        TailReply::Data {
            stdout: chunk(b"", 15, None),
            stderr: chunk(b"", 11, None),
            end: Some(end),
        }
    );
    assert_eq!(immediate(&control, [0, 0], 60), TailReply::HistoryLost);
}
