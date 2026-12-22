//! A loopback SSE service with a gate in its response direction. The gate relays
//! opaque bytes, so even the TLS case uses the real client from handshake to EOF.
use host_node::outside::{ACT_HEADER, Network, Resolver};
use pack_model_wire::Wire;
use proofs_outside_service::{Answer, Authority, Route, Service};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::time::{Duration, Instant};

pub const BASE: &str = "/team/v1";
pub const KEY: &str = "made-up-login-5c7a12";
pub const FIRST: &str = "A pear tree";
pub const WHOLE: &str = "A pear tree in bloom.";
const LAST: &str = " in bloom.";
const DNS: &str = "orchard.example";
pub const LIMIT: Duration = Duration::from_secs(10);

fn suffix(wire: Wire) -> &'static str {
    match wire {
        Wire::Chat => "/chat/completions",
        Wire::Responses => "/responses",
        Wire::Messages => "/messages",
        _ => unreachable!(),
    }
}

fn data(event: Value) -> String {
    format!("data: {event}\n\n")
}

fn stream(wire: Wire) -> String {
    // Leave room for the handshake and a complete TLS application record before
    // the cut. An SSE comment adds no event, text or usage to either side.
    let gap = format!(":{}\n\n", " ".repeat(40 * 1024));
    match wire {
        Wire::Chat => {
            let delta = |text: &str| data(json!({"choices":[{"delta":{"content":text}}]}));
            [
                delta(FIRST),
                gap,
                delta(LAST),
                data(json!({"choices":[{"delta":{},"finish_reason":"stop"}]})),
                data(json!({"choices":[],"usage":{"prompt_tokens":11,"completion_tokens":5}})),
                "data: [DONE]\n\n".into(),
            ]
            .concat()
        }
        Wire::Responses => {
            let delta = |text: &str| {
                data(json!({"type":"response.output_text.delta",
                "output_index":0,"content_index":0,"delta":text}))
            };
            let snapshot = json!({
                "type":"response.output_text.done", "output_index":0, "content_index":0, "text":WHOLE
            });
            let end = json!({"type":"response.completed", "response":{
                "status":"completed", "output":[{"type":"message", "role":"assistant",
                    "content":[{"type":"output_text", "text":WHOLE}]}],
                "usage":{"input_tokens":11, "output_tokens":5}
            }});
            [delta(FIRST), gap, delta(LAST), data(snapshot), data(end)].concat()
        }
        Wire::Messages => {
            let delta = |text: &str| {
                data(json!({"type":"content_block_delta","index":0,
                "delta":{"type":"text_delta","text":text}}))
            };
            let start = json!({"type":"message_start", "message":{
                "role":"assistant", "content":[], "usage":{"input_tokens":11, "output_tokens":0}
            }});
            let block = json!({"type":"content_block_start", "index":0,
                "content_block":{"type":"text", "text":""}
            });
            let end = json!({"type":"message_delta", "delta":{"stop_reason":"end_turn"},
                "usage":{"output_tokens":5}
            });
            [
                data(start),
                data(block),
                delta(FIRST),
                gap,
                delta(LAST),
                data(json!({"type":"content_block_stop", "index":0})),
                data(end),
                data(json!({"type":"message_stop"})),
            ]
            .concat()
        }
        _ => unreachable!(),
    }
}

pub struct Server {
    listener: TcpListener,
    service: Service,
    wire: Wire,
    root: Option<Vec<u8>>,
}

impl Server {
    pub fn new(wire: Wire, tls: bool) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let body = stream(wire);
        let bytes = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let path = format!("{BASE}{}", suffix(wire));
        let routes = vec![Route::new("POST", &path, move |_| {
            Answer::as_written(bytes.clone())
        })];
        let (service, root) = if tls {
            let ca = Authority::new();
            (
                Service::start_over_tls(routes, ca.certificate_for(DNS)),
                Some(ca.root()),
            )
        } else {
            (Service::start(routes), None)
        };
        Self {
            listener,
            service,
            wire,
            root,
        }
    }

    pub fn host(&self) -> String {
        let addr = self.listener.local_addr().unwrap();
        if self.root.is_some() {
            format!("{DNS}:{}", addr.port())
        } else {
            addr.to_string()
        }
    }

    pub fn network(&self) -> Network {
        Network {
            resolver: Resolver::Fixed([(DNS.into(), vec![Ipv4Addr::LOCALHOST.into()])].into()),
            more_trusted_roots: self.root.clone().into_iter().collect(),
            deadline: LIMIT,
            largest_answer: 128 * 1024,
            ..Network::reaching_nothing()
        }
    }

    fn accept(&self) -> TcpStream {
        let start = Instant::now();
        loop {
            match self.listener.accept() {
                Ok((client, _)) => return client,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    assert!(start.elapsed() < LIMIT, "no connection");
                    std::thread::yield_now();
                }
                Err(e) => panic!("accept: {e}"),
            }
        }
    }

    /// The caller runs synchronously between writes. No final delta or terminal
    /// can be on the client socket until it acknowledges the prefix by returning.
    pub fn deliver(&self, cut: bool, acknowledge: impl FnOnce()) {
        let mut client = self.accept();
        let mut upstream = TcpStream::connect(self.service.address()).unwrap();
        for socket in [&client, &upstream] {
            socket.set_read_timeout(Some(LIMIT)).unwrap();
            socket.set_write_timeout(Some(LIMIT)).unwrap();
        }
        let mut incoming = client.try_clone().unwrap();
        let mut outgoing = upstream.try_clone().unwrap();
        let request = std::thread::spawn(move || io::copy(&mut incoming, &mut outgoing));
        const PREFIX: u64 = 24 * 1024;
        assert_eq!(
            io::copy(&mut (&mut upstream).take(PREFIX), &mut client).unwrap(),
            PREFIX
        );
        client.flush().unwrap();
        acknowledge();
        if !cut {
            let mut tail = Vec::new();
            upstream.read_to_end(&mut tail).unwrap();
            assert!(!tail.is_empty());
            client.write_all(&tail).unwrap();
        }
        client.shutdown(Shutdown::Both).unwrap();
        request.join().unwrap().unwrap();
    }

    pub fn count(&self) -> usize {
        self.service.seen().len()
    }

    pub fn check(&self, index: usize, effect: &str, model: &str) {
        let seen = self.service.seen();
        assert_eq!(seen.len(), index + 1);
        let req = &seen[index];
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, format!("{BASE}{}", suffix(self.wire)));
        assert_eq!(req.header("host"), Some(self.host().as_str()));
        assert_eq!(req.header(ACT_HEADER), Some(effect));
        let logins: Vec<_> = req
            .headers
            .iter()
            .filter(|(k, _)| {
                k.eq_ignore_ascii_case("authorization") || k.eq_ignore_ascii_case("x-api-key")
            })
            .collect();
        if self.root.is_some() {
            assert_eq!(logins.len(), 1);
            assert_eq!(
                req.header("authorization"),
                Some(format!("Bearer {KEY}").as_str())
            );
        } else {
            assert!(logins.is_empty());
        }
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        assert_eq!(body["model"], model);
        assert_eq!(body["stream"], true);
        let messages = if self.wire == Wire::Responses {
            "input"
        } else {
            "messages"
        };
        assert!(body[messages].is_array());
        assert!(!body.to_string().contains(KEY));
    }
}
