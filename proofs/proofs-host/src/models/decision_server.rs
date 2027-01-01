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

use super::slot::Slot;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
};
use forms_model_call::Message;
use forms_model_call::{CallKind, Part};
use forms_model_slot::SlotRequest;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The pack, which a provider's row names as its filler.
pub const PACK: Name = Name::new("decision-server");
const SLOT: Slot = Slot {
    pack: PACK,
    describe: Name::new("decision-server.describe"),
    serve: Name::new("decision-server.serve"),
    answers: Name::new("decision-server.answers"),
    kind: CallKind::Score,
    answer_not_kept: false,
};

/// The weight of each model it holds, by the model's name here. A clone is the same server.
#[derive(Clone, Default)]
pub struct DecisionServer(Arc<Mutex<BTreeMap<String, f32>>>);

pub fn declaration() -> Declaration {
    SLOT.declaration()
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

    fn served(&self, request: SlotRequest) -> Option<Vec<Part>> {
        let weight = self.models().get(&request.model).copied()?;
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
        Some((0..).zip(candidates).map(score).collect())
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
        Ok(SLOT.answer(
            verb,
            input,
            || self.models().keys().cloned().collect(),
            |request| self.served(request),
        ))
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
