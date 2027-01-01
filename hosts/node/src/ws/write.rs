//! The one writer of the socket.

use super::closed;
use super::encode::Prepared;
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use tungstenite::error::ProtocolError;
use tungstenite::{Error, Message, WebSocket};

pub(super) struct Tx<S> {
    pub(super) socket: WebSocket<S>,
    /// By kind, raw and encoded bytes. Only committed when flushed whole.
    totals: BTreeMap<String, (u128, u128)>,
    /// Totals for envelopes written into tungstenite's outbound buffer awaiting [`Tx::flush`].
    pending_totals: Vec<(&'static str, usize, usize)>,
}

impl<S: Read + Write> Tx<S> {
    pub(super) fn new(socket: WebSocket<S>) -> Self {
        Self {
            socket,
            totals: BTreeMap::new(),
            pending_totals: Vec::new(),
        }
    }

    fn commit(&mut self, kind: &str, raw: usize, sent: usize) {
        if let Some((before, after)) = self.totals.get_mut(kind) {
            *before += raw as u128;
            *after += sent as u128;
        } else {
            self.totals
                .insert(kind.to_owned(), (raw as u128, sent as u128));
        }
    }

    fn commit_pending(&mut self) {
        // Totals only count whole messages and are independent of queue order.
        while let Some((kind, raw, sent)) = self.pending_totals.pop() {
            self.commit(kind, raw, sent);
        }
    }

    pub(super) fn write(&mut self, packet: Prepared<'_>) -> io::Result<()> {
        let sent = packet.bytes.len();
        self.socket
            .send(Message::binary(packet.bytes))
            .map_err(socket_error)?;
        self.commit_pending();
        self.commit(packet.kind, packet.raw, sent);
        Ok(())
    }

    pub(super) fn write_buffered(&mut self, packet: Prepared<'static>) -> io::Result<()> {
        let sent = packet.bytes.len();
        self.socket
            .write(Message::binary(packet.bytes))
            .map_err(socket_error)?;
        self.pending_totals.push((packet.kind, packet.raw, sent));
        Ok(())
    }

    /// Flushes all buffered WebSocket messages onto the underlying stream and commits their totals.
    pub(super) fn flush(&mut self) -> io::Result<()> {
        self.socket.flush().map_err(socket_error)?;
        self.commit_pending();
        Ok(())
    }

    /// What this link sent under one kind, in bytes: the envelopes before any codec, then the
    /// message bodies that carried them. A kind never sent is zero.
    #[cfg(test)]
    pub(super) fn totals(&self, kind: &str) -> (u128, u128) {
        self.totals.get(kind).copied().unwrap_or_default()
    }
}

/// A closed connection is `UnexpectedEof`, a failed read or write its I/O error, and any other
/// WebSocket fault (a breach of the protocol, a message over the socket's bounds) `InvalidData`.
pub(super) fn socket_error(error: Error) -> io::Error {
    match error {
        Error::Io(error) => error,
        Error::ConnectionClosed
        | Error::AlreadyClosed
        | Error::Protocol(ProtocolError::ResetWithoutClosingHandshake) => closed(),
        other => io::Error::new(io::ErrorKind::InvalidData, other),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    use crate::ws::tests::{frame, pair, theirs, wrapped};
    use crate::ws::{Frame, Limits, Wire};
    use host_door_client::ws::codec;
    use proptest::prelude::*;
    use std::num::NonZeroUsize;
    use tungstenite::protocol::Role;

    #[test]
    fn ws_server_count_raw_sent_by_frame_kind_public() {
        let (mut peer, mut wire) = pair(8192, 8192, &["zstd"]);
        assert_eq!(wire.peer(), ["zstd"]);
        let mut totals = BTreeMap::<String, (u128, u128)>::new();
        for expected in [
            frame("rpc.chunk", 7, 0, None, &[0; 512]),
            frame("rpc.chunk", 7, 1, Some(true), &[0; 4096]),
            frame("rpc.response", 7, 0, Some(true), &[0; 4096]),
            frame("ping", 8, 0, None, &[]),
        ] {
            let raw = theirs(&expected).encode().unwrap();
            wire.send(&expected).unwrap();
            let Message::Binary(body) = peer.read().unwrap() else {
                panic!("expected binary")
            };
            if raw.len() < 1024 {
                assert_eq!(body[..], raw[..]);
            } else {
                assert!(body.len() < raw.len());
                let compressed = wrapped(&body).unwrap();
                assert_eq!(zstd::decode_all(&compressed[..]).unwrap(), raw);
            }
            let decoded = codec::decode(&body, &codec::decoders(), raw.len()).unwrap();
            assert_eq!(decoded, theirs(&expected));
            let counts = totals.entry(expected.kind.clone()).or_default();
            counts.0 += raw.len() as u128;
            counts.1 += body.len() as u128;
            assert_eq!(wire.tx.totals(&expected.kind), *counts);
        }
        assert_eq!(wire.tx.totals("zstd"), (0, 0));
    }

    proptest! {
        // The stream takes `room` bytes and then fails, so an envelope can go out in part. What
        // counts is what the peer can read whole, each envelope under its own kind. The peer reads
        // zstd, so this end wraps the longer ones.
        #[test]
        fn a_kind_counts_exactly_the_envelopes_that_went_out_whole(
            room in 0..400usize,
            envelopes in prop::collection::vec(
                (prop::sample::select(vec!["event", "ping"]), 0..128usize),
                0..8,
            ),
        ) {
            let stream = io::Cursor::new(vec![0u8; room].into_boxed_slice());
            let limits = Limits {
                decoded: Some(1024),
                threshold: 0,
                chunk: NonZeroUsize::MIN,
            };
            let socket = WebSocket::from_raw_socket(stream, Role::Server, None);
            let mut wire = Wire::new(socket, limits, codec::decoders());
            for (kind, size) in envelopes {
                let kind = kind.to_owned();
                let payload = vec![0; size];
                // A failed send is one of the cases: the peer's side below tells which failed.
                let _ = wire.send(&Frame { kind, payload, ..Frame::default() });
            }

            let stream = wire.tx.socket.get_ref();
            let out = stream.get_ref()[..stream.position() as usize].to_vec();
            let mut peer = WebSocket::from_raw_socket(io::Cursor::new(out), Role::Client, None);
            let mut whole = BTreeMap::<String, (u128, u128)>::new();
            while let Ok(message) = peer.read() {
                let body = message.into_data();
                let frame =
                    codec::decode(&body, &codec::decoders(), limits.decoded.unwrap()).unwrap();
                let plain = frame.encode().unwrap();
                let (raw, sent) = whole.entry(frame.kind).or_default();
                *raw += plain.len() as u128;
                *sent += body.len() as u128;
            }
            for kind in ["event", "ping"] {
                let expected = whole.get(kind).copied().unwrap_or_default();
                prop_assert_eq!(wire.tx.totals(kind), expected);
            }
        }
    }
}
