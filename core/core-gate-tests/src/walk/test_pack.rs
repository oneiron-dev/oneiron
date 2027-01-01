use crate::laboratory::{Pack, pack_of, says, table};
use core_pack_api::{Answer, BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version};
use core_base::register::Name;
use core_rows::store::{Batch, Draft, Expected, RowKey};

pub(super) const PACK: Name = Name::new("walknote");
const NOTE: Name = Name::new("walknote.note");
pub(super) const WRITE: Name = Name::new("walknote.write");
const COUNT: Name = Name::new("walknote.count");
const KEEP: Name = Name::new("walknote.keep");

pub(super) fn notes() -> Pack {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![table(&NOTE)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(WRITE, Name::new("walknote.text"), Name::new("walknote.done"), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: WRITE }, &[KEEP]),
        VerbDecl::read(COUNT, Name::new("walknote.nothing"), Name::new("walknote.count")),
    ];
    pack_of(d, |run| {
        if run.verb == &COUNT {
            return Ok(says(&(run.view.scan(&NOTE, b"").len() as u32)));
        }
        assert_eq!(run.verb, &WRITE);
        let text = run.args::<String>();
        let key = RowKey::new(NOTE, text.as_bytes().to_vec());
        let batch = Batch::new().expect(key.clone(), Expected::Absent)
            .put(Draft::of(key, NOTE, run.cx.place, &text));
        Ok(Answer { output: b"written".to_vec(), batch, ..Answer::default() })
    })
}

pub(super) const PAID: Name = Name::new("walkpaid");
const ORDER: Name = Name::new("walkpaid.order");
pub(super) const BUY: Name = Name::new("walkpaid.buy");
pub(super) const UNIT: Name = Name::new("walkpaid.credit");
const ORDERS: Name = Name::new("walkpaid.orders");

pub(super) fn paid() -> Pack {
    let mut d = Declaration::new(PAID, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![table(&ORDER)];
    d.effects = vec![EffectDecl { name: ORDERS, guarded: false }];
    let mut buy = VerbDecl::write(BUY, Name::new("walkpaid.what"), Name::new("walkpaid.done"), core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[ORDERS]);
    buy.losses = vec![core_decls::setting::Loss::MoneyLeaving];
    buy.money = Some(core_pack_api::MoneyOut { quote: core_pack_api::Quote::Input { unit: UNIT }, payer: core_pack_api::PayerLine::Input });
    d.verbs = vec![buy];
    pack_of(d, |run| {
        assert_eq!(run.verb, &BUY);
        let what = run.args::<String>();
        let key = RowKey::new(ORDER, what.as_bytes().to_vec());
        let batch = Batch::new().put(Draft::of(key, ORDER, run.cx.place, &what));
        Ok(Answer { output: b"ordered".to_vec(), batch, ..Answer::default() })
    })
}
