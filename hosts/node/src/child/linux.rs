//! The supervisor's system calls on Linux, raw (the workspace keeps no libc): the kill of a child's process group, and
//! the Landlock fence ([`super::Fence::landlock`]): the ruleset the host makes before the fork and the steps the
//! child takes between its fork and its exec.
//!
//! What a child behind it can NOT do: read, list or run anything of the file system but beneath the host's readable
//! folders and its own program; write, make, rename or remove any file; reach a network (it has a network namespace
//! of its own, with only a loopback that is down); signal a process or reach an abstract socket outside its own
//! Landlock domain; make a Unix socket, so reach no socket that is a file (Landlock does not stop that connect: a
//! system-call filter refuses `socket` for Unix sockets and `io_uring_setup`, and ends a child that calls through
//! another system-call table); leave its process group (`setsid` and `setpgid` are refused), so the kill of the
//! group ends every process it started; gain a privilege (no new privileges; its user namespace maps no user). What
//! it does NOT stop: it can read every file beneath the readable folders, and it is held to no memory, processor or
//! process count bound but the step's time.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

#[cfg(target_arch = "x86_64")]
mod numbers {
    pub const PRCTL: usize = 157;
    pub const UNSHARE: usize = 272;
    pub const KILL_PROCESS: usize = 62;
    pub const SOCKET: u32 = 41;
    pub const SETSID: u32 = 112;
    pub const SETPGID: u32 = 109;
    pub const AUDIT_ARCH: u32 = 0xC000_003E;
}
#[cfg(target_arch = "aarch64")]
mod numbers {
    pub const PRCTL: usize = 167;
    pub const UNSHARE: usize = 97;
    pub const KILL_PROCESS: usize = 129;
    pub const SOCKET: u32 = 198;
    pub const SETSID: u32 = 157;
    pub const SETPGID: u32 = 154;
    pub const AUDIT_ARCH: u32 = 0xC000_00B7;
}
use numbers::{AUDIT_ARCH, KILL_PROCESS, PRCTL, SETPGID, SETSID, SOCKET, UNSHARE};
const IO_URING_SETUP: u32 = 425;
const CREATE_RULESET: usize = 444;
const ADD_RULE: usize = 445;
const RESTRICT_SELF: usize = 446;

const CREATE_RULESET_VERSION: usize = 1;
const RULE_PATH_BENEATH: usize = 1;
const PR_SET_NO_NEW_PRIVS: usize = 38;
const NEW_NAMESPACES: usize = 0x1000_0000 /* user */ | 0x4000_0000 /* network */ | 0x0800_0000 /* IPC */ | 0x0400_0000 /* host name */;
const O_PATH: i32 = 0o10_000_000;

const EXECUTE: u64 = 1;
const READ_FILE: u64 = 1 << 2;
const READ_DIR: u64 = 1 << 3;
/// Every right on the file system that Landlock version 5 knows (run, write, read, list, remove, make each kind of
/// file, link across folders, truncate, device control): each is refused but where a rule allows it.
const EVERY_FILE_RIGHT: u64 = (1 << 16) - 1;
/// Abstract sockets and signals, scoped to the child's own domain.
const SCOPED: u64 = 1 | 2;
/// The first version of Landlock that scopes signals and abstract sockets: an older one does not prove this fence.
const SCOPED_VERSION: isize = 6;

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
struct Filter {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

const fn op(code: u16, jt: u8, jf: u8, k: u32) -> Filter {
    Filter { code, jt, jf, k }
}

/// The system-call filter: another processor's or table's call ends the child; `io_uring_setup`, `setsid`,
/// `setpgid`, and `socket` for a Unix socket, are refused; every other call is let through (the namespaces and
/// Landlock hold the rest). It reads `struct seccomp_data`: the call's number at 0, the processor at 4, the first
/// argument at 16. A jump skips the number of entries it names.
static FILTER: [Filter; 15] = [
    op(LOAD, 0, 0, 4),
    op(JUMP_IF_EQUAL, 1, 0, AUDIT_ARCH),
    op(RETURN, 0, 0, KILL),
    op(LOAD, 0, 0, 0),
    op(JUMP_IF_AT_LEAST, 0, 1, OTHER_TABLE),
    op(RETURN, 0, 0, KILL),
    op(JUMP_IF_EQUAL, 3, 0, IO_URING_SETUP),
    op(JUMP_IF_EQUAL, 2, 0, SETSID),
    op(JUMP_IF_EQUAL, 1, 0, SETPGID),
    op(JUMP_IF_EQUAL, 1, 4, SOCKET),
    op(RETURN, 0, 0, REFUSE),
    op(LOAD, 0, 0, 16),
    op(JUMP_IF_EQUAL, 0, 1, AF_UNIX),
    op(RETURN, 0, 0, REFUSE),
    op(RETURN, 0, 0, ALLOW),
];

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

/// The ruleset of one start: read and run beneath each of `readable`, read and run `program`, nothing else of the file
/// system, signals and abstract sockets scoped. Refused where Landlock is older than version 6 or absent.
pub(super) fn ruleset(readable: &[PathBuf], program: &File) -> io::Result<OwnedFd> {
    let version = call(CREATE_RULESET, [0, 0, CREATE_RULESET_VERSION, 0, 0])? as isize;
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
    add(&ruleset, program, EXECUTE | READ_FILE)?;
    Ok(ruleset)
}

fn add(ruleset: &OwnedFd, beneath: &File, allowed_access: u64) -> io::Result<()> {
    let rule = PathBeneath { allowed_access, parent_fd: beneath.as_raw_fd() };
    call(ADD_RULE, [ruleset.as_raw_fd() as usize, RULE_PATH_BENEATH, &raw const rule as usize, 0, 0]).map(drop)
}

/// The child's steps between its fork and its exec: no new privileges, namespaces of its own, the ruleset, then the
/// system-call filter. Only system calls: nothing that allocates or takes a lock.
pub(super) fn enter(ruleset: RawFd) -> io::Result<()> {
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
