//! A protected pathname is provisioned for one person. The peer's JSON does not
//! authenticate it: check both ends of the connect, including Linux peer credentials.
use super::{Acceptance, Binding, Fault, Profile, Receiver, Reply, Request};
use crate::clock::{ClockError, ClockResult, canon_profile, current_euid, valid};
use std::collections::HashSet;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

// The user namespace may map a read-only host owner to overflowuid. Only
// the immediate parent and socket must actually belong to this operator.
fn directory_ok(immediate: bool, uid: u32, mode: u32) -> bool {
    if immediate {
        uid == current_euid() && mode & 0o022 == 0
    } else {
        mode & 0o022 == 0 || mode & 0o1000 != 0
    }
}

fn endpoint(path: &Path, new: &Path) -> Option<(u64, u64)> {
    let m = path.symlink_metadata().ok()?;
    if !m.file_type().is_socket()
        || m.uid() != current_euid()
        || m.nlink() != 1
        || m.mode() & 0o022 != 0
    {
        return None;
    }
    if path.starts_with(new) || path.canonicalize().ok()?.as_os_str() != path.as_os_str() {
        return None;
    }
    for (i, dir) in path.parent()?.ancestors().enumerate() {
        let m = dir.symlink_metadata().ok()?;
        if !m.is_dir() || !directory_ok(i == 0, m.uid(), m.mode()) {
            return None;
        }
    }
    Some((m.dev(), m.ino()))
}

pub(super) fn validate(p: &Profile) -> ClockResult<()> {
    let mut people = HashSet::new();
    let mut sockets = HashSet::new();
    let new = canon_profile(&p.new)?;
    let seats = fs::metadata(&p.seats).map_err(|_| ClockError::InvalidProfile)?;
    sockets.insert((seats.dev(), seats.ino()));
    for r in &p.receivers {
        let socket = endpoint(&r.socket, &new).ok_or(ClockError::InvalidProfile)?;
        valid(people.insert(r.person) && sockets.insert(socket))?;
    }
    Ok(())
}

fn operator_peer(s: &UnixStream) -> bool {
    unsafe extern "C" {
        fn getsockopt(fd: i32, level: i32, opt: i32, value: *mut i32, len: *mut u32) -> i32;
    }
    const SOL_SOCKET: i32 = 1;
    const SO_PEERCRED: i32 = 17;
    let mut cred = [0u32; 3];
    let size = std::mem::size_of_val(&cred) as u32;
    let mut len = size;
    // SAFETY: live fd; Linux ucred is pid, uid, gid, each one 32-bit word.
    let rc = unsafe {
        getsockopt(
            s.as_raw_fd(),
            SOL_SOCKET,
            SO_PEERCRED,
            cred.as_mut_ptr().cast(),
            &mut len,
        )
    };
    rc == 0 && len == size && cred[1] == current_euid()
}

pub(super) fn connect(p: &Profile, r: &Receiver) -> Result<UnixStream, Fault> {
    if !p.receivers.contains(r) {
        return Err(Fault::NoReceiver);
    }
    let new = p.new.canonicalize().map_err(|_| Fault::Unavailable)?;
    let before = endpoint(&r.socket, &new).ok_or(Fault::NoReceiver)?;
    let stream = UnixStream::connect(&r.socket).map_err(|_| Fault::NoReceiver)?;
    if !operator_peer(&stream) || endpoint(&r.socket, &new) != Some(before) {
        return Err(Fault::Denied);
    }
    Ok(stream)
}

fn exchange_line(mut s: UnixStream, request: &Request) -> io::Result<Vec<u8>> {
    const TIMEOUT: Duration = Duration::from_secs(2);
    // A maximum answer can use six escaped bytes for each byte of text.
    const MAX_LINE: u64 = 32 * 1024;
    let mut bytes = serde_json::to_vec(request)?;
    bytes.push(b'\n');
    s.set_write_timeout(Some(TIMEOUT))?;
    s.write_all(&bytes)?;
    let until = Instant::now() + TIMEOUT;
    let mut input = BufReader::new(s.take(MAX_LINE));
    let mut line = Vec::new();
    loop {
        input
            .get_ref()
            .get_ref()
            .set_read_timeout(Some(until.saturating_duration_since(Instant::now())))?;
        let chunk = input.fill_buf()?;
        if chunk.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if let Some(i) = chunk.iter().position(|&c| c == b'\n') {
            line.extend_from_slice(&chunk[..i]);
            return Ok(line);
        }
        line.extend_from_slice(chunk);
        let n = chunk.len();
        input.consume(n);
    }
}

pub(super) fn exchange(s: UnixStream, request: Request) -> Result<Reply, Fault> {
    let line = exchange_line(s, &request).map_err(|_| Fault::Unknown)?;
    let raw = crate::clock::json_bytes(&line).map_err(|_| Fault::Unknown)?;
    let reply: Reply = serde_json::from_value(raw.clone()).map_err(|_| Fault::Unknown)?;
    if raw != serde_json::json!(reply) {
        return Err(Fault::Unknown);
    }
    Ok(reply)
}

pub(super) fn check(
    reply: &Reply,
    binding: &Binding,
    prior: Option<core_base::Id>,
) -> Result<(), Fault> {
    let accepted: &Acceptance = match reply {
        Reply::Accepted(a) => a,
        Reply::Finished(o) => {
            if o.answer == o.accepted.receipt
                || o.answer == binding.key.item
                || o.text.trim().is_empty()
                || o.text.len() > 4096
                || o.text.chars().any(char::is_control)
            {
                return Err(Fault::Mismatch);
            }
            &o.accepted
        }
        Reply::Refused(f) => return Err(f.clone()),
        Reply::Missing => return Err(Fault::Unknown),
    };
    if &accepted.binding != binding || prior.is_some_and(|id| id != accepted.receipt) {
        return Err(Fault::Mismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    #[test]
    fn user_namespace_ancestors_are_not_socket_parents() {
        assert!(directory_ok(false, 65534, 0o755));
        assert!(directory_ok(false, current_euid(), 0o1777));
        // Use a short, canonical base for the socket; vary the ancestors we own.
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let parent = root.path().join("private");
        let new = root.path().join("new");
        fs::create_dir(&parent).unwrap();
        let path = parent.join("sock");
        let _listener = UnixListener::bind(&path).unwrap();
        let chmod =
            |p: &Path, mode| fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
        chmod(&path, 0o600);
        chmod(&parent, 0o700);
        chmod(root.path(), 0o1777);
        assert!(endpoint(&path, &new).is_some());
        chmod(&parent, 0o1777);
        assert!(endpoint(&path, &new).is_none());
        chmod(&parent, 0o700);
        for mode in [0o777, 0o775] {
            chmod(root.path(), mode);
            assert!(endpoint(&path, &new).is_none());
        }
    }
}
