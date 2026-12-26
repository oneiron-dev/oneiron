//! A paid request whose payer waits for its answer (MW-1). The payer names a row of its own to the fill that sends, so
//! the request is held back for the payer; the payer ends only with the answer, so the request leaves while it waits.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_gate::Ports;
use core_gate::effect::{Beside, LookUp, OutsidePort, SendOutcome};
use core_pack_api::{
    ActInput, Answer, BoundEnvelope, FarAnswer, PortAnswer, PortCall, PortDecl, PortOperation,
    Reach, VerbDecl,
};
use laboratory::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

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
/// What the payer asks: words that no other row of the vault holds.
const ASKED: &[u8] = b"quorvath mindlewick";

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
        ends_with(run.core.call_port(&slot, ASKED, Some(&bound)))
    })
}

/// [`FILL`] sends what it is asked, and waits for the far side's answer.
fn sender() -> Pack {
    sender_whose_answer(false)
}

/// The same, whose answer is kept, or is not and is handed over once.
fn sender_whose_answer(is_not_kept: bool) -> Pack {
    let mut d = declared(SENDER, &[]);
    d.ports_filled = vec![SLOT];
    let send = PortOperation::new(SEND, Reach::EffectOutside, SENDER, SENDER).awaited();
    d.ports_offered = vec![PortDecl::new(WIRE, SENDER, SENDER).with(send)];
    let fill = writes(&SENDER, &FILL)
        .filling(SLOT, ASK)
        .calling(WIRE, SEND);
    d.verbs = vec![VerbDecl {
        answer_not_kept: is_not_kept,
        ..fill
    }];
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

/// A far side that takes its time: the request left, and ticks go by until the test lets it answer.
#[derive(Default)]
struct Slow {
    sent: AtomicBool,
    answers: AtomicBool,
}

impl OutsidePort for Slow {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        panic!("it is sent beside the tick")
    }
    fn send_beside(&self, _: Id, _: &[u8]) -> Option<SendOutcome> {
        self.sent.store(true, SeqCst);
        let answers = self.answers.load(SeqCst);
        answers.then(|| SendOutcome::Sent { answer: answer() })
    }
    fn beside(&self, _: Id) -> Beside {
        match (self.sent.load(SeqCst), self.answers.load(SeqCst)) {
            (false, _) => Beside::No,
            (true, false) => Beside::Open,
            (true, true) => Beside::Answered,
        }
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

/// What is asked stands on the rows of the acts that wait and on the send's own, and a tick writes these to a file
/// meanwhile. Nothing keeps it: with the answer handed over no file holds it. The answer goes to the sender and from it
/// to the payer, and the files are written once for both. The file of before stays, though a row in it is old by then.
#[test]
fn what_was_asked_leaves_every_file_with_the_answer_and_a_file_of_before_stays() {
    let far = Arc::new(Slow::default());
    let wire = far.clone();
    let ports = move || Ports {
        outside: [(WIRE, wire.clone() as Arc<_>)].into(),
        ..Ports::default()
    };
    let packs = vec![payer(), sender_whose_answer(true)];
    let mut lab = Lab::open_on(Rooting::Rooted, packs, Arc::new(ports));
    lab.owner(WRITE, &1u64);
    let before = lab.writes_a_file();
    lab.owner(WRITE, &2u64);
    let paid = lab.reserved(PAY, 5);
    held(lab.tell_reserved(&paid));
    let meanwhile = lab.writes_a_file();
    assert_eq!((before.len(), meanwhile.len()), (1, 2));
    let waiting = lab.unpacked();
    assert!(waiting.holds(ASKED));

    far.answers.store(true, SeqCst);
    lab.rest();
    let ended = lab.unpacked();
    assert!(!ended.holds(ASKED));
    // Each file that is written has a head of the journal: one for what was new, one for the file that held it.
    assert_eq!(ended.generation - waiting.generation, 2);
    assert_eq!(done(lab.tell_reserved(&paid)).0, answer());
    let after = lab.files_of_rows();
    let stays = |name: &String| after.contains(name);
    assert!(before.iter().all(stays), "{before:?}, then {after:?}");
    assert!(!meanwhile.iter().all(stays), "{after:?}");
}
