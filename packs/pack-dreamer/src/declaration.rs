//! The declaration of the dreamer pack: a name, no body, three kinds of Memory's rows and the keys a wake reads. No
//! verb, no hook, nothing heard, no port offered, no role preset, no words of its own, no outside request. The ten
//! jobs and their cadence keys wait for need G22 ([`jobs_when_a_job_names_its_verb`]).

use crate::{PACK, cadence_keys, cleanup_modes, jobs, keys, kinds, line_when_empty, model_switch, resident_dreaming};
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, Version};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 60 * MINUTE_MS;
const DAY_MS: u64 = 24 * HOUR_MS;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::None;
    d.kinds = vec![note(), finding(), suggestion()];
    d.keys = declared_keys();
    // NEED[G22]: `let (jobs, cadences) = jobs_when_a_job_names_its_verb(); d.jobs = jobs; d.keys.extend(cadences);` and
    // `d.grant_asked.powers = vec![jobs::CALLS]` the day a bodyless pack may declare a job that calls another pack's verb.
    d
}

/// What a wake did: an entity of Memory's with the lines as its text document, found by its words. ERASE: the erase
/// of a row it names as a source takes it in the same commit (Memory's lineage); its lineage and archive mark go
/// with it. THE WRITER OWES: every row a line speaks of, and the wake's own row, in `written_from` on the entity and
/// on its document; a line holds no word of a row that is not named there.
fn note() -> KindDecl {
    let mut note = KindDecl::new(kinds::NOTE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    note.indexed.words = true;
    note.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    note
}

/// One thing found: a claim of Memory's, a node of the graph walk by its subject. ERASE: as a note's, and the erase
/// of its subject takes it (a claim is keyed by its subject). THE WRITER OWES: every row the finding was found in, in
/// `written_from`, and the write at the place of those rows; then a reader not shown a source reads no finding.
fn finding() -> KindDecl {
    let mut finding = KindDecl::new(kinds::FINDING, TABLE_CLAIM, Shape::Claim);
    finding.indexed.graph = true;
    finding.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    finding
}

/// One proposal: an entity of Memory's with no document, not indexed (it is listed, not searched). ERASE: as a
/// note's. THE WRITER OWES: the rows that show the need, in `written_from`.
fn suggestion() -> KindDecl {
    let mut suggestion = KindDecl::new(kinds::SUGGESTION, TABLE_ENTITY, Shape::Entity { document: None });
    suggestion.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    suggestion
}

/// The keys a wake's recipe reads, every one NORMAL (the brief's ruling (a): a plan refuses nothing, and the guard on
/// money is the line). Each default is the old code's value, named in the crate's notes file by file.
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, default: i64, rule: CompareRule| KeyDecl::new(name, Value::Int(default), Value::Int(default), rule);
    let name = |key: Name, default: Name| KeyDecl::new(key, Value::Name(default.clone()), Value::Name(default), CompareRule::NotComparable);
    let ms = |m: u64| i64::try_from(m).unwrap_or(i64::MAX);
    let ages = Value::Map(BTreeMap::from([("task".to_string(), Value::Int(90))]));
    vec![
        // The one switch of the Dreamer's model; `crate::model` gives each position its row.
        name(model_switch::KEY, model_switch::FIRST),
        int(keys::WAKE_WRAP_AFTER_MS, 180_000, CompareRule::SmallerIsStricter),
        int(keys::WAKE_LAND_MS, 15_000, CompareRule::NotComparable),
        // CHOICE[DREAM-4]: a plan and no cap.
        int(keys::WAKE_SPEND, 400_000, CompareRule::SmallerIsStricter),
        int(keys::CHILD_RESERVE, 8_000, CompareRule::NotComparable),
        name(keys::LINE_WHEN_EMPTY, line_when_empty::WAIT),
        int(keys::CONTINUOUS_AFTER_TURNS, 1, CompareRule::NotComparable),
        int(keys::NIGHT_SPANS, 128, CompareRule::SmallerIsStricter),
        int(keys::NIGHT_PARTITIONS, 16, CompareRule::SmallerIsStricter),
        int(keys::WEAVE_AFTER_RECORDS, 50, CompareRule::NotComparable),
        int(keys::WEAVE_QUIET_MS, ms(HOUR_MS), CompareRule::NotComparable),
        int(keys::AUDIT_SAMPLE, 5, CompareRule::NotComparable),
        // CHOICE[DREAM-5]: the cleanup acts and reports by default.
        name(keys::CLEANUP_MODE, cleanup_modes::ACT_AND_REPORT),
        KeyDecl::new(keys::CLEANUP_AGE, ages.clone(), ages, CompareRule::NotComparable),
        KeyDecl::new(keys::SUGGEST_ON, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter),
        name(keys::RESIDENT_DREAMING, resident_dreaming::OWN_MODEL).at(&[PlaceKind::Vault, PlaceKind::Person]),
        // CHOICE[R1-KEYS]: three intervals of a follow-up and two bounds of a reminder, with the old values.
        int(keys::FOLLOWUP_REMINDER_AFTER_MS, ms(DAY_MS), CompareRule::NotComparable),
        int(keys::FOLLOWUP_DIGEST_AFTER_MS, ms(3 * DAY_MS), CompareRule::NotComparable),
        int(keys::FOLLOWUP_ESCALATION_AFTER_MS, ms(7 * DAY_MS), CompareRule::NotComparable),
        int(keys::REMINDER_QUOTED_CHARS, 400, CompareRule::SmallerIsStricter),
        int(keys::REMINDER_WORDING_BYTES, 4_096, CompareRule::SmallerIsStricter),
    ]
}

/// The ten jobs and the cadence keys their declarations read, ready for the day G22 lands. Nine fire at their cadence
/// key on the home machine and may be taken again; when late each runs once and counts on from now (`Late::Run`, the
/// default). The resident's is armed once for each resident whose dreaming is not off, by the Owner or the resident
/// under the power of the job's own name, and fires on the machine where it was armed. When due each calls
/// [`jobs::CALLS`]: the target verb and its input are G22's to declare (`JobDecl` names neither today). The build
/// refuses a bodyless pack that declares them (`pack.nothing_runs_it`); the declaration does not call this.
pub fn jobs_when_a_job_names_its_verb() -> (Vec<JobDecl>, Vec<KeyDecl>) {
    let every = |key: Name, period_ms: u64| {
        let value = Trigger::Every { period_ms, first: None }.to_value();
        KeyDecl::new(key, value.clone(), value, CompareRule::NotComparable)
    };
    let job = |name: Name, cadence: Name| JobDecl::new(name, When::Setting(cadence)).on_the_home_machine().may_be_taken_again();
    let jobs = vec![
        job(jobs::CONTINUOUS, cadence_keys::CONTINUOUS_EVERY),
        job(jobs::NIGHT, cadence_keys::NIGHT_EVERY),
        job(jobs::WEAVE, cadence_keys::WEAVE_LONGEST_MS),
        job(jobs::CURATE, cadence_keys::CURATE_EVERY),
        job(jobs::PARKED, cadence_keys::PARKED_EVERY),
        job(jobs::ARCHIVE, cadence_keys::ARCHIVE_EVERY),
        job(jobs::CLEANUP, cadence_keys::CLEANUP_EVERY),
        job(jobs::STEWARDSHIP, cadence_keys::STEWARDSHIP_EVERY),
        job(jobs::SUGGEST, cadence_keys::SUGGEST_EVERY),
        JobDecl::new(jobs::RESIDENT, When::PerArming).at_its_subject().armed_under(jobs::RESIDENT),
    ];
    let cadences = vec![
        every(cadence_keys::CONTINUOUS_EVERY, MINUTE_MS),
        every(cadence_keys::NIGHT_EVERY, DAY_MS),
        every(cadence_keys::WEAVE_LONGEST_MS, DAY_MS),
        every(cadence_keys::CURATE_EVERY, DAY_MS),
        every(cadence_keys::PARKED_EVERY, DAY_MS),
        every(cadence_keys::ARCHIVE_EVERY, DAY_MS),
        every(cadence_keys::CLEANUP_EVERY, DAY_MS),
        every(cadence_keys::STEWARDSHIP_EVERY, DAY_MS),
        every(cadence_keys::SUGGEST_EVERY, 7 * DAY_MS),
        every(cadence_keys::RESIDENT_EVERY, DAY_MS).at(&[PlaceKind::Vault, PlaceKind::Person]),
    ];
    (jobs, cadences)
}
