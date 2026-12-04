//! A small pack that fills the port `gpu.scope`: one machine with one device, which keeps what it was asked to
//! launch in rows of its own. A test ends a workload, or makes the scope lose it, with a verb of this pack: that
//! is the machine's side of the port, which no order can reach.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_gpu_jobs::forms::{DeviceFacts, End, REQUIRE_DEFAULT, RunningHere, ScopeFacts, ScopeKey, ScopeLaunch, ScopeOutput, ScopeOutputAsk, ScopeSignal, ScopeState, Signal, names as form};
use pack_gpu_jobs::{ports, scope_bounds, words};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const FILLER: &str = "scope-stand-in";
/// The form of workload this scope reads.
pub const SCOPE_FORM: Name = Name::new("scope-stand-in.form");
pub const RUN: Name = Name::new("scope-stand-in.run");
/// A test's verbs: the workload of a key ends; the scope loses a key.
pub const FINISH: Name = Name::new("scope-stand-in.finish");
pub const LOSE: Name = Name::new("scope-stand-in.lose");
/// A test's verb: the machine is drained from this moment on. The moment is kept in a row of its own kind.
pub const DRAIN: Name = Name::new("scope-stand-in.drain");
const DRAINED: Name = Name::new("scope-stand-in.drained");
/// A test's verb: this pack, as ANOTHER pack, reads an order and a stretch of one output through the two read verbs
/// the GPU jobs pack declares. Its input is the two calls' arguments; it answers the two answers' bytes.
pub const READS: Name = Name::new("scope-stand-in.reads");
/// A test's verb: the machine serves no output from now on (its fetch is refused); called again, it serves them again.
pub const OUTPUTS_DOWN: Name = Name::new("scope-stand-in.outputs_down");
/// A test's verb: a workload of this key runs on the machine (it started there while the vault did not hear of it).
pub const STARTS: Name = Name::new("scope-stand-in.starts");
/// A test's verb: the machine refuses every stop from now on.
pub const STOPS_REFUSED: Name = Name::new("scope-stand-in.stops_refused");
/// A test's verb: the machine answers no look-up from now on (it is refused); called again, it answers again.
pub const LOOK_UPS_REFUSED: Name = Name::new("scope-stand-in.look_ups_refused");
/// A test's verb: the payload of this key is gone from the machine for good (a disk that was cleaned).
pub const PAYLOAD_GONE: Name = Name::new("scope-stand-in.payload_gone");
const ROWS: Name = Name::new("scope-stand-in.rows");
const UNREADABLE: Name = Name::new("scope-stand-in.unreadable");

/// An output with these bytes is served one byte short of what the scope stated: a machine whose bytes do not match.
/// An output the machine makes when asked instead of keeping it in a row: `len` bytes of a fixed pattern, so that a
/// door can serve an output far above what a row holds.
const GENERATED: &[u8] = b"an output the machine generates, of this length: ";

pub fn generated(len: u64) -> Vec<u8> {
    [GENERATED, &len.to_be_bytes()].concat()
}

/// The bytes `from..from + len` of a generated output.
pub fn pattern(from: u64, len: u64) -> Vec<u8> {
    (from..from + len).map(|at| (at % 251) as u8).collect()
}

fn generated_len(bytes: &[u8]) -> Option<u64> {
    bytes.strip_prefix(GENERATED).and_then(|rest| rest.try_into().ok()).map(u64::from_be_bytes)
}

pub const SERVED_OTHERWISE: &[u8] = b"bytes that the machine serves otherwise than it stated";

/// The machine this scope fences.
pub fn machine() -> Id {
    Id::of(Purpose::new("scope-stand-in.machine"), &[b"the one machine"])
}

/// What the scope keeps of one key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub state: ScopeState,
    /// How often a launch of this key was asked.
    pub asked: u32,
    pub outputs: Vec<(String, Vec<u8>)>,
    /// The scope was told it may clean the payload, and did.
    pub forgotten: bool,
    /// The signals the workload was sent, in order.
    pub signals: Vec<Signal>,
    /// The cutoff the launch named: the scope ends the workload there by itself.
    pub cutoff_at: Option<u64>,
}

/// The input of `finish`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finish {
    pub key: Id,
    pub exit: i32,
    pub occupied_ms: u64,
    pub outputs: Vec<(String, Vec<u8>)>,
}

fn entry(last: &str) -> Name {
    Name::parse(&format!("{FILLER}.{last}")).expect("a name under the pack's own")
}

pub fn filler() -> (Declaration, ScopeFiller) {
    filler_of(None)
}

/// A scope whose entry that launches ASKS (declared one way, in a class that asks): the serving loop's call of it
/// is held for the Owner's yes.
pub fn filler_whose_launch_asks() -> (Declaration, ScopeFiller) {
    filler_of(Some("launch"))
}

/// A scope whose entry that signals ASKS in the same way: each signal of the serving loop is held.
pub fn filler_whose_signal_asks() -> (Declaration, ScopeFiller) {
    filler_of(Some("signal"))
}

fn filler_of(asks: Option<&str>) -> (Declaration, ScopeFiller) {
    let mut d = Declaration::new(Name::new(FILLER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RUN, RUN, Shape::Table), KindDecl::new(DRAINED, DRAINED, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let read = |last: &str, operation: Name, request: Name, answer: Name| VerbDecl::read(entry(last), request, answer).filling(ports::SCOPE, operation);
    let write = |name: Name, input: Name| VerbDecl::write(name, input, form::SCOPE_STATE, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    let asking = |last: &str, input: Name| if asks == Some(last) { VerbDecl::write(entry(last), input, form::SCOPE_STATE, classes::DELETE_ITEMS, Undo::OneWay, &[ROWS]) } else { write(entry(last), input) };
    d.verbs = vec![
        read("describe", ports::SCOPE_DESCRIBE, form::NOTHING, form::SCOPE_FACTS),
        asking("launch", form::SCOPE_LAUNCH).filling(ports::SCOPE, ports::SCOPE_LAUNCH),
        write(entry("stop"), form::SCOPE_KEY).filling(ports::SCOPE, ports::SCOPE_STOP),
        write(entry("forget"), form::SCOPE_KEY).filling(ports::SCOPE, ports::SCOPE_FORGET),
        asking("signal", form::SCOPE_SIGNAL).filling(ports::SCOPE, ports::SCOPE_SIGNAL),
        read("look_up", ports::SCOPE_LOOK_UP, form::SCOPE_KEY, form::SCOPE_STATE),
        read("output", ports::SCOPE_OUTPUT, form::SCOPE_OUTPUT_ASK, form::SCOPE_OUTPUT_BYTES),
        write(FINISH, form::SCOPE_KEY),
        write(LOSE, form::SCOPE_KEY),
        write(DRAIN, form::NOTHING),
        VerbDecl::read(READS, form::NOTHING, form::NOTHING),
        write(OUTPUTS_DOWN, form::NOTHING),
        write(STOPS_REFUSED, form::NOTHING),
        write(STARTS, form::SCOPE_KEY),
        write(LOOK_UPS_REFUSED, form::NOTHING),
        write(PAYLOAD_GONE, form::SCOPE_KEY),
    ];
    d.ports_filled = vec![ports::SCOPE];
    d.grant_asked.powers = ["describe", "launch", "stop", "forget", "signal", "look_up", "output"].into_iter().map(entry).chain([pack_gpu_jobs::verbs::ORDER_READ, pack_gpu_jobs::verbs::OUTPUT_READ]).collect();
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), ScopeFiller(d))
}

pub struct ScopeFiller(Declaration);

fn read<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let unreadable = || Refusal::new(UNREADABLE, "the request does not read as the port's form");
    postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn run_key(key: Id) -> RowKey {
    RowKey::by_id(RUN, key)
}

fn run(view: &dyn View, key: Id) -> Option<Run> {
    view.get(&run_key(key)).and_then(|row| row.read())
}

/// The run's row again where it lies, or at the place of this act when it is new.
fn put(cx: &ActContext, view: &dyn View, key: Id, run: &Run) -> Answer {
    let place = view.get(&run_key(key)).map_or(cx.place, |row| row.place);
    Answer { output: encode(&run.state), batch: Batch::new().put(Draft::of(run_key(key), RUN, place, run)), ..Answer::default() }
}

impl CompiledBody for ScopeFiller {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let offered: Vec<Name> = REQUIRE_DEFAULT.iter().chain(scope_bounds::MINIMUM_CONTRACT).cloned().collect();
        if name == &entry("describe") {
            let runs: Vec<(Id, Run)> = view.scan(&RUN, &[]).into_iter().filter_map(|(key, row)| Some((Id::from_stored(&key)?, row.read()?))).collect();
            let running: Vec<RunningHere> = runs.iter().filter_map(|(key, run)| matches!(run.state, ScopeState::Running { .. }).then_some(RunningHere { key: *key, cutoff_at: None })).collect();
            let ended: Vec<Id> = runs.iter().filter(|(_, run)| matches!(run.state, ScopeState::Ended { .. }) && !run.forgotten).map(|(key, _)| *key).collect();
            let device = DeviceFacts { id: "gpu0".into(), kind: Name::new("gpu"), memory_mib: 24_000, features: vec!["cuda".into()], held_by: running.first().map(|run| run.key), busy_until: None };
            let facts = ScopeFacts { machine: machine(), scopes: vec![SCOPE_FORM], bounds: offered, tools: Vec::new(), warm: Vec::new(), devices: vec![device], threads_total: 16, threads_free: 16, memory_total_mib: 64_000, memory_free_mib: 64_000, disk_free_mib: 100_000, running, ended, ready: true, drained_since: view.get(&RowKey::new(DRAINED, b"since".to_vec())).and_then(|row| row.read::<u64>()).map(Moment) };
            return Ok(Answer { output: encode(&facts), ..Answer::default() });
        }
        if name == &DRAIN {
            let row = Draft::of(RowKey::new(DRAINED, b"since".to_vec()), DRAINED, cx.place, &cx.at.0);
            return Ok(Answer { output: encode(&ScopeState::NotKnown), batch: Batch::new().put(row), ..Answer::default() });
        }
        // A switch of the stand-in: a row under the switch's name in the table of the drain, put or taken away.
        let switch = |name: &Name| RowKey::new(DRAINED, name.as_str().as_bytes().to_vec());
        if name == &OUTPUTS_DOWN || name == &STOPS_REFUSED || name == &LOOK_UPS_REFUSED {
            let batch = if view.get(&switch(name)).is_some() { Batch::new().delete(switch(name)) } else { Batch::new().put(Draft::of(switch(name), DRAINED, cx.place, &cx.at.0)) };
            return Ok(Answer { output: encode(&ScopeState::NotKnown), batch, ..Answer::default() });
        }
        if name == &entry("output") && view.get(&switch(&OUTPUTS_DOWN)).is_some() {
            return Err(Refusal::new(UNREADABLE, "the machine serves no output now"));
        }
        if name == &entry("look_up") && view.get(&switch(&LOOK_UPS_REFUSED)).is_some() {
            return Err(Refusal::new(UNREADABLE, "the machine answers no look-up now"));
        }
        if name == &entry("stop") && view.get(&switch(&STOPS_REFUSED)).is_some() {
            return Err(Refusal::new(UNREADABLE, "the machine refuses a stop now"));
        }
        if name == &READS {
            let (order, output): (pack_gpu_jobs::forms::OrderRef, pack_gpu_jobs::forms::OutputAsk) = read(input)?;
            let nested = |verb: &Name, args: Vec<u8>| match _core.call_verb(verb, &ActInput { args, ..ActInput::default() }.encode()) {
                core_pack_api::InnerCall::Done(bytes) => Ok(bytes),
                core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
                other => Err(Refusal::new(UNREADABLE, format!("a read was neither done nor refused: {other:?}"))),
            };
            let seen = nested(&pack_gpu_jobs::verbs::ORDER_READ, encode(&order))?;
            let stretch = nested(&pack_gpu_jobs::verbs::OUTPUT_READ, encode(&output));
            return Ok(Answer { output: encode(&(seen, stretch.map_err(|refusal| refusal.word.to_string()))), ..Answer::default() });
        }
        if name == &entry("launch") {
            let ask: ScopeLaunch = read(input)?;
            if let Some(missing) = ask.require.iter().find(|bound| !offered.contains(bound)) {
                return Err(Refusal::new(words::BOUND_MISSING, format!("this scope cannot hold a workload to {missing}")));
            }
            // One key starts at most once: a repeat is counted and answers the state.
            let run = match run(view, ask.key) {
                Some(before) => Run { asked: before.asked + 1, ..before },
                None => Run { state: ScopeState::Running { cutoff_at: ask.cutoff_at }, asked: 1, outputs: Vec::new(), forgotten: false, signals: Vec::new(), cutoff_at: ask.cutoff_at.map(|at| at.0) },
            };
            return Ok(put(cx, view, ask.key, &run));
        }
        if name == &entry("output") {
            let ask: ScopeOutputAsk = read(input)?;
            // A payload that is gone is refused for good, with the port's own word for it.
            if run(view, ask.key).is_some_and(|run| run.forgotten) {
                return Err(Refusal::new(words::OUTPUT_GONE, "the payload of this key is gone from the machine"));
            }
            let bytes = run(view, ask.key).and_then(|run| run.outputs.into_iter().find(|(name, _)| name == &ask.name)).map(|(_, bytes)| bytes).unwrap_or_default();
            if let Some(whole) = generated_len(&bytes) {
                return Ok(Answer { output: pattern(ask.from, ask.len.min(whole.saturating_sub(ask.from))), ..Answer::default() });
            }
            let served = if bytes == SERVED_OTHERWISE { &bytes[1..] } else { &bytes[..] };
            let stretch = served.get(ask.from as usize..(ask.from + ask.len) as usize).unwrap_or_default().to_vec();
            return Ok(Answer { output: stretch, ..Answer::default() });
        }
        if name == &entry("signal") {
            let ScopeSignal { key, signal } = read(input)?;
            let Some(before) = run(view, key) else { return Ok(Answer { output: encode(&ScopeState::NotKnown), ..Answer::default() }) };
            let signals = before.signals.iter().copied().chain([signal]).collect();
            return Ok(put(cx, view, key, &Run { signals, ..before }));
        }
        if name == &FINISH {
            let done: Finish = read(input)?;
            let Some(before) = run(view, done.key) else { return Err(Refusal::new(UNREADABLE, "the scope never saw this key")) };
            let outputs = done.outputs.iter().map(|(name, bytes)| match generated_len(bytes) {
                Some(len) => ScopeOutput { name: name.clone(), hash: BlobHash::of(&pattern(0, len)), bytes: len },
                None => ScopeOutput { name: name.clone(), hash: BlobHash::of(bytes), bytes: bytes.len() as u64 },
            }).collect();
            let end = End { cause: words::EXITED, occupied_ms: done.occupied_ms, exit: Some(done.exit), checkpoint: None };
            return Ok(put(cx, view, done.key, &Run { state: ScopeState::Ended { end, outputs }, outputs: done.outputs, ..before }));
        }
        let ScopeKey { key } = read(input)?;
        if name == &STARTS {
            return Ok(put(cx, view, key, &Run { state: ScopeState::Running { cutoff_at: None }, asked: 1, outputs: Vec::new(), forgotten: false, signals: Vec::new(), cutoff_at: None }));
        }
        let state = run(view, key);
        if name == &entry("look_up") {
            return Ok(Answer { output: encode(&state.map_or(ScopeState::NotKnown, |run| run.state)), ..Answer::default() });
        }
        let Some(before) = state else { return Ok(Answer { output: encode(&ScopeState::NotKnown), ..Answer::default() }) };
        if name == &entry("forget") || name == &PAYLOAD_GONE {
            return Ok(put(cx, view, key, &Run { outputs: Vec::new(), forgotten: true, ..before }));
        }
        // A stop at or past the cutoff finds the workload ended by the scope's own cutoff.
        let cause = if before.cutoff_at.is_some_and(|cutoff| cx.at.0 >= cutoff) { words::TIME_LIMIT } else { words::STOPPED };
        let after = if name == &LOSE { ScopeState::CannotTell } else { ScopeState::Ended { end: End { cause, occupied_ms: 0, exit: None, checkpoint: None }, outputs: Vec::new() } };
        Ok(put(cx, view, key, &Run { state: after, ..before }))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
