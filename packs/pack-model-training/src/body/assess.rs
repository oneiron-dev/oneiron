//! `train.test`: the pack's own reading of a result. The export is replayed against its reference on the probes the run
//! pinned, and the result is tried against the version it would replace on the run's held-out cases.
//!
//! All that decides the outcome is committed in an act of its own (`train.pin_test`) before a version is asked anything,
//! and all that was read is written in one commit after. A test that is stopped between the two leaves the run
//! `Testing`, and the same call goes on from there.

use super::transfer::{across, pin_and_parts};
use super::{
    Continuation, ContinuationAuth, PART_BYTES, RunAccess, TrainBody, base, beside_run, decode,
    done, receipt, refuse, writer,
};
use crate::assessment::{self, Asked, Case, Judged, PURPOSE_OUTPUT, Pair, READING};
use crate::forms::{
    AnswerPin, Answers, CasePin, EvaluatorAsk, EvaluatorHeard, EvaluatorModel, EvidenceLink,
    FilePin, Margin, OccurrencePin, OutputLink, PinTestArgs, RunOutcome, RunRow, RunState,
    SET_BYTES, SET_OCCURRENCES, Score, Served, Standing, TestArgs, TestCriterion, TestFailure,
    TestOutcome, TestPinned, TestPlan, TestRow, TestScored, TestSeen,
};
use crate::{keys, kinds, ports, pure, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, WriteContext, record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, PortCall};
use std::collections::{BTreeMap, BTreeSet};

/// Why a test has no score, and what was said by then.
type Unscored = (TestFailure, Vec<String>);

/// The tests of a run, the earliest first.
pub(super) fn tests_beside(view: &dyn View, run: Id) -> Vec<TestSeen> {
    let beside = beside_run(run, b"test/");
    let seen = |(key, row): (Vec<u8>, Row)| {
        let key = Id::from_stored(&key[beside.key.len()..])?;
        let test = row.read_in_form().ok()?;
        Some(TestSeen { key, test })
    };
    let rows = view.scan(&kinds::TABLE_RUN, &beside.key).into_iter();
    let mut tests: Vec<TestSeen> = rows.filter_map(seen).collect();
    tests.sort_by_key(|seen| (seen.test.at, seen.key));
    tests
}

fn at_key(run: Id, key: Id) -> RowKey {
    beside_run(run, &[b"test/".as_slice(), &key.to_stored()].concat())
}

/// The row of a comparison that was tested before.
fn tested(view: &dyn View, run: Id, key: Id) -> Option<TestRow> {
    view.get(&at_key(run, key))?.read_in_form().ok()
}

fn draft_of(run: Id, key: Id, place: Place, test: &TestRow) -> Draft {
    Draft::in_form(at_key(run, key), kinds::TEST, place, test).expect("a test encodes")
}

/// Every record of Memory's that these tests wrote.
pub(super) fn records_of(tests: &[TestSeen]) -> Vec<RowKey> {
    let mut records: Vec<Id> = Vec::new();
    for TestSeen { test, .. } in tests {
        records.extend(&test.log);
        if let TestOutcome::Scored(found) = &test.outcome {
            records.extend(found.outputs.iter().map(|one| one.output));
            records.extend(found.evidence.iter().map(|one| one.record));
        }
    }
    let key = |id| record_key(RecordId(id));
    records.into_iter().map(key).collect()
}

fn is_scored(test: &TestRow) -> bool {
    matches!(test.outcome, TestOutcome::Scored(_))
}

/// The result a test of this run is of: one that was taken, whatever an earlier test said of it, and at the run's own
/// place alone, as for its files.
fn result_of(cx: &ActContext, row: &Row, body: &RunRow) -> Result<Id, Refusal> {
    if row.place != cx.place {
        return Err(TrainBody::no_run());
    }
    let taken = matches!(
        body.state,
        RunState::KeptUnproved
            | RunState::Returned
            | RunState::Taken
            | RunState::Testing { .. }
            | RunState::TestFailed { .. }
            | RunState::Scored { .. }
            | RunState::Overlap
            | RunState::Unbound
    );
    let result = body.checkpoint.filter(|_| taken);
    result.ok_or_else(|| {
        Refusal::new(
            words::WRONG_STATE,
            "only a result that was taken, and is not bound, is tested",
        )
    })
}

/// A Setting that is a word or a whole number of thousandths. `None`: it is the word.
fn thousandths(cx: &ActContext, key: &Name, word: &str) -> Result<Option<u32>, Refusal> {
    match cx.settings.get(key) {
        Some(Value::Name(set)) if set.as_str() != word => {
            set.as_str().parse::<u32>().map(Some).or_else(|_| {
                let why = format!("{key} is neither `{word}` nor a whole number of thousandths");
                refuse(words::INPUT_UNREADABLE, why)
            })
        }
        _ => Ok(None),
    }
}

/// The file that is the reference for a version's export, and the export it is served from: its one safetensors and its
/// one GGUF, or its one file of weights for both.
fn served_from(files: &[FilePin]) -> Result<(FilePin, FilePin), Refusal> {
    let of = |end: &str| -> Vec<&FilePin> {
        let files = files.iter();
        files.filter(|file| file.name.ends_with(end)).collect()
    };
    match (&of(".safetensors")[..], &of(".gguf")[..]) {
        ([reference], [export]) => Ok(((*reference).clone(), (*export).clone())),
        ([one], []) | ([], [one]) => Ok(((*one).clone(), (*one).clone())),
        _ => refuse(
            words::INPUT_UNREADABLE,
            "a version is served from its one file of weights, or from the one GGUF made of its one safetensors",
        ),
    }
}

/// All of some large bytes. A read tells no length, and refuses a stretch that ends past the end.
fn whole(read: impl Fn(ByteRange) -> Result<Vec<u8>, Refusal>) -> Vec<u8> {
    let (mut bytes, mut len) = (Vec::new(), 1 << 20);
    while len > 0 {
        let from = bytes.len() as u64;
        match read(ByteRange { from, len }) {
            Ok(stretch) if stretch.len() as u64 == len => bytes.extend(stretch),
            _ => len /= 2,
        }
    }
    bytes
}

/// One part of a run's set: its lines, and the cases on them with the pin of the row each came from.
struct Part {
    lines: Vec<u8>,
    cases: Vec<(Case, OccurrencePin)>,
}

fn part(
    view: &dyn View,
    core: &dyn CoreCalls,
    record: Id,
    lines: &BlobHash,
) -> Result<Part, Refusal> {
    let key = record_key(RecordId(record));
    let read = |hash: &BlobHash, range| core.read_blob(view, &key, hash, range);
    let row = core.memory().read_row(view, &key);
    let told = row
        .and_then(|row| row.read::<RecordBody>())
        .and_then(|body| {
            let hash = |hex: &str| hex::decode(hex).map(BlobHash);
            let pins = body.fields.get(SET_OCCURRENCES)?.split(' ').map(hash);
            let len = body.fields.get(SET_BYTES)?.parse::<u64>().ok()?;
            Some((len, pins.collect::<Option<Vec<BlobHash>>>()?))
        });
    let Some((len, pins)) = told else {
        return refuse(
            words::WRONG_STATE,
            "the run was prepared before a part told where its lines come from: prepare it again",
        );
    };
    let lines = read(lines, ByteRange { from: 0, len })?;
    let pins = pins
        .iter()
        .flat_map(|pins| whole(|range| read(pins, range)));
    let pins: Vec<OccurrencePin> = decode(&pins.collect::<Vec<u8>>(), "the pins of a part")?;
    let cases = assessment::cases(&lines).and_then(|cases| {
        let pinned = |(at, case): (usize, Case)| Some((case, pins.get(at)?.clone()));
        cases.into_iter().map(pinned).collect()
    });
    match cases {
        Some(cases) => Ok(Part { lines, cases }),
        None => refuse(
            words::INPUT_UNREADABLE,
            "a line of the run's set is no row of a decision: one JSON object, its `x` a finite number and its `y` 0 or 1",
        ),
    }
}

/// A test as its call lays it out.
struct Laid {
    pinned: TestPinned,
    answers: Answers,
    training: Vec<Case>,
    held_out: Vec<Case>,
    /// The row each held-out case came from.
    sources: Vec<RowKey>,
    /// A line of the set stands in both parts.
    overlaps: bool,
    replay: Asked,
    trial: Asked,
    /// The bytes of the reference, of the export and of the incumbent.
    files: [Vec<u8>; 3],
}

/// Checks what the caller chose against what the run holds, and reads the parts and the files. Nothing is written yet.
fn lay(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    (candidate, body): (Id, &RunRow),
    args: TestArgs,
) -> Result<Laid, Refusal> {
    let (run, answers) = (args.run, args.answers);
    let [no, yes] = [&answers.no, &answers.yes].map(|answer| AnswerPin {
        token: answer.token,
        text: BlobHash::of(answer.text.trim().as_bytes()),
    });
    let empty = BlobHash::of(b"");
    if no.token == yes.token || no.text == yes.text || [no.text, yes.text].contains(&empty) {
        return refuse(
            words::INPUT_UNREADABLE,
            "the answers of a decision are two texts that begin with different tokens",
        );
    }
    let Some(evaluation) = body.probes.clone() else {
        return refuse(
            words::WRONG_STATE,
            "the run pinned no probes: only one started with an evaluation plan is tested",
        );
    };
    let texts = args.probes.iter().map(|text| BlobHash::of(text.as_bytes()));
    if !texts.eq(evaluation.cases.iter().map(|probe| probe.input)) {
        return refuse(
            words::INPUT_UNREADABLE,
            "the texts are not those of the probes the run pinned, in the order of its plan",
        );
    }
    let ids = evaluation.cases.iter().map(|probe| probe.id.clone());
    let probes: Vec<(String, String)> = ids.zip(args.probes).collect();

    let (training, held_out) = (&body.training, &body.held_out);
    let nothing = "the run holds no case out, or trained on none: nothing can score its result";
    let [first, second] = body.sets[..] else {
        return refuse(words::SET_EMPTY, nothing);
    };
    if training.rows as usize + held_out.rows as usize > pure::TOLD_MAX {
        let most = pure::TOLD_MAX;
        let why = format!("a test reads at most {most} rows, both parts together");
        return refuse(words::TOO_LARGE, why);
    }
    let trained = part(view, core, first, &training.hash)?;
    let held = part(view, core, second, &held_out.hash)?;
    if trained.cases.is_empty() || held.cases.is_empty() {
        return refuse(words::SET_EMPTY, nothing);
    }
    let memory = core.memory();
    let is_shown = |(_, pin): &(Case, OccurrencePin)| memory.read_row(view, &pin.source).is_some();
    if !held.cases.iter().all(is_shown) {
        return refuse(
            words::PART_GONE,
            "the row of a held-out case is no longer shown to this act, so no answer on it could be kept: prepare the run again",
        );
    }
    let case = |(_, pin): &(Case, OccurrencePin)| {
        Some(CasePin {
            at: pin.at,
            occurrence: assessment::occurrence(&pin.source, pin.version),
            family: Id::from_stored(&hex::decode::<33>(&pin.family)?)?,
        })
    };
    let cases: Option<Vec<CasePin>> = held.cases.iter().map(case).collect();
    let Some(cases) = cases else {
        return refuse(words::INPUT_UNREADABLE, "the pins of a part do not decode");
    };

    let Some(incumbent) = args.incumbent.or_else(|| body.base.clone()) else {
        return refuse(
            words::INPUT_UNREADABLE,
            "the run started from no base: name the kept version that answers today",
        );
    };
    TrainBody::base_kept(view, core, &incumbent)?;
    let (_, incumbent_file) = served_from(&incumbent.files)?;
    let (reference, export) = served_from(&receipt::files_beside(view, run))?;
    let bytes = |file: &FilePin, kept: Option<(RowKey, Vec<BlobHash>)>| {
        let Some((key, parts)) = kept else {
            return refuse(words::NOT_THIS_RESULT, "a file of a version is not kept");
        };
        let read = |part: &BlobHash, range| core.read_blob(view, &key, part, range);
        across(&parts, PART_BYTES as u64, 0, file.bytes, read)
    };
    let of_result = |file: &FilePin| {
        let beside = [b"result/".as_slice(), file.name.as_bytes()].concat();
        let key = beside_run(run, &beside);
        let (_, parts) = pin_and_parts(&view.get(&key)?)?;
        Some((key, parts))
    };
    let of_base = base::parts_of(view, &incumbent.model, &incumbent_file);
    let files = [
        bytes(&reference, of_result(&reference))?,
        bytes(&export, of_result(&export))?,
        bytes(&incumbent_file, of_base)?,
    ];

    let margin = match args.margin {
        Some(margin) => margin,
        None => {
            let set = thousandths(cx, &keys::NOT_WORSE_MARGIN, "noise")?;
            set.map_or(Margin::Noise, Margin::Thousandths)
        }
    };
    let criterion = TestCriterion {
        metric: args.metric,
        margin,
        // No recipe names a tolerance: by the recipe's, the export is the checkpoint to the last place.
        tolerance: thousandths(cx, &keys::PROBE_TOLERANCE, "recipe")?.unwrap_or(0),
    };
    let pinned = TestPinned {
        campaign: args.campaign.unwrap_or(run),
        candidate,
        export,
        reference,
        incumbent: pure::checkpoint_digest(&incumbent),
        incumbent_file,
        plan: TestPlan {
            evaluation,
            criterion,
            no,
            yes,
            reading: READING,
            training: training.hash,
            held_out: held_out.hash,
            cases,
        },
    };
    let lines = |part: &Part| -> BTreeSet<Vec<u8>> {
        let lines = part.lines.split(|byte| *byte == b'\n');
        lines
            .filter(|line| !line.is_empty())
            .map(<[u8]>::to_vec)
            .collect()
    };
    let overlaps = !lines(&trained).is_disjoint(&lines(&held));
    let sources = held
        .cases
        .iter()
        .map(|(_, pin)| pin.source.clone())
        .collect();
    let [training, held_out] = [trained, held]
        .map(|part| -> Vec<Case> { part.cases.into_iter().map(|(case, _)| case).collect() });
    let named = |part: &str, cases: &[Case]| -> Vec<(String, String)> {
        let cases = cases.iter().enumerate();
        cases
            .map(|(n, case)| (format!("{part}-{n}"), case.prompt.clone()))
            .collect()
    };
    let tasks = named("held-out", &held_out);
    Ok(Laid {
        pinned,
        answers,
        sources,
        overlaps,
        replay: Asked {
            probes: probes.clone(),
            probe_tokens: READING.probe_tokens,
            tasks: probes,
        },
        trial: Asked {
            probes: [named("training", &training), tasks.clone()].concat(),
            probe_tokens: READING.case_tokens,
            tasks,
        },
        training,
        held_out,
        files,
    })
}

/// Puts a pair of versions to the evaluator, and reads what it wrote of them.
fn evaluate(
    core: &dyn CoreCalls,
    versions: [(Served, &FilePin, &[u8]); 2],
    asked: &Asked,
    score_ids: [u32; 2],
    cx: &ActContext,
) -> Result<Pair, Unscored> {
    let models = versions.map(|(version, file, bytes)| EvaluatorModel {
        handle: assessment::handle(version).into(),
        hash: file.hash,
        bytes: bytes.to_vec(),
    });
    let ask = EvaluatorAsk {
        models: models.into(),
        top_k: READING.top_k,
        score_ids: score_ids.into(),
        region: asked.region(score_ids),
    };
    let ask = postcard::to_allocvec(&ask).expect("an evaluator's ask encodes");
    let call = PortCall::new(ports::EVALUATOR, ports::EVALUATOR_RUN);
    let heard = super::in_time(
        cx,
        core,
        keys::TRIAL_READ_BUDGET_SECS,
        words::NOT_EVALUATED,
        || core.call_port(&call, &ask, None).answered(),
    )
    .and_then(|heard| heard);
    let heard = heard.and_then(|heard| decode(&heard, "the evaluator's answer"));
    let EvaluatorHeard { frames } = heard.map_err(|Refusal { word, why, .. }| {
        let failure = TestFailure::Other { word };
        (failure, vec![why])
    })?;
    let sent = versions.map(|(version, file, _)| (version, file.hash));
    assessment::heard(frames, sent, asked)
}

#[test]
fn an_expired_trial_read_counts_as_missing_before_the_port_is_called() {
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, id};

    let settings = [(keys::TRIAL_READ_BUDGET_SECS, Value::Int(0))];
    let cx = call_of_a_person(Place::whole_world(id("trial")), 1, settings.into());
    let body = crate::body();
    let core = BodyAlone::new(&body, cx, Rows::default(), []);
    let file = FilePin {
        name: "model.gguf".into(),
        hash: BlobHash::of(b"file"),
        bytes: 4,
    };
    let versions = [Served::Candidate, Served::Incumbent].map(|v| (v, &file, b"file".as_slice()));
    let asked = Asked {
        probes: vec![],
        probe_tokens: 1,
        tasks: vec![],
    };
    let (why, _) = evaluate(&core, versions, &asked, [1, 2], &core.cx).unwrap_err();
    assert_eq!(why.word(), words::NOT_EVALUATED);
    assert!(core.ports.borrow().is_empty());
}

/// Both pairs as they were read, and the two versions judged on the held-out cases.
struct Read {
    replay: Pair,
    trial: Pair,
    candidate: Judged,
    incumbent: Judged,
}

fn read(cx: &ActContext, core: &dyn CoreCalls, laid: &Laid) -> Result<Read, Unscored> {
    let pinned = &laid.pinned;
    let score_ids = [pinned.plan.no.token, pinned.plan.yes.token];
    let [reference, export, incumbent] = laid.files.each_ref().map(Vec::as_slice);
    let pair = [
        (Served::Reference, &pinned.reference, reference),
        (Served::Export, &pinned.export, export),
    ];
    let replay = evaluate(core, pair, &laid.replay, score_ids, cx)?;
    let pair = [
        (Served::Candidate, &pinned.export, export),
        (Served::Incumbent, &pinned.incumbent_file, incumbent),
    ];
    let trial = evaluate(core, pair, &laid.trial, score_ids, cx)?;
    let judged = |version, read| {
        let rows = (&laid.training[..], &laid.held_out[..]);
        let judged = assessment::judged(version, read, rows, &laid.answers);
        judged.map_err(|why| (why, trial.log.clone()))
    };
    Ok(Read {
        candidate: judged(pinned.candidate, &trial.versions[0])?,
        incumbent: judged(pinned.incumbent, &trial.versions[1])?,
        replay,
        trial,
    })
}

/// What the test found, with no record of it yet, and its score. A score that does not count for this result on this
/// held-out part is none.
fn found(
    laid: &Laid,
    body: &RunRow,
    read: &Read,
    standing: Standing,
) -> Result<(TestScored, Score), Unscored> {
    let plan = &laid.pinned.plan;
    let (candidate, incumbent) = (&read.candidate, &read.incumbent);
    let (paired, winner) = assessment::compared(&plan.cases, &plan.criterion, candidate, incumbent);
    let found = TestScored {
        standing,
        probes: assessment::replayed(&read.replay, plan.criterion.tolerance),
        candidate: candidate.score,
        incumbent: incumbent.score,
        paired,
        winner,
        outputs: Vec::new(),
        evidence: Vec::new(),
    };
    let score = assessment::score(&laid.pinned, &found);
    let (held_out, result) = (&body.held_out, laid.pinned.candidate);
    pure::score_counts(&score, result, held_out.hash, held_out.rows)
        .map_err(|word| (TestFailure::Other { word }, read.trial.log.clone()))?;
    Ok((found, score))
}

/// The records a test writes. Each is sealed, as the parts of the set are, and made from the rows it tells of, so that
/// an erase of one of them takes it.
struct Records<'a> {
    pack: &'a TrainBody,
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    /// The fields every one of them has: what it is found by.
    found_by: BTreeMap<String, String>,
    batch: Batch,
}

impl Records<'_> {
    /// `named`: the fields of this one alone, which no other record of the test has.
    fn put<const N: usize>(
        &mut self,
        named: [(&str, String); N],
        text: String,
        written_from: Vec<RowKey>,
    ) -> Result<Id, Refusal> {
        let named = named.map(|(name, value)| (name.to_string(), value));
        let found_by = self.found_by.clone().into_iter();
        let fields: BTreeMap<String, String> = found_by.chain(named).collect();
        let memory = self.core.memory();
        let by = WriteContext {
            writer: writer(self.cx, memory),
            at: self.cx.at,
        };
        let one = postcard::to_allocvec(&fields).expect("fields encode");
        let origin = Id::of(PURPOSE_OUTPUT, &[&self.cx.act.to_stored(), &one]);
        let record = NewRecord {
            place: self.cx.place,
            text,
            fields,
            source: Source::ToolOutput,
            level: level::SEALED,
            written_from,
            origin: origin.to_stored().to_vec(),
            occurred: None,
        };
        let kind = self.pack.kind(&kinds::TEST_OUTPUT);
        let (RecordId(id), put) = memory.put_record(self.view, kind, &by, record)?;
        self.batch = std::mem::take(&mut self.batch).and(put);
        Ok(id)
    }
}

/// Puts the records of a test that has a score, and links them in `found`: the answer of each version to each case, and
/// the four final answers of the evaluator byte for byte. Gives back the records of all else it wrote.
fn keep(
    records: &mut Records<'_>,
    found: &mut TestScored,
    laid: &Laid,
    read: &Read,
    parts: &[RowKey],
) -> Result<Vec<Id>, Refusal> {
    let pinned = &laid.pinned;
    for judged in [&read.candidate, &read.incumbent] {
        let version = judged.score.version;
        for (n, case) in pinned.plan.cases.iter().enumerate() {
            let named = [
                ("version", version.to_hex()),
                ("case", case.occurrence.to_hex()),
                ("at", case.at.to_string()),
            ];
            let made_from = vec![laid.sources[n].clone()];
            found.outputs.push(OutputLink {
                version,
                at: case.at,
                occurrence: case.occurrence,
                right: judged.right[n],
                margin: judged.margins[n],
                output: records.put(named, judged.answers[n].clone(), made_from)?,
            });
        }
    }
    let [reference, export] = &read.replay.versions;
    let [candidate, incumbent] = &read.trial.versions;
    for (served, of, answered) in [
        (Served::Reference, pinned.candidate, reference),
        (Served::Export, pinned.candidate, export),
        (Served::Candidate, pinned.candidate, candidate),
        (Served::Incumbent, pinned.incumbent, incumbent),
    ] {
        let frame = &answered.frame;
        let named = [
            ("version", of.to_hex()),
            ("reading", assessment::handle(served).to_string()),
        ];
        found.evidence.push(EvidenceLink {
            version: served,
            bytes: frame.len() as u64,
            hash: BlobHash::of(frame.as_bytes()),
            record: records.put(named, frame.clone(), parts.to_vec())?,
        });
    }
    let mut logs = Vec::new();
    for (pair, log) in [("replay", &read.replay.log), ("trial", &read.trial.log)] {
        let named = [("log", pair.to_string())];
        logs.push(records.put(named, log.join("\n"), parts.to_vec())?);
    }
    Ok(logs)
}

impl TrainBody {
    /// `train.test`. The same comparison is scored once: asked for again, it answers the state the run is in.
    pub(super) fn test(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: TestArgs,
    ) -> Result<Answer, Refusal> {
        let run = args.run;
        let access = RunAccess::new(cx, core);
        let (row, body) = access.row(view, run)?;
        let candidate = result_of(cx, &row, &body)?;
        self.parts_stand(view, core, &body)?;
        let laid = lay(cx, view, core, (candidate, &body), args)?;
        let pinned = &laid.pinned;
        let key = assessment::comparison(run, pinned);
        let before = tested(view, run, key);
        if before.as_ref().is_some_and(is_scored) {
            let state = body.state;
            return done(&RunOutcome { run, state }, Batch::new());
        }
        let testing = RunState::Testing { order: key };
        if body.state != testing {
            let pinned = pinned.clone();
            let args = PinTestArgs { run, pinned };
            let state = testing;
            let pin = Continuation::new(cx, verbs::PIN_TEST, &args);
            if let Some(wait) = pin.commit(core, &RunOutcome { run, state })? {
                return Ok(wait);
            }
        }

        let standing = match seen_before(cx, view, &access, &pinned.plan.cases) {
            0 => Standing::FreshConfirmation,
            seen_before => Standing::Measurement { seen_before },
        };
        let purpose = match standing {
            Standing::FreshConfirmation => "fresh confirmation",
            Standing::Measurement { .. } => "measurement",
        };
        let found_by = [
            ("campaign", pinned.campaign.to_hex()),
            ("comparison", key.to_hex()),
            ("plan", assessment::plan_id(&pinned.plan).to_hex()),
            ("purpose", purpose.to_string()),
        ];
        let mut records = Records {
            pack: self,
            cx,
            view,
            core,
            found_by: found_by
                .map(|(name, value)| (name.to_string(), value))
                .into(),
            batch: Batch::new(),
        };
        let parts = body.sets.iter().map(|id| record_key(RecordId(*id)));
        let parts: Vec<RowKey> = parts.collect();
        let read = read(cx, core, &laid).and_then(|read| {
            let (found, score) = found(&laid, &body, &read, standing)?;
            Ok((read, found, score))
        });
        let mut log = before.map_or_else(Vec::new, |test| test.log);
        let mut beside = Batch::new();
        let (outcome, state) = match read {
            Ok((read, mut found, score)) => {
                log.extend(keep(&mut records, &mut found, &laid, &read, &parts)?);
                let at = beside_run(run, b"score");
                let draft = Draft::in_form(at, kinds::SCORE, row.place, &score);
                beside = beside.put(draft.expect("a score encodes"));
                let better = score.passed;
                let state = match laid.overlaps {
                    true => RunState::Overlap,
                    false => RunState::Scored { better },
                };
                (TestOutcome::Scored(Box::new(found)), state)
            }
            Err((why, said)) => {
                let word = why.word();
                let named = [("log", "failure".to_string())];
                log.push(records.put(named, said.join("\n"), parts)?);
                (TestOutcome::Failed(why), RunState::TestFailed { word })
            }
        };
        let test = TestRow {
            pinned: laid.pinned,
            at: cx.at,
            outcome,
            log,
        };
        let beside = beside.put(draft_of(run, key, row.place, &test));
        let body = RunRow {
            state: state.clone(),
            ..body
        };
        let batch = records.batch.and(beside);
        let batch = batch.and(self.put_run(&row, run, &body));
        done(&RunOutcome { run, state }, batch)
    }

    /// `train.pin_test`: commits what a test is made of, and `Testing`, in an act of its own, before anything is scored.
    /// Reached from a body.
    pub(super) fn pin_test(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: PinTestArgs,
    ) -> Result<Answer, Refusal> {
        if !core.called_by_a_body() {
            return refuse(
                words::NO_SUCH_ENTRY,
                "train.pin_test is reached from train.test alone",
            );
        }
        let auth = Continuation::new(cx, verbs::PIN_TEST, &args);
        let auth = auth.consume(cx, core, &[verbs::TEST])?;
        let PinTestArgs { run, pinned } = args;
        let (row, body) = match auth {
            ContinuationAuth::Synchronous => Self::run_at(cx, view, run)?,
            ContinuationAuth::ResumedHeld => RunAccess::new(cx, core).row(view, run)?,
        };
        if result_of(cx, &row, &body)? != pinned.candidate {
            return refuse(
                words::NOT_THIS_RESULT,
                "the run holds another result than the one the test was laid out for",
            );
        }
        let key = assessment::comparison(run, &pinned);
        let before = tested(view, run, key);
        if before.as_ref().is_some_and(is_scored) {
            return refuse(words::WRONG_STATE, "this comparison is scored already");
        }
        // The same comparison that failed before begins again, and keeps what was said of it then.
        let test = TestRow {
            pinned,
            at: cx.at,
            outcome: TestOutcome::Pending,
            log: before.map_or_else(Vec::new, |test| test.log),
        };
        let state = RunState::Testing { order: key };
        let body = RunRow {
            state: state.clone(),
            ..body
        };
        let batch = Batch::new().put(draft_of(run, key, row.place, &test));
        let batch = batch.and(self.put_run(&row, run, &body));
        done(&RunOutcome { run, state }, batch)
    }

    /// Takes away the records of tests that still stand: not for an inner act, which is given no sealed record. It goes
    /// first in its act's batch: the Gate looks up each step of a delete from the start of the batch.
    pub(super) fn forget(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        records: Vec<RowKey>,
    ) -> Result<Batch, Refusal> {
        let memory = core.memory();
        let by = WriteContext {
            writer: writer(cx, memory),
            at: cx.at,
        };
        let stands = |key: &RowKey| memory.read_row(view, key).is_some();
        let mut standing = records.into_iter().filter(stands);
        standing.try_fold(Batch::new(), |batch, key| {
            Ok(batch.and(memory.delete_own_kind(view, &by, &key)?))
        })
    }
}

/// How many of these cases a test had scored before, of any run that the act is shown at its place.
fn seen_before(cx: &ActContext, view: &dyn View, access: &RunAccess<'_>, cases: &[CasePin]) -> u32 {
    let shown = |(key, row): (Vec<u8>, Row)| {
        let at_the_place = row.kind == kinds::RUN && row.place.is_inside(&cx.place);
        let body = row.read_in_form::<RunRow>().ok().filter(|_| at_the_place)?;
        access.sees(&body).then(|| Id::from_stored(&key))?
    };
    let runs = view.scan(&kinds::TABLE_RUN, &[]).into_iter();
    let tests = runs
        .filter_map(shown)
        .flat_map(|run| tests_beside(view, run));
    let scored = tests.filter(|seen| is_scored(&seen.test));
    let cases_of = |seen: TestSeen| seen.test.pinned.plan.cases;
    let seen: BTreeSet<Id> = scored
        .flat_map(cases_of)
        .map(|case| case.occurrence)
        .collect();
    let again = cases.iter().filter(|case| seen.contains(&case.occurrence));
    again.count() as u32
}
