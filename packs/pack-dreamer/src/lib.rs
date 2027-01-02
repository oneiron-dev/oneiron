//! The **dreamer** pack (`dreamer`): the vault's standing, unprompted work as data. When the Dreamer and each
//! resident wake, what a wake looks at first, how much it plans to read and spend, which tending it calls and what
//! it reports. The pack is not the Dreamer: the Dreamer is an agent that calls declared verbs of other packs under
//! its own Grant. The pack holds three kinds of row, the keys a wake reads, the Dreamer's definition and its recipes
//! as files, the one switch of the Dreamer's model ([`model`]), and ONE coded verb, `dreamer.pass` ([`body`]): read
//! the rows named, ask the model once, write one `dreamer.note`. Over imported turns the same verb also writes what it
//! finds, each a `dreamer.finding` from the exact parts it rests on (`session`). Before it asks a model anything the
//! fence (`fence`) judges where the request may go: words above PUBLIC stay on this machine or the pass is refused.
//!
//! A host adds it with [`declaration`] and [`body()`]. The pack brings the Dreamer as its agent ([`the_dreamer`]), which
//! a person admits with `dreamer.admit`, and two jobs wake it ([`wake_jobs`]); eight more wait ([`jobs_that_wait`]).

pub mod body;
mod declaration;
mod fence;
pub mod model;
mod session;

#[cfg(test)]
mod tests;

pub use body::{Dreamer, body, forms, verbs, words};
pub use declaration::{VERSION, declaration, jobs_that_wait, the_dreamer, wake_jobs};

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{TABLE_ENTITY, entity_id};
use core_pack_api::rows::store::RowKey;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("dreamer");

/// Its three kinds of row, all Memory's and all derived: each is written with the rows it was made from named in
/// `written_from`, so the erase of a source reaches it and a reader not shown a source reads none of it.
pub mod kinds {
use core_pack_api::base::register::Name;
    /// What one wake did, in plain lines: an entity of Memory's (table `memory.entity`) whose text document is the
    /// lines. Its fields: [`super::note_fields`].
    pub const NOTE: Name = Name::new("dreamer.note");
    /// One thing found for a reader: a claim of Memory's (table `memory.claim`) at the place of its sources. Its
    /// predicate is one of [`super::findings`], its value the finding in one line, its subject the entity it is
    /// about, `written_from` the rows it was found in.
    pub const FINDING: Name = Name::new("dreamer.finding");
    /// One proposal: an entity of Memory's with no document. Its fields: [`super::suggestion_fields`].
    pub const SUGGESTION: Name = Name::new("dreamer.suggestion");
    /// The forks a vault keeps of the pack's own instruction ([`super::files::PASS`]): a text document with a tree
    /// beside it, written by the pack `documents`.
    pub const TEXT: Name = Name::new("dreamer.text");
    /// The recipe a wake hands on, as a row: an entity that names the pinned file ([`super::recipe_row`]).
    pub const RECIPE: Name = Name::new("dreamer.recipe");
}

/// The field of a recipe's entity that holds the path of its file inside the pack.
pub const RECIPE_PATH: &str = "path";

/// What the entity of a recipe is made from: the path and the hash of its pinned file, so that a recipe written anew is
/// a row of its own and every build of one declaration names the same row.
pub(crate) fn recipe_origin(path: &str) -> Vec<u8> {
    let (_, bytes) = files::ALL.iter().find(|(at, _)| *at == path).expect("a pinned file");
    let hash = core_pack_api::FileDecl::of(path, bytes).hash;
    Id::of(Purpose::new("dreamer.recipe.of"), &[path.as_bytes(), &hash.0]).to_stored().to_vec()
}

/// The row of a recipe, which a wake of its job hands on (`WakeArgs::from`).
pub fn recipe_row(path: &str) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, entity_id(&kinds::RECIPE, &recipe_origin(path)).0)
}

/// The names of the fields of a note's entity (`NewEntity::fields`, text values). The document is the lines.
pub mod note_fields {
    /// The job whose wake wrote the note, by its name ([`super::jobs`]).
    pub const JOB: &str = "job";
    /// The wake's id in hex (`Woken::wake` of `dispatch.wake`): the run the note goes with.
    pub const WAKE: &str = "wake";
    /// The receipts of the wake's acts, each id in hex, one for each line of the document in the same order,
    /// separated by a line feed; an empty entry for a line that names no act.
    pub const RECEIPTS: &str = "receipts";
    /// For the cleanup and the archive passes: the stored keys in hex of the rows the pass archived, separated by a
    /// line feed. Each comes back by the core's restore.
    pub const ARCHIVED: &str = "archived";
}

/// The predicates of a finding: what kind of thing was found.
pub mod findings {
use core_pack_api::base::register::Name;
    /// Something about the subject changed since the reader last read.
    pub const CHANGE: Name = Name::new("dreamer.finding.change");
    /// Two claims about the subject conflict and nothing has settled them.
    pub const OPEN_CONFLICT: Name = Name::new("dreamer.finding.open_conflict");
    /// A relationship of the owner's has gone quiet.
    pub const QUIET_RELATIONSHIP: Name = Name::new("dreamer.finding.quiet_relationship");
    /// A summary does not fit the rows it was written from.
    pub const SUMMARY_DOES_NOT_FIT: Name = Name::new("dreamer.finding.summary_does_not_fit");
    /// The audit of a sample found what the cheap rules flagged nothing in.
    pub const MISSED_BY_THE_RULES: Name = Name::new("dreamer.finding.missed_by_the_rules");
    pub const ALL: [Name; 5] = [CHANGE, OPEN_CONFLICT, QUIET_RELATIONSHIP, SUMMARY_DOES_NOT_FIT, MISSED_BY_THE_RULES];
}

/// The names of the fields of a suggestion's entity (`NewEntity::fields`, text values).
pub mod suggestion_fields {
    /// What is proposed, in one line.
    pub const WHAT: &str = "what";
    /// Why, in one line.
    pub const WHY: &str = "why";
    /// The verb a yes would start, by its name: named and never called by the pack or its recipes.
    pub const ACT: &str = "act";
    /// The need the suggestion answers, as the fingerprint in hex of who has it and for what: one need has one open
    /// suggestion.
    pub const NEED: &str = "need";
    /// The stored id in hex of the person it is for.
    pub const READER: &str = "reader";
    /// One of [`states`].
    pub const STATE: &str = "state";

    /// The values of [`STATE`].
    pub mod states {
        pub const OPEN: &str = "open";
        pub const TAKEN: &str = "taken";
        pub const DISMISSED: &str = "dismissed";
    }
}

/// The one switch of the Dreamer's model: the key and its positions. The table that gives each position its model and
/// every parameter that goes with it is `src/model.rs`, and no other file of the crate names a model.
pub mod model_switch {
use core_pack_api::base::register::Name;
    /// Which position the Dreamer's model stands in; at the vault. Its value is one of [`POSITIONS`].
    pub const KEY: Name = Name::new("dreamer.model");
    /// The first position, the default.
    pub const FIRST: Name = Name::new("dreamer.model.first");
    /// The second position.
    pub const SECOND: Name = Name::new("dreamer.model.second");
    /// Every position, in order.
    pub const POSITIONS: [Name; 2] = [FIRST, SECOND];
}

/// Its Setting keys beside the model's switch. Every one is NORMAL and at the vault unless its line says otherwise.
pub mod keys {
use core_pack_api::base::register::Name;
    /// The worlds and projects no pass runs at or reads a row of: a list of their ids as hex text, each whole or its
    /// first eight characters or more. Empty: none is refused.
    pub const REFUSED_PLACES: Name = Name::new("dreamer.refused_places");
    /// Whether the jobs wake the Dreamer. Off as the pack ships; the Owner sets it once the Dreamer is admitted.
    pub const WAKES_ON: Name = Name::new("dreamer.wakes.on");
    /// After this many milliseconds a wake starts no new step and lands what is done; it stops no call in flight
    /// and refuses no work.
    pub const WAKE_WRAP_AFTER_MS: Name = Name::new("dreamer.wake.wrap_after_ms");
    /// The last part of a wake, in milliseconds, kept for landing.
    pub const WAKE_LAND_MS: Name = Name::new("dreamer.wake.land_ms");
    /// The units a wake plans to spend before it wraps: a plan and no cap (the line is the guard).
    pub const WAKE_SPEND: Name = Name::new("dreamer.wake.spend");
    /// The units set aside for one child run.
    pub const CHILD_RESERVE: Name = Name::new("dreamer.child.reserve");
    /// What a paid wake does when its line is empty: one of [`super::line_when_empty`].
    pub const LINE_WHEN_EMPTY: Name = Name::new("dreamer.line.when_empty");
    /// New turns after which the continuous wake has work.
    pub const CONTINUOUS_AFTER_TURNS: Name = Name::new("dreamer.continuous.after_turns");
    /// How many spans of the owed list one night takes; the rest stays owed.
    pub const NIGHT_SPANS: Name = Name::new("dreamer.night.spans");
    /// Into how many child runs one night is cut at most.
    pub const NIGHT_PARTITIONS: Name = Name::new("dreamer.night.partitions");
    /// New records after which summaries are asked for again.
    pub const WEAVE_AFTER_RECORDS: Name = Name::new("dreamer.weave.after_records");
    /// The quiet time in milliseconds after which summaries are asked for again.
    pub const WEAVE_QUIET_MS: Name = Name::new("dreamer.weave.quiet_ms");
    /// The longest wait in milliseconds between two weaves while a new record waits (the brief's name and type).
    pub const WEAVE_LONGEST_MS: Name = Name::new("dreamer.weave.longest_ms");
    /// How many in a hundred of the cheap readings and of own-voice summaries a weave checks with the Dreamer's model.
    pub const AUDIT_SAMPLE: Name = Name::new("dreamer.audit.sample");
    /// What the cleanup does with an empty or aged item: one of [`super::cleanup_modes`].
    pub const CLEANUP_MODE: Name = Name::new("dreamer.cleanup.mode");
    /// When an item counts as aged: a map from the item's word to days.
    pub const CLEANUP_AGE: Name = Name::new("dreamer.cleanup.age");
    /// Whether suggestions are made at all.
    pub const SUGGEST_ON: Name = Name::new("dreamer.suggest.on");
    /// How a resident dreams: one of [`super::resident_dreaming`]; at the vault and at the resident's own place.
    pub const RESIDENT_DREAMING: Name = Name::new("dreamer.resident.dreaming");
    // CHOICE[R1-KEYS]: the five numbers the handed code of follow-ups and reminders brings, under `dreamer.stewardship.`.
    /// After this many milliseconds an open task of a human's is followed up with a reminder.
    pub const FOLLOWUP_REMINDER_AFTER_MS: Name = Name::new("dreamer.stewardship.followup.reminder_after_ms");
    /// After this many milliseconds it goes into the owner's digest.
    pub const FOLLOWUP_DIGEST_AFTER_MS: Name = Name::new("dreamer.stewardship.followup.digest_after_ms");
    /// After this many milliseconds it is escalated.
    pub const FOLLOWUP_ESCALATION_AFTER_MS: Name = Name::new("dreamer.stewardship.followup.escalation_after_ms");
    /// The most characters of the promise's own words a reminder quotes.
    pub const REMINDER_QUOTED_CHARS: Name = Name::new("dreamer.stewardship.reminder.quoted_chars");
    /// The most bytes a reminder's wording holds.
    pub const REMINDER_WORDING_BYTES: Name = Name::new("dreamer.stewardship.reminder.wording_bytes");
    /// The most rows ONE PAGE of a pass (`dreamer.pass`) reads; a longer pass is read in pages.
    pub const PASS_ROWS_MAX: Name = Name::new("dreamer.pass.rows_max");
    /// The most bytes of text ONE PAGE of a pass reads (past its first row); a longer pass is read in pages.
    pub const PASS_BYTES_MAX: Name = Name::new("dreamer.pass.bytes_max");
}

/// The keys that a job's declaration alone reads: nine cadences (the weave's job has its own trigger), and the two
/// keys of a reader's digest (the job
/// armed for one reader reads them).
pub mod cadence_keys {
use core_pack_api::base::register::Name;
    /// The owner's own digest: its rhythm (`daily` or `weekly`), its sections and its first moment; at the vault.
    pub const DIGEST_OWN: Name = Name::new("dreamer.digest.own");
    /// Another reader's digest, the same three; at that reader's own place.
    pub const DIGEST_READER: Name = Name::new("dreamer.digest.reader");
    pub const CONTINUOUS_EVERY: Name = Name::new("dreamer.continuous.every");
    pub const NIGHT_EVERY: Name = Name::new("dreamer.night.every");
    pub const CURATE_EVERY: Name = Name::new("dreamer.curate.every");
    pub const PARKED_EVERY: Name = Name::new("dreamer.parked.every");
    pub const ARCHIVE_EVERY: Name = Name::new("dreamer.archive.every");
    pub const CLEANUP_EVERY: Name = Name::new("dreamer.cleanup.every");
    pub const STEWARDSHIP_EVERY: Name = Name::new("dreamer.stewardship.every");
    pub const SUGGEST_EVERY: Name = Name::new("dreamer.suggest.every");
    pub const RESIDENT_EVERY: Name = Name::new("dreamer.resident.every");
}

/// The values of [`keys::LINE_WHEN_EMPTY`].
pub mod line_when_empty {
use core_pack_api::base::register::Name;
    /// The wake parks until the line is raised.
    pub const WAIT: Name = Name::new("dreamer.line.wait");
    /// The wake goes on with a model on the owner's own machine.
    pub const OWN_MACHINE: Name = Name::new("dreamer.line.own_machine");
}

/// The values of [`keys::CLEANUP_MODE`].
pub mod cleanup_modes {
use core_pack_api::base::register::Name;
    /// Archive empty and aged items, each with a way back, and report in a note.
    pub const ACT_AND_REPORT: Name = Name::new("dreamer.cleanup.act_and_report");
    /// List them for the owner first and archive nothing.
    pub const LIST_FIRST: Name = Name::new("dreamer.cleanup.list_first");
}

/// The values of [`keys::RESIDENT_DREAMING`].
pub mod resident_dreaming {
use core_pack_api::base::register::Name;
    /// The resident dreams with its own talking model.
    pub const OWN_MODEL: Name = Name::new("dreamer.resident.own_model");
    /// The resident dreams with the Dreamer's model, in the weave's window.
    pub const DREAMERS_MODEL: Name = Name::new("dreamer.resident.dreamers_model");
    /// The resident does not dream.
    pub const OFF: Name = Name::new("dreamer.resident.off");
}

/// The ten jobs: the two of [`jobs::RECIPES`] are declared and the eight of [`jobs::WAIT_FOR_A_VERB`] are not. Each, when
/// due, calls [`jobs::CALLS`] with the Dreamer (the resident for [`jobs::RESIDENT`]).
pub mod jobs {
use core_pack_api::base::register::Name;
    pub const CONTINUOUS: Name = Name::new("dreamer.continuous");
    pub const NIGHT: Name = Name::new("dreamer.night");
    pub const WEAVE: Name = Name::new("dreamer.weave");
    pub const CURATE: Name = Name::new("dreamer.curate");
    pub const PARKED: Name = Name::new("dreamer.parked");
    pub const ARCHIVE: Name = Name::new("dreamer.archive");
    pub const CLEANUP: Name = Name::new("dreamer.cleanup");
    pub const STEWARDSHIP: Name = Name::new("dreamer.stewardship");
    pub const SUGGEST: Name = Name::new("dreamer.suggest");
    pub const RESIDENT: Name = Name::new("dreamer.resident");
    /// The jobs whose file has a step that calls or reads what no verb of the tree serves today, each with what it
    /// waits for (the file's own section "Waits" says the same): such a job is not declared until they stand.
    pub const WAIT_FOR_A_VERB: [(Name, &str); 8] = [
        (NIGHT, "a thread's audience; a kind for the about lines"),
        (WEAVE, "the writer of a finding (CORE-WRITES-PACK-ROWS)"),
        (CURATE, "consolidate.revert; the writer of a finding (CORE-WRITES-PACK-ROWS)"),
        (PARKED, "consolidate.conflict.page, consolidate.conflict.settle"),
        (ARCHIVE, "consolidate.strength.page, consolidate.archive"),
        (CLEANUP, "a read of a person's minting evidence, of an attempt's pending tries and of the owner's kept mark"),
        (STEWARDSHIP, "a read of a person's routes; the writer of a finding (CORE-WRITES-PACK-ROWS); dispatch.wake"),
        (RESIDENT, "notes.create; the reads of a resident's receipts and health cards under its own Grant"),
    ];
    /// The verb every job calls when due: `agent-dispatch`'s wake (`WakeArgs` in, `Woken` out).
    // NAMES[agent-dispatch]: `dispatch.wake`, as its published names give it.
    pub const CALLS: Name = Name::new("dispatch.wake");
    /// The declared jobs, each with the recipe its wake hands on.
    pub const RECIPES: [(Name, &str); 2] = [(CONTINUOUS, super::files::CONTINUOUS), (SUGGEST, super::files::SUGGEST)];
    /// The kind of the row a wake of a job names as its cause: the Run's row of that one occurrence.
    // NAMES[core-run]: its table and its kind have one name.
    pub const OCCURRENCE: Name = Name::new("run.work");
}

/// The files, by their paths inside the pack's folder: the Dreamer's definition, nine recipes, two programs and the
/// extraction prompt. The table of the Dreamer's model is a fourteenth file of the declaration, rendered from the one
/// table ([`model::FILE`], [`model::table_text`]).
pub mod files {
    pub const DREAMER: &str = "agents/dreamer/AGENT.md";
    pub const CONTINUOUS: &str = "recipes/continuous.md";
    pub const NIGHT: &str = "recipes/night.md";
    pub const WEAVE: &str = "recipes/weave.md";
    pub const CURATE: &str = "recipes/curate.md";
    pub const PARKED: &str = "recipes/parked.md";
    pub const STEWARDSHIP: &str = "recipes/stewardship.md";
    pub const SUGGEST: &str = "recipes/suggest.md";
    pub const RESIDENT: &str = "recipes/resident.md";
    // CHOICE[7670]: the profile is a recipe the night calls for each person, not an eleventh job.
    pub const PROFILE: &str = "recipes/profile.md";
    /// The two programs: closed-form passes that ask no model.
    // CHOICE[DREAM-8]: settling parked conflicts and archiving weak claims are files here; their verbs stay in the
    // consolidation pack.
    pub const CLEANUP: &str = "programs/cleanup.md";
    pub const ARCHIVE: &str = "programs/archive.md";
    /// The instructions of the one coded pass (`dreamer.pass`), the ordinary one and the one over an import: the one
    /// program that asks the model. Pinned beside [`ALL`] by the declaration.
    pub const PASS: &str = "programs/pass.md";
    /// The ONE extraction prompt: every position of the Dreamer's model names it ([`crate::model::ModelRow`]). The
    /// measuring job's file `extraction_prompt.v3.json`, shipped byte for byte: a test holds its SHA-256 to
    /// [`crate::model::EXTRACTION_PROMPT_SHA256`], the digest of the file as measured.
    pub const EXTRACTION_PROMPT: &str = "prompts/extraction_prompt.v3.json";

    /// Every file on disk with its bytes, in the order the declaration pins them.
    pub const ALL: [(&str, &[u8]); 13] = [
        (DREAMER, include_bytes!("../agents/dreamer/AGENT.md")),
        (CONTINUOUS, include_bytes!("../recipes/continuous.md")),
        (NIGHT, include_bytes!("../recipes/night.md")),
        (WEAVE, include_bytes!("../recipes/weave.md")),
        (CURATE, include_bytes!("../recipes/curate.md")),
        (PARKED, include_bytes!("../recipes/parked.md")),
        (STEWARDSHIP, include_bytes!("../recipes/stewardship.md")),
        (SUGGEST, include_bytes!("../recipes/suggest.md")),
        (RESIDENT, include_bytes!("../recipes/resident.md")),
        (PROFILE, include_bytes!("../recipes/profile.md")),
        (CLEANUP, include_bytes!("../programs/cleanup.md")),
        (ARCHIVE, include_bytes!("../programs/archive.md")),
        (EXTRACTION_PROMPT, include_bytes!("../prompts/extraction_prompt.v3.json")),
    ];
}

/// The agent the pack brings: the Dreamer, by its name under the pack's own, and what it may call.
pub mod agent {
use core_pack_api::base::register::Name;
    pub const DREAMER: Name = Name::new("dreamer.dreamer");
    /// The name people see.
    pub const LABEL: &str = "Dreamer";

    /// Every verb a file of the pack tells the Dreamer to call, with the power it is called under and where its owner
    /// publishes it. A power of a pack's verb is the verb's own name; the core's verbs sit under the core's powers.
    /// The Dreamer's Grant is the powers of this list and of [`WITHIN`]: it holds no power to delete, to erase or to send.
    // NEED[CORE-WRITES-PACK-ROWS]: the core's power `memory.write` opens eighteen core verbs today at every place a
    // Grant reaches (Memory's six writes of a row of any kind, nine moves of a place's people, three of a project),
    // not the three writes of this list alone. The declaration claims no narrowing the core does not give: the
    // Dreamer's definition holds it to its own kinds in words, until a kind can say who writes it.
    pub const CALLS: [(&str, &str, &str); 32] = [
        ("dreamer.pass", "dreamer.pass", "this pack"),
        ("setting.read", "memory.read", "the core's Setting verbs"),
        ("memory.search", "memory.read", "the core's Memory verbs"),
        ("memory.read_row", "memory.read", "the core's Memory verbs"),
        ("memory.read_by_kind", "memory.read", "the core's Memory verbs"),
        ("memory.read_document", "memory.read", "the core's Memory verbs"),
        ("pack.list_catalogue", "memory.read", "the core's pack verbs"),
        ("memory.put_entity", "memory.write", "the core's Memory verbs"),
        ("memory.edit_document", "memory.write", "the core's Memory verbs"),
        ("memory.state_claim", "memory.write", "the core's Memory verbs"),
        ("memory.archive", "memory.archive", "the core's Memory verbs"),
        ("dispatch.wake", "dispatch.wake", "agent-dispatch's published names"),
        ("dispatch.spawn", "dispatch.spawn", "agent-dispatch's published names"),
        ("extract.owed.page", "extract.owed.page", "claim-extraction's published names"),
        ("extract.candidates", "extract.candidates", "claim-extraction's published names"),
        ("extract.owed.done", "extract.owed.done", "claim-extraction's published names"),
        ("summary.request", "summary.request", "span-summary's published names"),
        ("summary.read", "summary.read", "span-summary's published names"),
        ("summary.covers", "summary.covers", "span-summary's published names"),
        ("notes.review.next", "notes.review.next", "notes' published names"),
        ("notes.review.record", "notes.review.record", "notes' published names"),
        ("notes.create", "notes.create", "notes' published names"),
        ("tasks.list", "tasks.list", "tasks' published names"),
        ("tasks.get", "tasks.get", "tasks' published names"),
        // The one step that calls it finishes a task GIVEN TO THE DREAMER (the definition's rule 18). No step
        // finishes a person's task: stewardship drafts. A test holds the verb to that one section.
        ("tasks.finish", "tasks.finish", "tasks' published names"),
        ("commitments.get_due", "commitments.get_due", "commitments' published names"),
        // NAMES[memory-consolidation]: no names page yet; these are the verbs its brief's section 2 declares.
        ("consolidate.settle", "consolidate.settle", "memory-consolidation's brief, section 2"),
        ("consolidate.conflict.page", "consolidate.conflict.page", "memory-consolidation's brief, section 2"),
        ("consolidate.conflict.settle", "consolidate.conflict.settle", "memory-consolidation's brief, section 2"),
        ("consolidate.strength.page", "consolidate.strength.page", "memory-consolidation's brief, section 2"),
        ("consolidate.archive", "consolidate.archive", "memory-consolidation's brief, section 2"),
        ("consolidate.revert", "consolidate.revert", "memory-consolidation's brief, section 2"),
    ];

    /// Verbs a file names and never tells the Dreamer to call: the act a yes would start (the `act` field of a
    /// suggestion) and the way an archived row comes back. None is in [`CALLS`].
    pub const NAMED_NEVER_CALLED: [&str; 4] = ["channels.send", "pack.install", "setting.set", "memory.restore"];

    /// Powers of calls no file names: those a verb of [`CALLS`] makes inside the Dreamer's act (every holder on the way
    /// narrows such a call, so the Dreamer holds them too), and the read its own seat finds its wakes by. Each with
    /// what makes the call.
    pub const WITHIN: [(&str, &str); 6] = [
        ("model.offers", "the fence of dreamer.pass and of extract.candidates"),
        ("model.bind", "dreamer.pass and extract.candidates"),
        ("model.generate.unkept", "dreamer.pass and extract.candidates"),
        ("model.attempt.free.unkept", "the walk of model.generate.unkept"),
        ("resolve.bind_name", "consolidate.settle, for a subject a claim names"),
        ("dispatch.inbox", "the seat of the Dreamer, for its own wakes"),
    ];

    /// The Dreamer's Grant: the powers of [`CALLS`] and of [`WITHIN`], each once.
    pub fn powers() -> std::collections::BTreeSet<Name> {
        let called = CALLS.iter().map(|(_, power, _)| power);
        called.chain(WITHIN.iter().map(|(power, _)| power)).map(|power| Name::new(power)).collect()
    }
}
