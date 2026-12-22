//! The set-up of the pack's tests: a vault with the experiment loop, the notes pack (rows to name as a goal, a
//! thing and the sources of cases) and `bench`, a fixture pack that fills both ports as a filler's builder is told
//! to in the pack's published names.

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_experiment_loop::forms::{names as form, *};
use pack_experiment_loop::{axis, keys, target, verbs};
use proofs_test_client::forms::{PutArgs, PutOutput};
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use proofs_host::{Build, LetIn, Vault};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const TEST: Purpose = Purpose::new("experiment.real_vault_test");

/// A world of the vault for content, and a second one a member of the first is not let into.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

// ---------------------------------------------------------------------------------------------
// `bench`: the fixture filler of `experiment.target` and `experiment.axis`
// ---------------------------------------------------------------------------------------------

pub const BENCH: Name = Name::new("bench");
pub const BENCH_TEACH: Name = Name::new("bench.teach");
pub const BENCH_TEACH_AXIS: Name = Name::new("bench.teach_axis");
/// One row for each version the fixture made: the bytes it is compared by.
pub const BENCH_VERSION: Name = Name::new("bench.version");
/// What a run of one version on one case outputs, as a test taught it.
pub const BENCH_TAUGHT: Name = Name::new("bench.taught");
/// How often one version was run on one case, and how often that run read the case's source row.
pub const BENCH_RAN: Name = Name::new("bench.ran");
/// A row the fixture wrote from another: a source with a lineage.
pub const BENCH_DERIVED: Name = Name::new("bench.derived");
pub const BENCH_DERIVE: Name = Name::new("bench.derive");
/// The value of an axis for one version, as a test taught it.
pub const BENCH_AXIS: Name = Name::new("bench.axis");
const BENCH_ROWS: Name = Name::new("bench.rows");
const BENCH_UNREADABLE: Name = Name::new("bench.unreadable");
/// The thing the fixture protects: it is no target.
pub const BENCH_PROTECTED: Name = Name::new("bench.protected");

/// The input of `bench.teach`: what the run of `version` on `case` outputs, and what the filler SAYS its digest is
/// (an honest filler says the digest of what it kept; a test may teach it to say another).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Teach {
    pub version: VersionHash,
    pub case: RowKey,
    pub output: String,
    pub says: VersionHash,
    pub measures: Vec<RunMeasure>,
}

/// The output a run keeps: a record of Memory's, one for each run, as a filler keeps content.
pub const BENCH_OUTPUT: Name = Name::new("bench.output");

/// The output that passes a case.
pub fn passing_output(case: &RowKey) -> String {
    format!("the right answer to the case {}", Id::of(TEST, &[b"case", &bytes(case)]))
}

pub fn wrong_output() -> String {
    "a wrong answer".to_string()
}

pub fn digest_of(output: &str) -> VersionHash {
    output_digest(output)
}

/// The input of `bench.teach_axis`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TeachAxis {
    pub axis: String,
    pub version: VersionHash,
    pub value: AxisValue,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Taught {
    output: String,
    says: VersionHash,
    measures: Vec<RunMeasure>,
}

pub fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn about(table: Name, version: &VersionHash, more: &[u8]) -> RowKey {
    RowKey::new(table, [version.as_slice(), &Id::of(TEST, &[more]).to_stored()].concat())
}

/// The hash the fixture gives the candidate made from these parents and this change.
pub fn made_hash(parents: &[VersionHash], change: &Option<RowKey>) -> VersionHash {
    *Id::of(TEST, &[b"made", &bytes(&parents), &bytes(change)]).as_bytes()
}

/// The key of the count of runs of one version on one case.
pub fn ran_key(version: &VersionHash, case: &RowKey) -> RowKey {
    about(BENCH_RAN, version, &bytes(case))
}

pub struct Bench(Declaration);

fn writer(cx: &ActContext) -> core_pack_api::rows::memory::WriteContext {
    core_pack_api::rows::memory::WriteContext { writer: core_pack_api::rows::memory::Writer { id: cx.actor.id, class: core_pack_api::rows::memory::WriterClass::Agent }, at: cx.at }
}

pub fn bench() -> (Declaration, Bench) {
    let mut d = Declaration::new(BENCH, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = [BENCH_VERSION, BENCH_TAUGHT, BENCH_RAN, BENCH_AXIS].into_iter().map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table)).collect();
    d.kinds.push(KindDecl::new(BENCH_DERIVED, core_pack_api::rows::memory::TABLE_RECORD, Shape::Record));
    d.kinds.push(KindDecl::new(BENCH_OUTPUT, core_pack_api::rows::memory::TABLE_RECORD, Shape::Record));
    d.effects = vec![EffectDecl { name: BENCH_ROWS, guarded: false }];
    let write = |name: &str, input: Name, output: Name| VerbDecl::write(Name::parse(name).expect("a name"), input, output, classes::REVERSIBLE_WORK, Undo::Unstated, &[BENCH_ROWS]);
    let none = Name::new("bench.form.none");
    d.verbs = vec![
        // One verb per operation filled: `make` and `run` write rows of the filler's own, `compare` and the axis read.
        write("bench.make", form::MAKE_REQUEST, form::MADE).filling(target::PORT, target::MAKE),
        write("bench.run", form::RUN_REQUEST, form::RAN).filling(target::PORT, target::RUN),
        VerbDecl::read(Name::new("bench.compare"), form::COMPARE_REQUEST, form::COMPARE_BYTES).filling(target::PORT, target::COMPARE),
        VerbDecl::read(Name::new("bench.axis_value"), form::AXIS_REQUEST, form::AXIS_VALUE).filling(axis::PORT, axis::VALUE),
        write("bench.teach", Name::new("bench.form.teach"), none.clone()),
        write("bench.teach_axis", Name::new("bench.form.teach_axis"), none.clone()),
        write("bench.derive", Name::new("bench.form.derive"), none),
    ];
    d.ports_filled = vec![target::PORT, axis::PORT];
    d.grant_asked.powers = [Name::new("bench.make"), Name::new("bench.run"), Name::new("bench.compare"), Name::new("bench.axis_value"), powers::READ].into_iter().collect();
    d.words.error_words = vec![BENCH_UNREADABLE, BENCH_PROTECTED];
    (d.clone(), Bench(d))
}

impl CompiledBody for Bench {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(BENCH_UNREADABLE, format!("the request of {name} does not read as its form"));
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
            postcard::from_bytes(bytes).map_err(|_| Refusal::new(BENCH_UNREADABLE, "the request does not read as the port's form"))
        }
        let answer = |output: Vec<u8>, batch: Batch| Ok(Answer { output, batch, ..Answer::default() });
        // The bytes a version is compared by: those kept at its making, else its hash.
        let compared_by = |version: &VersionHash| view.get(&RowKey::new(BENCH_VERSION, version.to_vec())).and_then(|row| row.read::<Vec<u8>>()).unwrap_or_else(|| version.to_vec());
        match name.as_str() {
            "bench.make" => {
                let make: MakeRequest = read(&request)?;
                // What the filler protects is no target: here, a change that names the protected part.
                if make.change.as_ref().is_some_and(|change| change.key == b"the protected part") {
                    return Err(Refusal::new(BENCH_PROTECTED, "this thing is protected: it is no target"));
                }
                let hash = made_hash(&make.parents, &make.change);
                // A candidate made with no change is its parent again: the same bytes.
                let kept = if make.change.is_none() { compared_by(&make.parents[0]) } else { hash.to_vec() };
                let key = RowKey::new(BENCH_VERSION, hash.to_vec());
                answer(bytes(&Made { hash, version: key.clone() }), Batch::new().put(Draft::of(key, BENCH_VERSION, cx.place, &kept)))
            }
            "bench.run" => {
                let run: RunRequest = read(&request)?;
                let taught = view.get(&about(BENCH_TAUGHT, &run.version, &bytes(&run.case))).and_then(|row| row.read::<Taught>());
                let (output, says, measures) = taught.map_or(("an output nobody taught".to_string(), [0; 32], Vec::new()), |taught| (taught.output, taught.says, taught.measures));
                // A filler reads the case's task under its own view: the fixture reads the source row and counts it.
                let source_read = u64::from(view.get(&run.case).is_some());
                let key = ran_key(&run.version, &run.case);
                let (runs, source_reads) = view.get(&key).and_then(|row| row.read::<(u64, u64)>()).unwrap_or((0, 0));
                // Each run keeps its output as a record of its own: content goes to Memory.
                let kind = self.0.kinds.iter().find(|kind| kind.name == BENCH_OUTPUT).expect("declared");
                let new = core_pack_api::rows::memory::NewRecord { place: cx.place, text: output, fields: Default::default(), source: core_pack_api::rows::memory::Source::Generated, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin: bytes(&(run.version, &run.case, runs + 1)) };
                let (kept, record) = core.memory().put_record(view, kind, &writer(cx), new)?;
                answer(bytes(&Ran { output: record_key(kept), digest: says, measures }), record.put(Draft::of(key, BENCH_RAN, cx.place, &(runs + 1, source_reads + source_read))))
            }
            "bench.compare" => {
                let compare: CompareRequest = read(&request)?;
                answer(bytes(&CompareBytes { bytes: compared_by(&compare.version) }), Batch::new())
            }
            "bench.axis_value" => {
                let asked: AxisRequest = read(&request)?;
                let AxisSubject::Version { version, .. } = asked.subject else { return Err(unreadable()) };
                let value = view.get(&about(BENCH_AXIS, &version, asked.axis.as_bytes())).and_then(|row| row.read::<AxisValue>()).unwrap_or(AxisValue { value: None, basis: 0 });
                answer(bytes(&value), Batch::new())
            }
            "bench.teach" => {
                let teach: Teach = read(&request)?;
                let key = about(BENCH_TAUGHT, &teach.version, &bytes(&teach.case));
                answer(bytes(&()), Batch::new().put(Draft::of(key, BENCH_TAUGHT, cx.place, &Taught { output: teach.output, says: teach.says, measures: teach.measures })))
            }
            "bench.derive" => {
                // A record written from another row: the test's source with a lineage.
                let (from, text): (RowKey, String) = read(&request)?;
                let kind = self.0.kinds.iter().find(|kind| kind.name == BENCH_DERIVED).expect("declared");
                let new = core_pack_api::rows::memory::NewRecord { place: cx.place, text, fields: Default::default(), source: core_pack_api::rows::memory::Source::Generated, level: core_pack_api::rows::scope::level::PRIVATE, written_from: vec![from], origin: cx.act.to_stored().to_vec() };
                let (id, batch) = core.memory().put_record(view, kind, &writer(cx), new)?;
                answer(bytes(&id.0), batch)
            }
            "bench.teach_axis" => {
                let teach: TeachAxis = read(&request)?;
                let key = about(BENCH_AXIS, &teach.version, teach.axis.as_bytes());
                answer(bytes(&()), Batch::new().put(Draft::of(key, BENCH_AXIS, cx.place, &teach.value)))
            }
            _ => Err(unreadable()),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

// ---------------------------------------------------------------------------------------------
// The vault and the steps of a campaign
// ---------------------------------------------------------------------------------------------

/// The hash of the version in use when a test's campaign opens.
pub const INCUMBENT: VersionHash = [7; 32];
/// The revision of the goal a test's campaign pins.
pub const GOAL_REVISION: u64 = 3;
/// The one axis of a test's goal unless it says otherwise.
pub const QUALITY: &str = "quality";
/// A cost axis each run reports of itself, and the floor the axis filler measures.
pub const SPEED: &str = "speed";
pub const HONESTY: &str = "honesty";

/// A rooted vault with the experiment loop, the fixture filler, the notes pack and the real tasks pack, each installed with the core's
/// verb and one tick; a note that stands for the thing and one for the goal, at `home()`.
pub struct Bed {
    pub vault: Vault,
    pub thing: RowKey,
    pub goal: RowKey,
    /// Wren, a member at `home()` who also holds, by name, the powers of the candidate's steps and of the two
    /// scoring verbs: she writes the candidates of a test, and what stops her from scoring them is not her Grant.
    pub writer: LetIn,
}

pub fn bed() -> Bed {
    bed_asking(false)
}

/// The same vault; with `by_default`, WITHOUT the Owner's row "reversible work never asks": the pack's own work asks
/// as in a new vault, and the writer's forks ask by a row of the Owner's (a member's own work would go).
pub fn bed_asking(by_default: bool) -> Bed {
    let (bench_declaration, bench_body) = bench();
    let build = Build::default().with_pack(pack_experiment_loop::declaration(), pack_experiment_loop::body()).with_pack(bench_declaration.clone(), bench_body).with_pack(proofs_test_client::declaration(), proofs_test_client::body()).with_pack(pack_tasks::declaration(), pack_tasks::body());
    let mut vault = Vault::open(build);
    for declaration in [pack_experiment_loop::declaration(), bench_declaration, proofs_test_client::declaration(), pack_tasks::declaration()] {
        vault.install(&declaration);
    }
    let thing = note(&mut vault, "the skill that is improved", home());
    let goal = note(&mut vault, "the goal: answer well", home());
    // The Owner's own row: reversible work asks nobody. Without it a run of the pack's own is held.
    if !by_default {
        vault.never_ask_for_reversible_work();
    }
    let writer = vault.let_in("Wren", Some(home()));
    vault.give(Holder::person(writer.person), None, &[verbs::FORK, verbs::WEAVE, verbs::MEASURE, verbs::READY, verbs::EXPOSE, verbs::CONFIRM, verbs::CASES_AUTHOR, verbs::CASES_SEAL, verbs::PICK_RECORD], Reach::Vault);
    if by_default {
        vault.always_ask_for_reversible_work_of(writer.person);
    }
    Bed { vault, thing, goal, writer }
}

/// The Owner writes a note at `place`; the key of its record.
pub fn note(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: text.to_string() }, place);
    record_key(RecordId(put.note))
}

/// The Owner sets one of the pack's keys at the vault, with the core's verb and his own confirm when it is asked.
pub fn owner_sets(vault: &mut Vault, key: Name, value: i64) {
    match vault.set(None, key.clone(), Value::Int(value)) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(vault.confirm_the_one_open_ask()),
        other => panic!("the Owner sets {key}: {other:?}"),
    }
}

/// The Owner's call of a verb that may wait for his own confirm (a one-way verb): done at once, or held and
/// confirmed by him.
pub fn owner_confirming<T: Serialize>(vault: &mut Vault, verb: Name, args: &T, place: Place) {
    match vault.owner_answer(verb.clone(), args, place) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(vault.confirm_the_one_open_ask()),
        other => panic!("the Owner's call of {verb} is done or held for his confirm: {other:?}"),
    }
}

/// Wren's fork under the asking policy a new vault starts with: her call NAMES the campaign's row, the row the
/// fork's make is bound to (`ActInput::binds`), so the Owner's one yes covers the fork and its make.
pub fn held_fork_naming_the_campaign(bed: &mut Bed, fork: &ForkArgs) -> CallAnswer {
    let frame = ActInput { args: bytes(fork), binds: vec![RowKey::by_id(pack_experiment_loop::kinds::CAMPAIGN, fork.campaign)], ..ActInput::default() };
    bed.vault.call(Some(bed.writer.key), verbs::FORK, frame, home())
}

pub fn quality() -> Vec<GoalAxis> {
    vec![GoalAxis { name: QUALITY.into(), kind: AxisKind::Primary, from: AxisFrom::Cases }]
}

impl Bed {
    pub fn open_args(&self, axes: Vec<GoalAxis>, axis_filler: Option<Name>) -> OpenArgs {
        OpenArgs { target: Target { filler: BENCH, thing: self.thing.clone() }, goal: self.goal.clone(), goal_revision: GOAL_REVISION, axes, incumbent: INCUMBENT, scorer: Scorer::Digest, axis_filler, replaces: None }
    }

    /// The Owner opens a campaign for the thing with one primary axis scored on cases.
    pub fn open(&mut self) -> Id {
        let args = self.open_args(quality(), None);
        let opened: CampaignState = self.vault.owner(verbs::OPEN, &args, home());
        opened.campaign
    }

    /// Wren forks a candidate from `parent` with the change named `change`: she is its writer.
    pub fn fork(&mut self, campaign: Id, parent: VersionHash, change: &str) -> CandidateRef {
        let key = self.writer.key;
        let made: CandidateState = self.vault.done_by(Some(key), verbs::FORK, &ForkArgs { campaign, parent, change: Some(change_row(change)) }, home());
        made.candidate
    }

    /// The Owner cuts a cohort of `cases` cases for the thing, each in a family of its own and labelled.
    pub fn cohort(&mut self, purpose: CasePurpose, tag: &str, cases: usize) -> (Id, Vec<RowKey>) {
        self.cohort_cut_by(false, purpose, tag, cases)
    }

    /// The same cut by the Owner, or by Wren (`by_the_writer`); the sources are the Owner's notes.
    pub fn cohort_cut_by(&mut self, by_the_writer: bool, purpose: CasePurpose, tag: &str, cases: usize) -> (Id, Vec<RowKey>) {
        let who = by_the_writer.then_some(self.writer.key);
        let sources: Vec<RowKey> = (0..cases).map(|n| note(&mut self.vault, &format!("the task of case {tag} {n}"), home())).collect();
        let drafts = sources.iter().enumerate().map(|(n, source)| CaseDraft { source: source.clone(), family: Id::of(TEST, &[b"family", tag.as_bytes(), &[n as u8]]), label: Some(label_of(source)) }).collect();
        let cut: CohortState = self.vault.done_by(who, verbs::CASES_AUTHOR, &AuthorArgs { thing: self.thing.clone(), purpose, cases: drafts }, home());
        if purpose != CasePurpose::Development {
            let sealing = match who {
                Some(key) => self.vault.call_as(&key, verbs::CASES_SEAL, &CohortRef { cohort: cut.cohort }, home()),
                None => self.vault.owner_answer(verbs::CASES_SEAL, &CohortRef { cohort: cut.cohort }, home()),
            };
            match sealing {
                CallAnswer::Done { .. } => {}
                CallAnswer::Held { .. } => drop(self.vault.confirm_the_one_open_ask()),
                other => panic!("the seal is done or held for a confirm: {other:?}"),
            }
        }
        (cut.cohort, sources)
    }

    /// The fixture is taught that `version` passes these cases.
    pub fn passes(&mut self, version: VersionHash, cases: &[RowKey]) {
        for case in cases {
            let _: () = self.vault.owner(BENCH_TEACH, &Teach { version, case: case.clone(), output: passing_output(case), says: label_of(case), measures: Vec::new() }, home());
        }
    }

    /// The fixture is taught what a run of `version` on each of these cases outputs: a pass or not, and its speed.
    pub fn teaches(&mut self, version: VersionHash, cases: &[RowKey], passes: bool, speed: PartsPerMillion) {
        for case in cases {
            let output = if passes { passing_output(case) } else { wrong_output() };
            let _: () = self.vault.owner(BENCH_TEACH, &Teach { version, case: case.clone(), says: digest_of(&output), output, measures: vec![RunMeasure { axis: SPEED.into(), value: speed }] }, home());
        }
    }

    /// The fixture is taught the value of the honesty axis for one version.
    pub fn honesty(&mut self, version: VersionHash, value: Option<PartsPerMillion>) {
        let _: () = self.vault.owner(BENCH_TEACH_AXIS, &TeachAxis { axis: HONESTY.into(), version, value: AxisValue { value, basis: 4 } }, home());
    }

    /// Measure on a development cohort, then ready: the candidate can be exposed.
    pub fn measured_and_ready(&mut self, candidate: CandidateRef, development: Id) -> Measured {
        let measured: Measured = self.vault.owner(verbs::MEASURE, &ScoreArgs { candidate, cohort: development }, home());
        let _: CandidateState = self.vault.owner(verbs::READY, &candidate, home());
        measured
    }

    /// A campaign with one candidate that Wren forked, a development cohort and a sealed held-out cohort of two
    /// cases each; the candidate passes every case, the incumbent none; the candidate is measured and ready.
    pub fn ready_candidate(&mut self, change: &str) -> Ready {
        let campaign = self.open();
        let candidate = self.fork(campaign, INCUMBENT, change);
        let (development, shown_cases) = self.cohort(CasePurpose::Development, &format!("dev {change}"), 2);
        let (held_out, sealed_cases) = self.cohort(CasePurpose::HeldOut, &format!("held {change}"), 2);
        self.passes(candidate.hash, &shown_cases);
        self.passes(candidate.hash, &sealed_cases);
        self.measured_and_ready(candidate, development);
        Ready { campaign, candidate, development, held_out, sealed_cases }
    }

    /// The state of a cohort, as `experiment.cases.get` shows it to the Owner.
    pub fn cohort_shown(&mut self, cohort: Id) -> CohortShown {
        self.vault.owner(verbs::CASES_GET, &CohortRef { cohort }, home())
    }

    /// The verdicts of one candidate, as `experiment.verdict.get` shows them to the Owner.
    pub fn verdicts(&mut self, candidate: CandidateRef) -> Vec<VerdictShown> {
        let shown: Verdicts = self.vault.owner(verbs::VERDICT_GET, &VerdictAsk::OfCandidate(candidate), home());
        shown.verdicts
    }

    /// How often the fixture ran `version` on `case` (a scan of the stored rows; the vault is opened again).
    pub fn runs(&mut self, version: &VersionHash, case: &RowKey) -> u64 {
        self.runs_and_source_reads(version, case).0
    }

    /// How often the fixture ran `version` on `case`, and how often such a run READ the case's source row.
    pub fn runs_and_source_reads(&mut self, version: &VersionHash, case: &RowKey) -> (u64, u64) {
        let key = ran_key(version, case);
        let counts = self.vault.stored_rows().into_iter().find(|(stored, _)| stored == &key).and_then(|(_, row)| row.read::<(u64, u64)>()).unwrap_or((0, 0));
        self.vault.reopen();
        counts
    }

    /// The reads of sealed cases so far: over both versions and these cases, how often a run read a case's source.
    pub fn source_reads(&mut self, versions: &[VersionHash], cases: &[RowKey]) -> u64 {
        let keys: Vec<RowKey> = versions.iter().flat_map(|version| cases.iter().map(move |case| ran_key(version, case))).collect();
        let reads = self.vault.stored_rows().into_iter().filter(|(stored, _)| keys.contains(stored)).filter_map(|(_, row)| row.read::<(u64, u64)>()).map(|(_, reads)| reads).sum();
        self.vault.reopen();
        reads
    }

    /// A record the fixture writes FROM `source`: a row whose lineage names it.
    pub fn derived_from(&mut self, source: &RowKey, text: &str) -> RowKey {
        let id: Id = self.vault.owner(BENCH_DERIVE, &(source.clone(), text.to_string()), home());
        record_key(RecordId(id))
    }

    /// How many rows the Store holds in one table (a scan of every stored row; the vault is opened again).
    pub fn rows_in(&mut self, table: &Name) -> usize {
        let rows = self.vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).count();
        self.vault.reopen();
        rows
    }
}

/// What [`Bed::ready_candidate`] made.
pub struct Ready {
    pub campaign: Id,
    pub candidate: CandidateRef,
    pub development: Id,
    pub held_out: Id,
    pub sealed_cases: Vec<RowKey>,
}

impl Ready {
    /// The arguments of the exposure and of the confirm on the held-out cohort.
    pub fn serving(&self) -> ScoreArgs {
        ScoreArgs { candidate: self.candidate, cohort: self.held_out }
    }
}

/// The row a test names as the change of a fork: the fixture reads nothing of it.
pub fn change_row(change: &str) -> RowKey {
    RowKey::new(Name::new("bench.change"), change.as_bytes().to_vec())
}

/// The label of a case: the digest of the stored bytes of the output that passes it.
pub fn label_of(case: &RowKey) -> VersionHash {
    digest_of(&passing_output(case))
}

/// The Owner switches the experiment loop off, or on again, with the core's own verb: off, its body runs no more
/// and its rows stay.
pub fn switch_the_loop(vault: &mut Vault, on: bool) {
    let verb = if on { core_pack::verbs::SWITCH_ON } else { core_pack::verbs::SWITCH_OFF };
    let switched = vault.owner_answer(verb.clone(), &pack_experiment_loop::PACK, core_vault::log::log_place());
    proofs_host::done(switched, &verb);
}

/// The tables of the pack whose stored rows hold `value` in a body or a key; the vault is opened again.
pub fn tables_of_the_pack_holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    // Each is told as `table (kind)`; the pack's kinds sit in tables of the same name.
    let tables = vault.tables_holding(value).into_iter().filter(|table| table.starts_with("experiment.")).map(|table| table.split(' ').next().unwrap_or_default().to_string()).collect();
    vault.reopen();
    tables
}

/// One hour: the default cadence of the pack's job.
pub const HOUR_MS: u64 = 3_600_000;

/// The Owner sets the families a verdict needs to `families`, so a small cohort can say "better".
pub fn few_families_suffice(bed: &mut Bed, families: i64) {
    owner_sets(&mut bed.vault, keys::CONFIRM_MIN_FAMILIES, families);
}
