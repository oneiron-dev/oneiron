//! A caller of the real wire fillers on the model slot.

use crate::harness::{Call, installed, probe};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::Place;
use core_pack_api::{
    Answer, BodyForm, Declaration, EffectDecl, PortAnswer, PortCall, PortDecl,
    PortOperation, Reach, Undo, VerbDecl, Version, read_input,
};
use pack_model_wire::forms::names as form;
use pack_model_wire::{Wire, body, declaration};
use proofs_host::{Build, Service, Vault};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("model");
pub const SLOT: Name = Name::new("model.slot");
pub const SERVE: Name = Name::new("model.slot.serve");
pub const DESCRIBE: Name = Name::new("model.slot.describe");
/// One attempt at the filler the input names: the stand-in of `model.attempt.free`.
pub const ATTEMPT: Name = Name::new("model.attempt");
/// What the filler the input names describes.
pub const DESCRIBED: Name = Name::new("model.described");
const FORM_ATTEMPT: Name = Name::new("model.form.attempt");
const FORM_FILLER: Name = Name::new("model.form.filler");
const UNREADABLE: Name = Name::new("model.unreadable");
const REQUEST_SENT: Name = Name::new("model.request_sent");

/// The input of [`ATTEMPT`]: the filler and the port's request, encoded.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attempt {
    pub filler: Name,
    pub request: Vec<u8>,
}

pub fn declaration_of_the_caller() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![PortDecl::new(SLOT, form::SLOT_REQUEST, form::SLOT_ANSWER)
        .with(PortOperation::new(SERVE, Reach::Inside, form::SLOT_REQUEST, form::SLOT_ANSWER))
        .with(PortOperation::new(DESCRIBE, Reach::Inside, form::NOTHING, form::SLOT_DESCRIBED))];
    let mut attempt = VerbDecl::write(ATTEMPT, FORM_ATTEMPT, form::SLOT_ANSWER, REVERSIBLE_WORK, Undo::OneWay, &[REQUEST_SENT]).calling(SLOT, SERVE);
    attempt.answer_not_kept = true;
    d.verbs = vec![attempt, VerbDecl::read(DESCRIBED, FORM_FILLER, form::SLOT_DESCRIBED).calling(SLOT, DESCRIBE)];
    d.effects = vec![EffectDecl { name: REQUEST_SENT, guarded: false }];
    d.words.error_words = vec![UNREADABLE];
    d
}

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("model-wire.tests"), &[b"home"]))
}

pub fn vault_reaching(service: &Service, hosts: &[&str]) -> Vault {
    let caller = declaration_of_the_caller();
    let verbs = caller.verbs.clone();
    let handler = probe(&caller, move |Call { name, cx, input, core, .. }| {
        let verb = verbs.iter().find(|verb| &verb.name == name)
            .ok_or_else(|| Refusal::new(UNREADABLE, "no such verb"))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let answer = if name == &ATTEMPT {
            let attempt: Attempt = postcard::from_bytes(&args)
                .map_err(|_| Refusal::new(UNREADABLE, "the attempt"))?;
            core.call_port(&PortCall::new(SLOT, SERVE).filled_by(attempt.filler), &attempt.request, None)
        } else {
            let filler: Name = postcard::from_bytes(&args)
                .map_err(|_| Refusal::new(UNREADABLE, "the filler"))?;
            core.call_port(&PortCall::new(SLOT, DESCRIBE).filled_by(filler), &[], None)
        };
        match answer {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            other => Ok(Answer { output: other.answered()?, ..Answer::default() }),
        }
    });
    let mut build = Build::default().with_pack(caller, handler);
    for wire in Wire::ALL {
        build = build.with_pack(declaration(wire), body(wire));
    }
    for host in hosts {
        build = build.reaching(host, service);
    }
    installed(build)
}
