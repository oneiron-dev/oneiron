//! A paid request whose payer waits for its answer (MW-1). The payer names a row of its own to the fill that sends, so
//! the request is held back for the payer; the payer ends only with the answer, so the request leaves while it waits.

mod laboratory;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_gate::Ports;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_pack_api::{
    ActInput, Answer, BoundEnvelope, FarAnswer, PortAnswer, PortCall, PortDecl, PortOperation,
    Reach,
};
use laboratory::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

const PAYER: Name = Name::new("payer");
const PAY: Name = Name::new("payer.pay");
const WRITE: Name = Name::new("payer.write");
const ORDER: Name = Name::new("payer.order");
const SLOT: Name = Name::new("payer.slot");
const ASK: Name = Name::new("payer.slot.ask");
const SENDER: Name = Name::new("sender");
const FILL: Name = Name::new("sender.fill");
const WIRE: Name = Name::new("sender.wire");
const SEND: Name = Name::new("sender.wire.send");

/// The far side: it answers whatever reaches it, and counts it.
#[derive(Default)]
struct Far(AtomicUsize);

impl OutsidePort for Far {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        self.0.fetch_add(1, SeqCst);
        SendOutcome::Sent { answer: answer() }
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

fn answer() -> Vec<u8> {
    FarAnswer {
        status: 200,
        body: b"the answer".to_vec(),
        ..FarAnswer::default()
    }
    .encode()
}

/// A body that ends with what its port call answers, and waits as long as there is no answer.
fn ends_with(said: PortAnswer) -> Result<Answer, Refusal> {
    match said {
        PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
        other => Ok(Answer {
            output: other.answered()?,
            ..Answer::default()
        }),
    }
}

/// [`PAY`] asks through its port, and binds what it asks to the pack's own row, which [`WRITE`] puts.
fn payer() -> Pack {
    let mut d = declared(PAYER, &[]);
    d.kinds = vec![table(&ORDER)];
    let ask = PortOperation::new(ASK, Reach::Inside, PAYER, PAYER);
    d.ports_offered = vec![PortDecl::new(SLOT, PAYER, PAYER).with(ask)];
    d.verbs = vec![
        writes(&PAYER, &WRITE),
        writes(&PAYER, &PAY).calling(SLOT, ASK),
    ];
    d.grant_asked.powers.insert(PAY);
    pack_of(d, |run| {
        if *run.verb == WRITE {
            return Ok(run.put(&ORDER, &run.args::<u64>()));
        }
        let version = run.view.get(&item(&ORDER)).unwrap().version();
        let bound = BoundEnvelope::of_row(item(&ORDER), version, run.cx.actor.id);
        let slot = PortCall::new(SLOT, ASK).filled_by(SENDER);
        ends_with(run.core.call_port(&slot, b"the request", Some(&bound)))
    })
}

/// [`FILL`] sends what it is asked, and waits for the far side's answer.
fn sender() -> Pack {
    let mut d = declared(SENDER, &[]);
    d.ports_filled = vec![SLOT];
    let send = PortOperation::new(SEND, Reach::EffectOutside, SENDER, SENDER).awaited();
    d.ports_offered = vec![PortDecl::new(WIRE, SENDER, SENDER).with(send)];
    d.verbs = vec![
        writes(&SENDER, &FILL)
            .filling(SLOT, ASK)
            .calling(WIRE, SEND),
    ];
    d.grant_asked.powers.insert(FILL);
    pack_of(d, |run| {
        let request = decode::<ActInput>(run.input).args;
        ends_with(
            run.core
                .call_port(&PortCall::new(WIRE, SEND), &request, None),
        )
    })
}

#[test]
fn a_paid_request_leaves_while_its_payer_waits_for_the_answer() {
    let far = Arc::new(Far::default());
    let wire = far.clone();
    let ports = move || Ports {
        outside: [(WIRE, wire.clone() as Arc<_>)].into(),
        ..Ports::default()
    };
    let packs = vec![payer(), sender()];
    let mut lab = Lab::open_on(Rooting::Rooted, packs, Arc::new(ports));
    lab.owner(WRITE, &1u64);
    let paid = lab.reserved(PAY, 5);
    held(lab.tell_reserved(&paid));
    assert_eq!(far.0.load(SeqCst), 0, "nothing leaves inside the act");
    lab.rest();
    assert_eq!(done(lab.tell_reserved(&paid)).0, answer());
    assert_eq!(far.0.load(SeqCst), 1);
}
