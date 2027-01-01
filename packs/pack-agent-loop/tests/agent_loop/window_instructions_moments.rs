use super::talk;
use crate::laboratory::*;
use core_gate::host::CallAnswer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl,
    HookOutcome, HookPoint, OutcomeKind, Phase, Pin, VerbDecl, VerbPattern, VerbSelector, Version,
};
use pack_agent_loop::forms::{
    MomentAt, RunRef, SeatEnd, SeatRun, StepEnd, StepPart, WindowPart, WindowPartName, fold,
};
use pack_agent_loop::{effects, outside, verbs};
use proofs_host::{Build, decode};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const MOMENTS: [Name; 4] = [
    verbs::MOMENT_WAKE,
    verbs::MOMENT_GENERATE,
    verbs::MOMENT_REPLY,
    verbs::MOMENT_REST,
];

#[derive(Default, Clone)]
struct Log {
    seen: Arc<Mutex<Vec<(Name, MomentAt)>>>,
    skip: Arc<Mutex<Option<Name>>>,
}

struct Observer {
    pin: Pin,
    phase: Phase,
    log: Log,
}

impl Log {
    fn observe(&self, build: Build, phase: Phase) -> Build {
        let selector = VerbSelector {
            verbs: MOMENTS.into_iter().map(VerbPattern::Exact).collect(),
            keys: vec![],
        };
        let (at, outcomes) = match phase {
            Phase::Before => (
                HookAt::Before(selector),
                vec![OutcomeKind::Continue, OutcomeKind::Skip],
            ),
            Phase::After => (HookAt::After(selector), vec![OutcomeKind::Continue]),
        };
        let mut decl = Declaration::new(Name::new("observer"), Version::new(0, 1, 0));
        decl.body = BodyForm::Compiled;
        decl.grant_asked.powers = MOMENTS.into_iter().collect();
        decl.hooks = vec![HookDecl {
            name: Name::new("observer.moments"),
            at,
            actors: vec![],
            priority: 10,
            outcomes,
        }];
        let observer = Observer {
            pin: decl.pin(),
            phase,
            log: self.clone(),
        };
        build.with_pack(decl, observer)
    }

    fn count(&self, verb: Name) -> usize {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| *name == verb)
            .count()
    }
}

impl CompiledBody for Observer {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        panic!("unexpected observer verb {name}")
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        assert_eq!(point.phase, self.phase);
        let input: ActInput = decode(&point.args);
        self.log
            .seen
            .lock()
            .unwrap()
            .push((point.verb.clone(), decode(&input.args)));
        let outcome = if self.log.skip.lock().unwrap().as_ref() == Some(&point.verb) {
            HookOutcome::Skip {
                reason: "blocked by moment hook".into(),
            }
        } else {
            HookOutcome::Continue
        };
        Ok(vec![outcome])
    }
}

#[test]
fn a_skipped_moment_stops_the_step_before_the_model() {
    let log = Log::default();
    let mut l = Loop::scripted(log.observe(Build::default(), Phase::Before), &["rest()"]);
    let cause = l.message("wake", "Complete this step and rest.");
    let agent = l.v.owner_person().0;
    for (n, skip, count, end) in [
        (1, None, 4, SeatEnd::Ended),
        (
            2,
            Some(verbs::MOMENT_GENERATE),
            2,
            SeatEnd::Failed {
                word: Name::new("gate.skipped_by_hook"),
            },
        ),
    ] {
        *log.skip.lock().unwrap() = skip;
        let mut run = SeatRun {
            run: RunRef::OfAgent { agent, n },
            id: id(&format!("run-{n}")),
            agent,
            ..woken_by(&cause)
        };
        assert_eq!(l.drive(&mut run), end);
        let at = MomentAt {
            run: run.id,
            step: 0,
        };
        let expected = MOMENTS.map(|verb| (verb, at.clone()));
        assert_eq!(*log.seen.lock().unwrap(), expected[..count]);
        log.seen.lock().unwrap().clear();
        assert_eq!(l.sent().len(), 1);
    }
}

#[test]
fn folded_run_window_populates_fold_epoch_from_fold_window() {
    let key = RowKey::by_id(Name::new("memory.entity"), id("standing-epoch"));
    let epoch = fold::EpochRef {
        key: key.clone(),
        version: id("version-1"),
        number: 1,
        from: 0,
        through: 0,
    };
    let mut decl = Declaration::new(Name::new("fold"), Version::new(0, 1, 0));
    decl.body = BodyForm::Compiled;
    decl.verbs = vec![VerbDecl::read(
        outside::FOLD_WINDOW,
        Name::new("fold.form.window_args"),
        Name::new("fold.form.window"),
    )];
    let calls = Arc::new(AtomicUsize::new(0));
    let asked = calls.clone();
    let fold = harness::probe(&decl, move |call| {
        assert_eq!(call.name, &outside::FOLD_WINDOW);
        let args: fold::WindowArgs = call.args();
        assert_eq!((args.run, args.step), (id("folded-run"), 0));
        asked.fetch_add(1, Ordering::Relaxed);
        let head = fold::WindowHead {
            mode: fold::Mode::Own,
            epoch: Some(epoch.clone()),
        };
        // The full fold.window answer extends the header.
        Ok(harness::answer(&(head, [0u8; 8])))
    });
    let build = Build::default().with_pack(decl, fold);
    let mut l = Loop::scripted(build, &["rest()"]);
    let agent = l.v.owner_person().0;
    let mut run = SeatRun {
        id: id("folded-run"),
        run: RunRef::OfAgent { agent, n: 1 },
        agent,
        ..woken_by(&l.message("folded", "Continue from standing fold epoch."))
    };
    let win = l.window(&run);
    assert_eq!(win.parts[0].part, WindowPartName::Prefix);
    assert_eq!(
        win.parts[1],
        WindowPart {
            part: WindowPartName::Epoch,
            rows: vec![key.clone()]
        }
    );
    assert_eq!(l.drive(&mut run), SeatEnd::Ended);
    let opened = l
        .step_rows()
        .into_iter()
        .find_map(|row| match row.part {
            StepPart::Opened(opened) if row.step == 0 => Some(opened),
            _ => None,
        })
        .unwrap();
    assert_eq!(opened.fold_epoch, Some(key));
    assert!(calls.load(Ordering::Relaxed) > 0);
}

const ASK_DENIED: Name = Name::new("gate.ask_denied");

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Reply {
    Direct,
    Program,
    Speech,
}

#[test]
fn wake_and_generate_holds_precede_the_send() {
    for approved in [true, false] {
        check_hold(verbs::MOMENT_WAKE, Reply::Direct, 0, approved);
        check_hold(verbs::MOMENT_GENERATE, Reply::Direct, 1, approved);
    }
}

#[test]
fn a_held_reply_is_never_requested_again() {
    for approved in [true, false] {
        check_hold(verbs::MOMENT_REPLY, Reply::Direct, 2, approved);
        check_hold(verbs::MOMENT_REST, Reply::Direct, 3, approved);
    }
}

#[test]
fn a_hold_preserves_the_program_or_its_result() {
    for approved in [true, false] {
        check_hold(verbs::MOMENT_REPLY, Reply::Program, 2, approved);
        check_hold(verbs::MOMENT_REST, Reply::Program, 7, approved);
    }
}

#[test]
fn a_held_rest_never_reposts_the_reply() {
    for approved in [true, false] {
        check_hold(verbs::MOMENT_REST, Reply::Speech, 4, approved);
    }
}

fn check_hold(moment: Name, reply: Reply, tries: usize, approved: bool) {
    const PROGRAM: &str = "finish(String(6 * 7));";
    let log = Log::default();
    let build = log.observe(Build::default(), Phase::After);
    let mut l = match reply {
        Reply::Direct => Loop::scripted(build, &["rest()"]),
        Reply::Speech => Loop::scripted(talk::with_talk(build), &["rest()\nAll done."]),
        Reply::Program => Loop::scripted(
            build
                .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
                .with_javascript(100_000_000),
            &[PROGRAM, "rest()"],
        ),
    };
    let worker = l.admit_seat_agent("worker");
    let agent = worker.person.0;
    let mut posted_room = None;
    let mut run = if reply == Reply::Speech {
        let room = l.v.make_room(home(), &[worker.person]);
        posted_room = Some(room);
        let first = talk::post(&mut l, room, None, &["earlier"]);
        let wake = talk::post(&mut l, room, Some(first.turn), &["respond"]);
        talk::run(room, &wake, agent, l.v.owner_person().0)
    } else {
        let cause = l.message("wake", "Finish this step.");
        SeatRun {
            agent,
            run: RunRef::OfAgent { agent, n: 1 },
            ..woken_by(&cause)
        }
    };
    for _ in 0..tries {
        assert!(matches!(
            l.try_by(Some(worker.key), &mut run),
            SeatEnd::Parked { after_ms: 0, .. }
        ));
    }

    let ran = reply == Reply::Program && moment == verbs::MOMENT_REST;
    let posted = reply == Reply::Speech;
    let step = u64::from(ran);
    let sends = usize::from(tries >= 2) + usize::from(ran);
    let before = l.step_rows();
    let saved_turn = if tries >= 2 {
        let saved = l.closed(step);
        assert_eq!(saved.end, StepEnd::Waits { on: moment.clone() });
        if ran {
            let first = l.closed(0);
            assert_eq!(first.end, StepEnd::Ran);
            assert_eq!(first.console, "42");
        } else if reply == Reply::Program {
            assert_eq!(saved.replied.unwrap().program.as_deref(), Some(PROGRAM));
        }
        assert_eq!(saved.turn.is_some(), posted);
        if let Some(room) = posted_room {
            talk::assert_spoken(&mut l, room, saved.turn.unwrap(), agent);
        }
        saved.turn
    } else {
        assert_eq!(before.len(), tries);
        assert!(
            before
                .iter()
                .all(|row| matches!(row.part, StepPart::Opened(_)))
        );
        None
    };
    let check_effects = |l: &mut Loop| {
        assert_eq!(l.sent().len(), sends);
        assert_eq!(l.nested_calls(outside::CODEMODE_EXECUTE), usize::from(ran));
        assert_eq!(l.nested_calls(outside::TALK_TURN_POST), usize::from(posted));
        assert_eq!(l.step_rows(), before);
        assert_eq!(log.count(moment.clone()), 0);
        assert_eq!(log.count(verbs::MOMENT_REST), 0);
    };
    check_effects(&mut l);
    let hold = l.v.always_ask_for_effect(effects::MOMENT);
    assert!(matches!(
        l.try_held_as(&worker.key, &run),
        CallAnswer::Held { .. }
    ));
    let asks = l.v.open_asks();
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].verb.as_ref(), Some(&moment));
    check_effects(&mut l);

    if !approved {
        l.v.refuse_the_one_open_ask();
        let (_, refusals) = l.v.ticks_and_refusals(8);
        assert!(refusals.iter().any(|r| r.word == ASK_DENIED));
        assert_eq!(
            l.take_resumed(&mut run),
            SeatEnd::Failed { word: ASK_DENIED }
        );
        assert!(l.v.open_asks().is_empty());
        check_effects(&mut l);
        return;
    }
    l.v.answer_the_one_open_ask();
    l.v.ticks(8);
    assert!(l.v.open_asks().is_empty());
    assert_eq!(log.count(moment.clone()), 1);
    assert_eq!(
        l.sent().len(),
        sends + usize::from(moment == verbs::MOMENT_GENERATE)
    );
    let resumed = l.take_resumed(&mut run);
    if moment == verbs::MOMENT_REST {
        assert_eq!(resumed, SeatEnd::Ended);
    } else {
        assert!(matches!(resumed, SeatEnd::Parked { after_ms: 0, .. }));
        assert_eq!(log.count(verbs::MOMENT_REST), 0);
        if moment == verbs::MOMENT_REPLY {
            let on = if reply == Reply::Program {
                outside::CODEMODE_EXECUTE
            } else {
                verbs::MOMENT_REST
            };
            assert_eq!(l.closed(0).end, StepEnd::Waits { on });
        }
        assert!(
            l.step_rows()
                .iter()
                .any(|s| s.step == 0 && matches!(s.part, StepPart::Opened(_)))
        );
        l.v.take_back_mode_row(hold);
        assert_eq!(l.drive_by(Some(worker.key), &mut run), SeatEnd::Ended);
    }
    let programs = usize::from(reply == Reply::Program);
    assert_eq!(l.sent().len(), programs + 1);
    assert_eq!(l.nested_calls(outside::CODEMODE_EXECUTE), programs);
    assert_eq!(l.nested_calls(outside::TALK_TURN_POST), usize::from(posted));
    let rested = l.closed(programs as u64);
    assert_eq!(rested.end, StepEnd::Rested);
    assert_eq!(rested.turn, saved_turn);
    if programs > 0 {
        assert_eq!(l.closed(0).end, StepEnd::Ran);
        assert_eq!(l.closed(0).console, "42");
    }
    assert_eq!(log.count(verbs::MOMENT_REPLY), programs + 1);
    assert_eq!(log.count(verbs::MOMENT_REST), 1);
    assert_eq!(
        log.count(moment),
        1 + usize::from(reply == Reply::Program && !ran)
    );
}
