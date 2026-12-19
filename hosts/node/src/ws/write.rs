//! The one writer of the socket.

use super::closed;
use super::encode::Prepared;
use std::io::{self, Read, Write};
use tungstenite::error::ProtocolError;
use tungstenite::{Error, Message, WebSocket};

pub(super) struct Tx<S> {
    pub(super) socket: WebSocket<S>,
}

impl<S: Read + Write> Tx<S> {
    pub(super) fn new(socket: WebSocket<S>) -> Self {
        Self { socket }
    }

    /// Sends one prepared envelope as one binary message and flushes it.
    pub(super) fn write(&mut self, packet: Prepared) -> io::Result<()> {
        let message = Message::binary(packet.into_bytes());
        self.socket.send(message).map_err(socket_error)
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
