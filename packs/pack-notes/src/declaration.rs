//! The declaration of the notes pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, HOOK_SEALED_HEAD, PACK, jobs, keys, kinds, leans_on, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{DAY_MS, JobDecl, Trigger, When};
use core_pack_api::decls::setting::{AbsentEnd, ChangeHook, CompareRule, KeyDecl, PlaceKind, Sync, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, KindDecl, ReaderRule, Shape};
use core_pack_api::declaration::run_before;
use core_pack_api::{
    BodyForm, BoundVerbDecl, Declaration, EffectDecl, EventShape, FileDecl, GrantAsked, HookAt,
    HookDecl, OutcomeKind, RolePreset, Undo, VerbDecl, VerbPattern, VerbSelector, Version,
};
use core_pack_api::{Citation, VerbMark};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 20, 0);

/// The text for models that says what the pack is for and what each kind of note is. The core stores and hashes it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The word a Setting by kind holds while nobody set it: the kind's own default stands.
pub const AS_THE_KIND_SAYS: &str = "kind";

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.bound_verbs = vec![BoundVerbDecl {
        verb: verbs::RELAY_STOP,
        binding_kind: Name::new("talk.relay.binding"),
        event: Some(EventShape::Bare),
    }];
    d.keys = declared_keys();
    // Each runs once per vault: on the home machine, and a run whose lease ran out may be taken again.
    d.jobs = vec![
        JobDecl::new(jobs::AGE, When::Setting(keys::AGE_EVERY)).on_the_home_machine().may_be_taken_again(),
        JobDecl::new(jobs::TOMBSTONE_REVIEW, When::Setting(keys::TOMBSTONE_REVIEW_EVERY)).on_the_home_machine().may_be_taken_again(),
    ];
    // The head of a sealed note does not move: the hook runs before the two verbs of `document-editing` that move it.
    // (The second hook of the design, on an edit across a cited span, is not declared: see `brief_citation`.)
    let moves_the_head = VerbSelector {
        verbs: vec![
            VerbPattern::Exact(leans_on::DOCUMENTS_EDIT),
            VerbPattern::Exact(leans_on::DOCUMENTS_WRITE_WHOLE),
            VerbPattern::Exact(leans_on::DOCUMENTS_ACCEPT),
            VerbPattern::Exact(leans_on::DOCUMENTS_UNDO_ACCEPT),
        ],
        keys: Vec::new(),
    };
    d.hooks = vec![HookDecl { name: HOOK_SEALED_HEAD, at: HookAt::Before(moves_the_head), actors: Vec::new(), priority: 0, outcomes: vec![OutcomeKind::Continue, OutcomeKind::Skip] }];
    d.ports_filled = vec![leans_on::BOARD_SECTION, leans_on::ARTIFACTS_KIND];
    d.words.error_words = words::ALL.to_vec();
    d.words.role_presets = role_presets();
    // The Grant the pack asks for itself: its two jobs, the entries only the core calls, `notes.diary.read` (its body's
    // call of `notes.locked_access.record` is judged for the caller and for the pack), and the core's read power
    // (an entry's view is narrowed by the pack's own Grant; without it a job and a filler are shown no row of Memory's).
    d.grant_asked = GrantAsked {
        powers: [
            jobs::AGE,
            jobs::TOMBSTONE_REVIEW,
            verbs::DIARY_READ,
            verbs::BOARD_SECTION,
            verbs::ARTIFACT_VERSIONS,
            verbs::ARTIFACT_UNITS,
            verbs::ARTIFACT_CARRY,
            verbs::ARTIFACT_FILE,
            verbs::ARTIFACT_PIN,
            powers::READ,
            run_before(&leans_on::DOCUMENTS_EDIT),
            run_before(&leans_on::DOCUMENTS_WRITE_WHOLE),
            run_before(&leans_on::DOCUMENTS_ACCEPT),
            run_before(&leans_on::DOCUMENTS_UNDO_ACCEPT),
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.verb_marks = vec![
        (verbs::LIST, VerbMark::ListsRows),
        (verbs::LIST, VerbMark::ReadBesideOnTheGatesThread),
        (verbs::BRIEF_VIEW, VerbMark::ReadBeside),
        (verbs::KINDS, VerbMark::ReadBeside),
        (verbs::CITATIONS, VerbMark::ReadBeside),
        (verbs::REVIEW_NEXT, VerbMark::ReadBeside),
        (verbs::EDIT_REQUEST, VerbMark::AsksLiveAgent),
        (verbs::EDIT_REQUEST_READ, VerbMark::ReadBeside),
        (verbs::EDIT_REQUEST_LIST, VerbMark::ReadBeside),
        (verbs::SUGGESTION_LIST, VerbMark::ReadBeside),
        (verbs::HEAD_READ, VerbMark::ReadBeside),
        (verbs::ATTACHMENT_VIEW, VerbMark::ReadBeside),
    ];
    let as_a_note = |kind| (kind, Citation::As("no".to_string()));
    d.cited = [kinds::NOTE, kinds::PRIVATE_NOTE].map(as_a_note).to_vec();
    d
}

/// A note is an Entity with a text document, found by words and by its text vector. A note for
/// its writer alone is of the second kind, which only its holders read and no shared index holds.
/// What hangs on a note is a row of the pack's own table keyed by the note's stored id, read by
/// its readers, and goes with the note.
fn declared_kinds() -> Vec<KindDecl> {
    let mut note = KindDecl::new(kinds::NOTE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    note.indexed.words = true;
    note.indexed.vector = true;
    note.erased_with = vec![
        kinds::SEAL,
        kinds::CITATION,
        kinds::REVIEW,
        kinds::AGED,
        kinds::RELAY_EVIDENCE,
        kinds::READS_CLEARED,
        KIND_LINEAGE,
        KIND_ARCHIVE_MARK,
    ];
    note.erased_with.extend(kinds::COLLAB);
    // A note put for its writer alone: read by its holders (Memory names the writer at the birth), so in no shared index.
    let mut private_note = KindDecl::new(kinds::PRIVATE_NOTE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }).read_by(ReaderRule::Holders);
    private_note.erased_with = note.erased_with.clone();
    let hangs_on_its_note = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let mut declared = vec![
        note.both_stand(),
        private_note.both_stand(),
        KindDecl::new(kinds::KIND, kinds::KIND, Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace)
            .both_stand(),
        hangs_on_its_note(kinds::SEAL),
        hangs_on_its_note(kinds::RELAY_EVIDENCE),
        hangs_on_its_note(kinds::CITATION),
        hangs_on_its_note(kinds::REVIEW).both_stand(),
        // Read while its note is archived: written from its note, narrowed by its note's readers.
        hangs_on_its_note(kinds::AGED),
        // The Gate's own row of a recorded read: written from its note, narrowed by its note's readers.
        hangs_on_its_note(kinds::READ_RECORD),
        hangs_on_its_note(kinds::READS_CLEARED),
    ];
    declared.extend(kinds::COLLAB.map(hangs_on_its_note));
    declared
}

/// The verbs. Each acts at the call's place and shows only to the caller.
fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let work = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &fx);
    let by = |verb: Name| Undo::ByVerb { verb };
    // A job's verb: its firing is the pack's own act; a call by hand is cut to the call's place.
    let job = |name: Name, undo: Undo| VerbDecl::write(name, form::CORE_FRAME, form::COUNTED, classes::REVERSIBLE_WORK, undo, &fx);
    // Who reads a note reads what was asked and suggested about it; who edits a note settles a suggestion.
    let under = |power: Name, verb: VerbDecl| VerbDecl { power, ..verb };
    let beside_a_note = |name: Name, asked: Name, answer: Name| {
        under(verbs::BRIEF_VIEW, VerbDecl::read(name, asked, answer))
    };
    let artifact = |name: Name, operation: Name, asked: Name, answer: Name| VerbDecl::read(name, asked, answer).filling(leans_on::ARTIFACTS_KIND, operation);
    vec![
        work(verbs::CREATE, form::CREATE_ARGS, form::CREATED, by(verbs::ARCHIVE)),
        // Taken back by an edit to the text before it, which stays readable at its pin.
        work(verbs::EDIT, form::EDIT_ARGS, form::EDITED, by(verbs::EDIT)),
        work(
            verbs::RELAY_STOP,
            form::RELAY_STOP_ARGS,
            form::RELAY_STOPPED,
            Undo::Unstated,
        ),
        // A seal is set once and is not taken off: a later change of the text is a fork.
        work(verbs::SEAL, form::NOTE_NAMED, form::NOTE_STATE, Undo::OneWay),
        // A granted seal: held by the Owner and whoever a Grant names for it at the note's place (in no role preset).
        work(verbs::APPROVE, form::NOTE_NAMED, form::NOTE_STATE, Undo::OneWay),
        work(verbs::ARCHIVE, form::NOTE_NAMED, form::NOTE_STATE, by(verbs::RESTORE)),
        work(verbs::RESTORE, form::NOTE_NAMED, form::NOTE_STATE, by(verbs::ARCHIVE)),
        work(verbs::CITE, form::CITE_ARGS, form::CITED, by(verbs::UNCITE)),
        work(verbs::UNCITE, form::UNCITE_ARGS, form::NOTE_NAMED, by(verbs::CITE)),
        VerbDecl::read(verbs::BRIEF_VIEW, form::NOTE_NAMED, form::BRIEF_VIEW),
        VerbDecl {
            power: verbs::BRIEF_VIEW,
            ..VerbDecl::read(verbs::CITATIONS, form::NOTE_NAMED, form::BRIEF_VIEW)
        },
        // The one door to an archived note's words, recorded: the tombstone review counts its rows (FIX 2419).
        VerbDecl::read(verbs::ARCHIVED_VIEW, form::NOTE_NAMED, form::BRIEF_VIEW).logged_in(kinds::READ_RECORD),
        VerbDecl::read(verbs::DIARY_READ, form::DIARY_READ_ARGS, form::DIARY_READ),
        // `logged_in` records EVERY answered call, so no read that opens notes carries it: where
        // the log is on, the open of a locked note calls this one, under the open's own power.
        VerbDecl {
            power: verbs::DIARY_READ,
            ..VerbDecl::read(
                verbs::LOCKED_ACCESS_RECORD,
                form::DIARY_READ_ARGS,
                form::NOTE_NAMED,
            )
        }
        .logged_in(kinds::READ_RECORD),
        VerbDecl::read(verbs::DIARY_READS, form::NOTE_NAMED, form::READ_RECORDS),
        // Clearing a note's access log deletes its recorded opens: one-way, for its writer alone.
        work(
            verbs::DIARY_CLEAR_READS,
            form::NOTE_NAMED,
            form::DIARY_READS_CLEARED,
            Undo::OneWay,
        ),
        VerbDecl::read(verbs::REVIEW_NEXT, form::REVIEW_NEXT_ARGS, form::NOTES_FOR_REVIEW),
        // A newer review replaces the one before it.
        work(verbs::REVIEW_RECORD, form::REVIEW_ARGS, form::NOTE_NAMED, by(verbs::REVIEW_RECORD)),
        work(verbs::PAD_OPEN, form::PAD_OPEN_ARGS, form::PAD_STATE, by(verbs::ARCHIVE)),
        // A line is taken back by marking it scratch.
        work(verbs::PAD_LINE, form::PAD_LINE_ARGS, form::PAD_STATE, by(verbs::PAD_MARK)),
        work(verbs::PAD_MARK, form::PAD_MARK_ARGS, form::PAD_STATE, by(verbs::PAD_MARK)),
        VerbDecl::read(verbs::PAD_RECALL, form::PAD_RECALL_ARGS, form::PAD_RECALLED),
        work(verbs::KIND_REGISTER, form::KIND_ARGS, form::KIND_NAMED, by(verbs::KIND_ARCHIVE)),
        work(verbs::KIND_ARCHIVE, form::KIND_NAMED, form::KIND_NAMED, by(verbs::KIND_REGISTER)),
        VerbDecl {
            power: verbs::CREATE,
            ..VerbDecl::read(verbs::KIND_LIST, form::NOTHING, form::KINDS)
        },
        VerbDecl {
            power: verbs::CREATE,
            ..VerbDecl::read(verbs::KINDS, form::NOTHING, form::KINDS)
        },
        VerbDecl::read(verbs::TOMBSTONE_PROPOSED, form::NOTHING, form::PROPOSED),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::NOTES),
        VerbDecl::read(verbs::FIND, form::FIND_ARGS, form::FOUND),
        work(verbs::EDIT_REQUEST, form::EDIT_REQUEST_ARGS, form::EDIT_REQUEST_NAMED, Undo::Unstated),
        beside_a_note(verbs::EDIT_REQUEST_READ, form::EDIT_REQUEST_NAMED, form::EDIT_REQUEST_VIEW),
        beside_a_note(verbs::EDIT_REQUEST_LIST, form::EDIT_REQUEST_LIST_ARGS, form::EDIT_REQUESTS),
        work(verbs::EDIT_REQUEST_ANSWER, form::EDIT_REQUEST_ANSWER_ARGS, form::EDIT_REQUEST_NAMED, Undo::Unstated),
        under(verbs::EDIT, work(verbs::EDIT_REQUEST_APPLY, form::EDIT_REQUEST_APPLY_ARGS, form::DOCUMENT_EDITED, by(verbs::EDIT))),
        work(verbs::SUGGEST, form::SUGGEST_ARGS, form::SUGGESTION_NAMED, by(verbs::SUGGESTION_REJECT)),
        beside_a_note(verbs::SUGGESTION_LIST, form::SUGGESTION_LIST_ARGS, form::SUGGESTIONS),
        under(verbs::EDIT, work(verbs::SUGGESTION_ACCEPT, form::SUGGESTION_NAMED, form::DOCUMENT_EDITED, by(verbs::EDIT))),
        // A suggestion let go is made again as a new one.
        under(verbs::EDIT, work(verbs::SUGGESTION_REJECT, form::SUGGESTION_REJECT_ARGS, form::SUGGESTION_NAMED, by(verbs::SUGGEST))),
        under(verbs::SUGGEST, work(verbs::SUGGESTION_WITHDRAW, form::SUGGESTION_NAMED, form::SUGGESTION_NAMED, by(verbs::SUGGEST))),
        beside_a_note(verbs::HEAD_READ, form::NOTE_NAMED, form::NOTE_HEAD),
        beside_a_note(verbs::ATTACHMENT_VIEW, form::ATTACHMENT_ARGS, form::ATTACHMENT_VIEW),
        // The jobs' verbs. An archive by time is undone note by note with `notes.restore`; a proposal names no way back.
        job(jobs::AGE, by(verbs::RESTORE)),
        job(jobs::TOMBSTONE_REVIEW, Undo::Unstated),
        VerbDecl::read(verbs::BOARD_SECTION, form::SECTION_REQUEST, form::SECTION_ANSWER).filling(leans_on::BOARD_SECTION, leans_on::BOARD_SECTION_FILL),
        artifact(verbs::ARTIFACT_VERSIONS, leans_on::ARTIFACTS_VERSIONS, form::ARTIFACT_ASKED, form::ARTIFACT_VERSIONS),
        artifact(verbs::ARTIFACT_UNITS, leans_on::ARTIFACTS_UNITS, form::VERSION_ASKED, form::ARTIFACT_UNITS),
        artifact(verbs::ARTIFACT_CARRY, leans_on::ARTIFACTS_CARRY, form::CARRY_ASKED, form::CARRIED),
        artifact(verbs::ARTIFACT_FILE, leans_on::ARTIFACTS_FILE, form::VERSION_ASKED, form::FILE_MADE),
        artifact(verbs::ARTIFACT_PIN, leans_on::ARTIFACTS_PIN, form::VERSION_ASKED, form::PINNED),
    ]
}

/// The Setting keys: every number the old code held as a constant, with today's value as its default. All NORMAL.
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, default: i64| KeyDecl::new(name, Value::Int(default), Value::Int(default), CompareRule::NotComparable);
    // CHOICE[NOTE-G1]: the three keys of a kind are Settings at the kind's row; the vault's value stands for a kind with none.
    let by_kind = |key: KeyDecl| key.at(&[PlaceKind::Vault, PlaceKind::Row]).rows_of(&[kinds::KIND]).sync(Sync::Install);
    let word = |name: Name| KeyDecl::new(name, Value::Text(AS_THE_KIND_SAYS.into()), Value::Text(AS_THE_KIND_SAYS.into()), CompareRule::NotComparable);
    let cadence = |name: Name, job: Name, days: u64| {
        let every = Trigger::Every { period_ms: days * DAY_MS, first: None }.to_value();
        KeyDecl::new(name, every.clone(), every, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![job], waits_cleared: Vec::new() })
    };
    let pad = [PlaceKind::Vault, PlaceKind::Person];
    vec![
        by_kind(word(keys::KIND_EXTRACTION)),
        by_kind(word(keys::KIND_LEVEL)),
        // Days; unset: the kind's own time, and a kind with none is not archived by time.
        by_kind(KeyDecl::new(keys::KIND_ARCHIVE_AFTER, Value::Absent, Value::Int(1), CompareRule::SmallerIsStricter).absent(AbsentEnd::Loosest, ValueType::Int)),
        by_kind(word(keys::KIND_SEAL)),
        // No floor: an agent's own note may be as short as it likes until somebody sets one.
        KeyDecl::new(
            keys::AUTO_MIN_CHARS,
            Value::Absent,
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
        cadence(keys::AGE_EVERY, jobs::AGE, 7),
        // The old review ran once a calendar month; a cadence is a period here: 30 days.
        cadence(keys::TOMBSTONE_REVIEW_EVERY, jobs::TOMBSTONE_REVIEW, 30),
        int(keys::TOMBSTONE_PROPOSE_AFTER, 2),
        // Off, and off where the value cannot be read. A value at a note's own row is that note's
        // alone: the choice of whoever locked it. (A value at a pack's row stays on the machine it
        // was set on, so the key does too.)
        KeyDecl::new(
            keys::LOCKED_ACCESS_LOG,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Row])
        .rows_of(&[kinds::NOTE, kinds::PRIVATE_NOTE])
        .sync(Sync::Install),
        // No cap: a cap on a note's length stands before no loss. A holder of the key may set one.
        KeyDecl::new(keys::NOTE_MAX_BYTES, Value::Absent, Value::Int(0), CompareRule::SmallerIsStricter).absent(AbsentEnd::Loosest, ValueType::Int).at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]),
        KeyDecl::new(
            keys::START_CONDUCT,
            Value::Text("first".into()),
            Value::Text("each".into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Person]),
        KeyDecl::new(
            keys::START_CHARTER,
            Value::Text("first".into()),
            Value::Text("each".into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Person]),
        int(keys::PAD_NEWEST_WHOLE, 8).at(&pad),
        int(keys::PAD_FOLDED_SHOWN, 16).at(&pad),
        int(keys::PAD_FOLD_WORDS, 6).at(&pad),
        int(keys::PAD_RECALL_LINES, 16).at(&pad),
        // B9: an unbounded `notes.list {}` read every note of the place, one head read each, and answered them all.
        int(keys::LIST_COUNT_DEFAULT, 64).at(&pad),
        int(keys::LIST_COUNT_MAX, 512).at(&pad),
    ]
}

/// A member and a delegate (the resident agent's role) write and read notes and pads, find and list them; an admin also registers kinds
/// and reads the review's proposals. `notes.diary.read` and the Dreamer's two verbs are in no preset: each is given by a Grant that names it.
fn role_presets() -> Vec<RolePreset> {
    let member = [
        verbs::CREATE,
        verbs::EDIT,
        verbs::SEAL,
        verbs::ARCHIVE,
        verbs::RESTORE,
        verbs::CITE,
        verbs::UNCITE,
        verbs::BRIEF_VIEW,
        verbs::ARCHIVED_VIEW,
        verbs::DIARY_READS,
        verbs::DIARY_CLEAR_READS,
        verbs::PAD_OPEN,
        verbs::PAD_LINE,
        verbs::PAD_MARK,
        verbs::PAD_RECALL,
        verbs::LIST,
        verbs::FIND,
        verbs::EDIT_REQUEST,
        verbs::EDIT_REQUEST_ANSWER,
        // Also the power of `notes.suggestion.withdraw`: a preset names powers, not verbs.
        verbs::SUGGEST,
    ];
    let admin = member.iter().cloned().chain([verbs::KIND_REGISTER, verbs::KIND_ARCHIVE, verbs::TOMBSTONE_PROPOSED]).collect();
    vec![
        RolePreset { role: roles::MEMBER, powers: member.to_vec() },
        RolePreset { role: roles::DELEGATE, powers: member.to_vec() },
        RolePreset { role: roles::ADMIN, powers: admin },
    ]
}
