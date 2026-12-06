// PORTED FROM crates/oneiron-agent-runtime/src/code_sandbox/firecracker/protocol.rs @ fc850abbb26
//! The bounded frames between the host and a guest of the small machine or the container, and the receiver that
//! turns the guest's frames into proposals. Values in, values out: the caller reads and writes the stream, holds the
//! deadline and the cancel, spools the bytes and answers each step this receiver names.

use crate::guest_path::{GuestMount, GuestPath, parse_guest_path};
use crate::proposed_change::ProposedChange;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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

/// The snapshot's tree as the guest contract shapes it (files, directories, their bytes). The caller fills it with
/// the contract's rules; the receiver calls it at the old file's places, in its order.
pub trait WorkspaceTree {
    /// A file is written whole (or opened, with 0 bytes).
    ///
    /// # Errors
    /// The contract's reason.
    fn replace_file(&mut self, path: &GuestPath, bytes: u64) -> Result<(), &'static str>;
    /// # Errors
    /// The contract's reason.
    fn remove_file(&mut self, path: &GuestPath) -> Result<(), &'static str>;
    /// # Errors
    /// The contract's reason; a refused move leaves the tree unchanged.
    fn rename_file(&mut self, from: &GuestPath, to: &GuestPath) -> Result<(), &'static str>;
}

/// Where a streamed output frame goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputTarget {
    Console,
    Finish { start: bool },
    Store { start: bool },
    File(GuestPath),
}

/// How the guest's run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestExit {
    pub status: i32,
    pub result_json: Option<String>,
    /// The program's own error (FIX 9209); a run that carries one proposes nothing.
    pub guest_error: Option<String>,
    /// One change per path, ordered by path.
    pub changes: Vec<ProposedChange>,
}

/// What the caller does for one guest frame. Every step but `NoAnswer` and `Finished` ends with a host frame:
/// `Receipt { accepted: true }` when the caller's own part succeeded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReceiverStep {
    /// Open a spool for the file at this path, then answer a receipt.
    OpenSpool(GuestPath),
    /// Append these bytes to the open spool, then answer a receipt. A spool that refuses (its disk floor) ends the
    /// exchange: answer `Failure`, read one more frame, drop the receiver.
    AppendToSpool(Vec<u8>),
    /// Finish the open spool, then call [`ProposalReceiver::spool_closed`] (the write is kept only then) and answer
    /// a receipt. A spool that does not close ends the exchange: answer `Failure` and drop the receiver; the write
    /// is never kept (old `firecracker/protocol.rs`: the spool finished before the write was kept).
    CloseSpool(GuestPath),
    /// Drop the open spool at this path unfinished (the guest's step error came inside it); nothing is answered.
    DropSpool(GuestPath),
    /// Answer a receipt: a delete or a rename was taken.
    Receipt,
    /// Hand this READ to the broker (every credential call of a guest is read-only: old
    /// `SandboxCredentialOperation::read_only`); answer `Receipt { accepted }` with its outcome. The handle and the
    /// operation are trimmed, not blank and free of control characters.
    CredentialRead {
        handle: String,
        operation: String,
        scheme: String,
        host: String,
    },
    /// Store this output frame; answer a receipt, or `Failure` if the store refuses.
    Output {
        target: OutputTarget,
        bytes: Vec<u8>,
    },
    /// Kept; nothing is answered.
    NoAnswer,
    /// The run ended.
    Finished(GuestExit),
}

/// The receiver's state across one guest's frames. No frame count ends a run: the caller's deadline and cancel bound
/// it, and each frame is checked as it comes (FIX 8026).
#[derive(Debug, Clone)]
pub struct ProposalReceiver<T: WorkspaceTree + Clone> {
    base_files: BTreeSet<String>,
    /// The snapshot's tree as the guest booted with it: a failed step goes back to it.
    base_tree: T,
    tree: T,
    changes: BTreeMap<String, ProposedChange>,
    /// One effect per path: a deleted file or a rename's end is not written again in the same run.
    occupied: BTreeSet<String>,
    /// The file streaming in, and the bytes appended so far.
    open: Option<(GuestPath, u64)>,
    /// The file whose end the guest sent, until the caller says its spool closed: no frame is taken meanwhile.
    closing: Option<(GuestPath, u64)>,
    result_json: Option<String>,
    guest_error: Option<String>,
}

impl<T: WorkspaceTree + Clone> ProposalReceiver<T> {
    /// A receiver over the snapshot the guest booted with: its file paths and its tree.
    pub fn new(base_files: impl IntoIterator<Item = String>, tree: T) -> Self {
        Self {
            base_files: base_files.into_iter().collect(),
            base_tree: tree.clone(),
            tree,
            changes: BTreeMap::new(),
            occupied: BTreeSet::new(),
            open: None,
            closing: None,
            result_json: None,
            guest_error: None,
        }
    }

    /// The tree with every accepted proposal applied.
    pub const fn tree(&self) -> &T {
        &self.tree
    }

    /// Takes one guest frame after the hello.
    ///
    /// # Errors
    /// The reason of the old file's refusal; the exchange ends on any.
    pub fn receive(&mut self, frame: GuestFrame) -> Result<ReceiverStep, &'static str> {
        if self.closing.is_some() {
            return Err("guest frame before its file closed");
        }
        // A step error is terminal: only the guest's nonzero finish follows.
        if self.guest_error.is_some()
            && !matches!(frame, GuestFrame::Finish { status } if status != 0)
        {
            return Err("guest frame after its step error");
        }
        if self.open.is_some()
            && !matches!(
                frame,
                GuestFrame::WriteChunk { .. }
                    | GuestFrame::WriteClose
                    | GuestFrame::CredentialRead { .. }
                    | GuestFrame::OutputText { .. }
                    | GuestFrame::OutputBytes { .. }
                    | GuestFrame::StoreBytes { .. }
                    | GuestFrame::StepError { .. }
            )
        {
            return Err("guest frame inside an open file proposal");
        }
        match frame {
            GuestFrame::Hello { .. } => Err("duplicate guest hello"),
            // Operation and destination only: no URL, header, body or redirect of the guest's.
            GuestFrame::CredentialRead {
                handle,
                operation,
                scheme,
                host,
            } => Ok(ReceiverStep::CredentialRead {
                handle: credential_text(&handle, "sandbox credential handle must not be blank", "sandbox credential handle contains control character")?,
                operation: credential_text(&operation, "sandbox credential operation must not be blank", "sandbox credential operation contains control character")?,
                scheme,
                host,
            }),
            GuestFrame::WriteOpen { path } => self.open_file(&path),
            GuestFrame::WriteChunk { bytes } => {
                let Some((_, appended)) = self.open.as_mut() else {
                    return Err("guest file frame outside a file proposal");
                };
                *appended = appended
                    .checked_add(
                        u64::try_from(bytes.len()).map_err(|_| "guest proposal length overflow")?,
                    )
                    .ok_or("guest proposal length overflow")?;
                Ok(ReceiverStep::AppendToSpool(bytes))
            }
            GuestFrame::WriteClose => {
                let Some((path, bytes)) = self.open.take() else {
                    return Err("guest file end outside a file proposal");
                };
                self.closing = Some((path.clone(), bytes));
                Ok(ReceiverStep::CloseSpool(path))
            }
            GuestFrame::Delete { path } => self.delete_file(&path),
            GuestFrame::Rename { from, to } => self.rename_file(&from, &to),
            GuestFrame::OutputText {
                target,
                start,
                frame,
            } => {
                let target = match target.as_str() {
                    "console" => OutputTarget::Console,
                    "finish" => OutputTarget::Finish { start },
                    "store" => OutputTarget::Store { start },
                    _ => return Err("unknown streamed output target"),
                };
                output(target, frame.into_bytes())
            }
            GuestFrame::OutputBytes { path, frame } => {
                let path = parse_guest_path(&path)?;
                if path.mount() != GuestMount::Outputs {
                    return Err("component output must be under /mnt/outputs");
                }
                output(OutputTarget::File(path), frame)
            }
            GuestFrame::StoreBytes { start, frame } => output(OutputTarget::Store { start }, frame),
            GuestFrame::StepResult { result_json } => {
                if self.result_json.is_some() {
                    return Err("duplicate guest step result");
                }
                serde_json::from_str::<serde_json::Value>(&result_json)
                    .map_err(|_| "invalid guest result JSON")?;
                self.result_json = Some(result_json);
                Ok(ReceiverStep::NoAnswer)
            }
            GuestFrame::StepError { message } => {
                if self.result_json.is_some() {
                    return Err("guest step error after its step result");
                }
                // The open spool, every pending proposal and every change to the tree go before the error is kept:
                // a failed step proposes nothing (FIX 9209), and the caller drops a spool still open.
                self.drop_proposals();
                self.guest_error = Some(message);
                Ok(self.open.take().map_or(ReceiverStep::NoAnswer, |(path, _)| ReceiverStep::DropSpool(path)))
            }
            GuestFrame::Finish { status } => self.finish(status),
        }
    }

    /// The caller finished the spool of the file whose end the guest sent: the file is written in the tree and the
    /// write is kept, in that order (old `firecracker/protocol.rs`).
    ///
    /// # Errors
    /// No file was closing; or the tree's reason, and the exchange ends.
    pub fn spool_closed(&mut self) -> Result<ReceiverStep, &'static str> {
        let Some((path, bytes)) = self.closing.take() else {
            return Err("no guest file is closing");
        };
        self.tree.replace_file(&path, bytes)?;
        self.changes
            .insert(path.as_str().to_owned(), ProposedChange::Write(path));
        Ok(ReceiverStep::Receipt)
    }

    /// A failed step keeps no proposal and leaves the tree as the snapshot was.
    fn drop_proposals(&mut self) {
        self.changes.clear();
        self.tree = self.base_tree.clone();
    }

    fn open_file(&mut self, path: &str) -> Result<ReceiverStep, &'static str> {
        let path = parse_guest_path(path)?;
        if path.mount() != GuestMount::Workspace || !self.occupied.insert(path.as_str().to_owned())
        {
            return Err("guest proposal path or duplicate refused");
        }
        self.tree.replace_file(&path, 0)?;
        self.open = Some((path.clone(), 0));
        Ok(ReceiverStep::OpenSpool(path))
    }

    fn delete_file(&mut self, path: &str) -> Result<ReceiverStep, &'static str> {
        let path = parse_guest_path(path)?;
        if path.mount() != GuestMount::Workspace
            || !self.base_files.contains(path.as_str())
            || !self.occupied.insert(path.as_str().to_owned())
        {
            return Err("guest delete path refused");
        }
        self.tree.remove_file(&path)?;
        self.changes
            .insert(path.as_str().to_owned(), ProposedChange::Delete(path));
        Ok(ReceiverStep::Receipt)
    }

    fn rename_file(&mut self, from: &str, to: &str) -> Result<ReceiverStep, &'static str> {
        let from = parse_guest_path(from)?;
        let to = parse_guest_path(to)?;
        if from.mount() != GuestMount::Workspace
            || to.mount() != GuestMount::Workspace
            || from == to
            || !self.base_files.contains(from.as_str())
            || self.occupied.contains(from.as_str())
            || self.occupied.contains(to.as_str())
        {
            return Err("guest rename path refused");
        }
        self.tree.rename_file(&from, &to)?;
        self.occupied.insert(from.as_str().to_owned());
        self.occupied.insert(to.as_str().to_owned());
        self.changes.insert(
            from.as_str().to_owned(),
            ProposedChange::Rename { from, to },
        );
        Ok(ReceiverStep::Receipt)
    }

    fn finish(&mut self, status: i32) -> Result<ReceiverStep, &'static str> {
        if status != 0 {
            self.drop_proposals();
            let Some(message) = self.guest_error.take() else {
                return Err("guest run failed; proposals discarded");
            };
            return Ok(ReceiverStep::Finished(GuestExit {
                status,
                result_json: None,
                guest_error: Some(message),
                changes: Vec::new(),
            }));
        }
        Ok(ReceiverStep::Finished(GuestExit {
            status,
            result_json: self.result_json.take(),
            guest_error: None,
            changes: std::mem::take(&mut self.changes).into_values().collect(),
        }))
    }
}

/// A credential handle or operation, as old `SandboxCredentialHandle::new` and `SandboxCredentialOperation::read_only`
/// took it: trimmed, then refused blank or with a control character.
fn credential_text(text: &str, blank: &'static str, control: &'static str) -> Result<String, &'static str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(blank);
    }
    if trimmed.chars().any(char::is_control) {
        return Err(control);
    }
    Ok(trimmed.to_owned())
}

fn output(target: OutputTarget, bytes: Vec<u8>) -> Result<ReceiverStep, &'static str> {
    if bytes.len() > MAX_CHUNK_BYTES {
        return Err("output frame exceeds one message");
    }
    Ok(ReceiverStep::Output { target, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in of the contract's tree: files and their bytes; a move onto an existing file is refused.
    #[derive(Debug, Clone, Default)]
    struct Files(BTreeMap<String, u64>);
    impl WorkspaceTree for Files {
        fn replace_file(&mut self, path: &GuestPath, bytes: u64) -> Result<(), &'static str> {
            self.0.insert(path.as_str().to_owned(), bytes);
            Ok(())
        }
        fn remove_file(&mut self, path: &GuestPath) -> Result<(), &'static str> {
            self.0
                .remove(path.as_str())
                .map(|_| ())
                .ok_or("workspace file missing")
        }
        fn rename_file(&mut self, from: &GuestPath, to: &GuestPath) -> Result<(), &'static str> {
            if self.0.contains_key(to.as_str()) {
                return Err("workspace path collision");
            }
            let bytes = self
                .0
                .remove(from.as_str())
                .ok_or("workspace file missing")?;
            self.0.insert(to.as_str().to_owned(), bytes);
            Ok(())
        }
    }

    const BASE: &str = "/mnt/workspace/a.txt";

    fn receiver() -> ProposalReceiver<Files> {
        let mut files = Files::default();
        files.0.insert(BASE.to_owned(), 3);
        files.0.insert("/mnt/workspace/b.txt".to_owned(), 1);
        ProposalReceiver::new([BASE.to_owned(), "/mnt/workspace/b.txt".to_owned()], files)
    }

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

    #[test]
    fn a_streamed_file_becomes_one_write_with_its_counted_bytes() {
        let mut receiver = receiver();
        let new = "/mnt/workspace/new.txt";
        let path = parse_guest_path(new).unwrap();
        assert_eq!(
            receiver.receive(frame(&format!(r#"{{"type":"write_open","path":"{new}"}}"#))),
            Ok(ReceiverStep::OpenSpool(path.clone()))
        );
        assert_eq!(
            receiver.receive(GuestFrame::WriteChunk { bytes: vec![1, 2] }),
            Ok(ReceiverStep::AppendToSpool(vec![1, 2]))
        );
        assert_eq!(
            receiver.receive(GuestFrame::WriteChunk { bytes: vec![3] }),
            Ok(ReceiverStep::AppendToSpool(vec![3]))
        );
        assert_eq!(
            receiver.receive(GuestFrame::WriteClose),
            Ok(ReceiverStep::CloseSpool(path.clone()))
        );
        assert_eq!(receiver.spool_closed(), Ok(ReceiverStep::Receipt));
        assert_eq!(receiver.tree().0.get(new), Some(&3));
        let Ok(ReceiverStep::Finished(exit)) = receiver.receive(GuestFrame::Finish { status: 0 })
        else {
            panic!()
        };
        assert_eq!(exit.changes, [ProposedChange::Write(path)]);
    }

    #[test]
    fn only_a_chunk_a_close_a_read_an_output_or_an_error_may_come_inside_an_open_file() {
        let mut receiver = receiver();
        receiver
            .receive(GuestFrame::WriteOpen {
                path: "/mnt/workspace/n".into(),
            })
            .unwrap();
        for refused in [
            GuestFrame::WriteOpen {
                path: "/mnt/workspace/m".into(),
            },
            GuestFrame::Delete { path: BASE.into() },
            GuestFrame::Finish { status: 0 },
            GuestFrame::StepResult {
                result_json: "1".into(),
            },
        ] {
            assert_eq!(
                receiver.clone().receive(refused),
                Err("guest frame inside an open file proposal")
            );
        }
        let read = GuestFrame::CredentialRead {
            handle: "h".into(),
            operation: "get".into(),
            scheme: "https".into(),
            host: "a.example".into(),
        };
        assert!(matches!(
            receiver.clone().receive(read),
            Ok(ReceiverStep::CredentialRead { .. })
        ));
    }

    #[test]
    fn fix_8026_no_count_of_frames_ends_a_run() {
        let mut receiver = receiver();
        for _ in 0..10_000 {
            let frame = GuestFrame::StoreBytes {
                start: false,
                frame: vec![1],
            };
            assert!(matches!(
                receiver.receive(frame),
                Ok(ReceiverStep::Output { .. })
            ));
        }
        assert!(matches!(
            receiver.receive(GuestFrame::Finish { status: 0 }),
            Ok(ReceiverStep::Finished(_))
        ));
    }

    #[test]
    fn a_chunk_or_an_end_outside_an_open_file_is_refused() {
        assert_eq!(
            receiver().receive(GuestFrame::WriteChunk { bytes: vec![1] }),
            Err("guest file frame outside a file proposal")
        );
        assert_eq!(
            receiver().receive(GuestFrame::WriteClose),
            Err("guest file end outside a file proposal")
        );
        assert_eq!(
            receiver().receive(GuestFrame::Hello { version: 3 }),
            Err("duplicate guest hello")
        );
    }

    #[test]
    fn one_effect_per_path_and_only_in_the_workspace() {
        let mut receiver = receiver();
        assert_eq!(
            receiver.receive(GuestFrame::Delete { path: BASE.into() }),
            Ok(ReceiverStep::Receipt)
        );
        assert_eq!(
            receiver
                .clone()
                .receive(GuestFrame::WriteOpen { path: BASE.into() }),
            Err("guest proposal path or duplicate refused")
        );
        assert_eq!(
            receiver
                .clone()
                .receive(GuestFrame::Delete { path: BASE.into() }),
            Err("guest delete path refused")
        );
        assert_eq!(
            receiver.clone().receive(GuestFrame::Delete {
                path: "/mnt/workspace/none".into()
            }),
            Err("guest delete path refused")
        );
        assert_eq!(
            receiver.clone().receive(GuestFrame::WriteOpen {
                path: "/mnt/outputs/x".into()
            }),
            Err("guest proposal path or duplicate refused")
        );
        assert_eq!(
            receiver.clone().receive(GuestFrame::WriteOpen {
                path: "/mnt/workspace/../x".into()
            }),
            Err("sandbox virtual path must be canonical")
        );
        let rename = |from: &str, to: &str| GuestFrame::Rename {
            from: from.into(),
            to: to.into(),
        };
        assert_eq!(
            receiver.clone().receive(rename(BASE, "/mnt/workspace/c")),
            Err("guest rename path refused")
        );
        assert_eq!(
            receiver
                .clone()
                .receive(rename("/mnt/workspace/b.txt", "/mnt/workspace/b.txt")),
            Err("guest rename path refused")
        );
        assert_eq!(
            receiver
                .clone()
                .receive(rename("/mnt/workspace/b.txt", BASE)),
            Err("guest rename path refused")
        );
        assert_eq!(
            receiver.receive(rename("/mnt/workspace/b.txt", "/mnt/workspace/c")),
            Ok(ReceiverStep::Receipt)
        );
        assert_eq!(
            receiver.clone().receive(GuestFrame::WriteOpen {
                path: "/mnt/workspace/c".into()
            }),
            Err("guest proposal path or duplicate refused")
        );
        let Ok(ReceiverStep::Finished(exit)) = receiver.receive(GuestFrame::Finish { status: 0 })
        else {
            panic!()
        };
        assert_eq!(exit.changes.len(), 2);
    }

    #[test]
    fn a_tree_that_refuses_a_move_ends_the_exchange_with_its_reason() {
        let mut receiver = receiver();
        receiver.tree.0.insert("/mnt/workspace/c".into(), 0);
        let rename = GuestFrame::Rename {
            from: BASE.into(),
            to: "/mnt/workspace/c".into(),
        };
        assert_eq!(receiver.receive(rename), Err("workspace path collision"));
    }

    #[test]
    fn fix_9209_a_step_error_drops_every_proposal_and_only_a_nonzero_finish_follows() {
        let mut receiver = receiver();
        receiver
            .receive(GuestFrame::Delete { path: BASE.into() })
            .unwrap();
        receiver
            .receive(GuestFrame::WriteOpen {
                path: "/mnt/workspace/n".into(),
            })
            .unwrap();
        assert_eq!(
            receiver.receive(GuestFrame::StepError {
                message: "boom".into()
            }),
            Ok(ReceiverStep::DropSpool(parse_guest_path("/mnt/workspace/n").unwrap())),
            "the spool still open is the caller's to drop"
        );
        assert_eq!(
            receiver.clone().receive(GuestFrame::Finish { status: 0 }),
            Err("guest frame after its step error")
        );
        assert_eq!(
            receiver.clone().receive(GuestFrame::StoreBytes {
                start: true,
                frame: vec![]
            }),
            Err("guest frame after its step error")
        );
        let Ok(ReceiverStep::Finished(exit)) = receiver.receive(GuestFrame::Finish { status: 1 })
        else {
            panic!()
        };
        assert_eq!(
            (
                exit.guest_error.as_deref(),
                exit.changes.len(),
                exit.result_json
            ),
            (Some("boom"), 0, None)
        );
    }

    /// SECOND-READING MED `guest_frame.rs:303`; old `firecracker/protocol.rs` (the credential read) and
    /// `sandbox_credential.rs` (`SandboxCredentialHandle::new`, `SandboxCredentialOperation::read_only`): a blank
    /// handle or operation, or one with a control character, is refused; both are trimmed; the step is a read.
    #[test]
    fn a_credential_read_names_a_handle_and_an_operation_with_no_blank_and_no_control_character() {
        let read = |handle: &str, operation: &str| {
            receiver().receive(GuestFrame::CredentialRead {
                handle: handle.into(),
                operation: operation.into(),
                scheme: "https".into(),
                host: "api.example.com".into(),
            })
        };
        assert_eq!(read(" ", "list"), Err("sandbox credential handle must not be blank"));
        assert_eq!(read("h\u{7}", "list"), Err("sandbox credential handle contains control character"));
        assert_eq!(read("h", "\t"), Err("sandbox credential operation must not be blank"));
        assert_eq!(read("h", "li\nst"), Err("sandbox credential operation contains control character"));
        assert_eq!(
            read(" h ", " list "),
            Ok(ReceiverStep::CredentialRead {
                handle: "h".into(),
                operation: "list".into(),
                scheme: "https".into(),
                host: "api.example.com".into(),
            })
        );
    }

    /// SECOND-READING MED `guest_frame.rs:326`; old `firecracker/protocol.rs` (the end of a file): the spool is
    /// finished BEFORE the write is kept, so a close that fails keeps nothing, not even for a finish of status 0.
    #[test]
    fn a_write_is_kept_only_after_its_spool_closed() {
        let mut receiver = receiver();
        receiver
            .receive(GuestFrame::WriteOpen {
                path: "/mnt/workspace/n".into(),
            })
            .unwrap();
        receiver
            .receive(GuestFrame::WriteChunk { bytes: vec![1, 2] })
            .unwrap();
        assert_eq!(
            receiver.receive(GuestFrame::WriteClose),
            Ok(ReceiverStep::CloseSpool(parse_guest_path("/mnt/workspace/n").unwrap()))
        );
        // The caller's close failed: it never says the spool closed; nothing the guest sends next keeps the write.
        let finished = receiver.clone().receive(GuestFrame::Finish { status: 0 });
        assert_eq!(finished, Err("guest frame before its file closed"));
        assert_eq!(receiver.tree().0.get("/mnt/workspace/n"), Some(&0), "the file is not written before its spool closed");
        // Its spool closed: the write is kept, with its bytes.
        assert_eq!(receiver.spool_closed(), Ok(ReceiverStep::Receipt));
        assert_eq!(receiver.spool_closed(), Err("no guest file is closing"));
        assert_eq!(receiver.tree().0.get("/mnt/workspace/n"), Some(&2));
        let Ok(ReceiverStep::Finished(exit)) = receiver.receive(GuestFrame::Finish { status: 0 }) else {
            panic!()
        };
        assert_eq!(
            exit.changes,
            vec![ProposedChange::Write(parse_guest_path("/mnt/workspace/n").unwrap())]
        );
    }

    /// SECOND-READING MED `guest_frame.rs:375`: a step error drops the proposals AND rolls the tree back to the
    /// snapshot, and an open spool is handed back to the caller to drop.
    #[test]
    fn a_step_error_rolls_the_tree_back_and_tells_the_caller_to_drop_the_open_spool() {
        let base = receiver().tree().0.clone();
        let mut receiver = receiver();
        receiver
            .receive(GuestFrame::Delete { path: BASE.into() })
            .unwrap();
        receiver
            .receive(GuestFrame::WriteOpen {
                path: "/mnt/workspace/n".into(),
            })
            .unwrap();
        let step = receiver.receive(GuestFrame::StepError {
            message: "boom".into(),
        });
        assert_eq!(receiver.tree().0, base, "the tree is the snapshot again");
        assert_eq!(
            step,
            Ok(ReceiverStep::DropSpool(parse_guest_path("/mnt/workspace/n").unwrap()))
        );
        // A nonzero finish without a step error, after a change: the tree goes back as well.
        let mut failed = super::tests::receiver();
        failed
            .receive(GuestFrame::Delete { path: BASE.into() })
            .unwrap();
        assert_eq!(
            failed.receive(GuestFrame::Finish { status: 3 }),
            Err("guest run failed; proposals discarded")
        );
        assert_eq!(failed.tree().0, base);
    }

    #[test]
    fn a_failed_run_without_its_error_is_refused_and_a_result_is_valid_json_once() {
        assert_eq!(
            receiver().receive(GuestFrame::Finish { status: 2 }),
            Err("guest run failed; proposals discarded")
        );
        let mut receiver = receiver();
        assert_eq!(
            receiver.clone().receive(GuestFrame::StepResult {
                result_json: "{".into()
            }),
            Err("invalid guest result JSON")
        );
        receiver
            .receive(GuestFrame::StepResult {
                result_json: r#"{"a":1}"#.into(),
            })
            .unwrap();
        assert_eq!(
            receiver.clone().receive(GuestFrame::StepResult {
                result_json: "1".into()
            }),
            Err("duplicate guest step result")
        );
        assert_eq!(
            receiver.clone().receive(GuestFrame::StepError {
                message: "late".into()
            }),
            Err("guest step error after its step result")
        );
        let Ok(ReceiverStep::Finished(exit)) = receiver.receive(GuestFrame::Finish { status: 0 })
        else {
            panic!()
        };
        assert_eq!(exit.result_json.as_deref(), Some(r#"{"a":1}"#));
    }

    #[test]
    fn output_names_a_known_target_fits_one_chunk_and_a_file_is_under_outputs() {
        let text = |target: &str| GuestFrame::OutputText {
            target: target.into(),
            start: true,
            frame: "x".into(),
        };
        assert_eq!(
            receiver().receive(text("console")),
            Ok(ReceiverStep::Output {
                target: OutputTarget::Console,
                bytes: b"x".to_vec()
            })
        );
        assert_eq!(
            receiver().receive(text("host")),
            Err("unknown streamed output target")
        );
        let bytes = |path: &str, len: usize| GuestFrame::OutputBytes {
            path: path.into(),
            frame: vec![0; len],
        };
        assert_eq!(
            receiver().receive(bytes("/mnt/workspace/o", 1)),
            Err("component output must be under /mnt/outputs")
        );
        assert_eq!(
            receiver().receive(bytes("/mnt/outputs/o", MAX_CHUNK_BYTES + 1)),
            Err("output frame exceeds one message")
        );
        assert!(matches!(
            receiver().receive(bytes("/mnt/outputs/o", MAX_CHUNK_BYTES)),
            Ok(ReceiverStep::Output { .. })
        ));
    }
}
