//! A stand-in of the offering pack `esign`, for the tests only: it offers the port `esign.seal` with its five
//! operations as `esign`'s own declaration does (its NAMES at 34b5806e) and two verbs that call the port's seal and
//! verify with the request handed to them, byte for byte, filled by the pack the test names. `esign` itself has not
//! landed, so it cannot be a dev-dependency yet: then this file goes and the tests call through `esign`.
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, VerbDecl, Version};
use pack_document_seal::{PACK, port};

pub const CALL_SEAL: Name = Name::new("esign.test_call_seal");
pub const CALL_VERIFY: Name = Name::new("esign.test_call_verify");
const UNREADABLE: Name = Name::new("esign.unreadable");

pub struct EsignStandIn {
    declaration: Declaration,
}

/// The declaration and the body of the stand-in `esign`.
pub fn esign_stand_in() -> (Declaration, EsignStandIn) {
    let mut d = Declaration::new(Name::new("esign"), Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![
        PortDecl::new(port::SEAL, port::FORM_SEAL_REQUEST, port::FORM_SEAL_ANSWER)
            .with(PortOperation::new(port::INSPECT, Reach::Inside, port::FORM_INSPECT_REQUEST, port::FORM_INSPECTED))
            .with(PortOperation::new(port::CLEAN, Reach::Inside, port::FORM_CLEAN_REQUEST, port::FORM_CLEANED))
            .with(PortOperation::new(port::SEAL_ITEM, Reach::Inside, port::FORM_SEAL_REQUEST, port::FORM_SEAL_ANSWER))
            .with(PortOperation::new(port::VERIFY, Reach::Inside, port::FORM_VERIFY_REQUEST, port::FORM_VERIFY_ANSWER))
            .with(PortOperation::new(port::RENEW, Reach::Inside, port::FORM_RENEW_REQUEST, port::FORM_SEAL_ANSWER)),
    ];
    d.verbs = vec![
        VerbDecl::read(CALL_SEAL, port::FORM_SEAL_REQUEST, port::FORM_SEAL_ANSWER).calling(port::SEAL, port::SEAL_ITEM),
        VerbDecl::read(CALL_VERIFY, port::FORM_VERIFY_REQUEST, port::FORM_VERIFY_ANSWER).calling(port::SEAL, port::VERIFY),
    ];
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), EsignStandIn { declaration: d })
}

impl CompiledBody for EsignStandIn {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(UNREADABLE, "not a frame".to_string()))?.args;
        let operation = if name == &CALL_SEAL { port::SEAL_ITEM } else { port::VERIFY };
        // As `esign` calls it: the filler named by the Setting `esign.sealer`, here the pack under test.
        match core.call_port(&PortCall::new(port::SEAL, operation).filled_by(PACK), &request, None) {
            PortAnswer::Answered(output) => Ok(Answer { output, ..Answer::default() }),
            other => Err(other.answered().err().unwrap_or_else(|| Refusal::new(UNREADABLE, "no answer".to_string()))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
