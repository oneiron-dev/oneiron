//! Pin the positional layout with populated and empty fields. The forms crates own
//! the shared, fully populated wire examples.
#[path = "../../kept_bytes.rs"]
mod kept_bytes;
#[path = "../../test_slot.rs"]
pub mod slot;

use pack_model_routing::forms::{
    AttemptAsked, Bind, CallKind, ImageContent, Message, Part, Role, SlotRequest, SlotRequestOnRoute,
};
use proofs_host::{decode, models::encode};
use serde::{Serialize, de::DeserializeOwned};
use std::fmt::Debug;

fn positional<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T, fields: impl Serialize) {
    let bytes = encode(value);
    assert_eq!(bytes, encode(&fields));
    assert_eq!(&decode::<T>(&bytes), value);
}

#[test]
fn slot_request_and_on_route_round_trip_byte_for_byte() {
    let mut examples = kept_bytes::Kept::of(include_str!("../../forms-model-slot/kept_bytes.tsv"));
    let mut routed =
        examples.holds_postcard_of_publisher::<SlotRequestOnRoute, SlotRequestOnRoute>("SlotRequestOnRoute");
    let rich = &mut routed.request;
    rich.kind = CallKind::Generate;
    rich.messages.push(Message {
        role: Role::User,
        parts: vec![Part::Image {
            media_type: "image/png".into(),
            image: ImageContent::Base64 { data: "AAAA".into() },
        }],
    });
    rich.params.insert("temperature".into(), "0.25".into());
    let minimal = SlotRequestOnRoute {
        request: slot::request(CallKind::Embed, "m", "p", "c"),
        route_name: "model.route.p".into(),
    };
    for frame in [minimal, routed] {
        let r = &frame.request;
        positional(
            r,
            (
                r.kind,
                &r.model,
                &r.route,
                &r.messages,
                &r.tools,
                &r.params,
                &r.provider_options,
                &r.schema,
                r.deadline,
                r.limits,
                &r.voice,
                &r.raw_controls,
            ),
        );
        positional(&frame, (r, &frame.route_name));
        let bytes = encode(&frame);
        let (prefix, tail) = postcard::take_from_bytes::<SlotRequest>(&bytes).unwrap();
        assert_eq!(&prefix, r);
        assert_eq!(tail, encode(&frame.route_name));
    }
}

#[test]
fn call_asked_and_attempt_asked_round_trip_byte_for_byte() {
    let mut examples = kept_bytes::Kept::of(include_str!("../../forms-model-call/kept_bytes.tsv"));
    let mut rich = examples.holds_postcard_of_publisher::<AttemptAsked, AttemptAsked>("AttemptAsked");
    rich.kind = CallKind::Generate;
    let mut minimal = rich.clone();
    minimal.kind = CallKind::Speak;
    minimal.ends_when_held = false;
    let c = &mut minimal.call;
    c.bind = Bind::Purpose("extract".into());
    c.messages.clear();
    c.tools.clear();
    c.params.clear();
    c.schema = None;
    c.deadline = None;
    c.nobody_waits = false;
    c.voice = None;
    for attempt in [minimal, rich] {
        let c = &attempt.call;
        positional(c, (&c.bind, &c.messages, &c.tools, &c.params, &c.schema, c.deadline, c.nobody_waits, &c.voice));
        positional(&attempt, (&attempt.offer, attempt.kind, c, attempt.ends_when_held));
    }
}
