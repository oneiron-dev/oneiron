//! A silent door holds a native turn and does not end it (Design 26 Dec 05:39, row H):
//! - past the 10 s lease with nothing heard, the turn begins nothing new and holds;
//! - a fresh "stands" word read at the door after the lapse resumes the turn to a whole end;
//! - a word read before the lapse that arrives late renews nothing;
//! - ENDED, a stop, or the profile's `deadline_s` ends the turn at once, in a hold too;
//! - an ask of a model already in flight at the lapse has its answer taken when it comes,
//!   while the next step waits for the door;
//! - a pause heard while the door answers stops the turn as fast as before.

#[allow(dead_code)]
#[path = "../src/native/mod.rs"]
mod native;

use host_node::clock::native::{Begin, Permission, Since};
use native::ports::{OBSERVER, Point};
use proofs_host::between::Between;
use proofs_host::native::delivered;
use proofs_host::program::{PATIENCE, wait_for};
use proofs_host::program::{in_a_home_of_its_own, program, read};
use proofs_host::seats::native_lead::{LEAD_PROGRAMS, LEAD_READS, LEAD_WORKS, Line, NativeLead};
use proofs_host::shows;
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};
#[cfg(target_os = "linux")]
use std::thread;
#[cfg(target_os = "linux")]
use std::time::Duration;
use std::time::Instant;

/// The native clock's fixed lease constant (`hosts/node/src/clock/mod.rs`).
#[cfg(target_os = "linux")]
const LEASE: Duration = Duration::from_secs(10);

/// Small margin past the last recorded door answer so the clock's 10 s lease has strictly lapsed.
#[cfg(target_os = "linux")]
const PAST_LEASE: Duration = Duration::from_millis(10_500);

/// How long to hold after an event (e.g. a late word or an in-flight answer settling) to verify
/// that the clock's monitor loop (250 ms poll) did not spuriously begin a step.
#[cfg(target_os = "linux")]
const QUIET_LOOK: Duration = Duration::from_millis(600);

fn reply(words: &str) -> Value {
    json!({"op": "reply", "text": words})
}

/// Whether a JSON-RPC request at the door is the native clock's periodic `talk.wake.read` poll batch.
fn is_wake_poll(request: &Value) -> bool {
    request["method"] == "calls"
        && request["params"]["calls"]
            .as_array()
            .is_some_and(|calls| calls.iter().any(|call| call["verb"] == "talk.wake.read"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Open,
    Silent,
    CaptureOne,
    Closed,
}

struct GateState {
    mode: Mode,
    last_stands_at: Option<Instant>,
    blocked_polls: usize,
    capture_sent: bool,
    captured_receipt_ms: Option<u64>,
    release_late: bool,
    late_delivered: usize,
    lose_turn_read: Option<Permission>,
    drop_opening_read: bool,
}

/// A deterministic gate over the door's wake polls: the test owns every silence and every next word.
struct Gate {
    state: Arc<Mutex<GateState>>,
    cv: Arc<Condvar>,
    between: Between,
}

impl Gate {
    fn new(real: &Path) -> Self {
        let state = Arc::new(Mutex::new(GateState {
            mode: Mode::Open,
            last_stands_at: None,
            blocked_polls: 0,
            capture_sent: false,
            captured_receipt_ms: None,
            release_late: false,
            late_delivered: 0,
            lose_turn_read: None,
            drop_opening_read: false,
        }));
        let cv = Arc::new(Condvar::new());
        let (st_before, cv_before) = (state.clone(), cv.clone());
        let (st_after, cv_after) = (state.clone(), cv.clone());
        let between = Between::gating(
            real,
            move |request| {
                if !is_wake_poll(request) {
                    if request["method"] == "call" && request["params"]["verb"] == "talk.read.turn"
                    {
                        let mut st = st_before.lock().unwrap();
                        if std::mem::take(&mut st.drop_opening_read) {
                            return false;
                        }
                        let lose = st.lose_turn_read.take();
                        drop(st);
                        if let Some(permission) = lose {
                            // The call is in flight. Only drop it once the clock actually holds.
                            wait_for("the read to cross the lapse", || {
                                permission.is_held().then_some(())
                            });
                            return false;
                        }
                    }
                    return true;
                }
                let mut st = st_before.lock().unwrap();
                let mut counted = false;
                loop {
                    match st.mode {
                        Mode::Open => return true,
                        Mode::Closed => return false,
                        Mode::CaptureOne if !st.capture_sent => {
                            st.capture_sent = true;
                            cv_before.notify_all();
                            return true;
                        }
                        Mode::Silent | Mode::CaptureOne => {
                            if !counted {
                                st.blocked_polls += 1;
                                counted = true;
                                cv_before.notify_all();
                            }
                            st = cv_before.wait(st).unwrap();
                        }
                    }
                }
            },
            move |request, answer| {
                if !is_wake_poll(request) {
                    return Some(answer);
                }
                let mut st = st_after.lock().unwrap();
                if st.mode == Mode::Closed {
                    return None;
                }
                if st.mode == Mode::CaptureOne
                    && st.capture_sent
                    && st.captured_receipt_ms.is_none()
                {
                    let receipt_ms = answer["result"]["answers"][0]["result"]["receipt"]["at"]
                        .as_u64()
                        .expect("the vault dates the wake poll receipt");
                    st.captured_receipt_ms = Some(receipt_ms);
                    cv_after.notify_all();
                    while !st.release_late && st.mode != Mode::Closed {
                        st = cv_after.wait(st).unwrap();
                    }
                    if st.mode == Mode::Closed {
                        return None;
                    }
                    st.late_delivered += 1;
                    cv_after.notify_all();
                    return Some(answer);
                }
                st.last_stands_at = Some(Instant::now());
                cv_after.notify_all();
                Some(answer)
            },
        );
        Self { state, cv, between }
    }

    fn door(&self) -> PathBuf {
        self.between.door.clone()
    }

    /// Holds all subsequent wake polls before they reach the real door, and waits until one poll
    /// is blocked at the gate (guaranteeing no earlier poll is still in flight). Returns the
    /// exact instant the last live `Stands` answer left the real door.
    fn silence_and_wait_blocked(&self) -> Instant {
        let mut st = self.state.lock().unwrap();
        let target = st.blocked_polls + 1;
        st.mode = Mode::Silent;
        self.cv.notify_all();
        let deadline = Instant::now() + PATIENCE;
        while st.blocked_polls < target {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out waiting for a blocked wake poll");
            let (guard, _) = self.cv.wait_timeout(st, left).unwrap();
            st = guard;
        }
        st.last_stands_at
            .expect("the clock heard at least one Stands answer before silence")
    }

    /// Lets exactly one blocked wake poll reach the real door now, captures its reply before
    /// returning it to the clock, and waits until the real door has answered it.
    #[cfg(target_os = "linux")]
    fn capture_one_pre_lapse(&self) -> u64 {
        let mut st = self.state.lock().unwrap();
        st.mode = Mode::CaptureOne;
        self.cv.notify_all();
        let deadline = Instant::now() + PATIENCE;
        while st.captured_receipt_ms.is_none() {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "timed out waiting to capture pre-lapse answer"
            );
            let (guard, _) = self.cv.wait_timeout(st, left).unwrap();
            st = guard;
        }
        st.captured_receipt_ms.unwrap()
    }

    /// Delivers the previously captured pre-lapse answer to the clock while keeping the door
    /// silent for the following poll, and waits until that following poll hits the gate (proving
    /// the clock's poll thread handed the late answer to its monitor).
    #[cfg(target_os = "linux")]
    fn deliver_captured_and_keep_silent(&self) {
        let mut st = self.state.lock().unwrap();
        let next_blocked = st.blocked_polls + 1;
        st.mode = Mode::Silent;
        st.release_late = true;
        self.cv.notify_all();
        let deadline = Instant::now() + PATIENCE;
        while st.late_delivered == 0 || st.blocked_polls < next_blocked {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "timed out waiting for late answer delivery and next blocked poll"
            );
            let (guard, _) = self.cv.wait_timeout(st, left).unwrap();
            st = guard;
        }
    }

    /// Resumes forwarding wake polls to the real door.
    fn open(&self) {
        let mut st = self.state.lock().unwrap();
        st.mode = Mode::Open;
        self.cv.notify_all();
    }

    /// Drops any blocked polls cleanly so teardown never waits on a silent socket.
    fn close(&self) {
        let mut st = self.state.lock().unwrap();
        st.mode = Mode::Closed;
        self.cv.notify_all();
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.close();
    }
}

// The installed Home CLI dispatches native clock profiles only on Linux.
#[cfg(target_os = "macos")]
#[test]
fn the_installed_clock_refuses_a_native_profile_before_taking_the_wake() {
    let lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("When is high water?");
    let gate = Gate::new(&lead.home.seats);
    let profile = lead.profile_at(&gate.door(), json!({}));
    host_node::clock::read_profile(&profile).unwrap();
    crate::home::house_clock_refused(&lead.home, &lead.team, &profile);
    assert!(gate.between.asked().is_empty());
    assert!(lead.turns().is_empty());
}

/// Waits until `since` is strictly older than the 10 s lease.
#[cfg(target_os = "linux")]
fn wait_past_lease(since: Instant) {
    if let Some(left) = PAST_LEASE.checked_sub(since.elapsed()) {
        thread::sleep(left);
    }
}

/// Waits until the first `model` step in the clock's journal is settled as `Applied`.
#[cfg(target_os = "linux")]
fn wait_model_applied(lead: &NativeLead) {
    wait_for("the in-flight model ask to be taken", || {
        let steps = lead.steps();
        (steps
            .first()
            .is_some_and(|(op, state)| op == "model" && state["Applied"].is_object()))
        .then_some(())
    });
}

/// (a) Silent past the lease, then "stands": at the base the turn ends; after the row it ends
/// WHOLE, with one take, one start and one end, and its journal shows no step begun in the silence.
#[cfg(target_os = "linux")]
#[test]
fn silent_past_the_lease_then_stands_ends_whole() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("When is high water?");
    let gate = Gate::new(&lead.home.seats);
    lead.starts_at(&gate.door(), json!({}));

    lead.asked();
    let last_stands = gate.silence_and_wait_blocked();
    wait_past_lease(last_stands);

    // Past the 10 s lease: the turn has NOT ended; it holds.
    assert!(
        lead.home.clock_events("end").is_empty(),
        "turn ended during silence: {:?}",
        lead.home.clock_events("end")
    );

    // Answer the in-flight ask during silence; its answer is taken, and the next step (close) holds.
    lead.says(reply("At nine."));
    wait_model_applied(&lead);
    thread::sleep(QUIET_LOOK);
    assert_eq!(
        lead.steps().len(),
        1,
        "a step began in silence: {:?}",
        lead.steps()
    );
    lead.has_said(&[], "Incomplete");
    assert!(lead.home.clock_events("end").is_empty());

    // Now the door answers "stands" with a fresh post-lapse read: the turn resumes and ends whole.
    gate.open();
    let end = lead.ends(1);
    shows!(end, {"outcome": "complete", "turn": lead.turns()[0]["turn"]});
    lead.has_said(&["At nine."], "Complete");
    let steps = lead.steps();
    assert_eq!(steps.len(), 2, "{steps:?}");
    assert_eq!(
        (steps[0].0.as_str(), steps[1].0.as_str()),
        ("model", "close")
    );
    assert!(steps[0].1["Applied"].is_object() && steps[1].1["Complete"].is_object());
    shows!(lead.home.wake(&lead.team), {"takes": 1});
    assert_eq!(lead.home.clock_events("start").len(), 1);
    assert_eq!(lead.home.clock_events("end").len(), 1);
    lead.rests(1);
    lead.clock_stops();
}

/// (b) Silent, then ENDED: the turn stops at that word; nothing begun between.
#[cfg(target_os = "linux")]
#[test]
fn silent_then_ended_stops_at_that_word() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("Are the moorings fast?");
    let gate = Gate::new(&lead.home.seats);
    lead.starts_at(&gate.door(), json!({}));

    lead.asked();
    let last_stands = gate.silence_and_wait_blocked();
    wait_past_lease(last_stands);
    assert!(lead.home.clock_events("end").is_empty());

    // Answer arrives during silence; the turn holds before beginning `close`.
    lead.says(reply("They are fast."));
    wait_model_applied(&lead);
    thread::sleep(QUIET_LOOK);
    assert_eq!(lead.steps().len(), 1, "{:?}", lead.steps());
    lead.has_said(&[], "Incomplete");
    assert!(lead.home.clock_events("end").is_empty());

    // The Owner pauses the wakes, and the door delivers that ENDED word.
    lead.home.wakes("paused");
    let word_at = Instant::now();
    gate.open();
    let end = lead.ends(1);
    assert!(
        word_at.elapsed() < Duration::from_secs(5),
        "did not stop promptly on ENDED: {:?}",
        word_at.elapsed()
    );
    shows!(end, {"outcome": "stopped", "turn": null});
    assert_eq!(
        lead.steps().len(),
        1,
        "a step began before ENDED: {:?}",
        lead.steps()
    );
    assert_eq!(lead.steps()[0].0, "model");
    lead.has_said(&[], "Incomplete");
    shows!(lead.home.wake(&lead.team), {"takes": 1});
    assert_eq!(lead.home.clock_events("start").len(), 1);
    assert_eq!(lead.home.clock_events("end").len(), 1);
    lead.clock_stops();
}

/// (c) Silent for good: nothing begun after the lapse; the turn ends at its deadline, with the
/// deadline outcome.
#[cfg(target_os = "linux")]
#[test]
fn silent_for_good_begins_nothing_and_ends_at_its_deadline() {
    let deadline_s = 35u64;
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.home.wake_limits_with_deadline(1, 60, deadline_s);
    lead.is_asked("Are the moorings fast?");
    let gate = Gate::new(&lead.home.seats);
    lead.starts_at(&gate.door(), json!({}));

    lead.asked();
    let last_stands = gate.silence_and_wait_blocked();
    wait_past_lease(last_stands);

    // Past the 10 s lease, still well before the 35 s deadline: holding, not ended.
    assert!(
        lead.home.clock_events("end").is_empty(),
        "ended before deadline: {:?}",
        lead.home.clock_events("end")
    );

    lead.says(reply("Should never be said."));
    wait_model_applied(&lead);
    assert_eq!(lead.steps().len(), 1, "{:?}", lead.steps());
    lead.has_said(&[], "Incomplete");

    // The door stays silent for good: nothing begins, and the turn ends at its deadline.
    let end = lead.ends(1);
    shows!(end, {"outcome": "deadline", "turn": null});
    let elapsed_ms = end["elapsed_ms"].as_u64().expect("elapsed_ms recorded");
    assert!(
        elapsed_ms >= (deadline_s - 1) * 1_000,
        "ended too soon for {deadline_s}s deadline: {elapsed_ms} ms"
    );
    assert_eq!(
        lead.steps().len(),
        1,
        "a step began after lapse: {:?}",
        lead.steps()
    );
    assert_eq!(lead.steps()[0].0, "model");
    lead.has_said(&[], "Incomplete");
    shows!(lead.home.wake(&lead.team), {"takes": 1});
    assert_eq!(lead.home.clock_events("start").len(), 1);
    assert_eq!(lead.home.clock_events("end").len(), 1);
    gate.close();
}

/// (d) A pause heard while the door answers stops the turn as fast as today.
#[cfg(target_os = "linux")]
#[test]
fn a_pause_heard_while_the_door_answers_is_as_fast_as_today() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("Are the moorings fast?");
    lead.starts(json!({}));

    lead.asked();
    let paused_at = Instant::now();
    lead.home.wakes("paused");
    let end = lead.ends(1);
    let took = paused_at.elapsed();
    shows!(end, {"outcome": "stopped", "turn": null});
    assert!(
        took < Duration::from_secs(5),
        "pause took {took:?} while the door answered (lease is {LEASE:?})"
    );
    lead.says(reply("They are fast."));
    lead.home.wakes("resumed");
    lead.has_said(&[], "Incomplete");
    lead.rests(1);
    lead.clock_stops();
}

/// (e) An ask of a model in flight at the lapse: its answer is taken when it comes; the next
/// step waits for the door.
#[cfg(target_os = "linux")]
#[test]
fn an_ask_in_flight_at_the_lapse_is_taken_and_the_next_step_waits() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("When is high water?");
    let gate = Gate::new(&lead.home.seats);
    lead.starts_at(&gate.door(), json!({}));

    // Ask #1 is in flight when the door falls silent and the lease lapses.
    lead.asked();
    let last_stands = gate.silence_and_wait_blocked();
    wait_past_lease(last_stands);

    // Still in flight at the lapse: open `model` step, no end event.
    assert!(lead.home.clock_events("end").is_empty());
    assert_eq!(lead.steps(), vec![("model".into(), Value::Null)]);

    // The model answers during the silence: the answer is taken immediately (`Applied`),
    // while the next step (`read_pins`) waits for the door.
    lead.says(json!({"op": "read_pins"}));
    wait_model_applied(&lead);
    thread::sleep(QUIET_LOOK);
    assert_eq!(
        lead.steps().len(),
        1,
        "next step began during silence: {:?}",
        lead.steps()
    );
    assert!(
        lead.home
            .receipts()
            .iter()
            .all(|receipt| receipt["verb"] != "board.room_pin.read"),
        "read_pins ran during silence"
    );
    assert!(lead.home.clock_events("end").is_empty());

    // Once the door answers "stands" after the lapse, the next step runs and Ask #2 receives it.
    gate.open();
    let ask2 = lead.asked();
    assert!(
        ask2.observed().contains("board.room_pin.read"),
        "read_pins did not run after resume: {}",
        ask2.data
    );
    lead.says(reply("At nine."));
    let end = lead.ends(1);
    shows!(end, {"outcome": "complete", "turn": lead.turns()[0]["turn"]});
    let ops: Vec<String> = lead.steps().into_iter().map(|(op, _)| op).collect();
    assert_eq!(ops, ["model", "read.1", "model", "close"]);
    lead.has_said(&["At nine."], "Complete");
    shows!(lead.home.wake(&lead.team), {"takes": 1});
    assert_eq!(lead.home.clock_events("start").len(), 1);
    assert_eq!(lead.home.clock_events("end").len(), 1);
    lead.rests(1);
    lead.clock_stops();
}

/// (f) A word read before the lapse that arrives late renews nothing (even when its own lease
/// would still extend past `now`); a subsequent fresh word read after the lapse resumes the turn.
#[cfg(target_os = "linux")]
#[test]
fn a_late_word_renews_nothing() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("When is high water?");
    let gate = Gate::new(&lead.home.seats);
    lead.starts_at(&gate.door(), json!({}));

    lead.asked();
    let baseline = gate.silence_and_wait_blocked();

    // At ~4 s (well BEFORE the 10 s lapse), let one poll reach the real door and capture its reply.
    // When delivered at ~10.5 s (AFTER the lapse), `read_at + 10s ~= 14s > 10.5s`, so only a
    // check that rejects pre-lapse reads after a lapse keeps it from renewing.
    let pre_lapse_at = Duration::from_secs(4);
    if let Some(left) = pre_lapse_at.checked_sub(baseline.elapsed()) {
        thread::sleep(left);
    }
    let _captured_ms = gate.capture_one_pre_lapse();
    assert!(
        baseline.elapsed() < LEASE - Duration::from_secs(2),
        "pre-lapse capture happened too close to the lapse: {:?}",
        baseline.elapsed()
    );

    // Wait past the 10 s lease so the permission is held, then let the model answer.
    wait_past_lease(baseline);
    assert!(lead.home.clock_events("end").is_empty());
    lead.says(reply("Only after a fresh word."));
    wait_model_applied(&lead);

    // Deliver the late pre-lapse word while keeping subsequent polls blocked.
    gate.deliver_captured_and_keep_silent();
    thread::sleep(QUIET_LOOK);

    // Still before `4s + 10s = 14s`, and the late word must have renewed NOTHING (and ended nothing).
    assert_eq!(
        lead.steps().len(),
        1,
        "a late pre-lapse word wrongly renewed the permission: {:?}",
        lead.steps()
    );
    lead.has_said(&[], "Incomplete");
    assert!(lead.home.clock_events("end").is_empty());

    // Now allow a fresh post-lapse word: the permission lives again and the turn finishes whole.
    gate.open();
    let end = lead.ends(1);
    shows!(end, {"outcome": "complete", "turn": lead.turns()[0]["turn"]});
    lead.has_said(&["Only after a fresh word."], "Complete");
    shows!(lead.home.wake(&lead.team), {"takes": 1});
    assert_eq!(lead.home.clock_events("start").len(), 1);
    assert_eq!(lead.home.clock_events("end").len(), 1);
    lead.rests(1);
    lead.clock_stops();
}

#[cfg(target_os = "macos")]
#[path = "../src/inference.rs"]
mod inference;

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
    let profile = lead.profile_at(&gate.door(), orders);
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
    gate.silence_and_wait_blocked();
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
            lead.is_asked("When is high water?");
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
            shows!(end, {"outcome": "complete", "turn": lead.turns()[0]["turn"]});
            assert_eq!(attempts.get(), 2);
            lead.has_said(&["At nine."], "Complete");
            let steps = lead.steps_in(home);
            assert_eq!(steps.len(), 2, "{steps:?}");
            assert_eq!(
                (steps[0].0.as_str(), steps[1].0.as_str()),
                ("model", "close")
            );
            assert!(steps[0].1["Applied"].is_object() && steps[1].1["Complete"].is_object());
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
            lead.is_asked("When is high water?");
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
                            assert!(!gate.state.lock().unwrap().drop_opening_read);
                            assert_eq!(permission.since(mark), Since::Live);
                            assert!(lead.steps_in(&folder).is_empty());
                            seen.set(true);
                        } else {
                            first = permission.wait_live_mark();
                            gate.state.lock().unwrap().drop_opening_read = true;
                        }
                    }
                },
            );
            assert!(retried.get(), "the lost opening read was not retried");
            shows!(end, {"outcome": "complete", "turn": lead.turns()[0]["turn"]});
            lead.has_said(&["At nine."], "Complete");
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
            lead.is_asked("When is high water?");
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
                        gate.silence_and_wait_blocked();
                        gate.state.lock().unwrap().lose_turn_read = Some(permission.clone());
                    }
                    Point::Held => {
                        assert!(permission.is_held());
                        assert!(gate.state.lock().unwrap().lose_turn_read.is_none());
                        assert_eq!(lead.steps_in(&folder).len(), 1);
                        lead.has_said(&[], "Incomplete");
                        seen.set(true);
                        resume(gate, permission);
                    }
                    _ => {}
                },
            );
            assert!(held.get(), "the lost door read did not hold");
            shows!(end, {"outcome": "complete", "turn": lead.turns()[0]["turn"]});
            lead.has_said(&["At nine."], "Complete");
            let ops: Vec<String> = lead.steps_in(home).into_iter().map(|(op, _)| op).collect();
            assert_eq!(ops, ["model", "program", "close"]);
            shows!(lead.home.wake(&lead.team), {"takes": 1});
        },
    );
}
