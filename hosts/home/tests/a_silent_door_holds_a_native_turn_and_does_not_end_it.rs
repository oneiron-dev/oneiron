//! A native clock holds a turn until it hears a fresh lease, a stop or its deadline.

use crate::native::{
    self,
    ports::{OBSERVER, Point},
};
use host_node::clock::native::{Begin, Permission, Since};
use proofs_host::between::Between;
use proofs_host::native::delivered;
use proofs_host::program::{PATIENCE, in_a_home_of_its_own, program, read, wait_for};
use proofs_host::seats::native_lead::{LEAD_PROGRAMS, LEAD_READS, LEAD_WORKS, Line, NativeLead};
use proofs_host::shows;
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;
#[cfg(target_os = "linux")]
use std::{thread, time::Duration};

const TIDE: &str = "When is high water?";
#[cfg(target_os = "linux")]
const MOORINGS: &str = "Are the moorings fast?";

fn reply(words: &str) -> Value {
    json!({"op": "reply", "text": words})
}

fn is_wake_poll(request: &Value) -> bool {
    request["method"] == "calls"
        && request["params"]["calls"]
            .as_array()
            .is_some_and(|calls| calls.iter().any(|call| call["verb"] == "talk.wake.read"))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Mode {
    #[default]
    Open,
    Silent,
    CaptureOne,
    Capturing,
    Captured,
    Deliver,
    Closed,
}

enum Lose {
    Now,
    AfterLease(Permission),
}

#[derive(Default)]
struct State {
    mode: Mode,
    last: Option<Instant>,
    blocked: usize,
    lose_read: Option<Lose>,
}

#[derive(Default)]
struct Polls {
    state: Mutex<State>,
    changed: Condvar,
}

impl Polls {
    fn before(&self, request: &Value) -> bool {
        if request["method"] == "call" && request["params"]["verb"] == "talk.read.turn" {
            let fault = self.state.lock().unwrap().lose_read.take();
            if let Some(fault) = fault {
                if let Lose::AfterLease(permission) = fault {
                    wait_for("read crossing a lease", || {
                        permission.is_held().then_some(())
                    });
                }
                return false;
            }
        }
        if !is_wake_poll(request) {
            return true;
        }
        let mut state = self.state.lock().unwrap();
        let held = |s: &mut State| !matches!(s.mode, Mode::Open | Mode::Closed | Mode::CaptureOne);
        if held(&mut state) {
            state.blocked += 1;
            self.changed.notify_all();
            state = self.changed.wait_while(state, held).unwrap();
        }
        if state.mode == Mode::CaptureOne {
            state.mode = Mode::Capturing;
        }
        state.mode != Mode::Closed
    }

    fn after(&self, request: &Value, answer: Value) -> Option<Value> {
        if !is_wake_poll(request) {
            return Some(answer);
        }
        let mut state = self.state.lock().unwrap();
        if state.mode == Mode::Capturing {
            let receipt = &answer["result"]["answers"][0]["result"]["receipt"];
            assert!(receipt["at"].is_u64(), "undated wake receipt {receipt}");
            state.mode = Mode::Captured;
            self.changed.notify_all();
            state = self
                .changed
                .wait_while(state, |s| s.mode == Mode::Captured)
                .unwrap();
            if state.mode == Mode::Deliver {
                state.mode = Mode::Silent;
            }
        } else {
            state.last = Some(Instant::now());
        }
        self.changed.notify_all();
        (state.mode != Mode::Closed).then_some(answer)
    }

    fn change(&self, mode: Mode) -> Option<Instant> {
        let mut state = self.state.lock().unwrap();
        let blocked = state.blocked;
        state.mode = mode;
        self.changed.notify_all();
        let waiting = |s: &mut State| match mode {
            Mode::Silent => s.blocked == blocked,
            Mode::CaptureOne => s.mode != Mode::Captured,
            Mode::Deliver => s.mode != Mode::Silent || s.blocked == blocked,
            _ => false,
        };
        let (state, result) = self
            .changed
            .wait_timeout_while(state, PATIENCE, waiting)
            .unwrap();
        let last = state.last;
        drop(state);
        assert!(
            !result.timed_out(),
            "timed out setting wake polls to {mode:?}"
        );
        last
    }
}

struct Gate {
    polls: Arc<Polls>,
    between: Between,
}

impl Gate {
    fn new(real: &Path) -> Self {
        let polls = Arc::new(Polls::default());
        let (before, after) = (polls.clone(), polls.clone());
        let between = Between::gating(
            real,
            move |r| before.before(r),
            move |r, a| after.after(r, a),
        );
        Self { polls, between }
    }
    fn silence(&self) -> Instant {
        self.polls
            .change(Mode::Silent)
            .expect("at least one Stands before silence")
    }
    fn lose(&self, how: Lose) {
        let previous = self.polls.state.lock().unwrap().lose_read.replace(how);
        assert!(previous.is_none(), "previous read was never attempted");
    }
    fn lost(&self) -> bool {
        self.polls.state.lock().unwrap().lose_read.is_none()
    }
    fn open(&self) {
        self.polls.change(Mode::Open);
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.polls.change(Mode::Closed);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn the_installed_clock_refuses_a_native_profile_before_taking_the_wake() {
    let lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked(TIDE);
    let gate = Gate::new(&lead.home.seats);
    let profile = lead.profile_at(&gate.between.door, json!({}));
    host_node::clock::read_profile(&profile).unwrap();
    crate::home::house_clock_refused(&lead.home, &lead.team, &profile);
    assert!(gate.between.asked().is_empty());
    assert!(lead.turns().is_empty());
}

#[cfg(target_os = "linux")]
fn waiting(question: &str, deadline: Option<u64>) -> (NativeLead, Gate, Instant) {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    if let Some(seconds) = deadline {
        lead.home.wake_limits_with_deadline(1, 60, seconds);
    }
    lead.is_asked(question);
    let gate = Gate::new(&lead.home.seats);
    lead.starts_at(&gate.between.door, json!({}));
    lead.asked();
    let last = gate.silence();
    (lead, gate, last)
}

#[cfg(target_os = "linux")]
fn answer_past_lease(lead: &NativeLead, last: Instant, answer: Value) {
    // The clock's lease lasts ten seconds. Measure from the last answer at the door.
    thread::sleep(Duration::from_millis(10500).saturating_sub(last.elapsed()));
    assert!(lead.home.clock_events("end").is_empty());
    assert_eq!(lead.steps(), vec![("model".into(), Value::Null)]);
    lead.says(answer);
    wait_for("model ask applied", || {
        let first = lead.steps().into_iter().next()?;
        (first.0 == "model" && first.1["Applied"].is_object()).then_some(())
    });
}

#[cfg(target_os = "linux")]
fn still_held(lead: &NativeLead) {
    // Give the 250 ms monitor another two polls before checking for a spurious step.
    thread::sleep(Duration::from_millis(600));
    assert_eq!(lead.steps().len(), 1, "{:?}", lead.steps());
    lead.has_said(&[], "Incomplete");
    assert!(lead.home.clock_events("end").is_empty());
}

#[cfg(target_os = "linux")]
fn one_turn(lead: &NativeLead) {
    shows!(lead.home.wake(&lead.team),{"takes":1});
    for kind in ["start", "end"] {
        assert_eq!(lead.home.clock_events(kind).len(), 1);
    }
}

fn completed(lead: &NativeLead, end: Value, said: &str) {
    shows!(end,{"outcome":"complete","turn":lead.turns()[0]["turn"]});
    lead.has_said(&[said], "Complete");
}

fn model_and_close(steps: &[(String, Value)]) {
    let [(model, applied), (close, done)] = steps else {
        panic!("{steps:?}")
    };
    assert_eq!(model, "model");
    assert_eq!(close, "close");
    assert!(applied["Applied"].is_object() && done["Complete"].is_object());
}

#[cfg(target_os = "linux")]
fn finished(lead: &mut NativeLead, said: &str) {
    let end = lead.ends(1);
    completed(lead, end, said);
    one_turn(lead);
    lead.rests(1);
    lead.clock_stops();
}

#[cfg(target_os = "linux")]
#[test]
fn silent_past_the_lease_then_stands_ends_whole() {
    let (mut lead, gate, last) = waiting(TIDE, None);
    answer_past_lease(&lead, last, reply("At nine."));
    still_held(&lead);
    gate.open();
    finished(&mut lead, "At nine.");
    model_and_close(&lead.steps());
}

#[cfg(target_os = "linux")]
#[test]
fn silent_then_ended_stops_at_that_word() {
    let (mut lead, gate, last) = waiting(MOORINGS, None);
    answer_past_lease(&lead, last, reply("They are fast."));
    still_held(&lead);
    lead.home.wakes("paused");
    let paused = Instant::now();
    gate.open();
    let end = lead.ends(1);
    assert!(
        paused.elapsed() < Duration::from_secs(5),
        "stop took {:?}",
        paused.elapsed()
    );
    shows!(end,{"outcome":"stopped","turn":null});
    assert_eq!(lead.steps().len(), 1);
    assert_eq!(lead.steps()[0].0, "model");
    lead.has_said(&[], "Incomplete");
    one_turn(&lead);
    lead.clock_stops();
}

#[cfg(target_os = "linux")]
#[test]
fn silent_for_good_begins_nothing_and_ends_at_its_deadline() {
    let deadline = 35;
    let (mut lead, gate, last) = waiting(MOORINGS, Some(deadline));
    answer_past_lease(&lead, last, reply("Should never be said."));
    still_held(&lead);
    let end = lead.ends(1);
    shows!(end,{"outcome":"deadline","turn":null});
    assert!(
        end["elapsed_ms"].as_u64().unwrap() >= (deadline - 1) * 1000,
        "{end}"
    );
    assert_eq!(lead.steps().len(), 1);
    assert_eq!(lead.steps()[0].0, "model");
    lead.has_said(&[], "Incomplete");
    one_turn(&lead);
    drop(gate);
}

#[cfg(target_os = "linux")]
#[test]
fn a_pause_heard_while_the_door_answers_is_as_fast_as_today() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked(MOORINGS);
    lead.starts(json!({}));
    lead.asked();
    let paused = Instant::now();
    lead.home.wakes("paused");
    let end = lead.ends(1);
    assert!(
        paused.elapsed() < Duration::from_secs(5),
        "stop took {:?}",
        paused.elapsed()
    );
    shows!(end,{"outcome":"stopped","turn":null});
    lead.says(reply("They are fast."));
    lead.home.wakes("resumed");
    lead.has_said(&[], "Incomplete");
    lead.rests(1);
    lead.clock_stops();
}

#[cfg(target_os = "linux")]
#[test]
fn an_ask_in_flight_at_the_lapse_is_taken_and_the_next_step_waits() {
    let (mut lead, gate, last) = waiting(TIDE, None);
    answer_past_lease(&lead, last, json!({"op":"read_pins"}));
    still_held(&lead);
    let read = "board.room_pin.read";
    assert!(
        lead.home
            .receipts()
            .iter()
            .all(|receipt| receipt["verb"] != read)
    );
    gate.open();
    let next = lead.asked();
    assert!(next.observed().contains(read), "{}", next.data);
    lead.says(reply("At nine."));
    finished(&mut lead, "At nine.");
    let ops: Vec<_> = lead.steps().into_iter().map(|(op, _)| op).collect();
    assert_eq!(ops, ["model", "read.1", "model", "close"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_late_word_renews_nothing() {
    let (mut lead, gate, last) = waiting(TIDE, None);
    thread::sleep(Duration::from_secs(4).saturating_sub(last.elapsed()));
    gate.polls.change(Mode::CaptureOne);
    assert!(
        last.elapsed() < Duration::from_secs(8),
        "late capture {:?}",
        last.elapsed()
    );
    let text = "Only after a fresh word.";
    answer_past_lease(&lead, last, reply(text));
    gate.polls.change(Mode::Deliver);
    still_held(&lead);
    gate.open();
    finished(&mut lead, text);
}

#[cfg(target_os = "macos")]
use crate::inference;

// The installed macOS host omits the native quote port. Serve the same model
// inside this test process so the Gate verifies its signed limits on each send.
#[cfg(target_os = "macos")]
fn served_lead(line: Line, grants: &[&str]) -> Rc<NativeLead> {
    let serving = proofs_host::seats::native_lead::Serving {
        linked: host_home::linked::linked,
        ports: |ports| {
            inference::configure_ports(ports);
            native::ports::configure_ports(ports);
        },
        quote: native::ports::quote,
    };
    Rc::new(NativeLead::here(
        line,
        grants,
        serving,
        proofs_host::program::now_ms(),
    ))
}

#[cfg(not(target_os = "macos"))]
fn served_lead(line: Line, grants: &[&str]) -> Rc<NativeLead> {
    Rc::new(NativeLead::of(line, grants))
}

/// Use the real journal and lease in this process so we can stop on either side
/// of a decision. The observer cannot supply a proof or a journal answer.
fn drive(
    lead: &Rc<NativeLead>,
    home: &Path,
    orders: Value,
    mut at: impl FnMut(Point<'_>, &Permission, &Gate, &NativeLead) + 'static,
) -> Value {
    let gate = Gate::new(&lead.home.seats);
    let profile = lead.profile_at(&gate.between.door, orders);
    let (session, before) = delivered(&profile, |delivery| {
        // A slow intent write can lose its one-second take window. The clock
        // records that as an end without ever starting or delivering a turn.
        let session = delivery.session.clone();
        assert_eq!(delivery.takes, 1);
        let starts = lead.home.clock_events_in(home, "start");
        assert_eq!(starts.len(), 1, "{starts:?}");
        assert_eq!(starts[0]["session"], session);
        let before = lead.home.clock_events_in(home, "end");
        for event in &before {
            assert_eq!(event["outcome"], "no-take", "{event}");
            assert_ne!(event["session"], session);
        }
        let permission = delivery.permission.clone();
        let lead = lead.clone();
        let prior = before.clone();
        let folder = home.to_owned();
        OBSERVER.set(Some(Box::new(move |point| {
            if matches!(point, Point::Held) {
                assert_eq!(lead.home.clock_events_in(&folder, "end"), prior);
            }
            at(point, &permission, &gate, &lead)
        })));
        let outcome = native::deliver_with_program(delivery, &program());
        OBSERVER.set(None);
        (outcome, (session, before))
    });
    let mut ends = lead.home.clock_events_in(home, "end");
    let end = ends.pop().expect("the delivered turn ended");
    assert_eq!(end["session"], session);
    assert_eq!(ends, before, "only the delivered turn ended");
    end
}

fn hold(gate: &Gate, permission: &Permission) {
    gate.silence();
    wait_for("the lease to lapse", || permission.is_held().then_some(()));
}

fn resume(gate: &Gate, permission: &Permission) {
    gate.open();
    assert!(
        permission.wait_live(),
        "a fresh word must restore the lease"
    );
}

#[test]
fn after_a_hold_the_lead_program_proves_again_before_its_effect() {
    in_a_home_of_its_own(
        module_path!(),
        "after_a_hold_the_lead_program_proves_again_before_its_effect",
        |home| {
            let lead = served_lead(
                Line::Program,
                &[LEAD_READS, LEAD_PROGRAMS, LEAD_WORKS, "notes.find"],
            );
            lead.is_asked("Rule on the tide table.");
            lead.answers(
                "await rule('The tide table', 'The June paper stands.');\nawait reply('Ruled.');",
            );
            let runs = || {
                lead.home
                    .receipts()
                    .iter()
                    .filter(|r| r["verb"] == "codemode.execute")
                    .count()
            };
            let before = runs();
            let refused = Rc::new(Cell::new(false));
            let changed = refused.clone();
            let end = drive(
                &lead,
                home,
                json!({}),
                move |point, permission, gate, lead| match point {
                    Point::Program => {
                        // The initial proof is done. Remove an *unused* power, leaving both
                        // the ruling and the post possible if the program gets through.
                        hold(gate, permission);
                        lead.home.take_back(&lead.grants[3]);
                        resume(gate, permission);
                    }
                    Point::Failed(why) => {
                        assert_eq!(why, "the lead's leave changed under its turn");
                        changed.set(true);
                    }
                    _ => {}
                },
            );
            assert_eq!(runs(), before, "the program ran on pre-hold authority");
            shows!(end, {"outcome": "failed", "turn": null});
            assert!(refused.get(), "the turn must say why it stopped");
            let steps = lead.steps_in(home);
            assert_eq!(steps.len(), 1, "{steps:?}");
            assert_eq!(steps[0].0, "model");
            let decisions: Vec<Value> =
                read(&lead.home.owner("notes.list", json!({"kind": "decision"})));
            assert!(
                decisions
                    .iter()
                    .all(|note| note["writer"] != lead.team.lead.id)
            );
            lead.has_said(&[], "Incomplete");
        },
    );
}

#[test]
fn a_hold_that_ends_between_a_refused_begin_and_the_check_does_not_fail_the_turn() {
    in_a_home_of_its_own(
        module_path!(),
        "a_hold_that_ends_between_a_refused_begin_and_the_check_does_not_fail_the_turn",
        |home| {
            let lead = served_lead(Line::OneAct, &[LEAD_READS]);
            lead.is_asked(TIDE);
            lead.says(reply("At nine."));
            let attempts = Rc::new(Cell::new(0));
            let count = attempts.clone();
            let end = drive(
                &lead,
                home,
                json!({}),
                move |point, permission, gate, _| match point {
                    Point::Before("close") if count.get() == 0 => hold(gate, permission),
                    Point::After("close", answer) => {
                        if count.get() == 0 {
                            assert_eq!(answer, Begin::Held);
                            // The real bridge already refused, but its caller has not seen the answer.
                            resume(gate, permission);
                        } else {
                            assert_eq!(answer, Begin::Begun);
                        }
                        count.set(count.get() + 1);
                    }
                    _ => {}
                },
            );
            assert_eq!(attempts.get(), 2);
            completed(&lead, end, "At nine.");
            model_and_close(&lead.steps_in(home));
        },
    );
}

#[test]
fn a_prompt_door_proves_again_after_a_hold() {
    in_a_home_of_its_own(
        module_path!(),
        "a_prompt_door_proves_again_after_a_hold",
        |home| {
            let lead = served_lead(Line::Program, &[LEAD_READS, LEAD_PROGRAMS, LEAD_WORKS]);
            let order = lead.approves("the tide table");
            lead.is_asked("Have the tide table made.");
            assert!(!lead.approvals_file().exists());
            let at_prompt = Rc::new(Cell::new(false));
            let hit = at_prompt.clone();
            let end = drive(
                &lead,
                home,
                json!({"tide-table": order}),
                move |point, permission, gate, lead| {
                    if let Point::Prompt = point {
                        // The answer was already judged prompt. Stop right before the final lease check.
                        assert!(!hit.replace(true));
                        hold(gate, permission);
                        lead.home.take_back(&lead.grants[1]);
                        resume(gate, permission);
                    }
                },
            );
            assert!(at_prompt.get());
            assert!(
                !lead.approvals_file().exists(),
                "orders approved on a stale proof"
            );
            assert!(lead.turns().is_empty(), "turn opened on a stale proof");
            assert!(lead.steps_in(home).is_empty());
            shows!(end, {"outcome": "failed", "turn": null});
        },
    );
}

#[test]
fn ask_holds_when_door_drops_during_opening_read_before_lease_lapses() {
    in_a_home_of_its_own(
        module_path!(),
        "ask_holds_when_door_drops_during_opening_read_before_lease_lapses",
        |home| {
            let lead = served_lead(Line::OneAct, &[LEAD_READS]);
            lead.is_asked(TIDE);
            lead.says(reply("At nine."));
            let retried = Rc::new(Cell::new(false));
            let seen = retried.clone();
            let mut first = None;
            let folder = home.to_owned();
            let end = drive(
                &lead,
                home,
                json!({}),
                move |point, permission, gate, lead| {
                    if let Point::Opening = point {
                        if let Some(mark) = first {
                            assert!(gate.lost());
                            assert_eq!(permission.since(mark), Since::Live);
                            assert!(lead.steps_in(&folder).is_empty());
                            seen.set(true);
                        } else {
                            first = permission.wait_live_mark();
                            gate.lose(Lose::Now);
                        }
                    }
                },
            );
            assert!(retried.get(), "the lost opening read was not retried");
            completed(&lead, end, "At nine.");
            let ops: Vec<_> = lead.steps_in(home).into_iter().map(|(op, _)| op).collect();
            assert_eq!(ops, ["model", "close"]);
        },
    );
}

#[test]
fn a_door_read_that_meets_a_hold_holds_and_does_not_fail() {
    in_a_home_of_its_own(
        module_path!(),
        "a_door_read_that_meets_a_hold_holds_and_does_not_fail",
        |home| {
            let lead = served_lead(Line::Program, &[LEAD_READS, LEAD_PROGRAMS]);
            lead.is_asked(TIDE);
            lead.answers("await reply('At nine.');");
            let held = Rc::new(Cell::new(false));
            let seen = held.clone();
            let folder = home.to_owned();
            let end = drive(
                &lead,
                home,
                json!({}),
                move |point, permission, gate, lead| match point {
                    Point::Program => {
                        gate.silence();
                        gate.lose(Lose::AfterLease(permission.clone()));
                    }
                    Point::Held => {
                        assert!(permission.is_held());
                        assert!(gate.lost());
                        assert_eq!(lead.steps_in(&folder).len(), 1);
                        lead.has_said(&[], "Incomplete");
                        seen.set(true);
                        resume(gate, permission);
                    }
                    _ => {}
                },
            );
            assert!(held.get(), "the lost door read did not hold");
            completed(&lead, end, "At nine.");
            let ops: Vec<String> = lead.steps_in(home).into_iter().map(|(op, _)| op).collect();
            assert_eq!(ops, ["model", "program", "close"]);
            shows!(lead.home.wake(&lead.team), {"takes": 1});
        },
    );
}
