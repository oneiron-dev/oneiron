//! The answer to a call, in parts of at most the connection's chunk size.

use super::{Frame, Wire};
use std::io::{self, Read, Write};

/// The kind of an answer, as `host_door_client::ws` waits for it.
const RESPONSE: &str = "rpc.response";

/// The kind of a subscription push answer, as `host_door_client::ws` waits for it.
const SUB_DATA: &str = "sub.data";

impl Frame {
    /// Part `seq` of an envelope of `kind` for `id`.
    pub(super) fn part(kind: &str, id: u64, seq: u64, last: bool, bytes: &[u8]) -> Self {
        Self {
            kind: kind.to_owned(),
            id,
            seq,
            last: Some(last),
            payload: bytes.to_vec(),
        }
    }
}

impl<S: Read + Write> Wire<S> {
    /// Answers the call `id` with `bytes`, in parts numbered from 0 in `seq`, each marked in
    /// `last` and only the final one `true`. An empty answer is one empty part.
    pub(super) fn reply(&mut self, id: u64, bytes: &[u8]) -> io::Result<()> {
        self.send_parts(RESPONSE, id, bytes)
    }

    /// Sends one whole answer for subscription `id` as chunked `sub.data` parts starting at
    /// `seq = 0`, with `last: true` on the final part.
    pub(super) fn send_sub_data(&mut self, id: u64, bytes: &[u8]) -> io::Result<()> {
        self.send_parts(SUB_DATA, id, bytes)
    }

    fn send_parts(&mut self, kind: &str, id: u64, bytes: &[u8]) -> io::Result<()> {
        let mut parts = bytes.chunks(self.limits.chunk.get()).peekable();
        let mut seq = 0;
        loop {
            let part = parts.next().unwrap_or_default();
            let last = parts.peek().is_none();
            self.send(&Frame::part(kind, id, seq, last, part))?;
            if last {
                return Ok(());
            }
            seq += 1;
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::ws::{Limits, Wire};
    use host_door_client::ws::Frame as ClientFrame;
    use proptest::prelude::*;
    use std::num::NonZeroUsize;
    use std::os::unix::net::UnixStream;
    use std::thread;
    use tungstenite::protocol::Role;
    use tungstenite::{Message, WebSocket};

    /// Sends the answers over one socket pair and reads at the peer exactly the parts each is due:
    /// an ending too many or too few runs into the id of the next answer.
    fn check_replies(chunk: usize, answers: &[(u64, &[u8])]) {
        let limits = Limits {
            decoded: Some(4096),
            threshold: 1024,
            chunk: NonZeroUsize::new(chunk).unwrap(),
        };
        let (server, client) = UnixStream::pair().unwrap();
        thread::scope(|scope| {
            scope.spawn(move || {
                let socket = WebSocket::from_raw_socket(server, Role::Server, None);
                let mut wire = Wire::new(socket, limits, Vec::new());
                for &(id, bytes) in answers {
                    wire.reply(id, bytes).unwrap();
                }
            });

            let mut peer = WebSocket::from_raw_socket(client, Role::Client, None);
            for &(id, expected) in answers {
                let mut received = Vec::new();
                let count = expected.len().div_ceil(chunk).max(1);
                for seq in 0..count {
                    let Message::Binary(raw) = peer.read().unwrap() else {
                        panic!("expected a binary response");
                    };
                    let frame = ClientFrame::decode(&raw).unwrap();
                    assert_eq!(frame.kind, "rpc.response");
                    assert_eq!(frame.id, id);
                    assert_eq!(frame.seq, seq as u64);
                    assert_eq!(frame.last, Some(seq + 1 == count));
                    assert_eq!(
                        frame.payload.len(),
                        chunk.min(expected.len() - received.len())
                    );
                    received.extend(frame.payload);
                }
                assert_eq!(received, expected);
            }
        });
    }

    #[test]
    fn ws_server_finish_chunked_and_empty_rpc_public() {
        let bytes: Vec<_> = (0..=u16::MAX).flat_map(u16::to_be_bytes).collect();
        // An exact multiple, a short tail and an empty answer. The next id fences each one.
        check_replies(
            512,
            &[(u64::MAX, &bytes), (0, &bytes[..513]), (1, b""), (2, b"!")],
        );
    }

    proptest! {
        #[test]
        fn replies_reassemble_once_for_any_payload_budget(
            id in any::<u64>(),
            chunk in 1usize..=512,
            bytes in proptest::collection::vec(any::<u8>(), 0..=1024),
        ) {
            check_replies(chunk, &[(id, &bytes), (!id, b"!")]);
        }
    }
}
