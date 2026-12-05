//! The declaration of the dreamer pack: a name, no body, three kinds of Memory's rows, the keys a wake reads and
//! thirteen files pinned by hash (the Dreamer's definition, nine recipes, two programs and the table of the
//! Dreamer's model). No verb, no hook, nothing heard, no port offered, no role preset, no words of its own, no
//! outside request. The ten jobs with the keys they alone read wait for need G22
//! ([`jobs_when_a_job_names_its_verb`]); the Dreamer as a brought agent waits for TWO needs, G30 and the core's
//! narrowing of a write power to a kind ([`agent_when_a_bodyless_pack_brings_one`]).

use crate::{PACK, agent, cadence_keys, cleanup_modes, files, jobs, keys, kinds, line_when_empty, model, model_switch, resident_dreaming};
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, KindDecl, Shape};
use core_pack_api::agents::AgentBrought;
use core_pack_api::{BodyForm, Declaration, FileDecl, GrantAsked, Version};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
/// 0.2.0: the table of the Dreamer's model carries measured values (a position means another configuration), so
/// the minor number rose; a stored value of `dreamer.model` is read as before (the positions keep their names).
pub const VERSION: Version = Version::new(0, 2, 0);

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 60 * MINUTE_MS;
const DAY_MS: u64 = 24 * HOUR_MS;
/// The old follow-up's "never": the longest interval it took, 2^53 - 1 seconds, in milliseconds.
const FOLLOWUP_NEVER_MS: i64 = ((1 << 53) - 1) * 1_000;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::None;
    d.kinds = vec![note(), finding(), suggestion()];
    d.keys = declared_keys();
    d.files = files::ALL.iter().map(|(path, bytes)| FileDecl::of(path, bytes)).chain([FileDecl::of(model::FILE, model::table_text().as_bytes())]).collect();
    // NEED[G22]: `let (jobs, cadences) = jobs_when_a_job_names_its_verb(); d.jobs = jobs; d.keys.extend(cadences);` and
    // `d.grant_asked.powers.insert(jobs::CALLS)` the day a bodyless pack may declare a job that calls another pack's verb.
    // A job of `jobs::WAIT_FOR_A_VERB` ships switched off: it is left out of `d.jobs` until what it waits for stands.
    // NEED[G30] and NEED[CORE-WRITES-PACK-ROWS], BOTH: `d.agents = vec![agent_when_a_bodyless_pack_brings_one()]` only
    // when a pack with no body may bring an agent AND the core narrows a write power to a kind. Until both stand
    // `d.agents` stays unset: the Grant kept ready holds `memory.write`, which words alone would narrow.
    d
}

/// The Dreamer as the agent the pack brings, ready for the day G30 lands: its definition is the pinned file
/// [`files::DREAMER`], so the digest the Owner taps is that file's hash, and its Grant is the powers of the verbs its
/// files tell it to call ([`agent::powers`]) and no other. WIRING IT WAITS FOR TWO NEEDS, and the declaration does
/// not call this until both stand: G30 (today a pack with no body has nothing that admits a brought agent) AND the
/// core's narrowing of a write power to a kind (CORE-WRITES-PACK-ROWS): the Grant holds `memory.write`, which today
/// opens every write of Memory, of a place's people and of projects, and only words of the definition hold the
/// Dreamer to its own kinds. A test holds `declaration().agents` empty while the core still refuses a pack's claim.
/// No Dreamer is on the roster after the install.
pub fn agent_when_a_bodyless_pack_brings_one() -> AgentBrought {
    let definition = files::ALL.iter().find(|(path, _)| *path == files::DREAMER).map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned()).unwrap_or_default();
    AgentBrought { name: agent::DREAMER, label: agent::LABEL.to_string(), definition, grant: GrantAsked { powers: agent::powers() } }
}

/// What a wake did: an entity of Memory's with the lines as its text document, found by its words. ERASE: the erase
/// of a row it names as a source takes it in the same commit (Memory's lineage); its lineage and archive mark go
/// with it. THE WRITER OWES: every row a line speaks of in `written_from`, on the entity and on its document, all of
/// ONE world, the note's own (a row naming sources of two worlds is read by no one: proved through the base host);
/// a line holds no word of a row that is not named there; a receipt and the wake are ids in fields, never sources.
// NEED[ROOM-N1]: the brief's "a note is erased with its run" is not carried: the run is an id in a field, and a
// bind that only erases (no read through it) is the core's to give.
fn note() -> KindDecl {
    let mut note = KindDecl::new(kinds::NOTE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    note.indexed.words = true;
    note.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    note
}

/// One thing found: a claim of Memory's, a node of the graph walk by its subject. ERASE: as a note's, and the erase
/// of its subject takes it (a claim is keyed by its subject). THE WRITER OWES: every row the finding was found in, in
/// `written_from`, all of one world, and the write at their place; then a reader not shown a source reads no finding.
fn finding() -> KindDecl {
    let mut finding = KindDecl::new(kinds::FINDING, TABLE_CLAIM, Shape::Claim);
    finding.indexed.graph = true;
    finding.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    finding
}

/// One proposal: an entity of Memory's with no document, not indexed (it is listed, not searched). ERASE: as a
/// note's. THE WRITER OWES: the rows that show the need, in `written_from`, all of one world, the suggestion's own.
// NEED[ROOM-N1]: the brief's "a suggestion is erased with the reader it is for" is not carried: the reader is an
// id in a field, and a bind that only erases (no read through it) is the core's to give.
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
    let interval = |name: Name, default: u64| KeyDecl::new(name, Value::Int(ms(default)), Value::Int(FOLLOWUP_NEVER_MS), CompareRule::LargerIsStricter);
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
        int(keys::WEAVE_LONGEST_MS, ms(DAY_MS), CompareRule::NotComparable),
        int(keys::AUDIT_SAMPLE, 5, CompareRule::NotComparable),
        // CHOICE[DREAM-5]: the cleanup acts and reports by default. An unreadable row reads as the careful value:
        // list first, archive nothing.
        KeyDecl::new(keys::CLEANUP_MODE, Value::Name(cleanup_modes::ACT_AND_REPORT), Value::Name(cleanup_modes::LIST_FIRST), CompareRule::NotComparable),
        KeyDecl::new(keys::CLEANUP_AGE, ages.clone(), ages, CompareRule::NotComparable),
        KeyDecl::new(keys::SUGGEST_ON, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter),
        // Today's value: a definition that names no mode dreams on the vault weaver's model and window (old
        // `agent_def/types.rs`, `dreaming_mode`: an absent mode reads as "inherit"). An unreadable row reads as the
        // careful value: no dream, and no paid call.
        KeyDecl::new(keys::RESIDENT_DREAMING, Value::Name(resident_dreaming::DREAMERS_MODEL), Value::Name(resident_dreaming::OFF), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Person]),
        // CHOICE[R1-KEYS]: three intervals of a follow-up and two bounds of a reminder, with the old values.
        // The longer is the stricter, and an unreadable row reads as "never" (old `human_task/setting_keys.rs`).
        interval(keys::FOLLOWUP_REMINDER_AFTER_MS, DAY_MS),
        interval(keys::FOLLOWUP_DIGEST_AFTER_MS, 3 * DAY_MS),
        interval(keys::FOLLOWUP_ESCALATION_AFTER_MS, 7 * DAY_MS),
        int(keys::REMINDER_QUOTED_CHARS, 400, CompareRule::SmallerIsStricter),
        int(keys::REMINDER_WORDING_BYTES, 4_096, CompareRule::SmallerIsStricter),
    ]
}

/// The ten jobs and the keys their declarations alone read, ready for the day G22 lands. Eight fire at their cadence
/// key and the weave at its own trigger (below), all nine on the home machine, and may be taken again; when late
/// each runs once and counts on from now (`Late::Run`, the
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
        // NEED[G22]: the weave's own trigger. The brief's key `dreamer.weave.longest_ms` is an Int of milliseconds
        // that the recipe reads; a job whose period is read from an Int key is G22's to give. Until then the job
        // fires at the key's default and the recipe decides by the key's value in force whether a weave is due.
        JobDecl::new(jobs::WEAVE, When::Every { period_ms: DAY_MS }).on_the_home_machine().may_be_taken_again(),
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
        every(cadence_keys::CURATE_EVERY, DAY_MS),
        every(cadence_keys::PARKED_EVERY, DAY_MS),
        every(cadence_keys::ARCHIVE_EVERY, DAY_MS),
        every(cadence_keys::CLEANUP_EVERY, DAY_MS),
        every(cadence_keys::STEWARDSHIP_EVERY, DAY_MS),
        every(cadence_keys::SUGGEST_EVERY, 7 * DAY_MS),
        every(cadence_keys::RESIDENT_EVERY, DAY_MS).at(&[PlaceKind::Vault, PlaceKind::Person]),
        // A reader's digest (the brief's section 9): no digest until its reader sets one, as the old code kept no
        // schedule before its owner wrote one. The owner's at the vault, another reader's at that reader's place.
        KeyDecl::new(cadence_keys::DIGEST_OWN, Value::Map(BTreeMap::new()), Value::Map(BTreeMap::new()), CompareRule::NotComparable),
        KeyDecl::new(cadence_keys::DIGEST_READER, Value::Map(BTreeMap::new()), Value::Map(BTreeMap::new()), CompareRule::NotComparable).at(&[PlaceKind::Person]),
    ];
    (jobs, cadences)
}
