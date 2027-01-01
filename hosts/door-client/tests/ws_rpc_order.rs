//! Exercise the strict multiplexed inbox with an independent MessagePack encoder.
//! Unlike Wire, it requires a final marker even for a whole reply at sequence zero.
use host_door_client::ws::{Frame, rpc::Inbox};
#[path = "peer/frame.rs"]
mod frame;

fn response(id: u64, seq: u64, last: Option<bool>, payload: &[u8]) -> Frame {
    let bytes = frame::envelope("rpc.response", id, seq, last, payload);
    Frame::decode(&bytes).unwrap()
}

#[test]
fn interleaved_answers_finish_in_wire_order_without_subscription_data() {
    for first in [None, Some(false)] {
        let mut inbox = Inbox::default();
        for id in 1..=3 {
            inbox.begin(id).unwrap();
        }
        let sub = Frame {
            kind: "sub.data".into(),
            ..response(1, 1, Some(true), b"not an answer")
        };
        let more = Some(false);
        let end = Some(true);
        for (frame, expected) in [
            (response(1, 0, first, &[0xff, 0]), None),
            (response(2, 0, more, &[0x80]), None),
            (sub, None),
            (
                response(2, 1, end, &[0, 0xfe]),
                Some((2, vec![0x80, 0, 0xfe])),
            ),
            (response(1, 1, more, &[1]), None),
            (response(1, 2, end, &[2]), Some((1, vec![0xff, 0, 1, 2]))),
            (response(3, 0, end, &[]), Some((3, vec![]))),
        ] {
            assert_eq!(inbox.accept(frame).unwrap(), expected);
        }
        assert!(inbox.closed().is_empty());
    }
}

#[test]
fn unknown_ids_duplicates_gaps_and_late_unmarked_chunks_are_errors() {
    for (prefix, seq, last) in [
        (false, 1, Some(true)),
        (true, 0, Some(true)),
        (true, 2, Some(true)),
        (true, 1, None),
    ] {
        let mut inbox = Inbox::default();
        inbox.begin(1).unwrap();
        assert!(inbox.begin(1).is_err());
        if prefix {
            assert_eq!(
                inbox.accept(response(1, 0, Some(false), b"first")).unwrap(),
                None
            );
        }
        assert!(inbox.accept(response(1, seq, last, b"wrong")).is_err());
    }
    let mut inbox = Inbox::default();
    inbox.begin(1).unwrap();
    let end = |id| response(id, 0, Some(true), b"ok");
    assert!(inbox.accept(end(2)).is_err());
    assert_eq!(inbox.accept(end(1)).unwrap(), Some((1, b"ok".to_vec())));
    assert!(inbox.accept(end(1)).is_err());
}
