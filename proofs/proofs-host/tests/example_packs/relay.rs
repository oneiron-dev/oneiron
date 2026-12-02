//! The example pack `relay`, built from a pack's seat: its one verb calls the hub's one-way send of the draft
//! (`hub.send_draft`, of ANOTHER pack) and names among the rows that run binds the rows its own caller named, or the
//! hub's draft row when its caller named none: rows of the hub's plain tables that the relay's own view is never
//! given. Its frame is the hub's: the bytes it is handed go on as they are.

use super::model_hub::hub;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, RolePreset, Undo, VerbDecl, Version};

pub const PACK: Name = Name::new("relay");
/// A write: the hub's send of the draft, called with the caller's input, naming the hub's draft row.
pub const SEND_HUBS_DRAFT: Name = Name::new("relay.send_hubs_draft");
const EFFECT_RELAYED: Name = Name::new("relay.relayed");
const UNREADABLE: Name = Name::new("relay.unreadable");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: EFFECT_RELAYED, guarded: false }];
    d.verbs = vec![VerbDecl::write(SEND_HUBS_DRAFT, Name::new("relay.ask"), Name::new("relay.reply"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[EFFECT_RELAYED])];
    d.words.error_words = vec![UNREADABLE];
    d.grant_asked.powers = [SEND_HUBS_DRAFT, hub::SEND_DRAFT].into_iter().collect();
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![SEND_HUBS_DRAFT] }];
    d
}

pub fn body() -> Relay {
    Relay(declaration())
}

pub struct Relay(Declaration);

impl CompiledBody for Relay {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(UNREADABLE, "the input is no frame"))?;
        let binds = if frame.binds.is_empty() { vec![hub::draft_key()] } else { frame.binds };
        let named = ActInput { args: frame.args, binds, ..ActInput::default() };
        match core.call_verb(&hub::SEND_DRAFT, &named.encode()) {
            InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => Err(Refusal::new(UNREADABLE, "the inner answer is not at hand")),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
