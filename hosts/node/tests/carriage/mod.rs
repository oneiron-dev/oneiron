//! The host's loop carries the exchange between machines: two hosts of one vault, joined by a path in memory and paired
//! the real way, then moved only by `Host::run`.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_b::machine::{MachineArgs, ResidenceArgs, ShowLinkArgs};
use core_gate::open::Start;
use core_gate::receive::Pass;
use core_gate::tick::TickBudget;
use core_gate::types::{CallId, Times};
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{MachineClass, MachineId, ResidenceLevel};
use core_pack_api::ActInput;
use core_people::{PersonId, PersonKind};
use core_replica::Unit;
use core_replica::path::{MemoryPort, Port};
use core_rows::memory::TABLE_RECORD;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Row, RowKey};
use host_node::outside::SharedPath;
use host_node::{Host, Opening, Turn};
use proofs_host::{Machine, decode, done, holds, owner_call};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

mod owes_left_out;
mod sends_changes;

/// The path between the machines, which can be taken down and counts the sends tried to each machine.
#[derive(Default)]
struct Wire {
    port: MemoryPort,
    down: bool,
    tried: BTreeMap<MachineId, usize>,
    /// The units that hold these bytes are cut short in the next send that carries one.
    spoil: Option<Vec<u8>>,
}

#[derive(Clone, Default)]
struct Line(Arc<Mutex<Wire>>);

impl Line {
    fn wire(&self) -> MutexGuard<'_, Wire> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Port for Line {
    fn send(
        &mut self,
        from: MachineId,
        to: MachineId,
        mut units: Vec<Vec<u8>>,
    ) -> Result<(), Refusal> {
        let mut wire = self.wire();
        *wire.tried.entry(to).or_default() += 1;
        if wire.down {
            return Err(Refusal::new(
                core_replica::words::PEER_UNREACHABLE,
                "the line is down",
            ));
        }
        if let Some(marker) = wire.spoil.clone() {
            for unit in units
                .iter_mut()
                .filter(|unit| unit[0] == 0 && holds(unit, &marker))
            {
                unit.truncate(unit.len() / 2);
                wire.spoil = None;
            }
        }
        wire.port.send(from, to, units)
    }
    fn take(&mut self, at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        self.wire().port.take(at)
    }
}

/// The Owner's machine `a` and a machine `b` paired with it, which holds a full copy, one clock for both.
struct Two {
    a: Machine,
    b: Machine,
    owners: Host,
    joining: Host,
    line: Line,
}

impl Two {
    fn paired(opening: impl Fn(Opening) -> Opening) -> Two {
        let (line, a) = (Line::default(), Machine::new());
        let b = Machine::beside(&a);
        let path = SharedPath::new(line.clone());
        let mut owners = proofs_host::open(opening(Opening {
            path: path.clone(),
            ..a.opening()
        }));
        let mut joining = proofs_host::open(opening(Opening {
            path,
            start: Start::Joining,
            ..b.opening()
        }));
        let people: Vec<(PersonId, PersonKind)> =
            decode(&owner_call(&mut owners, "who", "people.read", &()).0);
        let answer = Some(LinkAnswer {
            owner: people[0].0,
            class: MachineClass::Yours,
        });
        let link = ShowLinkArgs {
            reach: Reach::Vault,
            answer,
            temporary: None,
        };
        let offer: ChallengeBoundPin =
            decode(&owner_call(&mut owners, "link", "machine.show_link", &link).0);
        let answer = joining.answer_pairing(&offer).unwrap();
        owner_call(&mut owners, "redeem", "machine.redeem", &answer);
        let mut two = Two {
            a,
            b,
            owners,
            joining,
            line,
        };
        two.settle(4);
        two.level(ResidenceLevel::FullCopy);
        two
    }

    fn b_id(&self) -> MachineId {
        MachineId(self.joining.gate().machine())
    }

    fn level(&mut self, level: ResidenceLevel) {
        let args = ResidenceArgs {
            machine: self.b_id(),
            level,
        };
        let name = format!("{level:?} at {}", self.a.now());
        owner_call(&mut self.owners, &name, "machine.set_residence", &args);
    }

    fn times(&self) -> Times {
        let now = Moment(self.a.now());
        Times {
            recording: now,
            authority: now,
        }
    }

    /// The Owner writes a record on `a`, 10 ms on.
    fn write(&mut self, text: &str) {
        self.a.later(10);
        let record = PutRecordInput {
            kind: Name::new("memory.record"),
            text: text.into(),
            fields: BTreeMap::new(),
            source: core_rows::memory::Source::UserStated,
            level: 0,
            written_from: Vec::new(),
            origin: self.a.now().to_le_bytes().to_vec(),
            occurred: None,
        };
        self.act(PUT_RECORD, postcard::to_allocvec(&record).unwrap(), true);
    }

    fn act(&mut self, verb: Name, args: Vec<u8>, placed: bool) {
        self.a.later(10);
        let call = CallId::of(&[&self.a.now().to_le_bytes()]);
        let input = ActInput {
            place: placed.then(home),
            args,
            ..ActInput::default()
        };
        let answer =
            self.owners
                .call_with_this_machines_key(call, verb.clone(), input.encode(), home());
        done(answer.unwrap(), &verb);
    }

    /// One turn of `a`'s loop: its hand-overs to `b`.
    fn hand_over(&mut self) -> Vec<Pass> {
        let b = self.b_id();
        let passes = turn(&mut self.owners).passes.into_iter();
        passes
            .filter(|(to, _)| *to == b)
            .map(|(_, pass)| pass)
            .collect()
    }

    /// Rounds of both loops: the hand-overs of `a` to `b`, and how many units `b` refused beside others it took.
    fn settle(&mut self, rounds: usize) -> (Vec<Pass>, usize) {
        let (mut passes, mut refused) = (Vec::new(), 0);
        for _ in 0..rounds {
            self.a.later(10);
            passes.extend(self.hand_over());
            for (_, report) in turn(&mut self.joining).received {
                assert!(report.refused.is_empty() || report.taken + report.known > 0);
                refused += report.refused.len();
            }
        }
        (passes, refused)
    }

    /// Rounds until `a` hands `b` nothing, or only a few rows.
    fn rest(&mut self) {
        for _ in 0..40 {
            if self.settle(3).0.iter().all(|pass| pass.looked() < 60) {
                return;
            }
        }
        panic!("the pair does not come to rest");
    }
}

/// One turn of a host's own loop.
fn turn(host: &mut Host) -> Turn {
    let mut last = None;
    host.run(TickBudget::default(), Duration::ZERO, |turn| {
        last = Some(turn.clone());
        false
    });
    last.unwrap()
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.carriage"), &[b"home"]))
}

fn only_changes(passes: &[Pass]) -> bool {
    passes
        .iter()
        .all(|pass| matches!(pass, Pass::Changes { .. }))
}

fn whole_because(passes: &[Pass], because: &str) -> bool {
    passes
        .iter()
        .any(|pass| matches!(pass, Pass::Full { why, .. } if why.contains(because)))
}

/// `b` holds every row and every mark that the whole pass of `a` would send it now, as it would be sent: how many units.
fn b_equals_the_full_pass(two: Two) -> usize {
    let units = two.owners.gate().units_for(two.b_id(), two.times());
    let (a, b) = (two.a, two.b);
    two.owners.close();
    two.joining.close();
    let rows = |machine: &Machine| {
        machine
            .stored_rows()
            .into_iter()
            .collect::<BTreeMap<RowKey, Row>>()
    };
    let (at_a, at_b) = (rows(&a), rows(&b));
    for unit in &units {
        match core_replica::decode(unit).unwrap() {
            Unit::Row(sent) => assert_eq!(at_b.get(&sent.key), Some(&sent.row)),
            Unit::Catalogue(sent) => assert_eq!(at_b.get(&sent.key), Some(&sent.row)),
            Unit::DeleteMark(mark) | Unit::EraseMark(mark) => assert!(at_b.contains_key(&mark.key)),
            Unit::Act(_) => {}
        }
    }
    let records = |rows: &BTreeMap<RowKey, Row>| {
        rows.iter()
            .filter(|(key, _)| key.table == TABLE_RECORD)
            .map(|(_, row)| row.clone())
            .collect::<Vec<_>>()
    };
    assert!(!records(&at_a).is_empty() && records(&at_a) == records(&at_b));
    units.len()
}

/// The two loops alone carry what the Owner writes. Units that were lost before the other machine applied them are handed
/// again when the wait for its word is over (1 s, not sooner), and none that it said it applied. A machine that is
/// removed is handed nothing more.
#[test]
fn units_lost_before_the_other_machine_applied_them_are_handed_again_at_the_same_commit_until_it_says_so()
 {
    let mut two = Two::paired(|opening| opening);
    let b = two.b_id();
    two.rest();
    two.write("a record lost on the way");
    let mut lost = 0;
    for _ in 0..4 {
        turn(&mut two.owners);
        lost += two.line.wire().port.take(b).len();
    }
    let stands = |two: &Two| (two.owners.gate().seq(), two.line.wire().tried[&b]);
    let (commit, tried) = stands(&two);
    assert!(lost > 0);
    for (later, more) in [(0, 0), (999, 0), (1, 1)] {
        two.a.later(later);
        (0..3).for_each(|_| drop(turn(&mut two.owners)));
        assert_eq!(stands(&two), (commit, tried + more), "{later} ms");
    }
    two.rest();
    let quiet = (0..20).any(|_| {
        let before = two.line.wire().tried.clone();
        two.settle(1);
        two.line.wire().tried == before
    });
    assert!(quiet);
    let before = stands(&two);
    for _ in 0..4 {
        two.a.later(30_000);
        turn(&mut two.owners);
    }
    assert_eq!(stands(&two), before);

    owner_call(
        &mut two.owners,
        "remove b",
        "machine.remove",
        &MachineArgs { machine: b },
    );
    let before = two.line.wire().tried[&b];
    two.write("a record written after the removal");
    for _ in 0..4 {
        two.a.later(1_000);
        two.settle(1);
    }
    assert_eq!(two.line.wire().tried[&b], before);
    two.joining.close();
    assert!(two.b.a_stored_row_holds(b"a record lost on the way"));
    assert!(
        !two.b
            .a_stored_row_holds(b"a record written after the removal")
    );
}
