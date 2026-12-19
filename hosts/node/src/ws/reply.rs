//! The answer to a call, in parts of at most the connection's chunk size.

use super::{Frame, Wire};
use std::io::{self, Read, Write};

/// The kind of an answer, as `host_door_client::ws` waits for it.
const RESPONSE: &str = "rpc.response";

impl<S: Read + Write> Wire<S> {
    /// Answers the call `id` with `bytes`, in parts numbered from 0 in `seq`, each marked in
    /// `last` and only the final one `true`. An empty answer is one empty part.
    pub(super) fn reply(&mut self, id: u64, bytes: &[u8]) -> io::Result<()> {
        let mut parts = bytes.chunks(self.limits.chunk.get()).peekable();
        let mut seq = 0;
        loop {
            let part = parts.next().unwrap_or_default();
            let last = parts.peek().is_none();
            self.send(&Frame {
                kind: RESPONSE.to_owned(),
                id,
                seq,
                last: Some(last),
                payload: part.to_vec(),
            })?;
            if last {
                return Ok(());
            }
            seq += 1;
        }
    }
}
