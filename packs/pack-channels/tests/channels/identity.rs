//! A stand-in for the pack `identity` (the crate `pack-channel-identity`), which is not built yet. It answers
//! `identity.select` as that pack's brief (section 2) describes the verb: which address speaks here; when none
//! fits it answers `identity.none_fits` and offers no other face.
//!
//! THE REAL SELECTOR IS NOT BUILT (a thread's passport first, then the rule rows): this one answers from the list
//! its test hands it, by the thread's platform. It proves that the channels pack ASKS, at the thread's own place,
//! and sends under the answer; it proves nothing about how an identity is chosen.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PlaceFrom, RolePreset, VerbDecl, Version};
use forms_channel_identity::Face;
use pack_channels::forms::{SelectArgs, Selected};
use pack_channels::identity::SELECT;

const NONE_FITS: Name = Name::new("identity.none_fits");

/// The address the stand-in answers for every platform it speaks on: an address at an example domain.
pub const ADDRESS: &str = "agent@platform.example";

pub struct Selector {
    declaration: Declaration,
    /// The platforms an identity speaks on, with that identity.
    speaks: Vec<(String, Id)>,
}

/// The declaration and the body of the stand-in: `identity` speaks on each of `platforms` and on no other.
pub fn selector(platforms: &[&str], identity: Id) -> (Declaration, Selector) {
    let mut d = Declaration::new(Name::new("identity"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut select = VerbDecl::read(SELECT, Name::new("identity.form.select_args"), Name::new("identity.form.selected"));
    select.place = PlaceFrom::Input;
    d.verbs = vec![select];
    d.words.error_words = vec![NONE_FITS];
    d.words.role_presets = vec![RolePreset { role: ADMIN, powers: vec![SELECT] }, RolePreset { role: MEMBER, powers: vec![SELECT] }];
    (d.clone(), Selector { declaration: d, speaks: platforms.iter().map(|platform| (platform.to_string(), identity)).collect() })
}

impl CompiledBody for Selector {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let none_fits = || Refusal::new(NONE_FITS, "no address fits this thread, and no other face is offered");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| none_fits())?;
        let args: SelectArgs = postcard::from_bytes(&frame.args).map_err(|_| none_fits())?;
        let (_, identity) = self.speaks.iter().find(|(platform, _)| platform == args.platform.as_str()).ok_or_else(none_fits)?;
        let chosen = Selected {
            identity: *identity,
            address: ADDRESS.to_string(),
            face: Face::AgentNamedAddress,
            facet: None,
            pinned: false,
        };
        Ok(Answer { output: postcard::to_allocvec(&chosen).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
