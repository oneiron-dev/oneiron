//! The declaration of the `themes` pack: everything the core judges and installs it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_THEME_ROWS, PACK, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models describing what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl {
        name: EFFECT_THEME_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: Vec::new(),
        error_words: words::ERRORS.to_vec(),
        role_presets: vec![RolePreset {
            role: roles::MEMBER,
            // Members read themes, manage their own wearing preference, register/withdraw/restore
            // themes in their place, and manage avatars. Place-wide theme switching (`place.wear`,
            // `place.take_off`) stays Owner-only unless explicitly granted.
            powers: vec![
                verbs::WORN,
                verbs::LIST,
                verbs::READ,
                verbs::REGISTER,
                verbs::WEAR,
                verbs::TAKE_OFF,
                verbs::WITHDRAW,
                verbs::RESTORE,
                verbs::AVATAR_ADD,
                verbs::AVATAR_REMOVE,
                verbs::AVATAR_PICK,
                verbs::CAN_PAINT,
                verbs::CAN_DRAFT,
            ],
        }],
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    let table = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table);
    vec![
        table(kinds::THEME),
        table(kinds::PLACE_WORN),
        table(kinds::PERSON_WORN),
        table(kinds::AVATAR),
        table(kinds::PICK),
    ]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_THEME_ROWS];
    vec![
        VerbDecl::read(verbs::WORN, form::EMPTY_ARGS, form::WORN_OUTPUT),
        VerbDecl::read(verbs::LIST, form::EMPTY_ARGS, form::LIST_OUTPUT),
        VerbDecl::write(
            verbs::REGISTER,
            form::REGISTER_ARGS,
            form::REGISTER_OUTPUT,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::WITHDRAW,
            },
            &fx,
        ),
        VerbDecl::write(
            verbs::WEAR,
            form::THEME_REF_ARGS,
            form::WEAR_OUTPUT,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::TAKE_OFF,
            },
            &fx,
        ),
        VerbDecl::write(
            verbs::TAKE_OFF,
            form::TAKE_OFF_ARGS,
            form::TAKE_OFF_OUTPUT,
            REVERSIBLE_WORK,
            Undo::ByVerb { verb: verbs::WEAR },
            &fx,
        ),
        VerbDecl::write(
            verbs::PLACE_WEAR,
            form::THEME_REF_ARGS,
            form::WEAR_OUTPUT,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::PLACE_TAKE_OFF,
            },
            &fx,
        ),
        VerbDecl::write(
            verbs::PLACE_TAKE_OFF,
            form::TAKE_OFF_ARGS,
            form::TAKE_OFF_OUTPUT,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::PLACE_WEAR,
            },
            &fx,
        ),
        VerbDecl::write(
            verbs::WITHDRAW,
            form::THEME_REF_ARGS,
            form::WITHDRAW_OUTPUT,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::RESTORE,
            },
            &fx,
        ),
        VerbDecl::write(
            verbs::RESTORE,
            form::THEME_REF_ARGS,
            form::RESTORE_OUTPUT,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::WITHDRAW,
            },
            &fx,
        ),
        VerbDecl::read(verbs::READ, form::THEME_REF_ARGS, form::READ_OUTPUT),
        VerbDecl::write(
            verbs::AVATAR_ADD,
            form::AVATAR_ADD_ARGS,
            form::AVATAR_ADD_OUTPUT,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::AVATAR_REMOVE,
            },
            &fx,
        ),
        VerbDecl::write(
            verbs::AVATAR_REMOVE,
            form::AVATAR_REMOVE_ARGS,
            form::AVATAR_REMOVE_OUTPUT,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &fx,
        ),
        VerbDecl::write(
            verbs::AVATAR_PICK,
            form::AVATAR_PICK_ARGS,
            form::AVATAR_PICK_OUTPUT,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &fx,
        ),
        VerbDecl::read(verbs::CAN_PAINT, form::EMPTY_ARGS, form::ABLE_OUTPUT),
        VerbDecl::read(verbs::CAN_DRAFT, form::EMPTY_ARGS, form::ABLE_OUTPUT),
    ]
}
