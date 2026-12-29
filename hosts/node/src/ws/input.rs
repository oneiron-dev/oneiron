//! What the peer sends: envelopes, and among them the calls. A ping is answered here, beside them.

use super::write::socket_error;
use super::{Frame, Wire, closed, invalid};
use std::io::{self, Read, Write};
use tungstenite::protocol::CloseFrame;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Error, Message};

/// The kind of a call, as `host_door_client::ws` sends it.
const REQUEST: &str = "rpc.request";

/// The kind of a batched call (+ optional inline subscriptions) request.
const REQUEST_BATCH: &str = "rpc.batch";

/// The kind of a subscription open request.
const SUB_OPEN: &str = "sub.open";

/// The kind of a batched subscription open request.
const SUB_OPEN_BATCH: &str = "sub.open_batch";

/// The kind of a subscription close request.
const SUB_CLOSE: &str = "sub.close";

/// The kind of a batched subscription close request.
const SUB_CLOSE_BATCH: &str = "sub.close_batch";

/// The kind of an explicit subscription flush barrier request.
const SUB_FLUSH: &str = "sub.flush";

/// The kind of the app's own ping, and of its answer: the same envelope sent back.
const PING: &str = "ping";

/// One application envelope the door's multiplexed pump handles.
pub(super) enum DoorFrame {
    Rpc(Frame),
    RpcBatch(Frame),
    SubOpen(Frame),
    SubOpenBatch(Frame),
    SubClose(Frame),
    SubCloseBatch(Frame),
    SubFlush,
    Ping(Frame),
}

/// Fixed scratch read buffer size: never scaled by any length the peer names.
const READ_CHUNK: usize = 16 * 1024;

/// Maximum RFC 6455 control frame payload length (section 5.5).
const MAX_CONTROL_PAYLOAD: u64 = 125;

/// Incremental RFC 6455 server-side frame reader.
///
/// Never reserves memory by a frame length the peer names: payload bytes are copied in fixed
/// [`READ_CHUNK`] pieces as they actually arrive on the wire.
pub(super) struct Rx {
    buf: Vec<u8>,
    pos: usize,
    filled: usize,
    frame: FrameState,
    message: Option<Vec<u8>>,
    control: Vec<u8>,
    pub(super) closing: bool,
    refused: bool,
}

#[derive(Clone, Copy)]
struct ReadLimits {
    decoded: Option<usize>,
    frame: Option<usize>,
    message: Option<usize>,
}

enum FrameState {
    Header { bytes: [u8; 14], len: usize },
    Payload(ActiveFrame),
}

#[derive(Clone, Copy)]
enum FrameKind {
    Binary,
    Continue,
    Close,
    Ping,
    Pong,
}

struct ParsedHeader {
    kind: FrameKind,
    fin: bool,
    mask: Option<[u8; 4]>,
    payload_len: u64,
}

struct ActiveFrame {
    kind: FrameKind,
    fin: bool,
    mask: Option<[u8; 4]>,
    mask_offset: usize,
    remaining: u64,
}

enum Incoming {
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Close(Option<CloseFrame>),
}

impl Rx {
    pub(super) fn new() -> Self {
        Self::with_buffered(Vec::new())
    }

    pub(super) fn with_buffered(pre_buffered: Vec<u8>) -> Self {
        let filled = pre_buffered.len();
        Self {
            buf: pre_buffered,
            pos: 0,
            filled,
            frame: FrameState::Header {
                bytes: [0; 14],
                len: 0,
            },
            message: None,
            control: Vec::new(),
            closing: false,
            refused: false,
        }
    }

    pub(super) fn into_buffered(self) -> Vec<u8> {
        self.buf[self.pos..self.filled].to_vec()
    }

    fn reset_buf(&mut self) {
        self.pos = 0;
        self.filled = 0;
        if self.buf.len() == READ_CHUNK {
            return;
        }
        if self.buf.capacity() > READ_CHUNK {
            self.buf = vec![0; READ_CHUNK];
        } else {
            self.buf.resize(READ_CHUNK, 0);
        }
    }

    fn fill(&mut self, stream: &mut impl Read) -> io::Result<()> {
        debug_assert_eq!(self.pos, self.filled);
        self.reset_buf();
        loop {
            match stream.read(&mut self.buf) {
                Ok(0) => return Err(closed()),
                Ok(n) => {
                    self.filled = n;
                    return Ok(());
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
    }

    fn fill_header(&mut self, stream: &mut impl Read, need: usize) -> io::Result<()> {
        loop {
            let have = match &self.frame {
                FrameState::Header { len, .. } => *len,
                FrameState::Payload(_) => unreachable!(),
            };
            if have >= need {
                return Ok(());
            }
            if self.pos == self.filled {
                self.fill(stream)?;
            }
            let take = (need - have).min(self.filled - self.pos);
            if let FrameState::Header { bytes, len } = &mut self.frame {
                bytes[*len..*len + take].copy_from_slice(&self.buf[self.pos..self.pos + take]);
                *len += take;
            }
            self.pos += take;
        }
    }

    fn read_header(
        &mut self,
        stream: &mut impl Read,
        limits: ReadLimits,
        accept_unmasked: bool,
    ) -> io::Result<()> {
        self.fill_header(stream, 2)?;
        let need = match &self.frame {
            FrameState::Header { bytes, .. } => header_size(bytes[1]),
            FrameState::Payload(_) => unreachable!(),
        };
        self.fill_header(stream, need)?;
        let bytes = match &self.frame {
            FrameState::Header { bytes, .. } => *bytes,
            FrameState::Payload(_) => unreachable!(),
        };
        let parsed = parse_header(bytes, accept_unmasked)?;
        let active = self.start_frame(parsed, limits)?;
        self.frame = FrameState::Payload(active);
        Ok(())
    }

    fn start_frame(&mut self, header: ParsedHeader, limits: ReadLimits) -> io::Result<ActiveFrame> {
        match header.kind {
            FrameKind::Close | FrameKind::Ping | FrameKind::Pong => {
                if !header.fin {
                    return Err(invalid("fragmented WebSocket control frame"));
                }
                if header.payload_len > MAX_CONTROL_PAYLOAD {
                    return Err(invalid("WebSocket control frame too large"));
                }
                self.control.clear();
            }
            FrameKind::Binary | FrameKind::Continue => {
                self.start_data_frame(header.kind, header.payload_len, limits)?;
            }
        }
        Ok(ActiveFrame {
            kind: header.kind,
            fin: header.fin,
            mask: header.mask,
            mask_offset: 0,
            remaining: header.payload_len,
        })
    }

    fn start_data_frame(
        &mut self,
        kind: FrameKind,
        payload_len: u64,
        limits: ReadLimits,
    ) -> io::Result<()> {
        match (kind, self.message.is_some()) {
            (FrameKind::Binary, true) => {
                return Err(invalid("expected WebSocket continuation frame"));
            }
            (FrameKind::Continue, false) => {
                return Err(invalid("unexpected WebSocket continuation frame"));
            }
            _ => {}
        }
        let already = self.message.as_ref().map_or(0, Vec::len) as u64;
        if exceeds(already, payload_len, limits.decoded) {
            return Err(invalid("app envelope over the decoded limit"));
        }
        if limits.frame.is_some_and(|limit| payload_len > limit as u64) {
            return Err(invalid("WebSocket frame over socket bound"));
        }
        if exceeds(already, payload_len, limits.message) {
            return Err(invalid("WebSocket message over socket bound"));
        }
        if matches!(kind, FrameKind::Binary) {
            self.message = Some(Vec::new());
        }
        Ok(())
    }

    fn read_payload(&mut self, stream: &mut impl Read) -> io::Result<Option<Incoming>> {
        let remaining = match &self.frame {
            FrameState::Payload(active) => active.remaining,
            FrameState::Header { .. } => unreachable!(),
        };
        if remaining == 0 {
            let empty_header = FrameState::Header {
                bytes: [0; 14],
                len: 0,
            };
            let FrameState::Payload(active) = std::mem::replace(&mut self.frame, empty_header)
            else {
                unreachable!()
            };
            return self.finish_frame(active);
        }
        if self.pos == self.filled {
            self.fill(stream)?;
        }
        self.copy_payload_chunk();
        Ok(None)
    }

    fn copy_payload_chunk(&mut self) {
        let avail = self.filled - self.pos;
        let FrameState::Payload(active) = &mut self.frame else {
            unreachable!()
        };
        let take = active.remaining.min(avail as u64) as usize;
        let target = match active.kind {
            FrameKind::Binary | FrameKind::Continue => {
                self.message.as_mut().expect("active binary message")
            }
            FrameKind::Close | FrameKind::Ping | FrameKind::Pong => &mut self.control,
        };
        let start = target.len();
        target.extend_from_slice(&self.buf[self.pos..self.pos + take]);
        if let Some(mask) = active.mask {
            unmask(&mut target[start..], mask, active.mask_offset);
            active.mask_offset = (active.mask_offset + take) & 3;
        }
        self.pos += take;
        active.remaining -= take as u64;
    }

    fn finish_frame(&mut self, active: ActiveFrame) -> io::Result<Option<Incoming>> {
        match active.kind {
            FrameKind::Binary | FrameKind::Continue => {
                if active.fin {
                    let bytes = self.message.take().expect("active binary message");
                    Ok(Some(Incoming::Binary(bytes)))
                } else {
                    Ok(None)
                }
            }
            FrameKind::Ping => Ok(Some(Incoming::Ping(std::mem::take(&mut self.control)))),
            FrameKind::Pong => {
                self.control.clear();
                Ok(None)
            }
            FrameKind::Close => {
                let data = std::mem::take(&mut self.control);
                Ok(Some(Incoming::Close(parse_close(&data)?)))
            }
        }
    }

    fn read_message(
        &mut self,
        stream: &mut impl Read,
        limits: ReadLimits,
        accept_unmasked: bool,
    ) -> io::Result<Incoming> {
        loop {
            match &self.frame {
                FrameState::Header { .. } => {
                    self.read_header(stream, limits, accept_unmasked)?;
                }
                FrameState::Payload(_) => {
                    if let Some(incoming) = self.read_payload(stream)? {
                        return Ok(incoming);
                    }
                }
            }
        }
    }
}

fn exceeds(already: u64, payload_len: u64, limit: Option<usize>) -> bool {
    let Some(limit) = limit else {
        return false;
    };
    let limit = limit as u64;
    payload_len > limit
        || already
            .checked_add(payload_len)
            .is_none_or(|total| total > limit)
}

fn header_size(second_byte: u8) -> usize {
    let ext = match second_byte & 0x7f {
        126 => 2,
        127 => 8,
        _ => 0,
    };
    let mask = if (second_byte & 0x80) != 0 { 4 } else { 0 };
    2 + ext + mask
}

fn parse_header(bytes: [u8; 14], accept_unmasked: bool) -> io::Result<ParsedHeader> {
    let b0 = bytes[0];
    let b1 = bytes[1];
    if (b0 & 0x70) != 0 {
        return Err(invalid("reserved WebSocket frame bits set"));
    }
    let masked = (b1 & 0x80) != 0;
    if !masked && !accept_unmasked {
        return Err(invalid("unmasked WebSocket frame from client"));
    }
    let (payload_len, mask_start) = parse_payload_len(bytes)?;
    let mask = masked.then(|| {
        [
            bytes[mask_start],
            bytes[mask_start + 1],
            bytes[mask_start + 2],
            bytes[mask_start + 3],
        ]
    });
    let kind = match b0 & 0x0f {
        0x0 => FrameKind::Continue,
        0x1 => return Err(invalid("expected a binary WebSocket message")),
        0x2 => FrameKind::Binary,
        0x8 => FrameKind::Close,
        0x9 => FrameKind::Ping,
        0xa => FrameKind::Pong,
        _ => return Err(invalid("unknown WebSocket opcode")),
    };
    Ok(ParsedHeader {
        kind,
        fin: (b0 & 0x80) != 0,
        mask,
        payload_len,
    })
}

fn parse_payload_len(bytes: [u8; 14]) -> io::Result<(u64, usize)> {
    match bytes[1] & 0x7f {
        len @ 0..=125 => Ok((u64::from(len), 2)),
        126 => Ok((u64::from(u16::from_be_bytes([bytes[2], bytes[3]])), 4)),
        127 => {
            let raw = u64::from_be_bytes(bytes[2..10].try_into().unwrap());
            if (raw >> 63) != 0 {
                return Err(invalid("WebSocket frame length has high bit set"));
            }
            Ok((raw, 10))
        }
        _ => unreachable!(),
    }
}

fn unmask(bytes: &mut [u8], mask: [u8; 4], offset: usize) {
    let rotated = [
        mask[offset & 3],
        mask[(offset + 1) & 3],
        mask[(offset + 2) & 3],
        mask[(offset + 3) & 3],
    ];
    let key = u32::from_ne_bytes(rotated);
    let mut chunks = bytes.chunks_exact_mut(4);
    for chunk in &mut chunks {
        let word = u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) ^ key;
        chunk.copy_from_slice(&word.to_ne_bytes());
    }
    for (i, byte) in chunks.into_remainder().iter_mut().enumerate() {
        *byte ^= rotated[i];
    }
}

fn parse_close(data: &[u8]) -> io::Result<Option<CloseFrame>> {
    match data.len() {
        0 => Ok(None),
        1 => Err(invalid("invalid WebSocket close frame")),
        _ => {
            let code = CloseCode::from(u16::from_be_bytes([data[0], data[1]]));
            let reason = std::str::from_utf8(&data[2..])
                .map_err(|_| invalid("WebSocket close reason not UTF-8"))?;
            if code.is_allowed() {
                Ok(Some(CloseFrame {
                    code,
                    reason: reason.to_owned().into(),
                }))
            } else {
                Ok(Some(CloseFrame {
                    code: CloseCode::Protocol,
                    reason: "Protocol violation".into(),
                }))
            }
        }
    }
}

impl<S: Read + Write> Wire<S> {
    /// The next call, or `None` once the peer closed the connection. A ping only asks whether this
    /// end is alive: it goes back as it came and is never handed up, whatever call its id names. An
    /// envelope of any other kind is passed over.
    pub(super) fn next_rpc(&mut self) -> io::Result<Option<Frame>> {
        while let Some(frame) = self.next_frame()? {
            match frame.kind.as_str() {
                REQUEST => return Ok(Some(frame)),
                PING => self.send(&frame)?,
                _ => {}
            }
        }
        Ok(None)
    }

    /// The next door envelope (`rpc.request`, `rpc.batch`, `sub.open`, `sub.open_batch`,
    /// `sub.close`, `sub.close_batch`, `sub.flush`, or `ping`), or `None` once the peer closed
    /// the connection. Returning `Ping` lets the non-blocking pump restore blocking writes before
    /// echoing the ping back.
    pub(super) fn next_door_frame(&mut self) -> io::Result<Option<DoorFrame>> {
        while let Some(frame) = self.next_frame()? {
            match frame.kind.as_str() {
                REQUEST => return Ok(Some(DoorFrame::Rpc(frame))),
                REQUEST_BATCH => return Ok(Some(DoorFrame::RpcBatch(frame))),
                SUB_OPEN => return Ok(Some(DoorFrame::SubOpen(frame))),
                SUB_OPEN_BATCH => return Ok(Some(DoorFrame::SubOpenBatch(frame))),
                SUB_CLOSE => return Ok(Some(DoorFrame::SubClose(frame))),
                SUB_CLOSE_BATCH => return Ok(Some(DoorFrame::SubCloseBatch(frame))),
                SUB_FLUSH => return Ok(Some(DoorFrame::SubFlush)),
                PING => return Ok(Some(DoorFrame::Ping(frame))),
                _ => {}
            }
        }
        Ok(None)
    }

    /// The next envelope, or `None` once the peer closed the connection. Whatever else the peer
    /// sends is `InvalidData` and closes the connection: nothing behind it is read.
    pub(super) fn next_frame(&mut self) -> io::Result<Option<Frame>> {
        if self.rx.closing {
            return Ok(None);
        }
        let socket = &self.tx.socket;
        // Closed by this end: tungstenite would still read what the peer sent before it knew.
        if self.rx.refused || (socket.can_read() && !socket.can_write()) {
            return Err(closed());
        }
        self.read_frame().map_err(|error| self.refuse(error))
    }

    fn read_frame(&mut self) -> io::Result<Option<Frame>> {
        let config = self.tx.socket.get_config();
        let accept_unmasked = config.accept_unmasked_frames;
        let limits = ReadLimits {
            decoded: self.limits.decoded,
            frame: config.max_frame_size,
            message: config.max_message_size,
        };
        loop {
            let message =
                self.rx
                    .read_message(self.tx.socket.get_mut(), limits, accept_unmasked)?;
            match message {
                Incoming::Binary(bytes) => return self.decode(&bytes).map(Some),
                Incoming::Ping(data) => self.reply_pong(data)?,
                Incoming::Close(close) => return self.reply_close(close),
            }
        }
    }

    /// Closes the connection with a protocol error (1002) when `error` is the peer's fault, that
    /// is `InvalidData`, and gives `error` back.
    fn refuse(&mut self, error: io::Error) -> io::Error {
        if error.kind() == io::ErrorKind::InvalidData {
            self.rx.refused = true;
            let close = CloseFrame {
                code: CloseCode::Protocol,
                reason: "".into(),
            };
            // Sent and flushed. A peer already gone cannot be told, and `error` stands as it is.
            let _ = self.tx.socket.send(Message::Close(Some(close)));
        }
        error
    }

    fn reply_pong(&mut self, data: Vec<u8>) -> io::Result<()> {
        match self.tx.socket.write(Message::Pong(data.into())) {
            Ok(()) => {}
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(socket_error(error)),
        }
        match self.tx.socket.flush() {
            Ok(()) => Ok(()),
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(error) => Err(socket_error(error)),
        }
    }

    fn reply_close(&mut self, close: Option<CloseFrame>) -> io::Result<Option<Frame>> {
        self.rx.closing = true;
        match self.tx.socket.close(close) {
            Ok(()) | Err(Error::ConnectionClosed | Error::AlreadyClosed) => Ok(None),
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Err(error),
            // A peer that closed and left at once is there no more to take the reply.
            Err(Error::Io(error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(socket_error(error)),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::ws::Limits;
    use host_door_client::ws::{Frame as ClientFrame, rpc::Inbox};
    use proptest::collection::vec;
    use proptest::prelude::*;
    use std::num::NonZeroUsize;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;
    use tungstenite::WebSocket;
    use tungstenite::protocol::Role;

    type Peer = WebSocket<UnixStream>;

    /// One real Linux socket pair, admitted at both ends. A read that finds nothing is `WouldBlock`
    /// at the server's end, so one thread holds a call open and still serves what comes after it.
    fn pair() -> (Peer, Wire<UnixStream>) {
        let (client, server) = UnixStream::pair().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        server.set_nonblocking(true).unwrap();
        let limits = Limits {
            decoded: Some(1024),
            threshold: 1024,
            chunk: NonZeroUsize::new(64).unwrap(),
        };
        let server = WebSocket::from_raw_socket(server, Role::Server, None);
        let client = WebSocket::from_raw_socket(client, Role::Client, None);
        (client, Wire::new(server, limits, Vec::new()))
    }

    /// The envelope as the door client holds it: the peer writes and reads with its codec.
    fn theirs(frame: &Frame) -> ClientFrame {
        ClientFrame {
            kind: frame.kind.clone(),
            id: frame.id,
            seq: frame.seq,
            last: frame.last,
            payload: frame.payload.clone(),
        }
    }

    fn send(client: &mut Peer, frame: &Frame) {
        let bytes = theirs(frame).encode().unwrap();
        client.send(Message::binary(bytes)).unwrap();
    }

    /// The next envelope the client reads, or `None` once the server answered its close.
    fn read(client: &mut Peer) -> Option<ClientFrame> {
        match client.read().unwrap() {
            Message::Binary(bytes) => Some(ClientFrame::decode(&bytes).unwrap()),
            Message::Close(_) => None,
            other => panic!("expected an app envelope, got {other:?}"),
        }
    }

    /// Hands the stand-in Gate every call that has arrived, until nothing is left to read.
    fn serve(wire: &mut Wire<UnixStream>, gate: &mut Vec<Frame>) {
        loop {
            match wire.next_rpc() {
                Ok(Some(call)) => gate.push(call),
                Ok(None) => return,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return,
                Err(error) => panic!("{error}"),
            }
        }
    }

    #[test]
    fn ws_server_ping_never_enters_the_gate_public() {
        let (mut client, mut wire) = pair();
        let mut waiting = Inbox::default();
        waiting.begin(7).unwrap();
        let call = Frame {
            kind: "rpc.request".into(),
            id: 7,
            payload: b"slow".to_vec(),
            ..Frame::default()
        };
        send(&mut client, &call);
        // The Gate takes the call, and its answer is held back.
        let mut gate = Vec::new();
        serve(&mut wire, &mut gate);
        assert_eq!(gate, [call.clone()]);

        // In all but its kind this ping is the final answer to the held call.
        let ping = Frame {
            kind: "ping".into(),
            id: 7,
            seq: 0,
            last: Some(true),
            payload: vec![0x00, 0xff, 0x0a, 0x80],
        };
        send(&mut client, &ping);
        serve(&mut wire, &mut gate);
        let echo = read(&mut client).unwrap();
        assert_eq!(echo, theirs(&ping));
        assert_eq!(waiting.accept(echo).unwrap(), None);

        // Only the call's own answer completes it, and the Gate was called once in all.
        wire.reply(7, b"late").unwrap();
        let answer = read(&mut client).unwrap();
        assert_eq!(waiting.accept(answer).unwrap(), Some((7, b"late".to_vec())));
        assert_eq!(gate, [call]);
    }

    /// Envelopes of the kinds a peer may send, and of a word that only resembles a ping.
    fn envelopes() -> impl Strategy<Value = Frame> {
        let kinds = ["rpc.request", "ping", "rpc.response", "event", "Ping"];
        (
            proptest::sample::select(kinds.to_vec()),
            any::<u64>(),
            any::<u64>(),
            any::<Option<bool>>(),
            vec(any::<u8>(), 0..48),
        )
            .prop_map(|(kind, id, seq, last, payload)| Frame {
                kind: kind.into(),
                id,
                seq,
                last,
                payload,
            })
    }

    proptest! {
        // In any order and under any ids: calls alone go up, pings alone come back, each as sent.
        #[test]
        fn calls_alone_go_up_and_pings_alone_come_back(sent in vec(envelopes(), 0..12)) {
            let (mut client, mut wire) = pair();
            for frame in &sent {
                send(&mut client, frame);
            }
            client.close(None).unwrap();
            let mut gate = Vec::new();
            serve(&mut wire, &mut gate);
            let echoes: Vec<ClientFrame> = std::iter::from_fn(|| read(&mut client)).collect();

            let of = |kind: &'static str| sent.iter().filter(move |frame| frame.kind == kind);
            let calls: Vec<Frame> = of("rpc.request").cloned().collect();
            let pings: Vec<ClientFrame> = of("ping").map(theirs).collect();
            prop_assert_eq!(gate, calls);
            prop_assert_eq!(echoes, pings);
        }
    }
}
