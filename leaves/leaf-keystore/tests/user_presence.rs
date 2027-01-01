//! Observable confirmation, expiry and lock behavior through the public gate.

use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use leaf_keystore::{
    DEVICE_PIN_WAIT_SECS, DEVICE_PIN_WRONG_TRIES, ManualPresenceClock, NoPromptPresence,
    PRESENCE_WINDOW_SECS,
    PresenceCapability::{self, DevicePin, DevicePrompt},
    PresenceClock,
    PresenceConfirmation::{Prompted, WithinWindow},
    PresenceError::{self, *},
    PresenceGate, PresenceInstant, PresenceWindow, ScriptedPresence, UserPresence,
    WindowsScreenSession,
};

const WINDOW_MS: u64 = 15 * 60 * 1_000;
const WALL_START_MS: u64 = 1_000_000;
const MONOTONIC_START_MS: u64 = 5_000;
const REASON: &str = "confirm a change to your vault";
const PIN: &[u8] = b"quiet harbor seven lanterns";
const WRONG: &[u8] = b"quiet harbor seven lantern";
const TIMEOUT: Duration = Duration::from_secs(20);

fn clock() -> Arc<ManualPresenceClock> {
    ManualPresenceClock::new(WALL_START_MS, MONOTONIC_START_MS)
}

fn scripted(
    device: ScriptedPresence,
) -> (
    PresenceGate,
    Arc<ScriptedPresence>,
    Arc<ManualPresenceClock>,
) {
    let clock = clock();
    let device = Arc::new(device);
    let gate = PresenceGate::new(device.clone(), PresenceWindow::new(clock.clone()));
    (gate, device, clock)
}

fn pin() -> (
    PresenceGate,
    Arc<ScriptedPresence>,
    Arc<ManualPresenceClock>,
) {
    scripted(ScriptedPresence::with_device_pin(Some(PIN)))
}

#[test]
fn a_confirmation_lasts_fifteen_minutes_on_both_clocks() {
    assert_eq!(PRESENCE_WINDOW_SECS, 900);
    for (wall, monotonic) in [(WINDOW_MS, 0), (0, WINDOW_MS), (WINDOW_MS, WINDOW_MS)] {
        let (gate, device, clock) = scripted(ScriptedPresence::new([Ok(()); 2]));
        assert_eq!(gate.capability(), DevicePrompt);
        assert!(!gate.window_is_open());
        assert_eq!(gate.confirm(REASON), Ok(Prompted));
        assert_eq!(device.reasons(), [REASON]);
        assert!(gate.window_is_open());
        let at = |delta| {
            clock.set(
                WALL_START_MS + wall.saturating_sub(delta),
                MONOTONIC_START_MS + monotonic.saturating_sub(delta),
            )
        };
        at(1);
        assert_eq!(gate.confirm("another change"), Ok(WithinWindow));
        assert_eq!(device.prompts(), 1);
        at(0);
        assert!(!gate.window_is_open(), "wall {wall}, monotonic {monotonic}");
        assert_eq!(gate.confirm(REASON), Ok(Prompted));
        clock.advance(WINDOW_MS - 1);
        assert_eq!(gate.confirm(REASON), Ok(WithinWindow));
        assert_eq!(device.prompts(), 2);
    }
}

#[test]
fn a_rollback_or_lock_ends_a_confirmation_for_good() {
    let (gate, device, clock) = scripted(ScriptedPresence::new([Ok(()); 5]));
    assert_eq!(gate.confirm(REASON), Ok(Prompted));
    for (wall, mono) in [
        (WALL_START_MS - 1, MONOTONIC_START_MS + 1),
        (WALL_START_MS + 1, MONOTONIC_START_MS - 1),
    ] {
        clock.set(wall, mono);
        assert!(!gate.window_is_open());
        clock.set(WALL_START_MS, MONOTONIC_START_MS);
        assert!(!gate.window_is_open());
        assert_eq!(gate.confirm(REASON), Ok(Prompted));
    }
    gate.end_window();
    assert!(!gate.window_is_open());
    assert_eq!(gate.confirm(REASON), Ok(Prompted));
    device.set_screen_locked(true);
    assert_eq!(gate.confirm(REASON), Err(ScreenLocked));
    assert_eq!(device.prompts(), 4);
    device.set_screen_locked(false);
    assert!(!gate.window_is_open());
    assert_eq!(gate.confirm(REASON), Ok(Prompted));
    assert_eq!(device.prompts(), 5);
}

#[test]
fn a_refusal_preserves_its_reason_and_only_a_success_opens_the_window() {
    let refusals = [Declined, NoAnswer, Platform("local authentication", -1004)];
    let answers = refusals.into_iter().map(Err).chain([Ok(())]);
    let (gate, device, _) = scripted(ScriptedPresence::new(answers));
    for error in refusals {
        assert_eq!(gate.confirm(REASON), Err(error));
        assert!(!gate.window_is_open());
    }
    for open in [false, true] {
        if open {
            assert_eq!(gate.confirm(REASON), Ok(Prompted));
        }
        assert!(matches!(gate.confirm_with_secret(PIN), Err(NoPrompt(_))));
        assert_eq!(gate.window_is_open(), open);
    }
    assert_eq!(device.prompts(), 4);
    assert_eq!(device.secrets_checked(), 0);
    assert_eq!(device.window_ends(), 0);
}

#[test]
fn a_device_without_a_prompt_or_pin_refuses_both_methods() {
    const WHY: &str = "this keystore has no unlock prompt";
    let gate = PresenceGate::new(
        Arc::new(NoPromptPresence::new(WHY)),
        PresenceWindow::new(clock()),
    );
    assert_eq!(gate.capability(), PresenceCapability::NoPrompt(WHY));
    assert_eq!(gate.confirm(REASON), Err(NoPrompt(WHY)));
    assert_eq!(gate.confirm_with_secret(PIN), Err(NoPrompt(WHY)));
    assert!(!gate.window_is_open());

    let (gate, device, _) = scripted(ScriptedPresence::with_device_pin(None));
    assert_eq!(gate.capability(), DevicePin { set: false });
    assert!(matches!(gate.confirm(REASON), Err(NoPrompt(_))));
    assert!(matches!(gate.confirm_with_secret(PIN), Err(NoPrompt(_))));
    assert_eq!(device.secrets_checked(), 0);
    assert!(!gate.window_is_open());

    #[cfg(not(any(target_vendor = "apple", windows)))]
    {
        let platform = PresenceGate::platform();
        assert!(matches!(
            platform.capability(),
            PresenceCapability::NoPrompt(_)
        ));
        assert!(matches!(platform.confirm(REASON), Err(NoPrompt(_))));
        assert!(!platform.window_is_open());
        assert!(matches!(
            leaf_keystore::platform_user_presence().confirm(REASON),
            Err(NoPrompt(_))
        ));
    }
}

fn wait_until(ready: impl Fn() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for the gate");
        thread::sleep(Duration::from_millis(1));
    }
}

struct Held {
    device: ScriptedPresence,
    shown: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl Held {
    fn pause(&self) {
        self.shown.send(()).unwrap();
        self.release.lock().unwrap().recv_timeout(TIMEOUT).unwrap();
    }
}

impl UserPresence for Held {
    fn capability(&self) -> PresenceCapability {
        self.device.capability()
    }

    fn confirm(&self, reason: &str) -> Result<(), PresenceError> {
        if self.capability() == DevicePrompt {
            self.pause();
        }
        self.device.confirm(reason)
    }

    fn confirm_with_secret(&self, secret: &[u8]) -> Result<(), PresenceError> {
        self.pause();
        self.device.confirm_with_secret(secret)
    }

    fn screen_is_locked(&self) -> bool {
        self.device.screen_is_locked()
    }
    fn window_ended(&self) {
        self.device.window_ended();
    }
}

fn with_held_answer(
    device: ScriptedPresence,
    run: impl FnOnce(&PresenceGate, &ScriptedPresence, &mpsc::Receiver<()>, mpsc::Sender<()>),
) {
    let (shown, checks) = mpsc::channel();
    let (answer, held) = mpsc::channel();
    let presence = Arc::new(Held {
        device,
        shown,
        release: Mutex::new(held),
    });
    let gate = PresenceGate::new(presence.clone(), PresenceWindow::new(clock()));
    run(&gate, &presence.device, &checks, answer);
    assert!(checks.try_recv().is_err(), "extra prompt");
}

#[test]
fn two_acts_at_once_show_one_prompt() {
    let start = Barrier::new(3);
    with_held_answer(
        ScriptedPresence::new([Ok(())]),
        |gate, device, checks, answer| {
            thread::scope(|scope| {
                let act = || {
                    start.wait();
                    gate.confirm(REASON)
                };
                let acts = [scope.spawn(act), scope.spawn(act)];
                start.wait();
                checks.recv_timeout(TIMEOUT).unwrap();
                // Each act reads the lock on entry, and the first checks again before prompting.
                wait_until(|| device.screen_lock_reads() >= 3);
                assert!(checks.try_recv().is_err());
                answer.send(()).unwrap();
                let mut results = acts.map(|act| act.join().unwrap());
                results.sort_by_key(|outcome| *outcome != Ok(Prompted));
                assert_eq!(results, [Ok(Prompted), Ok(WithinWindow)]);
            });
        },
    );
}

#[test]
fn an_interrupted_confirmation_cannot_outlast_the_lock() {
    for pin in [false, true] {
        for still_locked in [false, true] {
            let device = if pin {
                ScriptedPresence::with_device_pin(Some(PIN))
            } else {
                ScriptedPresence::new([Ok(()); 2])
            };
            with_held_answer(device, |gate, device, checks, answer| {
                thread::scope(|scope| {
                    let first = scope.spawn(|| {
                        if pin {
                            gate.confirm_with_secret(PIN)
                        } else {
                            gate.confirm(REASON).map(|_| ())
                        }
                    });
                    checks.recv_timeout(TIMEOUT).unwrap();
                    let next = if !pin && !still_locked {
                        let reads = device.screen_lock_reads();
                        let waiting = scope.spawn(|| gate.confirm(REASON));
                        wait_until(|| device.screen_lock_reads() > reads);
                        Some(waiting)
                    } else {
                        None
                    };
                    if still_locked {
                        device.set_screen_locked(true);
                    } else {
                        gate.end_window();
                    }
                    assert_eq!(device.window_ends(), 0);
                    answer.send(()).unwrap();
                    assert_eq!(first.join().unwrap(), Err(ScreenLocked));
                    device.set_screen_locked(false);
                    assert!(!gate.window_is_open());
                    assert_eq!(device.window_ends(), usize::from(pin));
                    if let Some(waiting) = next {
                        checks.recv_timeout(TIMEOUT).unwrap();
                        answer.send(()).unwrap();
                        assert_eq!(waiting.join().unwrap(), Ok(Prompted));
                        assert!(gate.window_is_open());
                        assert_eq!(gate.confirm(REASON), Ok(WithinWindow));
                    }
                });
            });
        }
    }
}

#[test]
fn a_waiting_act_uses_a_successful_pin_check() {
    with_held_answer(
        ScriptedPresence::with_device_pin(Some(PIN)),
        |gate, device, checks, answer| {
            thread::scope(|scope| {
                let typing = scope.spawn(|| gate.confirm_with_secret(PIN));
                checks.recv_timeout(TIMEOUT).unwrap();
                let reads = device.screen_lock_reads();
                let act = scope.spawn(|| gate.confirm(REASON));
                wait_until(|| device.screen_lock_reads() > reads);
                answer.send(()).unwrap();
                assert_eq!(typing.join().unwrap(), Ok(()));
                assert_eq!(act.join().unwrap(), Ok(WithinWindow));
            });
        },
    );
}

#[test]
fn a_clock_reading_from_before_a_confirm_does_not_end_the_window_it_opened() {
    struct Delayed {
        clock: Arc<ManualPresenceClock>,
        first: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
    }
    impl PresenceClock for Delayed {
        fn now(&self) -> PresenceInstant {
            let instant = self.clock.now();
            let first = self.first.lock().unwrap().take();
            if let Some((taken, release)) = first {
                taken.send(()).unwrap();
                // A confirmation holding the window lock waits for this reading to return.
                let _ = release.recv_timeout(Duration::from_millis(500));
            }
            instant
        }
    }
    let clock = clock();
    let (taken, readings) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let device = Arc::new(ScriptedPresence::new([Ok(())]));
    let delayed = Delayed {
        clock: clock.clone(),
        first: Mutex::new(Some((taken, held))),
    };
    let gate = PresenceGate::new(device.clone(), PresenceWindow::new(Arc::new(delayed)));
    thread::scope(|scope| {
        let reader = scope.spawn(|| gate.window_is_open());
        readings.recv_timeout(TIMEOUT).unwrap();
        clock.advance(1);
        assert_eq!(gate.confirm(REASON), Ok(Prompted));
        let _ = release.send(());
        assert!(!reader.join().unwrap());
    });
    assert!(gate.window_is_open());
    assert_eq!(gate.confirm(REASON), Ok(WithinWindow));
    assert_eq!(device.prompts(), 1);
}

#[test]
fn watches_end_idle_windows_once_and_stop_after_the_gate_drops() {
    for lock in [false, true] {
        let (gate, device, clock) = if lock {
            scripted(ScriptedPresence::new([Ok(()); 2]))
        } else {
            pin()
        };
        gate.watch_screen_lock(Duration::from_millis(5)).unwrap();
        // The first read may have begun before the last state change.
        let polled = || {
            let target = device.screen_lock_reads() + 2;
            wait_until(|| device.screen_lock_reads() >= target);
        };
        if lock {
            assert_eq!(gate.confirm(REASON), Ok(Prompted));
        } else {
            gate.confirm_with_secret(PIN).unwrap();
        }
        polled();
        assert_eq!(device.window_ends(), 0);
        if lock {
            device.set_screen_locked(true);
        } else {
            clock.advance(WINDOW_MS);
        }
        wait_until(|| device.window_ends() == 1);
        device.set_screen_locked(false);
        polled();
        assert_eq!(device.window_ends(), 1);
        if lock {
            assert_eq!(gate.confirm(REASON), Ok(Prompted));
            assert_eq!(device.prompts(), 2);
        } else {
            assert_eq!(gate.confirm(REASON), Err(PinRequired));
        }
        drop(gate);
        wait_until(|| Arc::strong_count(&device) == 1);
    }

    let device = Arc::new(ScriptedPresence::with_device_pin(Some(PIN)));
    let gate = PresenceGate::watched(device.clone());
    assert_eq!(gate.capability(), DevicePin { set: true });
    gate.confirm_with_secret(PIN).unwrap();
    assert!(gate.window_is_open());
    device.set_screen_locked(true);
    wait_until(|| device.window_ends() == 1);
    device.set_screen_locked(false);
    assert_eq!(gate.confirm(REASON), Err(PinRequired));
}

#[test]
fn a_pin_confirms_for_one_window_and_a_wrong_pin_closes_it() {
    let (gate, device, clock) = pin();
    assert_eq!(gate.capability(), DevicePin { set: true });
    assert_eq!(gate.confirm(REASON), Err(PinRequired));
    assert!(!gate.window_is_open());
    assert_eq!(device.secrets_checked(), 0);

    gate.confirm_with_secret(PIN).unwrap();
    assert!(gate.window_is_open());
    assert_eq!(gate.confirm(REASON), Ok(WithinWindow));
    clock.advance(WINDOW_MS - 1);
    assert_eq!(gate.confirm("another change"), Ok(WithinWindow));
    assert_eq!(device.window_ends(), 0);
    clock.advance(1);
    assert_eq!(gate.confirm(REASON), Err(PinRequired));
    assert_eq!(device.secrets_checked(), 1);
    assert_eq!(device.prompts(), 0);

    let (gate, device, _) = pin();
    for ends in 0..=1 {
        assert_eq!(gate.confirm_with_secret(WRONG), Err(WrongPin));
        assert!(!gate.window_is_open());
        assert_eq!(gate.confirm(REASON), Err(PinRequired));
        assert_eq!(device.window_ends(), ends);
        gate.confirm_with_secret(PIN).unwrap();
        assert!(gate.window_is_open());
        assert_eq!(gate.confirm(REASON), Ok(WithinWindow));
    }
}

#[test]
fn the_fifth_wrong_pin_blocks_the_backend_for_fifteen_minutes() {
    assert_eq!((DEVICE_PIN_WRONG_TRIES, DEVICE_PIN_WAIT_SECS), (5, 900));
    let four_attempts = |gate: &PresenceGate| {
        for _ in 0..4 {
            assert_eq!(gate.confirm_with_secret(WRONG), Err(WrongPin));
        }
        assert_eq!(gate.typed_secret_wait_secs(), None);
    };
    for (wall, monotonic) in [(true, true), (true, false), (false, true)] {
        let (gate, device, clock) = pin();
        four_attempts(&gate);
        assert_eq!(
            gate.confirm_with_secret(WRONG),
            Err(TooManyTries { wait_secs: 900 })
        );
        assert_eq!(gate.typed_secret_wait_secs(), Some(900));
        assert_eq!(device.secrets_checked(), 5);

        // The monotonic clock stops during sleep. The wall clock can roll back.
        let advance = |delta| {
            clock.set(
                if wall {
                    WALL_START_MS + delta
                } else {
                    WALL_START_MS - 1
                },
                MONOTONIC_START_MS + if monotonic { delta } else { 0 },
            )
        };
        for (elapsed, wait_secs) in [(0, 900), (1_000, 899), (WINDOW_MS - 1, 1)] {
            advance(elapsed);
            assert_eq!(
                gate.confirm_with_secret(PIN),
                Err(TooManyTries { wait_secs })
            );
            assert_eq!(device.secrets_checked(), 5);
            assert!(!gate.window_is_open());
        }
        advance(WINDOW_MS);
        assert_eq!(gate.typed_secret_wait_secs(), None);
        gate.confirm_with_secret(PIN).unwrap();
        assert!(gate.window_is_open());
        four_attempts(&gate);
        gate.confirm_with_secret(PIN).unwrap();
        four_attempts(&gate);
        assert_eq!(
            gate.confirm_with_secret(WRONG),
            Err(TooManyTries { wait_secs: 900 })
        );
    }
}

#[test]
fn each_end_of_the_window_tells_the_backend_once() {
    let (gate, device, clock) = pin();
    gate.confirm_with_secret(PIN).unwrap();
    assert_eq!(device.window_ends(), 0);
    for _ in 0..2 {
        gate.end_window();
        assert_eq!(device.window_ends(), 1);
    }

    gate.confirm_with_secret(PIN).unwrap();
    device.set_screen_locked(true);
    assert!(!gate.window_is_open());
    assert_eq!(device.window_ends(), 2);
    assert_eq!(gate.confirm(REASON), Err(ScreenLocked));
    let checked = device.secrets_checked();
    assert_eq!(gate.confirm_with_secret(PIN), Err(ScreenLocked));
    assert_eq!(device.secrets_checked(), checked);
    assert_eq!(device.window_ends(), 2);
    device.set_screen_locked(false);

    gate.confirm_with_secret(PIN).unwrap();
    clock.advance(WINDOW_MS);
    for _ in 0..2 {
        assert!(!gate.window_is_open());
        assert_eq!(device.window_ends(), 3);
    }
    gate.confirm_with_secret(PIN).unwrap();
    gate.confirm_with_secret(PIN).unwrap();
    assert_eq!(device.window_ends(), 4);
    assert!(gate.window_is_open());
    drop(gate);
    assert_eq!(device.window_ends(), 5);
}

#[test]
fn local_authentication_preserves_declines_unavailability_and_platform_codes() {
    let refusal = PresenceError::from_local_authentication_code;
    for code in [-1, -2, -3] {
        assert_eq!(refusal(code), Declined);
    }
    for code in [-4, -9] {
        assert_eq!(refusal(code), NoAnswer);
    }
    for code in [-5, -1004] {
        assert!(matches!(refusal(code), NoPrompt(_)));
    }
    assert_ne!(refusal(-5), refusal(-1004));
    for code in ([-6, -7, -8, 0, 1, i64::MIN, i64::MAX])
        .into_iter()
        .chain(-14..=-10)
    {
        assert_eq!(refusal(code), Platform("local authentication", code));
    }
}

#[test]
fn windows_hello_agrees_on_availability_and_consent_reasons() {
    let answer = PresenceError::user_consent_verification;
    let capability = PresenceCapability::from_user_consent_availability;
    assert_eq!(answer(0), Ok(()));
    for code in [0, 4] {
        assert_eq!(capability(code), DevicePrompt);
    }
    for code in [5, 6] {
        assert_eq!(answer(code), Err(Declined));
    }
    for code in [1, 2, 3] {
        let Err(NoPrompt(reason)) = answer(code) else {
            panic!("unexpected answer to {code}");
        };
        assert_eq!(capability(code), PresenceCapability::NoPrompt(reason));
    }
    assert_ne!(answer(1), answer(2));
    assert_ne!(answer(2), answer(3));
    assert_ne!(answer(1), answer(3));
    for code in [5, -1, i32::MAX] {
        assert!(matches!(capability(code), PresenceCapability::NoPrompt(_)));
    }
    for code in [4, 7, -1, i32::MIN, i32::MAX] {
        assert_eq!(
            answer(code),
            Err(Platform("user consent verification result", code.into()))
        );
    }
}

#[test]
fn only_absent_windows_interop_counts_as_a_missing_prompt() {
    let refusal = PresenceError::from_consent_interop_activation;
    // E_NOINTERFACE on older Windows, or REGDB_E_CLASSNOTREG.
    let missing = refusal(0x8000_4002_u32.cast_signed());
    assert!(matches!(missing, NoPrompt(_)));
    assert_eq!(missing, refusal(0x8004_0154_u32.cast_signed()));
    for code in [
        0x8007_000E_u32,
        0x8000_4005,
        0x8007_0005,
        0x8004_01F0,
        0x8001_0108,
        0x8000_4001,
        0,
        1,
        0x8000_0000,
        0x7fff_ffff,
    ] {
        let hr = code.cast_signed();
        assert_eq!(
            refusal(hr),
            Platform("user consent verifier activation", hr.into())
        );
    }
}

#[test]
fn only_an_active_windows_session_that_says_unlocked_reads_as_unlocked() {
    use WindowsScreenSession::*;
    let session = WindowsScreenSession::from_session_info;
    assert_eq!(session(1, 0, 1), Unlocked);
    assert_eq!(session(1, 0, 0), Locked);
    for flags in [-1, 2, i32::MAX] {
        assert_eq!(session(1, 0, flags), Unreadable);
    }
    for flags in [0, 1, -1] {
        for state in [1, 4, 5, 8, -1] {
            assert_eq!(session(3, state, flags), OffScreen);
        }
        for state in [0, 4] {
            assert_eq!(session(0, state, flags), Services);
        }
    }
}
