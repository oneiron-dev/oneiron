//! A small fixed binary form for the keystore's contents and for the sealed values of an export.
//! Written by hand, not by serde, so that no type holding secret bytes has a serde form (SE-1).
//! The buffer is sealed at once and wiped.

use core_base::fingerprint::Id;

pub(crate) struct Writer {
    pub(crate) buf: Vec<u8>,
}

impl Writer {
    /// A writer that will not grow past `capacity`: a buffer that grows is copied, and the old
    /// copy is freed unwiped (secret-2).
    pub(crate) fn with_capacity(capacity: usize) -> Writer {
        Writer { buf: Vec::with_capacity(capacity) }
    }
    pub(crate) fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    pub(crate) fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn count(&mut self, n: usize) {
        self.u32(u32::try_from(n).expect("a keystore holds fewer than 2^32 entries of one sort"));
    }
    pub(crate) fn bytes32(&mut self, v: &[u8; 32]) {
        self.buf.extend_from_slice(v);
    }
    pub(crate) fn id(&mut self, id: &Id) {
        self.buf.extend_from_slice(&id.to_stored());
    }
    /// Bytes of any length, after their length.
    pub(crate) fn bytes(&mut self, v: &[u8]) {
        self.count(v.len());
        self.buf.extend_from_slice(v);
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        crate::envelope::wipe_vec(&mut self.buf);
    }
}

#[derive(Clone)]
pub(crate) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { rest: bytes }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.rest.len() < n {
            return None;
        }
        let (head, tail) = self.rest.split_at(n);
        self.rest = tail;
        Some(head)
    }
    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub(crate) fn bytes32(&mut self) -> Option<[u8; 32]> {
        self.take(32).and_then(|b| b.try_into().ok())
    }
    pub(crate) fn id(&mut self) -> Option<Id> {
        self.take(33).and_then(Id::from_stored)
    }
    /// Bytes written by [`Writer::bytes`].
    pub(crate) fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    pub(crate) fn is_done(&self) -> bool {
        self.rest.is_empty()
    }
}

/// Gives a public value its one stored form: ONE binary in a binary form (as `Id` writes itself),
/// lowercase hex in a form people read. `$bytes` is a function to the value's bytes, `$read` reads them back
/// (`None` refuses). A list of numbers is read too, so a derived form written earlier still reads.
///
/// The text and the list arrive in pieces, and `$judged` (when given) judges them AS they are read, so that what
/// stands after a refused piece is never materialized: handed the bytes read so far and how many of them it
/// judged before, it answers `(judged, until)`, the bytes now judged and the length the read may go on to before
/// it is asked again, or `None` to refuse at once. `$read` still gives the one verdict on the whole.
macro_rules! one_binary {
    ($ty:ty, $what:literal, $bytes:expr, $read:expr) => {
        $crate::codec::one_binary!($ty, $what, $bytes, $read, |_: &[u8], _: usize| Some((0, usize::MAX)));
    };
    ($ty:ty, $what:literal, $bytes:expr, $read:expr, $judged:expr) => {
        impl serde::Serialize for $ty {
            fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                let bytes = ($bytes)(self);
                let bytes: &[u8] = bytes.as_ref();
                if to.is_human_readable() { to.serialize_str(&core_base::hex::encode(bytes)) } else { to.serialize_bytes(bytes) }
            }
        }
        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<$ty, D::Error> {
                struct Stored;
                impl Stored {
                    /// The bytes of a form that arrives in pieces, judged as they are read (`$judged`).
                    fn in_pieces<E: serde::de::Error>(mut next: impl FnMut() -> Result<Option<u8>, E>) -> Result<$ty, E> {
                        let refused = || E::custom(concat!($what, ": refused before it was read whole"));
                        let mut bytes = Vec::new();
                        let (mut judged, mut until): (usize, usize) = ($judged)(&bytes, 0).ok_or_else(refused)?;
                        while let Some(byte) = next()? {
                            if bytes.len() >= until {
                                (judged, until) = ($judged)(&bytes, judged).filter(|(_, until)| *until > bytes.len()).ok_or_else(refused)?;
                            }
                            bytes.push(byte);
                        }
                        serde::de::Visitor::visit_bytes(Stored, &bytes)
                    }
                }
                impl<'de> serde::de::Visitor<'de> for Stored {
                    type Value = $ty;
                    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.write_str(concat!($what, ": one binary, or its lowercase hex text"))
                    }
                    fn visit_bytes<E: serde::de::Error>(self, bytes: &[u8]) -> Result<$ty, E> {
                        let read: Option<$ty> = ($read)(bytes);
                        read.ok_or_else(|| E::invalid_value(serde::de::Unexpected::Bytes(bytes), &self))
                    }
                    fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<$ty, E> {
                        let bad = || E::invalid_value(serde::de::Unexpected::Str(text), &self);
                        let (mut pairs, nibble) = (text.as_bytes().chunks(2), core_base::hex::nibble);
                        let byte_of = |pair: &[u8]| Some(nibble(*pair.first()?)? << 4 | nibble(*pair.get(1)?)?);
                        Self::in_pieces(|| pairs.next().map(|pair| byte_of(pair).ok_or_else(bad)).transpose())
                    }
                    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut list: A) -> Result<$ty, A::Error> {
                        Self::in_pieces(|| list.next_element::<u8>())
                    }
                }
                if from.is_human_readable() { from.deserialize_any(Stored) } else { from.deserialize_bytes(Stored) }
            }
        }
    };
}
pub(crate) use one_binary;

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::Purpose;

    #[test]
    fn a_counted_field_leaves_the_following_fields_intact() {
        for n in 0..5_000u32 {
            let payload = vec![n as u8; (n % 513) as usize];
            let id = Id::of(Purpose::new("test.codec"), &[&payload]);
            let fixed = [n as u8; 32];
            let expected_len = 1 + 4 + payload.len() + 33 + 32 + 4;
            let mut out = Writer::with_capacity(expected_len);
            out.u8(1);
            out.bytes(&payload);
            out.id(&id);
            out.bytes32(&fixed);
            out.u32(n);
            assert_eq!(out.buf.len(), expected_len);
            assert_eq!(&out.buf[1..5], &(payload.len() as u32).to_le_bytes());

            let mut input = Reader::new(&out.buf);
            assert_eq!(input.u8(), Some(1));
            assert_eq!(input.bytes(), Some(payload.as_slice()));
            assert_eq!(input.id(), Some(id));
            assert_eq!(input.bytes32(), Some(fixed));
            assert!(!input.is_done());
            assert_eq!(input.u32(), Some(n));
            assert!(input.is_done());
            assert_eq!(input.u8(), None);
        }
    }
}
