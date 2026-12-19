//! A real installed body waits for an ordinary outside answer. The test drives
//! the port's job on the Gate thread, returning only the finished answer to it.
use core_base::register::{Name, Refusal};
use core_base::{Id, Purpose};
use core_gate::effect::{Beside, IntentKey, LookUp, OutsidePort, SendOutcome};
use core_gate::host::named::{End, Event, Job};
use core_gate::live::{self, Receiver, Stream};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, ReceiptEnd, Times};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::outside::named::{
    Finished, Frame, Outcome, Piece, Quote, Reader, Reported, Transport, Usage,
};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, FarAnswer,
    HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach,
    RequestFrame, Undo, VerbDecl, Version,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use host_node::Host;
use proofs_host::{Machine, frame, owner_call};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

const GENERATE: Name = Name::new("model.generate");
const OTHER: Name = Name::new("model.other");
const NOTE: Name = Name::new("model.note");
const MARK: Name = Name::new("model.mark");
const PORT: Name = Name::new("model.wire");
const SEND: Name = Name::new("model.wire.send");
const FINAL: &[u8] = b"one ordinary answer";

fn declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("model"), Version::new(1, 0, 0));
    const FORM: Name = Name::new("model.text");
    const KEEP: Name = Name::new("model.keep");
    d.body = BodyForm::Compiled;
    d.kinds.push(KindDecl::new(MARK, MARK, Shape::Table));
    d.effects.push(EffectDecl {
        name: KEEP,
        guarded: false,
    });
    d.ports_offered.push(
        PortDecl::new(PORT, FORM, FORM)
            .with(PortOperation::new(SEND, Reach::EffectOutside, FORM, FORM).awaited()),
    );
    let write = |name| VerbDecl::write(name, FORM, FORM, REVERSIBLE_WORK, Undo::OneWay, &[KEEP]);
    d.verbs = vec![
        write(GENERATE).calling(PORT, SEND),
        write(OTHER).calling(PORT, SEND),
        write(NOTE),
    ];
    d.requests.shapes.push(RequestShape {
        host: "api.example".into(),
        method: "POST".into(),
        path: "/text".into(),
        class: RequestClass::Send,
    });
    d
}

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.preview"), &[b"world"]))
}

fn source() -> RowKey {
    RowKey::new(MARK, b"source".to_vec())
}

fn request() -> RequestFrame {
    RequestFrame {
        host: "api.example".into(),
        method: "POST".into(),
        path: "/text".into(),
        ..Default::default()
    }
}

struct Body;
impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        _: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &NOTE {
            return Ok(Answer {
                batch: Batch::new().put(Draft::of(source(), MARK, cx.place, &b"prompt".to_vec())),
                ..Answer::default()
            });
        }
        let mut ask = request();
        ask.body = view
            .get(&source())
            .and_then(|r| r.read())
            .unwrap_or_default();
        match core.call_port(&PortCall::new(PORT, SEND), &ask.encode(), None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            PortAnswer::Answered(answer) => Ok(Answer {
                output: FarAnswer::read(&answer).unwrap().body,
                ..Answer::default()
            }),
            PortAnswer::Refused(r) => Err(r),
            other => panic!("unexpected port answer {other:?}"),
        }
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
    fn named_reader(&self, _: &Frame) -> Option<Box<dyn Reader>> {
        Some(Box::new(Text))
    }
}

struct Text;
fn piece(bytes: &[u8]) -> Piece {
    Piece {
        event: [b"delta:".as_slice(), bytes].concat(),
        content: String::from_utf8(bytes.to_vec()).unwrap(),
    }
}
impl Reader for Text {
    fn head(&mut self, status: u16, headers: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
        assert_eq!(status, 200);
        assert!(headers.is_empty());
        Ok(vec![piece(b"head")])
    }
    fn body(&mut self, bytes: &[u8]) -> Result<Vec<Piece>, Refusal> {
        if bytes == b"cut" {
            return Err(Refusal::new(Name::new("model.cut"), "cut"));
        }
        Ok(vec![piece(bytes)])
    }
    fn end(self: Box<Self>) -> Result<(Vec<Piece>, Finished), Refusal> {
        let answer = FarAnswer {
            status: 200,
            body: FINAL.to_vec(),
            ..FarAnswer::default()
        }
        .encode();
        let reported = Reported {
            usage: Some(Usage {
                output_tokens: 7,
                ..Usage::default()
            }),
            price: None,
        };
        Ok((vec![piece(b"last")], Finished { answer, reported }))
    }
}

#[derive(Default)]
struct Port(Mutex<BTreeMap<Id, Option<Vec<u8>>>>);
impl OutsidePort for Port {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        panic!("not a synchronous send")
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
    fn send_beside(&self, id: Id, _: &[u8]) -> Option<SendOutcome> {
        use std::collections::btree_map::Entry;
        match self.0.lock().unwrap().entry(id) {
            Entry::Vacant(slot) => {
                slot.insert(None);
                None
            }
            Entry::Occupied(slot) => Some(SendOutcome::Sent {
                answer: slot.remove().expect("no second send"),
            }),
        }
    }
    fn beside(&self, id: Id) -> Beside {
        match self.0.lock().unwrap().get(&id) {
            Some(Some(_)) => Beside::Answered,
            Some(None) => Beside::Open,
            None => Beside::No,
        }
    }
}

fn open(m: &Machine) -> (Host, Arc<Port>) {
    let mut opening = m.opening();
    opening.compiled.push(declaration());
    opening.bodies.push(Arc::new(Body));
    let port = Arc::new(Port::default());
    opening.ports.outside.insert(PORT, port.clone());
    let mut host = Host::open(opening).unwrap();
    let installed = host.call_with_this_machines_key(
        CallId::of(&[b"install"]),
        Name::new("pack.install"),
        frame(declaration().encode()),
        core_vault::log::log_place(),
    );
    assert!(
        matches!(installed, Some(CallAnswer::Done { .. })),
        "{installed:?}"
    );
    m.later(100);
    host.tick(TickBudget::default());
    (host, port)
}

fn req(m: &Machine, host: &mut Host, id: &[u8], verb: Name) -> CallReq {
    let now = Moment(m.now());
    let call = CallId::of(&[id]);
    host.challenge(call);
    let presented = host
        .gate()
        .present_signing_key(
            call,
            Times {
                authority: now,
                recording: now,
            },
        )
        .unwrap();
    m.later(1);
    CallReq {
        call,
        verb,
        input: frame(vec![]),
        place: place(),
        presented,
        for_whom: None,
    }
}

fn observe(m: &Machine, host: &mut Host, id: &[u8]) -> (IntentKey, Receiver) {
    let ask = req(m, host, id, GENERATE);
    let (answer, receiver) = host.call_observing(ask);
    let CallAnswer::Held { receipt, .. } = answer else {
        panic!("expected a wait: {answer:?}")
    };
    (
        IntentKey {
            call: receipt.call,
            number: 0,
        },
        receiver.expect("fresh wait"),
    )
}

struct Script(VecDeque<Vec<Event>>);
impl Job for Script {
    fn drain(&mut self) -> Vec<Event> {
        self.0.pop_front().expect("job drained after end")
    }
}

fn job(host: &Host, key: IntentKey, text: &[u8], end: Event) -> Stream {
    let frame = Frame {
        key: Name::new("model.servers"),
        name: "test".into(),
        digest: key.sent_under(),
        request: request(),
        transport: Transport::Sse,
        quote: Quote::default(),
    };
    let head = Event::Head {
        status: 200,
        headers: vec![("Set-Cookie".into(), "private".into())],
    };
    let script = Script(VecDeque::from([
        vec![head, Event::Chunk(text.to_vec())],
        vec![end],
    ]));
    live::start(host.gate(), key, &frame, Box::new(script), None).unwrap()
}

#[test]
fn only_a_fresh_generation_wait_gets_a_receiver() {
    let m = Machine::new();
    let (mut host, _) = open(&m);
    let (_, receiver) = observe(&m, &mut host, b"original");
    let again = req(&m, &mut host, b"original", GENERATE);
    assert!(matches!(
        host.call_observing(again),
        (CallAnswer::Held { .. }, None)
    ));
    let mut wrong = req(&m, &mut host, b"guesser", GENERATE);
    wrong.call = CallId::of(&[b"original"]);
    assert!(matches!(
        host.call_observing(wrong),
        (CallAnswer::Refused { .. }, None)
    ));
    let plain = req(&m, &mut host, b"plain", GENERATE);
    assert!(matches!(host.call(plain), CallAnswer::Held { .. }));
    let replay = req(&m, &mut host, b"plain", GENERATE);
    assert!(matches!(
        host.call_observing(replay),
        (CallAnswer::Held { .. }, None)
    ));
    let other = req(&m, &mut host, b"other", OTHER);
    assert!(matches!(
        host.call_observing(other),
        (CallAnswer::Held { .. }, None)
    ));
    let note = req(&m, &mut host, b"note", NOTE);
    assert!(matches!(
        host.call_observing(note),
        (CallAnswer::Done { .. }, None)
    ));
    assert!(receiver.drain().is_empty());
}

#[test]
fn interleaved_waits_get_only_their_own_events_then_resume_once_from_the_port() {
    let m = Machine::new();
    let (mut host, port) = open(&m);
    let (a, first) = observe(&m, &mut host, b"first");
    let (b, second) = observe(&m, &mut host, b"second");
    for _ in 0..2 {
        host.tick(TickBudget::default());
    }
    assert_eq!(port.0.lock().unwrap().len(), 2);
    let before = host.gate().seq();
    let mut left = job(&host, a, b"left", Event::End(End::Answered));
    let mut right = job(&host, b, b"right", Event::End(End::Answered));
    assert_eq!(live::pump(host.gate(), &mut left, &|| true), None);
    assert!(second.drain().is_empty());
    assert_eq!(live::pump(host.gate(), &mut right, &|| true), None);
    assert_eq!(first.drain(), [piece(b"head").event, piece(b"left").event]);
    assert_eq!(
        second.drain(),
        [piece(b"head").event, piece(b"right").event]
    );
    for (key, mut stream, receiver) in [(b, right, second), (a, left, first)] {
        let Some(Outcome::Finished(done)) = live::pump(host.gate(), &mut stream, &|| true) else {
            panic!("missing final answer")
        };
        assert_eq!(done.reported.usage.unwrap().output_tokens, 7);
        assert_eq!(receiver.drain(), [piece(b"last").event]);
        assert!(receiver.drain().is_empty());
        assert_eq!(live::pump(host.gate(), &mut stream, &|| true), None);
        *port.0.lock().unwrap().get_mut(&key.sent_under()).unwrap() = Some(done.answer);
    }
    assert_eq!(host.gate().seq(), before);
    let mut applied = vec![];
    for _ in 0..5 {
        m.later(100);
        let report = host.tick(TickBudget::default());
        applied.extend(
            report
                .receipts
                .into_iter()
                .filter(|r| r.end == ReceiptEnd::Applied)
                .map(|r| r.call),
        );
    }
    for (key, id) in [(a, b"first".as_slice()), (b, b"second".as_slice())] {
        assert_eq!(applied.iter().filter(|call| **call == key.call).count(), 1);
        let retold = req(&m, &mut host, id, GENERATE);
        let (CallAnswer::Done { output, .. }, None) = host.call_observing(retold) else {
            panic!("not done")
        };
        assert_eq!(output, FINAL);
    }
    assert!(port.0.lock().unwrap().is_empty());
    host.close();
    assert!(!m.a_stored_row_holds(b"delta:"));
}

#[test]
fn loss_and_cut_stop_once_but_detach_does_not_cancel_the_answer() {
    let m = Machine::new();
    let (mut host, _) = open(&m);
    for (i, end) in [
        Event::End(End::Unknown),
        Event::Chunk(b"cut".to_vec()),
        Event::End(End::Answered),
    ]
    .into_iter()
    .enumerate()
    {
        let (key, receiver) = observe(&m, &mut host, &[i as u8]);
        let mut stream = job(&host, key, b"visible", end);
        assert_eq!(live::pump(host.gate(), &mut stream, &|| true), None);
        if i != 2 {
            assert_eq!(receiver.drain().len(), 2);
        }
        assert_eq!(
            live::pump(host.gate(), &mut stream, &|| i != 2),
            Some(Outcome::Unknown)
        );
        assert!(receiver.drain().is_empty());
        assert_eq!(live::pump(host.gate(), &mut stream, &|| true), None);
    }
    let (key, receiver) = observe(&m, &mut host, b"detach");
    let mut stream = job(&host, key, b"no listener", Event::End(End::Answered));
    drop(receiver);
    assert_eq!(live::pump(host.gate(), &mut stream, &|| true), None);
    assert!(matches!(
        live::pump(host.gate(), &mut stream, &|| true),
        Some(Outcome::Finished(_))
    ));
}

#[test]
fn access_can_drain_reentrantly_and_revoke_before_the_next_piece() {
    let m = Machine::new();
    let (mut host, _) = open(&m);
    let (key, receiver) = observe(&m, &mut host, b"reentrant");
    let mut stream = job(&host, key, b"withheld", Event::End(End::Answered));
    let access = || receiver.drain().is_empty();
    assert_eq!(
        live::pump(host.gate(), &mut stream, &access),
        Some(Outcome::Unknown)
    );
    assert!(receiver.drain().is_empty());
    assert_eq!(live::pump(host.gate(), &mut stream, &|| true), None);
}

#[test]
fn erasing_a_source_stops_the_job_even_with_access() {
    use core_checkin::{ProofKind, Reply};
    use core_gate::core_body::part_a::memory::ERASE;
    use core_gate::core_body::part_b::checkin::{AnswerArgs, OpenAskSeen};
    let m = Machine::new();
    let (mut host, _) = open(&m);
    let note = req(&m, &mut host, b"note", NOTE);
    assert!(matches!(host.call(note), CallAnswer::Done { .. }));
    let (key, receiver) = observe(&m, &mut host, b"read");
    let mut stream = job(&host, key, b"preview", Event::End(End::Answered));
    assert_eq!(live::pump(host.gate(), &mut stream, &|| true), None);
    let mut erase = req(&m, &mut host, b"erase", ERASE);
    erase.input = core_pack_api::ActInput {
        place: Some(place()),
        args: postcard::to_allocvec(&source()).unwrap(),
        ..Default::default()
    }
    .encode();
    assert!(matches!(host.call(erase), CallAnswer::Held { .. }));
    let (listed, _) = owner_call(&mut host, "asks", "checkin.open_asks", &());
    let asks: Vec<OpenAskSeen> = postcard::from_bytes(&listed).unwrap();
    let ask = asks
        .iter()
        .find(|a| a.class == core_pack_api::decls::checkin::classes::ERASE)
        .unwrap();
    owner_call(
        &mut host,
        "confirm",
        "checkin.answer",
        &AnswerArgs {
            ask: ask.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: ask.effect,
        },
    );
    for _ in 0..3 {
        m.later(100);
        host.tick(TickBudget::default());
    }
    assert_eq!(
        live::pump(host.gate(), &mut stream, &|| true),
        Some(Outcome::Unknown)
    );
    assert!(receiver.drain().is_empty());
    assert_eq!(live::pump(host.gate(), &mut stream, &|| true), None);
}
