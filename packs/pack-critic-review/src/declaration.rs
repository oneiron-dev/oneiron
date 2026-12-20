//! The declaration of the critic pack (the brief's section 2): data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, others, purposes, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::owner_open_key;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, MoneyOut, PayerLine,
    PlaceFrom, Quote, RolePreset, ShownTo, Undo, VerbDecl, Version, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// Today's seed of exploration, 0.35 (old `DEFAULT_UCB_EXPLORATION`), per mille: a Setting's value has no fraction.
pub const EXPLORE_PER_MILLE: i64 = 350;
/// Old `MAX_CANDIDATE_REF_BYTES`, `MAX_EVIDENCE_REF_BYTES`, `MAX_PROVENANCE_REF_BYTES` (`critic.rs`).
pub const REF_BYTES_MAX: i64 = 256;
/// Old `MAX_ARTIFACT_ID_BYTES`, `MAX_RUN_ID_BYTES` (`critic.rs`).
pub const ID_BYTES_MAX: i64 = 128;
/// Old `MAX_FLAW_KIND_BYTES` (`critic/flaw.rs`).
pub const FLAW_KIND_BYTES_MAX: i64 = 64;
/// Old `MAX_ID_BYTES` of `oneiron-store/src/critic_lens.rs` (a lens's id).
pub const LENS_BYTES_MAX: i64 = 64;
/// Old `MAX_SUGGESTED_EDIT_BYTES` (`oneiron-records/src/critic.rs`).
pub const EDIT_BYTES_MAX: i64 = 8192;

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
/// The text that tells a critic how to write a finding.
pub const FINDING_TEXT: &[u8] = include_bytes!("../FINDING.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = [
        kinds::REVIEW,
        kinds::FINDING,
        kinds::TRIAGE,
        kinds::OUTCOME,
        kinds::REVIEW_OF,
        kinds::FINDING_ID,
    ]
    .into_iter()
    .map(derived_kind)
    .collect();
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.hears = vec![others::TASKS_RESULT];
    d.jobs = vec![JobDecl::hearing(verbs::OUTCOME_HEARD).under_power(verbs::OUTCOME_HEARD)];
    d.words = Words {
        purposes: purposes::ALL.to_vec(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    // Its nested calls for a caller run under the caller's Grant and this one (`dispatch.spawn`,
    // `attribution.reliability`, `tasktype.of`); the hearing entry reads the reviews and the heard result (`memory.read`).
    d.grant_asked = GrantAsked {
        powers: [
            verbs::OUTCOME_HEARD,
            others::DISPATCH_SPAWN,
            others::ATTRIBUTION_RELIABILITY,
            others::TASKTYPE_OF,
            core_pack_api::decls::grant::powers::READ,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of("FINDING.md", FINDING_TEXT),
    ];
    d
}

/// A row written once in a table of the pack's own, DERIVED: written with the rows it was made from
/// (`put_table_row`), read only by the readers of those rows, and reached by an erase of any of them.
/// Not indexed. (The brief says "a record in Memory's record table"; a record holds text and text
/// fields, while these rows are typed forms: the derived table is the core's mechanism for them, packs/GUIDE.md part 3.)
fn derived_kind(name: Name) -> KindDecl {
    KindDecl::new(name.clone(), name, Shape::Table).read_by(ReaderRule::ReadersOfSources)
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let mut run = VerbDecl::write(
        verbs::REVIEW_RUN,
        form::REVIEW_ARGS,
        form::REVIEW_STARTED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &fx,
    );
    // The place of the reviewed row, from the frame; the people of that place see the review.
    run.place = PlaceFrom::Input;
    run.shows_to = ShownTo::Input {
        people: true,
        contacts: false,
    };
    // Each critic is a child run that makes paid calls: the frame's amount is the review's maximum,
    // held on the payer's line the frame names before any critic starts.
    run.losses = vec![Loss::MoneyLeaving];
    run.money = Some(MoneyOut {
        quote: Quote::Input {
            unit: others::UNIT_MICRO_USD,
        },
        payer: PayerLine::Input,
    });
    let mut heard = VerbDecl::write(
        verbs::OUTCOME_HEARD,
        form::HEARD_ARGS,
        form::HEARD,
        STANDING_GRANT_WORK,
        Undo::Unstated,
        &fx,
    );
    heard.callers = Callers::CoreOnly;
    vec![
        run,
        VerbDecl::write(
            verbs::FINDING_ADD,
            form::FINDING_ARGS,
            form::FINDING_ADDED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &fx,
        ),
        // A new triage stands beside the old one and removes nothing: no verb undoes it, and none names itself.
        VerbDecl::write(
            verbs::TRIAGE_MAKE,
            form::TRIAGE_ARGS,
            form::TRIAGED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &fx,
        ),
        VerbDecl::write(
            verbs::OUTCOME_RECORD,
            form::OUTCOME_ARGS,
            form::OUTCOME_RECORDED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &fx,
        ),
        // The Owner's verdict is the act of this verb: the Gate judges its power, and no role preset gives it.
        VerbDecl::write(
            verbs::OUTCOME_OWNER_VERDICT,
            form::OWNER_VERDICT_ARGS,
            form::OUTCOME_RECORDED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &fx,
        ),
        VerbDecl::read(verbs::GET, form::GET_ARGS, form::REVIEW_SEEN),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::REVIEWS_SEEN),
        heard,
    ]
}

/// The seven normal keys and the risky opening for verdicts, all at the vault.
fn declared_keys() -> Vec<KeyDecl> {
    let int =
        |name, value: i64, rule| KeyDecl::new(name, Value::Int(value), Value::Int(value), rule);
    vec![
        // Learned in the design (ARCH-0086); the core has no learned layer for a pack's key: a plain key with today's seed.
        int(keys::EXPLORE, EXPLORE_PER_MILLE, CompareRule::NotComparable),
        // CHOICE[CRIT-anchor]: the design's "refuses without an anchor" is a default with its key (brief section 9).
        KeyDecl::new(
            keys::OUTCOME_NEEDS_ANCHOR,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        ),
        int(
            keys::REF_BYTES_MAX,
            REF_BYTES_MAX,
            CompareRule::SmallerIsStricter,
        ),
        int(
            keys::ID_BYTES_MAX,
            ID_BYTES_MAX,
            CompareRule::SmallerIsStricter,
        ),
        int(
            keys::FLAW_KIND_BYTES_MAX,
            FLAW_KIND_BYTES_MAX,
            CompareRule::SmallerIsStricter,
        ),
        // Two bounds of the old code the brief's list left out: kept as keys with today's numbers (rules page, rule 5).
        int(
            keys::LENS_BYTES_MAX,
            LENS_BYTES_MAX,
            CompareRule::SmallerIsStricter,
        ),
        int(
            keys::EDIT_BYTES_MAX,
            EDIT_BYTES_MAX,
            CompareRule::SmallerIsStricter,
        ),
        KeyDecl::new(
            owner_open_key(verbs::OUTCOME_OWNER_VERDICT.as_str())
                .expect("the verdict verb has an opening key"),
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky(),
    ]
}

/// Admin and Member read reviews. The lead of a project gets the review verbs at its project when
/// the core has a preset for a seat of Project (need G144); until then the Owner and his Grants do.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    let reads = [verbs::GET, verbs::LIST];
    vec![
        RolePreset {
            role: ADMIN,
            powers: reads.to_vec(),
        },
        RolePreset {
            role: MEMBER,
            powers: reads.to_vec(),
        },
    ]
}
