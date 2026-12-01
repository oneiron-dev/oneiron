//! A test-only stand-in of the `channels` pack: it declares the one verb this pack's hook names, `channels.send`,
//! so that a build holding the delivery pack opens (the build refuses a hook on a verb nobody declares). It proves
//! nothing of channels: its send writes no row and reaches nothing outside; it answers an empty output.
// NAMES[channels]: the verb's name, class and undo are the published names (shared names, `channels.md`); the pack
// has not landed. When it lands, `pack-channels` as a dev-dependency takes this file's place.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::OUTBOUND_SEND;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};

pub const PACK: Name = Name::new("channels");
pub const SEND: Name = Name::new("channels.send");
const EFFECT: Name = Name::new("channels.stand_in_send");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    d.verbs = vec![VerbDecl::write(SEND, Name::new("channels.form.send_args"), Name::new("channels.form.sent"), OUTBOUND_SEND, Undo::OneWay, &[EFFECT])];
    d
}

pub struct StandInBody;

impl CompiledBody for StandInBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
