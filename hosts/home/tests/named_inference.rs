//! A model asked by the name of an own server: what it says is heard while it says it, the credit it may take is the
//! Owner's signed limit at that very moment, and a cut in the middle is neither asked again nor given back.
#[path = "../src/inference.rs"]
mod inference;

use core_gate::effect::{IntentKey, LookUp, OutsidePort, SendOutcome};
use core_gate::host::named::Job;
use core_gate::live::Receiver;
use core_gate::meter::{self, Stage};
use core_gate::{CallAnswer, CallId, CallReq, ReadState, Times, tick::TickBudget};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::outside::named::{Endpoint, Frame};
use core_pack_api::rows::scope::{Moment, Place};
use host_home::linked::linked;
use host_node::Host;
use host_node::outside::{HttpPort, Network, Resolver};
use pack_budget_presets::policy::{Change, Entry};
use pack_model_routing::forms::{CallAnswered, StreamEvent};
use pack_model_wire::Wire;
use proofs_host::program::{read, wait_for};
use proofs_host::seats::{Served, id};
use proofs_host::{Answer, Authority, Route, Service, decode, done, frame, owner_call, refused};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const TAKE: u64 = 7;
const SERVER: &str = "models.home.arpa";

/// The events of an answer in two pieces, as each wire writes them, and its end.
fn events(wire: Wire) -> Vec<Value> {
    match wire {
        Wire::Chat => {
            let delta = |text: &str| json!({"choices": [{"delta": {"content": text}}]});
            vec![
                delta("The plum "),
                delta("flowers."),
                json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
                json!({"choices": [], "usage": {"prompt_tokens": 11, "completion_tokens": 5}}),
            ]
        }
        Wire::Responses => {
            let delta = |text: &str| json!({"type": "response.output_text.delta", "output_index": 0, "content_index": 0, "delta": text});
            let output = json!([{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "The plum flowers."}]}]);
            let end = json!({"status": "completed", "output": output, "usage": {"input_tokens": 11, "output_tokens": 5}});
            vec![
                delta("The plum "),
                delta("flowers."),
                json!({"type": "response.output_text.done", "output_index": 0, "content_index": 0, "text": "The plum flowers."}),
                json!({"type": "response.completed", "response": end}),
            ]
        }
        _ => {
            let delta = |text: &str| json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}});
            let start = json!({"role": "assistant", "content": [], "usage": {"input_tokens": 11, "output_tokens": 0}});
            vec![
                json!({"type": "message_start", "message": start}),
                json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
                delta("The plum "),
                delta("flowers."),
                json!({"type": "content_block_stop", "index": 0}),
                json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 5}}),
                json!({"type": "message_stop"}),
            ]
        }
    }
}

fn written(events: &[Value]) -> String {
    events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect()
}

/// An answer that says it holds so many bytes, and these of them.
fn stream(sent: &str, length: usize) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{sent}"
    )
}

/// The own server, which streams its answer whole.
fn server(wire: Wire, authority: Option<&Authority>) -> Service {
    let path = match wire {
        Wire::Chat => "/v1/chat/completions",
        Wire::Responses => "/v1/responses",
        _ => "/v1/messages",
    };
    let mut sent = written(&events(wire));
    if wire == Wire::Chat {
        sent += "data: [DONE]

";
    }
    let answer = stream(&sent, sent.len());
    let routes = vec![Route::new("POST", path, move |_| {
        Answer::as_written(answer.clone())
    })];
    match authority {
        Some(authority) => Service::start_over_tls(routes, authority.certificate_for(SERVER)),
        None => Service::start(routes),
    }
}

/// The server's address and the signal to disconnect after its first words.
fn breaks_off() -> (SocketAddr, impl FnOnce()) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let (address, (breaks, told)) = (listener.local_addr().unwrap(), mpsc::channel());
    let server = std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let _ = client.read(&mut [0; 1 << 14]);
        // The comment behind the first words pushes them through.
        let first = stream(&written(&events(Wire::Chat)[..1]), 1 << 16);
        write!(client, "{first}:{}\n\n", " ".repeat(1 << 15)).unwrap();
        let _ = told.recv();
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock,
            "asked once"
        );
    });
    let disconnect = move || {
        breaks.send(()).unwrap();
        server.join().unwrap();
    };
    (address, disconnect)
}

/// The port of the wire with a flat quote on one line of credit, whatever is asked.
struct Quoted {
    http: HttpPort,
    wire: Wire,
    line: Mutex<Option<LineId>>,
    quoted: Mutex<Option<IntentKey>>,
}

impl OutsidePort for Quoted {
    fn meters_operation(&self, operation: Option<&Name>) -> bool {
        operation == Some(&self.wire.name("provider.named_send"))
    }

    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        _: Place,
        _: Option<&Name>,
        bytes: &[u8],
        _: Moment,
    ) -> Result<meter::Quote, Refusal> {
        let (key, line) = (
            IntentKey { call, number: 0 },
            self.line.lock().unwrap().unwrap(),
        );
        *self.quoted.lock().unwrap() = Some(key);
        let row = core_line::read_line(&read.snapshot, &line).unwrap();
        let hold = HoldRequest {
            line,
            amount: TAKE,
            unit: row.unit,
            held_for: HeldFor::Act(call.0),
        };
        Ok(meter::Quote {
            request: IssuerRequest {
                issuer: row.issuer,
                generation: row.generation,
                hold,
            },
            effect: key.sent_under(),
            client: row.issuer,
            person,
            provider: Frame::read(bytes)?.name,
            account: "own".into(),
            parents: vec![],
            mode: meter::Mode::Measured,
            quantum_ms: 1,
            units: 1,
            restrictions: vec![],
        })
    }

    fn start_named(
        &self,
        endpoint: &Endpoint,
        effect: Id,
        bytes: &[u8],
    ) -> Result<Box<dyn Job>, Refusal> {
        self.http.start_named(endpoint, effect, bytes)
    }

    fn send(&self, act: Id, bytes: &[u8]) -> SendOutcome {
        self.http.send(act, bytes)
    }

    fn look_up(&self, act: Id, bytes: &[u8]) -> LookUp {
        self.http.look_up(act, bytes)
    }
}

/// A home whose role `near` is served by one own server, and what the Owner signed for it.
struct Desk {
    home: Served,
    port: Arc<Quoted>,
}

impl Desk {
    fn new(wire: Wire, address: SocketAddr, authority: Option<&Authority>) -> Desk {
        let network = Network {
            resolver: Resolver::Fixed([(SERVER.into(), vec![Ipv4Addr::LOCALHOST.into()])].into()),
            more_trusted_roots: authority.map(Authority::root).into_iter().collect(),
            deadline: Duration::from_secs(20),
            largest_answer: 1 << 17,
            ..Network::reaching_nothing()
        };
        let port = Arc::new(Quoted {
            http: HttpPort::new(network),
            wire,
            line: Mutex::default(),
            quoted: Mutex::default(),
        });
        let own = port.clone();
        let filler = wire.pack();
        let home = Served::changed(
            linked,
            &format!("model {} budget", filler.as_str()),
            move |opening| {
                inference::configure_ports(&mut opening.ports);
                opening
                    .ports
                    .outside
                    .insert(own.wire.provider_port(), own.clone());
            },
        );
        let line = home.owner("line.open", json!({"payer": home.first_person(), "unit": {"class": "Credit", "name": "test.credit"}, "place": home.place, "issuer": null}));
        home.set_at("line.cap", json!({"Item": line}), json!({"Int": 1000}));
        *port.line.lock().unwrap() = Some(read(&line));

        // A server with a login is reached over TLS alone, its key kept by the vault.
        let mut entry = json!({"transport": {"Text": "sse"}});
        let (mut host, mut login) = (address.to_string(), Value::Null);
        if authority.is_some() {
            host = format!("{SERVER}:{}", address.port());
            let binding = json!({"account": id("own"), "destination": {"host": host, "subdomains": false}, "purpose": wire.serve()});
            let kept = home.owner("secret.put", json!({"bindings": [binding], "placement": "BearerHeader", "paid": false, "value": b"made-up-key"}));
            login = json!({"login": kept["secret"], "account": id("own")});
            entry["login"] = json!({"Text": kept["secret"]});
            entry["account"] = json!({ "Text": id("own") });
        }
        entry["url"] = json!({"Text": format!("{}://{host}/v1", if login.is_null() { "http" } else { "https" })});
        home.set(
            wire.name("servers").as_str(),
            json!({"Map": {"own": {"Map": entry}}}),
        );
        let cache = pack_model_routing::forms::CacheWindows::default();
        home.owner("model.provider.put", json!({"name": "own", "filler": filler, "locality": "OwnServer", "host": host, "base_path": "/v1", "login": login,
            "codecs": {"Generate": pack_model_wire::codecs(wire)[0]}, "requests_a_minute": 0, "cache": cache, "prepaid": false, "sends_output_cap": true, "max_output_tokens": 0}));
        home.owner("model.model.put", json!({"id": "test/bud", "kinds": ["Generate"], "takes_images": false, "takes_audio": false, "context_tokens": 32768, "max_output_tokens": 4096,
            "prices": pack_model_routing::forms::Prices::default(), "descriptions": ["bud", "", "", ""], "scores": [], "retires_at": null, "abilities": ["Streaming"]}));
        home.owner("model.offer.put", json!({"name": "near", "model": "test/bud", "provider": "own", "wire_model": "bud", "kinds": ["Generate"], "paid": "Free"}));
        home.set(
            "model.roles",
            json!({"Map": {"near": {"List": [{"Text": "near"}]}}}),
        );
        home.owner("model.here.report", Value::Null);
        Desk { home, port }
    }

    /// The Owner signs how much credit the server may take, one request at a time.
    fn limit(&mut self, revision: u32, replaces: Value, cap: u64) -> Value {
        let (owner, place) = (self.home.first_person().clone(), self.home.place.clone());
        self.home.machine.later(10);
        let line =
            json!({"provider": "own", "payer": owner, "class": "Credit", "unit": "test.credit"});
        let scope = json!({"line": line, "place": place, "account": null, "person": null, "tree": null, "project": null, "purpose": null});
        let limit = json!({"scope": scope, "aliases": [], "owner": owner, "kind": "Ceiling", "from": 0, "until": u64::MAX / 2, "zone": "UTC", "windows": [], "cap": cap, "max_price": null, "slots": 1, "permission": id("limit")});
        let change: Change = read(
            &json!({"source": "own", "place": place, "revision": revision, "replaces": replaces, "words": "The own server's credit.", "spoken_at": self.home.machine.now(), "limits": [limit]}),
        );
        let name = format!("limit {revision}");
        let (signed, _) = owner_call(self.home.stop(), &name, "budget.limits.change", &change);
        json!(decode::<Entry>(&signed).signed.act)
    }

    fn turn(&mut self) {
        self.home.machine.later(10);
        self.home.stop().tick(TickBudget::default());
    }

    /// A question to the role: the call, its intent, and what is heard of the answer, when it was let through.
    fn ask(&mut self) -> (CallReq, IntentKey, Option<Receiver>) {
        let now = Moment(self.home.machine.now() + 10);
        self.home.machine.at(now.0);
        let place = read(&self.home.place);
        let call = CallId::of(&[&now.0.to_be_bytes()]);
        let message = json!({"role": "User", "parts": [{"Text": {"text": "What flowers?", "signature": null}}]});
        let asked: pack_model_routing::forms::CallAsked = read(
            &json!({"bind": {"Role": "near"}, "messages": [message], "tools": [], "params": {"max_output_tokens": "64"}, "schema": null, "deadline": null, "nobody_waits": false, "voice": null}),
        );
        let host = self.home.stop();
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
        let request = CallReq {
            call,
            verb: pack_model_routing::verbs::GENERATE,
            input: frame(postcard::to_allocvec(&asked).unwrap()),
            place,
            for_whom: None,
            presented,
        };
        let (answer, heard) = host.call_observing(request.clone());
        assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
        (request, self.port.quoted.lock().unwrap().unwrap(), heard)
    }

    fn again(&mut self, asked: &CallReq) -> CallAnswer {
        let host: &mut Host = self.home.stop();
        host.call_with_this_machines_key(
            asked.call,
            asked.verb.clone(),
            asked.input.clone(),
            asked.place,
        )
        .unwrap()
    }

    /// The end of a question, and every event heard on the way.
    fn end(&mut self, asked: &CallReq, heard: &Receiver) -> (CallAnswer, Vec<StreamEvent>) {
        let mut events = vec![];
        let answer = wait_for("the answer's end", || {
            self.turn();
            events.extend(
                heard
                    .drain()
                    .iter()
                    .map(|bytes| decode::<StreamEvent>(bytes)),
            );
            Some(self.again(asked)).filter(|answer| !matches!(answer, CallAnswer::Held { .. }))
        });
        events.extend(
            heard
                .drain()
                .iter()
                .map(|bytes| decode::<StreamEvent>(bytes)),
        );
        (answer, events)
    }

    /// Where the credit of a question stands: its stage, what the line holds and what it spent.
    fn credit(&mut self, key: IntentKey) -> (Stage, u64, u64) {
        let now = Moment(self.home.machine.now());
        let read = self.home.stop().gate().read_metered(
            key.sent_under(),
            Times {
                authority: now,
                recording: now,
            },
        );
        let read = read.unwrap().unwrap();
        (read.stage, read.count.held, read.count.spent)
    }
}

fn said(events: &[StreamEvent]) -> String {
    let words = events.iter().filter_map(|event| match event {
        StreamEvent::TextDelta { text, .. } => Some(text.as_str()),
        _ => None,
    });
    words.collect()
}

#[test]
fn messages_by_role() {
    let authority = Authority::new();
    for (wire, authority) in [(Wire::Responses, None), (Wire::Messages, Some(&authority))] {
        let service = server(wire, authority);
        let mut desk = Desk::new(wire, service.address(), authority);
        desk.limit(1, Value::Null, TAKE);
        let (asked, key, heard) = desk.ask();
        assert_eq!(
            (desk.credit(key), service.seen().len()),
            ((Stage::Intended, TAKE, 0), 0)
        );
        let (answer, events) = desk.end(&asked, &heard.unwrap());
        let (bytes, _) = done(answer, &asked.verb);
        let answered: CallAnswered = decode(&bytes);
        assert_eq!(
            (said(&events).as_str(), &answered.served.offer),
            ("The plum flowers.", &"near".to_string())
        );
        assert!(
            matches!(events.last(), Some(StreamEvent::Done { message, .. }) if message.parts == answered.parts)
        );
        assert_eq!(answered.usage.unwrap().input.total, 11);
        assert_eq!(done(desk.again(&asked), &asked.verb).0, bytes, "kept");
        assert_eq!(desk.credit(key), (Stage::Settled, 0, TAKE));
        let [request] = &service.seen()[..] else {
            panic!("one request")
        };
        assert_eq!(
            request.header("authorization"),
            authority.map(|_| "Bearer made-up-key")
        );
    }
}

#[test]
fn concurrent_reservation_and_a_signed_tightening_bind_the_next_call() {
    let service = server(Wire::Chat, None);
    let mut desk = Desk::new(Wire::Chat, service.address(), None);
    let signed = desk.limit(1, Value::Null, 3 * TAKE);
    let (first, key, heard) = desk.ask();
    assert!(
        desk.ask().2.is_none(),
        "there is credit, and no second place"
    );
    done(desk.end(&first, &heard.unwrap()).0, &first.verb);

    // Tightened between the reservation and the send, the new limit binds what was reserved under the old one.
    let (waiting, reserved, _) = desk.ask();
    assert_eq!(desk.credit(reserved).0, Stage::Intended);
    desk.limit(2, signed, TAKE);
    (0..6).for_each(|_| desk.turn());
    assert_eq!(desk.credit(reserved), (Stage::Returned, 0, TAKE));
    assert!(matches!(desk.again(&waiting), CallAnswer::Held { .. }) && desk.ask().2.is_none());
    assert_eq!(
        (desk.credit(key).0, service.seen().len()),
        (Stage::Settled, 1)
    );
}

#[test]
fn disconnect_after_visible_text_never_replays_or_gives_back_the_take() {
    let (address, disconnect) = breaks_off();
    let mut desk = Desk::new(Wire::Chat, address, None);
    desk.limit(1, Value::Null, TAKE);
    let (asked, key, heard) = desk.ask();
    let heard = heard.unwrap();
    let first = wait_for("the first words", || {
        desk.turn();
        let events: Vec<StreamEvent> = heard.drain().iter().map(|bytes| decode(bytes)).collect();
        Some(said(&events)).filter(|words| !words.is_empty())
    });
    assert_eq!(first, "The plum ");
    assert!(matches!(desk.again(&asked), CallAnswer::Held { .. }));
    disconnect();
    let (answer, events) = desk.end(&asked, &heard);
    assert_eq!(
        refused(answer).word,
        pack_model_routing::words::NOT_CONFIRMED
    );
    assert_eq!(said(&events), "");
    desk.home.reopen();
    (0..3).for_each(|_| desk.turn());
    assert_eq!(
        refused(desk.again(&asked)).word,
        pack_model_routing::words::NOT_CONFIRMED
    );
    assert_eq!(desk.credit(key), (Stage::Unknown, TAKE, 0));
}
