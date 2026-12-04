//! The supervisor's system calls on Linux, raw (the workspace keeps no libc): the sealed copy of a build's bytes, the
//! close of the host's descriptors at the exec, the wait that does not reap, the kill of a child's process group, and
//! the Landlock fence ([`super::Fence::landlock`]): the ruleset the host makes before the fork and the steps the child
//! takes between its fork and its exec.
//!
//! What a child behind it can NOT do: read, list or run anything of the file system but beneath the host's readable
//! folders (and its own sealed program); write, make, rename or remove any file; change a file's mode, owner, times,
//! extended attributes or flags (Landlock's rights do not cover these: the system-call filter refuses them); reach a
//! network (it has a network namespace of its own, with only a loopback that is down); signal a process or reach an
//! abstract socket outside its own Landlock domain; make a Unix socket, so reach no socket that is a file (Landlock does
//! not stop that connect: the filter refuses `socket` for Unix sockets and `io_uring_setup`, and ends a child that
//! calls through another system-call table); leave its process group (`setsid` and `setpgid` are refused), so the kill
//! of the group ends every process it started; gain a privilege (no new privileges; its user namespace maps no user).
//! What it does NOT stop: it can read every file beneath the readable folders and take a lock on one it can read, and
//! it is held to no memory, processor or process count bound but the step's time.

use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

#[cfg(target_arch = "x86_64")]
mod numbers {
    pub const PRCTL: usize = 157;
    pub const UNSHARE: usize = 272;
    pub const KILL_PROCESS: usize = 62;
    pub const FCNTL: usize = 72;
    pub const MEMFD_CREATE: usize = 319;
    pub const WAITID: usize = 247;
    pub const SOCKET: u32 = 41;
    pub const IOCTL: u32 = 16;
    pub const AUDIT_ARCH: u32 = 0xC000_003E;
    /// Refused behind the Landlock fence: `setsid`, `setpgid`, and every call that changes a file's mode, owner,
    /// times or extended attributes (chmod, fchmod, chown, fchown, lchown, utime, setxattr, lsetxattr, fsetxattr,
    /// removexattr, lremovexattr, fremovexattr, utimes, fchownat, futimesat, fchmodat, utimensat).
    pub const REFUSED_CALLS: &[u32] = &[112, 109, 90, 91, 92, 93, 94, 132, 188, 189, 190, 197, 198, 199, 235, 260, 261, 268, 280];
}
#[cfg(target_arch = "aarch64")]
mod numbers {
    pub const PRCTL: usize = 167;
    pub const UNSHARE: usize = 97;
    pub const KILL_PROCESS: usize = 129;
    pub const FCNTL: usize = 25;
    pub const MEMFD_CREATE: usize = 279;
    pub const WAITID: usize = 95;
    pub const SOCKET: u32 = 198;
    pub const IOCTL: u32 = 29;
    pub const AUDIT_ARCH: u32 = 0xC000_00B7;
    /// As on x86_64, in this table's numbers (setsid, setpgid, setxattr, lsetxattr, fsetxattr, removexattr,
    /// lremovexattr, fremovexattr, fchmod, fchmodat, fchownat, fchown, utimensat; the rest has no number here).
    pub const REFUSED_CALLS: &[u32] = &[157, 154, 5, 6, 7, 14, 15, 16, 52, 53, 54, 55, 88];
}
use numbers::{AUDIT_ARCH, FCNTL, IOCTL, KILL_PROCESS, MEMFD_CREATE, PRCTL, REFUSED_CALLS, SOCKET, UNSHARE, WAITID};
/// The calls of the same number on both: io_uring_setup, fchmodat2, setxattrat, removexattrat.
const REFUSED_ON_BOTH: [u32; 4] = [425, 452, 463, 466];
/// The `ioctl` requests that change a file's flags or attributes: FS_IOC_SETFLAGS, FS_IOC_FSSETXATTR,
/// FS_IOC_SETVERSION, and the 32-bit forms of the first and the last.
const REFUSED_IOCTLS: [u32; 5] = [0x4008_6602, 0x4004_6602, 0x401C_5820, 0x4008_7602, 0x4004_7602];
const CLOSE_RANGE: usize = 436;
const CREATE_RULESET: usize = 444;
const ADD_RULE: usize = 445;
const RESTRICT_SELF: usize = 446;

const CREATE_RULESET_VERSION: usize = 1;
const RULE_PATH_BENEATH: usize = 1;
const PR_SET_NO_NEW_PRIVS: usize = 38;
const NEW_NAMESPACES: usize = 0x1000_0000 /* user */ | 0x4000_0000 /* network */ | 0x0800_0000 /* IPC */ | 0x0400_0000 /* host name */;
const O_PATH: i32 = 0o10_000_000;
/// `close_range`'s flag: mark the range close-on-exec rather than close it now.
const CLOSE_RANGE_CLOEXEC: usize = 4;
const MEMFD_CLOEXEC_SEALING: usize = 1 | 2;
const MEMFD_EXEC: usize = 0x10;
const F_ADD_SEALS: usize = 1033;
/// Sealed against write, growth, shrinking and further seals.
const SEALED: usize = 1 | 2 | 4 | 8;

const EXECUTE: u64 = 1;
const READ_FILE: u64 = 1 << 2;
const READ_DIR: u64 = 1 << 3;
/// Every right on the file system that Landlock version 5 knows (run, write, read, list, remove, make each kind of
/// file, link across folders, truncate, device control): each is refused but where a rule allows it.
const EVERY_FILE_RIGHT: u64 = (1 << 16) - 1;
/// Abstract sockets and signals, scoped to the child's own domain.
const SCOPED: u64 = 1 | 2;
/// The first version of Landlock that scopes signals and abstract sockets: an older one does not prove this fence.
pub(super) const SCOPED_VERSION: u32 = 6;

const PR_SET_SECCOMP: usize = 22;
const SECCOMP_MODE_FILTER: usize = 2;
const AF_UNIX: u32 = 1;
/// The system calls of another table on the same processor (x32 on x86_64) carry this bit.
const OTHER_TABLE: u32 = 0x4000_0000;
const LOAD: u16 = 0x20;
const JUMP_IF_EQUAL: u16 = 0x15;
const JUMP_IF_AT_LEAST: u16 = 0x35;
const RETURN: u16 = 0x06;
const ALLOW: u32 = 0x7FFF_0000;
const KILL: u32 = 0x8000_0000;
/// Refused with EACCES (13).
const REFUSE: u32 = 0x0005_0000 | 13;

#[repr(C)]
#[derive(Clone, Copy)]
struct Filter {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

const fn op(code: u16, jt: u8, jf: u8, k: u32) -> Filter {
    Filter { code, jt, jf, k }
}

const CALLS: usize = REFUSED_CALLS.len() + REFUSED_ON_BOTH.len();
const FILTER_LEN: usize = 13 + CALLS + REFUSED_IOCTLS.len();
const ALLOW_AT: usize = FILTER_LEN - 2;
const REFUSE_AT: usize = FILTER_LEN - 1;

/// The system-call filter: another processor's or table's call ends the child; `socket` for a Unix socket, every call
/// of [`REFUSED_CALLS`] and [`REFUSED_ON_BOTH`], and `ioctl` with a request of [`REFUSED_IOCTLS`] are refused; every
/// other call is let through (the namespaces and Landlock hold the rest). It reads `struct seccomp_data`: the call's
/// number at 0, the processor at 4, the first argument at 16, the second at 24 (its low half, the whole of an ioctl's
/// request). A jump skips the number of entries it names.
static FILTER: [Filter; FILTER_LEN] = filter();

const fn filter() -> [Filter; FILTER_LEN] {
    const fn to(from: usize, target: usize) -> u8 {
        (target - from - 1) as u8
    }
    let mut f = [op(RETURN, 0, 0, ALLOW); FILTER_LEN];
    f[0] = op(LOAD, 0, 0, 4);
    f[1] = op(JUMP_IF_EQUAL, 1, 0, AUDIT_ARCH);
    f[2] = op(RETURN, 0, 0, KILL);
    f[3] = op(LOAD, 0, 0, 0);
    f[4] = op(JUMP_IF_AT_LEAST, 0, 1, OTHER_TABLE);
    f[5] = op(RETURN, 0, 0, KILL);
    f[6] = op(JUMP_IF_EQUAL, 0, to(6, 9), SOCKET);
    f[7] = op(LOAD, 0, 0, 16);
    f[8] = op(JUMP_IF_EQUAL, to(8, REFUSE_AT), to(8, ALLOW_AT), AF_UNIX);
    let mut i = 0;
    while i < CALLS {
        let call = if i < REFUSED_CALLS.len() { REFUSED_CALLS[i] } else { REFUSED_ON_BOTH[i - REFUSED_CALLS.len()] };
        f[9 + i] = op(JUMP_IF_EQUAL, to(9 + i, REFUSE_AT), 0, call);
        i += 1;
    }
    let ioctl = 9 + CALLS;
    f[ioctl] = op(JUMP_IF_EQUAL, 0, to(ioctl, ALLOW_AT), IOCTL);
    f[ioctl + 1] = op(LOAD, 0, 0, 24);
    let mut j = 0;
    while j < REFUSED_IOCTLS.len() {
        f[ioctl + 2 + j] = op(JUMP_IF_EQUAL, to(ioctl + 2 + j, REFUSE_AT), 0, REFUSED_IOCTLS[j]);
        j += 1;
    }
    f[ALLOW_AT] = op(RETURN, 0, 0, ALLOW);
    f[REFUSE_AT] = op(RETURN, 0, 0, REFUSE);
    f
}

#[repr(C)]
struct FilterProgram {
    len: u16,
    filter: *const Filter,
}

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

#[repr(C, packed)]
struct PathBeneath {
    allowed_access: u64,
    parent_fd: i32,
}

/// One raw system call with up to five arguments: its result, or the error number it gave.
#[allow(unsafe_code)] // a raw system call: the workspace keeps no libc, and a child between its fork and its exec may only make system calls
fn call(number: usize, args: [usize; 5]) -> io::Result<usize> {
    let result: isize;
    // SAFETY: each call made here passes integers, or pointers to values that live across the call; none keeps them.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!("syscall", inlateout("rax") number as isize => result, in("rdi") args[0], in("rsi") args[1],
            in("rdx") args[2], in("r10") args[3], in("r8") args[4], lateout("rcx") _, lateout("r11") _, options(nostack));
    }
    // SAFETY: as above.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        std::arch::asm!("svc 0", in("x8") number, inlateout("x0") args[0] as isize => result, in("x1") args[1],
            in("x2") args[2], in("x3") args[3], in("x4") args[4], options(nostack));
    }
    if result < 0 { Err(io::Error::from_raw_os_error(-result as i32)) } else { Ok(result as usize) }
}

/// The version of Landlock this kernel gives; `None` where it gives none.
pub(super) fn landlock_version() -> Option<u32> {
    call(CREATE_RULESET, [0, 0, CREATE_RULESET_VERSION, 0, 0]).ok().map(|v| v as u32)
}

/// The ruleset of one start: read and run beneath each of `readable`, nothing else of the file system (the program is
/// a sealed copy in memory, which Landlock does not hold back), signals and abstract sockets scoped. Refused where
/// Landlock is older than version 6 or absent.
pub(super) fn ruleset(readable: &[PathBuf]) -> io::Result<OwnedFd> {
    let version = landlock_version().ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "no Landlock"))?;
    if version < SCOPED_VERSION {
        return Err(io::Error::new(io::ErrorKind::Unsupported, format!("Landlock {version} scopes no signal")));
    }
    let attr = RulesetAttr { handled_access_fs: EVERY_FILE_RIGHT, handled_access_net: 0, scoped: SCOPED };
    let fd = call(CREATE_RULESET, [&raw const attr as usize, size_of::<RulesetAttr>(), 0, 0, 0])?;
    #[allow(unsafe_code)] // the descriptor the kernel just made, owned here alone
    // SAFETY: `fd` is a new descriptor that nothing else holds.
    let ruleset = unsafe { OwnedFd::from_raw_fd(fd as RawFd) };
    for folder in readable {
        add(&ruleset, &File::options().read(true).custom_flags(O_PATH).open(folder)?, EXECUTE | READ_FILE | READ_DIR)?;
    }
    Ok(ruleset)
}

fn add(ruleset: &OwnedFd, beneath: &File, allowed_access: u64) -> io::Result<()> {
    let rule = PathBeneath { allowed_access, parent_fd: beneath.as_raw_fd() };
    call(ADD_RULE, [ruleset.as_raw_fd() as usize, RULE_PATH_BENEATH, &raw const rule as usize, 0, 0]).map(drop)
}

/// The child's steps between its fork and its exec, behind every fence: every descriptor but its standard input,
/// output and error is closed at the exec, however the host opened it (the program it runs is a sealed copy held
/// open until then). Behind the Landlock fence (`ruleset`), then: no new privileges, namespaces of its own, the
/// ruleset, the system-call filter. Only system calls: nothing that allocates or takes a lock.
pub(super) fn enter(ruleset: Option<RawFd>) -> io::Result<()> {
    call(CLOSE_RANGE, [3, u32::MAX as usize, CLOSE_RANGE_CLOEXEC, 0, 0])?;
    let Some(ruleset) = ruleset else { return Ok(()) };
    call(PRCTL, [PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0])?;
    call(UNSHARE, [NEW_NAMESPACES, 0, 0, 0, 0])?;
    call(RESTRICT_SELF, [ruleset as usize, 0, 0, 0, 0])?;
    let program = FilterProgram { len: FILTER.len() as u16, filter: FILTER.as_ptr() };
    call(PRCTL, [PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &raw const program as usize, 0, 0]).map(drop)
}

/// Kills every process of the process group `group` (a child is the leader of its own): called before the leader is
/// reaped, or at once when it is, so the number is still its. A group that is gone is nothing.
pub(super) fn kill_group(group: u32) {
    const SIGKILL: usize = 9;
    let _ = call(KILL_PROCESS, [(-(group as isize)) as usize, SIGKILL, 0, 0, 0]);
}

/// A sealed copy of `bytes` in memory, read from its start: nothing can write, grow or shrink it from then on, so what
/// is started from it is what is read back from it.
pub(super) fn sealed_copy(bytes: &[u8]) -> io::Result<File> {
    const NAME: &[u8] = b"host-node-build\0";
    let made = call(MEMFD_CREATE, [NAME.as_ptr() as usize, MEMFD_CLOEXEC_SEALING | MEMFD_EXEC, 0, 0, 0]);
    // A kernel before 6.3 knows no MFD_EXEC: there every such copy may be run.
    let made = match made {
        Err(e) if e.raw_os_error() == Some(22) => call(MEMFD_CREATE, [NAME.as_ptr() as usize, MEMFD_CLOEXEC_SEALING, 0, 0, 0]),
        other => other,
    }?;
    #[allow(unsafe_code)] // the descriptor the kernel just made, owned here alone
    // SAFETY: `made` is a new descriptor that nothing else holds.
    let mut copy = File::from(unsafe { OwnedFd::from_raw_fd(made as RawFd) });
    copy.write_all(bytes)?;
    call(FCNTL, [copy.as_raw_fd() as usize, F_ADD_SEALS, SEALED, 0, 0])?;
    copy.rewind()?;
    Ok(copy)
}

/// Reads the whole of a sealed copy from its start.
pub(super) fn read_sealed(copy: &mut File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    copy.rewind()?;
    copy.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Whether the child `pid` has ended, without reaping it: its number (and its group's) stays its own until it is.
pub(super) fn ended_unreaped(pid: u32) -> bool {
    const P_PID: usize = 1;
    const EXITED_NO_HANG_NO_WAIT: usize = 4 | 1 | 0x0100_0000;
    let mut info = [0u8; 128];
    let waited = call(WAITID, [P_PID, pid as usize, info.as_mut_ptr() as usize, EXITED_NO_HANG_NO_WAIT, 0]);
    // `si_pid` is at 16 of `siginfo_t`; it stays 0 while the child runs.
    waited.is_ok() && info[16..20] != [0; 4]
}
