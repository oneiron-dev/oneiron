// PORTED FROM crates/oneiron-agent-runtime/src/code_sandbox/firecracker/protocol.rs @ fc850abbb26
//! The bounded frames between the host and a guest of the small machine or the container: their bounds, their codec
//! and the start's check. The receiver that turns the guest's frames into proposals is `proposal_receiver`. Values
//! in, values out: the caller reads and writes the stream.

use serde::{Deserialize, Serialize};

/// The streaming snapshot wire. Host and guest must match exactly.
pub const GUEST_PROTOCOL_VERSION: u32 = 3;
/// One frame, either way: a 4-byte big-endian length, then this many bytes of JSON at most.
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// One chunk of a streamed file or output. Its JSON byte array (at most four bytes a byte) fits one frame.
pub const MAX_CHUNK_BYTES: usize = 1024 * 1024;
/// The guest's compiled component (the interpreter), whole.
pub const MAX_COMPONENT_BYTES: usize = 64 * 1024 * 1024;
/// The component travels in frames of this many bytes.
pub const COMPONENT_FRAME_BYTES: usize = 256 * 1024;

/// A frame the guest sends.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum GuestFrame {
    Hello {
        version: u32,
    },
    CredentialRead {
        handle: String,
        operation: String,
        scheme: String,
        host: String,
    },
    /// A proposed file streams in: its path, then its chunks, then its end. One file is open at a time.
    WriteOpen {
        path: String,
    },
    WriteChunk {
        bytes: Vec<u8>,
    },
    WriteClose,
    Delete {
        path: String,
    },
    Rename {
        from: String,
        to: String,
    },
    OutputText {
        target: String,
        start: bool,
        frame: String,
    },
    OutputBytes {
        path: String,
        frame: Vec<u8>,
    },
    StoreBytes {
        start: bool,
        frame: Vec<u8>,
    },
    StepResult {
        result_json: String,
    },
    /// The program's own error in place of a step result (FIX 9209). Only a nonzero `finish` may follow it.
    StepError {
        message: String,
    },
    Finish {
        status: i32,
    },
}

/// A frame the host sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostFrame<'a> {
    Start {
        version: u32,
        vm_id: &'a str,
        tier: &'a str,
        pids: u32,
        component_bytes: usize,
        source: &'a str,
    },
    Component {
        offset: usize,
        bytes: &'a [u8],
    },
    FileOpen {
        path: &'a str,
        len: u64,
    },
    FileChunk {
        bytes: &'a [u8],
    },
    FileClose,
    Ready,
    Receipt {
        accepted: bool,
    },
    Failure {
        code: &'a str,
        detail: &'a str,
    },
}

/// The length a frame's 4-byte header announces.
///
/// # Errors
/// `guest frame size refused` for an empty frame or one past [`MAX_FRAME_BYTES`].
pub fn guest_frame_length(header: [u8; 4]) -> Result<usize, &'static str> {
    let len =
        usize::try_from(u32::from_be_bytes(header)).map_err(|_| "guest frame size refused")?;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err("guest frame size refused");
    }
    Ok(len)
}

/// Reads one guest frame's JSON (the bytes after its header).
///
/// # Errors
/// `guest frame size refused` past the bound; `invalid guest frame` for bytes that are no known frame.
pub fn decode_guest_frame(body: &[u8]) -> Result<GuestFrame, &'static str> {
    if body.is_empty() || body.len() > MAX_FRAME_BYTES {
        return Err("guest frame size refused");
    }
    serde_json::from_slice(body).map_err(|_| "invalid guest frame")
}

/// One host frame, header included, ready to write.
///
/// # Errors
/// `host frame encoding failed`; `host frame size refused` past [`MAX_FRAME_BYTES`].
pub fn encode_host_frame(frame: &HostFrame<'_>) -> Result<Vec<u8>, &'static str> {
    let json = serde_json::to_vec(frame).map_err(|_| "host frame encoding failed")?;
    if json.len() > MAX_FRAME_BYTES {
        return Err("host frame size refused");
    }
    let len = u32::try_from(json.len()).map_err(|_| "host frame length overflow")?;
    let mut bytes = Vec::with_capacity(4 + json.len());
    bytes.extend_from_slice(&len.to_be_bytes());
    bytes.extend_from_slice(&json);
    Ok(bytes)
}

/// The checks before the exchange starts, in the old order: the component's size, then the guest's hello.
///
/// # Errors
/// `guest component size refused`; `guest protocol version mismatch` for any first frame but this version's hello.
pub fn check_guest_start(component: &[u8], hello: &GuestFrame) -> Result<(), &'static str> {
    if component.is_empty() || component.len() > MAX_COMPONENT_BYTES {
        return Err("guest component size refused");
    }
    if !matches!(hello, GuestFrame::Hello { version } if *version == GUEST_PROTOCOL_VERSION) {
        return Err("guest protocol version mismatch");
    }
    Ok(())
}

/// The component's frames, in order, each with its offset.
pub fn component_frames(component: &[u8]) -> impl Iterator<Item = HostFrame<'_>> {
    component
        .chunks(COMPONENT_FRAME_BYTES)
        .enumerate()
        .map(|(index, bytes)| HostFrame::Component {
            offset: index * COMPONENT_FRAME_BYTES,
            bytes,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(json: &str) -> GuestFrame {
        decode_guest_frame(json.as_bytes()).unwrap()
    }

    #[test]
    fn a_frame_header_of_zero_or_past_the_bound_is_refused() {
        assert_eq!(
            guest_frame_length(0u32.to_be_bytes()),
            Err("guest frame size refused")
        );
        let past = u32::try_from(MAX_FRAME_BYTES + 1).unwrap();
        assert_eq!(
            guest_frame_length(past.to_be_bytes()),
            Err("guest frame size refused")
        );
        let at = u32::try_from(MAX_FRAME_BYTES).unwrap();
        assert_eq!(guest_frame_length(at.to_be_bytes()), Ok(MAX_FRAME_BYTES));
    }

    #[test]
    fn a_frame_with_an_unknown_field_or_type_is_refused() {
        assert_eq!(
            frame(r#"{"type":"hello","version":3}"#),
            GuestFrame::Hello { version: 3 }
        );
        assert_eq!(
            decode_guest_frame(br#"{"type":"hello","version":3,"x":1}"#),
            Err("invalid guest frame")
        );
        assert_eq!(
            decode_guest_frame(br#"{"type":"mount_host"}"#),
            Err("invalid guest frame")
        );
    }

    #[test]
    fn a_host_frame_is_its_length_then_its_json() {
        let bytes = encode_host_frame(&HostFrame::Receipt { accepted: true }).unwrap();
        let json = br#"{"type":"receipt","accepted":true}"#;
        assert_eq!(
            &bytes[..4],
            &u32::try_from(json.len()).unwrap().to_be_bytes()
        );
        assert_eq!(&bytes[4..], json);
        let huge = vec![0u8; MAX_FRAME_BYTES / 2];
        assert_eq!(
            encode_host_frame(&HostFrame::FileChunk { bytes: &huge }),
            Err("host frame size refused")
        );
    }

    #[test]
    fn the_start_checks_the_component_then_the_hello_version() {
        let hello = GuestFrame::Hello {
            version: GUEST_PROTOCOL_VERSION,
        };
        assert_eq!(
            check_guest_start(b"", &hello),
            Err("guest component size refused")
        );
        assert_eq!(
            check_guest_start(b"\0asm", &GuestFrame::Hello { version: 2 }),
            Err("guest protocol version mismatch")
        );
        assert_eq!(
            check_guest_start(b"\0asm", &GuestFrame::WriteClose),
            Err("guest protocol version mismatch")
        );
        assert_eq!(check_guest_start(b"\0asm", &hello), Ok(()));
        let component = vec![7u8; COMPONENT_FRAME_BYTES * 2 + 1];
        let offsets: Vec<usize> = component_frames(&component)
            .map(|frame| match frame {
                HostFrame::Component { offset, .. } => offset,
                _ => usize::MAX,
            })
            .collect();
        assert_eq!(
            offsets,
            [0, COMPONENT_FRAME_BYTES, 2 * COMPONENT_FRAME_BYTES]
        );
    }
}
