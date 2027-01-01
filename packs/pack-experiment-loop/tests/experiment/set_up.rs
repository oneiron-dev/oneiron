//! The target stores real Memory records. The loop still has to read their text under the scoring act.
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    NewRecord, RecordId, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin,
    Undo, VerbDecl, Version,
};
use pack_experiment_loop::forms::{names as form, *};
use pack_experiment_loop::{keys, target, verbs};
use proofs_host::{Build, LetIn, Vault, decode, models::encode};
use proofs_test_client::forms::{PutArgs, PutOutput};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("experiment.real_vault_test");
pub const BENCH: Name = Name::new("bench");
pub const BENCH_RUN: Name = Name::new("bench.run");
const TEACH: Name = Name::new("bench.teach");
const TAUGHT: Name = Name::new("bench.taught");
const VERSION: Name = Name::new("bench.version");
const RAN: Name = Name::new("bench.ran");
const OUTPUT: Name = Name::new("bench.output");
pub const INCUMBENT: VersionHash = [7; 32];
pub const QUALITY: &str = "quality";
pub const SPEED: &str = "speed";
pub const HOUR_MS: u64 = 3_600_000;

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

pub fn passing_output(case: &RowKey) -> String {
    format!("the right answer to the case {}", Id::of(TEST, &[b"case", &encode(case)]))
}

pub fn label_of(case: &RowKey) -> VersionHash {
    output_digest(&passing_output(case))
}

#[derive(Serialize, Deserialize)]
pub enum Output {
    Stored(RowKey),
    Write { text: String, measures: Vec<RunMeasure> },
}

fn key(table: Name, version: VersionHash, case: &RowKey) -> RowKey {
    RowKey::new(table, encode(&(version, case)))
}

pub struct Bench(pub Declaration);

pub fn bench() -> Declaration {
    let mut d = Declaration::new(BENCH, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = [VERSION, TAUGHT, RAN].map(|k| KindDecl::new(k.clone(), k, Shape::Table)).into();
    d.kinds.push(KindDecl::new(OUTPUT, TABLE_RECORD, Shape::Record));
    let rows = Name::new("bench.rows");
    d.effects.push(EffectDecl { name: rows.clone(), guarded: false });
    let write = |name, input, output| {
        VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, Undo::Unstated, std::slice::from_ref(&rows))
    };
    let make = Name::new("bench.make");
    let compare = Name::new("bench.compare");
    let none = Name::new("bench.form.none");
    d.verbs = vec![
        write(make.clone(), form::MAKE_REQUEST, form::MADE).filling(target::PORT, target::MAKE),
        write(BENCH_RUN, form::RUN_REQUEST, form::RAN).filling(target::PORT, target::RUN),
        VerbDecl::read(compare.clone(), form::COMPARE_REQUEST, form::COMPARE_BYTES).filling(target::PORT, target::COMPARE),
        write(TEACH, Name::new("bench.form.teach"), none.clone()),
        write(Name::new("bench.derive"), Name::new("bench.form.derive"), none),
    ];
    d.ports_filled = vec![target::PORT];
    d.grant_asked.powers = [make, BENCH_RUN, compare, powers::READ].into_iter().collect();
    d
}

impl CompiledBody for Bench {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let answer = |output, batch| Ok(Answer { output, batch, ..Answer::default() });
        let put = |draft| Batch::new().put(draft);
        let record = |text, written_from, origin| {
            let kind = self.0.kinds.iter().find(|k| k.name == OUTPUT).unwrap();
            let writer = Writer { id: cx.actor.id, class: WriterClass::Agent };
            let new = NewRecord {
                place: cx.place,
                text,
                fields: Default::default(),
                source: Source::Generated,
                level: level::PRIVATE,
                written_from,
                origin,
                occurred: None,
            };
            core.memory().put_record(view, kind, &WriteContext { writer, at: cx.at }, new)
        };
        let comparison = |hash: VersionHash| {
            view.get(&RowKey::new(VERSION, hash.to_vec())).map_or_else(|| hash.to_vec(), |r| r.read().unwrap())
        };
        match name.as_str() {
            "bench.make" => {
                let MakeRequest { parents, change, .. } = decode(&args);
                let hash = *Id::of(TEST, &[b"made", &encode(&parents), &encode(&change)]).as_bytes();
                let kept = if change.is_none() { comparison(parents[0]) } else { hash.to_vec() };
                let version = RowKey::new(VERSION, hash.to_vec());
                let batch = put(Draft::of(version.clone(), VERSION, cx.place, &kept));
                answer(encode(&Made { hash, version }), batch)
            }
            "bench.compare" => {
                let CompareRequest { version, .. } = decode(&args);
                answer(encode(&CompareBytes { bytes: comparison(version) }), Batch::new())
            }
            "bench.teach" => {
                let (version, case, output): (VersionHash, RowKey, Output) = decode(&args);
                let row = Draft::of(key(TAUGHT, version, &case), TAUGHT, cx.place, &output);
                answer(encode(&()), put(row))
            }
            "bench.derive" => {
                let (from, text): (RowKey, String) = decode(&args);
                let (id, batch) = record(text, vec![from], cx.act.to_stored().to_vec())?;
                answer(encode(&id.0), batch)
            }
            "bench.run" => {
                let RunRequest { version, case, .. } = decode(&args);
                let taught = view.get(&key(TAUGHT, version, &case)).map(|row| row.read::<Output>().unwrap());
                let (text, digest, measures) = match taught {
                    Some(Output::Stored(output)) => {
                        let ran = Ran { output, digest: [0; 32], measures: vec![] };
                        return answer(encode(&ran), Batch::new());
                    }
                    Some(Output::Write { text, measures }) => {
                        let digest = output_digest(&text);
                        (text, digest, measures)
                    }
                    None => ("an output nobody taught".into(), [0; 32], vec![]),
                };
                let read = u64::from(view.get(&case).is_some());
                let ran = key(RAN, version, &case);
                let (runs, reads): (u64, u64) = view.get(&ran).map_or((0, 0), |r| r.read().unwrap());
                let (id, batch) = record(text, vec![], encode(&(version, case, runs + 1)))?;
                let counts = Draft::of(ran, RAN, cx.place, &(runs + 1, reads + read));
                answer(encode(&Ran { output: record_key(id), digest, measures }), batch.put(counts))
            }
            _ => unreachable!("unexpected target call {name}"),
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!("bench has no hooks")
    }
}

pub struct Bed {
    pub vault: Vault,
    pub thing: RowKey,
    pub goal: RowKey,
    pub writer: LetIn,
}

pub fn bed() -> Bed {
    bed_with_loop(pack_experiment_loop::body())
}

pub fn bed_with_loop(body: impl CompiledBody + Send + Sync + 'static) -> Bed {
    let d = bench();
    bed_with(Build::default().with_pack(pack_experiment_loop::declaration(), body).with_pack(d.clone(), Bench(d)))
}

pub fn bed_with(target: Build) -> Bed {
    let build = target
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    let declarations = build.compiled.clone();
    let mut vault = Vault::open(build);
    for declaration in declarations {
        vault.install(&declaration);
    }
    vault.never_ask_for_reversible_work();
    let thing = note(&mut vault, "the skill that is improved", home());
    let goal = note(&mut vault, "the goal: answer well", home());
    let writer = vault.let_in("Wren", Some(home()));
    // Include scoring powers: a writer's refusal must survive a sufficient Grant.
    let powers = [
        verbs::FORK,
        verbs::WEAVE,
        verbs::MEASURE,
        verbs::READY,
        verbs::EXPOSE,
        verbs::CONFIRM,
        verbs::CASES_AUTHOR,
        verbs::CASES_SEAL,
        verbs::PICK_RECORD,
    ];
    vault.give(Holder::person(writer.person), None, &powers, Reach::Vault);
    Bed { vault, thing, goal, writer }
}

pub fn note(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: text.into() }, place);
    record_key(RecordId(put.note))
}

// A task changes under a stable key when the caller writes the same origin.
pub fn write_goal(vault: &mut Vault, label: &str) -> RowKey {
    let goal = PutEntityInput {
        kind: pack_tasks::kinds::TASK,
        origin: b"campaign goal".to_vec(),
        label: label.into(),
        fields: Default::default(),
        level: level::PRIVATE,
        written_from: Vec::new(),
    };
    vault.owner_at(PUT_ENTITY, &goal, home())
}

pub fn expose_and_confirm(vault: &mut Vault, args: ScoreArgs) -> Confirmed {
    owner_confirming(vault, verbs::EXPOSE, &args, home());
    vault.owner(verbs::CONFIRM, &args, home())
}

pub fn owner_confirming(vault: &mut Vault, verb: Name, args: &impl Serialize, place: Place) {
    let answer = vault.owner_answer(verb.clone(), args, place);
    vault.done_or_confirmed(answer, &verb);
}

pub fn denied(v: &mut Vault, verb: Name, args: &impl Serialize, word: Name) -> String {
    let refusal = proofs_host::refused(v.owner_answer(verb, args, home()));
    assert_eq!(refusal.word, word, "{refusal}");
    refusal.why
}

pub fn quality() -> Vec<GoalAxis> {
    vec![GoalAxis { name: QUALITY.into(), kind: AxisKind::Primary, from: AxisFrom::Cases }]
}

pub fn change_row(change: &str) -> RowKey {
    RowKey::new(Name::new("bench.change"), change.as_bytes().to_vec())
}

pub fn few_families_suffice(bed: &mut Bed, families: i64) {
    bed.vault.put_setting(keys::CONFIRM_MIN_FAMILIES, Value::Int(families));
}

impl Bed {
    pub fn open_args(&self, axes: Vec<GoalAxis>) -> OpenArgs {
        OpenArgs {
            target: Target { filler: BENCH, thing: self.thing.clone() },
            goal: self.goal.clone(),
            goal_revision: 3,
            axes,
            incumbent: INCUMBENT,
            scorer: Scorer::Digest,
            axis_filler: None,
            replaces: None,
        }
    }

    pub fn open(&mut self) -> Id {
        self.open_with(quality())
    }

    fn open_with(&mut self, axes: Vec<GoalAxis>) -> Id {
        let opened: CampaignState = self.vault.owner(verbs::OPEN, &self.open_args(axes), home());
        opened.campaign
    }

    pub fn open_with_speed(&mut self) -> Id {
        let mut axes = quality();
        axes.push(GoalAxis { name: SPEED.into(), kind: AxisKind::Cost, from: AxisFrom::Run });
        self.open_with(axes)
    }

    pub fn fork(&mut self, campaign: Id, parent: VersionHash, change: &str) -> CandidateRef {
        let args = ForkArgs { campaign, parent, change: Some(change_row(change)) };
        let made: CandidateState = self.vault.done_by(Some(self.writer.key), verbs::FORK, &args, home());
        made.candidate
    }

    pub fn author(&mut self, purpose: CasePurpose, cases: Vec<CaseDraft>) -> CohortState {
        let args = AuthorArgs { thing: self.thing.clone(), purpose, cases };
        self.vault.owner(verbs::CASES_AUTHOR, &args, home())
    }

    pub fn cohort(&mut self, purpose: CasePurpose, tag: &str, cases: usize) -> (Id, Vec<RowKey>) {
        let sources: Vec<_> =
            (0..cases).map(|n| note(&mut self.vault, &format!("the task of case {tag} {n}"), home())).collect();
        let cases = sources
            .iter()
            .enumerate()
            .map(|(n, source)| CaseDraft {
                source: source.clone(),
                family: Id::of(TEST, &[b"family", tag.as_bytes(), &(n as u64).to_le_bytes()]),
                label: Some(label_of(source)),
            })
            .collect();
        let cut = self.author(purpose, cases);
        if purpose != CasePurpose::Development {
            owner_confirming(&mut self.vault, verbs::CASES_SEAL, &CohortRef { cohort: cut.cohort }, home());
        }
        (cut.cohort, sources)
    }

    pub fn teach(&mut self, version: VersionHash, case: &RowKey, output: Output) {
        let _: () = self.vault.owner(TEACH, &(version, case, output), home());
    }

    pub fn teaches(&mut self, version: VersionHash, cases: &[RowKey], passes: bool, speed: Option<PartsPerMillion>) {
        for case in cases {
            let text = if passes { passing_output(case) } else { "a wrong answer".into() };
            let measures = speed.into_iter().map(|value| RunMeasure { axis: SPEED.into(), value }).collect();
            self.teach(version, case, Output::Write { text, measures });
        }
    }

    pub fn passes(&mut self, version: VersionHash, cases: &[RowKey]) {
        self.teaches(version, cases, true, None);
    }

    pub fn measured_and_ready(&mut self, candidate: CandidateRef, cohort: Id) -> Measured {
        let measured: Measured = self.vault.owner(verbs::MEASURE, &ScoreArgs { candidate, cohort }, home());
        let _: CandidateState = self.vault.owner(verbs::READY, &candidate, home());
        measured
    }

    pub fn ready_candidate(&mut self, change: &str) -> Ready {
        let campaign = self.open();
        let candidate = self.fork(campaign, INCUMBENT, change);
        let (development, shown) = self.cohort(CasePurpose::Development, &format!("dev {change}"), 2);
        let (held_out, sealed_cases) = self.cohort(CasePurpose::HeldOut, &format!("held {change}"), 2);
        self.passes(candidate.hash, &shown);
        self.passes(candidate.hash, &sealed_cases);
        self.measured_and_ready(candidate, development);
        Ready { campaign, candidate, development, held_out, sealed_cases }
    }

    pub fn cohort_shown(&mut self, cohort: Id) -> CohortShown {
        self.vault.owner(verbs::CASES_GET, &CohortRef { cohort }, home())
    }

    pub fn verdicts(&mut self, candidate: CandidateRef) -> Vec<VerdictShown> {
        let shown: Verdicts = self.vault.owner(verbs::VERDICT_GET, &VerdictAsk::OfCandidate(candidate), home());
        shown.verdicts
    }

    pub fn paired_cases(&mut self, candidate: CandidateRef, cases: &[RowKey]) -> u64 {
        let rows: BTreeMap<_, _> = self.vault.rows_and_reopen().into_iter().collect();
        let mut pairs = 0;
        for case in cases {
            let counts =
                |version| rows.get(&key(RAN, version, case)).map_or((0, 0), |row| row.read::<(u64, u64)>().unwrap());
            let both = counts(candidate.hash);
            assert_eq!(both, counts(INCUMBENT), "{case:?}");
            assert!(matches!(both, (0, 0) | (1, 1)), "{case:?}: {both:?}");
            pairs += both.1;
        }
        pairs
    }

    pub fn rows_in(&mut self, table: &Name) -> usize {
        self.vault.rows_and_reopen().iter().filter(|(key, _)| &key.table == table).count()
    }
}

pub struct Ready {
    pub campaign: Id,
    pub candidate: CandidateRef,
    pub development: Id,
    pub held_out: Id,
    pub sealed_cases: Vec<RowKey>,
}

impl Ready {
    pub fn serving(&self) -> ScoreArgs {
        ScoreArgs { candidate: self.candidate, cohort: self.held_out }
    }
}
