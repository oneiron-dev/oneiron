//! The answer to a call, in parts of at most the connection's chunk size.

use super::Wire;
use std::io::{self, Read, Write};

/// The kind of an answer, as `host_door_client::ws` waits for it.
const RESPONSE: &str = "rpc.response";

/// The kind of a batched call answer (`rpc.batch` -> `rpc.batch.response`).
const BATCH_RESPONSE: &str = "rpc.batch.response";

/// The kind of a subscription push answer, as `host_door_client::ws` waits for it.
const SUB_DATA: &str = "sub.data";

/// The kind of a coalesced multi-subscription push batch frame.
const SUB_BATCH: &str = "sub.batch";

impl<S: Read + Write> Wire<S> {
    /// Answers the call `id` with `bytes`, in parts numbered from 0 in `seq`, each marked in
    /// `last` and only the final one `true`. An empty answer is one empty part. Flushes once
    /// after all parts are queued.
    pub(super) fn reply(&mut self, id: u64, bytes: &[u8]) -> io::Result<()> {
        self.reply_buffered(id, bytes)?;
        self.tx.flush()
    }

    /// Queues all parts of an `rpc.response` without flushing so a pump draining multiple ready
    /// outbound items can coalesce them into a single flush.
    pub(super) fn reply_buffered(&mut self, id: u64, bytes: &[u8]) -> io::Result<()> {
        self.send_parts_buffered(RESPONSE, id, bytes)
    }

    /// Answers an `rpc.batch` call `id` with `bytes` as chunked `rpc.batch.response` parts.
    pub(super) fn reply_batch_buffered(&mut self, id: u64, bytes: &[u8]) -> io::Result<()> {
        self.send_parts_buffered(BATCH_RESPONSE, id, bytes)
    }

    /// Queues all parts of a `sub.data` answer without flushing.
    pub(super) fn send_sub_data_buffered(&mut self, id: u64, bytes: &[u8]) -> io::Result<()> {
        self.send_parts_buffered(SUB_DATA, id, bytes)
    }

    /// Queues all parts of a coalesced `sub.batch` without flushing.
    pub(super) fn send_sub_batch_buffered(&mut self, id: u64, bytes: &[u8]) -> io::Result<()> {
        self.send_parts_buffered(SUB_BATCH, id, bytes)
    }

    fn send_parts_buffered(&mut self, kind: &'static str, id: u64, bytes: &[u8]) -> io::Result<()> {
        let mut parts = bytes.chunks(self.limits.chunk.get()).peekable();
        let mut seq = 0;
        loop {
            let part = parts.next().unwrap_or_default();
            let last = parts.peek().is_none();
            let packet = self.prepare_parts(kind, id, seq, Some(last), part)?;
            self.tx.write_buffered(packet)?;
            if last {
                return Ok(());
            }
            seq += 1;
        }
    }
}

#[cfg(all(test, unix))]
mod tests {

    use crate::ws::tests::{pair, receive};
    use proptest::prelude::*;
    use std::thread;

    /// Sends the answers over one socket pair and reads at the peer exactly the parts each is due:
    /// an ending too many or too few runs into the id of the next answer.
    fn check_replies(chunk: usize, answers: &[(u64, &[u8])]) {
        let (mut peer, mut wire) = pair(4096, chunk, &[]);
        thread::scope(|scope| {
            scope.spawn(move || {
                for &(id, bytes) in answers {
                    wire.reply(id, bytes).unwrap();
                }
            });

            for &(id, expected) in answers {
                let mut received = Vec::new();
                let count = expected.len().div_ceil(chunk).max(1);
                for seq in 0..count {
                    let frame = receive(&mut peer);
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
