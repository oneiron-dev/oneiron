//! The walk's own small test pack, `walknote`: one kind (`walknote.note`, a table of its own), two
//! verbs (`walknote.write`, a write; `walknote.count`, a read), and a compiled body. Item 10
//! installs it; item 9 exports the rows it leaves behind.

use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_base::register::{Name, Refusal};
use core_rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};

pub(super) const PACK: Name = Name::new("walknote");
pub(super) const NOTE: Name = Name::new("walknote.note");
pub(super) const WRITE: Name = Name::new("walknote.write");
pub(super) const COUNT: Name = Name::new("walknote.count");
const KEEP: Name = Name::new("walknote.keep");

/// The pack's declaration.
pub(super) fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(WRITE, Name::new("walknote.text"), Name::new("walknote.done"), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: WRITE }, &[KEEP]),
        VerbDecl::read(COUNT, Name::new("walknote.nothing"), Name::new("walknote.count")),
    ];
    d
}

/// The key of the note `text`.
pub(super) fn note_key(text: &str) -> RowKey {
    RowKey::new(NOTE, text.as_bytes().to_vec())
}

/// The pack's compiled body.
pub(super) struct Body;

fn text_of(input: &[u8]) -> Result<String, Refusal> {
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(Name::new("walknote.bad_input"), "no frame"))?;
    postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(Name::new("walknote.bad_input"), "no text"))
}

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name.as_str() {
            "walknote.write" => {
                let text = text_of(input)?;
                let key = note_key(&text);
                let batch = Batch::new().expect(key.clone(), Expected::Absent).put(Draft::of(key, NOTE, cx.place, &text));
                Ok(Answer { output: b"written".to_vec(), batch, waits_on: None, ..Answer::default() })
            }
            "walknote.count" => {
                let n = view.scan(&NOTE, b"").len() as u32;
                Ok(Answer { output: postcard::to_allocvec(&n).expect("a count encodes"), batch: Batch::new(), waits_on: None, ..Answer::default() })
            }
            _ => Err(Refusal::new(Name::new("walknote.no_such_verb"), "not a verb of walknote")),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

// ---------------------------------------------------------------------------------------------
// `walkpaid`: one verb that can make money leave, for item 7 (no core verb outside the Gate's
// hands declares money: `secret.use_paid` is routed to them).
// ---------------------------------------------------------------------------------------------

pub(super) const PAID: Name = Name::new("walkpaid");
pub(super) const ORDER: Name = Name::new("walkpaid.order");
pub(super) const BUY: Name = Name::new("walkpaid.buy");
pub(super) const UNIT: Name = Name::new("walkpaid.credit");
const ORDERS: Name = Name::new("walkpaid.orders");

/// The paid pack's declaration: `walkpaid.buy` quotes its amount in the input and pays from the
/// line the input names.
pub(super) fn paid_declaration() -> Declaration {
    let mut d = Declaration::new(PAID, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(ORDER, ORDER, Shape::Table)];
    d.effects = vec![EffectDecl { name: ORDERS, guarded: false }];
    let mut buy = VerbDecl::write(BUY, Name::new("walkpaid.what"), Name::new("walkpaid.done"), core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[ORDERS]);
    buy.losses = vec![core_decls::setting::Loss::MoneyLeaving];
    buy.money = Some(core_pack_api::MoneyOut { quote: core_pack_api::Quote::Input { unit: UNIT }, payer: core_pack_api::PayerLine::Input });
    d.verbs = vec![buy];
    d
}

/// The paid pack's body: writes the order it was asked for.
pub(super) struct PaidBody;

impl CompiledBody for PaidBody {
    fn pin(&self) -> Pin {
        paid_declaration().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name != &BUY {
            return Err(Refusal::new(Name::new("walkpaid.no_such_verb"), "not a verb of walkpaid"));
        }
        let what = text_of(input)?;
        let key = RowKey::new(ORDER, what.as_bytes().to_vec());
        Ok(Answer { output: b"ordered".to_vec(), batch: Batch::new().put(Draft::of(key, ORDER, cx.place, &what)), waits_on: None, ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

// ---------------------------------------------------------------------------------------------
// `walksend`: one verb whose effect leaves the vault through a port, for GA-5 and GA-9.
// ---------------------------------------------------------------------------------------------

pub(super) const SENDER: Name = Name::new("walksend");
pub(super) const SEND: Name = Name::new("walksend.send");
pub(super) const WIRE: Name = Name::new("walksend.wire");
const SENT: Name = Name::new("walksend.sent");
const WIRE_CARRY: Name = Name::new("walksend.wire.carry");

/// The send pack's declaration: `walksend.send` asks the port `walksend.wire` to carry its text.
pub(super) fn send_declaration() -> Declaration {
    let mut d = Declaration::new(SENDER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: SENT, guarded: false }];
    // The far side of this port can be asked what became of a request (card T12: the port is asked only then).
    let carry = core_pack_api::PortOperation { look_up: true, ..core_pack_api::PortOperation::new(WIRE_CARRY, core_pack_api::Reach::EffectOutside, Name::new("walksend.text"), Name::new("walksend.answer")) };
    d.ports_offered = vec![core_pack_api::PortDecl::new(WIRE, Name::new("walksend.text"), Name::new("walksend.answer")).with(carry)];
    d.verbs = vec![VerbDecl::write(SEND, Name::new("walksend.text"), Name::new("walksend.nothing"), core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[SENT]).calling(WIRE, WIRE_CARRY)];
    d
}

/// The send pack's body: one request to the port, nothing written in the Store.
pub(super) struct SendBody;

impl CompiledBody for SendBody {
    fn pin(&self) -> Pin {
        send_declaration().pin()
    }
    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name != &SEND {
            return Err(Refusal::new(Name::new("walksend.no_such_verb"), "not a verb of walksend"));
        }
        let text = text_of(input)?;
        let _ = core.call_port(&core_pack_api::PortCall { port: WIRE, operation: WIRE_CARRY }, text.as_bytes(), None).journalled()?;
        Ok(Answer { output: Vec::new(), batch: Batch::new(), waits_on: None, ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The far side of the wire, as the host fills the port: it keeps every send (the act's id and the
/// request it was handed) and every look-up, and answers each send with the outcome it was set to.
pub(super) struct Wire {
    pub outcome: crate::effect::SendOutcome,
    pub look_up: crate::effect::LookUp,
    pub sends: std::sync::Mutex<Vec<(core_base::fingerprint::Id, Vec<u8>)>>,
    pub look_ups: std::sync::Mutex<Vec<core_base::fingerprint::Id>>,
}

impl Wire {
    pub(super) fn new(outcome: crate::effect::SendOutcome, look_up: crate::effect::LookUp) -> Wire {
        Wire { outcome, look_up, sends: std::sync::Mutex::new(Vec::new()), look_ups: std::sync::Mutex::new(Vec::new()) }
    }
    pub(super) fn sends(&self) -> usize {
        self.sends.lock().map(|s| s.len()).unwrap_or(0)
    }
    pub(super) fn look_ups(&self) -> usize {
        self.look_ups.lock().map(|s| s.len()).unwrap_or(0)
    }
    /// The request of the last send, as the port was handed it.
    pub(super) fn last_request(&self) -> Option<Vec<u8>> {
        self.sends.lock().ok().and_then(|s| s.last().map(|(_, r)| r.clone()))
    }
}

impl crate::effect::OutsidePort for Wire {
    fn send(&self, act: core_base::fingerprint::Id, request: &[u8]) -> crate::effect::SendOutcome {
        if let Ok(mut s) = self.sends.lock() {
            s.push((act, request.to_vec()));
        }
        self.outcome.clone()
    }
    fn look_up(&self, act: core_base::fingerprint::Id, _request: &[u8]) -> crate::effect::LookUp {
        if let Ok(mut s) = self.look_ups.lock() {
            s.push(act);
        }
        self.look_up.clone()
    }
}

// ---------------------------------------------------------------------------------------------
// `walkgrant`: a pack with no code that asks for a Grant of its own, for item 10 (DESIGN.md 4.3
// item 13: "A Grant of its own for jobs and hooks: given at install or later, shown, revocable").
// ---------------------------------------------------------------------------------------------

pub(super) const ASKER: Name = Name::new("walkgrant");

/// The asking pack's declaration: one kind, no verb, no body; it asks for the read power.
pub(super) fn asking_declaration() -> Declaration {
    let mut d = Declaration::new(ASKER, Version::new(1, 0, 0));
    d.body = BodyForm::None;
    d.kinds = vec![KindDecl::new(Name::new("walkgrant.seen"), Name::new("walkgrant.seen"), Shape::Table)];
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d
}
