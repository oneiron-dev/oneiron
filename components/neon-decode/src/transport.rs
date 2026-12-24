//! Transport for codec-v1 frames over a Unix stream socket.
//!
//! A frame on the wire is the byte string [`crate::frame::encode`] returns:
//! an 8-byte big-endian payload length followed by that many bytes of JSON.
//! This module owns the descriptor channel on top of that framing and the
//! sealed regions descriptors stand for. It does not open sockets, check
//! peer credentials, or decide what an operation means; callers own those
//! layers. In particular a caller that accepts a descriptor must still
//! check the frame body that describes it (which descriptor index, offset,
//! length and encoding it names) before trusting the bytes.
//!
//! Descriptor rule: a frame's descriptors ride on its first byte using
//! `SCM_RIGHTS` (one `sendmsg` of a single byte, then the rest of the frame
//! written normally). On receive, ancillary data is collected with raw
//! `recvmsg` calls that never ask for more bytes than the current frame
//! still holds, so a byte or descriptor of the next frame is never consumed
//! early. [`recv`] keeps the rule of every operation but two: a frame
//! carries at most one descriptor, and a frame that carries a second one,
//! more descriptors than the ancillary buffer holds, or ancillary data that
//! is not `SCM_RIGHTS` is an error, with every descriptor that arrived with
//! it closed. [`recv_with_descriptors`] reads a frame whole with up to
//! [`MAX_FDS_PER_FRAME`] + 1 descriptors and says whether the sender passed
//! more than that, so the caller can apply the rule of the frame's
//! operation (wire v3.2: `index.stage` and `index.attach` carry up to 64)
//! and refuse a frame that breaks it without losing the frame boundary.
//!
//! Regions: [`region`] makes a byte string available as a single
//! descriptor other holders cannot change. On Linux it is a memfd sealed
//! against writing, growing and shrinking (and against adding further
//! seals). Elsewhere it is built in a mode-0600 temporary file inside a
//! caller-supplied directory: written, the writable descriptor closed,
//! the file reopened read-only, and the name unlinked, all before this
//! module returns the read-only descriptor, so the caller never holds a
//! writable second descriptor and no name is left to open again.
//! [`read_region`] is the receiving-side check: whole region, exactly the
//! named length on Linux, sealed there, and open read-only elsewhere.
//!
//! Errors are strings through [`crate::Result`]. This layer works on
//! blocking streams: interruption by a signal is retried, other failures
//! are reported. One thread must serialize sends on a stream and one must
//! serialize receives; a send error may leave a partial frame on the wire
//! and a receive error loses the frame boundary, so after either error the
//! connection is the caller's to abandon.

use std::fs::File;
use std::io::{self, Write};
#[cfg(not(target_os = "linux"))]
use std::io::Read;
use std::os::fd::OwnedFd;
#[cfg(not(target_os = "macos"))]
use std::os::unix::fs::FileExt;
use std::os::unix::io::{AsRawFd, FromRawFd};
use std::os::unix::net::UnixStream;
use std::path::Path;

/// Bytes in a frame's length prefix.
const HEADER_BYTES: usize = 8;
/// The most descriptors one frame of `index.stage` or `index.attach` may
/// carry (wire v3.2, `max_fds_per_frame`), on Linux and Darwin alike: four
/// times below Linux's `SCM_MAX_FD` (253) and Darwin's default soft
/// `RLIMIT_NOFILE` (256). Every other operation carries at most one.
pub const MAX_FDS_PER_FRAME: usize = 64;
/// Room for descriptors in one ancillary buffer.
///
/// On Linux, `scm_detach_fds` installs only what fits, rewrites `cmsg_len`,
/// closes excess descriptors in the kernel and sets `MSG_CTRUNC`, so
/// `MAX_FDS_PER_FRAME + 1` (65) suffices to read a 65-descriptor frame whole
/// and observe any larger count as truncated.
/// On non-Linux (Darwin/XNU), `soreceive` externalizes all queued
/// `SCM_RIGHTS` descriptors into the receiver's file table before `recvit`
/// checks `msg_controllen` and copies only a prefix (leaving `cmsg_len`
/// unmodified past `msg_controllen`). Giving the buffer 256 slots (above
/// XNU's `MCLBYTES` limit of ~254 descriptors per control message) lets
/// every deliverable over-limit frame arrive whole so user space owns and
/// closes every descriptor without kernel leakage.
#[cfg(target_os = "linux")]
const FD_ROOM: usize = MAX_FDS_PER_FRAME + 1;
#[cfg(not(target_os = "linux"))]
const FD_ROOM: usize = 256;
/// How much of a frame one `recvmsg` asks for: a read size, never a cap.
const RECV_CHUNK: usize = 1 << 16;

/// A send to a peer that has gone fails instead of raising `SIGPIPE`.
/// Platforms without this flag rely on the signal being ignored by the
/// process, as the standard Rust runtime arranges for programs it starts.
#[cfg(target_os = "linux")]
const SEND_FLAGS: libc::c_int = libc::MSG_NOSIGNAL;
#[cfg(not(target_os = "linux"))]
const SEND_FLAGS: libc::c_int = 0;

/// A descriptor received is close-on-exec as it arrives where the kernel
/// can promise that; elsewhere `mark_received_cloexec` marks each one
/// immediately after receipt.
#[cfg(target_os = "linux")]
const RECV_FLAGS: libc::c_int = libc::MSG_CMSG_CLOEXEC;
#[cfg(not(target_os = "linux"))]
const RECV_FLAGS: libc::c_int = 0;

// Linux memfd seal ABI values (fixed by the kernel: `F_ADD_SEALS` and
// `F_GET_SEALS` are the `F_LINUX_SPECIFIC_BASE + 9/+10` commands, and the
// seal bits below it). Spelled out so the values, not a header version,
// are the contract.
#[cfg(target_os = "linux")]
const F_ADD_SEALS: libc::c_int = 1033;
#[cfg(target_os = "linux")]
const F_GET_SEALS: libc::c_int = 1034;
#[cfg(target_os = "linux")]
const F_SEAL_SEAL: libc::c_int = 0x0001;
#[cfg(target_os = "linux")]
const F_SEAL_SHRINK: libc::c_int = 0x0002;
#[cfg(target_os = "linux")]
const F_SEAL_GROW: libc::c_int = 0x0004;
#[cfg(target_os = "linux")]
const F_SEAL_WRITE: libc::c_int = 0x0008;
/// Seals a region written here carries, beyond the read-only set.
#[cfg(target_os = "linux")]
const ALL_SEALS: libc::c_int = F_SEAL_WRITE | F_SEAL_GROW | F_SEAL_SHRINK | F_SEAL_SEAL;
/// Seals a received region must show on Linux: no holder can write, grow
/// or shrink it, so every holder sees the same bytes.
#[cfg(target_os = "linux")]
const REQUIRED_SEALS: libc::c_int = F_SEAL_WRITE | F_SEAL_GROW | F_SEAL_SHRINK;

/// Sends `frame` whole on `stream`, with `fd`'s descriptor riding on the
/// frame's first byte when `fd` is present.
///
/// The encoded frame is checked against its own length prefix and against
/// [`crate::frame::FRAME_PAYLOAD_AT_MOST`] before anything is written, so
/// a frame this side cannot legally send fails without putting a partial
/// frame on the wire. If the write itself fails part-way, the peer may
/// hold a prefix of the frame; the stream is then dead and the caller
/// must abandon it rather than retry on the same connection.
pub fn send(
    stream: &UnixStream,
    frame: &crate::frame::Frame,
    fd: Option<&File>,
) -> crate::Result<()> {
    match fd {
        None => send_with_descriptors(stream, frame, &[]),
        Some(file) => send_with_descriptors(stream, frame, &[file]),
    }
}

/// Sends `frame` whole on `stream` with every file of `files` riding on the
/// frame's first byte, in order, in one `SCM_RIGHTS` message. No count is
/// refused here: the receiver applies the rule of the frame's operation,
/// and the kernel refuses a count over its own limit (`SCM_MAX_FD` on
/// Linux). Otherwise as [`send`].
pub fn send_with_descriptors(
    stream: &UnixStream,
    frame: &crate::frame::Frame,
    files: &[&File],
) -> crate::Result<()> {
    let bytes = crate::frame::encode(frame)?;
    validate_encoded_frame(&bytes)?;
    let mut writer = stream;
    if files.is_empty() {
        return writer
            .write_all(&bytes)
            .map_err(|error| format!("sending frame: {error}"));
    }
    // `validate_encoded_frame` has shown at least a full prefix.
    sendmsg_first_byte(stream, bytes[0], files)?;
    writer
        .write_all(&bytes[1..])
        .map_err(|error| format!("sending frame: {error}"))
}

/// Receives one frame from `stream`, with the descriptor it carried when
/// it carried one.
///
/// Returns `None` only at a clean end of stream before the first byte of
/// a frame. An end inside the length prefix or the payload, a payload
/// longer than [`crate::frame::FRAME_PAYLOAD_AT_MOST`] (refused as soon
/// as the prefix is whole, before its payload is read or allocated), a
/// payload that is not a frame of this codec, and any descriptor-rule
/// violation are all errors; every descriptor that arrived with a failed
/// frame is closed, and the stream is then dead. The returned file, when
/// present, is an ordinary descriptor whose proof (type, seals or access
/// mode, exact size) is [`read_region`]'s job, checked against the length
/// the frame body names.
pub fn recv(stream: &UnixStream) -> crate::Result<Option<(crate::frame::Frame, Option<File>)>> {
    Ok(recv_raw(stream)?.map(|(_, frame, fd)| (frame, fd)))
}

/// Like [`recv`], also returning the exact framed wire bytes (8-byte BE length
/// prefix followed by payload bytes) read from the Unix stream.
pub fn recv_raw(
    stream: &UnixStream,
) -> crate::Result<Option<(Vec<u8>, crate::frame::Frame, Option<File>)>> {
    let Some(mut arrival) = recv_frame(stream)? else {
        return Ok(None);
    };
    if arrival.fds.len() > 1 {
        return Err("receiving frame: a frame carried more than one descriptor".to_string());
    }
    if arrival.truncated {
        return Err(
            "receiving frame: a frame carried more descriptors than this side reads".to_string(),
        );
    }
    Ok(Some((arrival.raw, arrival.frame, arrival.fds.pop().map(File::from))))
}

/// One frame read whole, with every descriptor that rode on its first byte.
pub struct Received {
    pub frame: crate::frame::Frame,
    /// The descriptors in the order they were sent, at most
    /// [`MAX_FDS_PER_FRAME`] + 1. Dropping them closes them.
    pub files: Vec<File>,
    /// The sender passed more descriptors than the ancillary room holds
    /// (`MSG_CTRUNC`): the kernel closed those that did not fit, and
    /// `files` holds the others.
    pub truncated: bool,
}

impl Received {
    /// Whether the frame carried more than `allowed` descriptors.
    pub fn carries_more_than(&self, allowed: usize) -> bool {
        self.truncated || self.files.len() > allowed
    }
}

/// Receives one frame from `stream` with up to [`MAX_FDS_PER_FRAME`] + 1
/// descriptors, read whole, so that a frame carrying more descriptors than
/// its operation allows can be refused by the caller while the stream
/// stays usable: the frame boundary is kept and every descriptor is closed
/// when `files` drops.
///
/// Errors are those of [`recv`] other than the count of descriptors: an
/// end inside a frame, an overlong prefix, a payload that is not a frame,
/// ancillary data that is malformed or not `SCM_RIGHTS`, and a descriptor
/// that rides on any byte but the first. After an error the stream is dead.
pub fn recv_with_descriptors(stream: &UnixStream) -> crate::Result<Option<Received>> {
    Ok(recv_frame(stream)?.map(|arrival| Received {
        frame: arrival.frame,
        files: arrival.fds.into_iter().map(File::from).collect(),
        truncated: arrival.truncated,
    }))
}

/// A frame as read: its wire bytes, the frame, its descriptors and whether
/// the kernel truncated them.
struct Arrival {
    raw: Vec<u8>,
    frame: crate::frame::Frame,
    fds: Vec<OwnedFd>,
    truncated: bool,
}

fn recv_frame(stream: &UnixStream) -> crate::Result<Option<Arrival>> {
    let mut fds: Vec<OwnedFd> = Vec::new();
    let mut truncated = false;
    let mut header = [0_u8; HEADER_BYTES];
    if recv_exact(stream, &mut header[..1], &mut fds, &mut truncated, true)? {
        if fds.is_empty() && !truncated {
            return Ok(None);
        }
        return Err("receiving frame: descriptors arrived with no frame bytes".to_string());
    }
    let (initial, initially_truncated) = (fds.len(), truncated);
    recv_exact(stream, &mut header[1..], &mut fds, &mut truncated, false)?;
    let payload_len = u64::from_be_bytes(header);
    if payload_len > crate::frame::FRAME_PAYLOAD_AT_MOST as u64 {
        return Err(format!(
            "receiving frame: payload length {payload_len} exceeds the {}-byte limit",
            crate::frame::FRAME_PAYLOAD_AT_MOST
        ));
    }
    let payload_len = usize::try_from(payload_len)
        .map_err(|_| "receiving frame: payload length does not fit this target".to_string())?;
    let mut raw = vec![0_u8; HEADER_BYTES + payload_len];
    raw[..HEADER_BYTES].copy_from_slice(&header);
    recv_exact(stream, &mut raw[HEADER_BYTES..], &mut fds, &mut truncated, false)?;
    if fds.len() != initial || truncated != initially_truncated {
        return Err("descriptor after first byte".into());
    }
    // Decode before handing the descriptors out: on a decode error the
    // vector drops and closes them.
    let frame = crate::frame::decode_payload(&raw[HEADER_BYTES..])?;
    Ok(Some(Arrival { raw, frame, fds, truncated }))
}

/// Checks a received index file (wire v3.2, point 2) before it is mapped
/// for exactly `bytes`. On Linux: a regular file opened read-only and
/// sealed against write, grow and shrink (a sealed memfd), holding exactly
/// `bytes`; the seals are required, as [`read_region`] requires them,
/// because a mapped file that another holder could shrink would fault the
/// worker. Elsewhere: the rule of a read-only POSIX shared-memory object
/// (open read-only, not a directory, device, FIFO, socket or symlink,
/// holding at least `bytes`), as for any received region there.
pub fn check_index_fd(file: &File, bytes: u64) -> crate::Result<()> {
    let metadata = file
        .metadata()
        .map_err(|error| format!("examining an index file: {error}"))?;
    #[cfg(target_os = "linux")]
    {
        if !metadata.is_file() {
            return Err("an index file is not a regular memory region".to_string());
        }
        require_read_only(file, "an index file")?;
        require_seals(file, REQUIRED_SEALS, "an index file is not sealed read-only")?;
        if metadata.len() != bytes {
            return Err(format!(
                "an index file holds {} bytes, not the {bytes} named",
                metadata.len()
            ));
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let len = usize::try_from(bytes)
            .map_err(|_| format!("an index file of {bytes} bytes does not fit this target"))?;
        check_received_region(file, &metadata, bytes, len)
    }
}

/// Makes `data` one immutable region and returns its descriptor, at
/// offset zero. The descriptor is the caller's to pass with [`send`] (or
/// keep); dropping it closes this side's copy.
///
/// On Linux the region is a memfd created with sealing allowed, filled,
/// rewound, then sealed against write, grow and shrink, and against
/// adding any further seal. `dir` is unused there: a memfd has no name
/// and needs no directory.
///
/// Elsewhere the bytes are written to a new mode-0600 file in `dir`
/// (created with `O_EXCL` under an unguessable-enough name; `dir` itself
/// is the caller's socket directory and is neither created nor chmodded
/// here, so it should be private to this user, mode 0700). The writable
/// descriptor is closed before the file is opened read-only, and the
/// file's name is unlinked before returning, so no writable descriptor
/// is kept and no second opener can find the file by name. There is no
/// fsync: the only reader is a same-host peer holding the descriptor,
/// and page cache coherence is all that requires.
///
/// An empty `data` yields an empty region. Callers that require a
/// non-empty payload (a conversation is at least `{}`, a snapshot at
/// least its prefix) enforce that at their own layer.
pub fn region(dir: &Path, data: &[u8]) -> crate::Result<File> {
    region_impl(dir, data)
}

/// Like [`region`], guaranteeing the returned descriptor itself is opened
/// `O_RDONLY` on Linux (reopened via `/proc/self/fd/N` after sealing), matching
/// the read-only model FD contract used by `model_fd` and `model.load`.
pub fn readonly_region(dir: &Path, data: &[u8]) -> crate::Result<File> {
    let file = region_impl(dir, data)?;
    #[cfg(target_os = "linux")]
    {
        File::open(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(|error| format!("reopening sealed region read-only: {error}"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(file)
    }
}

/// Validates an immutable read-only model file descriptor identically to
/// inherited `model_fd`: regular file, `O_RDONLY`, and on Linux sealed against
/// write, grow and shrink unless it can never be sealed (`check_model_seals`).
pub fn check_model_fd(file: &File) -> crate::Result<u64> {
    let fd = file.as_raw_fd();
    let meta = file.metadata().map_err(|_| "model fstat".to_string())?;
    // SAFETY: `fd` is live; `F_GETFL` takes no extra arguments.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if !meta.is_file() || flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY {
        return Err("model must be a regular read-only file".to_string());
    }
    #[cfg(target_os = "linux")]
    check_model_seals(file)?;
    Ok(meta.len())
}

/// The seal rule of an inherited model descriptor, for every path that takes
/// one. It turns on the kernel's answer to `F_GET_SEALS`, not on the file
/// system: a file without seals (the call fails: a plain file on a disk) and
/// one whose seals can never be set (`F_SEAL_SEAL` alone: a plain file on a
/// memory file system, a memfd made without sealing) stand as regular
/// read-only files. Any other must be sealed against write, grow and shrink.
#[cfg(target_os = "linux")]
pub(crate) fn check_model_seals(file: &File) -> crate::Result<()> {
    match seals_of(file) {
        Err(_) | Ok(F_SEAL_SEAL) => Ok(()),
        Ok(seals) if seals & REQUIRED_SEALS == REQUIRED_SEALS => Ok(()),
        Ok(_) => Err("unsealed model".to_string()),
    }
}

/// Reads a received region whole: exactly `len` bytes from offset zero.
///
/// Refuses, before allocating the result, when `len` exceeds `limit`, a
/// hard cap chosen by the caller (there is no unlimited sentinel; a limit
/// of zero admits only an empty region). The descriptor must then prove
/// itself against the same length the frame body named: on Linux a
/// regular file of exactly `len` bytes carrying the write, grow and
/// shrink seals; elsewhere a descriptor that is open read-only, is not a
/// directory, character or block device, FIFO, socket or symlink, and
/// holds at least `len` bytes. The looser size and type rules elsewhere
/// exist for incoming descriptors that arrive as read-only POSIX
/// shared-memory objects rather than plain files: for those, read-only
/// access plus a size covering the named length is what proves the
/// bytes, and their exact length is the caller's snapshot or input
/// check on the returned bytes. Once read, the size is checked again so
/// a region changed under the reader is refused where the platform lets
/// it change at all. The descriptor is consumed either way; on error it
/// is closed.
pub fn read_region(file: File, len: usize, limit: usize) -> crate::Result<Vec<u8>> {
    if len > limit {
        return Err(format!("region length {len} exceeds the limit {limit}"));
    }
    let expected = len as u64;
    let metadata = file
        .metadata()
        .map_err(|error| format!("examining a received region: {error}"))?;
    #[cfg(target_os = "linux")]
    {
        if !metadata.is_file() {
            return Err("a received region is not a regular memory region".to_string());
        }
        if metadata.len() != expected {
            return Err(format!(
                "a received region holds {} bytes, not the {len} named",
                metadata.len()
            ));
        }
        require_seals(&file, REQUIRED_SEALS, "a received region is not sealed read-only")?;
    }
    #[cfg(not(target_os = "linux"))]
    check_received_region(&file, &metadata, expected, len)?;
    let mut bytes = vec![0_u8; len];
    // Darwin POSIX shared-memory descriptors may not support pread. Read the
    // supervisor's read-only region once via mmap, including for chat_json.
    #[cfg(target_os = "macos")]
    if len != 0 {
        // SAFETY: the descriptor and extent were checked above. As with the
        // house reader the same-uid supervisor must not truncate a live region.
        let addr = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ,
                                      libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if addr == libc::MAP_FAILED { return Err(io::Error::last_os_error().to_string()); }
        // SAFETY: nonoverlapping buffers of len bytes; no slice or pointer escapes.
        unsafe {
            std::ptr::copy_nonoverlapping(addr.cast::<u8>(), bytes.as_mut_ptr(),len);
            libc::munmap(addr,len);
        }
    }
    #[cfg(not(target_os = "macos"))]
    file.read_exact_at(&mut bytes, 0)
        .map_err(|error| format!("reading a received region: {error}"))?;
    let after = file
        .metadata()
        .map_err(|error| format!("examining a received region: {error}"))?;
    #[cfg(target_os = "linux")]
    if after.len() != expected {
        return Err("a received region changed size while it was read".to_string());
    }
    #[cfg(not(target_os = "linux"))]
    if after.len() < expected {
        return Err("a received region changed size while it was read".to_string());
    }
    Ok(bytes)
}

/// Shows an encoded frame is a prefix that names exactly the bytes after
/// it, within the payload ceiling; returns the payload length.
fn validate_encoded_frame(bytes: &[u8]) -> crate::Result<usize> {
    if bytes.len() < HEADER_BYTES {
        return Err(format!(
            "encoded frame is {} bytes, shorter than its {HEADER_BYTES}-byte length prefix",
            bytes.len()
        ));
    }
    let mut prefix = [0_u8; HEADER_BYTES];
    prefix.copy_from_slice(&bytes[..HEADER_BYTES]);
    let payload_len = u64::from_be_bytes(prefix);
    let following = (bytes.len() - HEADER_BYTES) as u64;
    if payload_len != following {
        return Err(format!(
            "encoded frame prefix names {payload_len} payload bytes but {following} follow it"
        ));
    }
    if payload_len > crate::frame::FRAME_PAYLOAD_AT_MOST as u64 {
        return Err(format!(
            "encoded frame payload {payload_len} exceeds the {}-byte limit",
            crate::frame::FRAME_PAYLOAD_AT_MOST
        ));
    }
    usize::try_from(payload_len)
        .map_err(|_| "encoded frame payload length does not fit this target".to_string())
}

/// Sends the single byte `byte` with every file in `files` as
/// `SCM_RIGHTS` ancillary data. Retries when interrupted by a signal.
fn sendmsg_first_byte(stream: &UnixStream, byte: u8, files: &[&File]) -> crate::Result<()> {
    if files.is_empty() {
        return Err("sending frame: internal error, no descriptor to send".to_string());
    }
    let fds: Vec<libc::c_int> = files.iter().map(|file| file.as_raw_fd()).collect();
    let header_len = control_header_len();
    let data_len = fds.len() * std::mem::size_of::<libc::c_int>();
    let cmsg_len = header_len + data_len;
    let control_len = control_bytes_for(fds.len());
    let words = control_words(control_len);
    let mut control = vec![0_usize; words];
    let mut iov = libc::iovec {
        // SAFETY: `byte` is a local that outlives this call.
        iov_base: (&byte as *const u8).cast_mut().cast::<libc::c_void>(),
        iov_len: 1,
    };
    // SAFETY: an all-zero `msghdr` is valid; every field is set below
    // before the call.
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control.as_mut_ptr().cast::<libc::c_void>();
    set_controllen(&mut msg, control_len);
    // SAFETY: `control` holds `control_len` bytes; the header fields and
    // the descriptor array below are written inside it before the call,
    // and the buffer outlives it. `iov` points at `byte` for the call.
    unsafe {
        let cmsg = control.as_mut_ptr().cast::<libc::cmsghdr>();
        set_cmsg_len(cmsg, cmsg_len);
        (*cmsg).cmsg_level = libc::SOL_SOCKET;
        (*cmsg).cmsg_type = libc::SCM_RIGHTS;
        let data = (control.as_mut_ptr().cast::<u8>()).add(header_len).cast::<libc::c_int>();
        std::ptr::copy_nonoverlapping(fds.as_ptr(), data, fds.len());
        loop {
            let sent = libc::sendmsg(stream.as_raw_fd(), &msg, SEND_FLAGS);
            if sent >= 0 {
                if sent == 1 {
                    return Ok(());
                }
                return Err(format!(
                    "sending frame descriptor byte: sendmsg wrote {sent} of 1 byte"
                ));
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(format!("sending frame descriptor byte: {error}"));
            }
        }
    }
}

/// Fills `dst` exactly with `recvmsg` reads of at most [`RECV_CHUNK`]
/// bytes, collecting descriptors into `fds` and setting `truncated` when
/// the kernel cut a descriptor list. Returns `true` only for a clean end
/// of stream before the first byte, when `clean_eof_ok`.
fn recv_exact(
    stream: &UnixStream,
    dst: &mut [u8],
    fds: &mut Vec<OwnedFd>,
    truncated: &mut bool,
    clean_eof_ok: bool,
) -> crate::Result<bool> {
    let mut filled = 0_usize;
    while filled < dst.len() {
        let want = (dst.len() - filled).min(RECV_CHUNK);
        let read = recv_once(stream, &mut dst[filled..filled + want], fds, truncated)?;
        if read == 0 {
            if clean_eof_ok && filled == 0 {
                return Ok(true);
            }
            return Err("receiving frame: the stream ended inside a frame".to_string());
        }
        filled += read;
    }
    Ok(false)
}

/// One `recvmsg` into `buf` (never empty), keeping every descriptor that
/// rides on its bytes and setting `truncated` on `MSG_CTRUNC`. Returns the
/// byte count, zero at end of stream.
fn recv_once(
    stream: &UnixStream,
    buf: &mut [u8],
    fds: &mut Vec<OwnedFd>,
    truncated: &mut bool,
) -> crate::Result<usize> {
    debug_assert!(!buf.is_empty());
    let words = control_words(control_bytes_for(FD_ROOM));
    let mut control = vec![0_usize; words];
    // The capacity handed to the kernel is `CMSG_LEN` of exactly FD_ROOM
    // descriptors, not the aligned `CMSG_SPACE` the buffer has: Linux
    // fits `(capacity - header) / 4` descriptors, so the aligned size
    // would admit one more than the room.
    let control_len = control_header_len() + FD_ROOM * std::mem::size_of::<libc::c_int>();
    let mut iov = libc::iovec {
        iov_base: buf.as_mut_ptr().cast::<libc::c_void>(),
        iov_len: buf.len(),
    };
    // SAFETY: an all-zero `msghdr` is valid; every field is set below
    // before the call.
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control.as_mut_ptr().cast::<libc::c_void>();
    set_controllen(&mut msg, control_len);
    // SAFETY: `iov` describes the caller-provided `buf` for this call,
    // and `control` is aligned storage of at least `control_len` bytes,
    // the length handed to the kernel as the control capacity. The
    // message struct is fully initialized before the call.
    let received = unsafe {
        loop {
            let ret = libc::recvmsg(stream.as_raw_fd(), &mut msg, RECV_FLAGS);
            if ret >= 0 {
                break ret;
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(format!("receiving frame: {error}"));
            }
        }
    };
    if received == 0 {
        return Ok(0);
    }
    let flags = msg.msg_flags;
    let controllen = msg.msg_controllen as usize;
    let ctrunc = flags & libc::MSG_CTRUNC != 0;
    // Parse (and so own) whatever descriptors arrived before anything is
    // judged: on an error path the caller drops `fds`, which closes them
    // instead of leaving raw descriptors behind. A truncation is the
    // caller's to judge once the frame is read whole.
    parse_ancillary(&control, controllen, ctrunc, fds)?;
    if ctrunc {
        *truncated = true;
    }
    usize::try_from(received)
        .map_err(|_| "receiving frame: recvmsg returned an impossible byte count".to_string())
}

/// Walks the control messages the kernel delivered in `control`
/// (`controllen` bytes of it), taking ownership of every descriptor
/// they carry into `fds`.
///
/// Collect first, judge second: every descriptor the kernel installed
/// in the buffer is moved into an owned handle before any error is
/// returned, and collected descriptors are appended to `fds` even on
/// error, so the caller closing its vector on the way out closes all
/// of them and none is left open in the raw buffer. Only then are
/// structural problems reported: a malformed or non-descriptor control
/// message, descriptor data that is not a whole number of descriptors,
/// or non-zero trailing bytes. The count of descriptors is the caller's
/// rule, judged once the frame is whole.
fn parse_ancillary(
    control: &[usize],
    controllen: usize,
    ctrunc: bool,
    fds: &mut Vec<OwnedFd>,
) -> crate::Result<()> {
    if controllen == 0 {
        return Ok(());
    }
    let capacity = control.len() * std::mem::size_of::<usize>();
    if controllen > capacity {
        return Err("receiving frame: ancillary length exceeds its buffer".to_string());
    }
    let header_len = control_header_len();
    let mut collected: Vec<OwnedFd> = Vec::new();
    let mut problem: Option<String> = None;
    if controllen < header_len {
        if !ctrunc {
            problem = Some(format!(
                "receiving frame: ancillary holds {controllen} bytes, under one header"
            ));
        }
    } else {
        let base = control.as_ptr().cast::<u8>();
        let mut offset = 0_usize;
        while offset + header_len <= controllen {
            // SAFETY: `offset` advances by whole aligned control
            // messages from an aligned base, and the length check below
            // keeps every read inside `controllen`. Plain-data header.
            let cmsg = unsafe { &*base.add(offset).cast::<libc::cmsghdr>() };
            let cmsg_len = cmsg.cmsg_len as usize;
            let level = cmsg.cmsg_level;
            let kind = cmsg.cmsg_type;
            let truncated_tail = ctrunc && cmsg_len >= header_len && offset + cmsg_len > controllen;
            if cmsg_len < header_len || (offset + cmsg_len > controllen && !truncated_tail) {
                if problem.is_none() {
                    problem = Some(
                        "receiving frame: malformed ancillary data (bad control-message length)"
                            .to_string(),
                    );
                }
                break;
            }
            let effective_len = if truncated_tail { controllen - offset } else { cmsg_len };
            if level == libc::SOL_SOCKET && kind == libc::SCM_RIGHTS {
                let data_len = effective_len - header_len;
                let fd_size = std::mem::size_of::<libc::c_int>();
                if !truncated_tail && data_len % fd_size != 0 && problem.is_none() {
                    problem = Some(
                        "receiving frame: descriptor data is not a whole number of descriptors"
                            .to_string(),
                    );
                }
                // SAFETY: the descriptor bytes lie within
                // `controllen`; `read_unaligned` promises no alignment.
                let data = unsafe { base.add(offset + header_len) };
                for index in 0..data_len / fd_size {
                    let raw = unsafe {
                        std::ptr::read_unaligned(data.add(index * fd_size).cast::<libc::c_int>())
                    };
                    if raw < 0 {
                        if problem.is_none() {
                            problem =
                                Some("receiving frame: a passed descriptor is negative".into());
                        }
                        continue;
                    }
                    // SAFETY: the kernel installed this descriptor for
                    // this receive alone; taking it once cannot alias.
                    let owned = unsafe { OwnedFd::from_raw_fd(raw) };
                    match mark_received_cloexec(&owned) {
                        Ok(()) => collected.push(owned),
                        Err(error) => {
                            // `owned` drops here, closing the descriptor.
                            if problem.is_none() {
                                problem = Some(error);
                            }
                        }
                    }
                }
            } else if problem.is_none() {
                problem = Some(format!(
                    "receiving frame: unexpected ancillary data (level {level}, type {kind})"
                ));
            }
            if truncated_tail {
                offset = controllen;
                break;
            }
            offset += align_up(cmsg_len, cmsg_alignment());
        }
        if problem.is_none() && !ctrunc && offset < controllen {
            // SAFETY: trailing bytes are inside `controllen` of a live
            // buffer.
            let trailing =
                unsafe { std::slice::from_raw_parts(base.add(offset), controllen - offset) };
            if trailing.iter().any(|byte| *byte != 0) {
                problem = Some(
                    "receiving frame: malformed ancillary data (trailing bytes)".to_string(),
                );
            }
        }
    }
    fds.extend(collected);
    if let Some(problem) = problem {
        return Err(problem);
    }
    Ok(())
}

/// Marks a just-received descriptor close-on-exec where the receive
/// itself could not. On Linux the receive flag already did, atomically.
#[cfg(target_os = "linux")]
fn mark_received_cloexec(_fd: &OwnedFd) -> crate::Result<()> {
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn mark_received_cloexec(fd: &OwnedFd) -> crate::Result<()> {
    // SAFETY: `fd` is a descriptor this receive just owned.
    let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
    if flags < 0 {
        return Err(format!(
            "receiving frame: reading a received descriptor's flags: {}",
            io::Error::last_os_error()
        ));
    }
    // SAFETY: same descriptor, still owned; setting flags cannot race a
    // close because the owner is the only holder.
    let set = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, flags | libc::FD_CLOEXEC) };
    if set < 0 {
        return Err(format!(
            "receiving frame: marking a received descriptor close-on-exec: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

/// Alignment of one control message, as in the `CMSG_ALIGN` a sender on
/// this platform used: the alignment of the control header type.
fn cmsg_alignment() -> usize {
    std::mem::align_of::<libc::cmsghdr>()
}

/// Bytes from a control message start to its data: the header size
/// aligned as `CMSG_DATA` skips it.
fn control_header_len() -> usize {
    align_up(std::mem::size_of::<libc::cmsghdr>(), cmsg_alignment())
}

/// Control buffer bytes for `fd_count` descriptors: one control message
/// holding them (`CMSG_SPACE` of their total size).
fn control_bytes_for(fd_count: usize) -> usize {
    control_header_len() + align_up(fd_count * std::mem::size_of::<libc::c_int>(), cmsg_alignment())
}

/// `usize` words needed to hold `bytes` aligned storage.
fn control_words(bytes: usize) -> usize {
    bytes.div_ceil(std::mem::size_of::<usize>())
}

fn align_up(value: usize, alignment: usize) -> usize {
    debug_assert!(alignment.is_power_of_two());
    (value + alignment - 1) & !(alignment - 1)
}

// Only tiny, internally sized buffers. libc field types vary by target ABI.
fn set_controllen(msg: &mut libc::msghdr, value: usize) {
    msg.msg_controllen = value as _;
}
fn set_cmsg_len(cmsg: *mut libc::cmsghdr, value: usize) {
    // SAFETY: caller passes the aligned header of the live control buffer.
    unsafe { (*cmsg).cmsg_len = value as _ };
}

#[cfg(target_os = "linux")]
fn seals_of(file: &File) -> crate::Result<libc::c_int> {
    // SAFETY: `file` outlives the call and owns its descriptor.
    let seals = unsafe { libc::fcntl(file.as_raw_fd(), F_GET_SEALS) };
    if seals < 0 {
        return Err(format!(
            "reading a region's seals: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(seals)
}

#[cfg(target_os = "linux")]
fn require_read_only(file: &File, what: &str) -> crate::Result<()> {
    // SAFETY: `file` outlives the call and owns its descriptor; `F_GETFL`
    // takes no extra arguments.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 {
        return Err(format!(
            "reading {what}'s access mode: {}",
            io::Error::last_os_error()
        ));
    }
    if flags & libc::O_ACCMODE != libc::O_RDONLY {
        return Err(format!("{what} is not open read-only"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn require_seals(file: &File, needed: libc::c_int, message: &str) -> crate::Result<()> {
    let seals = seals_of(file)?;
    if seals & needed != needed {
        return Err(format!(
            "{message}: region seals {seals:#010x} do not include {needed:#010x}"
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn check_received_region(
    file: &File,
    metadata: &std::fs::Metadata,
    expected: u64,
    len: usize,
) -> crate::Result<()> {
    use std::os::unix::fs::FileTypeExt;
    let kind = metadata.file_type();
    if kind.is_dir()
        || kind.is_symlink()
        || kind.is_char_device()
        || kind.is_block_device()
        || kind.is_fifo()
        || kind.is_socket()
    {
        return Err("a received region is not a memory region".to_string());
    }
    // SAFETY: `file` outlives the call and owns its descriptor.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 {
        return Err(format!(
            "reading a received region's access mode: {}",
            io::Error::last_os_error()
        ));
    }
    if flags & libc::O_ACCMODE != libc::O_RDONLY {
        return Err("a received region is not open read-only".to_string());
    }
    if metadata.len() < expected {
        return Err(format!(
            "a received region holds {} bytes, under the {len} named",
            metadata.len()
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn region_impl(_dir: &Path, data: &[u8]) -> crate::Result<File> {
    use std::io::Seek;

    const MFD_CLOEXEC: libc::c_uint = 0x0001;
    const MFD_ALLOW_SEALING: libc::c_uint = 0x0002;
    // SAFETY: the name is a NUL-terminated string literal for the call.
    let raw = unsafe {
        libc::memfd_create(
            b"neon-decode-region\0".as_ptr().cast::<libc::c_char>(),
            MFD_CLOEXEC | MFD_ALLOW_SEALING,
        )
    };
    if raw < 0 {
        return Err(format!(
            "creating a sealed region (memfd_create): {}",
            io::Error::last_os_error()
        ));
    }
    // SAFETY: `raw` is a fresh descriptor owned by this call alone.
    let mut file = unsafe { File::from_raw_fd(raw) };
    file.write_all(data)
        .map_err(|error| format!("writing a sealed region: {error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("examining a sealed region: {error}"))?;
    if metadata.len() != data.len() as u64 {
        return Err(format!(
            "writing a sealed region: region holds {} bytes, not {}",
            metadata.len(),
            data.len()
        ));
    }
    file.seek(io::SeekFrom::Start(0))
        .map_err(|error| format!("rewinding a sealed region: {error}"))?;
    // SAFETY: `file` outlives the call and owns its descriptor.
    let sealed = unsafe { libc::fcntl(file.as_raw_fd(), F_ADD_SEALS, ALL_SEALS) };
    if sealed < 0 {
        return Err(format!(
            "sealing a region: {}",
            io::Error::last_os_error()
        ));
    }
    require_seals(&file, ALL_SEALS, "a created region is not sealed")?;
    Ok(file)
}

#[cfg(not(target_os = "linux"))]
fn region_impl(dir: &Path, data: &[u8]) -> crate::Result<File> {
    use std::fs::OpenOptions;
    use std::os::unix::fs::OpenOptionsExt;

    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::symlink_metadata(dir)
        .map_err(|error| format!("examining the region directory: {error}"))?;
    // SAFETY: geteuid has no preconditions.
    if !metadata.is_dir() || metadata.mode() & 0o777 != 0o700 || metadata.uid() != unsafe { libc::geteuid() } {
        return Err("region directory must be private and mode 0700".to_string());
    }
    // Names are exclusive (`create_new`); a collision retries under a
    // fresh name rather than ever opening another holder's file.
    for _attempt in 0..64 {
        let path = dir.join(temp_region_name());
        let writer = match OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path) {
            Ok(writer) => writer,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("creating a region temp file: {error}")),
        };
        return finish_temp_region(writer, &path, data);
    }
    Err("creating a region temp file: no unused name in 64 attempts".to_string())
}

/// Writes `data` on the writable temp file, closes it, reopens the file
/// read-only and unlinks its name. On any failure the temp name is
/// removed again and no descriptor is returned.
#[cfg(not(target_os = "linux"))]
fn finish_temp_region(writer: File, path: &Path, data: &[u8]) -> crate::Result<File> {
    use std::fs::OpenOptions;
    use std::os::unix::fs::{PermissionsExt, MetadataExt, OpenOptionsExt};

    let built = (|| -> crate::Result<File> {
        let mut writer = writer;
        // The creation mode is filtered by the umask; the file must be
        // exactly owner-only whatever the umask was.
        writer
            .set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("making a region temp file owner-only: {error}"))?;
        writer
            .write_all(data)
            .map_err(|error| format!("writing a region temp file: {error}"))?;
        let written = writer
            .metadata()
            .map_err(|error| format!("examining a region temp file: {error}"))?;
        if written.len() != data.len() as u64 {
            return Err(format!(
                "writing a region temp file: file holds {} bytes, not {}",
                written.len(),
                data.len()
            ));
        }
        // Close the writable descriptor before opening the read-only
        // one: at no instant are both held, and none is kept after.
        drop(writer);
        let reader = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(|error| format!("opening a region read-only: {error}"))?;
        let reopened = reader
            .metadata()
            .map_err(|error| format!("examining a region temp file: {error}"))?;
        if !reopened.is_file() || reopened.len() != data.len() as u64
            || reopened.ino() != written.ino() || reopened.dev() != written.dev() {
            return Err(
                "opening a region: the reopened file is not the region just written"
                    .to_string(),
            );
        }
        // Unlink before the descriptor can be passed: no name remains
        // by which the region could be opened again.
        std::fs::remove_file(path)
            .map_err(|error| format!("unlinking a region temp file before it is passed: {error}"))?;
        Ok(reader)
    })();
    match built {
        Ok(reader) => Ok(reader),
        Err(error) => {
            let _ = std::fs::remove_file(path);
            Err(error)
        }
    }
}

/// A temp file name for a region attempt: process, an in-process
/// counter, the time, and eight bytes of OS randomness when the system
/// offers it. Unpredictability is a backstop only; the directory and
/// the file's own 0600 mode are the boundary.
#[cfg(not(target_os = "linux"))]
fn temp_region_name() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let counter = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let mut random_bytes = [0_u8; 8];
    let random = match File::open("/dev/urandom") {
        Ok(mut source) => source.read_exact(&mut random_bytes).map_or(0, |()| {
            u64::from_le_bytes(random_bytes)
        }),
        Err(_) => 0,
    };
    format!(
        ".neon-region-{}-{counter}-{nanos:032x}-{random:016x}",
        std::process::id()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::fs;
    #[cfg(target_os = "linux")]
    use std::fs::File;
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    fn frame(op: &str, request_id: u64, body: Value) -> crate::frame::Frame {
        crate::frame::Frame::new(op, request_id, body)
    }

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let unique = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "neon-decode-transport-test-{}-{tag}-{unique}",
                std::process::id()
            ));
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn patterned(len: usize) -> Vec<u8> {
        (0..len).map(|index| (index % 251) as u8).collect()
    }

    #[cfg(target_os = "linux")]
    fn plain_file(dir: &Path, name: &str, data: &[u8]) -> File {
        let path = dir.join(name);
        let mut writer = fs::File::create(&path).unwrap();
        writer.write_all(data).unwrap();
        drop(writer);
        fs::File::open(path).unwrap()
    }

    #[test]
    fn frame_without_descriptor_round_trips() {
        let (sender, receiver) = UnixStream::pair().unwrap();
        let frame = frame("hello", 7, json!({"worker": {"kind": "neon-decode"}}));
        send(&sender, &frame, None).unwrap();
        let (got, fd) = recv(&receiver).unwrap().unwrap();
        assert_eq!(got.v, 1);
        assert_eq!(got.op, "hello");
        assert_eq!(got.request_id, 7);
        assert_eq!(got.epoch, None);
        assert_eq!(got.seq, None);
        assert_eq!(got.body, json!({"worker": {"kind": "neon-decode"}}));
        assert!(fd.is_none());
    }

    #[test]
    fn epoch_and_seq_survive_the_wire() {
        let (sender, receiver) = UnixStream::pair().unwrap();
        let mut frame = frame("generate", 42, json!({"params": {}}));
        frame.epoch = Some("0123456789abcdef0123456789abcdef".to_string());
        frame.seq = Some(7);
        send(&sender, &frame, None).unwrap();
        let (got, _) = recv(&receiver).unwrap().unwrap();
        assert_eq!(got.epoch.as_deref(), Some("0123456789abcdef0123456789abcdef"));
        assert_eq!(got.seq, Some(7));
        assert_eq!(got.body, json!({"params": {}}));
    }

    #[test]
    fn region_descriptor_rides_with_its_frame() {
        let dir = TestDir::new("rides");
        let data = patterned(70_001);
        let region = region(dir.path(), &data).unwrap();
        let (sender, receiver) = UnixStream::pair().unwrap();
        let body = json!({
            "input": {"buffer_id": 3, "fd_index": 0, "offset": 0,
                      "length": data.len(), "encoding": "chat_json"}
        });
        send(&sender, &frame("generate", 3, body), Some(&region)).unwrap();
        let (got, fd) = recv(&receiver).unwrap().unwrap();
        assert_eq!(got.op, "generate");
        assert_eq!(got.request_id, 3);
        let received = fd.expect("the frame must carry its region descriptor");
        assert_eq!(read_region(received, data.len(), data.len()).unwrap(), data);
        // The sender's own copy still reads the same bytes afterwards.
        let again = region.try_clone().unwrap();
        assert_eq!(read_region(again, data.len(), data.len()).unwrap(), data);
    }

    #[test]
    fn clean_eof_is_none_and_eof_after_a_frame_is_none() {
        let (peer, stream) = UnixStream::pair().unwrap();
        drop(peer);
        assert!(recv(&stream).unwrap().is_none());

        let (sender, receiver) = UnixStream::pair().unwrap();
        send(&sender, &frame("stats", 1, json!({})), None).unwrap();
        assert!(recv(&receiver).unwrap().is_some());
        drop(sender);
        assert!(recv(&receiver).unwrap().is_none());
    }

    #[test]
    fn eof_inside_a_header_and_inside_a_payload_are_errors() {
        let (mut peer, stream) = UnixStream::pair().unwrap();
        peer.write_all(&[0, 0, 0]).unwrap();
        drop(peer);
        let error = recv(&stream).unwrap_err();
        assert!(error.contains("ended inside a frame"), "{error}");

        let (mut peer, stream) = UnixStream::pair().unwrap();
        let mut bytes = 10_u64.to_be_bytes().to_vec();
        bytes.extend_from_slice(b"abc");
        peer.write_all(&bytes).unwrap();
        drop(peer);
        let error = recv(&stream).unwrap_err();
        assert!(error.contains("ended inside a frame"), "{error}");
    }

    #[test]
    fn an_overlong_prefix_is_refused_before_its_payload() {
        let (mut peer, stream) = UnixStream::pair().unwrap();
        let too_long = (crate::frame::FRAME_PAYLOAD_AT_MOST as u64 + 1).to_be_bytes();
        peer.write_all(&too_long).unwrap();
        // The peer stays open and sends nothing more: refusal must not
        // wait for a payload that fits the lie.
        let error = recv(&stream).unwrap_err();
        assert!(error.contains("exceeds"), "{error}");
    }

    #[test]
    fn a_payload_that_is_not_a_frame_is_an_error() {
        let (mut peer, stream) = UnixStream::pair().unwrap();
        let payload = b"not a frame";
        let mut bytes = (payload.len() as u64).to_be_bytes().to_vec();
        bytes.extend_from_slice(payload);
        peer.write_all(&bytes).unwrap();
        assert!(recv(&stream).is_err());
    }

    #[test]
    fn pipelined_frames_keep_their_own_descriptors() {
        let dir = TestDir::new("pipelined");
        let data = b"{\"messages\": []}";
        let region = region(dir.path(), data).unwrap();
        let (sender, receiver) = UnixStream::pair().unwrap();
        send(&sender, &frame("hello", 1, json!({})), None).unwrap();
        send(&sender, &frame("generate", 2, json!({})), Some(&region)).unwrap();
        send(&sender, &frame("stats", 3, json!({})), None).unwrap();

        let (first, first_fd) = recv(&receiver).unwrap().unwrap();
        assert_eq!((first.request_id, first_fd.is_none()), (1, true));
        let (second, second_fd) = recv(&receiver).unwrap().unwrap();
        assert_eq!(second.request_id, 2);
        let second_fd = second_fd.expect("the middle frame carries the region");
        assert_eq!(
            read_region(second_fd, data.len(), data.len()).unwrap(),
            data.to_vec()
        );
        let (third, third_fd) = recv(&receiver).unwrap().unwrap();
        assert_eq!((third.request_id, third_fd.is_none()), (3, true));
    }

    #[test]
    fn descriptor_must_arrive_with_the_prefix_first_byte() {
        let dir = TestDir::new("late-fd");
        let file = region(dir.path(), b"x").unwrap();
        let (mut sender, receiver) = UnixStream::pair().unwrap();
        let bytes = crate::frame::encode(&frame("generate",1,json!({}))).unwrap();
        sender.write_all(&bytes[..1]).unwrap();
        sendmsg_first_byte(&sender,bytes[1],&[&file]).unwrap();
        sender.write_all(&bytes[2..]).unwrap();
        assert!(recv(&receiver).is_err());
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn no_writable_descriptor_or_name_after_creation() {
        use std::os::unix::fs::MetadataExt;
        let dir = TestDir::new("readonly");
        let mut file = region(dir.path(), b"abc").unwrap();
        let metadata = file.metadata().unwrap();
        assert_eq!(metadata.mode() & 0o777,0o600);
        assert_eq!(metadata.nlink(),0);
        assert!(file.write_all(b"x").is_err());
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
        assert_eq!(read_region(file,3,3).unwrap().as_slice(),b"abc");
    }

    #[test]
    fn a_frame_carrying_two_descriptors_is_refused() {
        let dir = TestDir::new("two-fds");
        let first = region(dir.path(), b"one").unwrap();
        let second = region(dir.path(), b"two").unwrap();
        let (mut sender, receiver) = UnixStream::pair().unwrap();
        let bytes = crate::frame::encode(&frame("generate", 9, json!({}))).unwrap();
        sendmsg_first_byte(&sender, bytes[0], &[&first, &second]).unwrap();
        sender.write_all(&bytes[1..]).unwrap();
        let error = recv(&receiver).unwrap_err();
        assert!(error.contains("more than one descriptor"), "{error}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_frame_carrying_more_descriptors_than_the_room_is_refused() {
        let dir = TestDir::new("many-fds");
        let regions: Vec<File> = (0..9)
            .map(|index| region(dir.path(), format!("region-{index}").as_bytes()).unwrap())
            .collect();
        let files: Vec<&File> = regions.iter().collect();
        let (mut sender, receiver) = UnixStream::pair().unwrap();
        let bytes = crate::frame::encode(&frame("generate", 10, json!({}))).unwrap();
        sendmsg_first_byte(&sender, bytes[0], &files).unwrap();
        sender.write_all(&bytes[1..]).unwrap();
        let error = recv(&receiver).unwrap_err();
        assert!(error.contains("descriptor"), "{error}");
    }

    /// `count` sealed read-only regions, region `i` holding `"index-file-{i}"`.
    fn numbered_regions(dir: &Path, count: usize) -> Vec<File> {
        (0..count)
            .map(|index| readonly_region(dir, format!("index-file-{index}").as_bytes()).unwrap())
            .collect()
    }

    fn read_whole(file: &File) -> Vec<u8> {
        let len = file.metadata().unwrap().len() as usize;
        read_region(file.try_clone().unwrap(), len, len).unwrap()
    }

    #[test]
    fn sixty_four_descriptors_arrive_in_order_with_their_frame() {
        let dir = TestDir::new("sixty-four");
        let regions = numbered_regions(dir.path(), MAX_FDS_PER_FRAME);
        let files: Vec<&File> = regions.iter().collect();
        let (sender, receiver) = UnixStream::pair().unwrap();
        send_with_descriptors(&sender, &frame("index.stage", 5, json!({"files": []})), &files).unwrap();
        send(&sender, &frame("index.list", 6, json!({})), None).unwrap();
        let received = recv_with_descriptors(&receiver).unwrap().unwrap();
        assert_eq!((received.frame.op.as_str(), received.frame.request_id), ("index.stage", 5));
        assert!(!received.truncated);
        assert!(!received.carries_more_than(MAX_FDS_PER_FRAME));
        assert!(received.carries_more_than(1));
        assert_eq!(received.files.len(), MAX_FDS_PER_FRAME);
        for (index, file) in received.files.iter().enumerate() {
            assert_eq!(read_whole(file), format!("index-file-{index}").into_bytes());
            check_index_fd(file, format!("index-file-{index}").len() as u64).unwrap();
        }
        let next = recv_with_descriptors(&receiver).unwrap().unwrap();
        assert_eq!((next.frame.request_id, next.files.len()), (6, 0));
    }

    #[test]
    fn sixty_five_and_sixty_six_descriptors_are_seen_whole_and_the_stream_stays_usable() {
        let dir = TestDir::new("sixty-five");
        let regions = numbered_regions(dir.path(), MAX_FDS_PER_FRAME + 2);
        let (sender, receiver) = UnixStream::pair().unwrap();
        for (count, request_id) in [(MAX_FDS_PER_FRAME + 1, 7_u64), (MAX_FDS_PER_FRAME + 2, 8)] {
            let files: Vec<&File> = regions[..count].iter().collect();
            send_with_descriptors(&sender, &frame("index.attach", request_id, json!({})), &files).unwrap();
            send(&sender, &frame("hello", request_id + 100, json!({})), None).unwrap();
            let received = recv_with_descriptors(&receiver).unwrap().unwrap();
            assert_eq!(received.frame.request_id, request_id);
            assert!(received.carries_more_than(MAX_FDS_PER_FRAME));
            assert_eq!(received.files.len(), count.min(FD_ROOM));
            assert_eq!(received.truncated, count > FD_ROOM);
            drop(received);
            let next = recv_with_descriptors(&receiver).unwrap().unwrap();
            assert_eq!((next.frame.request_id, next.files.len()), (request_id + 100, 0));
        }
    }

    #[test]
    fn recv_keeps_the_one_descriptor_rule_after_reading_the_frame_whole() {
        let dir = TestDir::new("one-rule");
        let regions = numbered_regions(dir.path(), MAX_FDS_PER_FRAME + 2);
        for count in [2, MAX_FDS_PER_FRAME, MAX_FDS_PER_FRAME + 2] {
            let files: Vec<&File> = regions[..count].iter().collect();
            let (sender, receiver) = UnixStream::pair().unwrap();
            send_with_descriptors(&sender, &frame("generate", 11, json!({})), &files).unwrap();
            let error = recv(&receiver).unwrap_err();
            assert!(error.contains("more than one descriptor"), "{count}: {error}");
        }
    }

    #[test]
    fn parse_ancillary_owns_and_closes_fds_under_bsd_ctrunc_overlong_cmsg_len() {
        let dir = TestDir::new("bsd-ctrunc");
        let file = readonly_region(dir.path(), b"trunc").unwrap();
        // SAFETY: duplicating a live descriptor owned by `file`.
        let dup_raw = unsafe { libc::dup(file.as_raw_fd()) };
        assert!(dup_raw >= 0);
        let header_len = control_header_len();
        let fd_size = std::mem::size_of::<libc::c_int>();
        let delivered = header_len + fd_size;
        let mut control = vec![0_usize; control_words(delivered)];
        // Write a BSD/XNU-style truncated SCM_RIGHTS header whose cmsg_len names 2 fds
        // while `controllen` only holds 1 fd.
        unsafe {
            let cmsg = control.as_mut_ptr().cast::<libc::cmsghdr>();
            set_cmsg_len(cmsg, header_len + 2 * fd_size);
            (*cmsg).cmsg_level = libc::SOL_SOCKET;
            (*cmsg).cmsg_type = libc::SCM_RIGHTS;
            let data = (control.as_mut_ptr().cast::<u8>()).add(header_len).cast::<libc::c_int>();
            std::ptr::write_unaligned(data, dup_raw);
        }
        // Without MSG_CTRUNC, an overlong cmsg_len is still rejected as malformed.
        let mut rejected = Vec::new();
        assert!(parse_ancillary(&control, delivered, false, &mut rejected).is_err());
        assert!(rejected.is_empty());
        // With MSG_CTRUNC, the delivered descriptor is taken into `OwnedFd` and closed on drop.
        let mut owned = Vec::new();
        parse_ancillary(&control, delivered, true, &mut owned).unwrap();
        assert_eq!(owned.len(), 1);
        assert_eq!(owned[0].as_raw_fd(), dup_raw);
        drop(owned);
        // SAFETY: verifying `dup_raw` was closed when `owned` dropped.
        assert_eq!(unsafe { libc::fcntl(dup_raw, libc::F_GETFD) }, -1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn index_descriptor_check_wants_a_sealed_read_only_file_of_the_named_length() {
        let dir = TestDir::new("index-check");
        let sealed = readonly_region(dir.path(), b"ONIXTAIL index bytes").unwrap();
        check_index_fd(&sealed, 20).unwrap();
        for wrong in [0_u64, 19, 21] {
            let error = check_index_fd(&sealed, wrong).unwrap_err();
            assert!(error.contains("bytes"), "{wrong}: {error}");
        }
        // `region` hands back the memfd's own read-write descriptor.
        let writable = region(dir.path(), b"ONIXTAIL index bytes").unwrap();
        let error = check_index_fd(&writable, 20).unwrap_err();
        assert!(error.contains("read-only"), "{error}");
        let plain = plain_file(dir.path(), "plain", b"ONIXTAIL index bytes");
        let error = check_index_fd(&plain, 20).unwrap_err();
        assert!(error.contains("seal"), "{error}");
        let directory = fs::File::open(dir.path()).unwrap();
        assert!(check_index_fd(&directory, 0).is_err());
    }

    #[test]
    fn a_large_frame_arrives_whole_across_many_reads() {
        let text = "x".repeat(1_500_000);
        let frame = frame("final", 99, json!({"data": text}));
        let (sender, receiver) = UnixStream::pair().unwrap();
        std::thread::scope(|scope| {
            let sender = &sender;
            let frame = &frame;
            scope.spawn(move || send(sender, frame, None).unwrap());
            let (got, fd) = recv(&receiver).unwrap().unwrap();
            assert!(fd.is_none());
            assert_eq!(got.body["data"].as_str(), Some(text.as_str()));
        });
    }

    #[test]
    fn validate_encoded_frame_checks_prefix_and_ceiling() {
        assert!(validate_encoded_frame(&[1, 2, 3]).is_err());
        let mut bytes = crate::frame::encode(&frame("hello", 1, json!({}))).unwrap();
        assert_eq!(
            validate_encoded_frame(&bytes).unwrap(),
            bytes.len() - HEADER_BYTES
        );
        bytes[..HEADER_BYTES].copy_from_slice(&(u64::MAX).to_be_bytes());
        assert!(validate_encoded_frame(&bytes).is_err());
    }

    #[test]
    fn region_round_trips_through_read_region() {
        let dir = TestDir::new("roundtrip");
        let data = patterned(1_048_813);
        let file = region(dir.path(), &data).unwrap();
        assert_eq!(file.metadata().unwrap().len(), data.len() as u64);
        assert_eq!(read_region(file, data.len(), data.len()).unwrap(), data);
    }

    #[test]
    fn an_empty_region_round_trips() {
        let dir = TestDir::new("empty");
        let file = region(dir.path(), b"").unwrap();
        assert_eq!(read_region(file, 0, 0).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn read_region_refuses_oversize_lengths_and_a_tight_limit() {
        let dir = TestDir::new("lengths");
        let data = patterned(100);
        let file = region(dir.path(), &data).unwrap();
        // Longer than the region itself, and a limit under the named
        // length: refused on every platform.
        for (len, limit) in [(101_usize, 200_usize), (100, 99)] {
            let cloned = file.try_clone().unwrap();
            assert!(
                read_region(cloned, len, limit).is_err(),
                "len {len} limit {limit} must be refused"
            );
        }
        let cloned = file.try_clone().unwrap();
        assert_eq!(read_region(cloned, 100, 100).unwrap(), data);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn read_region_linux_refuses_a_length_under_the_region() {
        // Linux requires the descriptor to hold exactly the named
        // length; elsewhere a shorter named length reads a prefix of a
        // shared-memory object (see `read_region`).
        let dir = TestDir::new("shorter");
        let data = patterned(100);
        let file = region(dir.path(), &data).unwrap();
        for len in [99_usize, 0] {
            let cloned = file.try_clone().unwrap();
            assert!(
                read_region(cloned, len, 100).is_err(),
                "len {len} must be refused"
            );
        }
    }

    #[test]
    fn read_region_refuses_a_directory() {
        let dir = TestDir::new("directory");
        let directory = fs::File::open(dir.path()).unwrap();
        assert!(read_region(directory, 0, 0).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_regions_are_sealed_and_unsealed_files_are_refused() {
        let dir = TestDir::new("sealed");
        let data = b"sealed bytes";
        let file = region(dir.path(), data).unwrap();
        let seals = seals_of(&file).unwrap();
        assert_eq!(seals & REQUIRED_SEALS, REQUIRED_SEALS);
        assert_ne!(seals & F_SEAL_SEAL, 0);
        // Once sealed, growth through this descriptor is refused.
        let mut cloned = file.try_clone().unwrap();
        assert!(cloned.write_all(b"more").is_err());
        assert_eq!(
            read_region(file.try_clone().unwrap(), data.len(), data.len()).unwrap(),
            data.to_vec()
        );

        let plain = plain_file(dir.path(), "plain", data);
        let error = read_region(plain, data.len(), data.len()).unwrap_err();
        assert!(error.contains("seal"), "{error}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_region_needs_no_directory() {
        let missing = Path::new("region-dir-that-does-not-exist");
        let file = region(missing, b"memfd").unwrap();
        assert_eq!(read_region(file, 5, 5).unwrap(), b"memfd".to_vec());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn recv_hands_back_even_an_unsealed_descriptor_for_read_region_to_refuse() {
        // Framing and proof are separate layers: `recv` delivers the
        // descriptor, `read_region` is what refuses it on Linux.
        let dir = TestDir::new("unsealed");
        let data = b"plain bytes";
        let plain = plain_file(dir.path(), "plain", data);
        let (sender, receiver) = UnixStream::pair().unwrap();
        send(&sender, &frame("generate", 4, json!({})), Some(&plain)).unwrap();
        let (_, fd) = recv(&receiver).unwrap().unwrap();
        let received = fd.unwrap();
        assert!(read_region(received, data.len(), data.len()).is_err());
    }

    /// A model in a memfd, reopened read-only as a launcher hands it over:
    /// made without sealing for `None`, else sealable and given `seals`.
    #[cfg(target_os = "linux")]
    fn model_memfd(seals: Option<libc::c_int>) -> File {
        let sealing = seals.map_or(0, |_| libc::MFD_ALLOW_SEALING);
        // SAFETY: the name is a NUL-terminated string literal for the call.
        let raw = unsafe { libc::memfd_create(c"model".as_ptr(), libc::MFD_CLOEXEC | sealing) };
        assert!(raw >= 0, "memfd_create: {}", io::Error::last_os_error());
        // SAFETY: `raw` is a fresh descriptor owned by this call alone.
        let mut memfd = unsafe { File::from_raw_fd(raw) };
        memfd.write_all(b"model").unwrap();
        if let Some(seals) = seals {
            // SAFETY: `memfd` outlives the call and owns its descriptor.
            let added = unsafe { libc::fcntl(memfd.as_raw_fd(), F_ADD_SEALS, seals) };
            assert_eq!(added, 0, "F_ADD_SEALS: {}", io::Error::last_os_error());
        }
        File::open(format!("/proc/self/fd/{}", memfd.as_raw_fd())).unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn model_descriptor_plain_file_on_a_memory_file_system_is_taken() {
        // A folder counts by the kernel's answer for a new plain file there, not by its name.
        for folder in [std::env::temp_dir(), "/dev/shm".into(), "/tmp".into()] {
            let path = folder.join(format!("neon-decode-model-on-memory-{}", std::process::id()));
            if fs::create_dir(&path).is_err() {
                continue;
            }
            let dir = TestDir(path);
            let model = plain_file(dir.path(), "model", b"model");
            if seals_of(&model) != Ok(F_SEAL_SEAL) {
                continue;
            }
            assert_eq!(check_model_fd(&model), Ok(5));
            println!("memory-fs: proven at {}", folder.display());
            return;
        }
        println!("memory-fs: NOT AT HAND");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn model_descriptor_that_can_never_be_sealed_is_taken() {
        let model = model_memfd(None);
        assert_eq!(seals_of(&model), Ok(F_SEAL_SEAL));
        assert_eq!(check_model_fd(&model), Ok(5));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn model_descriptor_sealable_and_unsealed_is_refused() {
        let model = model_memfd(Some(0));
        assert_eq!(seals_of(&model), Ok(0));
        assert_eq!(check_model_fd(&model), Err("unsealed model".to_string()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn model_descriptor_with_only_the_write_seal_is_refused() {
        let model = model_memfd(Some(F_SEAL_WRITE));
        assert_eq!(seals_of(&model), Ok(F_SEAL_WRITE));
        assert_eq!(check_model_fd(&model), Err("unsealed model".to_string()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn model_descriptor_with_write_grow_and_shrink_seals_is_taken() {
        let model = model_memfd(Some(REQUIRED_SEALS));
        assert_eq!(seals_of(&model), Ok(REQUIRED_SEALS));
        assert_eq!(check_model_fd(&model), Ok(5));
    }
}
