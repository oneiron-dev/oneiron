//! Pack declaration for `keepsake`.

use crate::forms::names as form_names;
use crate::{
    MAX_BRANCHES, MAX_OUTPUT_TOKENS, NO_DELETE, NO_PARENT_COPY, PACK, PARENT_ERASE_TAKES_IT,
    PARENTS_YES_REQUIRED, REQUEST_ID_PURPOSE, STATED_BYTES, effects, kinds, leans_on, verbs, words,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, Loss, Value, ValueType};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version,
};

pub const VERSION: Version = Version::new(0, 11, 0);

const DRAFT_LOCAL_REASON: &str =
    "pending keepsake proposals and parent decisions serialize on the proposing machine";

pub(crate) fn kind_draft() -> KindDecl {
    KindDecl::new(kinds::DRAFT, kinds::DRAFT, Shape::Table)
        .stays_on_one_machine(DRAFT_LOCAL_REASON)
        .goes_with(&[kinds::PERSON])
}

pub(crate) fn kind_kept() -> KindDecl {
    let mut kept =
        KindDecl::new(kinds::KEPT, kinds::KEPT, Shape::Table).read_by(ReaderRule::AnyoneInThePlace);
    kept.erased_with = vec![kinds::DECISION];
    kept.both_stand()
}

pub(crate) fn kind_decision() -> KindDecl {
    KindDecl::new(kinds::DECISION, kinds::DECISION, Shape::Table).both_stand()
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.files = vec![FileDecl::of("PACK.md", include_bytes!("../PACK.md"))];
    d.kinds = vec![
        kind_draft(),
        kind_kept(),
        kind_decision(),
        KindDecl::new(kinds::COPY_RECORD, kinds::COPY_RECORD, Shape::Table),
    ];
    d.keys = vec![
        KeyDecl::new(
            PARENTS_YES_REQUIRED,
            Value::Bool(false),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
        KeyDecl::new(
            NO_PARENT_COPY,
            Value::Bool(false),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
        KeyDecl::new(
            PARENT_ERASE_TAKES_IT,
            Value::Bool(false),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
        KeyDecl::new(
            STATED_BYTES,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int),
        KeyDecl::new(
            NO_DELETE,
            Value::Bool(false),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
        KeyDecl::new(
            MAX_BRANCHES,
            Value::Int(8),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        ),
        KeyDecl::new(
            MAX_OUTPUT_TOKENS,
            Value::Int(256),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        ),
    ];
    d.effects = vec![EffectDecl {
        name: effects::ROWS,
        guarded: false,
    }];
    d.verbs = vec![
        VerbDecl {
            power: verbs::READ,
            ..VerbDecl::read(verbs::LIST, form_names::PLACE, form_names::LIST)
        },
        VerbDecl::read(verbs::READ, form_names::WHICH, form_names::ONE),
        VerbDecl::write(
            verbs::PROPOSE,
            form_names::PROPOSAL,
            form_names::REPLY,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::ROWS],
        ),
        VerbDecl {
            power: verbs::READ,
            ..VerbDecl::write(
                verbs::YES,
                form_names::DECISION,
                form_names::REPLY,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[effects::ROWS],
            )
        },
        VerbDecl {
            power: verbs::READ,
            ..VerbDecl::write(
                verbs::NO,
                form_names::DECISION,
                form_names::REPLY,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[effects::ROWS],
            )
        },
        VerbDecl {
            power: verbs::READ,
            ..VerbDecl::read(verbs::PARENT_COPY, form_names::WHICH, form_names::COPY)
                .logged_in(kinds::COPY_RECORD)
        },
        VerbDecl::read(verbs::COPY, form_names::WHICH, form_names::COPY)
            .logged_in(kinds::COPY_RECORD),
        VerbDecl::write(
            verbs::ARCHIVE,
            form_names::WHICH,
            form_names::WHICH,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::RESTORE,
            },
            &[effects::ROWS],
        ),
        VerbDecl::write(
            verbs::RESTORE,
            form_names::WHICH,
            form_names::WHICH,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::ARCHIVE,
            },
            &[effects::ROWS],
        ),
        VerbDecl {
            losses: vec![Loss::DataWithNoCopy],
            ..VerbDecl::write(
                verbs::DELETE,
                form_names::WHICH,
                form_names::WHICH,
                DELETE_ITEMS,
                Undo::OneWay,
                &[effects::ROWS],
            )
        },
        VerbDecl {
            answer_not_kept: true,
            ..VerbDecl::read(verbs::TALK, form_names::TALK, form_names::BRANCHES)
                .calling(leans_on::MODEL_SLOT, leans_on::MODEL_SLOT_CONTINUE)
        },
    ];
    d.direct_only = vec![
        verbs::LIST,
        verbs::READ,
        verbs::PROPOSE,
        verbs::YES,
        verbs::NO,
        verbs::PARENT_COPY,
        verbs::COPY,
        verbs::ARCHIVE,
        verbs::RESTORE,
        verbs::DELETE,
        verbs::TALK,
    ];
    // The Grant it asks for itself: a proposal that names a run reads the run's file by this verb.
    d.grant_asked.powers = [leans_on::TRAIN_RESULT_FILE].into();
    d.words.purposes =
        vec![Name::parse(REQUEST_ID_PURPOSE.as_str()).expect("keepsake request id purpose")];
    d.words.error_words = vec![
        words::INVALID,
        words::UNAVAILABLE,
        words::NOT_PARENT,
        words::CANNOT_CONTINUE,
    ];
    d.words.role_presets = vec![RolePreset {
        role: roles::MEMBER,
        powers: vec![verbs::READ, verbs::TALK, verbs::PROPOSE],
    }];
    d
}
