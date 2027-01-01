//! Dispatch omits the sender in its inbox, so read the wake cursor to check provenance.
mod watch;
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, pack_holder};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::RowKey;
use forms_dispatch::Cause;
use pack_agent_dispatch::{effects::RUN_ROWS, kinds::CURSOR};
use pack_timers::forms::{
    ArmArgs, ArmWatchArgs, ChangeArgs, State, TimerList, TimerRef, TimerSet, WatchAnswer,
    WatchLanguage,
};
use pack_timers::{PACK, declaration, keys, verbs, words};
use proofs_host::{SettingPlace, Vault, log_place, refused};
use serde::{Deserialize, Serialize};
use watch::*;

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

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

fn wakes_in(vault: &mut Vault) -> Vec<Wake> {
    let rows = vault.rows_and_reopen().into_iter();
    let mut wakes: Vec<Wake> = rows
        .filter(|(key, _)| key.table == CURSOR && key.key.ends_with(b"/wake"))
        .map(|(_, row)| row.read_in_form::<CursorRow>())
        .map(|read| read.expect("a wake reads as its form"))
        .map(|CursorRow::Wake(wake)| wake)
        .collect();
    wakes.sort_by_key(|wake| wake.woken_at);
    wakes
}

impl Home {
    fn assert_single_wake(&mut self, timer: Id) {
        let wakes = wakes_in(&mut self.vault);
        let [wake] = wakes.as_slice() else {
            panic!("one wake expected, got {wakes:?}")
        };
        assert_eq!(wake.agent, self.resident.person.0);
        assert_eq!(wake.woken_by, pack_holder(&PACK).id);
        assert_eq!(wake.from, Some(RowKey::by_id(TABLE_ENTITY, timer)));
    }

    fn rung(&mut self) -> Vec<Moment> {
        let due = |wake: &Wake| {
            let due = wake.cause.row.key.last_chunk().expect("a moment");
            Moment(u64::from_be_bytes(*due))
        };
        wakes_in(&mut self.vault).iter().map(due).collect()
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
    let mut home = Home::open(Setup::Alarms);
    let at = home.due();
    let armed = home.arm("water the lemon tree", Trigger::At(at));
    assert_eq!(armed.next_due, Some(at));

    home.vault.tick_after(HOUR / 2);
    assert!(home.vault.open_asks().is_empty() && wakes_in(&mut home.vault).is_empty());

    home.vault.tick_after(HOUR / 2);
    assert!(home.vault.open_asks().is_empty());

    home.assert_single_wake(armed.timer);
    let timer = home.read(armed.timer);
    assert_eq!(timer.words, "water the lemon tree");
    assert_eq!(timer.next_due, None);
    let last = timer.last.expect("it has fired");
    assert_eq!((last.due, last.woken), (at, true));

    home.vault.tick_after(DAY);
    home.vault.ticks(4);
    assert_eq!(wakes_in(&mut home.vault).len(), 1);
}

#[test]
fn a_timer_every_period_across_a_stop_and_start_fires_by_the_late_rule_never_twice() {
    let mut home = Home::open(Setup::Alarms);
    let ask_row = home
        .vault
        .always_ask_for_effect_of(RUN_ROWS, pack_holder(&PACK).id);
    let first = home.vault.now() + HOUR;
    let due = |n| Moment(first + n * HOUR);
    let timer = home.arm("look at the queue", every(HOUR, first)).timer;

    home.vault.tick_after(HOUR);
    home.vault.refuse_the_one_open_ask();
    home.vault.ticks(8);
    let after_the_no = home.read(timer);
    let last = after_the_no.last.expect("it has fired");
    assert_eq!((last.due, last.woken), (due(0), false));
    assert_eq!(after_the_no.next_due, Some(due(1)));

    home.vault.take_back_mode_row(ask_row);
    home.vault.tick_after(HOUR);
    assert_eq!(home.rung(), [due(1)]);

    home.vault.close();
    home.vault.machine.later(4 * HOUR + HOUR / 2);
    home.vault.reopen();
    home.vault.ticks(4);
    assert_eq!(home.rung(), [due(1), due(2)]);
    assert_eq!(home.read(timer).next_due, Some(due(6)));

    home.vault.ticks(4);
    assert_eq!(home.rung(), [due(1), due(2)]);
    home.vault.tick_after(HOUR);
    assert_eq!(home.rung(), [due(1), due(2), due(6)]);
}

#[test]
fn a_paused_timer_does_not_fire_and_a_disarmed_one_is_not_listed_as_due() {
    let mut home = Home::open(Setup::Alarms);
    let ask_row = home
        .vault
        .always_ask_for_effect_of(RUN_ROWS, pack_holder(&PACK).id);
    let at = home.due();
    let once = home.arm("call the bank", Trigger::At(at)).timer;

    home.vault.tick_after(HOUR);
    home.turn(verbs::PAUSE, once);
    home.vault.confirm_the_one_open_ask();

    home.vault.take_back_mode_row(ask_row);
    let hourly = every(HOUR, home.vault.now() + HOUR);
    let hourly = home.arm("stretch", hourly).timer;
    home.turn(verbs::DISARM, hourly);
    home.vault.tick_after(DAY);
    assert!(wakes_in(&mut home.vault).is_empty());
    let list = home.list();
    let listed = list.iter().map(|t| (t.timer, t.state, t.next_due));
    assert_eq!(listed.collect::<Vec<_>>(), [(once, State::Paused, None)]);

    let other = home.vault.let_in("other", Some(home.desk)).key;
    let resume = TimerRef { timer: once };
    let answer = home
        .vault
        .call_as(&other, verbs::RESUME, &resume, home.desk);
    assert_eq!(refused(answer).word, words::NOT_YOURS);

    let resumed = home.turn(verbs::RESUME, once);
    home.vault.tick_after(DAY);
    assert_eq!(home.rung(), [resumed.next_due.expect("it is due")]);
}

#[test]
fn one_read_lists_every_timer_of_a_place_with_next_due_and_last_firing() {
    let mut home = Home::open(Setup::Alarms);
    home.vault.never_ask_for_reversible_work();
    let shed = home.vault.start_project("shed", log_place().world);
    let owner = home.vault.owner_person().0;
    let resident = home.resident.person.0;
    let start = home.vault.now();

    let once = home.arm("take out the bins", Trigger::At(Moment(start + HOUR)));
    let queue = home.arm("look at the queue", every(HOUR, start + HOUR));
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

    let listed = home.list();
    let lines: Vec<_> = listed
        .iter()
        .map(|t| {
            let last = t.last.map(|last| (last.due.0, last.woken));
            (
                t.timer,
                t.armer,
                t.words.as_str(),
                t.next_due.map(|m| m.0),
                last,
            )
        })
        .collect();
    let rang = Some((start + HOUR, true));
    let next = Some(start + 3 * HOUR);
    assert_eq!(
        lines,
        [
            (queue.timer, resident, "look at the long queue", next, rang),
            (blinds.timer, owner, "open the blinds", Some(4 * HOUR), None),
            (once.timer, resident, "take out the bins", None, rang),
        ]
    );
    let list: TimerList = home.vault.owner(verbs::LIST, &(), log_place());
    assert_eq!(list.timers.len(), 4);
    let at_the_shed = list.timers.iter().find(|t| t.place == shed);
    assert_eq!(at_the_shed.map(|t| t.timer), Some(roof.timer));
}

#[test]
fn no_bound_on_count_or_period_by_default_and_a_place_setting_may_set_one() {
    let mut home = Home::open(Setup::Alarms);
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
    home.turn(verbs::DISARM, armed[0].timer);
    let _: TimerSet = home.call(verbs::ARM, &hourly);
    assert_eq!(home.refused(verbs::ARM, &hourly), words::TOO_MANY);

    let shed = home.vault.start_project("shed", log_place().world);
    let _: TimerSet = home.vault.owner(verbs::ARM, &often, shed);
}

#[test]
fn a_watch_carries_values_across_firings_and_only_wakes_at_the_threshold() {
    let mut h = Home::open(Setup::Watches);
    h.vault.never_ask_for_reversible_work();
    let program = h.program(h.resident, Script::Count);
    let timer = h.watch(program, every(HOUR, h.due().0), vec![], None);
    for value in ["1", "2", "3", "4"] {
        h.vault.tick_after(HOUR);
        let seen = h.read(timer);
        assert_eq!(h.list(), std::slice::from_ref(&seen));
        let watch = seen.watch.unwrap();
        assert_eq!(watch.value.as_deref(), Some(value));
        let expected = if value == "4" {
            h.assert_single_wake(timer);
            WatchAnswer::Wake {
                words: "reached 4".into(),
            }
        } else {
            assert!(wakes_in(&mut h.vault).is_empty());
            WatchAnswer::Nothing
        };
        assert_eq!(watch.last_answer, Some(expected));
    }
    let runs = h.runner.0.lock().unwrap();
    let values: Vec<_> = runs.iter().map(|r| r.value.as_deref()).collect();
    assert_eq!(values, [None, Some("1"), Some("2"), Some("3")]);
}

#[test]
fn a_missing_or_corrupt_watch_is_listed_but_refused_before_execution() {
    use core_pack_api::rows::store::{Change, Op, View};
    use pack_timers::kinds::{OCCURRENCE, WATCH};

    for state in [None, Some(vec![0xff])] {
        let mut h = Home::open(Setup::Watches);
        h.vault.never_ask_for_reversible_work();
        let program = h.program(h.resident, Script::Count);
        let due = h.due();
        let plain = h.arm("ordinary", Trigger::At(Moment(due.0 + 20_000)));
        let healthy: TimerSet = h.call(
            verbs::ARM_WATCH,
            &ArmWatchArgs {
                language: WatchLanguage::JavaScript,
                value: Some("carried".into()),
                ..watch_args(program, Trigger::At(Moment(due.0 + 10_000)))
            },
        );
        let timer = h.watch(program, every(HOUR, due.0), vec![], Some("2"));
        h.vault.close();
        let pending = {
            let (store, mut writer) = h.vault.machine.closed_store_with_writer();
            let view = store.snapshot();
            let (part, mut row) = view.scan(&WATCH, &timer.to_stored()).pop().unwrap();
            let key = RowKey::new(WATCH, part);
            let op = match &state {
                Some(bytes) => {
                    row.body = bytes.clone();
                    Op::Put { key, row }
                }
                None => Op::Delete { key },
            };
            writer
                .apply(Change {
                    expects: vec![],
                    ops: vec![op],
                })
                .unwrap();
            view.scan(&OCCURRENCE, b"")
        };
        h.vault.reopen();
        let listed = h.list();
        let [bad, good, alarm] = listed.as_slice() else {
            panic!("{listed:?}")
        };
        assert_eq!(
            [bad.timer, good.timer, alarm.timer],
            [timer, healthy.timer, plain.timer]
        );
        assert!(alarm.watch.is_none());
        assert_eq!(
            good.watch.as_ref().unwrap().value.as_deref(),
            Some("carried")
        );
        let watch = bad.watch.as_ref().unwrap();
        assert_eq!(watch.program, program);
        assert!(watch.value.is_none() && watch.last_answer.is_none());
        assert_eq!(
            h.refused(verbs::READ, &TimerRef { timer }),
            words::INPUT_UNREADABLE
        );

        h.vault.machine.at(due.0);
        let (_, errors) = h.vault.ticks_and_refusals(1);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].word, words::INPUT_UNREADABLE);
        assert_eq!(h.run_count(), 0);
        h.vault.close();
        let view = h.vault.machine.closed_store().snapshot();
        let stored = view
            .scan(&WATCH, &timer.to_stored())
            .pop()
            .map(|(_, row)| row.body);
        assert_eq!(stored, state);
        assert_eq!(view.scan(&OCCURRENCE, b""), pending);
    }
}

fn assert_failed(answer: Option<WatchAnswer>, reason: &str) {
    let Some(WatchAnswer::Failed { error }) = answer else {
        panic!("expected failure, got {answer:?}")
    };
    assert!(
        error.contains(reason),
        "{error:?} should include {reason:?}"
    );
}

#[test]
fn a_watch_wakes_on_the_first_failure_of_each_streak() {
    let mut h = Home::open(Setup::Watches);
    h.vault.never_ask_for_reversible_work();
    let program = h.program(h.resident, Script::Flaky);
    let timer = h.watch(program, every(HOUR, h.due().0), vec![], Some("initial"));

    for (run, wakes, value) in [
        (1, 1, "initial"),
        (2, 1, "initial"),
        (3, 1, "ok-3"),
        (4, 2, "ok-3"),
    ] {
        h.vault.tick_after(HOUR);
        assert_eq!(h.run_count(), run);
        assert_eq!(wakes_in(&mut h.vault).len(), wakes);
        let seen = h.read(timer);
        assert_eq!(seen.state, State::Armed);
        assert!(seen.next_due.is_some());
        let watch = seen.watch.unwrap();
        assert_eq!(watch.value.as_deref(), Some(value));
        if run == 3 {
            assert_eq!(watch.last_answer, Some(WatchAnswer::Nothing));
        } else {
            assert_failed(watch.last_answer, &format!("upstream error at try {run}"));
        }
    }
}

#[test]
fn a_watch_cannot_approve_its_own_write() {
    let mut h = Home::open(Setup::Watches);
    h.vault.never_ask_for_reversible_work();
    h.vault.always_ask_for_effect(NOTE_ROWS);
    h.grant(&[PUT]);
    let program = h.program(h.resident, Script::Write);
    let timer = h.watch(program, Trigger::At(h.due()), vec![PUT], None);
    h.vault.tick_after(HOUR);
    assert!(!h.vault.open_asks().is_empty());
    let notes: Vec<String> = h.vault.owner(LIST, &(), h.desk);
    assert!(notes.is_empty());
    assert_failed(h.read(timer).watch.unwrap().last_answer, "approval");
}

#[test]
fn a_watch_cannot_run_as_another_person() {
    let mut h = Home::open(Setup::Watches);
    h.vault.never_ask_for_reversible_work();
    let other = h.vault.let_in_agent("other", Some(h.desk));
    h.vault.name_agent(other.person);
    let record = h.program(h.resident, Script::Wake);
    let at = h.due();
    for program in [record, h.skill(Script::Wake)] {
        let args = watch_args(program, Trigger::At(at));
        let answer = h.vault.call_as(&other.key, verbs::ARM_WATCH, &args, h.desk);
        assert_eq!(refused(answer).word, words::NOT_YOUR_PROGRAM);
    }
    for who in [other.person, h.resident.person] {
        h.vault.give(
            Holder::person(who),
            None,
            &[verbs::ARM_WATCH],
            Reach::At(h.desk),
        );
    }
    let own = h.program(other, Script::Wake);
    let args = watch_args(own, Trigger::At(at));
    assert_eq!(
        h.as_other(other.key, verbs::ARM_WATCH, &args),
        words::NOT_YOURS
    );

    let timer = h.watch(record, Trigger::At(at), vec![], None);
    let answer = h
        .vault
        .call_as(&other.key, verbs::PAUSE, &TimerRef { timer }, h.desk);
    assert_eq!(refused(answer).word, words::NOT_YOURS);
    let list = h.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].armer, h.resident.person.0);

    // The Gate also binds the program to its armer for packs that omit their own check.
    let mut probe = Home::open(Setup::Probe(Job::Armer));
    probe.vault.never_ask_for_reversible_work();
    let other = probe.vault.let_in_agent("other", Some(probe.desk));
    probe.vault.name_agent(other.person);
    for who in [other.person, probe.resident.person] {
        probe
            .vault
            .give(Holder::person(who), None, &[PROGRAM], Reach::At(probe.desk));
    }
    let own = probe.program(other, Script::Wake);
    let args = (probe.due(), own.row_key());
    assert_eq!(
        probe.as_other(other.key, PROGRAM, &args),
        core_gate::call::words::ARM_REFUSED
    );
    let _: () = probe
        .vault
        .done_by(Some(other.key), PROGRAM, &args, probe.desk);
}

#[test]
fn a_skill_watch_can_read_under_the_armers_grant_alone() {
    let mut h = Home::open(Setup::ExplicitGrants);
    h.vault.never_ask_for_reversible_work();
    assert!(!declaration().grant_asked.powers.contains(&LIST));
    let _: Id = h.vault.owner(PUT, &"heron on the roof", h.desk);
    h.grant(&[LIST]);
    let program = h.skill(Script::Read);
    let timer = h.watch(program, Trigger::At(h.due()), vec![LIST], None);
    h.vault.tick_after(HOUR);
    h.assert_single_wake(timer);
    let watch = h.read(timer).watch.unwrap();
    assert_eq!(watch.value.as_deref(), Some("heron on the roof"));
    assert_eq!(
        watch.last_answer,
        Some(WatchAnswer::Wake {
            words: "saw: heron on the roof".into()
        })
    );
}

#[test]
fn a_watch_cannot_use_the_packs_read_or_wake_grants() {
    let mut h = Home::open(Setup::ExplicitGrants);
    h.vault.never_ask_for_reversible_work();
    h.vault
        .give(pack_holder(&PACK), None, &[LIST], Reach::At(h.desk));
    let at = h.due();
    let trials = [
        (Script::CheckList, LIST),
        (Script::CheckDispatch, Name::new("dispatch.wake")),
    ];
    let timers = trials.map(|(script, import)| {
        let program = h.program(h.resident, script);
        let timer = h.watch(program, Trigger::At(at), vec![import.clone()], None);
        (timer, import)
    });
    h.vault.tick_after(HOUR);
    for (timer, import) in timers {
        let watch = h.read(timer).watch.unwrap();
        assert_eq!(
            watch.value,
            Some(format!("{import}:refused:grant.missing_power"))
        );
        assert_eq!(watch.imports, [import]);
        assert_eq!(watch.last_answer, Some(WatchAnswer::Nothing));
    }
    assert!(wakes_in(&mut h.vault).is_empty());
}

#[test]
fn power_lost_between_firings_keeps_the_last_value_and_wakes_the_armer_once() {
    let mut h = Home::open(Setup::ExplicitGrants);
    h.vault.never_ask_for_reversible_work();
    let _: Id = h.vault.owner(PUT, &"morning tea", h.desk);
    let grant = h.vault.grant(
        Holder::person(h.resident.person),
        None,
        &[LIST],
        Reach::At(h.desk),
    );
    let program = h.program(h.resident, Script::Poll);
    let timer = h.watch(program, every(HOUR, h.due().0), vec![LIST], None);
    h.vault.tick_after(HOUR);
    assert!(wakes_in(&mut h.vault).is_empty());
    let watch = h.read(timer).watch.unwrap();
    assert_eq!(watch.value.as_deref(), Some("saw: morning tea"));
    assert_eq!(watch.last_answer, Some(WatchAnswer::Nothing));

    h.vault.take_back(grant);
    for _ in 0..2 {
        h.vault.tick_after(HOUR);
        h.assert_single_wake(timer);
        let seen = h.read(timer);
        assert!(seen.next_due.is_some());
        let watch = seen.watch.unwrap();
        assert_eq!(watch.value.as_deref(), Some("saw: morning tea"));
        assert_failed(watch.last_answer, "grant.missing_power");
    }
}

#[test]
fn a_job_without_the_declaration_fires_under_the_packs_grant_only() {
    let mut h = Home::open(Setup::Probe(Job::Plain));
    h.vault.never_ask_for_reversible_work();
    h.grant(&[LIST, ARM, PROGRAM, READ]);
    let program = h.program(h.resident, Script::Read);
    let at = h.due();
    assert_eq!(
        h.refused(PROGRAM, &(at, program.row_key())),
        core_gate::call::words::ARM_REFUSED
    );
    let _: () = h.call(ARM, &at);
    h.vault.tick_after(HOUR);
    assert_eq!(h.fired.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredWatchRow {
    value: Option<String>,
    last_answer: Option<WatchAnswer>,
    consecutive_failures: u32,
}

fn read_stored_watch_row(vault: &mut Vault, timer: Id) -> StoredWatchRow {
    let key = RowKey::new(
        pack_timers::kinds::WATCH,
        [timer.to_stored().as_slice(), b"/watch"].concat(),
    );
    vault
        .rows_and_reopen()
        .into_iter()
        .find(|(k, _)| *k == key)
        .expect("timers.watch row stands")
        .1
        .read_in_form::<StoredWatchRow>()
        .expect("timers.watch row decodes")
}

#[test]
fn a_held_wake_answered_later_hands_back_the_programs_answer_and_records_the_wake_once() {
    let mut h = Home::open(Setup::Watches);
    h.vault
        .always_ask_for_effect_of(RUN_ROWS, pack_holder(&PACK).id);
    let program = h.program(h.resident, Script::Wake);
    let mut times = vec![];
    let mut first = None;
    for (allow, late) in [(true, 30_000), (false, 20_000)] {
        let timer = h.watch(program, Trigger::At(h.due()), vec![], None);
        h.vault.tick_after(HOUR + late);
        times.push(h.vault.now());
        assert_eq!(h.vault.open_asks().len(), 1);
        assert_eq!(wakes_in(&mut h.vault).len(), times.len() - 1);
        assert_eq!(h.run_count(), times.len());
        assert_eq!(
            h.runner
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|r| r.at)
                .collect::<Vec<_>>(),
            times
        );

        h.vault.machine.later(10_000);
        if allow {
            h.vault.confirm_the_one_open_ask();
            first = Some(timer);
        } else {
            h.vault.refuse_the_one_open_ask();
            h.vault.ticks(8);
        }
        assert_eq!(h.run_count(), times.len());
        h.assert_single_wake(first.unwrap());
        let seen = h.read(timer);
        assert_eq!(seen.last.unwrap().woken, allow);
        let watch = seen.watch.unwrap();
        assert_eq!(watch.value.as_deref(), Some("1"));
        assert_eq!(
            watch.last_answer,
            Some(WatchAnswer::Wake {
                words: "reached 1".into()
            })
        );
        let stored = read_stored_watch_row(&mut h.vault, timer);
        assert_eq!(stored.consecutive_failures, 0);
        assert_eq!(stored.value, watch.value);
        assert_eq!(stored.last_answer, watch.last_answer);
    }
}

#[test]
fn erasing_or_redacting_the_input_cancels_the_held_firing_before_the_sweep() {
    use core_gate::core_body::part_a::memory::{REDACT, Redaction};
    use core_gate::effect::words::ENVELOPE_CHANGED;
    use core_gate::kinds::TABLE_WAITING;
    use core_gate::tick::TickBudget;
    use core_gate::types::CallAnswer;
    use proofs_host::Reply;

    let waiting = |v: &mut Vault| {
        v.rows_and_reopen()
            .into_iter()
            .map(|(k, _)| k)
            .filter(|k| k.table == TABLE_WAITING)
            .collect::<Vec<_>>()
    };
    let tick = |v: &mut Vault, max_steps| {
        v.machine.later(1_000);
        v.host().tick(TickBudget { max_steps }).refused
    };
    for (redact, secret) in [(false, "ERASE_SECRET_771"), (true, "REDACT_SECRET_882")] {
        let mut h = Home::open(Setup::Watches);
        h.vault
            .always_ask_for_effect_of(RUN_ROWS, pack_holder(&PACK).id);
        let id: Id = h.call(PUT, &secret);
        let note = RowKey::by_id(TABLE_RECORD, id);
        let program = h.program(h.resident, Script::Read);
        let timer = h.watch(program, Trigger::At(h.due()), vec![LIST], None);
        h.vault.tick_after(HOUR);
        let asks = h.vault.open_asks();
        let [wake] = asks.as_slice() else {
            panic!("one wake expected, got {asks:?}")
        };
        let carries = |v: &mut Vault| waiting(v).iter().any(|k| k.key.ends_with(b"/program"));
        assert!(carries(&mut h.vault));

        if redact {
            let change = Redaction {
                key: note,
                text: "[redacted]".into(),
            };
            match h.vault.call_at(None, REDACT, &change, h.desk) {
                CallAnswer::Done { .. } => {}
                CallAnswer::Held { .. } => {
                    let extra: Vec<_> = h
                        .vault
                        .open_asks()
                        .into_iter()
                        .filter(|a| a.ask != wake.ask)
                        .collect();
                    let [ask] = extra.as_slice() else {
                        panic!("one redact expected, got {extra:?}")
                    };
                    let _ = h.vault.answer_ask_with(ask, Reply::ApproveOnce);
                    assert!(tick(&mut h.vault, 1).is_empty());
                }
                other => panic!("unexpected redaction {other:?}"),
            }
        } else {
            h.vault.erase_confirmed(&note, h.desk);
            assert!(tick(&mut h.vault, 1).is_empty());
        }

        // Two steps resume the held wake before either sweep can run.
        assert!(carries(&mut h.vault));
        let _ = h.vault.answer_ask_with(wake, Reply::ApproveOnce);
        let denied = tick(&mut h.vault, 2);
        assert!(
            denied.iter().any(|r| r.word == ENVELOPE_CHANGED),
            "{denied:?}"
        );
        assert!(waiting(&mut h.vault).is_empty());
        for swept in [false, true] {
            if swept {
                h.vault.reopen();
                let _ = h.vault.ticks_and_refusals(8);
            }
            let seen = h.read(timer);
            let watch = seen.watch.unwrap();
            assert_eq!(
                (watch.last_answer, watch.value, seen.last),
                (None, None, None)
            );
            let tables = h.vault.tables_holding(secret.as_bytes());
            assert!(
                !tables.iter().any(|t| t.starts_with("timers.")
                    || t.starts_with("gate.waiting")
                    || (swept && !redact && t.starts_with("memory.record"))),
                "{tables:?}"
            );
        }
    }
}
