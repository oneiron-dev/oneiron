//! A stand-in of the board's CALL of `board.section.fill`, built from the board's published names (one operation,
//! reach Inside, the request and answer forms by name; the caller names the one filler): a pack `board` whose one
//! read verb hands its arguments to the port filled by the views pack and answers the filler's bytes. The board pack
//! has not landed here; this stand-in calls as its names say the board calls.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, GrantAsked, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, RolePreset, VerbDecl, Version, read_input};

pub const ASK: Name = Name::new("board.section.ask");
const PORT: Name = Name::new("board.section");
const FILL: Name = Name::new("board.section.fill");
const REQUEST: Name = Name::new("board.form.section_request");
const ANSWER: Name = Name::new("board.form.section_answer");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("board"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![PortDecl::new(PORT, REQUEST, ANSWER).with(PortOperation::new(FILL, Reach::Inside, REQUEST, ANSWER))];
    d.verbs = vec![VerbDecl::read(ASK, REQUEST, ANSWER).calling(PORT, FILL)];
    d.words.error_words = vec![Name::new("board.no_such_entry")];
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![ASK] }];
    // A holder on the way narrows what the filler is shown: the board asks the core's read power for itself.
    d.grant_asked = GrantAsked { powers: [ASK, core_pack_api::decls::grant::powers::READ].into_iter().collect() };
    d
}

pub struct BoardCaller;

impl CompiledBody for BoardCaller {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let d = declaration();
        let verb = d.verbs.iter().find(|v| &v.name == name).ok_or_else(|| Refusal::new(Name::new("board.no_such_entry"), "no such verb"))?;
        let request = read_input(verb, &cx.place, input)?.args;
        let to = PortCall::new(PORT, FILL).filled_by(pack_vault_views::PACK);
        Ok(Answer { output: core.call_port(&to, &request, None).answered()?, ..Answer::default() })
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(Name::new("board.no_such_entry"), format!("no hook {hook}")))
    }
}
