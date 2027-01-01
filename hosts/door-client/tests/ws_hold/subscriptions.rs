use super::peer::*;
use host_door_client::{
    OwnKey,
    ws::{Frame, Wire, batch, sub},
};
use std::{
    io, thread,
    time::{Duration, Instant},
};
use tungstenite::Message;

fn read(ws: &mut Peer) -> Frame {
    let Message::Binary(bytes) = ws.read().unwrap() else {
        panic!("expected binary frame");
    };
    Frame::decode(&bytes).unwrap()
}

#[test]
fn ws_sub_batch_respects_per_item_limit_and_close_sub_batch_never_drops_conn() {
    let own = OwnKey::in_memory();
    let key = own.public();
    let (client, server) = pair();
    let peer = thread::spawn(move || {
        let mut ws = peer(server, key, &[]);
        assert_eq!(read(&mut ws).kind, "sub.open_batch");
        // RPC and subscription ids may overlap on a single wire.
        for id in 1..=2 {
            expect(&mut ws, "rpc.request", id, b"call");
        }
        let first = envelope("rpc.response", 1, 0, Some(false), b"fi");
        ws.send(Message::binary(first)).unwrap();
        // The same two answers arrive first whole and then across two parts. Neither
        // their total nor the outer envelope is a single subscription's answer.
        for commit in [1, 2] {
            let item = |id: u64| {
                serde_json::json!({"id":id, "data":{
                    "jsonrpc":"2.0", "id":1, "commit":commit,
                    "result":{"text":"x".repeat(600 * 1024)}
                }})
            };
            let batch = serde_json::json!({"jsonrpc":"2.0", "items":[item(1), item(2)]});
            let bytes = serde_json::to_vec(&batch).unwrap();
            let size = if commit == 1 { bytes.len() } else { 700 * 1024 };
            for (seq, chunk) in bytes.chunks(size).enumerate() {
                let last = (seq + 1) * size >= bytes.len();
                let frame = envelope("sub.batch", commit, seq as u64, Some(last), chunk);
                ws.send(Message::binary(frame)).unwrap();
            }
            if commit == 1 {
                send(&mut ws, "rpc.response", 2, b"second");
            } else {
                let last = envelope("rpc.response", 1, 1, Some(true), b"rst");
                ws.send(Message::binary(last)).unwrap();
            }
        }
        let close = read(&mut ws);
        assert_eq!((close.kind.as_str(), close.id), ("sub.close_batch", 3));
        let ping = read(&mut ws);
        assert_eq!(ping.kind, "ping");
        ws.send(Message::binary(ping.encode().unwrap())).unwrap();
    });
    let mut wire = Wire::open(client, URI, &own, 1 << 20).unwrap();
    let opens = [1, 2].map(|id| batch::SubBatchOpen::new(id, "read", serde_json::json!({}), None));
    wire.open_sub_batch(&own, 1, &opens).unwrap();
    for id in 1..=2 {
        wire.start_call(&own, id, b"call").unwrap();
    }
    let ids: Vec<u64> = (1..=257).collect();
    for expected in [(1, 1), (2, 1), (1, 2), (2, 2)] {
        let sub::Event::Sub(update) = wire.next().unwrap() else {
            panic!("missing subscription update");
        };
        assert_eq!((update.id, update.commit), expected);
        if update.id == 2 {
            let (id, line) = if update.commit == 1 {
                (2, b"second".to_vec())
            } else {
                (1, b"first".to_vec())
            };
            assert_eq!(wire.next().unwrap(), sub::Event::Rpc { id, line });
        }
        if expected == (1, 1) {
            let err = wire.close_sub_batch(2, &ids).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
            assert!(err.to_string().contains("sub.close_batch"));
        }
    }
    wire.close_sub_batch(3, &ids[..256]).unwrap();
    assert_eq!(wire.ping(4, b"alive").unwrap(), b"alive");
    peer.join().unwrap();
}

#[test]
fn holder_configured_beat_stays_quiet_when_peer_echoes_and_fires_when_silent() {
    let own = OwnKey::in_memory();
    let key = own.public();
    let ms = Duration::from_millis;
    for (threshold, echo) in [(ms(200), true), (ms(150), false), (ms(420), false)] {
        let (client, server) = pair();
        let host = thread::spawn(move || {
            let mut ws = peer(server, key, &[]);
            let mut pings = 0;
            while let Ok(Message::Binary(bytes)) = ws.read() {
                assert_eq!(Frame::decode(&bytes).unwrap().kind, "ping");
                pings += 1;
                if echo {
                    ws.send(Message::binary(bytes)).unwrap();
                }
            }
            assert!(pings > 0);
        });
        let beat = if echo {
            sub::Beat::with_interval(threshold, ms(50))
        } else {
            sub::Beat::new(threshold)
        }
        .unwrap();
        let mut wire = Wire::open_with_beat(client, URI, None, &own, None, Some(beat)).unwrap();
        if echo {
            assert_eq!(wire.next_timeout(ms(450)).unwrap(), None);
        } else {
            let began = Instant::now();
            assert_eq!(wire.next().unwrap(), sub::Event::Silent);
            let elapsed = began.elapsed();
            assert!(
                (threshold - ms(25)..threshold + ms(2000)).contains(&elapsed),
                "expected silence after {threshold:?}, got {elapsed:?}"
            );
        }
        wire.close().unwrap();
        host.join().unwrap();
    }
}
