//! A pack that saves bytes by hand and has them scanned through `hubs.scanner`: the fixture for the door of the
//! scanner's port from another pack's seat. Its one verb hands the files it was given to the static pass of the
//! hubs pack and answers what the pass said. It keeps nothing.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PortCall, RolePreset, VerbDecl, Version, read_input};
use pack_hubs::forms::names as form;
use pack_hubs::ports;

pub const PACK: Name = Name::new("saver");
pub const SCAN_SAVED: Name = Name::new("saver.scan_saved");

pub struct Saver(Declaration);

pub fn saver() -> (Declaration, Saver) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(SCAN_SAVED, form::SCAN_REQUEST, form::SIGNAL).calling(ports::SCANNER, ports::SCANNER_SCAN)];
    d.words.role_presets = vec![RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![SCAN_SAVED] }];
    (d.clone(), Saver(d))
}

impl CompiledBody for Saver {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).expect("the saver has one verb");
        let request = read_input(verb, &cx.place, input)?.args;
        let signal = core.call_port(&PortCall::new(ports::SCANNER, ports::SCANNER_SCAN).filled_by(pack_hubs::PACK), &request, None).answered()?;
        Ok(Answer { output: signal, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
