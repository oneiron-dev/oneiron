use core_base::register::Name;
use host_node::door::{OwnKey, ws_client::Wire};
use proofs_host::{program::Seat, seats::Served};
use serde_json::{Value, json};
use std::net::TcpStream;

pub struct Session<'a> {
    pub home: &'a Served,
    wire: Wire<TcpStream>,
    key: OwnKey,
    asked: u64,
}

impl<'a> Session<'a> {
    pub fn connect(home: &'a Served, seat: &Seat) -> Self {
        Self::open(home, seat, Some("https://app.example"))
    }

    pub fn open(home: &'a Served, seat: &Seat, origin: Option<&str>) -> Self {
        // A handshake must be later than the instant the Gate opened.
        home.machine.later(60_000);
        let wire = home.connect_ws(seat, &home.ws_door(), origin);
        Self {
            home,
            wire,
            key: seat.key(),
            asked: 0,
        }
    }

    fn next(&mut self) -> u64 {
        // Freeze the clock within a call and separate successive acts by a minute.
        self.home.machine.later(60_000);
        self.asked += 1;
        self.asked
    }

    pub fn ask(&mut self, request: &Value) -> (Vec<u8>, Value) {
        let id = self.next();
        let raw = self
            .wire
            .call_reply(&self.key, id, request.to_string().as_bytes())
            .unwrap();
        let reply = serde_json::from_slice(&raw).expect("JSON-RPC reply");
        (raw, reply)
    }

    pub fn call(&mut self, verb: &Name, args: Value) -> Value {
        let id = self.next();
        let call = json!({"verb": verb, "args": args, "place": self.home.place}).to_string();
        let line = self
            .wire
            .call(&self.key, id, call.as_bytes())
            .expect("WebSocket reply");
        serde_json::from_slice(&line).expect("JSON-RPC reply")
    }
}
