//! The declaration of the dreamer pack: a name, a compiled body with two verbs (the pass, and the admission of the
//! Dreamer), five kinds of row, the keys a wake and a pass read, fifteen files pinned by hash, the Dreamer as the agent
//! the pack brings ([`the_dreamer`]) and the jobs that wake it ([`wake_jobs`]). No hook, nothing heard, no port offered,
//! no role preset, no outside request. Eight more jobs wait for a verb or a read no pack serves and are kept ready in
//! [`jobs_that_wait`], each with what its recipe waited for in [`jobs::WAIT_FOR_A_VERB`].

use crate::{PACK, agent, cadence_keys, cleanup_modes, files, jobs, keys, kinds, line_when_empty, model, model_switch, resident_dreaming};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{ArgSource, JobDecl, Trigger, When};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, KindDecl, Shape};
use core_pack_api::agents::AgentBrought;
use crate::body::{self, effects, forms, outside, verbs, words};
use forms_dispatch::MessageClass;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, Undo, VerbDecl, Version, Words,
    shipped_texts,
};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
/// 0.2.0: the table of the Dreamer's model carries measured values (a position means another configuration), so
/// the minor number rose; a stored value of `dreamer.model` is read as before (the positions keep their names).
/// 0.3.0: both positions name ONE extraction prompt, the measured v3 (a fourteenth file), so a file that stood, the
/// table `model/positions.md`, changes meaning (a position now carries its prompt) and the Dreamer's definition
/// gains the rule of which prompt an extraction uses: the minor number rose. No row of the landed form changes.
/// 0.4.0: the pack takes a compiled body with ONE verb, `dreamer.pass` (read rows, ask the model once, write one
/// note), its two bounds, its pinned instruction (a fifteenth file) and a Grant of model-routing's four calls.
/// 0.5.0: a long pass is read in pages, never refused: the two bounds are the size of one page, each page is an inner
/// `dreamer.pass` (so the Grant asked holds the pass's own power and `memory.read` too), and the model's answer has no
/// bound of its own.
/// 0.10.0: the privacy fence of the pass (words above PUBLIC go to a model on this machine or the pass is refused with
/// `dreamer.route_not_proved`; `dreamer.refused_places` keeps it out of a place); the Dreamer is brought as an agent and
/// admitted by `dreamer.admit`; the jobs `dreamer.continuous` and `dreamer.suggest` wake it once `dreamer.wakes.on` is
/// set.
pub const VERSION: Version = Version::new(0, 10, 0);

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 60 * MINUTE_MS;
const DAY_MS: u64 = 24 * HOUR_MS;
/// The old follow-up's "never": the longest interval it took, 2^53 - 1 seconds, in milliseconds.
const FOLLOWUP_NEVER_MS: i64 = ((1 << 53) - 1) * 1_000;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // The one coded pass (the model-call design, part e): a person's call, judged as reversible work and one-way.
    d.body = BodyForm::Compiled;
    // The one text a request carries, which a vault may fork (`documents.edit` by pack and path).
    let (text, preset) = shipped_texts(kinds::TEXT, &[files::PASS]);
    d.kinds = vec![note(), finding(), suggestion(), text, recipe()];
    d.definitions = vec![preset];
    d.keys = declared_keys();
    let (jobs, cadences) = wake_jobs();
    d.jobs = jobs;
    d.keys.extend(cadences);
    d.agents = vec![the_dreamer()];
    d.effects = [effects::ROWS, effects::AGENT].map(|name| EffectDecl { name, guarded: false }).to_vec();
    d.verbs = vec![
        VerbDecl::write(verbs::PASS, forms::PASS_ASKED, forms::PASS_DONE, REVERSIBLE_WORK, Undo::OneWay, &[effects::ROWS]),
        VerbDecl::write(verbs::ADMIT, forms::ADMIT_ASKED, forms::ADMITTED, REVERSIBLE_WORK, Undo::Unstated, &[effects::AGENT]),
    ];
    // Who may call it: the Owner, and whoever a Grant names (the design's answer 4 A): no role preset.
    d.words = Words { purposes: Vec::new(), receipt_words: words::RECEIPTS.to_vec(), error_words: words::ERRORS.to_vec(), role_presets: Vec::new() };
    // The model calls that run inside the caller's act: every holder on the way narrows them; and the pass's own verb
    // with `memory.read`, which a long pass needs for each page: the page is an inner act judged under the pack too, so
    // the pack's read lets the CALLER's reader through (the act's view is still the caller's). No `memory.write`.
    // Beside them the powers of the two other things the pack does: the admission of its agent (`dreamer.admit`, and
    // the core's own power to let one in), and the wake its jobs call.
    let asked = [verbs::PASS, powers::READ, verbs::ADMIT, powers::INVITE, jobs::CALLS];
    d.grant_asked = GrantAsked { powers: outside::POWERS.into_iter().chain(asked).collect() };
    d.files = files::ALL
        .iter()
        .map(|(path, bytes)| FileDecl::of(path, bytes))
        .chain([FileDecl::of(model::FILE, model::table_text().as_bytes()), FileDecl::of(files::PASS, body::PASS_TEXT.as_bytes())])
        .collect();
    d
}

/// The Dreamer as the agent the pack brings: its definition is the pinned file [`files::DREAMER`], so the digest the
/// Owner taps with the install is that file's hash, and its Grant is the powers of the verbs its files tell it to call
/// and of the calls those verbs make under it ([`agent::powers`]), and no other. It is on no roster until a person calls
/// `dreamer.admit`. What its Grant still opens further than its files go is said in the definition: `memory.write` is
/// not narrowed to a kind by the core (CORE-WRITES-PACK-ROWS), so a finding is written by the pass and never by it.
pub fn the_dreamer() -> AgentBrought {
    let definition = files::ALL.iter().find(|(path, _)| *path == files::DREAMER).map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned()).unwrap_or_default();
    AgentBrought { name: agent::DREAMER, label: agent::LABEL.to_string(), definition, grant: GrantAsked { powers: agent::powers() } }
}

/// The recipe a wake hands on, as a row: an entity of Memory's with no document, naming the pinned file by its path and
/// no more ([`crate::recipe_row`]). `dreamer.admit` writes it, at the vault's place, where a job fires: a wake names it as
/// the row it stands on, and is shown to who may read it. Of Memory's and not a table of this pack's, because
/// `agent-dispatch` is shown no row of another pack's table that it does not hear, and a wake on one would be refused.
fn recipe() -> KindDecl {
    let mut recipe = KindDecl::new(kinds::RECIPE, TABLE_ENTITY, Shape::Entity { document: None });
    recipe.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    recipe.both_stand()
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
    note.both_stand()
}

/// One thing found: a claim of Memory's, a node of the graph walk by its subject. ERASE: as a note's, and the erase
/// of its subject takes it (a claim is keyed by its subject). THE WRITER OWES: every row the finding was found in, in
/// `written_from`, all of one world, and the write at their place; then a reader not shown a source reads no finding.
/// The pass over an imported conversation writes it (`crate::session`).
fn finding() -> KindDecl {
    let mut finding = KindDecl::new(kinds::FINDING, TABLE_CLAIM, Shape::Claim);
    finding.indexed.graph = true;
    finding.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    finding.both_stand()
}

/// One proposal: an entity of Memory's with no document, not indexed (it is listed, not searched). ERASE: as a
/// note's. THE WRITER OWES: the rows that show the need, in `written_from`, all of one world, the suggestion's own.
// NEED[ROOM-N1]: the brief's "a suggestion is erased with the reader it is for" is not carried: the reader is an
// id in a field, and a bind that only erases (no read through it) is the core's to give.
fn suggestion() -> KindDecl {
    let mut suggestion = KindDecl::new(kinds::SUGGESTION, TABLE_ENTITY, Shape::Entity { document: None });
    suggestion.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    suggestion.both_stand()
}

/// The keys a wake's recipe reads, every one NORMAL (the brief's ruling (a): a plan refuses nothing, and the guard on
/// money is the line). Each default is the old code's value, named in the crate's notes file by file.
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, default: i64, rule: CompareRule| KeyDecl::new(name, Value::Int(default), Value::Int(default), rule);
    let name = |key: Name, default: Name| KeyDecl::new(key, Value::Name(default.clone()), Value::Name(default), CompareRule::NotComparable);
    // A bound nobody set: `Absent`, the loosest. A smaller number is stricter, down to 1: the agent's texts read a
    // value below it as not set.
    let not_set = |name: Name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let ms = |m: u64| i64::try_from(m).unwrap_or(i64::MAX);
    let interval = |name: Name, default: u64| KeyDecl::new(name, Value::Int(ms(default)), Value::Int(FOLLOWUP_NEVER_MS), CompareRule::LargerIsStricter);
    let ages = Value::Map(BTreeMap::from([("task".to_string(), Value::Int(90))]));
    vec![
        // The places the Dreamer is kept out of. Empty: none. More places are stricter, so of two lists that conflict
        // the union holds; a value that cannot be read is absent, and the pass then runs nowhere.
        KeyDecl::new(keys::REFUSED_PLACES, Value::List(Vec::new()), Value::Absent, CompareRule::SupersetIsStricter).absent(AbsentEnd::Strictest, ValueType::List),
        // Off as it ships: a job fires the moment it is armed, and before `dreamer.admit` there is nobody to wake.
        KeyDecl::new(keys::WAKES_ON, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter),
        // The one switch of the Dreamer's model; `crate::model` gives each position its row.
        name(model_switch::KEY, model_switch::FIRST),
        not_set(keys::WAKE_WRAP_AFTER_MS),
        not_set(keys::WAKE_LAND_MS),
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
        // CHOICE[R1-KEYS]: three intervals of a follow-up with the old values, and two bounds of a reminder, not set.
        // The longer is the stricter, and an unreadable row reads as "never" (old `human_task/setting_keys.rs`).
        interval(keys::FOLLOWUP_REMINDER_AFTER_MS, DAY_MS),
        interval(keys::FOLLOWUP_DIGEST_AFTER_MS, 3 * DAY_MS),
        interval(keys::FOLLOWUP_ESCALATION_AFTER_MS, 7 * DAY_MS),
        not_set(keys::REMINDER_QUOTED_CHARS),
        not_set(keys::REMINDER_WORDING_BYTES),
        // The size of one page of a pass: a longer pass is read in pages, so neither refuses work.
        int(keys::PASS_ROWS_MAX, body::ROWS_MAX, CompareRule::NotComparable),
        int(keys::PASS_BYTES_MAX, body::BYTES_MAX, CompareRule::NotComparable),
    ]
}

/// What a job hands `dispatch.wake`, field by field (`forms_dispatch::WakeArgs`): the Dreamer; the occurrence of this
/// firing as the cause, one of its own each time and the same when a firing is taken again, so that one occurrence is one
/// wake; no line; a follow-up, which interrupts nobody; no job number; and the recipe's row as the row the wake stands on.
fn wakes_the_dreamer(recipe: &str) -> Vec<ArgSource> {
    fn bytes<T: serde::Serialize>(value: &T) -> ArgSource {
        ArgSource::Literal(postcard::to_allocvec(value).expect("plain data encodes"))
    }
    vec![
        ArgSource::Agent(agent::DREAMER),
        bytes(&jobs::OCCURRENCE),
        ArgSource::FiringRow,
        bytes(&(None::<()>, Some(MessageClass::FollowUp as u8), None::<u8>, Some(crate::recipe_row(recipe)))),
    ]
}

fn cadence(key: Name, period_ms: u64) -> KeyDecl {
    let value = Trigger::Every { period_ms, first: None }.to_value();
    KeyDecl::new(key, value.clone(), value, CompareRule::NotComparable)
}

/// A job that wakes the Dreamer at the cadence of a key, on the home machine, taken again after a failure; when late it
/// runs once and counts on from now (`Late::Run`, the default). It is armed while `dreamer.wakes.on` is set.
fn wake(name: Name, when: Name, args: Vec<ArgSource>) -> JobDecl {
    JobDecl::new(name, When::Setting(when)).on_the_home_machine().may_be_taken_again().switched_by(keys::WAKES_ON).calls(jobs::CALLS, args)
}

/// The jobs the pack declares, and the keys they alone read: the continuous wake, every half hour (the cadence of the
/// timer it replaces), and the weekly suggestions.
pub fn wake_jobs() -> (Vec<JobDecl>, Vec<KeyDecl>) {
    let cadence_of = |job: &Name| if *job == jobs::CONTINUOUS { cadence_keys::CONTINUOUS_EVERY } else { cadence_keys::SUGGEST_EVERY };
    let jobs = jobs::RECIPES.iter().map(|(job, recipe)| wake(job.clone(), cadence_of(job), wakes_the_dreamer(recipe))).collect();
    (jobs, vec![cadence(cadence_keys::CONTINUOUS_EVERY, 30 * MINUTE_MS), cadence(cadence_keys::SUGGEST_EVERY, 7 * DAY_MS)])
}

/// The eight jobs of [`jobs::WAIT_FOR_A_VERB`] and the keys their declarations alone read, kept ready and NOT declared:
/// each waits until its recipe is read again against the verbs that stand today. Six fire at their cadence key and the weave at the period of its Int key
/// of milliseconds `dreamer.weave.longest_ms`; the resident's is armed for one resident by a person who holds, at the
/// subject, the power its call is judged under (`dispatch.wake`): declared under that power and armed under it. Their
/// calls name whom they wake and no more: the recipe's row is written for a declared job alone.
pub fn jobs_that_wait() -> (Vec<JobDecl>, Vec<KeyDecl>) {
    let job = |name: Name, when: Name| wake(name, when, vec![ArgSource::Agent(agent::DREAMER)]);
    let jobs = vec![
        job(jobs::NIGHT, cadence_keys::NIGHT_EVERY),
        job(jobs::WEAVE, keys::WEAVE_LONGEST_MS),
        job(jobs::CURATE, cadence_keys::CURATE_EVERY),
        job(jobs::PARKED, cadence_keys::PARKED_EVERY),
        job(jobs::ARCHIVE, cadence_keys::ARCHIVE_EVERY),
        job(jobs::CLEANUP, cadence_keys::CLEANUP_EVERY),
        job(jobs::STEWARDSHIP, cadence_keys::STEWARDSHIP_EVERY),
        JobDecl::new(jobs::RESIDENT, When::PerArming).at_its_subject().under_power(jobs::CALLS).armed_under(jobs::CALLS).calls(jobs::CALLS, vec![ArgSource::Subject]),
    ];
    let cadences = vec![
        cadence(cadence_keys::NIGHT_EVERY, DAY_MS),
        cadence(cadence_keys::CURATE_EVERY, DAY_MS),
        cadence(cadence_keys::PARKED_EVERY, DAY_MS),
        cadence(cadence_keys::ARCHIVE_EVERY, DAY_MS),
        cadence(cadence_keys::CLEANUP_EVERY, DAY_MS),
        cadence(cadence_keys::STEWARDSHIP_EVERY, DAY_MS),
        cadence(cadence_keys::RESIDENT_EVERY, DAY_MS).at(&[PlaceKind::Vault, PlaceKind::Person]),
        // A reader's digest (the brief's section 9): no digest until its reader sets one, as the old code kept no
        // schedule before its owner wrote one. The owner's at the vault, another reader's at that reader's place.
        KeyDecl::new(cadence_keys::DIGEST_OWN, Value::Map(BTreeMap::new()), Value::Map(BTreeMap::new()), CompareRule::NotComparable),
        KeyDecl::new(cadence_keys::DIGEST_READER, Value::Map(BTreeMap::new()), Value::Map(BTreeMap::new()), CompareRule::NotComparable).at(&[PlaceKind::Person]),
    ];
    (jobs, cadences)
}
