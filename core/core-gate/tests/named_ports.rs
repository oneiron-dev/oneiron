//! The default-closed hooks of a named send (row named-send-and-reply-contract). A compiled body,
//! a core, a port and a host's ports written as they were before the hooks, with not one line for
//! them, compile and answer closed: no reader, no kept outcome, no send started, no issuer. A port
//! that fills nothing named still sends the ordinary way through a Gate, and a named send asked of
//! it sends nothing in its place. A port and a host that do fill the hooks are handed through.

use core_base::register::{Name, Refusal};
use core_base::{Id, Purpose};
use core_gate::effect::{Beside, LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::host::named::{
    ActiveUse, End, Event, Facts, Issued, Issuer, IssuerFacts, Job, Line, Verified,
};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, ReceiptEnd, Times};
use core_line::{Unit, UnitClass};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{
    Endpoint, Finished, Frame, Price, Quote, Reported, Transport, Usage,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, BoundEnvelope, CompiledBody, CoreCalls, Declaration,
    EffectDecl, FarAnswer, HookOutcome, HookPoint, InnerCall, LookUpVerdict, Pin, PortAnswer,
    PortCall, PortDecl, PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version,
};
use core_rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, View};
use core_secret::Keystore;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const PACK: Name = Name::new("plain");
const POST: Name = Name::new("plain.post");
const WIRE: Name = Name::new("plain.wire");
const SEND: Name = Name::new("plain.wire.send");
const FORM: Name = Name::new("plain.bytes");
const USE: Name = Name::new("plain.use");
/// The word the stand-ins of this file refuse with: they are asked nothing but their hooks.
const NOT_ASKED: Name = Name::new("plain.not_asked");

fn id(what: &str) -> Id {
    Id::of(Purpose::new("test.named_ports"), &[what.as_bytes()])
}

fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}

fn not_asked() -> Refusal {
    Refusal::new(NOT_ASKED, "the stand-in is asked nothing but its hooks")
}

/// A pack with one port whose operation is an effect outside, and one verb that sends through it.
fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: USE,
        guarded: false,
    }];
    let send = PortOperation::new(SEND, Reach::EffectOutside, FORM, FORM);
    d.ports_offered = vec![PortDecl::new(WIRE, FORM, FORM).with(send)];
    let class = core_checkin::classes::REVERSIBLE_WORK;
    d.verbs =
        vec![VerbDecl::write(POST, FORM, FORM, class, Undo::OneWay, &[USE]).calling(WIRE, SEND)];
    d
}

/// A pack's body as one was written before named sends: its three entries and nothing else. Its
/// verb hands its arguments to the pack's port, journalled with the act.
struct Body;

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let input: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "no input frame"))?;
        core.call_port(&PortCall::new(WIRE, SEND), &input.args, None)
            .journalled()?;
        Ok(Answer {
            output: b"posted".to_vec(),
            ..Answer::default()
        })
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

/// A core as one was written before named sends: the entries with no default, and nothing else.
#[derive(Default)]
struct Core {
    dispatches: Cell<usize>,
}

impl CoreCalls for Core {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(not_asked())
    }
    fn call_port(&self, _: &PortCall, request: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        self.dispatches.set(self.dispatches.get() + 1);
        PortAnswer::Answered(request.to_vec())
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(not_asked())
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(not_asked())
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        self.dispatches.set(self.dispatches.get() + 1);
        None
    }
}

impl MemoryCalls for Core {
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        Err(not_asked())
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        Err(not_asked())
    }
    fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
        None
    }
    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        Vec::new()
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        Vec::new()
    }
}

/// A port as one was written before named sends: a send and a look-up, nothing else. It keeps the
/// act of every send.
#[derive(Default)]
struct Wire {
    sent: Mutex<Vec<Id>>,
    lookups: Mutex<Vec<Id>>,
}

impl Wire {
    fn sends(&self) -> usize {
        self.sent.lock().expect("no test panicked holding it").len()
    }
}

impl OutsidePort for Wire {
    fn send(&self, act: Id, _: &[u8]) -> SendOutcome {
        self.sent
            .lock()
            .expect("no test panicked holding it")
            .push(act);
        SendOutcome::Sent { answer: taken() }
    }
    fn look_up(&self, act: Id, _: &[u8]) -> LookUp {
        self.lookups.lock().unwrap().push(act);
        LookUp::CannotTell
    }
}

fn taken() -> Vec<u8> {
    FarAnswer {
        status: 200,
        body: b"taken".to_vec(),
        ..FarAnswer::default()
    }
    .encode()
}

fn endpoint() -> Endpoint {
    let entry = [
        ("url", "https://box.example:9443/infer/v1"),
        ("transport", "sse"),
    ];
    let texts = entry.map(|(key, text)| (key.to_string(), Value::Text(text.to_string())));
    Endpoint::parse(&Value::Map(BTreeMap::from(texts))).expect("a well-formed entry")
}

fn frame() -> Frame {
    let endpoint = endpoint();
    let request = RequestFrame {
        host: endpoint.host.clone(),
        method: "POST".into(),
        path: endpoint.path("/chat/completions").expect("a plain path"),
        ..RequestFrame::default()
    };
    Frame {
        key: Name::new("plain.servers"),
        name: "box".into(),
        digest: endpoint.digest,
        transport: Transport::Sse,
        request,
        quote: Quote {
            model: "made-up-model".into(),
            context_tokens: 4_096,
            max_output_tokens: 512,
        },
    }
}

/// A body written before named sends reads no named answer: no reader stands in for its pack, and
/// the defaults it never wrote answer as they did.
#[test]
fn a_body_written_before_named_sends_reads_no_named_answer() {
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(Body);
    let reader = body.named_reader(&frame());
    assert!(
        reader.is_none(),
        "no reader is made for its pack: {reader:?}"
    );
    let verdict = body.read_look_up(&SEND, &FarAnswer::default());
    assert_eq!(verdict, LookUpVerdict::CannotTell);
    assert!(body.reads_input(&POST, b"anything") && body.test_run().passed());
}

/// A core written before named sends keeps no named outcome for the act it runs.
#[test]
fn a_core_written_before_named_sends_keeps_no_named_outcome() {
    let legacy = Core::default();
    let core: &dyn CoreCalls = &legacy;
    assert_eq!(core.named_outcome(), None);
    assert_eq!(
        legacy.dispatches.get(),
        0,
        "no ordinary call or fill lookup"
    );
    assert_eq!(
        core.call_port(&PortCall::new(WIRE, SEND), b"ordinary", None),
        PortAnswer::Answered(b"ordinary".to_vec())
    );
    assert_eq!(legacy.dispatches.get(), 1);
    let others = (
        core.calling_pack(),
        core.called_by_a_body(),
        core.carry_session(),
    );
    assert_eq!(others, (None, false, None), "its other defaults stand");
}

/// A port written before named sends starts no named send: it refuses with
/// `gate.not_available_here` and sends nothing through its ordinary door in its place, which still
/// answers as it did.
#[test]
fn a_port_written_before_named_sends_starts_none_and_sends_nothing_in_its_place() {
    let wire = Arc::new(Wire::default());
    let port: Arc<dyn OutsidePort + Send + Sync> = wire.clone();
    let act = id("an act");
    let refused = port
        .start_named(&endpoint(), act, &frame().encode())
        .expect_err("closed");
    assert_eq!(refused.word, core_gate::words::NOT_AVAILABLE_HERE);
    assert_eq!(wire.sends(), 0, "nothing is sent in its place");
    assert!(wire.lookups.lock().unwrap().is_empty());
    assert_eq!(
        port.send(act, b"a request"),
        SendOutcome::Sent { answer: taken() }
    );
    let beside = port.send_beside(act, b"a request");
    assert_eq!(beside, Some(SendOutcome::Sent { answer: taken() }));
    let asked = (port.beside(act), port.look_up(act, b"a request"));
    assert_eq!(asked, (Beside::No, LookUp::CannotTell));
    assert_eq!(wire.lookups.lock().unwrap().as_slice(), &[act]);
    assert_eq!(wire.sends(), 2, "its own two sends, and no other");
}

/// A host that fills no issuer has none, whatever else its ports carry: nothing is authorized.
#[test]
fn a_host_that_fills_no_issuer_has_none() {
    let issuer = Ports::default().named_issuer;
    assert!(issuer.is_none(), "{issuer:?}");
    let mut ports = Ports::default();
    ports.outside.insert(WIRE, Arc::new(Wire::default()));
    assert!(ports.named_issuer.is_none(), "a port filled is no issuer");
}

#[test]
fn ordinary_answers_and_placed_requests_keep_their_bytes() {
    #[derive(serde::Serialize)]
    struct LegacyAnswer {
        status: u16,
        #[serde(with = "core_rows::form::bytes")]
        body: Vec<u8>,
    }
    let legacy = LegacyAnswer {
        status: 200,
        body: b"taken".to_vec(),
    };
    let bytes = core_rows::form::encode(&legacy).expect("legacy answer");
    assert_eq!(taken(), bytes);
    assert_eq!(FarAnswer::read(&bytes).unwrap().encode(), bytes);

    let wire = WireRequest {
        act: id("ordinary"),
        number: 7,
        destination: "box.example".into(),
        method: "POST".into(),
        path: "/submit".into(),
        query: vec![("mode".into(), "full".into())],
        headers: vec![("accept".into(), "application/json".into())],
        header: Some(("authorization".into(), b"example".to_vec())),
        payload: vec![0, 1, 0xff],
        is_look_up: false,
        within_ms: Some(250),
    };
    // Postcard writes a struct's fields in declaration order, without names.
    let placed = postcard::to_allocvec(&(
        wire.act,
        wire.number,
        &wire.destination,
        &wire.method,
        &wire.path,
        &wire.query,
        &wire.headers,
        &wire.header,
        &wire.payload,
        wire.is_look_up,
        wire.within_ms,
    ))
    .unwrap();
    assert_eq!(postcard::to_allocvec(&wire).unwrap(), placed);
    assert!(WireRequest::read(&placed) == Some(wire));
    assert!(Frame::read(&placed).is_err());
}

/// A job that hands what the far side said, all at once.
struct Said(Vec<Event>);

impl Job for Said {
    fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.0)
    }
}

/// A port that sends by name alone.
struct Streams;

impl OutsidePort for Streams {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        SendOutcome::Failed {
            why: "this port sends by name alone".into(),
        }
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
    fn start_named(
        &self,
        endpoint: &Endpoint,
        _: Id,
        wire: &[u8],
    ) -> Result<Box<dyn Job>, Refusal> {
        let head = Event::Head {
            status: 200,
            headers: vec![("content-type".into(), "text/event-stream".into())],
        };
        let chunks = [endpoint.host.as_bytes(), wire].map(|chunk| Event::Chunk(chunk.to_vec()));
        Ok(Box::new(Said(
            [vec![head], chunks.to_vec(), vec![Event::End(End::Answered)]].concat(),
        )))
    }
}

fn request_facts(reported: Reported) -> Facts {
    let named = frame();
    Facts {
        sent_under: id("an act"),
        key: named.key,
        name: named.name,
        digest: named.digest,
        transport: named.transport,
        quote: named.quote,
        reported,
    }
}

fn issuer_facts() -> IssuerFacts {
    IssuerFacts {
        line: Line {
            provider: "plain".into(),
            payer: id("payer"),
            class: UnitClass::Credit,
            unit: Name::new("plain.credit"),
            cap: Some(20_000),
        },
        place: Place::whole_world(id("home")),
        account: None,
        person: Some(id("person")),
        tree: None,
        project: None,
        purpose: Some("inference".into()),
        ancestors: vec![id("parent")],
        at: Moment(200),
        active_uses: Vec::new(),
        amount: 500,
    }
}

/// An issuer that reserves a quote's tokens at the price per token its read gives.
struct PerToken;

impl Issuer for PerToken {
    fn reads(&self) -> Name {
        Name::new("plain.price_per_token")
    }
    fn issue(
        &self,
        read: &Verified,
        facts: &Facts,
        issuer: &IssuerFacts,
    ) -> Result<Issued, Refusal> {
        let price = read.bytes.first().copied().ok_or_else(not_asked)?;
        let tokens = facts.quote.context_tokens + facts.quote.max_output_tokens;
        Ok(Issued {
            scope: issuer.place,
            amount: tokens * u64::from(price),
            unit: Unit::new(issuer.line.class, issuer.line.unit.clone()),
            evidence: read.bytes.clone(),
        })
    }
}

/// The hooks are doors, not stubs: a port that fills `start_named` hands back a job that drains its
/// head, its chunks in order and one end, then nothing; a host's issuer is reached through its
/// ports and answers with what it read.
#[test]
fn a_port_and_a_host_that_fill_the_hooks_are_handed_through() {
    let port: Arc<dyn OutsidePort + Send + Sync> = Arc::new(Streams);
    let mut job = port
        .start_named(&endpoint(), id("an act"), b"data: hi")
        .expect("started");
    assert_eq!(
        format!("{job:?}"),
        "named::Job",
        "a job shows nothing it carries"
    );
    let drained = job.drain();
    let head = Event::Head {
        status: 200,
        headers: vec![("content-type".into(), "text/event-stream".into())],
    };
    let chunks = [
        Event::Chunk(b"box.example:9443".to_vec()),
        Event::Chunk(b"data: hi".to_vec()),
    ];
    assert_eq!(
        drained,
        [vec![head], chunks.to_vec(), vec![Event::End(End::Answered)]].concat()
    );
    assert!(job.drain().is_empty(), "nothing comes after the end");
    let ports = Ports {
        named_issuer: Some(Arc::new(PerToken)),
        ..Ports::default()
    };
    let issuer = ports.named_issuer.as_deref().expect("the host's issuer");
    assert_eq!(format!("{issuer:?}"), "named::Issuer");
    let facts = request_facts(Reported {
        usage: Some(Usage {
            input_tokens: 4_000,
            output_tokens: 100,
            ..Usage::default()
        }),
        price: None,
    });
    let context = issuer_facts();
    let read = Verified {
        read: issuer.reads(),
        bytes: vec![3],
    };
    let issued = issuer.issue(&read, &facts, &context).expect("issued");
    assert_eq!(
        (issued.amount, issued.evidence),
        ((4_096 + 512) * 3, vec![3])
    );
    let unread = Verified {
        bytes: Vec::new(),
        ..read
    };
    assert_eq!(
        issuer
            .issue(&unread, &facts, &context)
            .map_err(|refusal| refusal.word),
        Err(NOT_ASKED)
    );
}

#[test]
fn the_issuer_receives_history_report_and_active_uses_separately() {
    struct Inspect {
        reported: Reported,
        context: IssuerFacts,
    }

    impl Issuer for Inspect {
        fn reads(&self) -> Name {
            PerToken.reads()
        }
        fn issue(
            &self,
            read: &Verified,
            facts: &Facts,
            issuer: &IssuerFacts,
        ) -> Result<Issued, Refusal> {
            assert_eq!(read.read, self.reads());
            assert_eq!(read.bytes, [2]);
            assert_eq!(facts.reported, self.reported);
            assert_eq!(issuer, &self.context);
            PerToken.issue(read, facts, issuer)
        }
    }

    let finished = Finished {
        answer: b"answer".to_vec(),
        reported: Reported {
            usage: None,
            price: Some(Price {
                amount: 17,
                unit: Name::new("model.unit.micro_usd"),
            }),
        },
    };
    let mut context = issuer_facts();
    context.active_uses.push(ActiveUse {
        key: id("earlier use"),
        line: context.line.clone(),
        place: context.place,
        account: None,
        person: context.person,
        tree: Some(id("tree")),
        project: Some("draft".into()),
        purpose: None,
        ancestors: vec![],
        at: Moment(100),
        held: 70,
        spent: 30,
        occupies_slot: true,
    });
    let ports = Ports {
        named_issuer: Some(Arc::new(Inspect {
            reported: finished.reported.clone(),
            context: context.clone(),
        })),
        ..Ports::default()
    };
    let issuer = ports.named_issuer.as_deref().expect("the host's issuer");
    let read = Verified {
        read: issuer.reads(),
        bytes: vec![2],
    };
    let facts = request_facts(finished.reported);
    let issued = issuer.issue(&read, &facts, &context).expect("issued");
    assert_eq!(issued.scope, context.place);
    assert_eq!(
        issued.unit,
        Unit::new(UnitClass::Credit, Name::new("plain.credit"))
    );
    assert_eq!(issued.amount, (4_096 + 512) * 2);
}

fn host(gate: &mut Gate, name: &str, verb: Name, args: &[u8], ms: u64) -> CallAnswer {
    let call = CallId::of(&[name.as_bytes()]);
    let presented = gate
        .present_signing_key(call, at(ms))
        .expect("the Owner's key is kept here");
    let input = ActInput {
        args: args.to_vec(),
        ..ActInput::default()
    }
    .encode();
    let place = core_vault::log::log_place();
    gate.call(
        CallReq {
            call,
            verb,
            input,
            presented,
            place,
            for_whom: None,
        },
        at(ms),
    )
}

fn done(answer: CallAnswer) -> (Vec<u8>, ReceiptEnd) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt.end),
        other => panic!("the call is done: {other:?}"),
    }
}

fn tick(gate: &mut Gate, ms: u64) {
    let report = gate.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

/// A Gate whose host filled the legacy port and no issuer, with the pack installed.
fn installed(dir: &tempfile::TempDir, wire: &Arc<Wire>) -> Gate {
    let mut ports = Ports::default();
    ports.outside.insert(WIRE, wire.clone());
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("a keystore"),
        compiled: vec![declaration()],
        bodies: vec![Arc::new(Body)],
        ports,
        start: Start::OwnersKey,
        first_person: "Ann".into(),
        times: at(1_000),
    })
    .expect("a vault opens");
    done(host(
        &mut gate,
        "install",
        Name::new("pack.install"),
        &declaration().encode(),
        1_100,
    ));
    tick(&mut gate, 1_110);
    gate
}

/// Ordinary sends are not disturbed: through a Gate whose host filled a port written before named
/// sends and no issuer, a pack's request is journalled with its act and the tick sends it once,
/// through that port's own `send`; a named send asked of the same port afterwards sends nothing.
#[test]
fn an_ordinary_send_leaves_through_a_port_that_fills_nothing_named() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire::default());
    let mut gate = installed(&dir, &wire);
    let (output, end) = done(host(&mut gate, "post", POST, b"hello", 2_000));
    assert_eq!(
        (output.as_slice(), end),
        (&b"posted"[..], ReceiptEnd::IntentWritten),
        "journalled"
    );
    assert_eq!(wire.sends(), 0, "nothing leaves inside the call");
    tick(&mut gate, 2_100);
    assert_eq!(
        wire.sends(),
        1,
        "sent once after the act's commit, through the port's own send"
    );
    tick(&mut gate, 2_200);
    assert_eq!(wire.sends(), 1, "and not again");
    let refused = wire
        .start_named(&endpoint(), id("a named act"), &frame().encode())
        .err();
    let refused = refused.expect("closed");
    assert_eq!(
        (refused.word, wire.sends()),
        (core_gate::words::NOT_AVAILABLE_HERE, 1)
    );
}
