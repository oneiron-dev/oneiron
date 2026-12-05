//! The declaration of the Coach pack: a name, no body, one kind, the cadences of its eight jobs, the numbers its
//! recipes read, and its files pinned by hash. No verb, no job, no hook (a bodyless pack declares none today:
//! `pack.nothing_runs_it`), nothing heard, no port offered or filled, no role preset, no outside request. The jobs,
//! their switches, the Grant the pack asks for itself, the words its wakes end in and the agent it brings are ready
//! below and wait for the core.

use crate::{CoachJob, JOBS, PACK, files, keys, kinds, receipts, verbs, when_empty};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{JobDecl, LapseAfter, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{AgentBrought, BodyForm, Declaration, FileDecl, GrantAsked, Version};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's values, the defaults of the keys (the brief's section 2).
pub mod defaults {
    /// One day: the old Coach's nightly pass ran each job once a night (old `dreamer_runner/maintenance/coach.rs`).
    pub const EVERY_MS: u64 = 86_400_000;
    pub const IMPROVE_MIN_OUTCOMES: i64 = 5;
    pub const DISTILL_SESSIONS: i64 = 8;
    pub const TUNE_THRESHOLD_STEP: i64 = 50;
    pub const TUNE_THRESHOLD_FLOOR: i64 = 500;
    pub const TUNE_BATCH: i64 = 256;
    pub const MODEL_EFFORT: &str = "medium";
}

/// Every file of the pack, by its path and its bytes as the build reads them: the declaration pins each by hash.
pub const FILES: [(&str, &[u8]); 16] = [
    (files::AGENT, include_bytes!("../agents/coach.md")),
    (files::ISSUES, include_bytes!("../recipes/issues.md")),
    (files::AUDITS, include_bytes!("../recipes/audits.md")),
    (files::IMPROVE, include_bytes!("../recipes/improve.md")),
    (files::CASES_AUTHOR, include_bytes!("../recipes/cases_author.md")),
    (files::DISTILL, include_bytes!("../recipes/distill.md")),
    (files::JUDGMENTS, include_bytes!("../recipes/judgments.md")),
    (files::SEATS, include_bytes!("../recipes/seats.md")),
    (files::TUNE, include_bytes!("../recipes/tune.md")),
    (files::CASES, include_bytes!("../recipes/cases.md")),
    (files::CARD_ASKED, include_bytes!("../recipes/card_asked.md")),
    (files::TRIAGE, include_bytes!("../recipes/triage.md")),
    (files::HEAL_DRAFT_SKILL, include_bytes!("../recipes/heal/draft_skill.md")),
    (files::HEAL_DRAFT_PROMPT, include_bytes!("../recipes/heal/draft_prompt.md")),
    (files::HEAL_DRAFT_PRODUCER_FIX, include_bytes!("../recipes/heal/draft_producer_fix.md")),
    (files::HEAL_DRAFT_ENVIRONMENT, include_bytes!("../recipes/heal/draft_environment.md")),
];

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::None;
    d.kinds = vec![note()];
    d.keys = declared_keys();
    d.files = FILES.iter().map(|(path, bytes)| FileDecl::of(path, bytes)).collect();
    d
}

/// The note: an entity of Memory's with the plain lines as its document, in the word index. Its lineage and archive
/// mark go with it. An erase of the run, of a receipt or of a row it cites reaches it by its lineage (the writer's rule,
/// `crate::fields`); no `goes_with` is needed.
fn note() -> KindDecl {
    let mut note = KindDecl::new(kinds::NOTE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    note.indexed = Indexed { words: true, ..Indexed::default() };
    note.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    note
}

/// A cadence as Schedule reads it from a key (`Trigger::Every`).
fn every(period_ms: u64) -> Value {
    Trigger::Every { period_ms, first: None }.to_value()
}

fn at_the_vault(key: KeyDecl) -> KeyDecl {
    key.at(&[PlaceKind::Vault])
}

/// The keys, all at the vault. Every key is NORMAL but `coach.line.when_empty`, RISKY: its `overdraw` lets money leave
/// past the line (the owner's ruling on the one mark). The jobs' switches are not here: no code reads them until a job
/// is armed only while its switch is on (`// NEED[G22]`, `// NEED[COACH-JOB-SWITCH]`; see [`jobs_waiting_for_g22`]).
fn declared_keys() -> Vec<KeyDecl> {
    let vault = at_the_vault;
    let int = |name: Name, default: i64, rule: CompareRule| vault(KeyDecl::new(name, Value::Int(default), Value::Int(default), rule));
    // A cadence names no order (a shorter one asks more work, a longer one leaves more owed): no meet.
    let mut declared: Vec<KeyDecl> = JOBS.iter().map(|job| vault(KeyDecl::new(job.every.clone(), every(defaults::EVERY_MS), every(defaults::EVERY_MS), CompareRule::NotComparable))).collect();
    declared.extend([
        // More outcomes asked before a skill is a target is the stricter.
        int(keys::IMPROVE_MIN_OUTCOMES, defaults::IMPROVE_MIN_OUTCOMES, CompareRule::LargerIsStricter),
        int(keys::DISTILL_SESSIONS, defaults::DISTILL_SESSIONS, CompareRule::NotComparable),
        int(keys::TUNE_THRESHOLD_STEP, defaults::TUNE_THRESHOLD_STEP, CompareRule::NotComparable),
        int(keys::TUNE_THRESHOLD_FLOOR, defaults::TUNE_THRESHOLD_FLOOR, CompareRule::NotComparable),
        int(keys::TUNE_BATCH, defaults::TUNE_BATCH, CompareRule::NotComparable),
        vault(KeyDecl::new(keys::MODEL_EFFORT, name(defaults::MODEL_EFFORT), name(defaults::MODEL_EFFORT), CompareRule::NotComparable)),
        // CHOICE[coach-when-empty-order]: the brief's "the stricter wins (`wait` over `local_model` over `overdraw`)"
        // has no rule a pack can declare for a Name (an ordered rule is supplied by a notion of the core): the key
        // takes no meet, the narrowest row decides, and its RISKY mark keeps every change the Owner's
        // (COACH-ORDERED-NAME in CORE-CHANGE-REQUESTS.md).
        vault(KeyDecl::new(keys::LINE_WHEN_EMPTY, name(when_empty::WAIT), name(when_empty::WAIT), CompareRule::NotComparable)).risky(),
    ]);
    declared
}

fn name(value: &'static str) -> Value {
    Value::Name(Name::new(value))
}

/// A job's switch: off is the stricter, so a job switched off at any row is off.
fn switch(job: &CoachJob) -> KeyDecl {
    at_the_vault(KeyDecl::new(job.on.clone(), Value::Bool(job.on_by_default), Value::Bool(false), CompareRule::FalseIsStricter))
}

/// NEED[G22]: the eight jobs, their switches, the Grant the pack asks for itself and the words a wake ends in, added
/// to the declaration. Today's build refuses them for a pack with no body (`pack.nothing_runs_it`; proved through the
/// host in the tests); the declaration does not call this. The day G22 lands each job also names the verb it calls and
/// its input: `dispatch.wake` for the Coach (the agent this pack brings, G30) with the cause "this job's occurrence"
/// and the recipe `job.recipe` by its pinned hash. A change of a cadence arms its job again from the new value.
/// NEED[COACH-JOB-SWITCH]: a job is armed only while its switch `job.on` is on, and nothing fires while it is off; a
/// bodyless pack cannot read the switch itself, and a recipe that read it would pay for a wake to learn it is off. The
/// switches are declared here, with the jobs, and nowhere else: a key no code reads is not declared.
// CHOICE[coach-7]: the audit draw and the closed-form health review are `agent-health`'s own jobs, with no agent woken;
// `coach.audits` only does the checks that draw asked for (the brief's section 9, against ARCH-0079 `#dreamer`).
pub fn jobs_waiting_for_g22(mut d: Declaration) -> Declaration {
    d.jobs = JOBS
        .iter()
        .map(|job| {
            let fired = JobDecl::new(job.name.clone(), When::Setting(job.every.clone())).on_the_home_machine().may_be_taken_again().under_power(verbs::DISPATCH_WAKE).paid();
            // The brief: `coach.tune` lapses after one cadence; the others run late once, then count on from now.
            // LapseAfter::Setting reads a whole number of ms and the cadence is a Trigger: the window is the default cadence.
            if job.lapses_after_one_cadence { fired.lapse_after(LapseAfter::Fixed { ms: defaults::EVERY_MS }) } else { fired }
        })
        .collect();
    d.keys.extend(JOBS.iter().map(switch));
    for key in d.keys.iter_mut() {
        if let Some(job) = JOBS.iter().find(|job| job.every == key.name) {
            *key = key.clone().on_change(ChangeHook { jobs_armed_again: vec![job.name.clone()], waits_cleared: Vec::new() });
        }
    }
    d.grant_asked = GrantAsked { powers: [verbs::DISPATCH_WAKE].into_iter().collect() };
    d.words.receipt_words = vec![receipts::WRAPPED, receipts::LEFT_OWED];
    d
}

/// The Coach's label as people see it.
pub const AGENT_LABEL: &str = "The Coach";
/// The Coach's name, under the pack's own.
pub const AGENT: Name = Name::new("coach.coach");

/// The powers of the Grant asked for the Coach (the brief's choice 3: the narrower list under the Steward role's name,
/// not the whole Steward row). `// CHOICE[coach-3]`. EVERY POWER HERE IS THE POWER OF A VERB A STEP CALLS (a test
/// holds the list against the texts): a craft's verb's power is its own name; a core verb's is the power the core
/// declares for it. "Read" is each craft's read verb a recipe's step reads through, and `memory.read` for the job's
/// last note (`memory.read_by_kind`, `memory.read_document`) and a seal's record (`memory.read_row`). Every step that
/// reads names its verb, or a mark where none serves it (a test holds that way too). No step calls a verb under
/// `memory.derive`: not held.
/// NOT here: the class of Settings `engine.controls` (G142: no Grant over a class of keys other packs declare; when it
/// is, the Coach sets the NORMAL keys of that class in either direction, `// CHOICE[coach-ruling-a]`, and a RISKY one
/// stays the Owner's);
/// `skills.admit`, `skills.archive` and every delete (the Coach proposes; sentences 1, 4, 5).
pub fn agent_powers() -> Vec<Name> {
    vec![
        // NEED[CORE-WRITES-PACK-ROWS]: the power of `memory.put_entity` and `memory.edit_document`, which write the
        // wake's `coach.note`. TODAY IT OPENS MORE, at every place the Grant reaches: every verb of the core's under
        // it, twenty today: Memory's six writes (a Record, a Claim or an Entity of any kind, not this pack's note
        // alone), Scope's nine roster moves (rooms and threads), Project's propose, dismiss and revise, and Schedule's
        // arm and disarm (judged again under the job's own arming power). The core's
        // writer admission for a kind will narrow it; until then only the definition holds the Coach to its note (a
        // test holds the definition to the core's list).
        powers::WORK,
        // The reads of the job's last note and of a seal's record: `memory.read_by_kind`, `memory.read_document`,
        // `memory.read_row` (sentence 6.1: it holds read).
        powers::READ,
        verbs::HEAL_OBSERVE,
        verbs::HEAL_REPAIR_LINK,
        verbs::SKILLS_FORK,
        verbs::SKILLS_FROM_TALK,
        verbs::EXPERIMENT_OPEN,
        verbs::EXPERIMENT_FORK,
        verbs::EXPERIMENT_WEAVE,
        verbs::EXPERIMENT_MEASURE,
        verbs::EXPERIMENT_PRUNE,
        verbs::EXPERIMENT_CASES_AUTHOR,
        verbs::ATTRIBUTION_JUDGE,
        verbs::ATTRIBUTION_LESSON_PROPOSE,
        verbs::HEALTH_CHECK_COMPLETE,
        verbs::MODEL_MODEL_PUT,
        verbs::TASKS_ASK,
        verbs::TASKS_GET,
        verbs::HEAL_ISSUES_LIST,
        verbs::HEAL_DIAGNOSTICS_LIST,
        verbs::HEAL_CASE_GET,
        verbs::HEALTH_CARD_GET,
        verbs::HEALTH_CARDS,
        verbs::SKILLS_GET,
        verbs::EXPERIMENT_CASES_GET,
        verbs::EXPERIMENT_VERDICT_GET,
        verbs::ATTRIBUTION_RELIABILITY,
        verbs::ATTRIBUTION_OUTCOMES,
        verbs::FEEDBACK_ARRIVED_LIST,
        verbs::MODEL_OFFERS,
    ]
}

/// NEED[G30]: the agent the pack brings, its definition the file `agents/coach.md`. The core admits a brought agent
/// only through the bringing pack's body today; a pack with no body brings none. The declaration does not call this.
pub fn agent_waiting_for_g30() -> AgentBrought {
    let definition = FILES.iter().find(|(path, _)| *path == files::AGENT).map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned()).unwrap_or_default();
    AgentBrought { name: AGENT, label: AGENT_LABEL.to_string(), definition, grant: GrantAsked { powers: agent_powers().into_iter().collect() } }
}
