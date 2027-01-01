use super::support::{Host, key, place, request};
use core_pack_api::rows::scope::Moment;
use host_job_unit::tail::{Access, Chunk, Settings, TailReply, capture, read};
use host_job_unit::{Cause, End, JobControl, Observation};
fn access() -> Access {
    Access {
        job: key(1),
        attempt: key(2),
        grant: key(3),
    }
}

// Keep the complete streams in the model. For every cursor pair, test
// each byte independently against the head and tail retention rules.
fn history(
    control: &JobControl,
    now: u64,
    streams: [&[u8]; 2],
    settings: Settings,
    end: Option<&End>,
) {
    let chunk = |all: &[u8], at: usize| {
        let mut bytes = Vec::new();
        let mut gap = None;
        for (i, &byte) in all.iter().enumerate().skip(at) {
            if i < settings.head || i + settings.tail >= all.len() {
                bytes.push(byte);
            } else {
                gap.get_or_insert((i as u64, 0)).1 = (i + 1) as u64;
            }
        }
        Chunk {
            bytes,
            next: all.len().max(at) as u64,
            gap,
        }
    };
    let [out, err] = streams;
    for x in 0..=out.len() + 1 {
        for y in 0..=err.len() + 1 {
            if end.is_none() && x >= out.len() && y >= err.len() {
                continue;
            }
            let expected = TailReply::Data {
                stdout: chunk(out, x),
                stderr: chunk(err, y),
                end: end.cloned(),
            };
            let offsets = [x as u64, y as u64];
            assert_eq!(immediate(control, offsets, now), expected, "{offsets:?}");
        }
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
    history(&control, 1, [b"\xff\0\xe2\x82", b"e\0\xfe"], settings, None);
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
    history(
        &control,
        200,
        [b"\xff\0\xe2\x82\xac!", b"e\0\xfe\0"],
        settings,
        None,
    );
    assert_eq!(
        read(&control, a.attempt, [6, 4], 10, |d| (
            Moment(200 + d),
            Some(a)
        )),
        Ok(TailReply::TimedOut([6, 4]))
    );
}

#[test]
fn gap_and_explicit_end() {
    let p = place();
    let journal = &p.journal;
    let control = JobControl::open(journal).unwrap();
    let plan = control
        .launch(&request(&p, 2), Moment(0), &Host::default())
        .unwrap();
    let host = Host::says(Ok(Observation::Empty(End {
        key: plan.request.key,
        unit: plan.unit,
        start: plan.start,
        empty: Moment(10),
        cause: Cause::Exited,
        exit: Some(0),
        release: key(5),
    })));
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
    let full: [&[u8]; 2] = [b"0123456789ABCDE", b"abcdefghijk"];
    history(
        &control,
        1,
        [&full[0][..13], &full[1][..10]],
        settings,
        None,
    );
    drop(control);
    let control = JobControl::open(journal).unwrap();
    capture(&control, a, settings, [b"DE", b"k"], None).unwrap();
    let end = control.collect(a.attempt, &host).unwrap().unwrap();
    history(&control, 11, full, settings, Some(&end));
    for ack in [Some(Moment(20)), None, Some(Moment(21))] {
        capture(&control, a, settings, [b"", b""], ack).unwrap();
    }
    drop(control);
    let control = JobControl::open(journal).unwrap();
    for at in [21, 59] {
        history(&control, at, full, settings, Some(&end));
    }
    assert_eq!(immediate(&control, [0, 0], 60), TailReply::HistoryLost);
}
