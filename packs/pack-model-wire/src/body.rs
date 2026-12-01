//! The body of one wire: the entries that fill `model.slot` (and, for the hosted speech wire, `agentvoice.cloner`).
//! The core runs an entry only after the Gate has judged the call; the entry is handed the caller's request as the
//! `args` of its frame, at the caller's place, with its own Settings and view.

use crate::Wire;
use crate::declaration::declaration;
use crate::forms::{CallKind, ModelHere, SlotDescribed};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The body of one wire.
pub struct WireBody {
    wire: Wire,
    declaration: Declaration,
}

/// The body of `wire`: hand it with [`crate::declaration`] of the same wire to the host.
pub fn body(wire: Wire) -> WireBody {
    WireBody { wire, declaration: declaration(wire) }
}

impl WireBody {
    fn refusal(&self, last: &str, why: impl Into<String>) -> Refusal {
        Refusal::new(self.wire.name(last), why.into())
    }

    /// The request of an entry: the `args` of the core's frame.
    fn args(&self, entry: &Name, input: &[u8]) -> Result<Vec<u8>, Refusal> {
        postcard::from_bytes::<ActInput>(input).map(|frame| frame.args).map_err(|_| self.refusal(crate::words::UNREADABLE, format!("the input of {entry} is not the core's frame")))
    }

    /// The kinds of call this wire carries.
    pub fn kinds(&self) -> Vec<CallKind> {
        use CallKind::*;
        match self.wire {
            Wire::Chat | Wire::Messages | Wire::Gemini | Wire::Responses => vec![Generate],
            Wire::SystemOne => vec![Tag],
            Wire::Embed => vec![Embed],
            Wire::Rerank => vec![Rerank, Score],
            Wire::SpeechHosted => vec![Transcribe, Speak],
            Wire::SpeechSoniox => vec![Transcribe],
            Wire::SpeechVoxcpm2 | Wire::SpeechIrodori => vec![Speak],
            Wire::ImageOpenai | Wire::ImageGemini | Wire::ImageOpenrouter | Wire::ImageComfyui => vec![Image],
        }
    }
}

impl CompiledBody for WireBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _request = self.args(name, input)?;
        if name == &self.wire.describe() {
            // A remote wire names no model of its own: the catalogue's offers name the provider's models.
            let _ = ModelHere { model: String::new(), ready: true, kinds: self.kinds() };
            return Ok(Answer { output: postcard::to_allocvec(&SlotDescribed::default()).expect("plain data"), ..Answer::default() });
        }
        Err(self.refusal(crate::words::NOT_CARRIED, format!("{name} is not built yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
