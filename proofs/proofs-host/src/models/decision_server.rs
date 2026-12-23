//! A small pack that serves decisions on this machine: it fills `model.slot` and answers a `Score` call by itself, with
//! no worker behind it. A test hands it the file of each model it holds, by the name an offer gives the model here
//! (`wire_model`); `model.here.report` then hears of them. A model is what [`super::decision_worker`]'s program makes
//! of such a file, one weight in its last four bytes, and a candidate `{"x":<number>}` scores the weight times the
//! number.
//!
//! ```text
//! let server = DecisionServer::default();
//! opening.compiled.push(decision_server::declaration());
//! opening.bodies.push(Arc::new(server.clone()));
//! server.holds("decision/first", &file);
//! ```

use super::encode;
use crate::decode;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use forms_model_call::{
    CallKind, Failure, FailureClass, Finish, Message, Part, SlotAnswer, Terminal,
};
use forms_model_slot::{ModelHere, SlotDescribed, SlotRequest};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The pack, which a provider's row names as its filler.
pub const PACK: Name = Name::new("decision-server");
const DESCRIBE: Name = Name::new("decision-server.describe");
const SERVE: Name = Name::new("decision-server.serve");
const ANSWERS: Name = Name::new("decision-server.answers");
/// The port it fills.
const SLOT: Name = Name::new("model.slot");

/// The weight of each model it holds, by the model's name here. A clone is the same server.
#[derive(Clone, Default)]
pub struct DecisionServer(Arc<Mutex<BTreeMap<String, f32>>>);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: ANSWERS,
        guarded: false,
    }];
    let nothing = Name::new("model.form.nothing");
    let described = Name::new("model.form.slot_described");
    let request = Name::new("model.form.slot_request");
    let answer = Name::new("model.form.slot_answer");
    let undo = Undo::Unstated;
    let serve = VerbDecl::write(SERVE, request, answer, REVERSIBLE_WORK, undo, &[ANSWERS]);
    d.verbs = vec![
        VerbDecl::read(DESCRIBE, nothing, described)
            .filling(SLOT, Name::new("model.slot.describe")),
        serve.filling(SLOT, Name::new("model.slot.serve")),
    ];
    d.ports_filled = vec![SLOT];
    d.grant_asked.powers = [DESCRIBE, SERVE].into_iter().collect();
    d
}

/// A candidate, of whose text the model reads the one number.
#[derive(Deserialize)]
struct Candidate {
    x: f32,
}

impl DecisionServer {
    /// From now on the server holds the model of this file under this name.
    pub fn holds(&self, model: &str, file: &[u8]) {
        let weight = file.last_chunk().expect("the file ends on a weight");
        let weight = f32::from_le_bytes(*weight);
        self.models().insert(model.to_string(), weight);
    }

    fn models(&self) -> MutexGuard<'_, BTreeMap<String, f32>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn described(&self) -> SlotDescribed {
        let here = |model: &String| ModelHere {
            model: model.clone(),
            ready: true,
            kinds: vec![CallKind::Score],
        };
        SlotDescribed {
            models: self.models().keys().map(here).collect(),
            serve_keeps_no_answer: false,
        }
    }

    /// The score of each message after the first, by the model the request names.
    fn served(&self, request: &SlotRequest) -> SlotAnswer {
        let Some(weight) = self.models().get(&request.model).copied() else {
            return SlotAnswer::Failed(Failure::of(FailureClass::InvalidRequest));
        };
        let score = |(index, message): (u32, &Message)| {
            let [Part::Text { text, .. }] = &message.parts[..] else {
                panic!("a candidate is one text: {message:?}")
            };
            let Candidate { x } = serde_json::from_str(text).expect("a candidate names its x");
            Part::Score {
                index,
                score: weight * x,
            }
        };
        let candidates = request.messages.iter().skip(1);
        SlotAnswer::Served {
            parts: (0..).zip(candidates).map(score).collect(),
            terminal: Terminal {
                finish: Finish::Stop,
                usage: None,
                model_answered: None,
                partial: None,
            },
        }
    }
}

impl CompiledBody for DecisionServer {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(
        &self,
        verb: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let output = if *verb == DESCRIBE {
            encode(&self.described())
        } else {
            let frame: ActInput = decode(input);
            encode(&self.served(&decode(&frame.args)))
        };
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
