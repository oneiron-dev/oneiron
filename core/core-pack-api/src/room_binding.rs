//! Declared room bindings and the published stored/wire forms shared by packs and the Gate.
//!
//! A pack that keeps room bindings declares them in `Declaration::room_bindings`
//! ([`RoomBindingDecl`]); any pack declares verbs that run under a room binding (its own or
//! another pack's) in `Declaration::bound_verbs` ([`BoundVerbDecl`]). Both lists stay on
//! `Declaration` (not on `KindDecl`), so a compiled pack's guard holds even on an older vault
//! whose catalogue holds an earlier set of kinds.
//!
//! The stored binding row ([`RoomBindingRow`]), its key ([`binding_row_key`]), and the bind/read
//! argument forms ([`RoomBindArgs`], [`RoomBindInput`], [`RoomReadArgs`], [`EventSource`]) live
//! here once so packs and the Gate share one exact layout.

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The refusal words shared by any pack that declares `room_bindings` or `bound_verbs`.
pub mod words {
    use core_base::register::Name;

    pub const RELAY_DENIED: Name = Name::new("relay.denied");
    pub const RELAY_BAD_SOURCE: Name = Name::new("relay.bad_source");
    pub const RELAY_SOURCE_CONFLICT: Name = Name::new("relay.source_conflict");
    pub const RELAY_BAD_OPTION: Name = Name::new("relay.bad_option");
    pub const RELAY_CLOSED: Name = Name::new("relay.closed");

    pub const ALL: &[Name] = &[
        RELAY_DENIED,
        RELAY_BAD_SOURCE,
        RELAY_SOURCE_CONFLICT,
        RELAY_BAD_OPTION,
        RELAY_CLOSED,
    ];
}

/// One kind of room binding a pack keeps (`Declaration::room_bindings`): the plain table kind that
/// stores bindings, the write verb that makes one, and the purpose the room's conversation id is
/// made under (so a binding row goes with its conversation's erase).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RoomBindingDecl {
    /// This pack's own plain table kind (`Shape::Table`) holding binding rows.
    pub kind: Name,
    /// This pack's own write verb that creates a binding row of `kind`.
    pub bind_verb: Name,
    /// The purpose the room's conversation id is fingerprinted under for the row key prefix.
    pub conversation_purpose: Name,
}

/// Closed list of payload shapes an inward bound write verb carries after `(binding, room, source)`.
///
/// A fourth shape is a new case of this enum, never a pattern a pack writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EventShape {
    /// A bare event: `(binding, room, source)` with no trailing payload.
    Bare,
    /// An event carrying text: `(binding, room, source, text)`.
    Text,
    /// An event carrying a target row id and text: `(binding, room, source, id, text)`.
    RowAndText,
}

/// One verb of this pack's own that runs under a room binding (`Declaration::bound_verbs`).
///
/// The binding kind may be this pack's own or another pack's (for example, `notes` names Talk's
/// `talk.relay.binding`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BoundVerbDecl {
    /// This pack's own verb guarded by the room-seat rules.
    pub verb: Name,
    /// The room-binding kind this verb runs under (declared in `room_bindings` by its owner).
    pub binding_kind: Name,
    /// What the verb's inward event carries: `None` for a read verb, `Some(shape)` for a write verb.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<EventShape>,
}

/// The highest stored band one binding shows: one of the core's four (`0..=level::RESTRICTED`),
/// so a sealed row is above every ceiling. The direct Owner sets it at the bind, and nothing after
/// that can change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Ceiling(u8);

impl Ceiling {
    /// The stored band number (`0..=level::RESTRICTED`).
    pub fn band(self) -> u8 {
        self.0
    }

    /// True when a row stored at `stored` is at or below this ceiling.
    pub fn admits(self, stored: u8) -> bool {
        stored <= self.0
    }

    /// Reads the optional one-byte ceiling tail from a bind input or a stored binding row.
    ///
    /// Empty tail reads as [`Ceiling::default`] (`level::SENSITIVE`), for rows and callers from
    /// before the ceiling existed. One byte in `0..=level::RESTRICTED` reads as that band. Any
    /// other ending is rejected, never defaulted.
    pub fn from_tail(tail: &[u8]) -> Option<Ceiling> {
        match tail {
            [] => Some(Ceiling::default()),
            [band] => Ceiling::try_from(*band).ok(),
            _ => None,
        }
    }
}

/// The ceiling of a bind that names none, and of a row stored before there was one.
impl Default for Ceiling {
    fn default() -> Self {
        Ceiling(level::SENSITIVE)
    }
}

impl TryFrom<u8> for Ceiling {
    type Error = &'static str;

    fn try_from(band: u8) -> Result<Self, Self::Error> {
        if band <= level::RESTRICTED {
            Ok(Ceiling(band))
        } else {
            Err("not one of the core's four bands")
        }
    }
}

impl From<Ceiling> for u8 {
    fn from(ceiling: Ceiling) -> u8 {
        ceiling.0
    }
}

/// Exact partition boundary over room commit moments `(at, id)`.
///
/// Every item is either `is_at_or_before` or `is_strictly_after` a watermark, never both and never
/// neither, even when multiple items share the same recording-clock millisecond.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watermark {
    pub at: Moment,
    pub at_ids: Vec<Id>,
}

impl Watermark {
    pub fn is_canonical(&self) -> bool {
        self.at_ids.windows(2).all(|pair| pair[0] < pair[1])
    }

    pub fn is_at_or_before(&self, at: Moment, id: Id) -> bool {
        at < self.at || (at == self.at && self.at_ids.binary_search(&id).is_ok())
    }

    pub fn is_strictly_after(&self, at: Moment, id: Id) -> bool {
        !self.is_at_or_before(at, id)
    }
}

/// What a stored binding row holds before its one-byte ceiling: the whole row, when it was stored
/// before there was one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomBinding {
    pub binding: Id,
    pub grant: Id,
    pub place: Place,
    pub room: Id,
    pub lead: Id,
    pub giver: Id,
    pub route: String,
    pub bound_watermark: Watermark,
}

/// One stored binding row: [`RoomBinding`], followed by one byte for [`Ceiling`].
///
/// Rows written now always carry their ceiling byte (the default too). Older rows that end before
/// that byte decode with `Ceiling::default()` (Sensitive); any other trailing bytes are rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomBindingRow {
    pub binding: RoomBinding,
    pub ceiling: Ceiling,
}

impl RoomBindingRow {
    /// Encodes the stored form: postcard bytes of `binding`, followed by one byte for `ceiling`.
    pub fn encode(&self) -> Vec<u8> {
        let mut out =
            postcard::to_allocvec(&self.binding).expect("a room binding encodes: plain fields");
        out.push(self.ceiling.band());
        out
    }

    /// Decodes any stored binding row, including older rows with no trailing ceiling byte.
    pub fn decode(bytes: &[u8]) -> Option<RoomBindingRow> {
        let (binding, tail) = postcard::take_from_bytes::<RoomBinding>(bytes).ok()?;
        let ceiling = Ceiling::from_tail(tail)?;
        Some(RoomBindingRow { binding, ceiling })
    }

    /// Decodes a newly written binding row, which must carry its explicit one-byte ceiling.
    pub fn decode_new(bytes: &[u8]) -> Option<RoomBindingRow> {
        let (binding, [band]) = postcard::take_from_bytes::<RoomBinding>(bytes).ok()? else {
            return None;
        };
        let ceiling = Ceiling::try_from(*band).ok()?;
        Some(RoomBindingRow { binding, ceiling })
    }

    /// Decodes the [`RoomBinding`] prefix without validating trailing bytes (for uniqueness scans
    /// over existing rows).
    pub fn decode_prefix(bytes: &[u8]) -> Option<RoomBinding> {
        postcard::take_from_bytes::<RoomBinding>(bytes)
            .ok()
            .map(|(binding, _)| binding)
    }
}

/// Key of one binding row in `table`, hung under the room's conversation id (fingerprinted under
/// `conversation_purpose`) so it goes with the conversation's erase.
pub fn binding_row_key(table: Name, conversation_purpose: &Name, room: Id, binding: Id) -> RowKey {
    let conv = Id::of_named(conversation_purpose, &[room.to_stored().as_slice()]).to_stored();
    let mut key = Vec::with_capacity(conv.len() + 7 + 33);
    key.extend_from_slice(&conv);
    key.extend_from_slice(b"/relay/");
    key.extend_from_slice(&binding.to_stored());
    RowKey::new(table, key)
}

/// Bind verb arguments before the optional trailing ceiling byte. These bytes, as every caller
/// from before the ceiling sends them, are a whole [`RoomBindInput`] that sets none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomBindArgs {
    pub grant: Id,
    pub room: Id,
    pub lead: Id,
    pub route: String,
}

/// Bind verb arguments as the door and body read them: [`RoomBindArgs`], then the optional ceiling
/// byte set by the Owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomBindInput {
    pub grant: Id,
    pub room: Id,
    pub lead: Id,
    pub route: String,
    /// The highest stored band the seat may show: Public 0, Private 1, Sensitive 2, Restricted 3.
    /// Left out, the binding reads Sensitive. The form takes any byte and the verb refuses one
    /// that is not a band, so a wrong band is never moved to a near one.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "band_tail")]
    pub ceiling: Option<u8>,
}

/// Postcard does not apply `serde(default)` at EOF. Ask for one trailing field: its slice reader
/// gives no size hint for a tuple with fewer bytes left than fields. For the last field of a form
/// that grew, which its writer leaves out where it says nothing.
pub fn read_tail<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    if from.is_human_readable() {
        return T::deserialize(from);
    }
    struct Tail<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de> + Default> serde::de::Visitor<'de> for Tail<T> {
        type Value = T;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("trailing field")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            if seq.size_hint().is_none() {
                return Ok(T::default());
            }
            seq.next_element()?
                .ok_or_else(|| serde::de::Error::missing_field("tail"))
        }
    }
    from.deserialize_tuple(1, Tail(std::marker::PhantomData))
}

/// A band at the end of a frame, as its own byte with no mark before it. Only a frame that ends
/// sooner leaves it out: no byte stands for "none", and in text neither does null.
mod band_tail {
    use serde::de::{Deserialize, Deserializer, Error, Unexpected, Visitor};
    use serde::ser::Serializer;

    #[derive(Default)]
    struct Tail(Option<u8>);

    impl<'de> Deserialize<'de> for Tail {
        fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
            u8::deserialize(from).map(|band| Tail(Some(band)))
        }
    }

    struct Given;

    impl<'de> Visitor<'de> for Given {
        type Value = Tail;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a band from 0 to 3, or no field")
        }
        fn visit_none<E: Error>(self) -> Result<Tail, E> {
            Err(E::invalid_type(Unexpected::Other("null"), &self))
        }
        fn visit_some<D: Deserializer<'de>>(self, from: D) -> Result<Tail, D::Error> {
            Tail::deserialize(from)
        }
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<u8>, D::Error> {
        let Tail(band) = if from.is_human_readable() {
            from.deserialize_option(Given)?
        } else {
            super::read_tail(from)?
        };
        Ok(band)
    }

    pub(super) fn serialize<S: Serializer>(band: &Option<u8>, to: S) -> Result<S::Ok, S::Error> {
        match band {
            Some(band) => to.serialize_u8(*band),
            None => to.serialize_unit(),
        }
    }
}

/// Arguments of a bound read verb under a room binding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomReadArgs {
    pub binding: Id,
    pub room: Id,
    #[serde(default)]
    pub after: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub rows: Option<u32>,
}

/// External event source identity carried by inward bound writes for one-event-once deduplication.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventSource {
    pub route: String,
    pub id: String,
    pub at: Moment,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declaration::{Declaration, Version};
    use core_base::fingerprint::Purpose;

    const TEST: Purpose = Purpose::new("test.room_binding");

    fn tid(n: u64) -> Id {
        Id::of(TEST, &[&n.to_be_bytes()])
    }

    fn sample_binding(seed: u64, route: &str) -> RoomBinding {
        RoomBinding {
            binding: tid(seed),
            grant: tid(seed + 1),
            place: Place::whole_world(tid(seed + 2)),
            room: tid(seed + 3),
            lead: tid(seed + 4),
            giver: tid(seed + 5),
            route: route.into(),
            bound_watermark: Watermark {
                at: Moment(1_000 + seed),
                at_ids: vec![tid(seed + 6)],
            },
        }
    }

    #[test]
    fn stored_binding_row_round_trips_every_valid_band_and_rejects_all_other_tails() {
        let binding = sample_binding(1, "phone");
        let legacy = postcard::to_allocvec(&binding).unwrap();

        // Legacy row with no trailing ceiling byte reads Sensitive and is refused as new.
        assert_eq!(
            RoomBindingRow::decode(&legacy),
            Some(RoomBindingRow {
                binding: binding.clone(),
                ceiling: Ceiling::default(),
            })
        );
        assert_eq!(RoomBindingRow::decode_new(&legacy), None);
        assert_eq!(
            RoomBindingRow::decode_prefix(&legacy),
            Some(binding.clone())
        );

        // Exhaustively check all 256 single-byte tails.
        for byte in 0u8..=u8::MAX {
            let mut with_byte = legacy.clone();
            with_byte.push(byte);
            if byte <= level::RESTRICTED {
                let ceiling = Ceiling::try_from(byte).unwrap();
                let row = RoomBindingRow {
                    binding: binding.clone(),
                    ceiling,
                };
                assert_eq!(row.encode(), with_byte);
                assert_eq!(RoomBindingRow::decode(&with_byte), Some(row.clone()));
                assert_eq!(RoomBindingRow::decode_new(&with_byte), Some(row));
            } else {
                assert!(Ceiling::try_from(byte).is_err());
                assert_eq!(RoomBindingRow::decode(&with_byte), None);
                assert_eq!(RoomBindingRow::decode_new(&with_byte), None);
            }
            assert_eq!(
                RoomBindingRow::decode_prefix(&with_byte),
                Some(binding.clone())
            );
        }

        // Multi-byte tails are always rejected.
        for tail in [&[0u8, 0][..], &[2, 2], &[3, 0, 1]] {
            let mut trailing = legacy.clone();
            trailing.extend_from_slice(tail);
            assert_eq!(RoomBindingRow::decode(&trailing), None);
            assert_eq!(RoomBindingRow::decode_new(&trailing), None);
        }
    }

    #[test]
    fn empty_room_binding_lists_stay_out_of_declaration_bytes_and_non_empty_canonicalize() {
        let plain = Declaration::new(Name::new("porch"), Version::new(0, 1, 0));
        let plain_bytes = plain.encode();
        for field in ["room_bindings", "bound_verbs"] {
            assert!(
                !plain_bytes
                    .windows(field.len())
                    .any(|w| w == field.as_bytes()),
                "{field} must be omitted when empty"
            );
        }

        let mut d = plain.clone();
        d.room_bindings = vec![
            RoomBindingDecl {
                kind: Name::new("porch.b"),
                bind_verb: Name::new("porch.bind_b"),
                conversation_purpose: Name::new("porch.conv"),
            },
            RoomBindingDecl {
                kind: Name::new("porch.a"),
                bind_verb: Name::new("porch.bind_a"),
                conversation_purpose: Name::new("porch.conv"),
            },
        ];
        d.bound_verbs = vec![
            BoundVerbDecl {
                verb: Name::new("porch.say"),
                binding_kind: Name::new("porch.a"),
                event: Some(EventShape::Text),
            },
            BoundVerbDecl {
                verb: Name::new("porch.read"),
                binding_kind: Name::new("porch.a"),
                event: None,
            },
        ];
        assert_ne!(d.content_hash(), plain.content_hash());
        let mut reversed = d.clone();
        reversed.room_bindings.reverse();
        reversed.bound_verbs.reverse();
        assert_eq!(d.encode(), reversed.encode());
        let decoded = Declaration::decode_pinned(&d.encode(), &d.content_hash()).unwrap();
        assert_eq!(decoded.room_bindings[0].kind, Name::new("porch.a"));
        assert_eq!(decoded.bound_verbs[0].verb, Name::new("porch.read"));
        assert_eq!(decoded.bound_verbs[0].event, None);
        assert_eq!(decoded.bound_verbs[1].event, Some(EventShape::Text));
    }

    #[test]
    fn binding_row_key_matches_static_purpose_fingerprint() {
        let room = tid(7);
        let binding = tid(9);
        let key = binding_row_key(
            Name::new("talk.relay.binding"),
            &Name::new("talk.conversation"),
            room,
            binding,
        );
        let conv = Id::of(
            Purpose::new("talk.conversation"),
            &[room.to_stored().as_slice()],
        )
        .to_stored();
        let expected = [conv.as_slice(), b"/relay/", &binding.to_stored()].concat();
        assert_eq!(key, RowKey::new(Name::new("talk.relay.binding"), expected));
    }
}
