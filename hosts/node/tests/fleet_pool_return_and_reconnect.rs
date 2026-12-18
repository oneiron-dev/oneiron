use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use core_base::fingerprint::file_hash;
use host_node::pool_io::{
    Booking, Bytes, Card, Device, Member, Mode, PortError, Receipt, Refusal, Room, Runtime,
    Settings, Status, Storage, Turn, recover, return_files,
};

#[derive(Default)]
struct FakeRuntime {
    statuses: VecDeque<Status>,
    fallback: Status,
    status_calls: Vec<String>,
    starts: Vec<String>,
    attaches: Vec<(String, u64, u64)>,
    replacements: Vec<String>,
    fail_start: bool,
    fail_attach: bool,
    fail_replace: bool,
}

impl FakeRuntime {
    fn with_statuses(statuses: impl IntoIterator<Item = Status>) -> Self {
        let queue: VecDeque<Status> = statuses.into_iter().collect();
        let fallback = queue.back().copied().unwrap_or_default();
        Self {
            statuses: queue,
            fallback,
            ..Self::default()
        }
    }

    fn total_calls(&self) -> usize {
        self.status_calls.len() + self.starts.len() + self.attaches.len() + self.replacements.len()
    }
}

impl Runtime for FakeRuntime {
    fn status(&mut self, booking: &str) -> Status {
        self.status_calls.push(booking.to_owned());
        self.statuses.pop_front().unwrap_or(self.fallback)
    }

    fn start(&mut self, booking: &str) -> Result<(), PortError> {
        self.starts.push(booking.to_owned());
        if self.fail_start {
            Err(PortError)
        } else {
            Ok(())
        }
    }

    fn attach(&mut self, booking: &str, out: u64, err: u64) -> Result<(), PortError> {
        self.attaches.push((booking.to_owned(), out, err));
        if self.fail_attach {
            Err(PortError)
        } else {
            Ok(())
        }
    }

    fn replace_dispatcher(&mut self, booking: &str) -> Result<(), PortError> {
        self.replacements.push(booking.to_owned());
        if self.fail_replace {
            Err(PortError)
        } else {
            Ok(())
        }
    }
}

#[derive(Default)]
struct FakeBytes {
    parts: BTreeMap<String, Vec<u8>>,
    fail_parts: BTreeSet<String>,
    reads: Vec<String>,
}

impl Bytes for FakeBytes {
    fn read(&mut self, part: &str) -> Result<Vec<u8>, PortError> {
        self.reads.push(part.to_owned());
        if self.fail_parts.contains(part) {
            return Err(PortError);
        }
        self.parts.get(part).cloned().ok_or(PortError)
    }
}

struct FakeStorage {
    room: Room,
    fail_names: BTreeSet<String>,
    writes: Vec<(String, String, Vec<u8>)>,
    room_queries: RefCell<Vec<String>>,
}

impl FakeStorage {
    fn new(quota: u64, free: u64) -> Self {
        Self {
            room: Room { quota, free },
            fail_names: BTreeSet::new(),
            writes: Vec::new(),
            room_queries: RefCell::new(Vec::new()),
        }
    }
}

impl Storage for FakeStorage {
    fn room(&self, to: &str) -> Room {
        self.room_queries.borrow_mut().push(to.to_owned());
        self.room
    }

    fn write(&mut self, to: &str, name: &str, bytes: &[u8]) -> Result<(), PortError> {
        if self.fail_names.contains(name) {
            return Err(PortError);
        }
        self.writes
            .push((to.to_owned(), name.to_owned(), bytes.to_vec()));
        Ok(())
    }
}

fn make_member(part: &str, name: &str, data: &[u8]) -> Member {
    Member {
        part: part.to_owned(),
        name: name.to_owned(),
        len: data.len() as u64,
        hash: file_hash(data),
        link: None,
    }
}

fn assert_settled_no_effects(
    booking: &mut Booking,
    settings: &Settings,
    now: u64,
    expected: Turn,
    expected_usage: u64,
) {
    let mut probe = FakeRuntime::with_statuses([Status {
        card: Card::Present,
        ready: true,
        gpu: true,
        stream: true,
        heartbeat: Some(now),
        end: Some(99),
    }]);
    let dyn_rt: &mut dyn Runtime = &mut probe;
    assert_eq!(recover(booking, settings, now, dyn_rt), expected);
    assert_eq!(probe.total_calls(), 0);
    assert_eq!(booking.usage_s(), expected_usage);
}

#[test]
fn worker_reconnects() {
    let settings = Settings::default();
    assert_eq!(
        settings,
        Settings {
            direct_reattach: 3,
            held_recoveries: 4,
            heartbeat_silence_s: 300,
            readiness_s: 180,
            replacement_s: 300,
            small_bytes: 1 << 20,
        }
    );
    assert_eq!(Card::default(), Card::Uncertain);
    assert_eq!(
        Status::default(),
        Status {
            card: Card::Uncertain,
            ready: false,
            gpu: false,
            stream: false,
            heartbeat: None,
            end: None,
        }
    );

    // 1. Readiness wait and requeue: never Lost before start, zero usage.
    {
        let mut booking = Booking::new("b-ready", Mode::Direct, Device::Gpu, 100);
        let mut rt = FakeRuntime::with_statuses([
            Status {
                card: Card::Uncertain,
                ready: false,
                ..Status::default()
            },
            Status {
                card: Card::Gone,
                ready: false,
                ..Status::default()
            },
            Status {
                card: Card::Gone,
                ready: false,
                ..Status::default()
            },
        ]);
        assert_eq!(
            recover(&mut booking, &settings, 100, &mut rt),
            Turn::Waiting
        );
        assert_eq!(booking.usage_s(), 0);
        // Exact boundary (280 - 100 == 180) still waits, even if Card::Gone.
        assert_eq!(
            recover(&mut booking, &settings, 280, &mut rt),
            Turn::Waiting
        );
        assert_eq!(booking.usage_s(), 0);
        // Past readiness_s (281 - 100 == 181 > 180) settles Requeue, never Lost.
        assert_eq!(
            recover(&mut booking, &settings, 281, &mut rt),
            Turn::Requeue
        );
        assert_eq!(rt.starts.len(), 0);
        assert_eq!(booking.usage_s(), 0);
        assert_settled_no_effects(&mut booking, &settings, 500, Turn::Requeue, 0);
    }

    // 2. GPU visibility guard settles NoGpu without starting; zero usage.
    {
        let mut booking = Booking::new("b-nogpu", Mode::Direct, Device::Gpu, 50);
        let mut rt = FakeRuntime::with_statuses([Status {
            card: Card::Present,
            ready: true,
            gpu: false,
            ..Status::default()
        }]);
        assert_eq!(recover(&mut booking, &settings, 60, &mut rt), Turn::NoGpu);
        assert!(rt.starts.is_empty());
        assert_eq!(booking.usage_s(), 0);
        assert_settled_no_effects(&mut booking, &settings, 90, Turn::NoGpu, 0);
    }

    // 3. CPU-only starts without GPU and finishes Direct without replacing dispatcher.
    {
        let mut booking = Booking::new("b-cpu", Mode::Direct, Device::CpuOnly, 10);
        let mut rt = FakeRuntime::with_statuses([
            Status {
                card: Card::Present,
                ready: true,
                gpu: false,
                ..Status::default()
            },
            Status {
                card: Card::Present,
                ready: true,
                gpu: false,
                stream: true,
                heartbeat: Some(25),
                end: None,
            },
            Status {
                card: Card::Present,
                ready: true,
                gpu: false,
                stream: false,
                heartbeat: Some(30),
                end: Some(0),
            },
        ]);
        assert_eq!(recover(&mut booking, &settings, 20, &mut rt), Turn::Running);
        assert_eq!(rt.starts, vec!["b-cpu"]);
        assert_eq!(booking.usage_s(), 0);
        assert_eq!(recover(&mut booking, &settings, 35, &mut rt), Turn::Running);
        assert_eq!(booking.usage_s(), 15);
        assert_eq!(
            recover(&mut booking, &settings, 45, &mut rt),
            Turn::Ended(0)
        );
        assert_eq!(booking.usage_s(), 25);
        assert_eq!(rt.starts.len(), 1);
        assert!(rt.replacements.is_empty());
        assert_settled_no_effects(&mut booking, &settings, 100, Turn::Ended(0), 25);
    }

    // 4. Single-start invariant: unacknowledged Err(PortError) AND cloned Booking never repeat start.
    {
        let mut booking = Booking::new("b-once", Mode::Direct, Device::Gpu, 10);
        let mut rt = FakeRuntime::with_statuses([
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                ..Status::default()
            },
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: true,
                heartbeat: Some(20),
                end: None,
            },
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: true,
                heartbeat: Some(25),
                end: None,
            },
        ]);
        rt.fail_start = true;
        assert_eq!(recover(&mut booking, &settings, 10, &mut rt), Turn::Running);
        assert_eq!(rt.starts, vec!["b-once"]);

        let mut cloned = booking.clone();
        assert_eq!(recover(&mut booking, &settings, 20, &mut rt), Turn::Running);
        assert_eq!(booking.usage_s(), 10);
        assert_eq!(recover(&mut cloned, &settings, 25, &mut rt), Turn::Running);
        assert_eq!(cloned.usage_s(), 15);
        assert_eq!(rt.starts.len(), 1);
    }

    // 5. Direct recovery budget (3) + independent stdout/stderr offsets + Card::Uncertain not Lost.
    {
        let mut booking = Booking::new("b-direct", Mode::Direct, Device::Gpu, 90);
        let mut rt = FakeRuntime::with_statuses([
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                ..Status::default()
            },
            // Drop 1: Present
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: false,
                heartbeat: Some(110),
                end: None,
            },
            // Healthy stream turn: no attach, does not reset recovery count
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: true,
                heartbeat: Some(120),
                end: None,
            },
            // Drop 2: Uncertain (not Lost), attach returns Err(PortError) -> still Running
            Status {
                card: Card::Uncertain,
                ready: true,
                gpu: true,
                stream: false,
                heartbeat: Some(130),
                end: None,
            },
            // Drop 3: Present
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: false,
                heartbeat: Some(140),
                end: None,
            },
            // Drop 4: exceeds direct_reattach (3) -> RunnerError without attach
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: false,
                heartbeat: Some(150),
                end: None,
            },
        ]);
        assert_eq!(
            recover(&mut booking, &settings, 100, &mut rt),
            Turn::Running
        );
        booking.received(120, 0);
        booking.received(0, 35);
        assert_eq!(
            recover(&mut booking, &settings, 110, &mut rt),
            Turn::Running
        );

        // Monotonic offset advance: stale smaller values never regress either stream.
        booking.received(200, 10);
        booking.received(150, 50);
        assert_eq!(
            recover(&mut booking, &settings, 120, &mut rt),
            Turn::Running
        );

        rt.fail_attach = true;
        assert_eq!(
            recover(&mut booking, &settings, 130, &mut rt),
            Turn::Running
        );
        rt.fail_attach = false;

        booking.received(200, 75);
        assert_eq!(
            recover(&mut booking, &settings, 140, &mut rt),
            Turn::Running
        );

        assert_eq!(
            recover(&mut booking, &settings, 150, &mut rt),
            Turn::RunnerError
        );
        assert_eq!(
            rt.attaches,
            vec![
                ("b-direct".to_owned(), 120, 35),
                ("b-direct".to_owned(), 200, 50),
                ("b-direct".to_owned(), 200, 75),
            ]
        );
        assert!(rt.replacements.is_empty());
        assert_eq!(booking.usage_s(), 50);
        assert_settled_no_effects(&mut booking, &settings, 200, Turn::RunnerError, 50);
    }

    // 6. Held recovery budget (4) + observed end during broken stream with one post-end
    //    dispatcher replacement (never before end, never twice).
    {
        let mut booking = Booking::new("b-held", Mode::Held, Device::Gpu, 190);
        let mut rt = FakeRuntime::with_statuses([
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                ..Status::default()
            },
            Status {
                card: Card::Uncertain,
                ready: true,
                gpu: true,
                stream: false,
                heartbeat: Some(210),
                end: None,
            },
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: false,
                heartbeat: Some(220),
                end: None,
            },
            Status {
                card: Card::Uncertain,
                ready: true,
                gpu: true,
                stream: false,
                heartbeat: Some(230),
                end: None,
            },
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: false,
                heartbeat: Some(240),
                end: None,
            },
            // Observed end while stream is broken and recovery budget is already 4/4:
            Status {
                card: Card::Uncertain,
                ready: true,
                gpu: true,
                stream: false,
                heartbeat: Some(260),
                end: Some(7),
            },
        ]);
        assert_eq!(
            recover(&mut booking, &settings, 200, &mut rt),
            Turn::Running
        );
        for (i, ts) in [210u64, 220, 230, 240].into_iter().enumerate() {
            booking.received((i as u64 + 1) * 10, (i as u64 + 1) * 3);
            assert_eq!(recover(&mut booking, &settings, ts, &mut rt), Turn::Running);
            assert!(rt.replacements.is_empty(), "never replace before end");
        }
        assert_eq!(rt.attaches.len(), 4);

        rt.fail_replace = true;
        assert_eq!(
            recover(&mut booking, &settings, 260, &mut rt),
            Turn::Ended(7)
        );
        assert_eq!(rt.replacements, vec!["b-held"]);
        assert_eq!(booking.usage_s(), 60);

        // Subsequent polls never replace dispatcher a second time or call status.
        assert_eq!(
            recover(&mut booking, &settings, 300, &mut rt),
            Turn::Ended(7)
        );
        assert_eq!(rt.replacements.len(), 1);
        assert_settled_no_effects(&mut booking, &settings, 400, Turn::Ended(7), 60);
    }

    // 7. Held recovery budget exhaustion (5th broken stream without end -> RunnerError, no replace).
    {
        let mut booking = Booking::new("b-held-exhaust", Mode::Held, Device::CpuOnly, 0);
        let mut rt = FakeRuntime::with_statuses([
            Status {
                card: Card::Present,
                ready: true,
                gpu: false,
                ..Status::default()
            },
            Status {
                card: Card::Present,
                ready: true,
                gpu: false,
                stream: false,
                heartbeat: Some(10),
                end: None,
            },
        ]);
        assert_eq!(recover(&mut booking, &settings, 0, &mut rt), Turn::Running);
        for t in [10, 20, 30, 40] {
            assert_eq!(recover(&mut booking, &settings, t, &mut rt), Turn::Running);
        }
        assert_eq!(rt.attaches.len(), 4);
        assert_eq!(
            recover(&mut booking, &settings, 50, &mut rt),
            Turn::RunnerError
        );
        assert_eq!(rt.attaches.len(), 4);
        assert!(rt.replacements.is_empty());
        assert_eq!(booking.usage_s(), 50);
    }

    // 8. Heartbeat silence -> RunnerError (never invents exit code; stale beat never regresses).
    {
        let mut booking = Booking::new("b-silent", Mode::Direct, Device::Gpu, 990);
        let mut rt = FakeRuntime::with_statuses([
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                ..Status::default()
            },
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: true,
                heartbeat: Some(1040),
                end: None,
            },
            // Stale heartbeat (1010 < 1040) must not pull last_beat backwards.
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: true,
                heartbeat: Some(1010),
                end: None,
            },
            // Exact silence boundary (1340 - 1040 == 300) is still Running.
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: true,
                heartbeat: None,
                end: None,
            },
            // Past silence boundary (1341 - 1040 == 301 > 300) settles RunnerError.
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                stream: true,
                heartbeat: None,
                end: None,
            },
        ]);
        assert_eq!(
            recover(&mut booking, &settings, 1000, &mut rt),
            Turn::Running
        );
        assert_eq!(
            recover(&mut booking, &settings, 1050, &mut rt),
            Turn::Running
        );
        assert_eq!(
            recover(&mut booking, &settings, 1100, &mut rt),
            Turn::Running
        );
        assert_eq!(
            recover(&mut booking, &settings, 1340, &mut rt),
            Turn::Running
        );
        assert_eq!(
            recover(&mut booking, &settings, 1341, &mut rt),
            Turn::RunnerError
        );
        assert_eq!(booking.usage_s(), 341);
        assert_settled_no_effects(&mut booking, &settings, 1500, Turn::RunnerError, 341);
    }

    // 9. Card::Gone after start during broken stream -> Turn::Lost without attach.
    {
        let mut booking = Booking::new("b-lost", Mode::Held, Device::Gpu, 490);
        let mut rt = FakeRuntime::with_statuses([
            Status {
                card: Card::Present,
                ready: true,
                gpu: true,
                ..Status::default()
            },
            Status {
                card: Card::Gone,
                ready: true,
                gpu: true,
                stream: false,
                heartbeat: Some(520),
                end: None,
            },
        ]);
        assert_eq!(
            recover(&mut booking, &settings, 500, &mut rt),
            Turn::Running
        );
        assert_eq!(recover(&mut booking, &settings, 520, &mut rt), Turn::Lost);
        assert!(rt.attaches.is_empty());
        assert!(rt.replacements.is_empty());
        assert_eq!(booking.usage_s(), 20);
        assert_settled_no_effects(&mut booking, &settings, 600, Turn::Lost, 20);
    }
}

#[test]
fn partial_return_names_remainder() {
    let settings = Settings {
        small_bytes: 64,
        ..Settings::default()
    };

    // 1. Free-limited cap + small-first stable ordering + partial return naming retained remainder.
    {
        let big1 = vec![b'1'; 120];
        let small1 = vec![b'a'; 50];
        let big2 = vec![b'2'; 90];
        let small2 = vec![b'b'; 64]; // exact small_bytes boundary -> small group
        let small3 = vec![b'c'; 10];
        let empty = Vec::new();

        let members = vec![
            make_member("part-big-1", "big/one.bin", &big1),
            make_member("part-small-1", "logs/a.txt", &small1),
            make_member("part-big-2", "big/two.bin", &big2),
            make_member("part-small-2", "logs/b.txt", &small2),
            make_member("part-small-3", "logs/c.txt", &small3),
            make_member("part-empty", "logs/empty.txt", &empty),
        ];

        let mut bytes = FakeBytes::default();
        bytes.parts.insert("part-big-1".into(), big1.clone());
        bytes.parts.insert("part-small-1".into(), small1.clone());
        bytes.parts.insert("part-big-2".into(), big2.clone());
        bytes.parts.insert("part-small-2".into(), small2.clone());
        bytes.parts.insert("part-small-3".into(), small3.clone());
        bytes.parts.insert("part-empty".into(), empty.clone());

        // Effective cap = min(300, 220) = 220.
        // Small group: 50 + 64 + 10 + 0 = 124 -> left = 96.
        // Large group: big-1 (120 > 96 -> retained, never read), big-2 (90 <= 96 -> written).
        let mut storage = FakeStorage::new(300, 220);
        let dyn_bytes: &mut dyn Bytes = &mut bytes;
        let dyn_storage: &mut dyn Storage = &mut storage;
        let receipt = return_files("dest/run-42", &members, &settings, dyn_bytes, dyn_storage)
            .expect("valid archive returns partial receipt");

        assert_eq!(
            receipt,
            Receipt {
                home: 50 + 64 + 10 + 90,
                retained: vec![("part-big-1".to_owned(), 120)],
                complete: false,
            }
        );
        assert!(
            !bytes.reads.iter().any(|p| p == "part-big-1"),
            "oversized member must not be read"
        );
        let written_names: Vec<&str> = storage
            .writes
            .iter()
            .map(|(_, name, _)| name.as_str())
            .collect();
        assert_eq!(
            written_names,
            vec![
                "logs/a.txt",
                "logs/b.txt",
                "logs/c.txt",
                "logs/empty.txt",
                "big/two.bin",
            ]
        );
        assert_eq!(
            *storage.room_queries.borrow(),
            vec!["dest/run-42".to_owned()]
        );
        for (to, _, _) in &storage.writes {
            assert_eq!(to, "dest/run-42");
        }
        assert_eq!(storage.writes[0].2, small1);
        assert_eq!(storage.writes[1].2, small2);
        assert_eq!(storage.writes[2].2, small3);
        assert_eq!(storage.writes[3].2, empty);
        assert_eq!(storage.writes[4].2, big2);
    }

    // 2. Quota-limited cap (quota < free) + complete return when all fit.
    {
        let a = b"alpha-bytes".to_vec();
        let b = b"beta-bytes-longer".to_vec();
        let members = vec![
            make_member("p1", "out/a.txt", &a),
            make_member("p2", "out/b.txt", &b),
        ];
        let mut bytes = FakeBytes::default();
        bytes.parts.insert("p1".into(), a.clone());
        bytes.parts.insert("p2".into(), b.clone());

        // Quota (15) < free (1000): only p1 (11 bytes) fits; p2 (17 bytes) is retained.
        let mut storage = FakeStorage::new(15, 1000);
        let partial =
            return_files("dest/quota", &members, &settings, &mut bytes, &mut storage).unwrap();
        assert_eq!(
            partial,
            Receipt {
                home: a.len() as u64,
                retained: vec![("p2".to_owned(), b.len() as u64)],
                complete: false,
            }
        );
        assert_eq!(
            storage.writes,
            vec![("dest/quota".into(), "out/a.txt".into(), a.clone())]
        );

        // With enough room, complete == true and retained is empty.
        let mut full_storage = FakeStorage::new(100, 100);
        let full = return_files(
            "dest/full",
            &members,
            &settings,
            &mut bytes,
            &mut full_storage,
        )
        .unwrap();
        assert_eq!(
            full,
            Receipt {
                home: (a.len() + b.len()) as u64,
                retained: Vec::new(),
                complete: true,
            }
        );
    }

    // 3. Read failure retains without consuming budget; write failure retains without adding to home.
    {
        let m1 = b"first-part".to_vec();
        let m2 = b"second-part".to_vec();
        let m3 = b"third-part".to_vec();
        let members = vec![
            make_member("p-read-fail", "a.txt", &m1),
            make_member("p-write-fail", "b.txt", &m2),
            make_member("p-ok", "c.txt", &m3),
        ];
        let mut bytes = FakeBytes::default();
        bytes.parts.insert("p-read-fail".into(), m1.clone());
        bytes.parts.insert("p-write-fail".into(), m2.clone());
        bytes.parts.insert("p-ok".into(), m3.clone());
        bytes.fail_parts.insert("p-read-fail".into());

        // Budget fits m2 + m3 (21 bytes), NOT m1 + m2 + m3 (31 bytes).
        // Because m1 fails to read, it must not consume budget so m2 and m3 both stage.
        let mut storage = FakeStorage::new(25, 25);
        storage.fail_names.insert("b.txt".into());

        let receipt =
            return_files("dest/err", &members, &settings, &mut bytes, &mut storage).unwrap();
        assert_eq!(
            receipt,
            Receipt {
                home: m3.len() as u64,
                retained: vec![
                    ("p-read-fail".to_owned(), m1.len() as u64),
                    ("p-write-fail".to_owned(), m2.len() as u64),
                ],
                complete: false,
            }
        );
        assert_eq!(
            storage.writes,
            vec![("dest/err".into(), "c.txt".into(), m3)]
        );
    }

    // 4. Up-front link and unsafe/duplicate name refusals happen before ANY read or write.
    {
        let good = b"good".to_vec();
        let max_seg = "x".repeat(255);
        let over_seg = "x".repeat(256);
        let utf8_255 = "\u{20ac}".repeat(85);
        let utf8_258 = "\u{20ac}".repeat(86);

        // 255-byte ASCII and 255-byte UTF-8 segments are valid.
        {
            let members = vec![
                make_member("p-max", &max_seg, &good),
                make_member("p-utf8", &utf8_255, &good),
            ];
            let mut bytes = FakeBytes::default();
            bytes.parts.insert("p-max".into(), good.clone());
            bytes.parts.insert("p-utf8".into(), good.clone());
            let mut storage = FakeStorage::new(100, 100);
            let receipt =
                return_files("dest/seg", &members, &settings, &mut bytes, &mut storage).unwrap();
            assert!(receipt.complete);
            assert_eq!(receipt.home, (good.len() * 2) as u64);
        }

        // Link refusal before any read or write.
        {
            let mut link_member = make_member("p-link", "sym/item", &good);
            link_member.link = Some("../outside".to_owned());
            let members = vec![make_member("p-good", "ok.txt", &good), link_member];
            let mut bytes = FakeBytes::default();
            bytes.parts.insert("p-good".into(), good.clone());
            let mut storage = FakeStorage::new(100, 100);
            let err = return_files("dest/link", &members, &settings, &mut bytes, &mut storage)
                .unwrap_err();
            assert_eq!(err, Refusal::Link("sym/item".to_owned()));
            assert!(bytes.reads.is_empty());
            assert!(storage.writes.is_empty());
        }

        // Every unsafe name category rejected before any read or write.
        let unsafe_names = [
            "",
            "/etc/passwd",
            "dir/",
            "a//b",
            "a\\b",
            "a\0b",
            ".",
            "./a",
            "a/./b",
            "..",
            "../escape",
            "a/../b",
            over_seg.as_str(),
            utf8_258.as_str(),
        ];
        for bad in unsafe_names {
            let members = vec![
                make_member("p-good", "ok.txt", &good),
                make_member("p-bad", bad, &good),
            ];
            let mut bytes = FakeBytes::default();
            bytes.parts.insert("p-good".into(), good.clone());
            bytes.parts.insert("p-bad".into(), good.clone());
            let mut storage = FakeStorage::new(100, 100);
            let err = return_files("dest/bad", &members, &settings, &mut bytes, &mut storage)
                .unwrap_err();
            assert_eq!(err, Refusal::Name(bad.to_owned()), "name: {bad:?}");
            assert!(
                storage.room_queries.borrow().is_empty(),
                "no room query on bad name {bad:?}"
            );
            assert!(bytes.reads.is_empty(), "no reads on bad name {bad:?}");
            assert!(storage.writes.is_empty(), "no writes on bad name {bad:?}");
        }

        // Duplicate name rejected before any read or write.
        {
            let members = vec![
                make_member("p1", "dup/file.txt", &good),
                make_member("p2", "dup/file.txt", &good),
            ];
            let mut bytes = FakeBytes::default();
            bytes.parts.insert("p1".into(), good.clone());
            bytes.parts.insert("p2".into(), good.clone());
            let mut storage = FakeStorage::new(100, 100);
            let err = return_files("dest/dup", &members, &settings, &mut bytes, &mut storage)
                .unwrap_err();
            assert_eq!(err, Refusal::Name("dup/file.txt".to_owned()));
            assert!(bytes.reads.is_empty());
            assert!(storage.writes.is_empty());
        }
    }

    // 5. Atomic check-before-write: length and hash refusals on a later member prevent ALL writes.
    {
        let valid = b"valid-first-file".to_vec();
        let actual = b"tampered-payload".to_vec();

        // Length mismatch on second member -> Refusal::Length, zero writes (not even first member).
        {
            let mut wrong_len = make_member("p-len", "second/len.bin", &actual);
            wrong_len.len = actual.len() as u64 + 1;
            let members = vec![make_member("p-valid", "first/ok.bin", &valid), wrong_len];
            let mut bytes = FakeBytes::default();
            bytes.parts.insert("p-valid".into(), valid.clone());
            bytes.parts.insert("p-len".into(), actual.clone());
            let mut storage = FakeStorage::new(1000, 1000);
            let err = return_files("dest/len", &members, &settings, &mut bytes, &mut storage)
                .unwrap_err();
            assert_eq!(err, Refusal::Length("second/len.bin".to_owned()));
            assert!(
                storage.writes.is_empty(),
                "earlier valid member must not be written before length refusal"
            );
        }

        // Hash mismatch on second member -> Refusal::Hash, zero writes (not even first member).
        {
            let mut wrong_hash = make_member("p-hash", "second/hash.bin", &actual);
            wrong_hash.hash[0] ^= 0xff;
            let members = vec![make_member("p-valid", "first/ok.bin", &valid), wrong_hash];
            let mut bytes = FakeBytes::default();
            bytes.parts.insert("p-valid".into(), valid.clone());
            bytes.parts.insert("p-hash".into(), actual.clone());
            let mut storage = FakeStorage::new(1000, 1000);
            let err = return_files("dest/hash", &members, &settings, &mut bytes, &mut storage)
                .unwrap_err();
            assert_eq!(err, Refusal::Hash("second/hash.bin".to_owned()));
            assert!(
                storage.writes.is_empty(),
                "earlier valid member must not be written before hash refusal"
            );
        }
    }
}

struct XorShift64(u64);

impl XorShift64 {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

#[test]
fn pool_io_invariants_hold_under_adversarial_sequences() {
    let mut rng = XorShift64(0x9e37_79b9_7f4a_7c15);

    // Explore 200 multi-turn supervision sequences checking all state-machine invariants.
    for case in 0..200u64 {
        let mode = if rng.next() & 1 == 0 {
            Mode::Direct
        } else {
            Mode::Held
        };
        let device = if rng.next() & 1 == 0 {
            Device::Gpu
        } else {
            Device::CpuOnly
        };
        let settings = Settings {
            direct_reattach: (rng.next() % 5) as u32,
            held_recoveries: (rng.next() % 6) as u32,
            heartbeat_silence_s: 10 + (rng.next() % 40),
            readiness_s: 5 + (rng.next() % 20),
            replacement_s: 300,
            small_bytes: 32,
        };
        let assigned_at = rng.next() % 100;
        let mut booking = Booking::new("b-fuzz", mode, device, assigned_at);
        let mut rt = FakeRuntime::default();
        let mut now = assigned_at;
        let mut settled: Option<Turn> = None;
        let mut expected_out = 0u64;
        let mut expected_err = 0u64;

        for _step in 0..25 {
            now += rng.next() % 15;
            let card = match rng.next() % 3 {
                0 => Card::Present,
                1 => Card::Uncertain,
                _ => Card::Gone,
            };
            let status = Status {
                card,
                ready: (rng.next() % 3) != 0,
                gpu: (rng.next() % 3) != 0,
                stream: (rng.next() % 2) == 0,
                heartbeat: if (rng.next() % 3) == 0 {
                    None
                } else {
                    Some(now.saturating_sub(rng.next() % 20))
                },
                end: if (rng.next() % 12) == 0 {
                    Some((rng.next() % 5) as i32)
                } else {
                    None
                },
            };
            rt.fallback = status;
            rt.fail_start = (rng.next() & 1) == 0;
            rt.fail_attach = (rng.next() & 1) == 0;
            rt.fail_replace = (rng.next() & 1) == 0;

            let next_out = expected_out.saturating_add(rng.next() % 50);
            let next_err = expected_err.saturating_add(rng.next() % 50);
            booking.received(next_out, next_err);
            expected_out = expected_out.max(next_out);
            expected_err = expected_err.max(next_err);

            let calls_before = rt.total_calls();
            let attaches_before = rt.attaches.len();
            let usage_before = booking.usage_s();
            let turn = recover(&mut booking, &settings, now, &mut rt);

            if let Some(prev) = settled {
                assert_eq!(turn, prev, "case {case}: settled turn changed");
                assert_eq!(
                    rt.total_calls(),
                    calls_before,
                    "case {case}: settled booking triggered runtime calls"
                );
                assert_eq!(
                    booking.usage_s(),
                    usage_before,
                    "case {case}: settled booking changed usage"
                );
            } else {
                assert!(rt.starts.len() <= 1, "case {case}: started more than once");
                assert!(
                    rt.replacements.len() <= 1,
                    "case {case}: replaced dispatcher more than once"
                );
                if mode == Mode::Direct {
                    assert!(
                        rt.replacements.is_empty(),
                        "case {case}: direct mode must never replace dispatcher"
                    );
                }
                if rt.starts.is_empty() {
                    assert_eq!(booking.usage_s(), 0, "case {case}: usage before start");
                    assert_ne!(turn, Turn::Lost, "case {case}: lost before start");
                }
                if rt.attaches.len() > attaches_before {
                    let (_, out, err) = rt.attaches.last().unwrap();
                    assert_eq!((*out, *err), (expected_out, expected_err));
                }
                let budget = match mode {
                    Mode::Direct => settings.direct_reattach as usize,
                    Mode::Held => settings.held_recoveries as usize,
                };
                assert!(
                    rt.attaches.len() <= budget,
                    "case {case}: attaches exceeded budget"
                );
                if matches!(
                    turn,
                    Turn::Requeue | Turn::NoGpu | Turn::Ended(_) | Turn::RunnerError | Turn::Lost
                ) {
                    settled = Some(turn);
                    if matches!(turn, Turn::Ended(_)) && mode == Mode::Held {
                        assert_eq!(rt.replacements.len(), 1);
                    } else {
                        assert!(rt.replacements.is_empty());
                    }
                } else {
                    assert!(
                        rt.replacements.is_empty(),
                        "case {case}: replaced dispatcher before end"
                    );
                }
            }
        }
    }

    // Explore 100 bounded return archives checking conservation, caps, ordering, and integrity.
    for case in 0..100u64 {
        let small_bytes = 1 + (rng.next() % 40);
        let settings = Settings {
            small_bytes,
            ..Settings::default()
        };
        let count = (rng.next() % 12) as usize;
        let mut members = Vec::with_capacity(count);
        let mut bytes = FakeBytes::default();
        let mut total_bytes = 0u64;
        for i in 0..count {
            let len = (rng.next() % 80) as usize;
            let data: Vec<u8> = (0..len)
                .map(|j| ((case + i as u64 + j as u64) & 0xff) as u8)
                .collect();
            let part = format!("part-{i}");
            let name = format!("dir/{i}/file.bin");
            total_bytes += len as u64;
            if (rng.next() % 7) == 0 {
                bytes.fail_parts.insert(part.clone());
            }
            bytes.parts.insert(part.clone(), data.clone());
            members.push(make_member(&part, &name, &data));
        }
        let quota = rng.next() % 250;
        let free = rng.next() % 250;
        let mut storage = FakeStorage::new(quota, free);
        for m in &members {
            if (rng.next() % 9) == 0 {
                storage.fail_names.insert(m.name.clone());
            }
        }
        let receipt =
            return_files("dest/fuzz", &members, &settings, &mut bytes, &mut storage).unwrap();

        let cap = quota.min(free);
        assert!(receipt.home <= cap, "case {case}: exceeded room cap");
        let retained_sum: u64 = receipt.retained.iter().map(|(_, len)| *len).sum();
        assert_eq!(
            receipt.home + retained_sum,
            total_bytes,
            "case {case}: byte conservation violated"
        );
        assert_eq!(receipt.complete, receipt.retained.is_empty());

        let mut seen_large = false;
        let mut written_sum = 0u64;
        for (to, name, data) in &storage.writes {
            assert_eq!(to, "dest/fuzz");
            let member = members.iter().find(|m| m.name == *name).unwrap();
            assert_eq!(data.len() as u64, member.len);
            assert_eq!(file_hash(data), member.hash);
            if member.len > small_bytes {
                seen_large = true;
            } else {
                assert!(
                    !seen_large,
                    "case {case}: small member written after large member"
                );
            }
            written_sum += member.len;
        }
        assert_eq!(written_sum, receipt.home);
    }
}
