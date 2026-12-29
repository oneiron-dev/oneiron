//! The declaration of the Grant slate: data only; the core works on it without the body.

use crate::forms::names as form;
use crate::{EFFECT_SLATE_ROWS, PACK, keys, kinds, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{DocumentForm, KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, VerbMark, Version,
    Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 4, 0);

/// The text for models (`PACK.md`): what the pack is for and the grammar of a charter.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The default of `slate.default_mode`: ask when unsure.
pub const ASK_WHEN_UNSURE: Name = Name::new("ask_when_unsure");
/// The default of `slate.private_class.ceiling`: public.
pub const PUBLIC: Name = Name::new("public");
/// Today's constant 2 of the old drafter: an earlier answer shapes a draft only when chosen on this many actors.
pub const RULINGS_MIN_ACTORS: i64 = 2;

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_SLATE_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.verb_marks = vec![(verbs::CHARTER_COMPILE, VerbMark::AsksLiveAgent)];
    d.keys = declared_keys();
    d.words = Words {
        purposes: Vec::new(),
        // The brief's `broken_by_drift` is not declared: no act ends in it (a read finds a broken stamp).
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // The words of a slate are a record of Memory's; the slate's own row (ids, hashes, modes, states) is keyed under
    // that record and goes with it: an erase leaves nothing of a slate. A slate about a person of the vault (a human
    // or an agent) names that person's row as its source, so the person's erase takes it (SLATE-CR-2).
    let mut description = KindDecl::new(kinds::DESCRIPTION, TABLE_RECORD, Shape::Record).goes_with(&[kinds::PERSON]);
    description.erased_with = vec![kinds::SLATE, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let slate = KindDecl::new(kinds::SLATE, kinds::TABLE_SLATE, Shape::Table).both_stand();
    // The charter: an entity whose document is its text; its compiled rows go with it. It names its agent's row as
    // its source, so the agent's erase takes it (SLATE-CR-2).
    let mut charter = KindDecl::new(kinds::CHARTER, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }).goes_with(&[kinds::PERSON]);
    charter.erased_with = vec![kinds::CHARTER_ROWS, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let charter_rows = KindDecl::new(kinds::CHARTER_ROWS, kinds::TABLE_CHARTER_ROWS, Shape::Table);
    // `slate.ruling` (a Claim over accepted slates) is not declared: the drafter counts the earlier answers from the
    // accepted slates at each draft, and no code would write the claim (the brief's section 9 doubts it too).
    vec![description, slate, charter.both_stand(), charter_rows]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_SLATE_ROWS];
    vec![
        // NAMES[model-routing]: the drafter asks a model only where a rule cannot say; this build's rule always says,
        // so the verb calls no port and declares none (see NOTES.md).
        VerbDecl::write(verbs::DRAFT, form::DRAFT_ARGS, form::SLATE_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &fx),
        // A draft and a diff also discard the actor's earlier draft, which no discard of the new one brings back,
        // and a diff that reaches no further writes an accepted slate: both are `Unstated`.
        // The brief names `slate.discard` as the undo of an edit: it does not give back what the edit changed (a
        // discard ends the whole slate), so the edit is `Unstated`.
        VerbDecl::write(verbs::EDIT, form::EDIT_ARGS, form::SLATE_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &fx),
        // A discard that declines a charter's proposal deletes the only copy of its text, and a compile deletes
        // the text of the proposal that waited: no verb gives either back. Both say so: one-way, data with no copy.
        losing(VerbDecl::write(verbs::DISCARD, form::SLATE_REF, form::SLATE_ANSWER, DELETE_ITEMS, Undo::OneWay, &fx)),
        // The slate's own state only: each core write of the one yes keeps its own take-back (G6, not built).
        VerbDecl::write(verbs::ACCEPT, form::ACCEPT_ARGS, form::SLATE_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &fx),
        VerbDecl::write(verbs::DIFF, form::DIFF_ARGS, form::DIFF_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &fx),
        losing(VerbDecl::write(verbs::CHARTER_COMPILE, form::CHARTER_ARGS, form::CHARTER_ANSWER, REVERSIBLE_WORK, Undo::OneWay, &fx)),
        VerbDecl::read(verbs::READ, form::READ_ARGS, form::READ_ANSWER),
    ]
}

/// The verb reaches the loss of data with no copy (a proposal's text).
fn losing(decl: VerbDecl) -> VerbDecl {
    VerbDecl { losses: vec![Loss::DataWithNoCopy], ..decl }
}

fn declared_keys() -> Vec<KeyDecl> {
    let vault = [PlaceKind::Vault];
    let mode = Value::Name(ASK_WHEN_UNSURE);
    vec![
        // The mode proposed where no rule says more; it refuses nothing.
        KeyDecl::new(keys::DEFAULT_MODE, mode.clone(), mode, CompareRule::NotComparable).at(&vault),
        // On: a draft may offer "never ask" where the Owner's own answers name it; he still accepts it or not.
        // Risky, for outside text would shape such a proposal, and one tap accepts many rows.
        KeyDecl::new(
            keys::OFFER_NEVER_ASK,
            Value::Bool(true),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&vault)
        .risky(),
        KeyDecl::new(keys::RULINGS_MIN_ACTORS, Value::Int(RULINGS_MIN_ACTORS), Value::Int(i64::MAX), CompareRule::LargerIsStricter)
            .at(&vault),
        // It stands before a secret leaving.
        KeyDecl::new(keys::PRIVATE_CLASS_CEILING, Value::Name(PUBLIC), Value::Name(PUBLIC), CompareRule::NotComparable)
            .at(&vault)
            .risky(),
    ]
}

/// The Owner holds every verb. A member may draft, propose and read (a member's draft discards only that member's
/// own earlier drafts); accepting stays with the Owner, and the body refuses an accept by the actor the slate
/// bounds and by the agent or pack that proposed it.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::MEMBER;
    vec![RolePreset { role: MEMBER, powers: vec![verbs::DRAFT, verbs::DIFF, verbs::READ] }]
}
