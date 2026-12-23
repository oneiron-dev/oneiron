//! The host's serving loop hands a whole copy of the vault to another machine over a path that breaks after the first
//! slice and refuses one probe: the retry begins at the start, and the log tells of one hand-over and one end.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_b::machine::ResidenceArgs;
use core_gate::tick::TickBudget;
use core_gate::types::{Clock, Times};
use core_machine::{MachineId, ResidenceLevel};
use core_pack_api::ActInput;
use core_replica::path::Port;
use core_rows::scope::{Moment, Place};
use host_node::door;
use host_node::outside::SharedPath;
use proofs_host::{Vault, done, open, owner_call};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

const APPLIED: u8 = 4;
const PART: u8 = 6;
const END: u8 = 7;

struct Ticking(AtomicU64);

impl Clock for Ticking {
    fn now(&self) -> Times {
        let now = Moment(self.0.load(Ordering::SeqCst));
        Times {
            authority: now,
            recording: now,
        }
    }
}

/// The path: its second and third sends fail. Once the end of the copy came through it answers that it was applied,
/// and stops the host.
struct Link {
    clock: Arc<Ticking>,
    door: PathBuf,
    sends: mpsc::Sender<Vec<Vec<u8>>>,
    count: usize,
    applied: Option<(MachineId, Vec<u8>)>,
    finished: bool,
}

impl Port for Link {
    fn send(&mut self, _: MachineId, peer: MachineId, frames: Vec<Vec<u8>>) -> Result<(), Refusal> {
        self.count += 1;
        eprintln!("send {}", self.count);
        if let Some(end) = frames
            .last()
            .filter(|frame| self.count > 4 && frame[0] == END)
        {
            self.applied = Some((peer, [&[APPLIED][..], &end[1..9]].concat()));
            self.finished = true;
        }
        self.sends.send(frames).unwrap();
        // Past the pause before the next try, without waiting for it.
        self.clock.0.fetch_add(1, Ordering::SeqCst);
        if [2, 3].contains(&self.count) {
            Err(Refusal::new(Name::new("test.disconnected"), "link down"))
        } else {
            Ok(())
        }
    }

    fn take(&mut self, _: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        if self.finished {
            // This is the thread that serves the door: it writes, and waits for no answer.
            let stop = r#"{"jsonrpc":"2.0","id":1,"method":"stop","params":{}}"#;
            writeln!(UnixStream::connect(&self.door).unwrap(), "{stop}").unwrap();
        }
        self.applied.take().into_iter().collect()
    }
}

/// A vault with more to hand over than one slice holds, closed, and its second machine.
fn paired() -> (Vault, MachineId) {
    let mut a = Vault::open(Default::default());
    let mut b = a.pair_a_second_machine();
    a.give_a_full_copy(&mut b);
    let place = Place::whole_world(Id::of(Purpose::new("test.handover"), &[b"home"]));
    let verb = Name::new("memory.put_record");
    for i in 0..36 {
        let record = core_gate::core_body::part_a::memory::PutRecordInput {
            kind: Name::new("memory.record"),
            text: format!("record {i}"),
            fields: Default::default(),
            source: core_rows::memory::Source::UserStated,
            level: 0,
            written_from: vec![],
            origin: a.now().to_le_bytes().to_vec(),
            occurred: None,
        };
        let input = ActInput {
            place: Some(place),
            args: postcard::to_allocvec(&record).unwrap(),
            ..Default::default()
        };
        done(a.owner_frame(verb.clone(), input, place), &verb);
    }
    a.close();
    (a, MachineId(b.host().gate().machine()))
}

fn hand_over() {
    let (a, peer) = paired();
    let door = a.machine.folder().join("door");
    let clock = Arc::new(Ticking(AtomicU64::new(a.now())));
    let (sends, sent) = mpsc::channel();
    let mut opening = a.machine.opening();
    opening.clock = clock.clone();
    (
        opening.carriage.first_pause_ms,
        opening.carriage.longest_pause_ms,
    ) = (1, 1);
    opening.path = SharedPath::new(Link {
        clock: clock.clone(),
        door: door.clone(),
        sends,
        count: 0,
        applied: None,
        finished: false,
    });
    let mut host = open(opening);
    // What an opening leaves to do is done before the copy is cut.
    host.state_keys_once();
    host.tick(TickBudget::default());
    host.meet(peer);
    host.serve(&door).unwrap();
    let at = host.gate().seq();
    let mut whole = host.gate().units_for(peer, clock.now());
    let sent: Vec<_> = sent.try_iter().collect();
    let [first, lost, down, back, retry @ ..] = sent.as_slice() else {
        panic!("no retry")
    };
    assert!(
        !lost.is_empty() && down.is_empty() && back.is_empty(),
        "a probe carries nothing"
    );
    assert_eq!(&retry[0], first);
    // The parts in their order, then the end with their count: every unit once, in whatever order the loop took them.
    let mut frames = retry.concat();
    let head =
        |kind: u8, n: usize| [&[kind][..], &at.to_le_bytes(), &(n as u64).to_le_bytes()].concat();
    assert_eq!(frames.pop(), Some(head(END, whole.len())));
    let mut units = vec![];
    for (n, frame) in frames.iter().enumerate() {
        assert_eq!(frame[..17], head(PART, n));
        units.push(frame[17..].to_vec());
    }
    units.sort();
    whole.sort();
    assert!(units == whole, "the copy is whole");
    eprintln!("lot {}", peer.0.to_hex());

    // Nothing more for a machine that has it all, for one that keeps little, and for one nobody knows.
    let thin = ResidenceArgs {
        machine: peer,
        level: ResidenceLevel::Thin,
    };
    owner_call(&mut host, "thin", "machine.set_residence", &thin);
    host.meet(MachineId(Id::of(
        Purpose::new("test.handover"),
        &[b"stranger"],
    )));
    host.serve(&door).unwrap();
}

/// The hand-over runs in a child whose log is on, which another test's environment must not be.
#[test]
fn disconnect_after_the_first_slice() {
    if std::env::var_os(door::TURN_TRACE_VAR).is_some() {
        return hand_over();
    }
    let module = module_path!()
        .split_once("::")
        .map_or(String::new(), |(_, path)| format!("{path}::"));
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args([
            "--exact",
            &format!("{module}disconnect_after_the_first_slice"),
            "--nocapture",
        ])
        .env(door::TURN_TRACE_VAR, "1");
    let ran = child.output().unwrap();
    let log = String::from_utf8(ran.stderr).unwrap();
    assert!(ran.status.success(), "{log}");
    let at = |line: &str| {
        log.find(line)
            .unwrap_or_else(|| panic!("no {line} in {log}"))
    };
    assert_eq!(
        (
            log.matches("host.handing: ").count(),
            log.matches("host.applied: ").count()
        ),
        (1, 1),
        "{log}"
    );
    assert!(at("host.handing: ") < at("send 1\n") && at("host.applied: ") > at("send 5\n"));
    let peer = log.split_once("\nlot ").unwrap().1.lines().next().unwrap();
    let of_peer = |line: &&str| {
        line.contains(peer)
            && (line.starts_with("host.handing: ") || line.starts_with("host.applied: "))
    };
    assert_eq!(log.lines().filter(of_peer).count(), 2);
    assert!(log.matches("host.current: ").count() >= 2, "{log}");
}
