//! The pack `compute` as the payer: its create is a priced act, bound to one row that says what was agreed. The body
//! reads the hold back from the Gate before it asks the provider, so a create that is not metered stays inside.

use crate::calling_pack::{CallingBody, caller};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::Loss;
use core_pack_api::gate_facts::{self, EffectMoney, EffectMoneyAnswer, EffectMoneyRequest};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, Answer, BoundEnvelope, CompiledBody, CoreCalls, HookOutcome, HookPoint, MoneyOut,
    PayerLine, Pin, PortAnswer, PortCall, Quote, Undo, VerbDecl, read_input,
};
use forms_compute::names::{PACK_COMPUTE, RENT, form, op, provider, unit};
use forms_compute::rent::Up;
use forms_compute::{kit::idem, read_whole};

/// Writes what one create may cost, and for which offer.
pub const AGREE: Name = Name::new("compute.call.agree");
const AGREED: Name = Name::new("compute.agreed");
/// Asks the provider for a create though no hold stands for it: the same call as the paid one, without its checks.
pub const UNHELD: Name = Name::new("compute.call.unheld");
/// The act runs under no metered hold of this create.
pub const NO_HOLD: Name = Name::new("compute.no_hold");

#[derive(Clone)]
pub struct Payer(pub CallingBody);

impl Payer {
    pub fn new() -> Payer {
        let mut calling = CallingBody::compute();
        let d = &mut calling.declaration;
        d.kinds
            .push(KindDecl::new(AGREED, AGREED, Shape::Table).both_stand());
        let up = caller(&PACK_COMPUTE, &op::UP);
        let pays = d.verbs.iter_mut().find(|verb| verb.name == up).unwrap();
        let unheld = VerbDecl {
            name: UNHELD,
            ..pays.clone()
        };
        let effects = pays.effects.clone();
        *pays = pays
            .clone()
            .calling(gate_facts::PORT, gate_facts::EFFECT_MONEY);
        pays.losses = vec![Loss::MoneyLeaving];
        pays.money = Some(MoneyOut {
            quote: Quote::Input {
                unit: unit::USD_MICRO,
            },
            payer: PayerLine::Input,
        });
        let agree = VerbDecl::write(
            AGREE,
            form::UP,
            form::RENT_STATE,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &effects,
        );
        d.verbs.extend([agree, unheld]);
        d.words.error_words.push(NO_HOLD);
        Payer(calling)
    }

    fn agree(&self, cx: &ActContext, view: &dyn View, ask: &Up) -> Answer {
        let key = agreed(ask);
        let was = view.get(&key);
        let expected = was.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let says = (idem::offer_digest(&ask.offer), ask.offer.maximum, cx.at);
        let draft = Draft::in_form(key.clone(), AGREED, cx.place, &says).unwrap();
        Answer {
            batch: Batch::new().expect(key, expected).put(draft),
            ..Answer::default()
        }
    }

    fn pay(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let ask: Up = read_whole(args).unwrap();
        let row = view.get(&agreed(&ask));
        let row = row.ok_or_else(|| Refusal::new(NO_HOLD, "nothing was agreed"))?;
        // What was agreed is this offer and this maximum, and not another one under the same key.
        let (offer, most, _): (Id, u64, Moment) = row.read_in_form().unwrap();
        if (offer, most) != (idem::offer_digest(&ask.offer), ask.offer.maximum) {
            return Err(Refusal::new(NO_HOLD, "another offer was agreed"));
        }
        let asked = EffectMoneyRequest {
            effect: ask.effect,
            place: None,
        };
        let call = PortCall::new(gate_facts::PORT, gate_facts::EFFECT_MONEY);
        let money = core.call_port(&call, &asked.encode(), None).answered()?;
        let stands = match EffectMoneyAnswer::read(&money).unwrap().money {
            EffectMoney::Reserved(lease) => {
                (lease.unit, lease.amount, lease.provider)
                    == (
                        unit::USD_MICRO,
                        ask.offer.maximum,
                        ask.ctx.provider.to_string(),
                    )
            }
            _ => false,
        };
        if !stands {
            return Err(Refusal::new(NO_HOLD, "no hold of this create stands"));
        }
        let bound = BoundEnvelope::of_row(agreed(&ask), row.version(), cx.actor.id);
        let call = PortCall::new(RENT, op::UP).filled_by(provider::STANDIN);
        match core.call_port(&call, args, Some(&bound)) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            other => Ok(Answer {
                output: other.answered()?,
                ..Answer::default()
            }),
        }
    }
}

fn agreed(ask: &Up) -> RowKey {
    RowKey::by_id(AGREED, ask.create_key)
}

impl CompiledBody for Payer {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = || {
            let verbs = &self.0.declaration.verbs;
            let verb = verbs.iter().find(|verb| &verb.name == name).unwrap();
            read_input(verb, &cx.place, input).map(|read| read.args)
        };
        match name {
            n if n == &AGREE => Ok(self.agree(cx, view, &read_whole(&args()?).unwrap())),
            n if n == &caller(&PACK_COMPUTE, &op::UP) => self.pay(cx, view, &args()?, core),
            _ => self.0.call(name, cx, view, input, core),
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
