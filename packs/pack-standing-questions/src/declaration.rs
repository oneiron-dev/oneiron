//! The declaration of the standq pack: everything the core carries it by. Data only.

use crate::{PACK, effects, form_names as form, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_LINEAGE, TABLE_CLAIM, TABLE_ENTITY};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values of the keys, read from the old code (paths relative to the old repository; `Q/` is
/// `crates/oneiron/src/llm/decision/questions/`).
pub mod defaults {
    /// `Q/refresh.rs` line 73, `FAILED_REFRESH_HOLD_SECS`.
    pub const REFRESH_RETRY_SECONDS: i64 = 300;
    /// `Q/artifact_refresh.rs` line 53, `ASK_DEADLINE`.
    pub const ASK_DEADLINE_SECONDS: i64 = 300;
    /// The refresh's cadence: one day (the brief's section 2: "one day, at night"). A wall time names a zone, and the
    /// vault's zone is the Owner's: he sets the key to a wall time at night in his zone (`Trigger::Civil`); the
    /// default runs every day from the install.
    pub const REFRESH_EVERY_MS: u64 = 86_400_000;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = [effects::QUESTION_ROWS, effects::ANSWERS, effects::LABEL_ROWS].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![
        JobDecl::new(verbs::REFRESH, When::Setting(keys::REFRESH_EVERY)).on_the_home_machine().may_be_taken_again(),
        JobDecl::new(verbs::CLOSE, When::PerArming).at_its_subject().under_power(verbs::CLOSE).on_the_home_machine().may_be_taken_again(),
    ];
    d.words = Words { purposes: Vec::new(), receipt_words: words::RECEIPTS.to_vec(), error_words: words::ERRORS.to_vec(), role_presets: role_presets() };
    // The Grant it asks for itself: its two jobs and the core's read (the brief's section 2). A refresh by hand runs
    // under its caller; the job's run reads under this Grant at the vault's level.
    d.grant_asked = GrantAsked { powers: [verbs::REFRESH, verbs::CLOSE, core_pack_api::decls::grant::powers::READ].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds. What a person wrote of a version is an entity of Memory's with claims about it (the lead's ruling
/// SQ2-1 a); its ids, selectors, states and moments are rows of the pack's own tables written from that entity, read
/// by its readers. The first version's entity is the question: an erase of it takes the version rows and the head
/// keyed under it, every later version's entity (written from it) and the rows written from those.
pub fn declared_kinds() -> Vec<KindDecl> {
    let mut question = KindDecl::new(kinds::QUESTION, TABLE_ENTITY, Shape::Entity { document: None });
    question.indexed.words = true;
    question.erased_with = vec![kinds::VERSION, kinds::HEAD, KIND_LINEAGE];
    let fact = |name| KindDecl::new(name, TABLE_CLAIM, Shape::Claim);
    let beside = |name: Name| KindDecl::new(name.clone(), name, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    vec![
        question,
        beside(kinds::VERSION),
        beside(kinds::HEAD),
        fact(kinds::ANSWER_TYPE),
        fact(kinds::OPTION),
        fact(kinds::YES_IF_ALL),
        fact(kinds::NO_IF_ANY),
        fact(kinds::NOT_A_REASON_TO_SAY_NO),
        fact(kinds::ANSWER),
        KindDecl::new(kinds::LABEL, kinds::TABLE_LABEL, Shape::Table).read_by(ReaderRule::ReadersOfSources),
        KindDecl::new(kinds::WINDOW, kinds::TABLE_WINDOW, Shape::Table).read_by(ReaderRule::ReadersOfSources),
    ]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let question = [effects::QUESTION_ROWS];
    let answers = [effects::ANSWERS];
    let labels = [effects::LABEL_ROWS];
    let by = |verb| Undo::ByVerb { verb };
    vec![
        VerbDecl::read(verbs::READ, form::QUESTION_ASKED, form::QUESTION_SHOWN),
        VerbDecl::read(verbs::LIST, form::NOTHING, form::QUESTIONS_SHOWN),
        VerbDecl::read(verbs::LABELS, form::LABELS_ASKED, form::LABELS_SHOWN),
        VerbDecl::write(verbs::CREATE, form::QUESTION_AUTHORED, form::QUESTION_WRITTEN, REVERSIBLE_WORK, by(verbs::END), &question),
        VerbDecl::write(verbs::EDIT, form::QUESTION_EDITED, form::QUESTION_WRITTEN, REVERSIBLE_WORK, by(verbs::EDIT), &question),
        VerbDecl::write(verbs::PAUSE, form::QUESTION_NAMED, form::QUESTION_WRITTEN, REVERSIBLE_WORK, by(verbs::RESUME), &question),
        VerbDecl::write(verbs::RESUME, form::QUESTION_NAMED, form::QUESTION_WRITTEN, REVERSIBLE_WORK, by(verbs::PAUSE), &question),
        VerbDecl::write(verbs::END, form::QUESTION_NAMED, form::QUESTION_WRITTEN, REVERSIBLE_WORK, by(verbs::RESUME), &question),
        // Money leaves only through the nested typed decision (G9): declared with it when the core has it.
        VerbDecl::write(verbs::ASK, form::ASK_ASKED, form::ASK_DONE, REVERSIBLE_WORK, by(verbs::WITHDRAW), &answers),
        VerbDecl::write(verbs::WITHDRAW, form::WITHDRAW_ASKED, form::WITHDRAWN, REVERSIBLE_WORK, by(verbs::ASK), &answers),
        VerbDecl::write(verbs::REFRESH, form::NOTHING, form::REFRESH_DONE, REVERSIBLE_WORK, by(verbs::WITHDRAW), &answers),
        // The brief says OneWay; a job whose verb declares itself one-way asks at every firing (the lead's ruling 1),
        // and no verb of this pack takes a closed window back: Unstated (L2 for the lead).
        VerbDecl::write(verbs::CLOSE, form::NOTHING, form::WINDOW_CLOSED, REVERSIBLE_WORK, Undo::Unstated, &labels),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    use crate::unit_context::{NEIGHBOURS_DEFAULT, NEIGHBOUR_SCAN_DEFAULT, SOURCE_BYTES_DEFAULT};
    let vault = [PlaceKind::Vault];
    let int = |n: i64| Value::Int(n);
    let whole = |name, n: i64| KeyDecl::new(name, int(n), int(n), CompareRule::NotComparable).at(&vault);
    let nightly = Trigger::Every { period_ms: defaults::REFRESH_EVERY_MS, first: None }.to_value();
    vec![
        KeyDecl::new(keys::REFRESH_EVERY, nightly.clone(), nightly, CompareRule::NotComparable)
            .at(&vault)
            .on_change(ChangeHook { jobs_armed_again: vec![verbs::REFRESH], waits_cleared: Vec::new() }),
        whole(keys::REFRESH_RETRY, defaults::REFRESH_RETRY_SECONDS),
        whole(keys::ASK_DEADLINE, defaults::ASK_DEADLINE_SECONDS),
        whole(keys::ASK_NEIGHBOURS, NEIGHBOURS_DEFAULT as i64),
        whole(keys::ASK_NEIGHBOUR_SCAN, NEIGHBOUR_SCAN_DEFAULT as i64),
        whole(keys::ASK_SOURCE_BYTES, SOURCE_BYTES_DEFAULT as i64),
    ]
}

/// A member holds every verb but the two the core alone starts (the brief's section 2).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::MEMBER;
    let powers = vec![
        verbs::READ,
        verbs::LIST,
        verbs::LABELS,
        verbs::CREATE,
        verbs::EDIT,
        verbs::PAUSE,
        verbs::RESUME,
        verbs::END,
        verbs::ASK,
        verbs::WITHDRAW,
        verbs::REFRESH,
    ];
    vec![RolePreset { role: MEMBER, powers }]
}
