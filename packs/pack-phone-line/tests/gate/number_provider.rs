//! A number the vault already holds: a small test pack, `numbers`, that fills `identity.provider` for the platform
//! `phone` as the names page of `identity` says a filler does: `describe` names its shape, `provision` answers the
//! number held with a reference of its own (no secret, no word of the number), `prove` answers held only for that
//! reference. It sends nothing and charges nothing: it stands for a number given to the vault before, so that the
//! real `identity` holds a live line for the agent (this pack's own `provision` makes none: G105, G73).
//!
//! It is also the line's BRIDGE (the provider of the number is the line's own bridge): `numbers.hold` keeps a report
//! of a call as the bridge read it off the network and arms the job `numbers.ring`, whose firing, the provider's own
//! act, reports it through `phone`'s own port `phone.bridge` to `phone.arrive` (the door in from the network is G24).
//! The outcome of each firing is kept.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, Undo, VerbDecl, Version};
use pack_channel_identity::forms::{AddressShape, Described, ProveRequest, Proved, ProvisionRequest, Provisioned, Released, names as form};
use pack_channel_identity::port;

pub const PROVIDER: Name = Name::new("numbers");
const UNREADABLE: Name = Name::new("numbers.unreadable");
/// The bridge keeps a report of a call and arms its ring.
pub const HOLD: Name = Name::new("numbers.hold");
/// The job whose firing reports the held call to `phone.arrive`.
const RING: Name = Name::new("numbers.ring");
const REPORT: Name = Name::new("numbers.report");
/// What `phone.arrive` answered a firing: its answer's bytes, or its refusal's word.
pub const OUTCOME: Name = Name::new("numbers.outcome");
const ROWS: Name = Name::new("numbers.rows");
const FORM: Name = Name::new("numbers.form");

/// The outcome of one firing, kept in the order of the firings.
pub type Outcome = Result<Vec<u8>, String>;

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
        // It gives the number back to the network: nothing is sent from this machine.
        VerbDecl::read(entry("release"), form::RELEASE_REQUEST, form::RELEASED).filling(port::PROVIDER, port::RELEASE),
    ];
    d.kinds = [REPORT, OUTCOME].map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table)).to_vec();
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.jobs = vec![JobDecl::new(RING, When::PerArming).at_its_subject().under_power(powers::WORK)];
    d.verbs.push(VerbDecl::write(HOLD, FORM, FORM, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: HOLD }, &[ROWS]));
    d.verbs.push(VerbDecl::write(RING, FORM, FORM, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: HOLD }, &[ROWS]).calling(pack_phone_line::port::BRIDGE, pack_phone_line::port::ARRIVED));
    d.ports_filled = vec![port::PROVIDER];
    let called = [powers::WORK, pack_channel_identity::verbs::READ];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.name.clone()).chain(called).collect();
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

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the request of {name} does not read as the port's form"));
        if name == &RING {
            let held = core_pack_api::armed_about(input)?;
            let report: Vec<u8> = view.get(&held).and_then(|row| row.read()).ok_or_else(unreadable)?;
            let to = PortCall::new(pack_phone_line::port::BRIDGE, pack_phone_line::port::ARRIVED).filled_by(pack_phone_line::PACK);
            let outcome: Outcome = match core.call_port(&to, &report, None) {
                PortAnswer::Answered(bytes) => Ok(bytes),
                PortAnswer::Refused(refusal) => Err(refusal.word.as_str().to_owned()),
                // An arrival is never held: a held one is kept as what it is, and the test sees it.
                other => Err(format!("not answered at once: {other:?}")),
            };
            let fired = view.scan(&OUTCOME, b"").len();
            let kept = Draft::of(RowKey::new(OUTCOME, format!("{fired:06}").into_bytes()), OUTCOME, cx.place.clone(), &outcome);
            return Ok(Answer { batch: Batch::new().put(kept), ..Answer::default() });
        }
        if name == &HOLD {
            let report = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
            let key = RowKey::new(REPORT, cx.act.to_stored().to_vec());
            let kept = Draft::of(key.clone(), REPORT, cx.place.clone(), &report);
            return Ok(Answer { batch: Batch::new().put(kept), ..Answer::default() }.arming(RING, key, cx.at));
        }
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
            "numbers.release" => out(&Released::Done),
            _ => Err(unreadable()),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
