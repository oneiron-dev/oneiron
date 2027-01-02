//! The declaration of the `feedback` pack: everything the core judges and installs it by.

use crate::forms::names as form;
use crate::{EFFECT_GLOBAL, EFFECT_LOCAL, PACK, keys, kinds, ports, verbs, words};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Declaration, EffectDecl, FileDecl, PortDecl, PortOperation, Reach,
    RolePreset, Undo, VerbDecl, VerbMark, Version, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models describing local vs global feedback, default grants, and Check-In approval.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![
        EffectDecl {
            name: EFFECT_LOCAL,
            guarded: false,
        },
        EffectDecl {
            name: EFFECT_GLOBAL,
            guarded: false,
        },
    ];
    d.ports_offered = vec![
        PortDecl::new(ports::ENDPOINT, form::REQUEST_FRAME, form::FAR_ANSWER).with(
            PortOperation::new(
                ports::SEND,
                Reach::EffectOutside,
                form::REQUEST_FRAME,
                form::FAR_ANSWER,
            ),
        ),
    ];
    d.requests = RequestTable {
        shapes: vec![
            RequestShape {
                host: crate::check::DEFAULT_GLOBAL_HOST.into(),
                method: "POST".into(),
                path: crate::check::GLOBAL_PATH.into(),
                class: RequestClass::Send,
            },
            RequestShape::at_the_host_a_setting_names(
                &keys::GLOBAL_HOST,
                "POST",
                crate::check::GLOBAL_PATH,
                RequestClass::Send,
            ),
        ],
    };
    d.keys = vec![
        KeyDecl::new(
            keys::GLOBAL_HOST,
            Value::Text(String::new()),
            Value::Text(String::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
        KeyDecl::new(
            keys::GLOBAL_ENABLED,
            Value::Bool(true),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    ];
    d.act_powers = vec![ActPowerDecl::shut(verbs::GLOBAL, Loss::SecretLeaving)];
    d.verbs = declared_verbs();
    d.verb_marks = vec![
        (verbs::LIST, VerbMark::ListsRows),
        (verbs::LIST, VerbMark::ReadBeside),
        (verbs::READ, VerbMark::ReadBeside),
    ];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: Vec::new(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    let mut item = KindDecl::new(
        kinds::ITEM,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .both_stand();
    item.indexed = Indexed {
        words: true,
        vector: true,
        graph: false,
    };
    item.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];

    let global_sent = KindDecl::new(kinds::GLOBAL_SENT, kinds::GLOBAL_SENT, Shape::Table)
        .read_by(ReaderRule::AnyoneInThePlace)
        .both_stand();

    vec![item, global_sent]
}

fn declared_verbs() -> Vec<VerbDecl> {
    vec![
        VerbDecl::write(
            verbs::LOCAL,
            form::LOCAL_ARGS,
            form::LOCAL_FILED,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_LOCAL],
        ),
        VerbDecl::write(
            verbs::GLOBAL,
            form::GLOBAL_ARGS,
            form::GLOBAL_SENT,
            classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[EFFECT_GLOBAL],
        )
        .calling(ports::ENDPOINT, ports::SEND),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::LIST_PAGE),
        VerbDecl::read(verbs::READ, form::READ_ARGS, form::FEEDBACK_DETAIL),
    ]
}

fn role_presets() -> Vec<RolePreset> {
    let local_powers = vec![verbs::LOCAL, verbs::LIST, verbs::READ];
    [roles::MEMBER, roles::DELEGATE, roles::ADMIN]
        .into_iter()
        .map(|role| RolePreset {
            role,
            powers: local_powers.clone(),
        })
        .collect()
}
