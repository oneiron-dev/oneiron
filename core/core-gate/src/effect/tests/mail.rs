use super::*;
use crate::call::tests::{
    done,
    rooted::{Caller, Vault, open_args},
};
use crate::core_body::part_a::setting::{SET, SlotValue};
use crate::effect::read::ReadAnswer;
use crate::open::vault_place;
use crate::walk::verbs::{Call, verbs};
use core_decls::secret::{RequestClass, RequestShape};
use core_line::LineId;
use core_pack_api::{
    ActInput, Answer, Cost, FarAnswer, InnerCall, MoneyOut, PayerLine, PortCall, PortOperation,
    Quote, Reach, Undo,
};
use core_setting::SettingPlace;
use std::sync::atomic::{AtomicBool, Ordering};

pub const SEND_TWO: Name = Name::new("mail.send_two");
pub const PAID_SEND: Name = Name::new("mail.paid_send");
pub const READ_AND_SEND: Name = Name::new("mail.paid_read_and_send");
pub const METERED_SEND: Name = Name::new("mail.metered_send");
pub const SMTP_SEARCH: Name = Name::new("mail.smtp.search");
const SMTP_SEND: Name = Name::new("mail.smtp.send");
const USD: Name = Name::new("usd");
const MESSAGE: Name = Name::new("mail.message");
const SENT: Name = Name::new("mail.sent");
const DELIVERED: Name = Name::new("mail.message_sent");

pub fn verb(name: Name) -> VerbDecl {
    VerbDecl::write(
        name,
        MESSAGE,
        SENT,
        classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[DELIVERED],
    )
}

fn base(send: bool) -> Declaration {
    let mut mail = Declaration::new(MAIL, Version::new(1, 0, 0));
    mail.body = BodyForm::Compiled;
    mail.effects = vec![EffectDecl {
        name: DELIVERED,
        guarded: false,
    }];
    let shape = |method: &str, path: &str, class| RequestShape {
        host: "smtp.example".into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    mail.requests.shapes = vec![shape("GET", "/status", RequestClass::Read)];
    if send {
        mail.requests.shapes.push(shape("POST", "/send", RequestClass::Send));
    }
    mail
}

pub(super) fn declaration(send: bool) -> Declaration {
    const SEND_ONCE: Name = Name::new("mail.smtp.send_once");
    let mut mail = base(send);
    let idempotent = verb(MAIL_SEND_IDEMPOTENT).calling(SMTP, SEND_ONCE);
    let mut unkept = verb(MAIL_SEND_UNKEPT);
    unkept.answer_not_kept = true;
    mail.verbs = vec![verb(MAIL_SEND), idempotent, unkept];
    let mut once = PortOperation::new(SEND_ONCE, Reach::EffectOutside, MESSAGE, SENT);
    once.safe_to_repeat = true;
    mail.ports_offered = vec![PortDecl::new(SMTP, MESSAGE, SENT).with(once)];
    mail
}

pub fn search_shape() -> RequestShape {
    RequestShape {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/search".into(),
        class: RequestClass::Pay,
    }
}

pub fn search(body: &[u8]) -> Vec<u8> {
    RequestFrame {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/search".into(),
        body: body.to_vec(),
        ..RequestFrame::default()
    }
    .encode()
}

pub fn installed(script: &Arc<Script>) -> (Vault, core_pack_api::Pin) {
    let mut decl = base(true);
    let paid = |name| {
        let mut v = verb(name);
        v.losses = vec![core_decls::setting::Loss::MoneyLeaving];
        v.money = Some(MoneyOut {
            quote: Quote::Input { unit: USD },
            payer: PayerLine::Input,
        });
        v
    };
    decl.verbs = vec![
        verb(MAIL_SEND).calling(SMTP, SMTP_SEND),
        verb(SEND_TWO),
        paid(PAID_SEND).calling(SMTP, SMTP_SEND),
        paid(READ_AND_SEND)
            .calling(SMTP, SMTP_SEARCH)
            .calling(SMTP, SMTP_SEND),
        paid(METERED_SEND).calling(SMTP, SMTP_SEND),
    ];
    let mut send = PortOperation::new(SMTP_SEND, Reach::EffectOutside, MESSAGE, SENT);
    send.look_up = true;
    let read = PortOperation::new(SMTP_SEARCH, Reach::ReadOutside, MESSAGE, SENT);
    decl.ports_offered = vec![PortDecl::new(SMTP, MESSAGE, SENT).with(read).with(send)];
    decl.requests.shapes.push(search_shape());

    let stale = AtomicBool::new(true);
    let pin = decl.pin();
    let body = verbs(
        pin.clone(),
        move |Call {
                  verb, input, core, ..
              }| {
            let mut answer = Answer::default();
            if *verb == SEND_TWO {
                for msg in ["first-msg", "second-msg"] {
                    let result = core.call_verb(&MAIL_SEND, &input_of(&msg));
                    assert!(
                        matches!(result, InnerCall::Done(_)),
                        "nested send: {result:?}"
                    );
                }
                answer.output = b"sent-two".to_vec();
                return Ok(answer);
            }
            if *verb == READ_AND_SEND {
                let lookup = PortCall::new(SMTP, SMTP_SEARCH);
                let bytes = core
                    .call_port(&lookup, &search(b"lookup"), None)
                    .answered()?;
                assert_eq!(FarAnswer::read(&bytes).unwrap().status, 200);
                answer.cost = Some(Cost::actual(USD, 13));
                // Fail the first commit after the paid read, then replay the same Act.
                if stale.swap(false, Ordering::SeqCst) {
                    let absent = RowKey::by_id(Name::new("mail.absent"), id("never"));
                    answer.batch = Batch::new().expect(absent, Expected::Present);
                }
            }
            let request = if *verb == MAIL_SEND {
                let act: ActInput = postcard::from_bytes(input).unwrap();
                let msg: String = postcard::from_bytes(&act.args).unwrap();
                answer.output = b"queued".to_vec();
                frame(msg.as_bytes())
            } else {
                answer.output = b"proposed".to_vec();
                frame(b"proposal send")
            };
            core.call_port(&PortCall::new(SMTP, SMTP_SEND), &request, None)
                .journalled()?;
            Ok(answer)
        },
    );
    let mut args = open_args(vec![decl], vec![Arc::new(body)]);
    args.first_person = "Ann".into();
    args.ports.outside.insert(SMTP, script.clone());
    (Vault::installed(args), pin)
}

pub fn paid(script: &Arc<Script>) -> (Gate, LineId) {
    let (mut v, _) = installed(script);
    let spec = LineSpec {
        payer: v.owner.0,
        unit: Unit::new(UnitClass::Cash, USD),
        place: vault_place(),
        issuer: None,
    };
    let out = done(v.call(Name::new("line.open"), &spec)).0;
    (v.gate, postcard::from_bytes(&out).unwrap())
}

pub fn handoff(g: &mut Gate, phone: Id) {
    let value = senders(g.first_person().unwrap().0, phone, 2);
    let slot = SlotValue {
        key: ACCOUNT_SENDERS,
        place: SettingPlace::Vault,
        value,
    };
    done(Caller::Owner.call(g, "set-sender", SET, input_of(&slot), times(1_250)));
}

pub fn payment(line: LineId, amount: u64) -> Vec<u8> {
    ActInput {
        payer: Some(line.0),
        amount: Some(amount),
        ..proofs_host::openings::plain(&())
    }
    .encode()
}

pub fn proposal(g: &Gate, call: CallId) {
    let view = g.store.snapshot();
    assert!(
        view.get(&RowKey::by_id(crate::kinds::PROPOSAL, call.0))
            .is_some()
    );
    assert!(view.scan(&crate::kinds::TABLE_INTENT, &[]).is_empty());
}

pub fn spent(g: &Gate, hold: HoldId, amount: u64, script: &Script) {
    let row = core_line::read_hold_row(&g.store.snapshot(), &hold).unwrap();
    assert_eq!(row.stage, core_line::HoldStage::Spent);
    assert_eq!((row.charged, row.reported), (amount, Some(amount)));
    balances(g, hold, script, (0, amount, 1));
}

pub fn allow_search(g: &mut Gate) {
    Arc::make_mut(&mut g.tables)
        .requests
        .entry(MAIL)
        .or_default()
        .shapes
        .push(search_shape());
}

pub fn read(
    g: &mut Gate,
    h: &ActHeader,
    act: OfItsAct<'_>,
    number: u16,
    request: &[u8],
    ms: u64,
) -> Result<ReadAnswer, Refusal> {
    let op = PortCall::new(SMTP, SMTP_SEARCH);
    read_outside_of_act(g, h, act, &op, number, request, false, times(ms))
}
