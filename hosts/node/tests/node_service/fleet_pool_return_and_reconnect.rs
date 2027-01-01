use core_base::fingerprint::file_hash;
use host_node::pool_io::*;
use std::collections::BTreeMap;

#[derive(Default)]
struct Shown {
    status: Status,
    starts: usize,
    attached: Vec<(u64, u64)>,
    replaced: usize,
}

/// Every effect fails: an outcome the worker cannot see is never asked for twice.
impl Runtime for Shown {
    fn status(&mut self, _booking: &str) -> Status {
        self.status
    }
    fn start(&mut self, _booking: &str) -> Result<(), PortError> {
        self.starts += 1;
        Err(PortError)
    }
    fn attach(&mut self, _booking: &str, out: u64, err: u64) -> Result<(), PortError> {
        self.attached.push((out, err));
        Err(PortError)
    }
    fn replace_dispatcher(&mut self, _booking: &str) -> Result<(), PortError> {
        self.replaced += 1;
        Err(PortError)
    }
}

#[test]
fn worker_reconnects() {
    use Device::{CpuOnly, Gpu};
    use Mode::{Direct, Held};
    use Turn::*;
    let up = Status {
        card: Card::Present,
        ready: true,
        gpu: true,
        ..Default::default()
    };
    let gone = Status {
        card: Card::Gone,
        ready: false,
        ..up
    };
    let lost = Status {
        ready: true,
        ..gone
    };
    let uncertain = Status {
        card: Card::Uncertain,
        ..up
    };
    let cpu = Status { gpu: false, ..up };
    let well = Status { stream: true, ..up };
    let silent = Status {
        heartbeat: Some(10),
        ..well
    };
    let end = |code| Status {
        end: Some(code),
        ..up
    };

    let direct = (Direct, Gpu);
    let held = (Held, Gpu);
    let check =
        |(mode, device), turns: &[(u64, Status, Turn)], effects: (usize, &[u64], usize, u64)| {
            let (starts, offsets, replaced, used) = effects;
            let mut booking = Booking::new("b", mode, device, 0);
            let mut runtime = Shown::default();
            let replay = (999, well, turns.last().unwrap().2);
            for &(now, status, expected) in turns.iter().chain([&replay]) {
                runtime.status = Status {
                    heartbeat: status.heartbeat.or(Some(now)),
                    ..status
                };
                booking.received(now, 500);
                booking.received(1, 1);
                assert_eq!(
                    recover(&mut booking, &Settings::default(), now, &mut runtime),
                    expected,
                    "{mode:?}, {device:?} at {now}"
                );
            }
            assert_eq!(runtime.starts, starts);
            assert_eq!(
                runtime.attached,
                offsets.iter().map(|&n| (n, 500)).collect::<Vec<_>>()
            );
            assert_eq!(runtime.replaced, replaced);
            assert_eq!(booking.usage_s(), used);
        };
    let none = Status::default();
    let waiting = [
        (0, none, Waiting),
        (180, gone, Waiting),
        (181, gone, Requeue),
    ];
    check(direct, &waiting, (0, &[], 0, 0));
    check(direct, &[(0, cpu, NoGpu)], (0, &[], 0, 0));
    let no_gpu = [
        (5, cpu, Running),
        (35, well, Running),
        (45, end(0), Ended(0)),
    ];
    check((Direct, CpuOnly), &no_gpu, (1, &[], 0, 40));
    let reconnect = [
        (0, up, Running),
        (10, up, Running),
        (20, uncertain, Running),
        (25, well, Running),
        (30, up, Running),
        (40, up, RunnerError),
    ];
    check(direct, &reconnect, (1, &[10, 20, 30], 0, 40));
    let dispatch = [
        (0, up, Running),
        (10, up, Running),
        (20, up, Running),
        (30, up, Running),
        (40, up, Running),
        (60, end(7), Ended(7)),
    ];
    check(held, &dispatch, (1, &[10, 20, 30, 40], 1, 60));
    check(held, &[(0, up, Running), (20, lost, Lost)], (1, &[], 0, 20));
    let stale = [
        (0, up, Running),
        (40, well, Running),
        (100, silent, Running),
        (340, silent, Running),
        (341, silent, RunnerError),
    ];
    check(direct, &stale, (1, &[], 0, 341));

    // Usage follows the job. Silence starts with the worker that took it up.
    let (started, resumed) = (1_000, 5_000);
    let settings = Settings::default();
    let last = resumed + settings.heartbeat_silence_s;
    let mut booking = Booking::resumed("b", Direct, Gpu, started, resumed);
    let mut worker = Shown::default();
    for (now, stream, turn) in [
        (resumed, false, Running),
        (last, true, Running),
        (last + 1, true, RunnerError),
    ] {
        worker.status = Status { stream, ..none };
        let result = recover(&mut booking, &settings, now, &mut worker);
        assert_eq!(
            (result, booking.usage_s(), worker.starts),
            (turn, now - started, 0),
            "{now}"
        );
    }
}

#[derive(Default)]
struct Parts {
    bytes: BTreeMap<String, Vec<u8>>,
    reads: Vec<String>,
}

impl Bytes for Parts {
    fn read(&mut self, part: &str) -> Result<Vec<u8>, PortError> {
        self.reads.push(part.into());
        self.bytes.get(part).cloned().ok_or(PortError)
    }
}

#[derive(Default)]
struct Home {
    written: Vec<String>,
    quota: u64,
}

impl Storage for Home {
    fn room(&self, _: &str) -> Room {
        Room {
            quota: self.quota,
            free: 220,
        }
    }
    fn write(&mut self, to: &str, name: &str, bytes: &[u8]) -> Result<(), PortError> {
        if name == "unwritable" {
            return Err(PortError);
        }
        assert!(bytes.iter().all(|&byte| byte == b'x'));
        self.written.push(format!("{to}/{name}"));
        Ok(())
    }
}

#[derive(Default)]
struct Files {
    parts: Parts,
    home: Home,
}

impl Files {
    fn member(&mut self, name: &str, len: usize) -> Member {
        let bytes = vec![b'x'; len];
        let hash = file_hash(&bytes);
        let part = format!("part of {name}");
        self.parts.bytes.insert(part.clone(), bytes);
        Member {
            part,
            name: name.into(),
            len: len as u64,
            hash,
            link: None,
        }
    }

    fn come_home(&mut self, members: &[Member]) -> Result<Receipt, Refusal> {
        let settings = Settings {
            small_bytes: 64,
            ..Default::default()
        };
        return_files("run", members, &settings, &mut self.parts, &mut self.home)
    }
}

#[test]
fn partial_return_names_remainder() {
    let mut files = Files::default();
    files.home.quota = 300;
    let members = [
        ("big", 120),
        ("a", 50),
        ("other", 90),
        ("b", 64),
        ("unwritable", 5),
        ("lost", 7),
    ]
    .map(|(name, len)| files.member(name, len));
    files.parts.bytes.remove("part of lost");
    let receipt = files.come_home(&members).unwrap();
    assert_eq!((receipt.home, receipt.complete), (204, false));

    let mut kept = receipt.retained;
    kept.sort();
    assert_eq!(
        kept,
        [
            ("part of big".into(), 120),
            ("part of lost".into(), 7),
            ("part of unwritable".into(), 5)
        ]
    );
    assert_eq!(files.home.written, ["run/a", "run/b", "run/other"]);
    assert!(!files.parts.reads.iter().any(|name| name == "part of big"));
    for (quota, returned) in [(49, 0), (50, 50)] {
        files.home.quota = quota;
        let receipt = files.come_home(&members[1..2]).unwrap();
        assert_eq!((receipt.home, receipt.complete), (returned, returned == 50));
    }

    let mut files = Files::default();
    files.home.quota = 300;
    let good = files.member(&"€".repeat(85), 4);
    let at_limit = files.come_home(std::slice::from_ref(&good)).unwrap();
    assert!(at_limit.complete);
    files.parts.reads.clear();
    files.home.written.clear();
    let long = "x".repeat(256);
    for name in [
        "",
        "/etc/passwd",
        "dir/",
        "a//b",
        "a\\b",
        "a\0b",
        ".",
        "a/./b",
        "../escape",
        "a/../b",
        &long,
        &good.name,
    ] {
        let bad = files.member(name, 4);
        assert_eq!(
            files.come_home(&[good.clone(), bad]),
            Err(Refusal::Name(name.to_owned()))
        );
    }

    let mut link = files.member("link", 4);
    link.link = Some("../outside".into());
    assert_eq!(
        files.come_home(&[good.clone(), link]),
        Err(Refusal::Link("link".into()))
    );
    assert!(files.parts.reads.is_empty());

    let mut short = files.member("short", 4);
    short.len = 5;
    let mut other = files.member("other", 4);
    other.hash = file_hash(b"other");
    for (bad, expected) in [
        (short, Refusal::Length("short".into())),
        (other, Refusal::Hash("other".into())),
    ] {
        assert_eq!(files.come_home(&[good.clone(), bad]), Err(expected));
    }
    assert!(files.home.written.is_empty());
}
