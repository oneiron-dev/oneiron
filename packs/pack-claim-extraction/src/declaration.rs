//! The declaration of the extract pack: data only; the core installs, pins and judges by it.

use crate::forms::names as form;
use crate::{PACK, effects, hooks, keys, kinds, theirs, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, HookAt, HookDecl,
    OutcomeKind, RolePreset, Undo, VerbDecl, VerbPattern, VerbSelector, Version, Words,
};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The screen's weights by axis, per mille: today's five (old `dreamer_prefilter/config.rs`, 0.20, 0.15, 0.30,
/// 0.25, 0.10).
pub const SCREEN_WEIGHTS_DEFAULT: [(&str, i64); 5] = [
    ("len", 200),
    ("ttr", 150),
    ("entity_density", 300),
    ("novelty", 250),
    ("role", 100),
];

/// Whose words count by default: a person's and an agent's own, and a counterparty's, marked imported. The
/// system's, a tool's, injected and unknown text are out (brief, section 2).
pub const SPEAKERS_DEFAULT: [&str; 3] = ["person", "agent", "counterparty"];

/// Hints a reading asks for (old `batch/lexical_query_hints.rs`: eight).
pub const HINTS_ASK_DEFAULT: i64 = 8;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![
        EffectDecl {
            name: effects::OWED_ROWS,
            guarded: false,
        },
        EffectDecl {
            name: effects::HINT_ROWS,
            guarded: false,
        },
    ];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // CHOICE[EXTR-2]: the owed list is this pack's; the entry that hears source content keeps it (G2 built: no
    // cadence job is needed while the feed is heard). NAMES[talk]: `talk.turn` is heard by name, not by the property
    // "source content" (EXTR-G1's second half is not built).
    d.hears = vec![theirs::NOTES_NOTE, theirs::TALK_TURN];
    d.jobs = vec![JobDecl::hearing(verbs::SWEEP).under_power(verbs::SWEEP)];
    d.hooks = declared_hooks();
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    d.grant_asked = GrantAsked {
        powers: [
            verbs::SWEEP,
            verbs::OWED_DONE,
            verbs::HINT_PUT,
            theirs::MEMORY_READ,
            theirs::TAG_READ,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // Written naming the source content as its source: read by that content's readers, erased with it.
    let owed =
        KindDecl::new(kinds::OWED, kinds::OWED, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    // A record written from its claim: indexed by words, erased with the claim.
    let mut hint = KindDecl::new(kinds::HINT, TABLE_RECORD, Shape::Record);
    hint.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    hint.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    vec![owed, hint]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let owed_fx = [effects::OWED_ROWS];
    let hint_fx = [effects::HINT_ROWS];
    let by = |verb: Name| Undo::ByVerb { verb };
    vec![
        // A read whose answer carries words: kept nowhere, so an erase of a source leaves none in the Gate's rows.
        VerbDecl {
            answer_not_kept: true,
            ..VerbDecl::read(
                verbs::CANDIDATES,
                form::CANDIDATES_ASKED,
                form::CANDIDATES_FOUND,
            )
        },
        VerbDecl::read(verbs::SCREEN, form::SCREEN_ASKED, form::SCREENED),
        VerbDecl::read(verbs::PHRASE_READ, form::PHRASE_ASKED, form::PHRASE_READ),
        VerbDecl::read(verbs::OWED_PAGE, form::OWED_PAGE_ASKED, form::OWED_PAGE),
        VerbDecl::write(
            verbs::OWED_DONE,
            form::SPANS_NAMED,
            form::SPANS_CHANGED,
            REVERSIBLE_WORK,
            by(verbs::OWED_REOPEN),
            &owed_fx,
        ),
        VerbDecl::write(
            verbs::OWED_REOPEN,
            form::SPANS_NAMED,
            form::SPANS_CHANGED,
            REVERSIBLE_WORK,
            by(verbs::OWED_DONE),
            &owed_fx,
        ),
        VerbDecl::write(
            verbs::HINT_PUT,
            form::HINTS_ASKED,
            form::HINTS_CHANGED,
            REVERSIBLE_WORK,
            by(verbs::HINT_DROP),
            &hint_fx,
        ),
        VerbDecl::write(
            verbs::HINT_DROP,
            form::HINTS_ASKED,
            form::HINTS_CHANGED,
            REVERSIBLE_WORK,
            by(verbs::HINT_PUT),
            &hint_fx,
        ),
        // The entry that hears: only the core calls it, never held.
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                verbs::SWEEP,
                form::HEARD,
                form::SWEPT,
                STANDING_GRANT_WORK,
                Undo::Unstated,
                &owed_fx,
            )
        },
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let weights = Value::Map(
        SCREEN_WEIGHTS_DEFAULT
            .iter()
            .map(|(axis, w)| (axis.to_string(), Value::Int(*w)))
            .collect::<BTreeMap<_, _>>(),
    );
    let speakers = Value::List(
        SPEAKERS_DEFAULT
            .iter()
            .map(|s| Value::Text(s.to_string()))
            .collect(),
    );
    vec![
        // Nothing is skipped by default (CHOICE[EXTR-3]); a skipped span stays listed.
        KeyDecl::new(
            keys::SCREEN_FLOOR,
            Value::Int(0),
            Value::Int(1000),
            CompareRule::LargerIsStricter,
        ),
        KeyDecl::new(
            keys::SCREEN_WEIGHTS,
            weights.clone(),
            weights,
            CompareRule::NotComparable,
        ),
        // Ruling (a): outside text steering an agent; changed by the Owner or a Grant that names it.
        KeyDecl::new(
            keys::SPEAKERS,
            speakers,
            Value::List(Vec::new()),
            CompareRule::SubsetIsStricter,
        )
        .risky(),
        KeyDecl::new(
            keys::HINTS_ASK,
            Value::Int(HINTS_ASK_DEFAULT),
            Value::Int(HINTS_ASK_DEFAULT),
            CompareRule::NotComparable,
        ),
    ]
}

/// CHOICE[EXTR-6]: hints and the read mark are written by hooks after `consolidate.settle`.
fn declared_hooks() -> Vec<HookDecl> {
    let after_settle = || {
        HookAt::After(VerbSelector {
            verbs: vec![VerbPattern::Exact(theirs::CONSOLIDATE_SETTLE)],
            keys: Vec::new(),
        })
    };
    vec![
        HookDecl {
            name: hooks::HINTS_AFTER_SETTLE,
            at: after_settle(),
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::Enqueue],
        },
        HookDecl {
            name: hooks::READ_AFTER_SETTLE,
            at: after_settle(),
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::Enqueue],
        },
    ]
}

fn role_presets() -> Vec<RolePreset> {
    let member = vec![
        verbs::CANDIDATES,
        verbs::SCREEN,
        verbs::PHRASE_READ,
        verbs::OWED_PAGE,
        verbs::OWED_DONE,
        verbs::OWED_REOPEN,
    ];
    let steward = member
        .iter()
        .cloned()
        .chain([verbs::HINT_PUT, verbs::HINT_DROP])
        .collect();
    vec![
        RolePreset {
            role: roles::MEMBER,
            powers: member,
        },
        RolePreset {
            role: roles::STEWARD,
            powers: steward,
        },
    ]
}
