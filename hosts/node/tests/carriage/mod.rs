//! The host's loop carries the exchange between machines: two hosts of one vault on two temporary folders, joined by
//! a path in memory and paired the real way, then moved ONLY by `Host::run` (no test here calls `send_to`,
//! `receive` or `piece_for`). Each test proves a promise of the loop.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_a::memory::PutRecordInput;
use core_gate::core_body::part_b::machine::{MachineArgs, ResidenceArgs, ShowLinkArgs};
use core_gate::open::Start;
use core_gate::tick::TickBudget;
use core_gate::types::CallId;
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{MachineClass, MachineId, ResidenceLevel};
use core_pack_api::ActInput;
use core_people::{PersonId, PersonKind};
use core_replica::path::{MemoryPort, Port};
use host_node::outside::SharedPath;
use host_node::{Host, Opening, Turn};
use core_rows::scope::Place;
use proofs_host::{Machine, decode, owner_call};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

mod large_bytes;
mod owes_left_out;
mod read_group;
mod sends_changes;

/// The path between the machines: the driver in memory, which can be taken down as a link that drops, and which
/// counts every send tried to each machine and every message that reached it. Down, it refuses as the real path
/// does (Replica's `replica.peer_unreachable`) and carries nothing.
#[derive(Default)]
struct Wire {
    port: MemoryPort,
    down: bool,
    tried: BTreeMap<MachineId, usize>,
    carried: BTreeMap<MachineId, usize>,
    /// Bytes whose units are spoiled on the way in the next send that carries one (cut short, as a damaged line
    /// would): the receiver refuses them beside the units it takes. Cleared by that send.
    spoil: Option<Vec<u8>>,
    /// The units spoiled so far.
    spoiled: usize,
}

#[derive(Clone, Default)]
pub(super) struct Line(Arc<Mutex<Wire>>);

impl Line {
    fn wire(&self) -> MutexGuard<'_, Wire> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn tried(&self, to: MachineId) -> usize {
        self.wire().tried.get(&to).copied().unwrap_or(0)
    }
    fn carried(&self, to: MachineId) -> usize {
        self.wire().carried.get(&to).copied().unwrap_or(0)
    }
}

impl Port for Line {
    fn send(&mut self, from: MachineId, to: MachineId, units: Vec<Vec<u8>>) -> Result<(), Refusal> {
        let mut wire = self.wire();
        *wire.tried.entry(to).or_default() += 1;
        if wire.down {
            return Err(Refusal::new(core_replica::words::PEER_UNREACHABLE, "the line between the machines is down"));
        }
        *wire.carried.entry(to).or_default() += units.len();
        let units = match wire.spoil.clone() {
            Some(marker) if units.iter().any(|u| u.windows(marker.len()).any(|w| w == marker)) => {
                wire.spoil = None;
                units
                    .into_iter()
                    .map(|u| {
                        if u.first() == Some(&0) && u.windows(marker.len()).any(|w| w == marker) {
                            wire.spoiled += 1;
                            u[..u.len() / 2].to_vec()
                        } else {
                            u
                        }
                    })
                    .collect()
            }
            _ => units,
        };
        wire.port.send(from, to, units)
    }
    fn take(&mut self, at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        self.wire().port.take(at)
    }
}

/// The Owner's machine `a` and a machine `b` paired with it the real way (the Owner shows a link, the joining host
/// answers it, the Owner redeems the answer), one clock for both. Nothing has crossed the path yet.
pub(super) struct Two {
    pub a: Machine,
    pub b: Machine,
    pub owners: Host,
    pub joining: Host,
    pub line: Line,
}

impl Two {
    pub fn paired(opening: impl Fn(Opening) -> Opening) -> Two {
        let line = Line::default();
        let a = Machine::new();
        let b = Machine::beside(&a);
        let path = SharedPath::new(line.clone());
        let mut owners = proofs_host::open(opening(Opening { path: path.clone(), ..a.opening() }));
        let mut joining = proofs_host::open(opening(Opening { path, start: Start::Joining, ..b.opening() }));
        a.at(3_000);
        let people: Vec<(PersonId, PersonKind)> = decode(&owner_call(&mut owners, "who", "people.read", &()).0);
        let link = ShowLinkArgs { reach: Reach::Vault, answer: Some(LinkAnswer { owner: people[0].0, class: MachineClass::Yours }), temporary: None };
        let offer: ChallengeBoundPin = decode(&owner_call(&mut owners, "show link", "machine.show_link", &link).0);
        let answer = joining.answer_pairing(&offer).unwrap_or_else(|refusal| panic!("the joining machine answers: {refusal}"));
        let joined: MachineId = decode(&owner_call(&mut owners, "redeem", "machine.redeem", &answer).0);
        assert_eq!(joined, MachineId(joining.gate().machine()));
        Two { a, b, owners, joining, line }
    }

    pub fn b_id(&self) -> MachineId {
        MachineId(self.joining.gate().machine())
    }

    /// `n` rounds of both loops, one turn each in turn: the units each took from the other (at a, at b). Nothing
    /// either machine hands the other is refused. (The two never come to rest while both tick: LEAD.md, the receipts
    /// of `gate.tick` and `gate.receive` travel, and each one taken is followed by another.)
    pub fn rounds(&mut self, n: usize) -> (usize, usize) {
        let mut took = (0, 0);
        for _ in 0..n {
            let (at_a, at_b) = (turns(&mut self.owners, 1), turns(&mut self.joining, 1));
            let refused: Vec<&Refusal> = at_a.iter().chain(&at_b).flat_map(|turn| &turn.received).flat_map(|(_, report)| &report.refused).collect();
            assert!(refused.is_empty(), "nothing either machine hands the other is refused: {refused:?}");
            let taken = |turns: &[Turn]| turns.iter().flat_map(|turn| &turn.received).map(|(_, report)| report.taken).sum::<usize>();
            took = (took.0 + taken(&at_a), took.1 + taken(&at_b));
        }
        took
    }

    /// The Owner, on `a`, lets `b` hold a full copy of the vault, so that content reaches it.
    pub fn give_b_a_full_copy(&mut self) {
        let args = ResidenceArgs { machine: self.b_id(), level: ResidenceLevel::FullCopy };
        owner_call(&mut self.owners, "a full copy for b", "machine.set_residence", &args);
    }

    /// True when a row of `b`'s Store holds `value`, read with `b`'s host closed.
    pub fn b_holds(self, value: &[u8]) -> bool {
        self.joining.close();
        self.b.a_stored_row_holds(value)
    }
}

/// `n` turns of a host's own loop with no sleep between them: what each turn did.
pub(super) fn turns(host: &mut Host, n: usize) -> Vec<Turn> {
    let mut done = Vec::new();
    host.run(TickBudget::default(), Duration::ZERO, |turn| {
        done.push(turn.clone());
        done.len() < n
    });
    done
}

/// The world the tests' records are written in.
pub(super) fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.carriage"), &[b"home"]))
}

/// The Owner writes a record of `text` in [`home`] on `host`.
pub(super) fn write_record(host: &mut Host, text: &str) {
    let record = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: BTreeMap::new(),
        source: core_rows::memory::Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: text.bytes().map(|b| b.wrapping_add(1)).collect(),
    };
    let input = ActInput { place: Some(home()), args: postcard::to_allocvec(&record).expect("plain data"), ..ActInput::default() };
    let answer = host.call_with_this_machines_key(CallId::of(&[text.as_bytes()]), Name::new("memory.put_record"), input.encode(), home()).expect("the Owner's machine");
    proofs_host::done(answer, &Name::new("memory.put_record"));
}

/// Piece 1, the promise: after the pairing the two loops alone carry the vault to the joining machine and its rows
/// back, and a record the Owner then writes on the first machine is in the second machine's Store.
#[test]
fn the_two_loops_alone_carry_the_vault_both_ways_and_a_record_written_on_one_is_on_the_other() {
    let mut two = Two::paired(|opening| opening);
    let (at_a, at_b) = two.rounds(4);
    assert!(at_b > 0 && at_a > 0, "each machine took rows of the other in: (at a, at b) = {:?}", (at_a, at_b));
    let (here, there) = (two.owners.gate().open_report().expect("the report"), two.joining.gate().open_report().expect("the report"));
    assert!(there.joined && there.vault == here.vault, "the joining machine holds the same vault");

    two.give_b_a_full_copy();
    two.a.later(100);
    write_record(&mut two.owners, "a record the loop carried to the second machine");
    let (_, at_b) = two.rounds(3);
    assert!(at_b > 0, "the second machine took the record in");
    assert!(two.b_holds(b"a record the loop carried to the second machine"));
}

/// Piece 3, the promise: while the path refuses, nothing is lost and the loop does not spin. The first machine
/// tries once, then waits out a pause that doubles from 1 s to its bound, 60 s (`Carriage::default`); when the path
/// is back, the record written meanwhile reaches the second machine.
#[test]
fn a_path_that_refuses_loses_nothing_and_the_pause_between_tries_doubles_to_its_bound() {
    let mut two = Two::paired(|opening| opening);
    two.rounds(4);
    two.give_b_a_full_copy();
    two.line.wire().down = true;
    let b = two.b_id();
    two.a.later(100);
    write_record(&mut two.owners, "a record written while the path was down");
    let before = two.line.tried(b);
    turns(&mut two.owners, 6);
    assert_eq!(two.line.tried(b), before + 1, "one try, then six turns at the same moment wait out the pause");

    let mut pauses = Vec::new();
    for _ in 0..9 {
        let tried = two.line.tried(b);
        let mut waited = 0;
        while two.line.tried(b) == tried {
            assert!(waited <= 60_000, "a try comes within the bound");
            two.a.later(250);
            waited += 250;
            turns(&mut two.owners, 1);
        }
        assert_eq!(two.line.tried(b), tried + 1, "one try when the pause is over");
        pauses.push(waited);
    }
    assert_eq!(pauses, [1_000, 2_000, 4_000, 8_000, 16_000, 32_000, 60_000, 60_000, 60_000]);

    two.line.wire().down = false;
    two.a.later(60_000);
    two.rounds(3);
    assert!(two.b_holds(b"a record written while the path was down"), "nothing was lost");
}

/// F28 of the batch read of M1, the promise: this machine's progress with another machine moves on that machine's
/// word that its Gate applied the units, never on the path's taking them. The second machine is stopped while the
/// Owner writes a record on the first: the path takes the first machine's units and they are lost before the second
/// machine's loop had them. With no new commit, the first machine hands the same units again when its wait for the
/// word is over (1 s, not sooner); the second machine, back, applies them and says so, and then nothing is handed
/// again at that commit: a pair at rest stays at rest.
#[test]
fn units_lost_before_the_other_machine_applied_them_are_handed_again_at_the_same_commit_until_it_says_so() {
    let mut two = Two::paired(|opening| opening);
    two.rounds(4);
    two.give_b_a_full_copy();
    let b = two.b_id();
    two.a.later(100);
    write_record(&mut two.owners, "a record lost on the way and handed again");
    let mut lost = 0;
    for _ in 0..4 {
        turns(&mut two.owners, 1);
        lost += two.line.wire().port.take(b).len();
    }
    assert!(lost > 0, "the path took the first machine's units for the second, and they are lost");
    let (commit, tried) = (two.owners.gate().seq(), two.line.tried(b));

    turns(&mut two.owners, 3);
    two.a.later(999);
    turns(&mut two.owners, 3);
    assert_eq!((two.owners.gate().seq(), two.line.tried(b)), (commit, tried), "while the wait for the other machine's word lasts, nothing is handed again");
    two.a.later(1);
    turns(&mut two.owners, 3);
    assert_eq!((two.owners.gate().seq(), two.line.tried(b)), (commit, tried + 1), "the same units are handed again at the same commit, once");
    assert!(two.line.wire().port.waiting_for(b) > 0, "the path holds them for the second machine");

    let a = MachineId(two.owners.gate().machine());
    let rest = (0..12).any(|_| {
        let tried = (two.line.tried(a), two.line.tried(b));
        two.rounds(1);
        tried == (two.line.tried(a), two.line.tried(b))
    });
    assert!(rest, "the pair comes to rest: a round in which neither machine hands the other anything");
    let (commit, tried) = (two.owners.gate().seq(), two.line.tried(b));
    for _ in 0..8 {
        two.a.later(30_000);
        turns(&mut two.owners, 1);
    }
    assert_eq!((two.owners.gate().seq(), two.line.tried(b)), (commit, tried), "units the other machine said it applied are not handed again");
    assert!(two.b_holds(b"a record lost on the way and handed again"), "nothing was lost");
}

/// Piece 4, the promise: a machine removed after its pairing is handed nothing more, though its loop and the
/// Owner's go on and the Owner writes. While it is in, the same loop hands it what the Owner writes.
#[test]
fn a_machine_removed_after_its_pairing_is_handed_nothing_more() {
    let mut two = Two::paired(|opening| opening);
    two.rounds(4);
    two.give_b_a_full_copy();
    let b = two.b_id();
    let carried = two.line.carried(b);
    two.a.later(100);
    write_record(&mut two.owners, "a record written while the machine was in");
    two.rounds(3);
    assert!(two.line.carried(b) > carried, "while it is in, the loop hands it what the Owner writes");

    two.a.later(100);
    owner_call(&mut two.owners, "remove b", "machine.remove", &MachineArgs { machine: b });
    let carried = two.line.carried(b);
    write_record(&mut two.owners, "a record written after the machine was removed");
    for _ in 0..6 {
        two.a.later(1_000);
        turns(&mut two.owners, 1);
        turns(&mut two.joining, 1);
    }
    assert_eq!(two.line.carried(b), carried, "nothing reached the removed machine after its removal");
    two.joining.close();
    assert!(two.b.a_stored_row_holds(b"a record written while the machine was in"));
    assert!(!two.b.a_stored_row_holds(b"a record written after the machine was removed"));
}

/// Piece 5, the door of the base host as it ships (no path, `NoPath`): the loop turns as before, a turn hands
/// nothing to anyone and costs no refusal, and the program prints no error line.
#[test]
fn with_no_path_the_loop_turns_as_before_and_a_turn_costs_no_error() {
    let m = Machine::new();
    let mut host = m.open();
    for turn in turns(&mut host, 5) {
        assert!(turn.received.is_empty() && turn.sent.is_empty() && turn.tick.refused.is_empty(), "a quiet turn: {turn:?}");
    }
    host.close();
    let output = super::program(&m.data(), &m.keys(), "3");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "no error line: {output:?}");
}
