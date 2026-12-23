//! The act's deadline is the last field of its frame ([`ActInput::deadline_ms`]).

use super::*;
use serde::Serialize;

/// The frame as it was before it carried a deadline.
#[derive(Serialize)]
struct FrameOfBefore {
    place: Option<Place>,
    audience: Vec<Audience>,
    payer: Option<Id>,
    amount: Option<u64>,
    args: Vec<u8>,
    recipients: Vec<Recipient>,
    binds: Vec<RowKey>,
}

/// A caller that names no deadline sends the bytes it always sent, and those bytes read as a frame with none; a frame
/// that names one reads back whole.
#[test]
fn a_frame_with_no_deadline_is_byte_for_byte_the_frame_of_before() {
    let to = Recipient {
        role: RecipientRole::To,
        address: "dest@example.test".into(),
    };
    let filled = ActInput {
        place: Some(world()),
        audience: vec![Audience::Person(id("reader"))],
        payer: Some(id("line")),
        amount: Some(42),
        args: b"args".to_vec(),
        recipients: vec![to],
        binds: vec![RowKey::new(n("notes.item"), b"k1".to_vec())],
        ..ActInput::default()
    };
    for frame in [ActInput::default(), filled] {
        let of_before = FrameOfBefore {
            place: frame.place,
            audience: frame.audience.clone(),
            payer: frame.payer,
            amount: frame.amount,
            args: frame.args.clone(),
            recipients: frame.recipients.clone(),
            binds: frame.binds.clone(),
        };
        let bytes = postcard::to_allocvec(&of_before).expect("plain data encodes");
        assert_eq!(frame.encode(), bytes);
        assert_eq!(
            postcard::from_bytes::<ActInput>(&bytes).expect("a frame of before"),
            frame
        );
        for deadline_ms in [0, 1, 5, u64::MAX] {
            let ends = ActInput {
                deadline_ms: Some(deadline_ms),
                ..frame.clone()
            };
            assert_eq!(
                postcard::from_bytes::<ActInput>(&ends.encode()).expect("a frame"),
                ends
            );
        }
    }
}
