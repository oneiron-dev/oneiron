//! Legacy port encodings must continue to round-trip independently of named frames.
use core_base::{Id, Purpose};
use core_gate::effect::WireRequest;
use core_pack_api::{FarAnswer, outside::named::Frame};
use proofs_harness::{claim, hold, proptest::prelude::*};

#[derive(serde::Serialize)]
struct LegacyAnswer {
    status: u16,
    #[serde(with = "core_rows::form::bytes")]
    body: Vec<u8>,
}

#[test]
fn ordinary_answers_and_placed_requests_keep_their_bytes() {
    let verify =
        |(status, body, payload, within_ms, lookup): (u16, Vec<u8>, Vec<u8>, Option<u64>, bool)| {
            let bytes = core_rows::form::encode(&LegacyAnswer {
                status,
                body: body.clone(),
            })
            .unwrap();
            let answer = FarAnswer {
                status,
                body,
                ..Default::default()
            };
            claim(
                answer.encode() == bytes,
                "answer differs from legacy encoding",
            )?;
            claim(
                FarAnswer::read(&bytes) == Some(answer),
                "legacy answer did not decode",
            )?;

            let wire = WireRequest {
                act: Id::of(Purpose::new("test.named_ports"), &[b"ordinary"]),
                number: 7,
                destination: "box.example".into(),
                method: "POST".into(),
                path: "/submit".into(),
                query: vec![("mode".into(), "full".into())],
                headers: vec![("accept".into(), "application/json".into())],
                header: Some(("authorization".into(), b"example".to_vec())),
                payload,
                is_look_up: lookup,
                within_ms,
            };
            // Postcard commits to the original order, independently of field names.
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
            claim(
                postcard::to_allocvec(&wire).unwrap() == placed,
                "wire field order changed",
            )?;
            claim(
                WireRequest::read(&placed) == Some(wire),
                "ordinary request did not decode",
            )?;
            claim(
                Frame::read(&placed).is_err(),
                "ordinary request became a named frame",
            )
        };
    verify((200, b"taken".to_vec(), vec![0, 1, 0xff], Some(250), false)).unwrap();
    let bytes = prop::collection::vec(any::<u8>(), 0..128);
    let cases = (
        any::<u16>(),
        bytes.clone(),
        bytes,
        any::<Option<u64>>(),
        any::<bool>(),
    );
    hold("legacy port compatibility", cases, verify).unwrap();
}
