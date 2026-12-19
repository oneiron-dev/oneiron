//! What the peer sends: envelopes, and among them the calls.

use super::write::socket_error;
use super::{Frame, Wire, invalid};
use std::io::{self, Read, Write};
use tungstenite::{Error, Message};

/// The kind of a call, as `host_door_client::ws` sends it.
const REQUEST: &str = "rpc.request";

impl<S: Read + Write> Wire<S> {
    /// The next call, or `None` once the peer closed the connection. An envelope of another kind
    /// is not a call and is passed over.
    pub(super) fn next_rpc(&mut self) -> io::Result<Option<Frame>> {
        while let Some(frame) = self.next_frame()? {
            if frame.kind == REQUEST {
                return Ok(Some(frame));
            }
        }
        Ok(None)
    }

    /// The next envelope, or `None` once the peer closed the connection.
    pub(super) fn next_frame(&mut self) -> io::Result<Option<Frame>> {
        loop {
            match self.tx.socket.read() {
                Ok(Message::Binary(bytes)) => return self.decode(&bytes).map(Some),
                // tungstenite queued the pong, or the reply to a close: the next read sends it.
                Ok(Message::Ping(_) | Message::Pong(_) | Message::Close(_)) => {}
                Ok(Message::Text(_) | Message::Frame(_)) => {
                    return Err(invalid("expected a binary WebSocket message"));
                }
                Err(Error::ConnectionClosed) => return Ok(None),
                Err(error) => return Err(socket_error(error)),
            }
        }
    }
}
