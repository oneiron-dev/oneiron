//! The declaration of the judge pack (brief section 2; REWRITE of the old `D/mod.rs`: the seats, thresholds and
//! dials built from host config are the Settings below; the fit is a row made by a job). Data only.

use crate::forms::names as form;
use crate::{EFFECT_FIT_ROWS, JOB_FIT_RUN, PACK, keys, kinds, model_forms, rungs, verbs, words};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The default cadence of the fit: once a day.
pub const DAY_MS: u64 = 86_400_000;

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's numbers (old `crates/oneiron-store/src/model_decision/`, `R/ladder/`, `D/notes.rs`), each the default its
/// key gets when something reads it. Of these keys `judge.side.ask_up_permille` is declared: the walk of a start's
/// judgment weighs by it. The others are not: a key that nothing reads is not declared (the guide, part 3), and what
/// reads them is the entry that fills `checkin.sure_model` (need G1).
pub mod defaults {
    /// `judge.side.more_thought_permille` (old threshold row of the "think more" side reading, 0.277).
    pub const MORE_THOUGHT_PERMILLE: i64 = 277;
    /// `judge.side.ask_up_permille` (old person threshold row, 0.9).
    pub const ASK_UP_PERMILLE: i64 = 900;
    /// `judge.band.*` (old `DecisionBand::default`, 0.35 and 0.65).
    pub const BAND_LOW_PERMILLE: i64 = 350;
    pub const BAND_HIGH_PERMILLE: i64 = 650;
    /// Whether an answer inside the band steps up (old `BandMode`: today's policy is built with `Shadow`, old
    /// `crates/oneiron-store/src/model_decision/policy.rs`). The key the entry declares for it gets this default.
    pub const BAND_ENFORCED: bool = false;
    /// `judge.options.max` (old bound of options one read takes).
    pub const OPTIONS_MAX: i64 = 64;
    /// `judge.tournament.chunk_min` (old `MIN_TOURNAMENT_CHUNK_OPTIONS`).
    pub const TOURNAMENT_CHUNK_MIN: i64 = 2;
    /// `judge.question.text_max_bytes` (old `MAX_DECISION_QUESTION_TEXT_BYTES`).
    pub const QUESTION_TEXT_MAX_BYTES: i64 = 16_384;
    /// `judge.state.max_bytes` (old `MAX_DECISION_STATE_BYTES`).
    pub const STATE_MAX_BYTES: i64 = 65_536;
    /// `judge.score_level.max_bytes`.
    pub const SCORE_LEVEL_MAX_BYTES: i64 = 256;
    /// `judge.note.budget_ms` (old `D/notes.rs`).
    pub const NOTE_BUDGET_MS: i64 = 3_000;
    /// `judge.note.task_max_bytes`.
    pub const NOTE_TASK_MAX_BYTES: i64 = 2_048;
}

/// "Enough" labelled answers for a fit.
// CHOICE[fit-pairs]: "enough" labelled answers is 50 until a Setting is ruled (brief section 9).
pub const FIT_PAIRS_ENOUGH: usize = 50;

/// The rungs tried by default, in order (brief section 2: the precision rung is in the list only when named).
pub const DEFAULT_RUNGS: [&str; 5] = [rungs::RULE, rungs::HEAD, rungs::DECISION_WIRE, rungs::LABEL_READ, rungs::LARGE];

/// Why a fit does not travel.
pub const FIT_STAYS: &str = "a fit is made by the home machine's job from the label rows that machine holds";

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // A plain table of the pack's own, numbers only. It is not erased with the labels it was fitted on: a fitted
    // calibration is a model made from rows (the reading at the end of the brief, which the lead keeps); the next
    // run leaves an erased row out.
    // It stays on the machine that fitted it (brief section 2): the job runs on the home machine, and a row its run
    // deletes would come back from another machine (a plain delete does not travel).
    d.kinds = vec![KindDecl::new(kinds::FIT, kinds::TABLE_FIT, Shape::Table).stays_on_one_machine(FIT_STAYS)];
    d.effects = vec![EffectDecl { name: EFFECT_FIT_ROWS, guarded: false }];
    d.verbs = vec![
        VerbDecl::read(verbs::RUNGS, form::NOTHING, form::RUNGS_SEATED),
        VerbDecl::read(verbs::FIT_READ, form::FIT_ASKED, form::FITS_SHOWN),
        // A fit is made again from its rows by the next run, as notes' digest is counted again: no verb takes it
        // back and nothing is lost that the rows do not give again, so the undo is `Unstated`.
        // CHOICE[fit-undo]: the brief says OneWay; a one-way job asks a person at every firing (G10), and a row made
        // again from its sources is not one-way. Line for the lead.
        VerbDecl::write(verbs::FIT_RUN, form::NOTHING, form::FITS_RUN, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_FIT_ROWS]),
    ];
    d.keys = declared_keys();
    d.jobs = vec![JobDecl::new(JOB_FIT_RUN, When::Setting(keys::FIT_EVERY)).on_the_home_machine().may_be_taken_again()];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    // The job runs under the pack's own Grant, which names only what the body uses. The fit reads the labelled answers
    // through `standq.labels` of `standing-questions`, nested: that verb's power, AND the core's read power (a Grant
    // without it gives the job's scope no sight, and a nested read served nothing deletes every fit: `NOTES.md`).
    // A call this pack's body makes runs with the pack in the chain of holders, so the Grant names each verb of the hub
    // `model` the body calls: `model.offers` (`judge.rungs`), `model.score` and `model.generate` (the rungs' calls;
    // their entry waits on need G1), and the hub's own verbs its walk calls inside those two (its names, part 2):
    // `model.bind` and `model.attempt.free`. Not `model.attempt.paid` (a walk passes a paid offer over until the core
    // carries a paid request: MW-1) and no `.unkept` twin (no call of this pack is off the record).
    let hub = [model_forms::names::OFFERS, model_forms::names::SCORE, model_forms::names::GENERATE, model_forms::names::BIND, model_forms::names::ATTEMPT_FREE];
    let labels = [verbs::STANDQ_LABELS, core_pack_api::decls::grant::powers::READ];
    d.grant_asked = GrantAsked { powers: [JOB_FIT_RUN].into_iter().chain(labels).chain(hub).collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The Setting keys that something reads today, every one NORMAL (ruling (a)): the list of rungs and the heads
/// (`judge.rungs`), the job's cadence (the core's Schedule), and the reading at which the walk asks a person
/// ([`crate::walk::ask_up_permille`]). The other keys of the brief's section 2 wait for the filler's entry (need G1),
/// with the numbers of [`defaults`].
fn declared_keys() -> Vec<KeyDecl> {
    let vault = [PlaceKind::Vault];
    let rung_list = Value::List(DEFAULT_RUNGS.iter().map(|r| Value::Text((*r).to_string())).collect());
    let daily = Trigger::Every { period_ms: DAY_MS, first: None }.to_value();
    vec![
        KeyDecl::new(keys::RUNGS, rung_list.clone(), rung_list, CompareRule::NotComparable)
            .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Machine]),
        KeyDecl::new(keys::HEAD, Value::Map(Default::default()), Value::Map(Default::default()), CompareRule::NotComparable)
            .at(&vault),
        KeyDecl::new(keys::FIT_EVERY, daily.clone(), daily, CompareRule::NotComparable)
            .at(&vault)
            .on_change(ChangeHook { jobs_armed_again: vec![JOB_FIT_RUN], waits_cleared: Vec::new() }),
        // The lower, the more often a person is asked: a row that cannot be read asks at every reading.
        KeyDecl::new(
            keys::SIDE_ASK_UP_PERMILLE,
            Value::Int(defaults::ASK_UP_PERMILLE),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Machine]),
    ]
}

/// A member reads rungs and fits.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::MEMBER;
    vec![RolePreset { role: MEMBER, powers: vec![verbs::RUNGS, verbs::FIT_READ] }]
}
