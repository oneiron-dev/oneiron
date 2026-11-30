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
