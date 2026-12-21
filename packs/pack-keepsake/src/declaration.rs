//! Pack declaration for `keepsake`.

use crate::forms::names as form_names;
use crate::{PACK, REQUEST_ID_PURPOSE, effects, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version,
};

pub const VERSION: Version = Version::new(0, 1, 0);

const DRAFT_LOCAL_REASON: &str =
    "pending keepsake proposals and parent decisions serialize on the proposing machine";

pub(crate) fn kind_draft() -> KindDecl {
    KindDecl::new(kinds::DRAFT, kinds::DRAFT, Shape::Table)
        .stays_on_one_machine(DRAFT_LOCAL_REASON)
        .goes_with(&[kinds::PERSON])
}

pub(crate) fn kind_kept() -> KindDecl {
    KindDecl::new(kinds::KEPT, kinds::KEPT, Shape::Table).goes_with(&[kinds::PERSON])
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.files = vec![FileDecl::of("PACK.md", include_bytes!("../PACK.md"))];
    d.kinds = vec![kind_draft(), kind_kept()];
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
                form_names::WHICH,
                form_names::REPLY,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[effects::ROWS],
            )
        },
    ];
    d.direct_only = vec![
        verbs::LIST,
        verbs::READ,
        verbs::PROPOSE,
        verbs::YES,
        verbs::NO,
    ];
    d.words.purposes =
        vec![Name::parse(REQUEST_ID_PURPOSE.as_str()).expect("keepsake request id purpose")];
    d.words.error_words = vec![words::INVALID, words::UNAVAILABLE, words::NOT_PARENT];
    d.words.role_presets = vec![RolePreset {
        role: roles::MEMBER,
        powers: vec![verbs::READ],
    }];
    d
}
