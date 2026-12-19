//! The pump: calls in, answers out, on one connection.

use super::{Frame, Wire};
use std::io::{self, Read, Write};

impl<S: Read + Write> Wire<S> {
    /// Serves calls until the peer closes the connection. The route is the caller's table: it
    /// takes each call and gives the bytes of its answer, which go back under the call's id.
    /// Envelopes that are not calls never reach it.
    pub fn pump(&mut self, mut route: impl FnMut(&Frame) -> io::Result<Vec<u8>>) -> io::Result<()> {
        while let Some(call) = self.next_rpc()? {
            let answer = route(&call)?;
            self.reply(call.id, &answer)?;
        }
        Ok(())
    }
}
