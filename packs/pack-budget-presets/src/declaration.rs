//! The declaration of the budget pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::ladder::{default_levels, levels_value};
use crate::{EFFECT_TOLD_ROWS, HOOK_LEVEL, PACK, keys, kinds, texts, verbs, words};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, HookAt, HookDecl, HostMoment, OutcomeKind, Phase, Undo,
    VerbDecl, Version, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // A plain table of its own: line, period and level in the key, when and to whom in the row; no word of content.
    // It travels, so that another machine does not tell again. No reader rule: the rows go to this pack's body only.
    // NEED[BUDGET-N1]: no reader rule gives a row to the line's payer and an Owner (sentence 5's second half).
    d.kinds = vec![KindDecl::new(kinds::TOLD, kinds::TABLE_TOLD, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_TOLD_ROWS, guarded: false }];
    // `budget.tell` writes marks and is to tell the payer: a telling cannot be taken back, so its undo is one-way; it
    // moves no money and changes no count (sentence 7). It shows to the caller only: the payer's notice has no form
    // (NEED[G84]), and an audience in the input would be the caller's wish, not the line's payer.
    let tell = VerbDecl::write(verbs::TELL, form::TELL_ARGS, form::TOLD, REVERSIBLE_WORK, Undo::OneWay, &[EFFECT_TOLD_ROWS]);
    d.verbs = vec![VerbDecl::read(verbs::LEFT, form::LEFT_ARGS, form::LEFT), tell];
    d.keys = declared_keys();
    d.hooks = vec![HookDecl {
        name: HOOK_LEVEL,
        at: HookAt::Host { moment: HostMoment::BudgetHit, phase: Phase::After },
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::AddNote, OutcomeKind::Enqueue],
    }];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: words::RECEIPT.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: Vec::new(),
    };
    // The Grant it asks for itself: the verb its hook enqueues, and the read of its own marks.
    d.grant_asked = GrantAsked { powers: [verbs::TELL, core_pack_api::decls::grant::powers::READ].into_iter().collect() };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of("texts/plan.txt", texts::PLAN.as_bytes()),
        FileDecl::of("texts/land.txt", texts::LAND.as_bytes()),
        FileDecl::of("texts/owner_digest.txt", texts::OWNER_DIGEST.as_bytes()),
        FileDecl::of("texts/resume_preamble.txt", texts::RESUME_PREAMBLE.as_bytes()),
        FileDecl::of("texts/how_to_read_a_line.txt", texts::HOW_TO_READ_A_LINE.as_bytes()),
    ];
    d
}

/// The two keys, both NORMAL; neither refuses work (every level only tells).
fn declared_keys() -> Vec<KeyDecl> {
    let levels = levels_value(&default_levels());
    // The narrowest place wins: a person's levels over the project's over the vault's.
    // NEED[G88]: levels for each line are an item under a key; the narrowest place stands in.
    let levels = KeyDecl::new(keys::LEVELS, levels.clone(), levels, CompareRule::NotComparable)
        .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]);
    let show = KeyDecl::new(keys::SHOW, Value::Bool(true), Value::Bool(true), CompareRule::NotComparable)
        .at(&[PlaceKind::Vault, PlaceKind::Project]);
    vec![levels, show]
}
