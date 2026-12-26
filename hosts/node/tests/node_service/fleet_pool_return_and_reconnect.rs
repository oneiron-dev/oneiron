//! What the pool's worker does with a runtime that comes, drops its stream, falls silent or ends, and which files of a
//! finished one come home.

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

/// What the runtime shows at `now`, by a word of the table below.
fn shown(word: &str, now: u64) -> Status {
    let card = match word {
        "gone" | "lost" => Card::Gone,
        "none" | "uncertain" => Card::Uncertain,
        _ => Card::Present,
    };
    Status {
        card,
        ready: !matches!(word, "none" | "gone"),
        gpu: !matches!(word, "none" | "no-gpu"),
        stream: matches!(word, "well" | "silent"),
        heartbeat: Some(if word == "silent" { 10 } else { now }),
        end: word.strip_prefix("end").map(|code| code.parse().unwrap()),
    }
}

/// A runtime starts once, when its card is ready; a broken stream is attached again a bounded number of times from where
/// each output stood; a settled booking keeps its end, and only the time after the start is used.
#[test]
fn worker_reconnects() {
    let (direct, held, gpu, cpu) = (Mode::Direct, Mode::Held, Device::Gpu, Device::CpuOnly);
    // The turns (when, what is shown, what is answered); then the starts, the attachments, the replaced dispatchers and
    // the seconds used.
    let cases = [
        // Not ready for longer than the bound: another one is asked for.
        (
            direct,
            gpu,
            "0 none Waiting, 180 gone Waiting, 181 gone Requeue",
            (0, 0, 0, 0),
        ),
        (direct, gpu, "0 no-gpu NoGpu", (0, 0, 0, 0)),
        (
            direct,
            cpu,
            "5 no-gpu Running, 35 well Running, 45 end0 Ended(0)",
            (1, 0, 0, 40),
        ),
        // Three attachments of a direct stream, and a healthy turn between them does not count anew.
        (
            direct,
            gpu,
            "0 up Running, 10 up Running, 20 uncertain Running, 25 well Running, 30 up Running, 40 up RunnerError",
            (1, 3, 0, 40),
        ),
        // Four of a held one; its dispatcher is replaced after its end alone.
        (
            held,
            gpu,
            "0 up Running, 10 up Running, 20 up Running, 30 up Running, 40 up Running, 60 end7 Ended(7)",
            (1, 4, 1, 60),
        ),
        (held, gpu, "0 up Running, 20 lost Lost", (1, 0, 0, 20)),
        // An older heartbeat takes nothing back; a longer silence is the runner's fault.
        (
            direct,
            gpu,
            "0 up Running, 40 well Running, 100 silent Running, 340 silent Running, 341 silent RunnerError",
            (1, 0, 0, 341),
        ),
    ];
    for (mode, device, turns, did) in cases {
        let mut booking = Booking::new("b", mode, device, 0);
        let mut runtime = Shown::default();
        let mut last = "";
        // The last turn once more: a settled booking asks nothing and keeps its answer.
        for turn in turns.split(", ").chain(["999 well "]) {
            let [now, word, answer] = turn.splitn(3, ' ').collect::<Vec<_>>().try_into().unwrap();
            let now = now.parse().unwrap();
            runtime.status = shown(word, now);
            booking.received(now, 500);
            booking.received(1, 1);
            last = if answer.is_empty() { last } else { answer };
            let turn = recover(&mut booking, &Settings::default(), now, &mut runtime);
            assert_eq!(format!("{turn:?}"), last, "{turns}: {now}");
        }
        let attached = &runtime.attached;
        assert!(attached.iter().all(|(out, err)| *out > 1 && *err == 500));
        assert_eq!(
            (
                runtime.starts,
                attached.len(),
                runtime.replaced,
                booking.usage_s()
            ),
            did
        );
    }
}

#[derive(Default)]
struct Files {
    parts: BTreeMap<String, Vec<u8>>,
    reads: Vec<String>,
    written: Vec<String>,
    room: u64,
}

struct Parts<'a>(&'a BTreeMap<String, Vec<u8>>, &'a mut Vec<String>);

struct Home<'a>(&'a mut Vec<String>, Room);

impl Bytes for Parts<'_> {
    fn read(&mut self, part: &str) -> Result<Vec<u8>, PortError> {
        self.1.push(part.to_owned());
        self.0.get(part).cloned().ok_or(PortError)
    }
}

impl Storage for Home<'_> {
    fn room(&self, _to: &str) -> Room {
        self.1
    }
    fn write(&mut self, to: &str, name: &str, _bytes: &[u8]) -> Result<(), PortError> {
        if name == "unwritable" {
            return Err(PortError);
        }
        self.0.push(format!("{to}/{name}"));
        Ok(())
    }
}

impl Files {
    fn member(&mut self, name: &str, len: usize) -> Member {
        let data = vec![b'x'; len];
        let member = Member {
            part: format!("part of {name}"),
            name: name.into(),
            len: len as u64,
            hash: file_hash(&data),
            link: None,
        };
        self.parts.insert(member.part.clone(), data);
        member
    }

    fn come_home(&mut self, members: &[Member]) -> Result<Receipt, Refusal> {
        let settings = Settings {
            small_bytes: 64,
            ..Settings::default()
        };
        let mut home = Home(
            &mut self.written,
            Room {
                quota: self.room,
                free: 220,
            },
        );
        return_files(
            "run",
            members,
            &settings,
            &mut Parts(&self.parts, &mut self.reads),
            &mut home,
        )
    }
}

/// Small files come first, as many as the room takes; what stays is named and never read. A name that could leave the
/// folder, a link, a wrong length or hash stops everything before the first write.
#[test]
fn partial_return_names_remainder() {
    let mut files = Files {
        room: 300,
        ..Files::default()
    };
    let members = [
        ("big", 120),
        ("a", 50),
        ("other", 90),
        ("b", 64),
        ("unwritable", 5),
        ("lost", 7),
    ]
    .map(|(name, len)| files.member(name, len));
    files.parts.remove("part of lost");
    let receipt = files.come_home(&members).unwrap();
    assert_eq!((receipt.home, receipt.complete), (204, false));
    let mut kept: Vec<_> = receipt
        .retained
        .iter()
        .map(|(part, len)| (part.as_str(), *len))
        .collect();
    kept.sort();
    assert_eq!(
        kept,
        [
            ("part of big", 120),
            ("part of lost", 7),
            ("part of unwritable", 5)
        ]
    );
    assert_eq!(files.written, ["run/a", "run/b", "run/other"]);
    assert!(!files.reads.contains(&"part of big".to_owned()));
    files.room = 49;
    assert_eq!(files.come_home(&members[1..2]).unwrap().home, 0);
    files.room = 50;
    assert!(files.come_home(&members[1..2]).unwrap().complete);

    let mut files = Files {
        room: 300,
        ..Files::default()
    };
    let good = files.member(&"\u{20ac}".repeat(85), 4);
    assert!(
        files
            .come_home(std::slice::from_ref(&good))
            .unwrap()
            .complete
    );
    (files.reads, files.written) = Default::default();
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
    let link = Member {
        link: Some("../outside".into()),
        ..files.member("link", 4)
    };
    assert_eq!(
        files.come_home(&[good.clone(), link]),
        Err(Refusal::Link("link".into()))
    );
    assert!(files.reads.is_empty());
    let short = Member {
        len: 5,
        ..files.member("short", 4)
    };
    assert_eq!(
        files.come_home(&[good.clone(), short]),
        Err(Refusal::Length("short".into()))
    );
    let other = Member {
        hash: file_hash(b"other"),
        ..files.member("other", 4)
    };
    assert_eq!(
        files.come_home(&[good, other]),
        Err(Refusal::Hash("other".into()))
    );
    assert!(files.written.is_empty());
}
