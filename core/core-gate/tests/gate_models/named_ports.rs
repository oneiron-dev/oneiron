//! The default-closed hooks of a named send (row named-send-and-reply-contract). A compiled body,
//! a core, a port and a host's ports written as they were before the hooks, with not one line for
//! them, compile and answer closed: no reader, no kept outcome, no send started, no issuer. A port
//! that fills nothing named still sends the ordinary way through a Gate, and a named send asked of
//! it sends nothing in its place. A port and a host that do fill the hooks are handed through.

use core_base::register::{Name, Refusal};
use core_base::{Id, Purpose};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::host::named::{Event, Job};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, ReceiptEnd, Times};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{Endpoint, Frame, Quote, Transport};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, BoundEnvelope, CompiledBody, CoreCalls, Declaration,
    EffectDecl, FarAnswer, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, PortDecl,
    PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version,
};
use core_rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_rows::scope::Moment;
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
