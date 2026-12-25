//! The declaration of the themes pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version, Words,
};

pub const VERSION: Version = Version::new(0, 2, 0);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.files = vec![FileDecl::of("PACK.md", include_bytes!("../PACK.md"))];
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.words = Words {
        purposes: purposes::ALL.map(|of| Name::new(of.as_str())).to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
        ..Words::default()
    };
    d
}

/// A theme is an entity with its name, and its sheet is keyed under it and goes with its erase. The pack alone reads a
/// sheet, and only beside its theme, which the act's view shows to the readers of its place. Layers, avatars and picks
/// are shown to the readers of their place too; each names its registered theme as its source (going with the theme's
/// erase), and each person's own rows are keyed under them (going with the person's erase).
fn declared_kinds() -> Vec<KindDecl> {
    let mut theme = KindDecl::new(kinds::THEME, TABLE_ENTITY, Shape::Entity { document: None });
    theme.erased_with = vec![
        kinds::SHEET,
        kinds::LAYER,
        kinds::AVATAR,
        kinds::PICK,
        KIND_LINEAGE,
        KIND_ARCHIVE_MARK,
    ];
    let own = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table).both_stand();
    let per_person = |kind: Name| {
        own(kind)
            .read_by(ReaderRule::AnyoneInThePlace)
            .goes_with(&[Name::new("people.person")])
    };
    vec![
        theme.both_stand(),
        own(kinds::SHEET),
        per_person(kinds::LAYER),
        per_person(kinds::AVATAR),
        per_person(kinds::PICK),
    ]
}

/// Every write answers the ref of what it acted on, and is undone by a verb.
fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name, input, output, verb| {
        let undo = Undo::ByVerb { verb };
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[EFFECT_ROWS])
    };
    let theme_write = |name, input, verb| write(name, input, form::THEME_REF, verb);
    vec![
        theme_write(verbs::REGISTER, form::REGISTER_ARGS, verbs::WITHDRAW),
        theme_write(verbs::REVISE, form::REVISE_ARGS, verbs::REVISE),
        theme_write(verbs::WITHDRAW, form::THEME_REF, verbs::RESTORE),
        theme_write(verbs::RESTORE, form::THEME_REF, verbs::WITHDRAW),
        VerbDecl::read(verbs::LIST, form::NOTHING, form::THEME_LIST),
        VerbDecl::read(verbs::READ, form::THEME_REF, form::THEME_SEEN),
        theme_write(verbs::WEAR, form::THEME_REF, verbs::TAKE_OFF),
        theme_write(verbs::TAKE_OFF, form::THEME_REF, verbs::WEAR),
        theme_write(verbs::PLACE_WEAR, form::THEME_REF, verbs::PLACE_TAKE_OFF),
        theme_write(verbs::PLACE_TAKE_OFF, form::THEME_REF, verbs::PLACE_WEAR),
        VerbDecl::read(verbs::WORN, form::NOTHING, form::WORN),
        write(
            verbs::AVATAR_ADD,
            form::AVATAR_ADD_ARGS,
            form::AVATAR_REF,
            verbs::AVATAR_REMOVE,
        ),
        write(
            verbs::AVATAR_REMOVE,
            form::AVATAR_REF,
            form::AVATAR_REF,
            verbs::AVATAR_ADD,
        ),
        write(
            verbs::AVATAR_PICK,
            form::AVATAR_PICK_ARGS,
            form::AVATAR_PICK_ARGS,
            verbs::AVATAR_PICK,
        ),
    ]
}

/// The sizes of a theme and an avatar's label, each far above what one needs. The vault's and a project's meet at the smaller.
fn declared_keys() -> Vec<KeyDecl> {
    let bytes = |name, most| {
        KeyDecl::new(
            name,
            Value::Int(most),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
    };
    vec![
        bytes(keys::NAME_MAX_BYTES, 256),
        bytes(keys::LOOK_MAX_BYTES, 64 * 1024),
        bytes(keys::STYLE_MAX_BYTES, 16 * 1024),
        bytes(keys::LABEL_MAX_BYTES, 256),
    ]
}

/// Whoever works at a place registers themes there, wears what they like, and manages their own avatars (and their
/// bound companions'); whose theme or avatar one may change is the body's to say. The list everybody sees is an
/// Admin's, and the Owner's by his own proof.
fn role_presets() -> Vec<RolePreset> {
    let everyones = [
        verbs::REGISTER,
        verbs::REVISE,
        verbs::WITHDRAW,
        verbs::RESTORE,
        verbs::LIST,
        verbs::READ,
        verbs::WEAR,
        verbs::TAKE_OFF,
        verbs::WORN,
        verbs::AVATAR_ADD,
        verbs::AVATAR_REMOVE,
        verbs::AVATAR_PICK,
    ];
    let dressing = [verbs::PLACE_WEAR, verbs::PLACE_TAKE_OFF];
    let preset = |role, powers| RolePreset { role, powers };
    vec![
        preset(ADMIN, [&everyones[..], &dressing[..]].concat()),
        preset(MEMBER, everyones.to_vec()),
        preset(DELEGATE, everyones.to_vec()),
    ]
}
