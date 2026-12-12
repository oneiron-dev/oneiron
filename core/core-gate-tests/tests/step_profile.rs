//! The step profile at the Gate (row step-profile-of-notes-find-and-create): an observer handed in through the ports
//! beside the steady clock, and a handle armed for ONE call as the host's door arms it, through `Gate::call` on a vault
//! in a folder with a small pack of its own (one write, one read).

use core_base::register::{Name, Refusal};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, SteadyClock, Times};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration};
use core_pack_api::{EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_rows::time::{Step, StepObserver, StepTimes};
use core_secret::Keystore;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const PACK: Name = Name::new("stepnote");
const NOTE: Name = Name::new("stepnote.note");
const WRITE: Name = Name::new("stepnote.write");
const COUNT: Name = Name::new("stepnote.count");
const KEEP: Name = Name::new("stepnote.keep");

/// The pack's declaration: a kind of its own, a write and a read.
fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: KEEP,
        guarded: false,
    }];
    let text = Name::new("stepnote.text");
    let undo = Undo::ByVerb { verb: WRITE };
    let class = core_checkin::classes::REVERSIBLE_WORK;
    d.verbs = vec![
        VerbDecl::write(
            WRITE,
            text,
            Name::new("stepnote.done"),
            class,
            undo,
            &[KEEP],
        ),
        VerbDecl::read(
            COUNT,
            Name::new("stepnote.nothing"),
            Name::new("stepnote.count"),
        ),
    ];
    d
}

/// The pack's body: the write puts a note under its text, the read counts the notes by a scan.
struct Body;

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("stepnote.bad_input"), "no text");
        if *name == COUNT {
            let n = view.scan(&NOTE, b"").len() as u32;
            let output = postcard::to_allocvec(&n).expect("a count encodes");
            return Ok(Answer {
                output,
                batch: Batch::new(),
                waits_on: None,
                ..Answer::default()
            });
        }
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let text: String = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let key = RowKey::new(NOTE, text.as_bytes().to_vec());
        let draft = Draft::of(key.clone(), NOTE, cx.place, &text);
        let batch = Batch::new().expect(key, Expected::Absent).put(draft);
        Ok(Answer {
            output: b"written".to_vec(),
            batch,
            waits_on: None,
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn home() -> Place {
    Place::whole_world(core_base::fingerprint::Id::of(
        core_base::fingerprint::Purpose::new("test.steps"),
        &[b"home"],
    ))
}

/// One call of the Owner's, proved by the key this machine signs with, its arguments as they are.
fn call(
    gate: &mut Gate,
    name: &str,
    verb: &Name,
    args: Vec<u8>,
    place: Place,
    t: Times,
) -> CallAnswer {
    let from_input = gate
        .tables
        .verbs
        .get(verb)
        .is_some_and(|e| e.decl.place == core_pack_api::PlaceFrom::Input);
    let input = ActInput {
        place: from_input.then_some(place),
        args,
        ..ActInput::default()
    }
    .encode();
    let call = CallId::of(&[name.as_bytes()]);
    let presented = gate
        .present_signing_key(call, t)
        .expect("the Owner's key signs here");
    gate.call(
        CallReq {
            call,
            verb: verb.clone(),
            input,
            presented,
            for_whom: None,
            place,
        },
        t,
    )
}

fn done(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("the call is done: {other:?}"),
    }
}

fn write(gate: &mut Gate, name: &str, text: &str, t: Times) -> CallAnswer {
    call(
        gate,
        name,
        &WRITE,
        postcard::to_allocvec(&text.to_string()).expect("a text encodes"),
        home(),
        t,
    )
}

/// A steady clock one microsecond on at each reading, counting its readings.
struct Counting(AtomicU64);

impl SteadyClock for Counting {
    fn micros(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed) + 1
    }
}

/// The step profile's observer over a steady clock, and the count of the readings it made itself.
type Observed = (Arc<StepObserver>, Arc<AtomicU64>);

/// A vault of start A in `dir` with the pack installed and its steady clock counted; `observed`: with the step
/// profile's observer over that clock in its ports.
fn vault(dir: &Path, observed: bool) -> (Gate, Arc<Counting>, Option<Observed>) {
    let steady = Arc::new(Counting(AtomicU64::new(0)));
    let observer = observed.then(|| {
        let (own, clock) = (Arc::new(AtomicU64::new(0)), steady.clone());
        let counted = own.clone();
        let observer = StepObserver::new(Arc::new(move || {
            counted.fetch_add(1, Ordering::Relaxed);
            clock.micros()
        }));
        (Arc::new(observer), own)
    });
    let steps = observer.as_ref().map(|(observer, _)| observer.clone());
    let ports = Ports {
        steady: Some(steady.clone()),
        steps,
        ..Ports::default()
    };
    let args = OpenArgs {
        store: StoreAt::Folder(dir.join("vault")),
        keystore: Keystore::open(&dir.join("keys")).expect("a keystore"),
        compiled: vec![declaration()],
        bodies: vec![Arc::new(Body)],
        ports,
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: at(1_000),
    };
    let mut gate = Gate::open(args).expect("a vault of start A");
    let install = Name::new("pack.install");
    done(call(
        &mut gate,
        "install",
        &install,
        declaration().encode(),
        core_vault::log::log_place(),
        at(7_100),
    ));
    (gate, steady, observer)
}

/// One call as the host's door makes it under the profile: the line's handle armed for it, its chain closed once
/// the answer is back.
fn armed(
    observer: &StepObserver,
    call: impl FnOnce() -> CallAnswer,
) -> (CallAnswer, Option<StepTimes>) {
    let steps = observer.line_read();
    steps.begin(Step::Parse);
    observer.arm(steps.clone());
    let answer = call();
    assert!(
        observer.take_armed().is_none(),
        "the Gate took the handle as the call entered"
    );
    steps.end();
    (answer, steps.times())
}

/// The Owner's write and read each fill every outer step of the chain in order (a clock one microsecond on at each
/// reading gives each at least one), the read's scan of its snapshot copy is a raw read of `memory_reads`, and the same
/// call told again, answered from its kept receipt, runs no body: its chain breaks off and it has no times.
#[test]
fn an_owners_call_fills_every_step_in_order_and_a_repeat_runs_no_body_and_has_no_times() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _, observed) = vault(dir.path(), true);
    let (observer, _) = observed.expect("an observer");
    let (written, times) = armed(&observer, || write(&mut gate, "write", "a note", at(8_000)));
    done(written);
    let times =
        times.expect("the Owner's write ran its body and its commit reached the journal's sync");
    for step in Step::ALL
        .into_iter()
        .filter(|step| *step != Step::MemoryReads)
    {
        assert!(
            times.of(step) >= 1,
            "{step:?} lasts at least one reading: {times:?}"
        );
    }
    assert!(
        times.whole > times.steps.iter().sum::<u64>(),
        "the whole span's own pair lies around the steps"
    );
    let nothing = postcard::to_allocvec(&()).expect("nothing encodes");
    let (counted, times) = armed(&observer, || {
        call(&mut gate, "count", &COUNT, nothing, home(), at(8_100))
    });
    let n: u32 = postcard::from_bytes(&done(counted)).expect("a count");
    assert_eq!(n, 1);
    let times = times.expect("a read writes its receipt: its chain is whole");
    assert!(
        times.reads >= 1 && times.of(Step::MemoryReads) >= 1,
        "the body's scan is a raw read: {times:?}"
    );
    let (again, times) = armed(&observer, || write(&mut gate, "write", "a note", at(8_200)));
    done(again);
    assert_eq!(times, None, "a repeat runs no body");
}

/// With no observer the Gate takes no handle and reads the steady clock for no step: the same call on a vault whose
/// observer is handed in reads it more by exactly the observer's own readings, and on one without, not once more.
#[test]
fn with_no_observer_a_call_reads_the_steady_clock_not_once_more_than_without_a_profile() {
    let (dir_on, dir_off) = (
        tempfile::tempdir().expect("a folder"),
        tempfile::tempdir().expect("a folder"),
    );
    let (mut on, on_clock, observed) = vault(dir_on.path(), true);
    let (observer, own) = observed.expect("an observer");
    let (mut off, off_clock, _) = vault(dir_off.path(), false);
    assert_eq!(
        own.load(Ordering::Relaxed),
        0,
        "no call was armed: the observer read nothing"
    );
    let before = (
        on_clock.0.load(Ordering::Relaxed),
        off_clock.0.load(Ordering::Relaxed),
    );
    let (written, times) = armed(&observer, || write(&mut on, "write", "a note", at(8_000)));
    done(written);
    assert!(times.is_some());
    done(write(&mut off, "write", "a note", at(8_000)));
    let read_on = on_clock.0.load(Ordering::Relaxed) - before.0;
    let read_off = off_clock.0.load(Ordering::Relaxed) - before.1;
    let observers = own.load(Ordering::Relaxed);
    assert!(
        observers >= 14,
        "every mark of the chain is a reading through the observer: {observers}"
    );
    assert_eq!(
        read_on - observers,
        read_off,
        "the profile's readings are the observer's alone"
    );
}
