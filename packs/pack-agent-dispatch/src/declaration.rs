//! The declaration of the `dispatch` pack: data only.

use crate::forms::names as form;
use crate::{PACK, effects, kinds, outside, ports, purposes, verbs, words};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation,
    Reach, RolePreset, Undo, VerbDecl, Version, Words, WorkDecl,
};

pub const VERSION: Version = Version::new(0, 1, 0);

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(kinds::CHILD, kinds::CHILD, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: effects::RUN_ROWS,
        guarded: false,
    }];
    d.ports_offered = vec![
        PortDecl::new(ports::SEAT, form::SEAT_RUN, form::SEAT_ENDED)
            .with(PortOperation::new(
                ports::SEAT_DESCRIBE,
                Reach::Inside,
                form::SEAT_NOTHING,
                form::SEAT_DESCRIBED,
            ))
            .with(PortOperation::new(
                ports::SEAT_RUN,
                Reach::Inside,
                form::SEAT_RUN,
                form::SEAT_ENDED,
            ))
            .with(PortOperation::new(
                ports::SEAT_NOTE,
                Reach::Inside,
                form::SEAT_NOTE,
                form::SEAT_NOTED,
            )),
    ];
    d.verbs = declared_verbs();
    d.work = vec![WorkDecl::new(verbs::STEP).may_be_taken_again(&[])];
    d.words = Words {
        purposes: purposes::ALL.to_vec(),
        receipt_words: Vec::new(),
        error_words: words::ERRORS.to_vec(),
        role_presets: vec![RolePreset {
            role: roles::ADMIN,
            powers: vec![verbs::SPAWN],
        }],
    };
    // Requests only its own work entry power, the `agentdef` read powers it calls, and `memory.read`
    // for those reads — never `memory.write` or any power over the targets a child forwards.
    d.grant_asked = GrantAsked {
        powers: [
            verbs::STEP,
            outside::AGENTDEF_GET,
            outside::AGENTDEF_SEAT_OF,
            READ,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [effects::RUN_ROWS];
    let spawn = VerbDecl::write(
        verbs::SPAWN,
        form::SPAWN,
        form::SPAWNED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &fx,
    );
    let step = VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            verbs::STEP,
            form::STEP,
            form::NOTHING,
            STANDING_GRANT_WORK,
            Undo::Unstated,
            &fx,
        )
        .calling(ports::SEAT, ports::SEAT_RUN)
    };
    vec![spawn, step]
}
