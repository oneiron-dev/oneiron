//! The paired test of a result, as values: the rows of a decision as the trainer reads them, the region both versions
//! of a pair are handed, what the evaluator's frames say of them, the export against its reference, and the two
//! versions case by case. The rule that names the better one is the paired evaluation of the skill `train-decision`.
//!
//! A number of the evaluator's is read from the text of its frame to the last place and never written out again: what
//! is kept of an answer is the frame itself.

use crate::calibration::yes_probability;
use crate::forms::{
    Answers, CasePin, LoadedHandle, Margin, Measure, Metric, Paired, PositionDelta, ProbeDelta,
    Reading, Score, Served, TestCriterion, TestFailure, TestPinned, TestPlan, TestScored,
    VersionScore, Winner,
};
use crate::pure::{ProbeRead, as_pinned, probes_matched};
use crate::scoring::{Criterion, role_score};
use crate::words;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use std::collections::BTreeMap;

/// The purposes of a test's ids: a comparison's key, the plan it is made by, a held-out occurrence, and the origin of a
/// record the test writes.
pub const PURPOSE_TEST: Purpose = Purpose::new("train.test");
pub const PURPOSE_PLAN: Purpose = Purpose::new("train.test_plan");
pub const PURPOSE_OCCURRENCE: Purpose = Purpose::new("train.occurrence");
pub const PURPOSE_OUTPUT: Purpose = Purpose::new("train.test_output");

/// How every version is read.
pub const READING: Reading = Reading {
    top_k: 8,
    probe_tokens: 4,
    case_tokens: 1,
    answer_tokens: 32,
};

fn encoded(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a pin encodes")
}

/// The key of a comparison: the fingerprint of all that is pinned for it. The same choices for the same result are the
/// same comparison, and any other choice, version or case makes another.
pub fn comparison(run: Id, pinned: &TestPinned) -> Id {
    Id::of(PURPOSE_TEST, &[&run.to_stored(), &encoded(pinned)])
}

pub fn plan_id(plan: &TestPlan) -> Id {
    Id::of(PURPOSE_PLAN, &[&encoded(plan)])
}

/// A row in one version of it.
pub fn occurrence(source: &RowKey, version: Id) -> Id {
    let parts = [encoded(source), version.to_stored().to_vec()];
    Id::of(PURPOSE_OCCURRENCE, &parts.each_ref().map(Vec::as_slice))
}

/// The name the evaluator is given for a version.
pub fn handle(version: Served) -> &'static str {
    match version {
        Served::Reference => "reference",
        Served::Export => "export",
        Served::Candidate => "candidate",
        Served::Incumbent => "incumbent",
    }
}

/// A finite number as its text says it, to the last place: the workspace's `serde_json` has no `float_roundtrip`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Exact(f64);

impl<'de> Deserialize<'de> for Exact {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Exact, D::Error> {
        let number = <&RawValue>::deserialize(from)?.get().parse::<f64>();
        let number = number.map_err(D::Error::custom)?;
        let finite = number.is_finite().then_some(Exact(number));
        finite.ok_or_else(|| D::Error::custom("a number that is not finite"))
    }
}

/// One row of a decision: what a version is asked of it, and whether the right answer is yes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    pub prompt: String,
    pub yes: bool,
}

/// The rows of a part, each with the number of its line, as the trainer reads them (`read_rows` of `train.py`): one
/// JSON object a line, its `x` a finite number and its `y` 0 or 1, other fields and blank lines passed over. `None`: a
/// line does not fit. A version is asked with the `x` of a row, digit for digit, and never sees another field of it.
pub fn cases(part: &[u8]) -> Option<Vec<(usize, Case)>> {
    #[derive(Deserialize)]
    struct Row<'a> {
        #[serde(borrow)]
        x: &'a RawValue,
        y: Exact,
    }
    let case = |line: &str| {
        let Row { x, y: Exact(y) } = serde_json::from_str(line).ok()?;
        let known = x.get().parse::<f64>().is_ok_and(f64::is_finite);
        (known && (y == 0.0 || y == 1.0)).then(|| Case {
            prompt: format!("{{\"x\":{x}}}"),
            yes: y == 1.0,
        })
    };
    let lines = std::str::from_utf8(part).ok()?.split_terminator('\n');
    let rows = lines
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty());
    rows.map(|(at, line)| Some((at, case(line)?))).collect()
}

/// What both versions of a pair are asked: to go on from each text. A probe is read by the logits behind each of its
/// first tokens, a task by its whole answer. Each text stands behind the id its answer comes back under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub probes: Vec<(String, String)>,
    pub probe_tokens: u32,
    pub tasks: Vec<(String, String)>,
}

/// A probe or a task, its keys in the order of the recorded region.
#[derive(Serialize)]
struct Text<'a> {
    id: &'a str,
    input_encoding: &'static str,
    text: &'a str,
    max_tokens: u32,
    temperature: f64,
    seed: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    score_ids: Option<[u32; 2]>,
}

#[derive(Serialize)]
struct Region<'a> {
    probes: Vec<Text<'a>>,
    tasks: Vec<Text<'a>>,
}

fn laid<'a>(
    texts: &'a [(String, String)],
    max_tokens: u32,
    score_ids: Option<[u32; 2]>,
) -> Vec<Text<'a>> {
    let text = |(id, text): &'a (String, String)| Text {
        id,
        input_encoding: "text_json",
        text,
        max_tokens,
        temperature: 0.0,
        seed: 0,
        score_ids,
    };
    texts.iter().map(text).collect()
}

impl Asked {
    /// The region `eval_json` both versions are handed. Every probe shows the logits of `score_ids` whatever their rank.
    pub fn region(&self, score_ids: [u32; 2]) -> String {
        let region = Region {
            probes: laid(&self.probes, self.probe_tokens, Some(score_ids)),
            tasks: laid(&self.tasks, READING.answer_tokens, None),
        };
        serde_json::to_string(&region).expect("a region encodes")
    }
}

/// One frame of the evaluator's: its operation, and its body as it was written.
#[derive(Deserialize)]
struct Frame<'a> {
    op: String,
    #[serde(borrow)]
    body: &'a RawValue,
}

#[derive(Deserialize)]
struct Loaded {
    handle: String,
    identity: Identity,
}

#[derive(Deserialize)]
struct Identity {
    model: String,
}

#[derive(Deserialize)]
struct Worker {
    identity: Identity,
}

#[derive(Deserialize)]
struct Final {
    outcome: String,
    model: String,
    worker: Worker,
    probes: Vec<ProbeRun>,
    tasks: Vec<TaskRun>,
}

/// A probe as one version went on from it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct ProbeRun {
    id: String,
    prompt_ids_sha256: String,
    token_ids: Vec<u32>,
    logits: Vec<Position>,
}

/// What a version showed at one position: its largest logits, those it was asked for by their id, and the sum (`lse`)
/// over all of them.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Position {
    pos: u32,
    top_k: Vec<(u32, Exact)>,
    scored: Vec<(u32, Exact)>,
    lse: Exact,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct TaskRun {
    id: String,
    token_ids: Vec<u32>,
    answer: String,
}

#[derive(Deserialize)]
struct Refused {
    code: String,
}

/// The numbers of a load refused for want of room.
#[derive(Deserialize)]
struct NoRoom {
    asked: u64,
    free: u64,
    budget: u64,
    used: u64,
    loaded_handles: Vec<LoadedHandle>,
}

/// What one version answered: its final frame as the evaluator wrote it, and what a test reads of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Answered {
    pub frame: String,
    probes: Vec<ProbeRun>,
    tasks: Vec<TaskRun>,
}

/// What a pair of versions answered, in the order they were sent, and every other frame of the evaluator's.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub versions: [Answered; 2],
    pub log: Vec<String>,
}

fn not_evaluated() -> TestFailure {
    let word = words::NOT_EVALUATED;
    TestFailure::Other { word }
}

fn read<'a, T: Deserialize<'a>>(text: &'a str) -> Result<T, TestFailure> {
    serde_json::from_str(text).map_err(|_| not_evaluated())
}

/// Reads what the evaluator wrote of a pair. An answer counts when the very file that was sent gave it, to all that was
/// asked and to nothing else; anything less ends the test without a score, and all that was heard comes back with why.
pub fn heard(
    frames: Vec<String>,
    sent: [(Served, BlobHash); 2],
    asked: &Asked,
) -> Result<Pair, (TestFailure, Vec<String>)> {
    match finals(&frames, sent, asked) {
        Ok(versions) => {
            let of_none = |frame: &String| versions.iter().all(|one| one.frame != *frame);
            let log = frames.into_iter().filter(of_none).collect();
            Ok(Pair { versions, log })
        }
        Err(why) => Err((why, frames)),
    }
}

fn finals(
    frames: &[String],
    sent: [(Served, BlobHash); 2],
    asked: &Asked,
) -> Result<[Answered; 2], TestFailure> {
    let is_sent = |at: usize, name: &str, by: &Identity| {
        sent.get(at).is_some_and(|(version, file)| {
            name == handle(*version) && by.model == format!("blake3:{}", file.to_hex())
        })
    };
    let (mut loads, mut finals) = (0, Vec::new());
    for frame in frames {
        let Frame { op, body } = read(frame)?;
        match op.as_str() {
            "refused" => {
                let refused_at = if loads < 2 { loads } else { finals.len() };
                return Err(refused(body.get(), sent[refused_at.min(1)].0));
            }
            "model.load" => {
                let Loaded { handle, identity } = read(body.get())?;
                if !is_sent(loads, &handle, &identity) {
                    return Err(not_evaluated());
                }
                loads += 1;
            }
            "final" => {
                let last: Final = read(body.get())?;
                let by_it = is_sent(finals.len(), &last.model, &last.worker.identity);
                if last.outcome != "done" || !by_it || !covers(&last, asked) {
                    return Err(not_evaluated());
                }
                finals.push(Answered {
                    frame: frame.clone(),
                    probes: last.probes,
                    tasks: last.tasks,
                });
            }
            _ => {}
        }
    }
    finals.try_into().map_err(|_| not_evaluated())
}

/// The answer has every probe and every task that was asked, each once and in their order, and every probe is read from
/// its first position on.
fn covers(last: &Final, asked: &Asked) -> bool {
    let is_read = |probe: &ProbeRun| {
        let places = probe.logits.iter().map(|at| at.pos);
        !probe.logits.is_empty()
            && places.eq(0..probe.logits.len() as u32)
            && probe.logits.iter().all(|at| !at.top_k.is_empty())
    };
    let probes = last.probes.iter().map(|probe| &probe.id);
    let tasks = last.tasks.iter().map(|task| &task.id);
    probes.eq(asked.probes.iter().map(|(id, _)| id))
        && tasks.eq(asked.tasks.iter().map(|(id, _)| id))
        && last.probes.iter().all(is_read)
}

/// A refusal of the evaluator's as the failure of a test: `version` is the one it had not loaded, or not answered for.
fn refused(body: &str, version: Served) -> TestFailure {
    let code = read::<Refused>(body).map(|refused| refused.code);
    match (code.as_deref(), read::<NoRoom>(body)) {
        (Ok("pin_mismatch"), _) => TestFailure::PinMismatch { version },
        (Ok("insufficient_memory"), Ok(room)) => {
            let named = |held: LoadedHandle| LoadedHandle {
                handle: as_pinned(&held.handle),
                ..held
            };
            TestFailure::InsufficientMemory {
                version,
                asked: room.asked,
                free: room.free,
                budget: room.budget,
                used: room.used,
                loaded: room.loaded_handles.into_iter().map(named).collect(),
            }
        }
        _ => not_evaluated(),
    }
}

/// The export against its reference on every probe, which each of them was also asked as a task.
/// `tolerance`: see [`TestCriterion::tolerance`].
pub fn replayed(pair: &Pair, tolerance: u32) -> Vec<ProbeDelta> {
    let [reference, export] = &pair.versions;
    let probes = reference.probes.iter().zip(&export.probes);
    let tasks = reference.tasks.iter().zip(&export.tasks);
    let delta = |((ours, theirs), (task, same)): ((&ProbeRun, &ProbeRun), (&TaskRun, &TaskRun))| {
        let same_answer = task.token_ids == same.token_ids;
        probe_delta(ours, theirs, same_answer, f64::from(tolerance) / 1000.0)
    };
    probes.zip(tasks).map(delta).collect()
}

fn probe_delta(
    reference: &ProbeRun,
    export: &ProbeRun,
    same_answer: bool,
    tolerance: f64,
) -> ProbeDelta {
    let ids = reference.token_ids.iter().zip(&export.token_ids);
    let together = ids.take_while(|(ours, theirs)| ours == theirs).count();
    // Past the first id that differs the two read different texts: nothing there is one position of both.
    let positions = reference.logits.iter().zip(&export.logits);
    let read: Vec<(PositionDelta, bool)> = positions
        .take(together + 1)
        .map(|(ours, theirs)| position_delta(ours, theirs, tolerance))
        .collect();
    let same_prompt = reference.prompt_ids_sha256 == export.prompt_ids_sha256;
    ProbeDelta {
        probe: reference.id.clone(),
        same_prompt,
        reference: reference.token_ids.clone(),
        export: export.token_ids.clone(),
        same_answer,
        matched: same_prompt
            && reference.token_ids == export.token_ids
            && read.len() == reference.logits.len().max(export.logits.len())
            && read.iter().all(|(_, matched)| *matched),
        positions: read.into_iter().map(|(delta, _)| delta).collect(),
    }
}

/// One position as both read it, and whether the export holds there: `pure::probes_matched` over the ids both show.
fn position_delta(
    reference: &Position,
    export: &Position,
    tolerance: f64,
) -> (PositionDelta, bool) {
    let shown = |at: &Position| -> BTreeMap<u32, f64> {
        let logits = at.top_k.iter().chain(&at.scored);
        logits.map(|(id, logit)| (*id, logit.0)).collect()
    };
    let (ours, theirs) = (shown(reference), shown(export));
    let both = ours
        .iter()
        .filter_map(|(id, ours)| Some((*ours, *theirs.get(id)?)));
    let (ours, theirs): (Vec<f64>, Vec<f64>) = both.unzip();
    let apart = |ours: f64, theirs: f64| (ours - theirs).abs().min(f64::MAX);
    let logits = ours.iter().zip(&theirs).map(|(a, b)| apart(*a, *b));
    let delta = PositionDelta {
        reference_argmax: reference.top_k[0].0,
        export_argmax: export.top_k[0].0,
        logits: logits.fold(0.0, f64::max),
        lse: apart(reference.lse.0, export.lse.0),
    };
    let read = |logits: Vec<f64>, argmax: u32| ProbeRead {
        id: String::new(),
        tokens: [0; 32],
        logits,
        argmax: argmax.into(),
    };
    let holds = !ours.is_empty()
        && probes_matched(
            &[read(ours, delta.reference_argmax)],
            &[read(theirs, delta.export_argmax)],
            tolerance,
        ) == 1;
    (delta, holds)
}

/// One version on the held-out cases of a test, in their order.
#[derive(Clone, Debug, PartialEq)]
pub struct Judged {
    /// What it answered.
    pub answers: Vec<String>,
    /// Whether that is the right answer.
    pub right: Vec<bool>,
    /// The logit of the right answer less that of the wrong one, where an answer begins.
    pub margins: Vec<f64>,
    pub score: VersionScore,
}

/// Judges a version by the scorer of a run's seat. Its probes are the training rows, then the held-out ones; its tasks
/// are the held-out ones. The temperature is fitted on the training rows alone.
pub fn judged(
    version: Id,
    read: &Answered,
    (training, held_out): (&[Case], &[Case]),
    answers: &Answers,
) -> Result<Judged, TestFailure> {
    let margin = |(probe, case): (&ProbeRun, &Case)| {
        let scored = &probe.logits[0].scored;
        let logit = |token| scored.iter().find(|(id, _)| *id == token);
        let (_, Exact(yes)) = logit(answers.yes.token)?;
        let (_, Exact(no)) = logit(answers.no.token)?;
        Some(if case.yes { yes - no } else { no - yes })
    };
    let rows = training.iter().chain(held_out);
    let fitted: Option<Vec<f64>> = read.probes.iter().zip(rows).map(margin).collect();
    let mut fitted = fitted.ok_or_else(not_evaluated)?;
    let margins = fitted.split_off(training.len());
    let not_finite = || TestFailure::Other {
        word: words::NOT_FINITE,
    };
    let score = role_score(&fitted, &margins, Criterion::default(), true).ok_or_else(not_finite)?;
    let (temperature, brier, calibration_error) = score.calibration.ok_or_else(not_finite)?;
    let is_right = |(task, case): (&TaskRun, &Case)| {
        let right = if case.yes { &answers.yes } else { &answers.no };
        task.answer.trim() == right.text.trim()
    };
    let right: Vec<bool> = read.tasks.iter().zip(held_out).map(is_right).collect();
    Ok(Judged {
        answers: read.tasks.iter().map(|task| task.answer.clone()).collect(),
        score: VersionScore {
            version,
            right: right.iter().filter(|right| **right).count() as u32,
            accuracy: score.accuracy,
            mean_margin: score.mean_margin,
            temperature,
            brier,
            calibration_error,
        },
        right,
        margins,
    })
}

/// The result and the incumbent case by case, and which of them is the better.
pub fn compared(
    cases: &[CasePin],
    criterion: &TestCriterion,
    candidate: &Judged,
    incumbent: &Judged,
) -> (Paired, Winner) {
    let alone = |one: &Judged, other: &Judged| {
        let answers = one.right.iter().zip(&other.right);
        answers.filter(|(one, other)| **one && !**other).count() as u32
    };
    let error = |of: &Judged, at: usize| {
        let right = yes_probability([0.0, of.margins[at]], of.score.temperature);
        (1.0 - right).powi(2)
    };
    let difference = |at: usize| match criterion.metric {
        Metric::Answers => f64::from(candidate.right[at]) - f64::from(incumbent.right[at]),
        Metric::Error => error(incumbent, at) - error(candidate, at),
    };
    let families = cases.iter().enumerate();
    let differences: Vec<(Id, f64)> = families
        .map(|(at, case)| (case.family, difference(at)))
        .collect();
    let (sources, gain, noise) = gain(criterion.metric, &differences);
    let paired = Paired {
        cases: cases.len() as u32,
        sources,
        gained: alone(candidate, incumbent),
        lost: alone(incumbent, candidate),
        gain,
        noise,
    };
    (paired, winner(&paired, criterion))
}

/// The sources of the cases, the gain over the `difference` of each, and its noise. The cases of one source are not
/// independent: they count once, by their mean.
fn gain(metric: Metric, differences: &[(Id, f64)]) -> (u32, f64, f64) {
    let mut sources: BTreeMap<Id, (f64, f64)> = BTreeMap::new();
    for (source, difference) in differences {
        let (sum, cases) = sources.entry(*source).or_default();
        *sum += difference;
        *cases += 1.0;
    }
    let means: Vec<f64> = sources.values().map(|(sum, cases)| sum / cases).collect();
    let (count, sum) = (means.len() as f64, means.iter().sum::<f64>());
    let squares = |from: f64| means.iter().map(|mean| (mean - from).powi(2)).sum::<f64>();
    let (gain, noise) = match metric {
        Metric::Answers => (sum, squares(0.0).sqrt()),
        // One source shows no spread: its whole difference may be noise.
        Metric::Error if means.len() == 1 => (sum, sum.abs()),
        Metric::Error => {
            let mean = sum / count;
            (mean, (squares(mean) / (count - 1.0) / count).sqrt())
        }
    };
    (means.len() as u32, gain, noise)
}

/// The version whose gain is past the margin; the incumbent's gain is the result's with the sign turned.
fn winner(paired: &Paired, criterion: &TestCriterion) -> Winner {
    let (gain, margin) = match (criterion.margin, criterion.metric) {
        (Margin::Noise, _) => (paired.gain, 2.0 * paired.noise),
        (Margin::Thousandths(least), Metric::Answers) => {
            let each = paired.gain / f64::from(paired.sources);
            (each, f64::from(least) / 1000.0)
        }
        (Margin::Thousandths(least), Metric::Error) => (paired.gain, f64::from(least) / 1000.0),
    };
    if gain > margin {
        Winner::Candidate
    } else if -gain > margin {
        Winner::Incumbent
    } else {
        Winner::Neither
    }
}

/// `train.score` as a test writes it: each version's measures, and whether the result passed. It passes when it won and
/// its export holds on every probe: a gain of a file that is not the checkpoint is no gain of the checkpoint's.
pub fn score(pinned: &TestPinned, found: &TestScored) -> Score {
    let cases = pinned.plan.cases.len();
    let measures = |of: &VersionScore| {
        let measures = [
            ("answers_right", f64::from(of.right) / cases as f64),
            ("accuracy", of.accuracy),
            ("mean_margin", of.mean_margin),
            ("temperature", of.temperature),
            ("brier_score", of.brier),
            ("calibration_error", of.calibration_error),
        ];
        let named = measures.map(|(name, value)| Measure {
            name: name.into(),
            value,
        });
        named.to_vec()
    };
    let matched = found.probes.iter().filter(|probe| probe.matched).count();
    Score {
        checkpoint: pinned.candidate,
        held_out: pinned.plan.held_out,
        cases: cases as u64,
        result: measures(&found.candidate),
        replaced: measures(&found.incumbent),
        probes: found.probes.len() as u32,
        probes_matched: matched as u32,
        passed: found.winner == Winner::Candidate && matched == found.probes.len(),
        harness: pinned.plan.evaluation.harness.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::collection::vec;
    use proptest::prelude::*;

    // The recorded answers of the device worker (`wire_06_eval_run_top_k`, `wire_02_model_load_pin_mismatch` and
    // `wire_04_model_load_insufficient_memory`), each the exact `json_utf8` of its frame.
    const FINAL: &str = concat!(
        r#"{"v":1,"op":"final","request_id":14,"epoch":"7c950fa892d913412cbe62537b72afca","#,
        r#""body":{"outcome":"done","model":"moon-keepsake","worker":{"kind":"neon-decode","backend":"cpu","identity":{"runtime":"neon-decode/0.1.0/mini,lean,keepsake,room-turn,qwen35/cpu/keepsake-f32/1/kernel-sha256:9e80483296e3e4f5f6c35f9d42842000464f72d2bcf9a3c85fe77b403ca27421/exe-sha256:9e80483296e3e4f5f6c35f9d42842000464f72d2bcf9a3c85fe77b403ca27421","features":"mini,lean,keepsake,room-turn,qwen35","backend":"cpu","library_version":"keepsake-f32/1","kernel_sha256":"9e80483296e3e4f5f6c35f9d42842000464f72d2bcf9a3c85fe77b403ca27421","model":"blake3:2ddea324e28250c340e778cf7e4a2c1442b3249e1a182da1cc21cbe7ae1d3495","tokenizer":"blake3:2ddea324e28250c340e778cf7e4a2c1442b3249e1a182da1cc21cbe7ae1d3495","template":"none","backend_epoch":"d72d947a30bbe0ac6d61ada206894769"},"build_evidence":"unknown"},"#,
        r#""probes":[{"id":"probe-moon-free","prompt_ids_sha256":"c7af8e4dfd7bd37a5be874b1d319a9e7106b0b2eefcd8c94ec8e175ea6fdc91a","prompt_tokens":5,"token_ids":[259,338,345,328],"finish_reason":"length","logits":[{"pos":0,"top_k":[[259,0.999850332736969],[337,0.00011562497820705175],[354,0.000024559209123253822],[338,0.00002434456837363541],[346,0.000023407628759741783],[343,0.000018337741494178772],[356,0.000011949334293603897],[273,0.00001141102984547615]],"scored":[[0,0.0],[1,0.0],[2,-0.000025776796974241734],[259,0.999850332736969],[338,0.00002434456837363541]],"lse":5.890864971441441},{"pos":1,"top_k":[[338,0.9998728036880493],[346,0.0000410471111536026],[328,0.00003726780414581299],[336,0.000025702640414237976],[345,0.000016608508303761482],[337,6.583519279956818e-6],[259,5.689449608325958e-6],[359,2.4796463549137115e-6]],"scored":[[0,0.0],[1,0.0],[2,-1.8267892301082611e-6],[259,5.689449608325958e-6],[338,0.9998728036880493]],"lse":5.890864990133196},{"pos":2,"top_k":[[345,0.9998832941055298],[338,0.000040643426473252475],[324,0.000025506829842925072],[273,0.000017181504517793655],[343,0.00001468602567911148],[359,0.000011320225894451141],[346,7.774331606924534e-6],[336,6.848946213722229e-6]],"scored":[[0,0.0],[1,0.0],[2,-0.000014217017451301217],[259,-3.581924829632044e-6],[338,0.000040643426473252475]],"lse":5.890864970661143},{"pos":3,"top_k":[[328,0.9998816251754761],[338,0.00005184183828532696],[341,0.000025995075702667236],[273,0.000016745179891586304],[343,0.000013034790754318237],[346,0.000010575167834758759],[359,8.754897862672806e-6],[324,7.4785202741622925e-6]],"scored":[[0,0.0],[1,0.0],[2,-1.3848766684532166e-6],[259,-0.000029739923775196075],[338,0.00005184183828532696]],"lse":5.89086498812292}]},"#,
        r#"{"id":"probe-moon-tf","prompt_ids_sha256":"c7af8e4dfd7bd37a5be874b1d319a9e7106b0b2eefcd8c94ec8e175ea6fdc91a","prompt_tokens":5,"token_ids":[259,338,345],"finish_reason":"teacher_forced","logits":[{"pos":0,"top_k":[[259,0.999850332736969],[337,0.00011562497820705175],[354,0.000024559209123253822],[338,0.00002434456837363541],[346,0.000023407628759741783],[343,0.000018337741494178772],[356,0.000011949334293603897],[273,0.00001141102984547615]],"scored":[[0,0.0],[1,0.0],[259,0.999850332736969],[338,0.00002434456837363541],[345,1.3036769814789295e-6]],"lse":5.890864971441441,"forced_id":259,"forced_logit":0.999850332736969},{"pos":1,"top_k":[[338,0.9998728036880493],[346,0.0000410471111536026],[328,0.00003726780414581299],[336,0.000025702640414237976],[345,0.000016608508303761482],[337,6.583519279956818e-6],[259,5.689449608325958e-6],[359,2.4796463549137115e-6]],"scored":[[0,0.0],[1,0.0],[259,5.689449608325958e-6],[338,0.9998728036880493],[345,0.000016608508303761482]],"lse":5.890864990133196,"forced_id":338,"forced_logit":0.9998728036880493},{"pos":2,"top_k":[[345,0.9998832941055298],[338,0.000040643426473252475],[324,0.000025506829842925072],[273,0.000017181504517793655],[343,0.00001468602567911148],[359,0.000011320225894451141],[346,7.774331606924534e-6],[336,6.848946213722229e-6]],"scored":[[0,0.0],[1,0.0],[259,-3.581924829632044e-6],[338,0.000040643426473252475],[345,0.9998832941055298]],"lse":5.890864970661143,"forced_id":345,"forced_logit":0.9998832941055298}],"teacher_forced":true}],"#,
        r#""tasks":[{"id":"task-moon-complete","prompt_ids_sha256":"c7af8e4dfd7bd37a5be874b1d319a9e7106b0b2eefcd8c94ec8e175ea6fdc91a","prompt_tokens":5,"token_ids":[259,338,345,328,341,259,346,324,343,328,341,273,13,354,355,356,359,13,2],"answer":" over water.\n月夜猫。\n","finish_reason":"stop"}],"#,
        r#""stats":{"gpu_bytes":2379680,"gpu_budget_bytes":2903968,"gpu_free_bytes":524288,"gpu_budget_configured":true,"cache_pages":0,"pages_limit":null,"loaded_models":1},"scheduling":{"policy":"fifo","work_class":"foreground","priority":0,"revision":0,"paused":false}},"seq":2}"#,
    );
    const PINS: &str = concat!(
        r#"{"v":1,"op":"refused","request_id":10,"epoch":"7c950fa892d913412cbe62537b72afca","#,
        r#""body":{"code":"pin_mismatch","message":"pin_mismatch","#,
        r#""detail":"identity mismatch: keepsake pins"}}"#,
    );
    const ROOM: &str = concat!(
        r#"{"v":1,"op":"refused","request_id":12,"epoch":"7c950fa892d913412cbe62537b72afca","#,
        r#""body":{"code":"insufficient_memory","message":"insufficient_memory","#,
        r#""asked":2379680,"free":524288,"budget":2903968,"used":2379680,"#,
        r#""loaded_handles":[{"handle":"moon-keepsake","gpu_bytes":2379680,"cache_pages":0}]}}"#,
    );
    /// The file the recorded answer was given by.
    const MOON: &str = "2ddea324e28250c340e778cf7e4a2c1442b3249e1a182da1cc21cbe7ae1d3495";

    /// What the recorded request asked: one probe by its text, one by its ids, which a test never asks, and one task.
    fn asked() -> Asked {
        let text = |id: &str| (id.to_string(), "moon".to_string());
        Asked {
            probes: vec![text("probe-moon-free"), text("probe-moon-tf")],
            probe_tokens: 4,
            tasks: vec![text("task-moon-complete")],
        }
    }

    /// The recorded answer twice, given for the reference and for its export; `edit` makes the export's another.
    fn pair(edit: impl Fn(String) -> String) -> Result<Pair, (TestFailure, Vec<String>)> {
        let moon = core_pack_api::base::hex::decode(MOON).expect("a hash");
        let by = |version: Served| FINAL.replace("moon-keepsake", handle(version));
        let frames = vec![by(Served::Reference), edit(by(Served::Export))];
        let sent = [Served::Reference, Served::Export].map(|version| (version, BlobHash(moon)));
        heard(frames, sent, &asked())
    }

    #[test]
    fn a_region_is_written_as_the_recorded_one_and_an_answer_is_read_to_the_last_place() {
        let mut one = asked();
        one.probes.truncate(1);
        assert_eq!(
            one.region([259, 338]),
            r#"{"probes":[{"id":"probe-moon-free","input_encoding":"text_json","text":"moon","max_tokens":4,"temperature":0.0,"seed":0,"score_ids":[259,338]}],"tasks":[{"id":"task-moon-complete","input_encoding":"text_json","text":"moon","max_tokens":32,"temperature":0.0,"seed":0}]}"#
        );
        let read = pair(|same| same).expect("the recorded answer");
        assert_eq!(read.log, Vec::<String>::new());
        let [reference, _] = &read.versions;
        assert_eq!(reference.frame, FINAL.replace("moon-keepsake", "reference"));
        let probe = &reference.probes[0];
        assert_eq!(probe.token_ids, [259, 338, 345, 328]);
        let lse = probe.logits.iter().map(|at| at.lse.0);
        // Read by `serde_json` alone, some of these end in another last place.
        assert!(lse.eq([
            5.890864971441441,
            5.890864990133196,
            5.890864970661143,
            5.89086498812292
        ]));
        assert_eq!(
            probe.logits[3].top_k[7],
            (324, Exact(7.4785202741622925e-6))
        );
        assert_eq!(reference.tasks[0].answer, " over water.\n月夜猫。\n");
    }

    /// An export with one logit another in its fourth place is the checkpoint within a thousandth and not within
    /// nothing; one whose largest logit is another's is not the checkpoint at any tolerance.
    #[test]
    fn an_export_holds_by_its_ids_its_argmax_and_its_logits_within_the_tolerance() {
        let matched = |pair: &Pair, tolerance| {
            let deltas = replayed(pair, tolerance);
            assert_eq!(deltas.len(), 1);
            (deltas[0].matched, deltas[0].positions.clone())
        };
        let same = pair(|same| same).unwrap();
        assert!(matched(&same, 0).0);
        let near = pair(|own| own.replace("[345,0.9998832941055298]", "[345,0.9995]")).unwrap();
        let (holds, positions) = matched(&near, 1);
        assert!(holds && !matched(&near, 0).0);
        assert_eq!(positions[2].logits, 0.9998832941055298 - 0.9995);
        let flipped = pair(|own| own.replace("[[345,", "[[346,")).unwrap();
        let (holds, positions) = matched(&flipped, 1_000);
        assert!(!holds);
        let argmax = (positions[2].reference_argmax, positions[2].export_argmax);
        assert_eq!(argmax, (345, 346));
        let other = pair(|own| own.replace("[259,338,345,328]", "[259,337,345,328]")).unwrap();
        let (holds, positions) = matched(&other, 1_000);
        assert_eq!((holds, positions.len()), (false, 2));
    }

    /// A refused load is a failure by its kind with the worker's own numbers, and an answer of another file, or one that
    /// leaves out what was asked, is no answer.
    #[test]
    fn what_does_not_answer_for_the_pair_is_a_typed_failure() {
        let other = Served::Reference;
        let refused = |frame: &str| {
            let sent = [
                (other, BlobHash([0; 32])),
                (Served::Export, BlobHash([0; 32])),
            ];
            heard(vec![frame.to_string()], sent, &asked())
                .unwrap_err()
                .0
        };
        assert_eq!(refused(PINS), TestFailure::PinMismatch { version: other });
        let moon = LoadedHandle {
            handle: "moon-keepsake".into(),
            gpu_bytes: 2_379_680,
            cache_pages: 0,
        };
        let no_room = TestFailure::InsufficientMemory {
            version: other,
            asked: 2_379_680,
            free: 524_288,
            budget: 2_903_968,
            used: 2_379_680,
            loaded: vec![moon],
        };
        assert_eq!(refused(ROOM), no_room);
        let edits: [fn(String) -> String; 3] = [
            |own| own.replace("blake3:2d", "blake3:3d"),
            |own| own.replace("probe-moon-tf", "probe-moon-free"),
            |own| own.replace("\"outcome\":\"done\"", "\"outcome\":\"cancelled\""),
        ];
        for edit in edits {
            let (why, heard) = pair(edit).unwrap_err();
            assert_eq!((why, heard.len()), (not_evaluated(), 2));
        }
    }

    #[test]
    fn a_version_is_asked_with_what_is_known_of_a_row_and_never_with_its_answer() {
        let part = b"{\"x\":0.80,\"y\":1,\"from\":\"a note\"}\n\n{\"y\":0,\"x\":-1e-3}\n";
        let read = cases(part).expect("rows of a decision");
        let case = |prompt: &str, yes| Case {
            prompt: prompt.into(),
            yes,
        };
        assert_eq!(
            read,
            [
                (0, case("{\"x\":0.80}", true)),
                (2, case("{\"x\":-1e-3}", false))
            ]
        );
        for line in [
            "{\"x\":1}",
            "{\"x\":1,\"y\":2}",
            "{\"x\":\"1\",\"y\":1}",
            "one",
        ] {
            assert_eq!(cases(line.as_bytes()), None, "{line}");
        }
    }

    fn source(n: u8) -> Id {
        Id::of(PURPOSE_OCCURRENCE, &[&[n]])
    }

    proptest! {
        /// The law of the pair, for either metric and any margin: read the other way round, the gain is the loss, the
        /// noise is the same and the winner is the other one.
        #[test]
        fn a_pair_read_the_other_way_round_has_the_other_winner(
            differences in vec((0..6u8, -1.0..1.0f64), 1..24),
            by_error in any::<bool>(),
            least in proptest::option::of(0..500u32),
        ) {
            let criterion = TestCriterion {
                metric: if by_error { Metric::Error } else { Metric::Answers },
                margin: least.map_or(Margin::Noise, Margin::Thousandths),
                tolerance: 0,
            };
            let read = |sign: f64| {
                let turned = differences.iter().map(|(of, d)| (source(*of), sign * d));
                let turned: Vec<(Id, f64)> = turned.collect();
                let (sources, gain, noise) = gain(criterion.metric, &turned);
                let cases = turned.len() as u32;
                Paired { cases, sources, gained: 0, lost: 0, gain, noise }
            };
            let (one, other) = (read(1.0), read(-1.0));
            prop_assert_eq!((one.sources, one.gain), (other.sources, -other.gain));
            prop_assert_eq!(one.noise, other.noise);
            let turned = match winner(&one, &criterion) {
                Winner::Candidate => Winner::Incumbent,
                Winner::Incumbent => Winner::Candidate,
                Winner::Neither => Winner::Neither,
            };
            prop_assert_eq!(winner(&other, &criterion), turned);
        }

        /// With one case a source it is the rule of the skill `train-decision`, whose noise of `gained` and `lost`
        /// answers is the root of their sum; a case given again under its own source changes nothing.
        #[test]
        fn answers_are_weighed_by_the_rule_of_the_skill(turns in vec(-1..=1i8, 1..40)) {
            let mut rows: Vec<(Id, f64)> = Vec::new();
            for (n, turn) in turns.iter().enumerate() {
                rows.push((source(n as u8), f64::from(*turn)));
            }
            let count = |of: i8| turns.iter().filter(|turn| **turn == of).count() as f64;
            let (gained, lost) = (count(1), count(-1));
            let told = (turns.len() as u32, gained - lost, (gained + lost).sqrt());
            prop_assert_eq!(gain(Metric::Answers, &rows), told);
            rows.extend(rows.clone());
            prop_assert_eq!(gain(Metric::Answers, &rows), told);
        }
    }
}
