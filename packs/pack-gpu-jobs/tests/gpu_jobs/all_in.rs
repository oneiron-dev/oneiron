//! A provider may only create the box it quoted for this attempt.

use crate::laboratory::{bytes, id, offer_for};
use core_pack_api::base::{fingerprint::Id, register::Name};
use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::{
    forms::{RentQuoteAsk, Request, all_in::*},
    purposes,
};
use proptest::prelude::*;

fn offer() -> Offer {
    let ask = Ask {
        rent: RentQuoteAsk {
            account: id("account"),
            request: Request::default(),
            class: String::new(),
            region: String::new(),
        },
        order: id("order"),
        count: 1,
        span: 60_000,
        currency: Name::new("usd.cent"),
        limit: Moment(1_000_000),
        scope: id("ticket"),
        job: id("attempt"),
        candidates: Vec::new(),
    };
    Offer {
        expires: Moment(100),
        ends_at: Moment(500_000),
        opening: 40,
        maximum: 55,
        custody_until: Moment(900_000),
        terms: vec![1, 2, 3],
        ..offer_for(ask, Moment(10))
    }
}

#[test]
fn a_frame_is_the_header_and_the_canonical_form() {
    let up = Up {
        key: id("box"),
        offer: offer(),
    };
    let frame = encode(&up);
    let payload = bytes(&(up.key, &up.offer));
    assert_eq!(frame, [b"all-in\x01".as_slice(), &payload].concat());
    assert_eq!(decode::<Up>(&frame), Some(up));
    assert_eq!(decode::<Up>(&payload), None);
    assert_eq!(decode::<Up>(&[&frame[..], &[0]].concat()), None);
}

#[test]
fn the_id_of_a_paid_create_is_the_attempts_own_and_never_its_launch_key() {
    let (order, provider) = (id("order"), Name::new("provider"));
    let one = create_effect(order, 1, 1, &provider, id("account"));
    let others = [
        create_effect(id("another order"), 1, 1, &provider, id("account")),
        create_effect(order, 2, 1, &provider, id("account")),
        create_effect(order, 1, 2, &provider, id("account")),
        create_effect(order, 1, 1, &Name::new("another"), id("account")),
        create_effect(order, 1, 1, &provider, id("another")),
        Id::of(
            purposes::ATTEMPT_KEY,
            &[order.as_bytes(), &1u16.to_be_bytes()],
        ),
        box_of(order, 1, 1),
    ];
    assert!(!others.contains(&one));
    assert_ne!(box_of(order, 1, 1), box_of(order, 1, 2));
}

proptest! {
    #[test]
    fn an_offer_is_taken_only_as_it_was_given(
        now in 0u64..200,
        opening in 0u64..100,
        custody in 0u64..2_000_000,
        other in any::<bool>(),
    ) {
        let offer = Offer { opening, custody_until: Moment(custody), ..offer() };
        let mut ask = offer.ask.clone();
        if other {
            ask.limit = Moment(999_999);
        }
        let taken = offer.refuses(&ask, Moment(now)).is_none();
        let current = (10..100).contains(&now) && (500_000..=1_000_000).contains(&custody);
        prop_assert_eq!(taken, !other && current && opening <= 55);
    }
}
