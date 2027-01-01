//! Three independent pack declarations. Recording calls outside the vault distinguishes
//! an untouched taker from a rolled-back write.
use crate::{market, test_pack};
use core_pack_api::base::{Id, Purpose, register::Name};
use core_pack_api::decls::{checkin::classes, grant::roles};
use core_pack_api::{
    Answer, BodyForm, Declaration, EffectDecl, PortCall, RolePreset, Undo, VerbDecl, Version, read_input,
};
use pack_hubs::{
    forms::{Fetched, Taken, names as form},
    ports,
};
use proofs_host::{Build, decode, models::encode};
use std::sync::{Arc, Mutex};

pub const KEEPER: Name = Name::new("keeper");
pub const KIND: Name = Name::new("keeper.thing");
pub const KEPT: Name = Name::new("keeper.kept");
pub const SCAN_SAVED: Name = Name::new("saver.scan_saved");
const TAKE: Name = Name::new("keeper.take");
const FORGET: Name = Name::new("keeper.forget");

pub type Calls = Arc<Mutex<Vec<Fetched>>>;

pub fn version_of(hash: &str) -> Id {
    Id::of(Purpose::new("keeper.version"), &[hash.as_bytes()])
}

pub fn peers(build: Build, calls: &Calls) -> Build {
    let mut saver = Declaration::new(Name::new("saver"), Version::new(0, 1, 0));
    saver.verbs = vec![
        VerbDecl::read(SCAN_SAVED, form::SCAN_REQUEST, form::SIGNAL).calling(ports::SCANNER, ports::SCANNER_SCAN),
    ];
    saver.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![SCAN_SAVED] }];

    let mut keeper = Declaration::new(KEEPER, Version::new(0, 1, 0));
    let effect = Name::new("keeper.record");
    keeper.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
    keeper.verbs = vec![
        VerbDecl::write(
            TAKE,
            form::FETCHED,
            form::TAKEN,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb { verb: FORGET },
            &[effect.clone()],
        )
        .filling(ports::TAKER, ports::TAKER_TAKE),
        VerbDecl::write(FORGET, form::NOTHING, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[effect]),
    ];
    keeper.ports_filled = vec![ports::TAKER];
    keeper.grant_asked.powers.insert(TAKE);
    keeper.words.purposes = vec![Name::new("keeper.version")];

    [market::declaration(), saver, keeper].into_iter().fold(build, |b, mut d| {
        d.body = BodyForm::Compiled;
        let calls = calls.clone();
        let verbs = d.verbs.clone();
        let peer = test_pack::probe(&d, move |call| {
            let name = call.name;
            let decl = verbs.iter().find(|v| v.name == *name).unwrap();
            let args = read_input(decl, &call.cx.place, call.input)?.args;
            let output = if name == &SCAN_SAVED {
                let port = PortCall::new(ports::SCANNER, ports::SCANNER_SCAN).filled_by(pack_hubs::PACK);
                call.core.call_port(&port, &args, None).answered()?
            } else if name == &TAKE {
                let fetched: Fetched = decode(&args);
                let version = version_of(&fetched.content_hash);
                calls.lock().unwrap().push(fetched);
                encode(&Taken { version, state: KEPT })
            } else if name == &FORGET {
                Vec::new()
            } else {
                market::answer(call.core, name, &args)?
            };
            Ok(Answer { output, ..Default::default() })
        });
        b.with_pack(d, peer)
    })
}
