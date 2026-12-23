//! The declaration of the budget pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::ladder::{default_levels, levels_value};
use crate::{
    EFFECT_LIMITS_ROWS, EFFECT_TOLD_ROWS, HOOK_LEVEL, PACK, keys, kinds, receipts, texts, verbs,
    words,
};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, HookAt, HookDecl, HostMoment, OutcomeKind, Phase,
    Undo, VerbDecl, Version, WorkDecl, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 3, 0);

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // A plain table of its own: line, period, cap and level in the key, when and to whom in the row; no word of
    // content. It travels, so that another machine does not tell again; no body deletes a row of it, so the same
    // rows stand on every machine. No reader rule: the rows go to this pack's body only.
    // NEED[BUDGET-N1]: no reader rule gives a row to the line's payer and an Owner (sentence 5's second half).
    // The signed limits: a plain table, append only (no body deletes or replaces a row of it), one row for each
    // change `policy::import` accepted. No reader rule: the rows go to this pack's body only, whoever calls.
    d.kinds = vec![
        KindDecl::new(kinds::TOLD, kinds::TABLE_TOLD, Shape::Table),
        KindDecl::new(kinds::LIMITS, kinds::TABLE_LIMITS, Shape::Table).both_stand(),
    ];
    d.effects = vec![
        EffectDecl { name: EFFECT_TOLD_ROWS, guarded: false },
        EffectDecl { name: EFFECT_LIMITS_ROWS, guarded: false },
    ];
    // `budget.tell` is the entry of the pack's one kind of work: the hook enqueues a piece, the core alone runs it,
    // as the pack's own act, and no caller's input reaches it. Its class is the class of such an entry. It writes
    // marks and sends nothing, so it names no way back; it moves no money and changes no count (sentence 7).
    // NEED[G84], NEED[G10]: the brief declares it one-way for the payer's notice, which has no form yet; a one-way
    // entry would ask a person at every telling.
    let tell = VerbDecl::write(verbs::TELL, form::TELL_ARGS, form::TOLD, STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_TOLD_ROWS]);
    // A signed change of the limits, under its own power: it adds one row and names no way back (a later change
    // replaces a document; no row is taken back). The body takes only a person's own direct call, for themselves.
    let change = VerbDecl::write(
        verbs::LIMITS_CHANGE,
        form::LIMITS_CHANGE,
        form::LIMITS_ENTRY,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[EFFECT_LIMITS_ROWS],
    );
    let read = VerbDecl::read(verbs::LIMITS_READ, form::NOTHING, form::LIMITS_SNAPSHOT);
    d.verbs = vec![
        VerbDecl { callers: Callers::CoreOnly, ..tell },
        VerbDecl { callers: Callers::HoldersOfPower, ..change },
        VerbDecl { callers: Callers::HoldersOfPower, ..read },
    ];
    d.work = vec![WorkDecl::new(verbs::TELL)];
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
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: Vec::new(),
    };
    // The Grant it asks for itself: the entry of its own work, and nothing else (the view serves its own table).
    d.grant_asked = GrantAsked { powers: [verbs::TELL].into_iter().collect() };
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

/// The key, NORMAL; it refuses no work (every level only tells).
fn declared_keys() -> Vec<KeyDecl> {
    let levels = levels_value(&default_levels());
    // The narrowest place wins: a person's levels over the project's over the vault's.
    // NEED[G88]: levels for each line are an item under a key; the narrowest place stands in.
    let levels = KeyDecl::new(keys::LEVELS, levels.clone(), levels, CompareRule::NotComparable)
        .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]);
    vec![levels]
}
