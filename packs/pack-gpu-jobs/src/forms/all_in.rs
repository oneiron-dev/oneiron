//! The managed codec of the port `gpu.rent`, version 1: a quote that is exact and all in, and a create that hands
//! exactly that quote back. A box for an order a lead authorised is asked for in no other way: the maximum covers
//! everything the box may bill until its disk is let go, so one reservation stands for all of it before any of it
//! can cost. Each frame starts with [`HEADER`], then the canonical postcard of its form; the state a provider
//! answers a create with is the port's ordinary one.

use super::rent::RentQuoteAsk;
use crate::purposes;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The first bytes of every frame of this codec: the ordinary forms never start with them, and a provider that is
/// asked only so refuses the ordinary ones.
pub const HEADER: [u8; 7] = *b"all-in\x01";

/// What one box is asked for, bound to the one attempt it would serve.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub rent: RentQuoteAsk,
    pub order: Id,
    pub count: u16,
    /// The most the workload runs, in ms.
    pub span: u64,
    /// The unit of the line that pays.
    pub currency: Name,
    /// When the lead's job is over, by his deadline or a sooner end he bound: nothing of the box bills after it.
    pub limit: Moment,
    /// The ticket the order stands under.
    pub scope: Id,
    /// The key of the attempt.
    pub job: Id,
    /// The classes that would do; empty: the provider picks.
    pub candidates: Vec<String>,
}

/// One exact offer for an [`Ask`]. Any other value of any field is another offer and is authorised again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub ask: Ask,
    /// The pack that offers.
    pub pack: Name,
    pub class: String,
    pub region: String,
    pub read_at: Moment,
    pub expires: Moment,
    /// The absolute end the provider keeps by itself.
    pub ends_at: Moment,
    pub tariff: Id,
    pub opening: u64,
    /// The most everything of the box may bill, in the ask's currency.
    pub maximum: u64,
    pub supported: bool,
    /// Until when the box's disk is kept and paid inside the maximum.
    pub custody_until: Moment,
    /// The provider's own terms: opaque here, compared byte for byte.
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub terms: Vec<u8>,
}

/// The create: the box's key, and the offer exactly as it was given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Up {
    pub key: Id,
    pub offer: Offer,
}

/// The frame of `value`.
pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    [&HEADER[..], &crate::body::encode(value)].concat()
}

/// The value of a frame; `None` for another codec, for bytes that are left over and for a form that is not canonical.
pub fn decode<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let value: T = postcard::from_bytes(bytes.strip_prefix(&HEADER)?).ok()?;
    (encode(&value) == bytes).then_some(value)
}

/// The id of the paid create of one round, which the issuer reserves money under: made of the attempt, the round,
/// the operation and the account. It is not the attempt's key, and no two paid operations share one.
pub fn create_effect(order: Id, n: u16, round: u32, provider: &Name, account: Id) -> Id {
    let (n, round) = (n.to_be_bytes(), round.to_be_bytes());
    let parts = [
        order.as_bytes(),
        &n[..],
        &round[..],
        b"create",
        provider.as_str().as_bytes(),
        account.as_bytes(),
    ];
    Id::of(purposes::ATTEMPT_KEY, &parts)
}

/// The box of one round, by which its provider knows it: the same in every call about it, whoever asks.
pub fn box_of(order: Id, n: u16, round: u32) -> Id {
    Id::of(
        purposes::BOX,
        &[order.as_bytes(), &n.to_be_bytes(), &round.to_be_bytes()],
    )
}

impl Offer {
    /// Why this is no offer for `ask` that may be taken at `now`; `None` when it is.
    pub fn refuses(&self, ask: &Ask, now: Moment) -> Option<&'static str> {
        let ask_at = &ask.rent;
        let checks = [
            (self.ask == *ask, "it answers another ask"),
            (
                ask.count == 1 && ask.span > 0,
                "it is not for one box and a bounded run",
            ),
            (self.supported, "the provider does not support it"),
            (
                self.read_at <= now && now < self.expires,
                "its price is not current",
            ),
            (
                self.maximum > 0 && self.opening <= self.maximum,
                "its maximum does not cover it",
            ),
            (
                now < self.ends_at && self.ends_at <= self.custody_until,
                "its end is not after now and before its custody's",
            ),
            (
                self.custody_until <= ask.limit,
                "it bills past the deadline",
            ),
            (
                ask.candidates.is_empty() || ask.candidates.contains(&self.class),
                "it is of another class",
            ),
            (
                ask_at.region.is_empty() || ask_at.region == self.region,
                "it is in another region",
            ),
        ];
        checks
            .into_iter()
            .find(|(holds, _)| !holds)
            .map(|(_, why)| why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Request;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    fn id(label: &str) -> Id {
        Id::of(Purpose::new("gpu.test"), &[label.as_bytes()])
    }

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
            ask,
            pack: Name::new("provider"),
            class: "class".into(),
            region: "region".into(),
            read_at: Moment(10),
            expires: Moment(100),
            ends_at: Moment(500_000),
            tariff: id("tariff"),
            opening: 40,
            maximum: 55,
            supported: true,
            custody_until: Moment(900_000),
            terms: vec![1, 2, 3],
        }
    }

    /// The providers' packs read these bytes with their own copy of the form: the header, the key, then the offer.
    #[test]
    fn a_frame_is_the_header_and_the_canonical_form() {
        let up = Up {
            key: id("box"),
            offer: offer(),
        };
        let frame = encode(&up);
        assert_eq!(
            frame,
            [
                &b"all-in\x01"[..],
                &postcard::to_allocvec(&(up.key, &up.offer)).unwrap()
            ]
            .concat()
        );
        assert_eq!(decode::<Up>(&frame), Some(up));
        assert_eq!(
            decode::<Up>(&frame[7..]),
            None,
            "a frame with no header is another codec's"
        );
        assert_eq!(
            decode::<Up>(&[&frame[..], &[0]].concat()),
            None,
            "bytes are left over"
        );
    }

    /// One paid operation, one id: another attempt, round, provider or account is another effect, and none is the
    /// key its workload is launched under.
    #[test]
    fn the_id_of_a_paid_create_is_the_attempts_own_and_never_its_launch_key() {
        let (order, provider) = (id("order"), Name::new("provider"));
        let one = create_effect(order, 1, 1, &provider, id("account"));
        let others = [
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
        /// An offer is taken only for its own ask, while its price is current, inside its own maximum and deadline.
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
}
