//! Exercise the real serving loop. The path disconnects after the first slice,
//! refuses one probe, then takes the complete retry and returns its applied word.
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_a::memory::PutRecordInput;
use core_gate::core_body::part_b::machine::ResidenceArgs;
use core_gate::tick::TickBudget;
use core_gate::types::{Clock, Times};
use core_machine::{MachineId, ResidenceLevel};
use core_pack_api::ActInput;
use core_replica::path::Port;
use core_rows::scope::{Moment, Place};
use core_rows::store::RowKey;
use host_node::outside::SharedPath;
use proofs_host::{Vault, done, open, owner_call};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fs::File;
use std::io::Write;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// raw_rows is a flat map: collecting its keys grows a Vec<RowKey>. Observe
// the growth from 64 to 128 keys, while collection is still incomplete and
// before the act sort or first encoding. Only arm on the serving thread.
thread_local! {
    static WATCH: Cell<Option<File>> = const { Cell::new(None) };
}

struct WatchKeys;

#[global_allocator]
static ALLOCATOR: WatchKeys = WatchKeys;

// SAFETY: all requests are forwarded unchanged to System. The observation
// uses an already open file, with no heap allocation or unwrap in the hook.
unsafe impl GlobalAlloc for WatchKeys {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if layout.size() == 64 * size_of::<RowKey>()
            && layout.align() == align_of::<RowKey>()
            && size == 128 * size_of::<RowKey>()
            && let Ok(Some(mut log)) = WATCH.try_with(Cell::take)
        {
            // Separate millisecond stamps even on fast hosts. The marker itself
            // orders the writes independently of the clock's resolution.
            std::thread::sleep(Duration::from_millis(2));
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let _ = writeln!(log, "collecting keys: {}", now.as_millis());
        }
        unsafe { System.realloc(ptr, layout, size) }
    }
}

struct Time {
    ms: AtomicU64,
    rows_at_turn_out: AtomicU64,
}

impl Clock for Time {
    fn now(&self) -> Times {
        // The last clock read before the probe starts carry_out, after the tick.
        self.rows_at_turn_out
            .store(core_store::rows_read(), Ordering::SeqCst);
        let now = Moment(self.ms.load(Ordering::SeqCst));
        Times {
            authority: now,
            recording: now,
        }
    }
}

const APPLIED: u8 = 4;
const PART: u8 = 6;
const END: u8 = 7;

struct Link {
    clock: Arc<Time>,
    door: PathBuf,
    calls: mpsc::Sender<Vec<Vec<u8>>>,
    call: usize,
    applied: Option<(MachineId, Vec<u8>)>,
    finished: bool,
}

impl Port for Link {
    fn send(&mut self, _: MachineId, peer: MachineId, frames: Vec<Vec<u8>>) -> Result<(), Refusal> {
        self.call += 1;
        if frames.is_empty() {
            let before = self.clock.rows_at_turn_out.load(Ordering::SeqCst);
            eprintln!("probe reads: {}", core_store::rows_read() - before);
        }
        eprintln!("send {}: {} frames", self.call, frames.len());
        if self.call > 4
            && let Some(end) = frames.last().filter(|f| f[0] == END)
        {
            let reply = [&[APPLIED][..], &end[1..9]].concat();
            self.applied = Some((peer, reply));
            self.finished = true;
        }
        self.calls.send(frames).unwrap();
        // Advance the host's clock past the pause or wait, without real sleeps.
        self.clock.ms.fetch_add(1, Ordering::SeqCst);
        match self.call {
            2 | 3 => Err(Refusal::new(Name::new("test.disconnected"), "link down")),
            _ => Ok(()),
        }
    }

    fn take(&mut self, _: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        if self.finished {
            // Stop after this turn, once the loop has read the applied word.
            let mut socket = UnixStream::connect(&self.door).unwrap();
            let stop = r#"{"jsonrpc":"2.0","id":1,"method":"stop","params":{}}"#;
            writeln!(socket, "{stop}").unwrap();
        } else {
            let log = std::io::stderr().as_fd().try_clone_to_owned().unwrap();
            WATCH.set(Some(File::from(log)));
        }
        self.applied.take().into_iter().collect()
    }
}

fn paired() -> (Vault, MachineId) {
    let mut a = Vault::open(Default::default());
    let mut b = a.pair_a_second_machine();
    a.give_a_full_copy(&mut b);
    let place = Place::whole_world(Id::of(Purpose::new("test.handover"), &[b"home"]));
    for i in 0..36 {
        let record = PutRecordInput {
            kind: Name::new("memory.record"),
            text: format!("record {i}"),
            fields: Default::default(),
            source: core_rows::memory::Source::UserStated,
            level: 0,
            written_from: Vec::new(),
            origin: a.now().to_le_bytes().to_vec(),
        };
        let input = ActInput {
            place: Some(place),
            args: postcard::to_allocvec(&record).unwrap(),
            ..Default::default()
        };
        let verb = Name::new("memory.put_record");
        done(a.owner_frame(verb.clone(), input, place), &verb);
    }
    a.close();
    (a, MachineId(b.host().gate().machine()))
}

fn check_lot(calls: Vec<Vec<Vec<u8>>>, at: u64, whole: &[Vec<u8>]) {
    let [first, lost, down, back, retry @ ..] = calls.as_slice() else {
        panic!("no retry");
    };
    assert!(!first.is_empty() && !lost.is_empty());
    assert!(down.is_empty() && back.is_empty());
    assert_eq!(&retry[0], first);
    let mut frames = retry.iter().flatten();
    for (i, unit) in whole.iter().enumerate() {
        let frame = frames.next().unwrap();
        assert_eq!(frame[0], PART);
        assert_eq!(frame[1..9], at.to_le_bytes());
        assert_eq!(frame[9..17], (i as u64).to_le_bytes());
        assert_eq!(&frame[17..], unit);
    }
    let end = frames.next().unwrap();
    assert_eq!(end[0], END);
    assert_eq!(end[1..9], at.to_le_bytes());
    assert_eq!(end[9..], (whole.len() as u64).to_le_bytes());
    assert!(frames.next().is_none());
}

#[test]
fn disconnect_after_the_first_slice() {
    let (a, peer) = paired();
    let door = a.machine.folder().join("door");
    let clock = Arc::new(Time {
        ms: AtomicU64::new(a.now()),
        rows_at_turn_out: AtomicU64::new(0),
    });
    let (calls, received) = mpsc::channel();
    let mut opening = a.machine.opening();
    opening.clock = clock.clone();
    opening.carriage.first_pause_ms = 1;
    opening.carriage.longest_pause_ms = 1;
    opening.path = SharedPath::new(Link {
        clock: clock.clone(),
        door: door.clone(),
        calls,
        call: 0,
        applied: None,
        finished: false,
    });
    let mut host = open(opening);
    // Finish startup indexing before observing any allocations. Its tick
    // grows key buffers too, but is not part of carrying out a hand-over.
    host.state_keys_once();
    host.tick(TickBudget::default());
    host.meet(peer);
    host.serve(&door).unwrap();
    let at = host.gate().seq();
    let whole = host.gate().units_for(peer, clock.now());
    assert!(whole.len() > 128);
    eprintln!("lot: {} at={at}", peer.0.to_hex());
    check_lot(received.try_iter().collect(), at, &whole);

    // No new hand-over at the applied watermark. A switch to thin residence
    // then gives this same peer an empty pass, as does an unknown machine.
    eprintln!("empty passes");
    host.serve(&door).unwrap();
    assert_eq!(host.gate().seq(), at);
    let thin = ResidenceArgs {
        machine: peer,
        level: ResidenceLevel::Thin,
    };
    owner_call(&mut host, "thin", "machine.set_residence", &thin);
    let stranger = MachineId(Id::of(Purpose::new("test.handover"), &[b"stranger"]));
    host.meet(stranger);
    host.serve(&door).unwrap();
    let current = host.gate().seq();
    assert!(current > at);
    assert!(received.try_recv().is_err());
    for id in [peer, stranger] {
        eprintln!("empty: {} at={current}", id.0.to_hex());
    }
}

// Run the same unconditional delivery test with real stderr and tracing enabled,
// without mutating the environment of concurrent tests.
fn trace() -> &'static str {
    static LOG: OnceLock<String> = OnceLock::new();
    LOG.get_or_init(|| {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "disconnect_after_the_first_slice", "--nocapture"])
            .env("ONEIRON_TURN_TRACE", "1")
            .output()
            .unwrap();
        let log = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{log}");
        log
    })
}

fn value<'a>(log: &'a str, prefix: &str) -> &'a str {
    log.lines()
        .find_map(|line| line.strip_prefix(prefix))
        .unwrap_or_else(|| panic!("missing {prefix} in {log}"))
}

#[test]
fn handing_precedes_key_collection_and_encoding() {
    let log = trace();
    let (before, _) = log.split_once("send 1:").unwrap();
    let (start, _) = before.split_once("collecting keys:").unwrap();
    let handing = value(start, "host.handing: ");
    let (stamp, lot) = handing.split_once(' ').unwrap();
    assert_eq!(lot, value(log, "lot: "));
    let building = value(before, "collecting keys: ").parse::<u128>().unwrap();
    assert!(stamp.parse::<u128>().unwrap() < building);
}

#[test]
fn failed_probe_does_not_plan_or_announce() {
    let after_loss = trace().split_once("send 2:").unwrap().1;
    let (down, retry) = after_loss.split_once("send 4: 0 frames").unwrap();
    assert!(down.contains("send 3: 0 frames"));
    assert_eq!(down.matches("probe reads: 0\n").count(), 2, "{down}");
    assert!(!down.contains("host.handing:"), "{down}");
    assert!(!down.contains("collecting keys:"), "{down}");
    assert!(
        retry
            .split_once("send 5:")
            .unwrap()
            .0
            .contains("collecting keys:")
    );
}

#[test]
fn one_start_and_one_applied_across_the_retry() {
    let log = trace();
    let lot = value(log, "lot: ");
    for event in ["host.handing: ", "host.applied: "] {
        assert_eq!(log.matches(event).count(), 1, "{log}");
        assert_eq!(value(log, event).split_once(' ').unwrap().1, lot);
    }
}

#[test]
fn only_current_for_empty_passes() {
    let (_, empty) = trace().split_once("empty passes").unwrap();
    assert!(!empty.contains("host.handing:"));
    let expected: Vec<_> = empty
        .lines()
        .filter_map(|l| l.strip_prefix("empty: "))
        .collect();
    assert_eq!(expected.len(), 2);
    for peer in expected {
        assert!(
            empty
                .lines()
                .any(|line| { line.starts_with("host.current: ") && line.ends_with(peer) }),
            "{empty}"
        );
    }
}
