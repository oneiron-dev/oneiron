//! Each entry of `talk.wake.clock` is the clock of ONE exact place. Three companies live in one world, one at the whole of
//! it and two at projects of their own: each is woken, through the guarded read and take, by its own entry alone.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_a::memory::DELETE;
use core_gate::types::CallAnswer;
use core_pack_api::decls::setting::place_key;
use core_pack_api::rows::memory::TABLE_ENTITY;
use laboratory::*;
use pack_talk::placed::*;
use pack_talk::{keys, kinds, verbs, words};
use serde_json::{Map, json};

/// A company at one exact place: its room there, its lead, and the carrier the Owner placed its wakes with.
#[derive(Clone, Copy)]
struct Company {
    name: &'static str,
    room: Room,
    lead: LetIn,
    carrier: LetIn,
}

impl Company {
    /// The key of its place in the Owner's maps: a whole world's is its bare id, as it always was.
    fn key(&self) -> String {
        let place = self.room.place;
        match place.project {
            Axis::Whole => place.world.to_hex(),
            Axis::One(_) => place_key(&place),
        }
    }

    /// What a read says while the wake its lead set is due.
    fn due(&self) -> String {
        format!("due now: the wake the lead set: the pages of {}", self.name)
    }
}

/// A clock's entry: the company, the seconds between two starts and the starts of one hour.
type Entry = (String, u64, u64);

struct House {
    lab: Lab,
    world: Company,
    a: Company,
    b: Company,
}

impl House {
    /// Each company has a wake that is due, the Owner's `resumed` and a carrier placed with it, and no clock yet. The
    /// world's is the oldest: what the others write inside the world is newer than all of its own.
    fn open() -> House {
        let mut lab = Lab::open();
        let home = lab.room;
        let projects = ["a", "b"].map(|name| lab.vault.start_project(name, home.place.world));
        let [a, b] = projects.map(|place| lab.make_room(place));
        let [world, a, b] = [("the world", home), ("a", a), ("b", b)].map(|(name, room)| {
            lab.enter(room);
            let lead = lab.lead(&format!("the lead of {name}"));
            let carrier = lab.carrier(&format!("the carrier of {name}"));
            Company {
                name,
                room,
                lead,
                carrier,
            }
        });
        let mut house = House { lab, world, a, b };
        let mut placed = Map::new();
        for company in [world, a, b] {
            house.sets_its_wake(company);
            house.says(company, "resumed");
            let binding = json!({"room": company.room.id, "lead": company.lead.person,
                "carrier": company.carrier.person, "workload": id("workload"),
                "authority": id("authority")});
            placed.insert(company.key(), binding);
        }
        house.lab.set(keys::WAKE_PLACEMENT, placed.into());
        house
    }

    /// The Owner's clock holds these entries and no other.
    fn enrol(&mut self, entries: &[Entry]) {
        let limits = |(key, gap_s, per_hour): &Entry| {
            let limits = json!({"gap_s": gap_s, "per_hour": per_hour, "deadline_s": 300});
            (key.clone(), limits)
        };
        let clock: Map<_, _> = entries.iter().map(limits).collect();
        self.lab.set(keys::WAKE_CLOCK, clock.into());
    }

    fn sets_its_wake(&mut self, company: Company) {
        self.lab.enter(company.room);
        let why = format!("the next wake's reason: the pages of {}", company.name);
        let by = Some(company.lead.key);
        self.lab.note(by, "wake not before 1", &["wake"], &why);
    }

    fn says(&mut self, company: Company, word: &str) {
        self.lab.enter(company.room);
        self.lab.say_wakes(None, word);
    }

    /// The next call is made at this moment.
    fn at(&mut self, ms: u64) {
        assert!(self.lab.vault.now() <= ms - 10, "a clock goes forward");
        self.lab.vault.machine.at(ms - 10);
    }

    fn read(&mut self, company: Company) -> GuardedWake {
        self.lab.enter(company.room);
        let args = encode_read_args(&self.lab.wake_args(company.lead.person.0));
        let (at, by) = (company.room.place, Some(company.carrier.key));
        let answer = self.lab.call_raw(at, by, verbs::WAKE_READ, args);
        decode(&done(answer, &verbs::WAKE_READ).0)
    }

    fn take(&mut self, company: Company, action: Action) -> CallAnswer {
        self.lab.enter(company.room);
        let args = encode_take_args(&self.lab.wake_args(company.lead.person.0), &action);
        let (at, by) = (company.room.place, Some(company.carrier.key));
        self.lab.call_raw(at, by, verbs::WAKE_TAKE, args)
    }

    /// The company's clock strikes now: its carrier reads the wake and claims it, whatever the read admits. `Some`: the
    /// moment its lead was woken, for the wake it had set; the turn ends at once and the lead sets its next wake.
    fn wakes(&mut self, company: Company) -> Option<u64> {
        let read = self.read(company);
        let clock = read.line.clock.as_ref();
        let token = clock.and_then(|clock| clock.due_token.clone());
        let control = clock.map(|clock| clock.stop_revision.clone());
        let win = win(self.lab.vault.now());
        let claim = Claim {
            place: company.room.place,
            prior: read.line.takes,
            token: token.unwrap_or_default(),
            entry: None,
            control: control.unwrap_or_default(),
            revision: read.revision,
            win,
        };
        let claimed = self.take(company, Action::Claim(claim));
        if !read.admitted {
            assert_eq!(word(claimed), words::SHAPE_REFUSED);
            return None;
        }
        assert_eq!(read.line.line, company.due());
        let (output, receipt) = done(claimed, &verbs::WAKE_TAKE);
        let won: GuardedWake = decode(&output);
        assert_eq!((won.line.taken, won.active), (true, Some(win)));
        let start = receipt.at.0;
        let outcome = Outcome::Ended {
            started_ms: start,
            ended_ms: start,
            empty_tree: true,
            complete: true,
            turn: None,
            repo: None,
        };
        let finish = Action::Finish(Finish { win, outcome });
        done(self.take(company, finish), &verbs::WAKE_TAKE);
        self.sets_its_wake(company);
        Some(start)
    }

    /// No clock wakes the company, now or an hour on: what is due stays due by hand, and `why` follows the line.
    fn is_by_hand(&mut self, company: Company, why: &str) {
        for _ in 0..2 {
            assert_eq!(self.wakes(company), None, "{}", company.name);
            self.lab.vault.machine.later(3_600_000);
        }
        let guarded = self.read(company).line;
        let plain = self.lab.wake(None, company.lead.person.0);
        for read in [guarded, plain] {
            let told = (read.line, read.clock);
            assert_eq!(told, (format!("{}{why}", company.due()), None));
        }
    }
}

fn win(at: u64) -> Win {
    let [order, key, machine, generation, session] =
        ["order", "key", "machine", "generation", "session"].map(|of| id(&format!("{of} {at}")));
    Win {
        order,
        key,
        machine,
        generation,
        session,
    }
}

/// (a) Two companies at their own projects of one world: each is woken at its own gap and counts its own starts.
#[test]
fn each_company_is_woken_at_its_own_gap() {
    let mut h = House::open();
    let (a, b) = (h.a, h.b);
    h.enrol(&[(a.key(), 60, 9), (b.key(), 90, 2)]);
    let first_a = h.wakes(a).unwrap();
    let first_b = h.wakes(b).unwrap();
    h.at(first_a + 59_980);
    assert_eq!(h.wakes(a), None);
    h.at(first_a + 60_000);
    assert!(h.wakes(a).is_some());
    h.at(first_b + 61_000);
    assert_eq!(h.wakes(b), None, "A's gap is not B's");
    h.at(first_b + 89_980);
    assert_eq!(h.wakes(b), None);
    h.at(first_b + 90_000);
    let second_b = h.wakes(b).unwrap();
    h.at(second_b + 90_000);
    assert_eq!(h.wakes(b), None, "B has had its two starts of this hour");
    assert!(h.wakes(a).is_some(), "A has not had its nine");

    let slots = h.lab.rows(&kinds::WAKE_SLOT);
    let held: Vec<_> = slots
        .iter()
        .map(|(key, row)| (key.clone(), row.place))
        .collect();
    let mut own = [a, b].map(|of| (slot_key_at(&of.room.place), of.room.place));
    own.sort();
    assert_eq!(held, own);
}

/// (b) Only A has an entry: it wakes neither B nor the company of the world, also where A's own place shows their rooms.
#[test]
fn the_entry_of_a_project_wakes_no_other_place() {
    let mut h = House::open();
    let (world, a, b) = (h.world, h.a, h.b);
    h.enrol(&[(a.key(), 60, 9)]);
    for other in [b, world] {
        h.is_by_hand(other, "");
        let from_a = Room {
            place: a.room.place,
            ..other.room
        };
        h.lab.enter(from_a);
        let read = h.lab.wake(None, other.lead.person.0);
        assert_eq!(read.clock, None, "{read:?}");
    }
    assert!(h.wakes(a).is_some());
}

/// (c) Only the whole world has an entry: it wakes no company at a project inside it.
#[test]
fn the_entry_of_a_world_wakes_no_project_inside_it() {
    let mut h = House::open();
    let (world, a, b) = (h.world, h.a, h.b);
    h.enrol(&[(world.key(), 60, 9)]);
    for company in [a, b] {
        h.is_by_hand(company, "");
    }
    assert!(h.wakes(world).is_some());
}

/// (d) A's entry is taken out: its clock stops, and B's goes on.
#[test]
fn an_entry_taken_out_stops_its_own_clock_alone() {
    let mut h = House::open();
    let (a, b) = (h.a, h.b);
    h.enrol(&[(a.key(), 60, 9), (b.key(), 60, 9)]);
    assert!(h.wakes(a).is_some());
    let start = h.wakes(b).unwrap();
    h.enrol(&[(b.key(), 60, 9)]);
    h.at(start + 60_000);
    assert!(h.wakes(b).is_some());
    h.is_by_hand(a, "");
    assert!(h.wakes(b).is_some());
}

/// (e) The whole world is woken as it was with the one entry of before: the same read, the same gap, and shut by a note
/// removed after the Owner's resume. A second entry beside it changes nothing.
#[test]
fn a_second_entry_changes_nothing_for_the_whole_world() {
    let mut h = House::open();
    let (world, a) = (h.world, h.a);
    let own = (world.key(), 60, 9);
    h.enrol(std::slice::from_ref(&own));
    let alone = h.read(world);
    assert!(alone.admitted);
    h.enrol(&[own, (a.key(), 90, 2)]);
    assert_eq!(h.read(world), alone);
    let first = h.wakes(world).unwrap();
    h.at(first + 59_980);
    assert_eq!(h.wakes(world), None);
    h.at(first + 60_000);
    assert!(h.wakes(world).is_some());

    // The mark of a removed note keeps no place: it shuts every enrolled place of the world, until the Owner's resume there.
    let gone = h
        .lab
        .note(None, "the totals", &["ledger"], "the totals of the week");
    let row = RowKey::by_id(TABLE_ENTITY, gone);
    h.lab.owner_placed(DELETE, world.room.place, &row);
    h.lab.vault.machine.later(90_000);
    for company in [world, a] {
        assert_eq!(h.read(company).line.line, "paused");
    }
    h.says(a, "resumed");
    assert!(h.wakes(a).is_some());
    assert_eq!(h.read(world).line.line, "paused");
    h.says(world, "resumed");
    assert!(h.wakes(world).is_some());
}

/// (f) Two spellings of one place in the map, or one that is not read: that place has no clock and its answers say why.
/// Every other place is woken.
#[test]
fn a_place_spelled_twice_has_no_clock_and_says_why() {
    let mut h = House::open();
    let (world, a, b) = (h.world, h.a, h.b);
    let each = |of: Company| (of.key(), 60, 9);
    let twice = "; no clock: two spellings of this place in talk.wake.clock";
    let misspelled = "; no clock: a misspelled key of this place in talk.wake.clock";
    let whole = place_key(&world.room.place);
    let capital = a.key().replace('*', "Whole");
    for (wrong, others, entries, why) in [
        (a, [world, b], vec![a.key(), capital.clone()], twice),
        (world, [a, b], vec![world.key(), whole], twice),
        (a, [world, b], vec![capital], misspelled),
    ] {
        let mut clock: Vec<Entry> = entries.into_iter().map(|key| (key, 60, 9)).collect();
        clock.extend(others.map(each));
        h.enrol(&clock);
        h.is_by_hand(wrong, why);
        for other in others {
            assert!(
                h.wakes(other).is_some(),
                "{} beside {}",
                other.name,
                wrong.name
            );
        }
    }
}

/// The Owner's word on the wakes at a project is that company's own, as its lead's timers are: the world around it and
/// its neighbour are woken as before.
#[test]
fn a_pause_at_a_project_stops_that_company_alone() {
    let mut h = House::open();
    let (world, a, b) = (h.world, h.a, h.b);
    h.enrol(&[world, a, b].map(|of| (of.key(), 60, 9)));
    h.says(a, "paused");
    assert_eq!(h.wakes(a), None);
    assert_eq!(h.read(a).line.line, "paused");
    for company in [world, b] {
        assert!(h.wakes(company).is_some(), "{}", company.name);
    }
}
