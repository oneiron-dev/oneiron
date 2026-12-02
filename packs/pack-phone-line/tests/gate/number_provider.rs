//! A number the vault already holds: a small test pack, `numbers`, that fills `identity.provider` for the platform
//! `phone` as the names page of `identity` says a filler does: `describe` names its shape, `provision` answers the
//! number held with a reference of its own (no secret, no word of the number), `prove` answers held only for that
//! reference. It sends nothing and charges nothing: it stands for a number given to the vault before, so that the
//! real `identity` holds a live line for the agent (this pack's own `provision` makes none: G105, G73).

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version};
use pack_channel_identity::forms::{AddressShape, Described, ProveRequest, Proved, ProvisionRequest, Provisioned, names as form};
use pack_channel_identity::port;

pub const PROVIDER: Name = Name::new("numbers");
const UNREADABLE: Name = Name::new("numbers.unreadable");

/// The provider's reference to the number under a make's key: its own instance and account, visibly made up.
pub fn reference() -> Vec<u8> {
    b"numbers.example.net/stand-in-number-0001".to_vec()
}

pub struct Numbers(Declaration);

pub fn numbers() -> (Declaration, Numbers) {
    let mut d = Declaration::new(PROVIDER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let entry = |last: &str| Name::parse(&format!("numbers.{last}")).expect("a name under the pack's own");
    d.verbs = vec![
        VerbDecl::read(entry("describe"), form::NOTHING, form::DESCRIBED).filling(port::PROVIDER, port::DESCRIBE),
        // It sends nothing: the number is the vault's already. A read, as a write with no effect is refused.
        VerbDecl::read(entry("provision"), form::PROVISION_REQUEST, form::PROVISIONED).filling(port::PROVIDER, port::PROVISION),
        VerbDecl::read(entry("prove"), form::PROVE_REQUEST, form::PROVED).filling(port::PROVIDER, port::PROVE),
    ];
    d.ports_filled = vec![port::PROVIDER];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.name.clone()).collect();
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), Numbers(d))
}

fn out<T: serde::Serialize>(value: &T) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(value).expect("plain data"), ..Answer::default() })
}

impl CompiledBody for Numbers {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the request of {name} does not read as the port's form"));
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        match name.as_str() {
            "numbers.describe" => out(&Described { platform: Name::new("phone"), shapes: vec![AddressShape::OwnAddress], rotates: false, price_minor: None, currency: None }),
            "numbers.provision" => {
                let _: ProvisionRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                out(&Provisioned::Held { login: None, reference: reference() })
            }
            "numbers.prove" => {
                let asked: ProveRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                out(&if asked.reference == reference() { Proved::Held { login: None, reference: reference() } } else { Proved::CannotTell })
            }
            _ => Err(unreadable()),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
