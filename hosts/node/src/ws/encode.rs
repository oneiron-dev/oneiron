//! Envelopes to MessagePack, plain: the only form the two ends can agree on yet.

use super::{Frame, Wire};
use rmpv::ValueRef;
use std::io;

/// The bytes of one envelope, made only by `prepare`.
pub(super) struct Prepared(Vec<u8>);

impl Prepared {
    pub(super) fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

impl<S> Wire<S> {
    /// One map of `type`, `id`, `seq` and `payload`, with `last` only when the frame has one. No
    /// codec wraps it, whatever the peer advertised.
    pub(super) fn prepare(&self, frame: &Frame) -> io::Result<Prepared> {
        let mut fields = vec![
            ("type".into(), frame.kind.as_str().into()),
            ("id".into(), frame.id.into()),
            ("seq".into(), frame.seq.into()),
            ("payload".into(), ValueRef::Binary(&frame.payload)),
        ];
        if let Some(last) = frame.last {
            fields.push(("last".into(), ValueRef::Boolean(last)));
        }
        let mut bytes = Vec::new();
        rmpv::encode::write_value_ref(&mut bytes, &ValueRef::Map(fields))
            .map_err(io::Error::other)?;
        Ok(Prepared(bytes))
    }
}
