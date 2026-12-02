//! Another offer of the hub for the role `asr`: a filler that writes the same words for any audio. It stands for
//! whatever else the vault transcribes with when this pack's offer is not ready for the caller.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{CallKind, Finish, ModelHere, Part, SlotAnswer, SlotDescribed, Terminal};
use pack_model_routing::port;

pub const PACK: Name = Name::new("other-asr");
const SERVE: Name = Name::new("other-asr.serve");
const DESCRIBE: Name = Name::new("other-asr.describe");
pub const MODEL: &str = "other-asr-model";
pub const WORDS: &str = "other-offer-words-27aa";

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![
        VerbDecl::read(SERVE, form::SLOT_REQUEST, form::SLOT_ANSWER).filling(port::SLOT, port::SERVE),
        VerbDecl::read(DESCRIBE, form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE),
    ];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [SERVE, DESCRIBE].into_iter().collect();
    d
}

pub struct Other(Declaration);

pub fn body() -> Other {
    Other(declaration())
}

impl CompiledBody for Other {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let output = if name == &DESCRIBE {
            postcard::to_allocvec(&SlotDescribed { models: vec![ModelHere { model: MODEL.into(), ready: true, kinds: vec![CallKind::Transcribe] }], serve_keeps_no_answer: true })
        } else {
            let terminal = Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None };
            postcard::to_allocvec(&SlotAnswer::Served { parts: vec![Part::Text { text: WORDS.into(), signature: None }], terminal })
        };
        Ok(Answer { output: output.expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
