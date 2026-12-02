//! A fixture of the tests, not a pack of the engine: it offers the port `board.section` under the board pack's
//! published names and has one read verb that asks the tasks pack's entry for its section, so that the entry is
//! reached the way the board reaches it (a call of the port, filled by `tasks`, at the caller's place and for the
//! caller). When the board pack has landed it replaces this file as a dev-dependency.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, RolePreset, VerbDecl, Version};
use pack_tasks::ports;

pub const PACK: Name = Name::new("board");
/// The fixture's one verb: the request in, the filler's answer out.
pub const PEEK: Name = Name::new("board.frame.peek");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![PortDecl::new(ports::BOARD_SECTION, ports::BOARD_FORM_REQUEST, ports::BOARD_FORM_ANSWER).with(PortOperation::new(ports::BOARD_SECTION_FILL, Reach::Inside, ports::BOARD_FORM_REQUEST, ports::BOARD_FORM_ANSWER))];
    d.verbs = vec![VerbDecl::read(PEEK, ports::BOARD_FORM_REQUEST, ports::BOARD_FORM_ANSWER).calling(ports::BOARD_SECTION, ports::BOARD_SECTION_FILL)];
    d.words.error_words = vec![Name::new("board.input_unreadable")];
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![PEEK] }];
    // Every holder on the way narrows the filler's view: the board reads Memory's rows too.
    d.grant_asked.powers = [core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d
}

pub struct Caller(Declaration);

pub fn body() -> Caller {
    Caller(declaration())
}

impl CompiledBody for Caller {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(Name::new("board.input_unreadable"), "the frame does not read"))?.args;
        let filled = PortCall::new(ports::BOARD_SECTION, ports::BOARD_SECTION_FILL).filled_by(pack_tasks::PACK);
        Ok(Answer { output: core.call_port(&filled, &request, None).answered()?, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
