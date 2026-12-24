//! A resident's own timers in a real vault, by the test's own clock: `dispatch` beside `timers`, a project the resident
//! works at, and no model. A wake is read where `dispatch` keeps it.

use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::RowKey;
use forms_dispatch::Cause;
use pack_agent_dispatch::kinds::CURSOR;
use pack_timers::forms::{ArmArgs, ChangeArgs, State, TimerList, TimerRef, TimerSeen, TimerSet};
use pack_timers::{PACK, body, declaration, keys, verbs, words};
use proofs_host::{Build, LetIn, SettingPlace, Vault, log_place, refused};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

/// The wakes among the rows of `dispatch.cursor`, as that pack writes them.
#[derive(Debug, Serialize, Deserialize)]
enum CursorRow {
    Wake(Wake),
}

#[derive(Debug, Serialize, Deserialize)]
struct Wake {
    wake: Id,
    agent: Id,
    cause: Cause,
    line: Option<RowKey>,
    class: Option<u8>,
    job: Option<u8>,
    from: Option<RowKey>,
    woken_by: Id,
    woken_at: Moment,
    place: Place,
}

struct Home {
    vault: Vault,
    /// The project the resident works at.
    desk: Place,
    resident: LetIn,
}

impl Home {
    fn new() -> Home {
        let build = Build::default()
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
            .with_pack(declaration(), body());
        let mut vault = Vault::open(build);
        vault.install(&pack_agent_dispatch::declaration());
        vault.install(&declaration());
        let desk = vault.start_project("desk", log_place().world);
        let resident = vault.let_in_agent("resident", Some(desk));
        vault.name_agent(resident.person);
        Home {
            vault,
            desk,
            resident,
        }
    }

    /// A call of the resident's at its desk, done.
    fn call<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        let resident = Some(self.resident.key);
        self.vault.done_by(resident, verb, args, self.desk)
    }

    fn arm(&mut self, words: &str, when: Trigger) -> TimerSet {
        self.call(verbs::ARM, &arm_args(words, when))
    }

    fn turn(&mut self, verb: Name, timer: Id) -> TimerSet {
        self.call(verb, &TimerRef { timer })
    }

    fn read(&mut self, timer: Id) -> TimerSeen {
        self.call(verbs::READ, &TimerRef { timer })
    }

    /// The word the resident's call at its desk is refused with.
    fn refused<T: Serialize>(&mut self, verb: Name, args: &T) -> Name {
        let answer = self
            .vault
            .call_as(&self.resident.key, verb, args, self.desk);
        refused(answer).word
    }

    /// Every wake there is, the first one first. The vault is closed for it and opened again: a stop and a start.
    fn wakes(&mut self) -> Vec<Wake> {
        let rows = self.vault.rows_and_reopen().into_iter();
        let mut wakes: Vec<Wake> = rows
            .filter(|(key, _)| key.table == CURSOR && key.key.ends_with(b"/wake"))
            .map(|(_, row)| row.read_in_form::<CursorRow>())
            .map(|read| read.expect("a wake reads as its form"))
            .map(|CursorRow::Wake(wake)| wake)
            .collect();
        wakes.sort_by_key(|wake| wake.woken_at);
        wakes
    }

    /// When each wake's occurrence was due: the end of the key of the row it names as its cause.
    fn rung(&mut self) -> Vec<Moment> {
        let due = |wake: &Wake| {
            let due = wake.cause.row.key.last_chunk().expect("a moment");
            Moment(u64::from_be_bytes(*due))
        };
        self.wakes().iter().map(due).collect()
    }
}

fn arm_args(words: &str, when: Trigger) -> ArmArgs {
    let words = words.to_string();
    ArmArgs { words, when }
}

fn every(period_ms: u64, first: u64) -> Trigger {
    let first = Some(Moment(first));
    Trigger::Every { period_ms, first }
}

#[test]
fn a_timer_once_at_a_moment_wakes_its_armer_once_with_its_words() {
    let mut home = Home::new();
    let at = Moment(home.vault.now() + HOUR);
    let armed = home.arm("water the lemon tree", Trigger::At(at));
    assert_eq!(armed.next_due, Some(at));

    home.vault.tick_after(HOUR / 2);
    assert!(home.vault.open_asks().is_empty() && home.wakes().is_empty());

    // Due. The wake is work a pack starts by itself, and the Owner has not said that such work never asks: it waits for
    // his yes.
    home.vault.tick_after(HOUR / 2);
    assert!(home.wakes().is_empty());
    home.vault.confirm_the_one_open_ask();

    let wakes = home.wakes();
    let [wake] = wakes.as_slice() else {
        panic!("one wake: {wakes:?}")
    };
    assert_eq!(wake.agent, home.resident.person.0);
    assert_eq!(wake.woken_by, pack_holder(&PACK).id);
    // It names the timer, by its own row, and the timer has the words.
    assert_eq!(wake.from, Some(RowKey::by_id(TABLE_ENTITY, armed.timer)));
    let timer = home.read(armed.timer);
    assert_eq!(timer.words, "water the lemon tree");
    assert_eq!(timer.next_due, None);
    let last = timer.last.expect("it has fired");
    assert_eq!((last.due, last.woken), (at, true));

    home.vault.tick_after(DAY);
    home.vault.ticks(4);
    assert_eq!(home.wakes().len(), 1);
}

#[test]
fn a_timer_every_period_across_a_stop_and_start_fires_by_the_late_rule_never_twice() {
    let mut home = Home::new();
    let first = home.vault.now() + HOUR;
    let due = |n| Moment(first + n * HOUR);
    let timer = home.arm("look at the queue", every(HOUR, first)).timer;

    // The Owner's no is for one occurrence, and the timer goes on.
    home.vault.tick_after(HOUR);
    home.vault.refuse_the_one_open_ask();
    home.vault.ticks(8);
    let after_the_no = home.read(timer);
    let last = after_the_no.last.expect("it has fired");
    assert_eq!((last.due, last.woken), (due(0), false));
    assert_eq!(after_the_no.next_due, Some(due(1)));

    home.vault.never_ask_for_reversible_work();
    home.vault.tick_after(HOUR);
    assert_eq!(home.rung(), [due(1)]);

    // Stopped over the next four of its times. Up again, it fires late, once for them all, and goes on at its own
    // times.
    home.vault.close();
    home.vault.machine.later(4 * HOUR + HOUR / 2);
    home.vault.reopen();
    home.vault.ticks(4);
    assert_eq!(home.rung(), [due(1), due(2)]);
    assert_eq!(home.read(timer).next_due, Some(due(6)));

    // Another stop and start fires nothing again.
    home.vault.ticks(4);
    assert_eq!(home.rung(), [due(1), due(2)]);
    home.vault.tick_after(HOUR);
    assert_eq!(home.rung(), [due(1), due(2), due(6)]);
}

#[test]
fn a_paused_timer_does_not_fire_and_a_disarmed_one_is_not_listed_as_due() {
    let mut home = Home::new();
    let at = Moment(home.vault.now() + HOUR);
    let once = home.arm("call the bank", Trigger::At(at)).timer;

    // Paused while its wake waits for the Owner: his yes then wakes nobody.
    home.vault.tick_after(HOUR);
    home.turn(verbs::PAUSE, once);
    home.vault.confirm_the_one_open_ask();

    home.vault.never_ask_for_reversible_work();
    let hourly = every(HOUR, home.vault.now() + HOUR);
    let hourly = home.arm("stretch", hourly).timer;
    home.turn(verbs::DISARM, hourly);
    home.vault.tick_after(DAY);
    assert!(home.wakes().is_empty());
    let list: TimerList = home.call(verbs::LIST, &());
    let listed = list.timers.iter().map(|t| (t.timer, t.state, t.next_due));
    assert_eq!(listed.collect::<Vec<_>>(), [(once, State::Paused, None)]);

    // Only its armer turns it.
    let other = home.vault.let_in("other", Some(home.desk)).key;
    let resume = TimerRef { timer: once };
    let answer = home
        .vault
        .call_as(&other, verbs::RESUME, &resume, home.desk);
    assert_eq!(refused(answer).word, words::NOT_YOURS);

    // Set going again, it is due at once for the moment it missed, and rings once.
    let resumed = home.turn(verbs::RESUME, once);
    home.vault.tick_after(DAY);
    assert_eq!(home.rung(), [resumed.next_due.expect("it is due")]);
}

#[test]
fn one_read_lists_every_timer_of_a_place_with_next_due_and_last_firing() {
    let mut home = Home::new();
    home.vault.never_ask_for_reversible_work();
    let shed = home.vault.start_project("shed", log_place().world);
    let owner = home.vault.owner_person().0;
    let resident = home.resident.person.0;
    let start = home.vault.now();

    let once = home.arm("take out the bins", Trigger::At(Moment(start + HOUR)));
    let queue = home.arm("look at the queue", every(HOUR, start + HOUR));
    // 09:30 in Kolkata is 04:00 UTC, and the test's clock starts at 1970-01-01T00:00 UTC.
    let morning = Trigger::Civil {
        hour: 9,
        minute: 30,
        zone: "Asia/Kolkata".to_string(),
        days: Vec::new(),
    };
    let blinds = arm_args("open the blinds", morning);
    let blinds: TimerSet = home.vault.owner(verbs::ARM, &blinds, home.desk);
    let roof = arm_args("look at the roof", every(DAY, start + DAY));
    let roof: TimerSet = home.vault.owner(verbs::ARM, &roof, shed);
    home.vault.tick_after(HOUR);
    let change = ChangeArgs {
        timer: queue.timer,
        words: Some("look at the long queue".to_string()),
        when: Some(every(HOUR, start + 3 * HOUR)),
    };
    let _: TimerSet = home.call(verbs::CHANGE, &change);

    let line = |t: &TimerSeen| {
        let last = t.last.map(|last| (last.due.0, last.woken));
        let next = t.next_due.map(|next| next.0);
        (t.timer, t.armer, t.words.clone(), next, last)
    };
    let rang = Some((start + HOUR, true));
    let desk = [
        (
            queue.timer,
            resident,
            "look at the long queue".to_string(),
            Some(start + 3 * HOUR),
            rang,
        ),
        (
            blinds.timer,
            owner,
            "open the blinds".to_string(),
            Some(4 * HOUR),
            None,
        ),
        (
            once.timer,
            resident,
            "take out the bins".to_string(),
            None,
            rang,
        ),
    ];
    let list: TimerList = home.call(verbs::LIST, &());
    assert_eq!(list.timers.iter().map(line).collect::<Vec<_>>(), desk);

    // From a wider place the same read shows what stands inside it.
    let list: TimerList = home.vault.owner(verbs::LIST, &(), log_place());
    assert_eq!(list.timers.len(), 4);
    let at_the_shed = list.timers.iter().find(|t| t.place == shed);
    assert_eq!(at_the_shed.map(|t| t.timer), Some(roof.timer));
}

#[test]
fn no_bound_on_count_or_period_by_default_and_a_place_setting_may_set_one() {
    let mut home = Home::new();
    let tomorrow = home.vault.now() + DAY;
    let often = arm_args("count", every(1, tomorrow));
    let armed: Vec<TimerSet> = (0..40).map(|_| home.call(verbs::ARM, &often)).collect();

    let Axis::One(project) = home.desk.project else {
        panic!("the desk is a project")
    };
    for (key, value) in [(keys::COUNT_MAX, 40), (keys::PERIOD_MIN_MS, 3_600_000)] {
        let place = SettingPlace::Project(project);
        let value = Value::Int(value);
        let bound = SlotValue { key, place, value };
        let set = home.vault.owner_answer(SET, &bound, home.desk);
        home.vault.done_or_confirmed(set, &SET);
    }

    assert_eq!(home.refused(verbs::ARM, &often), words::PERIOD_TOO_SHORT);
    let oftener = ChangeArgs {
        timer: armed[0].timer,
        words: None,
        when: Some(every(HOUR - 1, tomorrow)),
    };
    assert_eq!(
        home.refused(verbs::CHANGE, &oftener),
        words::PERIOD_TOO_SHORT
    );
    let hourly = arm_args("count", every(HOUR, tomorrow));
    assert_eq!(home.refused(verbs::ARM, &hourly), words::TOO_MANY);
    // One disarmed makes room for one.
    home.turn(verbs::DISARM, armed[0].timer);
    let _: TimerSet = home.call(verbs::ARM, &hourly);
    assert_eq!(home.refused(verbs::ARM, &hourly), words::TOO_MANY);

    // The bounds are that place's own.
    let shed = home.vault.start_project("shed", log_place().world);
    let _: TimerSet = home.vault.owner(verbs::ARM, &often, shed);
}
