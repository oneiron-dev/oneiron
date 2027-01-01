//! A KEPT JOB (row a-residents-long-command-runs-as-a-kept-job-its-end-wakes-it): a run asked with `job` is the same run,
//! kept, fenced and read in the same way, and its end finds the one who started it.
//!
//! THE WAKE: the start notes the starter's room at the act's place; the outcome writes `talk`'s job end there once,
//! addressed to the starter, with the job named. A fork of a resident is the same person by another session of its
//! key, so its job wakes the resident.
//! THE OUTPUT is read by stretches during and after the run, through the host ([`PORT_OUTPUT`]); a run that is no kept
//! job is started as before and has none.
//! THE STEP: a start that names inputs is a step of the build cache. The host reads the inputs ([`PORT_DIGEST`]; the
//! starter's word is never taken for them), an unchanged step is answered with its kept result and starts nothing, and
//! a run that ended with exit 0 is stored when its inputs still are what they were at its start.
//! THE STOP: [`crate::verbs::STOP`] ends a run's whole group of processes through the host ([`PORT_STOP`]).
//! What the end cannot do (the wake, the store) never costs the run its end: the receipt names it beside the end.

use crate::bench::{PlacementPlan, plan_placement_with_env};
use crate::body::{last_line, out, receipts, seen, verdict};
use crate::forms::{
    InputRow, JobAsked, JobRow, OutputSeen, ProcessRequest, ReceiptRow, RunArgs, RunRow, RunSeen,
    ServedRun, State, StepRow, Stretch,
};
use crate::{
    HOST, METHOD, PATH, PORT, PORT_DIGEST, PORT_OUTPUT, PORT_STOP, RECEIPT_ROW, SENT_ROW, words,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CoreCalls, PortCall, PowerRequirement, PowerSelect, RequestFrame,
};
use forms_code_verification::Fence;
use forms_talk::{Addressed, End, PartArgs, PostArgs, Posted, TurnPlacing};

/// The caller's rooms, as Scope shows them to it.
pub const ROOMS: Name = Name::new("scope.read_rooms");
/// Talk's job end: a turn a reader finds by its mark, and the one wake of the person it addresses.
pub const WAKE: Name = Name::new("talk.turn.job_end");

/// The build cache's verbs, and what is sent to them and read of them: its forms, which it says a caller copies.
pub mod cache {
    use super::{Fence, Id, InputRow, Name, RunArgs, StepRow};
    use crate::bench::isolate_clippy_target_env;
    use core_pack_api::rows::store::{BlobHash, RowKey};
    use serde::{Deserialize, Serialize};

    pub const KEY: Name = Name::new("buildcache.key");
    pub const LOOKUP: Name = Name::new("buildcache.lookup");
    pub const STORE: Name = Name::new("buildcache.store");

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ReapiDigest {
        pub hash: [u8; 32],
        pub size_bytes: u64,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum InputValue {
        Commit(RowKey),
        Digest(ReapiDigest),
        Root(ReapiDigest),
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Step {
        pub argv: Vec<String>,
        pub env: Vec<(String, String)>,
        pub platform: Vec<(String, String)>,
        pub declared_outputs: Vec<String>,
        pub inputs: Vec<(String, InputValue)>,
    }

    impl Step {
        pub(super) fn of(asked: &RunArgs, step: &StepRow) -> Step {
            let named = |input: &InputRow| {
                let digest = ReapiDigest {
                    hash: input.sha256,
                    size_bytes: input.bytes,
                };
                (input.path.clone(), InputValue::Digest(digest))
            };
            Step {
                argv: vec!["sh".into(), "-c".into(), asked.command.clone()],
                env: isolate_clippy_target_env(&asked.command, &asked.env),
                platform: step.platform.clone(),
                declared_outputs: Vec::new(),
                inputs: step.inputs.iter().map(named).collect(),
            }
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Found {
        Hit(Kept),
        Missed,
        Differs { results: Vec<Id> },
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Kept {
        pub result: Id,
        pub outputs: Vec<(String, [u8; 32], u64, BlobHash)>,
        pub exit_code: i32,
        pub log: Vec<u8>,
        pub run: Id,
        pub run_tree: Id,
        pub fence: Fence,
        pub bytes: Option<Vec<u8>>,
        pub log_bytes: u64,
    }
}

/// A call of another pack's verb inside this act: its answer, or why there is none.
fn ask<T: serde::de::DeserializeOwned>(
    core: &dyn CoreCalls,
    verb: &Name,
    place: Option<Place>,
    args: Vec<u8>,
) -> Result<T, Refusal> {
    let frame = ActInput {
        place,
        args,
        ..ActInput::default()
    };
    let answer = crate::builder::answered(core.call_verb(verb, &frame.encode()))?;
    let read = postcard::take_from_bytes(&answer);
    read.map(|(answer, _)| answer)
        .map_err(|_| unread(verb.as_str()))
}

/// A question to this machine, answered inside the act: nothing is journalled.
fn host<T: serde::de::DeserializeOwned>(
    core: &dyn CoreCalls,
    operation: Name,
    asked: Vec<u8>,
) -> Result<T, Refusal> {
    let answer = core
        .call_port(&PortCall::new(PORT, operation.clone()), &asked, None)
        .answered()?;
    postcard::from_bytes(&answer).map_err(|_| unread(operation.as_str()))
}

fn unread(whose: &str) -> Refusal {
    Refusal::new(
        words::NOT_ANSWERED,
        format!("the answer of {whose} does not read"),
    )
}

/// The body of a request to the process port that asks for no machine of its own: a landing's.
pub(crate) fn process_body(cx: &ActContext, request: &impl serde::Serialize) -> Vec<u8> {
    serde_json::to_vec(&admitted(cx, request)).expect("plain data")
}

/// The body of a run's request: [`process_body`]'s, and beside it as `placement` what the run needs of its machine.
pub(crate) fn process_body_with_placement(
    cx: &ActContext,
    request: &impl serde::Serialize,
    placement: &PlacementPlan,
) -> Vec<u8> {
    let mut run = admitted(cx, request);
    run["placement"] = serde_json::to_value(placement).expect("plain data");
    serde_json::to_vec(&run).expect("plain data")
}

/// Only the resolved risky settings at the act's place travel to the process port.
/// Neither job arguments nor the shell environment can supply this envelope.
fn admitted(cx: &ActContext, request: &impl serde::Serialize) -> serde_json::Value {
    let mut policy = serde_json::Map::new();
    for key in crate::admission_keys() {
        let value = match cx.settings.get(&key.name).unwrap_or(&key.default) {
            Value::Int(n) => serde_json::json!(n),
            Value::Text(s) => serde_json::json!(s),
            _ => serde_json::Value::Null,
        };
        policy.insert(key.name.as_str().into(), value);
    }
    let mut run = serde_json::to_value(request).expect("process request");
    run["admission"] = policy.into();
    run["place"] = serde_json::json!(cx.place);
    run
}

/// What a job's start came to, before its program is asked for.
pub(crate) enum Start {
    Served(ServedRun),
    Runs(JobRow, PlacementPlan),
}

pub(crate) fn start(
    cx: &ActContext,
    core: &dyn CoreCalls,
    asked: &RunArgs,
    request: &ProcessRequest,
    job: JobAsked,
) -> Result<Start, Refusal> {
    let paths: Vec<&str> = job.inputs.iter().map(String::as_str).collect();
    let placement = plan_placement_with_env(&asked.command, &paths, &asked.env);
    let step = if job.inputs.is_empty() {
        None
    } else {
        let (mut platform, inputs) = inputs_now(core, &asked.worktree, &job.inputs)?;
        // What the program may reach decides its result as its command does.
        platform.push(("fenced".into(), request.fenced.to_string()));
        platform.push(("admit".into(), request.admit.clone()));
        if let Some(Value::Int(cap)) = cx.settings.get(&crate::keys::RUN_MEMORY_BYTES)
            && *cap > 0
        {
            platform.push(("memory_bytes".into(), cap.to_string()));
        }
        platform.push((
            "target_cache_lane".into(),
            placement.target_cache_lane.clone(),
        ));
        platform.push((
            "memory_class".into(),
            placement.memory_class.as_str().into(),
        ));
        platform.push(("min_ram_gib".into(), placement.min_ram_gib.to_string()));
        if let Some(key) = &placement.clippy_selection_key {
            platform.push(("clippy_selection_key".into(), key.clone()));
        }
        if placement.clippy_clean_target_required {
            platform.push(("clippy_clean_target_required".into(), "true".into()));
        }
        Some(StepRow { platform, inputs })
    };
    if let Some(step) = &step
        && let Some(kept) = served(core, cx.place, asked, step)?
    {
        return Ok(Start::Served(kept));
    }
    let job = JobRow {
        wakes_in: room_at(core, cx.place)?,
        step,
        ..JobRow::default()
    };
    Ok(Start::Runs(job, placement))
}

/// The room of the caller's at `place` that it is in now.
fn room_at(core: &dyn CoreCalls, place: Place) -> Result<Option<Id>, Refusal> {
    // A room at the head of the answer: its id, its place, whether the caller is in it now.
    let rooms: Vec<(Id, Place, bool)> = ask(core, &ROOMS, None, Vec::new())?;
    Ok(rooms
        .into_iter()
        .find(|(_, at, in_now)| *at == place && *in_now)
        .map(|(room, _, _)| room))
}

type Platform = Vec<(String, String)>;

/// The inputs as this machine reads them now, and what it is.
fn inputs_now(
    core: &dyn CoreCalls,
    worktree: &str,
    paths: &[String],
) -> Result<(Platform, Vec<InputRow>), Refusal> {
    let (platform, read): (Platform, Vec<([u8; 32], u64)>) =
        host(core, PORT_DIGEST, out(&(worktree, paths)))?;
    if read.len() != paths.len() {
        return Err(unread(PORT_DIGEST.as_str()));
    }
    let named = paths.iter().zip(read);
    let inputs = named.map(|(path, (sha256, bytes))| InputRow {
        path: path.clone(),
        sha256,
        bytes,
    });
    Ok((platform, inputs.collect()))
}

/// The kept result of an unchanged step. A step whose kept results differ has none.
fn served(
    core: &dyn CoreCalls,
    place: Place,
    asked: &RunArgs,
    step: &StepRow,
) -> Result<Option<ServedRun>, Refusal> {
    let step = out(&cache::Step::of(asked, step));
    let key: cache::ReapiDigest = ask(core, &cache::KEY, Some(place), step)?;
    let look = |log: Option<Stretch>| {
        let asked = out(&(key, None::<Id>, None::<()>, log));
        ask::<cache::Found>(core, &cache::LOOKUP, Some(place), asked)
    };
    // The cache refuses a stretch past the log's end, so its length is read first.
    let cache::Found::Hit(kept) = look(None)? else {
        return Ok(None);
    };
    let whole = Stretch {
        from: 0,
        len: kept.log_bytes,
    };
    let cache::Found::Hit(kept) = look(Some(whole))? else {
        return Ok(None);
    };
    Ok((kept.exit_code == 0).then(|| ServedRun {
        run: kept.run,
        exit: kept.exit_code,
        last_lines: String::from_utf8_lossy(&kept.log)
            .lines()
            .map(str::to_owned)
            .collect(),
    }))
}

/// What the end of a kept job at `place` does, once. The wake goes first: the Gate finds an inner act again by its
/// number in the body, and an end told again after a stop may find an input changed and store nothing.
pub(crate) fn ended(core: &dyn CoreCalls, place: Place, receipt: &mut ReceiptRow) {
    let run = &receipt.run;
    let fence = receipt.fence.as_deref();
    let (Some(kept), Some(job)) = (receipt.job.as_mut(), id_of(&receipt.receipt)) else {
        return;
    };
    let mut undone = |what: &str, done: Result<(), Refusal>| {
        if let Err(refusal) = done {
            kept.undone
                .push(format!("{what}: {}: {}", refusal.word, refusal.why));
        }
    };
    if let Some(room) = kept.wakes_in {
        undone("not woken", wake(core, room, place, job, run));
    }
    if run.state == State::Ended
        && run.exit == Some(0)
        && let Some(step) = &kept.step
    {
        let stored = store(core, job, place, run, fence, receipt.fence_proved, step);
        undone("not stored", stored);
    }
}

const MAX_CACHED_LOG_BYTES: usize = 4 << 20;
const LOG_STRETCH: usize = 64 << 10;

/// Read raw bytes: a stretch may end in the middle of a character or a line.
fn cached_log(core: &dyn CoreCalls, job: Id) -> Option<Vec<u8>> {
    let mut log = Vec::new();
    while log.len() < MAX_CACHED_LOG_BYTES {
        let len = LOG_STRETCH.min(MAX_CACHED_LOG_BYTES - log.len());
        let request = out(&(job, log.len() as u64, len as u64));
        let (bytes, total) = host::<Option<(Vec<u8>, u64)>>(core, PORT_OUTPUT, request).ok()??;
        if bytes.len() > len || (bytes.is_empty() && (log.len() as u64) < total) {
            return None;
        }
        log.extend_from_slice(&bytes);
        if log.len() as u64 >= total {
            break;
        }
    }
    Some(log)
}

fn store(
    core: &dyn CoreCalls,
    job: Id,
    place: Place,
    run: &RunRow,
    fence: Option<&str>,
    fence_proved: bool,
    step: &StepRow,
) -> Result<(), Refusal> {
    let paths: Vec<String> = step.inputs.iter().map(|i| i.path.clone()).collect();
    let (_, now) = inputs_now(core, &run.asked.worktree, &paths)?;
    if now != step.inputs {
        return Err(Refusal::new(
            words::INPUTS_CHANGED,
            "an input is not what it was at the start",
        ));
    }
    let fence = Fence {
        name: fence.unwrap_or("none").to_owned(),
        proved: fence.is_some() && fence_proved,
    };
    let no_files: Vec<(String, Vec<u8>)> = Vec::new();
    // A run keeps at least one line of each stream, even for an unterminated line.
    // Two empty tails therefore already tell us the whole log of a silent command.
    let log = if run.last_lines.is_empty() && run.last_error_lines.is_empty() {
        Vec::new()
    } else {
        cached_log(core, job).unwrap_or_else(|| {
            let mut tail = run.last_lines.join("\n").into_bytes();
            tail.truncate(MAX_CACHED_LOG_BYTES);
            tail
        })
    };
    let step = cache::Step::of(&run.asked, step);
    let asked = out(&(step, no_files, 0i32, log, job, job, fence));
    ask::<(cache::ReapiDigest, Id, u32, bool)>(core, &cache::STORE, Some(place), asked)?;
    Ok(())
}

/// How many characters of the last line a wake carries; the receipt keeps it whole.
const WAKE_LINE: usize = 400;

fn wake(
    core: &dyn CoreCalls,
    room: Id,
    place: Place,
    job: Id,
    run: &RunRow,
) -> Result<(), Refusal> {
    let last: String = last_line(run)
        .unwrap_or_default()
        .chars()
        .take(WAKE_LINE)
        .collect();
    let text = format!(
        "The job {} of the work {} is over: {}.\n{last}",
        job.to_hex(),
        run.asked.work,
        verdict(run).0,
    );
    let post = PostArgs {
        placing: TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(run.who)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: text.trim_end().to_owned(),
            quote: None,
        }],
        end: End::Complete,
        level: None,
    };
    ask::<Posted>(core, &WAKE, Some(place), out(&post))?;
    Ok(())
}

/// How many bytes of a kept job's output the host keeps (matches `hosts/node/src/outside/process.rs`).
pub(crate) const MAX_KEPT_LOG_BYTES: u64 = 64 << 20;

/// A stretch of a kept job's output, if this machine has it.
pub(crate) fn output(
    core: &dyn CoreCalls,
    seen: &RunSeen,
    asked: Stretch,
) -> Result<Option<OutputSeen>, Refusal> {
    let Some(job) = seen.receipt.as_deref().and_then(id_of) else {
        return Ok(None);
    };
    let told: Option<(Vec<u8>, u64)> = host(core, PORT_OUTPUT, out(&(job, asked.from, asked.len)))?;
    Ok(told.map(|(mut bytes, total)| {
        let reached_end = asked.from.saturating_add(bytes.len() as u64) >= total;
        let can_grow = seen.state == State::Running && total < MAX_KEPT_LOG_BYTES;
        // A character cut by the stretch's end is left to the next stretch while more bytes can still arrive.
        if (!reached_end || can_grow)
            && let Err(cut) = std::str::from_utf8(&bytes)
            && cut.error_len().is_none()
        {
            bytes.truncate(cut.valid_up_to());
        }
        OutputSeen {
            from: asked.from,
            next: asked.from.saturating_add(bytes.len() as u64),
            total,
            text: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }))
}

fn id_of(text: &str) -> Option<Id> {
    hex::decode::<33>(text).and_then(|stored| Id::from_stored(&stored))
}

/// The run a job's name names (its receipt, the act it was asked under), with its row.
fn named(view: &dyn View, job: &str) -> Result<(String, RowKey, Row, ReceiptRow), Refusal> {
    let find = || {
        let sent = RowKey::new(SENT_ROW, id_of(job)?.to_stored().to_vec());
        let work: String = view.get(&sent)?.read()?;
        let mut kept = receipts(view, &work).into_iter();
        let (key, row, receipt) = kept.find(|(_, _, r)| r.receipt == job)?;
        Some((work, key, row, receipt))
    };
    find().ok_or_else(|| {
        Refusal::new(
            words::NO_SUCH_RUN,
            format!("no run of the name {job} is kept here"),
        )
    })
}

/// Who may stop: the starter by the verb's own power, anyone else by the act power, never through another verb.
pub(crate) fn stop_power(
    cx: &ActContext,
    view: &dyn View,
    job: &str,
    pick: &dyn PowerSelect,
) -> Result<PowerRequirement, Refusal> {
    let (_, key, row, receipt) = named(view, job)?;
    let bound = vec![(key, row.version())];
    if receipt.run.who == cx.actor.id {
        return Ok(PowerRequirement::ordinary_bound(bound));
    }
    if pick.called_by_a_body() {
        return Err(Refusal::new(
            words::NOT_THE_STARTER,
            format!("only who started the job {job} stops it through another verb"),
        ));
    }
    Ok(PowerRequirement::act_power_bound(bound))
}

/// Asks the host to end the run's group of processes, and keeps who asked. A run that ended, or that was asked to stop
/// before, is answered as it stands.
pub(crate) fn stop(
    cx: &ActContext,
    view: &dyn View,
    job: &str,
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let (work, key, row, mut receipt) = named(view, job)?;
    let mut batch = Batch::new();
    if receipt.run.state == State::Running && !receipt.stop_asked() {
        receipt.job.get_or_insert_default().stopped_by = Some(cx.actor.id);
        let frame = RequestFrame {
            host: HOST.into(),
            method: METHOD.into(),
            path: PATH.into(),
            body: serde_json::to_vec(&serde_json::json!({ "stop": job })).expect("plain data"),
            ..RequestFrame::default()
        };
        core.call_port(&PortCall::new(PORT, PORT_STOP), &frame.encode(), None)
            .journalled()?;
        batch = batch.put(Draft::of(key, RECEIPT_ROW, row.place, &receipt));
    }
    let run = receipt.run.clone();
    Ok(Answer {
        batch,
        output: out(&seen(work, run, Some(&row), Some(&receipt))),
        ..Answer::default()
    })
}
