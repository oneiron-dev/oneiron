//! The supervisor's system calls on Linux, raw (the workspace keeps no libc): the sealed copy of a build's bytes, the
//! close of the host's descriptors at the exec, the wait that does not reap, the kill of a child's process group, and
//! the Landlock fence ([`super::Fence::landlock`]): the ruleset the host makes before the fork and the steps the child
//! takes between its fork and its exec.
//!
//! What a child behind it can NOT do (NOTES.md, host-53, says the threat model): make any system call but those of
//! [`numbers::ALLOWED_CALLS`] (an allow-list: every other call answers ENOSYS, a call of another table on the same
//! processor ends the child), so it makes no socket of any family and reaches no socket that is a file, mounts
//! nothing, traces nothing and leaves not its process group; see anything of the file system but its readable folders
//! (its root is a private one that holds only those folders and the links of `/` that lead into them: a file outside
//! them has no name there, so neither its contents nor its metadata are read); write, make, rename or remove any file,
//! or change a file's mode, owner, times or extended attributes (Landlock refuses the writes, no call that changes
//! metadata is allowed, and `ioctl` is refused the requests that change a file's flags); reach a network (a network
//! namespace of its own, with only a loopback that is down); name a process outside its own tree (it is the first
//! process of a process-id namespace of its own, so no other process has a number there, and the calls that read or
//! change another process's limits, processors, priority, group or session answer only for 0, itself); signal a
//! process outside its own Landlock domain; gain a privilege; hold more address space in one process, or more
//! processes, than its budget names (in all, at most their product); run an instruction of its program before its
//! first request (it waits at its gate, before its exec).
//! What it does NOT stop: it reads every file beneath the readable folders (a named pipe or a socket there included:
//! a named pipe beneath them is a path of communication) and takes a lock on one; within a step it spends processor
//! time up to the step's deadline on as many processors as it has processes; it signals the processes of its own
//! tree by number. Its user is the host's own, mapped to itself: an unprivileged host is given no other user, so the
//! kernel's checks of one user against another see the host's user (the namespace, the filter and Landlock's scopes
//! hold the doors instead). Its memory is bounded per process, not by a control group: the host's own control group
//! holds the host, so it cannot give a child group of its own a memory bound without moving the host.

use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

#[cfg(target_arch = "x86_64")]
mod numbers {
    pub const PRCTL: usize = 157;
    pub const UNSHARE: usize = 272;
    pub const KILL_PROCESS: usize = 62;
    pub const FCNTL: usize = 72;
    pub const MEMFD_CREATE: usize = 319;
    pub const WAITID: usize = 247;
    pub const OPENAT: usize = 257;
    pub const WRITE: usize = 1;
    pub const CLOSE: usize = 3;
    pub const CHDIR: usize = 80;
    pub const MKDIRAT: usize = 258;
    pub const SYMLINKAT: usize = 266;
    pub const MOUNT: usize = 165;
    pub const UMOUNT: usize = 166;
    pub const PIVOT_ROOT: usize = 155;
    pub const PRLIMIT: usize = 302;
    pub const EXECVEAT: usize = 322;
    pub const CLONE: usize = 56;
    pub const WAIT4: usize = 61;
    pub const READ: usize = 0;
    pub const EXIT_GROUP: usize = 231;
    pub const PIPE2: usize = 293;
    pub const IOCTL: u32 = 16;
    pub const AUDIT_ARCH: u32 = 0xC000_003E;
    /// The calls of the list that name a process, with the argument that names it: prlimit64, sched_getaffinity,
    /// getpriority (its `who`), getpgid, getsid. Each is let through only for 0, the caller itself.
    pub const OWN_ONLY: [(u32, u32); 5] = [(302, 0), (204, 0), (140, 1), (121, 0), (124, 0)];
    /// The calls a guest is let make, and no other: read write open close stat fstat lstat poll lseek mmap mprotect
    /// munmap brk rt_sigaction rt_sigprocmask rt_sigreturn ioctl pread64 readv writev access pipe select sched_yield
    /// mremap madvise dup dup2 pause nanosleep getitimer alarm setitimer getpid clone fork vfork execve exit wait4 kill
    /// uname fcntl flock getcwd chdir fchdir readlink umask gettimeofday getrlimit getrusage sysinfo getuid getgid
    /// geteuid getegid getppid getpgrp getgroups getresuid getresgid getpgid getsid rt_sigtimedwait rt_sigsuspend
    /// sigaltstack getpriority prctl arch_prctl gettid tkill futex sched_getaffinity getdents64 set_tid_address
    /// restart_syscall fadvise64 clock_gettime clock_getres clock_nanosleep exit_group epoll_wait epoll_ctl tgkill
    /// waitid openat newfstatat readlinkat faccessat pselect6 ppoll set_robust_list epoll_pwait epoll_create1 dup3
    /// pipe2 prlimit64 getrandom execveat membarrier statx rseq clone3 close_range openat2 faccessat2.
    pub const ALLOWED_CALLS: &[u32] = &[
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 19, 20, 21, 22, 23, 24, 25, 28, 32, 33, 34, 35, 36, 37, 38, 39, 56,
        57, 58, 59, 60, 61, 62, 63, 72, 73, 79, 80, 81, 89, 95, 96, 97, 98, 99, 102, 104, 107, 108, 110, 111, 115, 118, 120, 121, 124,
        128, 130, 131, 140, 157, 158, 186, 200, 202, 204, 217, 218, 219, 221, 228, 229, 230, 231, 232, 233, 234, 247, 257, 262, 267,
        269, 270, 271, 273, 281, 291, 292, 293, 302, 318, 322, 324, 332, 334, 435, 436, 437, 439,
    ];
    /// THE ADMITTED SET (row fence-carries-real-done-command): the calls a guest of a run whose fence the Owner widened
    /// may make beside [`ALLOWED_CALLS`], so that a real done command (a build, a test, a vault of its own) runs: make,
    /// link, rename and remove files and folders, change a mode and times (Landlock still holds every write beneath the
    /// writable folders alone), size, sync and copy files, the stat of a file system, fifos, eventfd and timerfd, a
    /// process group or session of its own (it stays in its own process-id namespace), and sockets of the local
    /// family alone ([`SOCKET`]: another family answers EPERM; its network namespace has only a loopback that is down):
    /// pwrite64 msync fsync fdatasync truncate ftruncate getdents rename mkdir rmdir link unlink symlink chmod fchmod
    /// setpgid setsid utimes mknod statfs fstatfs getxattr lgetxattr fgetxattr mkdirat mknodat unlinkat renameat linkat
    /// symlinkat fchmodat utimensat fallocate timerfd_create timerfd_settime timerfd_gettime eventfd2 preadv pwritev
    /// syncfs renameat2 copy_file_range sendfile memfd_create, socketpair (a pair with no address, which the standard
    /// library makes at every start of a process) and the calls on a socket it already holds: sendto recvfrom sendmsg
    /// recvmsg shutdown setsockopt getsockopt recvmmsg sendmmsg. With `sockets:local`, [`SOCKET_CALLS`]: socket (the
    /// local family alone) connect accept bind listen getsockname getpeername accept4.
    pub const WIDE_CALLS: &[u32] = &[
        18, 26, 74, 75, 76, 77, 78, 82, 83, 84, 86, 87, 88, 90, 91, 109, 112, 235, 133, 137, 138, 191, 192, 193, 258, 259, 263, 264,
        265, 266, 268, 280, 285, 283, 286, 287, 290, 295, 296, 306, 316, 326, 40, 319, 53, 44, 45, 46, 47, 48, 54, 55, 299, 307,
    ];
    /// The local socket's calls, admitted apart (`sockets:local`).
    pub const SOCKET_CALLS: &[u32] = &[41, 42, 43, 49, 50, 51, 52, 288];
    /// `socket`: its first argument, the family, must be the local one (1).
    pub const SOCKET: u32 = 41;
}
#[cfg(target_arch = "aarch64")]
mod numbers {
    pub const PRCTL: usize = 167;
    pub const UNSHARE: usize = 97;
    pub const KILL_PROCESS: usize = 129;
    pub const FCNTL: usize = 25;
    pub const MEMFD_CREATE: usize = 279;
    pub const WAITID: usize = 95;
    pub const OPENAT: usize = 56;
    pub const WRITE: usize = 64;
    pub const CLOSE: usize = 57;
    pub const CHDIR: usize = 49;
    pub const MKDIRAT: usize = 34;
    pub const SYMLINKAT: usize = 36;
    pub const MOUNT: usize = 40;
    pub const UMOUNT: usize = 39;
    pub const PIVOT_ROOT: usize = 41;
    pub const PRLIMIT: usize = 261;
    pub const EXECVEAT: usize = 281;
    pub const CLONE: usize = 220;
    pub const WAIT4: usize = 260;
    pub const READ: usize = 63;
    pub const EXIT_GROUP: usize = 94;
    pub const PIPE2: usize = 59;
    pub const IOCTL: u32 = 29;
    pub const AUDIT_ARCH: u32 = 0xC000_00B7;
    /// As on x86_64, in this table's numbers.
    pub const OWN_ONLY: [(u32, u32); 5] = [(261, 0), (123, 0), (141, 1), (155, 0), (156, 0)];
    /// As on x86_64, in this table's numbers (the calls this table lacks, open, stat, fork and the like, are absent).
    pub const ALLOWED_CALLS: &[u32] = &[
        17, 20, 21, 22, 23, 24, 25, 29, 32, 48, 49, 50, 56, 57, 59, 61, 62, 63, 64, 65, 66, 67, 72, 73, 78, 79, 80, 93, 94, 95, 96, 98,
        99, 101, 102, 103, 113, 114, 115, 123, 124, 128, 129, 130, 131, 132, 133, 134, 135, 137, 139, 141, 148, 150, 155, 156, 158, 160,
        163, 165, 166, 167, 169, 172, 173, 174, 175, 176, 177, 178, 179, 214, 215, 216, 220, 221, 222, 223, 226, 233, 260, 261, 278, 281,
        283, 291, 293, 435, 436, 437, 439,
    ];
    /// As on x86_64, in this table's numbers (the calls this table lacks are absent).
    pub const WIDE_CALLS: &[u32] = &[
        68, 227, 82, 83, 45, 46, 33, 34, 35, 36, 37, 38, 276, 52, 53, 88, 154, 157, 43, 44, 8, 9, 10, 47, 85, 86, 87, 19, 69, 70, 267, 285,
        71, 279, 199, 206, 207, 208, 209, 210, 211, 212, 243, 269,
    ];
    /// As on x86_64.
    pub const SOCKET_CALLS: &[u32] = &[198, 200, 201, 202, 203, 204, 205, 242];
    /// `socket`, as on x86_64.
    pub const SOCKET: u32 = 198;
}
use numbers::{
    ALLOWED_CALLS, AUDIT_ARCH, SOCKET, SOCKET_CALLS, WIDE_CALLS, CHDIR, CLONE, CLOSE, EXECVEAT, EXIT_GROUP, FCNTL, IOCTL, KILL_PROCESS, MEMFD_CREATE, MKDIRAT, MOUNT, OPENAT, OWN_ONLY,
    PIPE2, PIVOT_ROOT, PRCTL, PRLIMIT, READ, SYMLINKAT, UMOUNT, UNSHARE, WAIT4, WAITID, WRITE,
};
/// The `ioctl` requests that change a file's flags or attributes: FS_IOC_SETFLAGS, FS_IOC_FSSETXATTR,
/// FS_IOC_SETVERSION, and the 32-bit forms of the first and the last.
const REFUSED_IOCTLS: [u32; 5] = [0x4008_6602, 0x4004_6602, 0x401C_5820, 0x4008_7602, 0x4004_7602];
const CLOSE_RANGE: usize = 436;
const PIDFD_OPEN: usize = 434;
#[cfg(target_arch = "x86_64")]
const PPOLL: usize = 271;
#[cfg(target_arch = "aarch64")]
const PPOLL: usize = 73;
const CREATE_RULESET: usize = 444;
const ADD_RULE: usize = 445;
const RESTRICT_SELF: usize = 446;

const CREATE_RULESET_VERSION: usize = 1;
const RULE_PATH_BENEATH: usize = 1;
const PR_SET_NO_NEW_PRIVS: usize = 38;
const PR_SET_PDEATHSIG: usize = 1;
const SIGKILL: usize = 9;
const NEW_NAMESPACES: usize = 0x1000_0000 /* user */ | 0x4000_0000 /* network */ | 0x0800_0000 /* IPC */ | 0x0400_0000 /* host name */
    | 0x0002_0000 /* mounts */ | 0x2000_0000 /* process ids, for the children */;
const SIGCHLD: usize = 17;
const EINTR: i32 = 4;
const O_CLOEXEC: usize = 0o2_000_000;
const AT_FDCWD: usize = -100isize as usize;
const AT_EMPTY_PATH: usize = 0x1000;
const O_WRONLY_CLOEXEC: usize = 1 | 0o2_000_000;
const O_CREAT_CLOEXEC: usize = 0o100 | 0o2_000_000;
const MS_NOSUID_NODEV: usize = 2 | 4;
const MS_NOEXEC: usize = 8;
const MS_BIND_REC: usize = 4096 | 16384;
const MS_REC_PRIVATE: usize = 16384 | (1 << 18);
const MNT_DETACH: usize = 2;
const EXISTS: i32 = 17;
const RLIMIT_NPROC: usize = 6;
const RLIMIT_NOFILE: usize = 7;
const RLIMIT_AS: usize = 9;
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
const WRITE_FILE: u64 = 1 << 1;
/// The devices a widened run reads and writes (row fence-carries-real-done-command): a done command's shell sends
/// output to the null device and reads zeros and random bytes; each is bound into its private root alone.
const DEVICES: [&str; 4] = ["/dev/null", "/dev/zero", "/dev/random", "/dev/urandom"];
/// Every right on the file system that Landlock version 5 knows (run, write, read, list, remove, make each kind of
/// file, link across folders, truncate, device control): each is refused but where a rule allows it.
const EVERY_FILE_RIGHT: u64 = (1 << 16) - 1;
/// Abstract sockets and signals, scoped to the child's own domain.
const SCOPED: u64 = 1 | 2;
/// The first version of Landlock that scopes signals and abstract sockets: an older one does not prove this fence.
pub(super) const SCOPED_VERSION: u32 = 6;

const PR_SET_SECCOMP: usize = 22;
const SECCOMP_MODE_FILTER: usize = 2;
/// The system calls of another table on the same processor (x32 on x86_64) carry this bit.
const OTHER_TABLE: u32 = 0x4000_0000;
const LOAD: u16 = 0x20;
const JUMP_IF_EQUAL: u16 = 0x15;
const JUMP_IF_AT_LEAST: u16 = 0x35;
const RETURN: u16 = 0x06;
const ALLOW: u32 = 0x7FFF_0000;
const KILL: u32 = 0x8000_0000;
/// A call not on the list answers ENOSYS (38): the call is not here, as a program that probes for one expects.
const NOT_HERE: u32 = 0x0005_0000 | 38;
/// A refused `ioctl` request answers EACCES (13).
const REFUSE: u32 = 0x0005_0000 | 13;
/// A call of [`OWN_ONLY`] that names another process answers EPERM (1).
const NOT_OWN: u32 = 0x0005_0000 | 1;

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

const OWN_AT: usize = 9 + REFUSED_IOCTLS.len();
/// Each call of [`OWN_ONLY`] takes five entries: its number, the two halves of its argument, a jump on each.
const OWN_LEN: usize = 5;
/// The check of `socket`'s family in the wide filter: its number, its first argument, a jump.
const SOCKET_LEN: usize = 3;
const fn filter_len(extra: usize, socket: bool) -> usize {
    OWN_AT + if socket { SOCKET_LEN } else { 0 } + OWN_LEN * OWN_ONLY.len() + ALLOWED_CALLS.len() + extra + 4
}
const FILTER_LEN: usize = filter_len(0, false);
const WIDE_LEN: usize = filter_len(WIDE_CALLS.len(), false);
const SOCKETS_LEN: usize = filter_len(WIDE_CALLS.len() + SOCKET_CALLS.len(), true);

/// The system-call filter, an allow-list: another processor's or table's call ends the child; `ioctl` is let through
/// but for a request of [`REFUSED_IOCTLS`]; a call of [`OWN_ONLY`] is let through only when the argument that names a
/// process is 0 (the caller), and answers EPERM for any other; a call of [`ALLOWED_CALLS`] is let through; every other
/// call answers ENOSYS. It reads `struct seccomp_data`: the call's number at 0, the processor at 4, argument `i` at
/// 16 + 8i (its low half; the high half 4 later). A jump skips the number of entries it names.
static FILTER: [Filter; FILTER_LEN] = filter::<FILTER_LEN>(&[], &[], None);
/// The filter of a run whose fence the Owner widened (row fence-carries-real-done-command): [`FILTER`] and the calls
/// of [`WIDE_CALLS`].
static WIDE_FILTER: [Filter; WIDE_LEN] = filter::<WIDE_LEN>(WIDE_CALLS, &[], None);
/// The same, with the local sockets admitted too: the calls of [`SOCKET_CALLS`], `socket` only for the local family
/// (any other answers EPERM).
static SOCKETS_FILTER: [Filter; SOCKETS_LEN] = filter::<SOCKETS_LEN>(WIDE_CALLS, SOCKET_CALLS, Some(SOCKET));

const fn filter<const N: usize>(extra: &[u32], more: &[u32], socket: Option<u32>) -> [Filter; N] {
    const fn to(from: usize, target: usize) -> u8 {
        assert!(target - from - 1 < 256, "a jump of the filter is longer than 255 entries");
        (target - from - 1) as u8
    }
    let socket_len = if socket.is_some() { SOCKET_LEN } else { 0 };
    let own_at = OWN_AT + socket_len;
    let list_at = own_at + OWN_LEN * OWN_ONLY.len();
    let not_here_at = list_at + ALLOWED_CALLS.len() + extra.len() + more.len();
    let (allow_at, refuse_at, not_own_at) = (not_here_at + 1, not_here_at + 2, not_here_at + 3);
    assert!(not_here_at + 4 == N, "the filter's length");
    let mut f = [op(RETURN, 0, 0, NOT_HERE); N];
    f[0] = op(LOAD, 0, 0, 4);
    f[1] = op(JUMP_IF_EQUAL, 1, 0, AUDIT_ARCH);
    f[2] = op(RETURN, 0, 0, KILL);
    f[3] = op(LOAD, 0, 0, 0);
    f[4] = op(JUMP_IF_AT_LEAST, 0, 1, OTHER_TABLE);
    f[5] = op(RETURN, 0, 0, KILL);
    f[6] = op(JUMP_IF_EQUAL, 0, to(6, OWN_AT), IOCTL);
    f[7] = op(LOAD, 0, 0, 24);
    let mut j = 0;
    while j < REFUSED_IOCTLS.len() {
        f[8 + j] = op(JUMP_IF_EQUAL, to(8 + j, refuse_at), 0, REFUSED_IOCTLS[j]);
        j += 1;
    }
    f[8 + REFUSED_IOCTLS.len()] = op(RETURN, 0, 0, ALLOW);
    if let Some(number) = socket {
        // Not `socket`: past its check, with the call's number still loaded; else its family, the local one alone.
        f[OWN_AT] = op(JUMP_IF_EQUAL, 0, 2, number);
        f[OWN_AT + 1] = op(LOAD, 0, 0, 16);
        f[OWN_AT + 2] = op(JUMP_IF_EQUAL, to(OWN_AT + 2, allow_at), to(OWN_AT + 2, not_own_at), 1);
    }
    let mut c = 0;
    while c < OWN_ONLY.len() {
        let (number, argument) = OWN_ONLY[c];
        let at = own_at + OWN_LEN * c;
        // Not this call: on to the next, with the call's number still loaded.
        f[at] = op(JUMP_IF_EQUAL, 0, (OWN_LEN - 1) as u8, number);
        f[at + 1] = op(LOAD, 0, 0, 16 + 8 * argument);
        f[at + 2] = op(JUMP_IF_EQUAL, 0, to(at + 2, not_own_at), 0);
        f[at + 3] = op(LOAD, 0, 0, 20 + 8 * argument);
        f[at + 4] = op(JUMP_IF_EQUAL, to(at + 4, allow_at), to(at + 4, not_own_at), 0);
        c += 1;
    }
    let mut i = 0;
    while i < ALLOWED_CALLS.len() + extra.len() + more.len() {
        let (a, e) = (ALLOWED_CALLS.len(), extra.len());
        let number = if i < a { ALLOWED_CALLS[i] } else if i < a + e { extra[i - a] } else { more[i - a - e] };
        f[list_at + i] = op(JUMP_IF_EQUAL, to(list_at + i, allow_at), 0, number);
        i += 1;
    }
    f[not_here_at] = op(RETURN, 0, 0, NOT_HERE);
    f[allow_at] = op(RETURN, 0, 0, ALLOW);
    f[refuse_at] = op(RETURN, 0, 0, REFUSE);
    f[not_own_at] = op(RETURN, 0, 0, NOT_OWN);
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
fn ruleset(readable: &[PathBuf], writable: &[PathBuf], devices: &[&Path], files: &[PathBuf]) -> io::Result<OwnedFd> {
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
    // A run's own folder: every right of the file system beneath it, and beneath it alone (the system-call filter
    // still lets no file be removed, renamed or made a folder: a guest writes files there with `openat`).
    for folder in writable {
        add(&ruleset, &File::options().read(true).custom_flags(O_PATH).open(folder)?, EVERY_FILE_RIGHT)?;
    }
    // A widened run's devices (row fence-carries-real-done-command): read and written, each the one file.
    for device in devices {
        add(&ruleset, &File::options().read(true).custom_flags(O_PATH).open(device)?, READ_FILE | WRITE_FILE)?;
    }
    // A seat's carried files (row seat-sandbox-green-behind-fence): a regular one read and run, each the one file; a
    // socket needs no right of the file system to be connected to.
    for file in files.iter().filter(|f| f.is_file()) {
        add(&ruleset, &File::options().read(true).custom_flags(O_PATH).open(file)?, EXECUTE | READ_FILE)?;
    }
    Ok(ruleset)
}

fn add(ruleset: &OwnedFd, beneath: &File, allowed_access: u64) -> io::Result<()> {
    let rule = PathBeneath { allowed_access, parent_fd: beneath.as_raw_fd() };
    call(ADD_RULE, [ruleset.as_raw_fd() as usize, RULE_PATH_BENEATH, &raw const rule as usize, 0, 0]).map(drop)
}

/// What a child behind the Landlock fence needs between its fork and its exec, made before the fork, so that no step
/// of the child allocates: the ruleset, its own user's mapping in its user namespace, the private root (the folders
/// to make, the readable folders bound into it, the links of `/` that lead into them), its limits, the read end of
/// its gate (the guest's program is run only when the host writes one byte into it), and the exec of its sealed
/// program with its arguments and no environment.
pub(super) struct Confinement {
    ruleset: OwnedFd,
    gate: OwnedFd,
    maps: [(CString, Vec<u8>); 3],
    folders: Vec<CString>,
    binds: Vec<(CString, CString)>,
    links: Vec<(CString, CString)>,
    limits: [(usize, u64); 3],
    /// The devices bound into the private root (a widened run's), each made there as an empty file first.
    devices: Vec<(CString, CString)>,
    /// The system-call filter: [`FILTER`], or [`WIDE_FILTER`] for a run the Owner widened.
    filter: &'static [Filter],
    /// The scratch folder bound at the run's own /tmp before every other folder (a widened run's).
    tmp: Option<(CString, CString)>,
    /// A widened run's own `/proc`: the process file system of its own process-id namespace (it names no process of
    /// the host), where a program finds its own path (`/proc/self/exe`: the dynamic loader's `$ORIGIN`, a linker's
    /// wrapper). Landlock still refuses reading its files; a link is read.
    proc: bool,
    program: RawFd,
    _args: Vec<CString>,
    /// The addresses of `_args`, then 0: the exec's argument list.
    argv: Vec<usize>,
    /// A guest's (row hole-run-beside-red-on-head): the child and its guest are killed when the thread that started
    /// the child ends ([`Confinement::ending_with_starter`]).
    with_starter: bool,
}

fn c_text(bytes: &[u8]) -> io::Result<CString> {
    CString::new(bytes).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a path or argument holds a zero byte"))
}

fn under(base: &str, path: &Path) -> io::Result<CString> {
    c_text(&[base.as_bytes(), path.as_os_str().as_bytes()].concat())
}

impl Confinement {
    /// This confinement, for a guest (row hole-run-beside-red-on-head): the child is killed when the thread that
    /// started it ends, and its guest when the child ends, so a program behind the fence does not outlive the
    /// process that runs it (the sandbox runner a host's program port starts, which that host's watcher ends with it).
    pub(super) fn ending_with_starter(self) -> Confinement {
        Confinement { with_starter: true, ..self }
    }

    /// The confinement of a start of the sealed program `program` (a descriptor the host holds until the start
    /// returns) with `args` (the first is its name), beneath `readable`, with at most `memory_bytes` of address space
    /// in each process and `processes` at once; and the write end of its gate, which the host keeps: one byte written
    /// into it runs the guest's program, and the gate closed without one ends the guest before its program runs.
    /// A folder of `writable` (a run's own folder) is bound into the private root as a readable one is, and the
    /// child may also write beneath it.
    /// Widened (`wide`, row fence-carries-real-done-command): the filter is [`WIDE_FILTER`] ([`SOCKETS_FILTER`] with
    /// `sockets`) and the null, zero and random devices are bound into its root, read and written.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(readable: &[PathBuf], writable: &[PathBuf], wide: bool, sockets: bool, tmp: Option<&Path>, files: &[PathBuf], program: RawFd, args: Vec<CString>, memory_bytes: u64, processes: u32, descriptors: u32) -> io::Result<(Confinement, File)> {
        let mut roots: Vec<PathBuf> = readable.iter().chain(writable).map(std::fs::canonicalize).collect::<io::Result<_>>()?;
        roots.sort();
        let mut folders = Vec::new();
        for root in &roots {
            for ancestor in root.ancestors().collect::<Vec<_>>().into_iter().rev().skip(1) {
                folders.push(under("/new", ancestor)?);
            }
        }
        let binds = roots.iter().map(|root| Ok((under("/old", root)?, under("/new", root)?))).collect::<io::Result<_>>()?;
        let devices: Vec<&Path> = if wide { DEVICES.iter().map(Path::new).filter(|d| d.exists()).collect() } else { Vec::new() };
        if !devices.is_empty() || wide {
            folders.push(c_text(b"/new/dev")?);
        }
        if wide {
            folders.push(c_text(b"/new/proc")?);
        }
        // A widened run's own /tmp (row fence-carries-real-done-command): the scratch folder the Owner admitted, one of
        // the writable ones, bound at /tmp FIRST, so a command that makes its folders in /tmp writes there and nowhere
        // else, and a folder of the run that lies beneath the host's /tmp is bound on top of it (its mount point made
        // in the scratch folder); without one, it has no /tmp.
        let tmp = match tmp {
            Some(tmp) => Some((under("/old", &std::fs::canonicalize(tmp)?)?, c_text(b"/new/tmp")?)),
            None => None,
        };
        let mut device_binds: Vec<(CString, CString)> = devices.iter().map(|d| Ok((under("/old", d)?, under("/new", d)?))).collect::<io::Result<_>>()?;
        // A seat's carriage (row seat-sandbox-green-behind-fence): each file alone, made empty in its folders of the
        // private root and bound there as the devices are.
        let files: Vec<PathBuf> = files.iter().map(std::fs::canonicalize).collect::<io::Result<_>>()?;
        for file in &files {
            for ancestor in file.ancestors().collect::<Vec<_>>().into_iter().rev().skip(1) {
                if ancestor != file.as_path() {
                    folders.push(under("/new", ancestor)?);
                }
            }
            device_binds.push((under("/old", file)?, under("/new", file)?));
        }
        let mut links = Vec::new();
        for entry in std::fs::read_dir("/")? {
            let path = entry?.path();
            let leads_in = std::fs::canonicalize(&path).is_ok_and(|to| roots.iter().any(|root| to.starts_with(root)));
            if let (Ok(target), true) = (std::fs::read_link(&path), leads_in) {
                links.push((c_text(target.as_os_str().as_bytes())?, under("/new", &path)?));
            }
        }
        // A widened run's links of /dev into its own /proc (row fence-runs-toolchain-and-seat-scratch): a shell's
        // process substitution reads /dev/fd/<n>, and a program writes /dev/stdout; each names only the run's own
        // descriptors, and a file opened through one is still the fence's to allow.
        if wide {
            for (target, link) in [("/proc/self/fd", "/new/dev/fd"), ("/proc/self/fd/0", "/new/dev/stdin"), ("/proc/self/fd/1", "/new/dev/stdout"), ("/proc/self/fd/2", "/new/dev/stderr")] {
                links.push((c_text(target.as_bytes())?, c_text(link.as_bytes())?));
            }
        }
        let (uid, gid) = std::fs::metadata("/proc/self").map(|m| (std::os::unix::fs::MetadataExt::uid(&m), std::os::unix::fs::MetadataExt::gid(&m)))?;
        let maps = [
            (c_text(b"/proc/self/setgroups")?, b"deny".to_vec()),
            (c_text(b"/proc/self/uid_map")?, format!("{uid} {uid} 1").into_bytes()),
            (c_text(b"/proc/self/gid_map")?, format!("{gid} {gid} 1").into_bytes()),
        ];
        let argv = args.iter().map(|a| a.as_ptr() as usize).chain([0]).collect();
        // The process that waits on the guest is counted in the guest's user namespace too: one more than the budget.
        let limits = [(RLIMIT_AS, memory_bytes), (RLIMIT_NPROC, u64::from(processes) + 1), (RLIMIT_NOFILE, u64::from(descriptors))];
        let mut ends = [0i32; 2];
        call(PIPE2, [ends.as_mut_ptr() as usize, O_CLOEXEC, 0, 0, 0])?;
        #[allow(unsafe_code)]
        // SAFETY: pipe2 succeeded; take ownership of the fresh read end exactly once.
        let gate = unsafe { OwnedFd::from_raw_fd(ends[0]) };
        #[allow(unsafe_code)]
        // SAFETY: the write end is a distinct new descriptor, also owned only here.
        let opener = File::from(unsafe { OwnedFd::from_raw_fd(ends[1]) });
        let filter: &'static [Filter] = match (wide, sockets) {
            (true, true) => &SOCKETS_FILTER,
            (true, false) => &WIDE_FILTER,
            (false, _) => &FILTER,
        };
        let confinement = Confinement { ruleset: ruleset(readable, writable, &devices, &files)?, gate, maps, folders, binds, links, limits, devices: device_binds, filter, proc: wide, tmp, program, _args: args, argv, with_starter: false };
        Ok((confinement, opener))
    }

    /// The steps in the child, in order: no new privileges; namespaces of its own (user, mounts, network, IPC, host
    /// name, and process ids for its children), its own user mapped; then it forks the guest, the first process of
    /// its own process-id namespace, and waits on it ([`wait_on`]). The guest takes the private root, the ruleset,
    /// the limits and the filter, closes every descriptor but its pipe, its program and its gate (the host's start
    /// returns then), and runs its program only when the host opens its gate (at its first request). It returns
    /// only when a step before the descriptors were closed failed; a later failure ends the guest.
    fn enter(&self) -> io::Result<()> {
        let text = |c: &CString| c.as_ptr() as usize;
        if self.with_starter {
            call(PRCTL, [PR_SET_PDEATHSIG, SIGKILL, 0, 0, 0])?;
        }
        call(PRCTL, [PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0])?;
        call(UNSHARE, [NEW_NAMESPACES, 0, 0, 0, 0])?;
        for (path, bytes) in &self.maps {
            let fd = call(OPENAT, [AT_FDCWD, text(path), O_WRONLY_CLOEXEC, 0, 0])?;
            let written = call(WRITE, [fd, bytes.as_ptr() as usize, bytes.len(), 0, 0]);
            call(CLOSE, [fd, 0, 0, 0, 0])?;
            written?;
        }
        let guest = call(CLONE, [SIGCHLD, 0, 0, 0, 0])?;
        if guest != 0 {
            wait_on(guest);
        }
        // the guest, the first process of its namespace, is killed when the child that waits on it ends: every
        // process of the namespace (the program and all it started) goes with it
        if self.with_starter {
            call(PRCTL, [PR_SET_PDEATHSIG, SIGKILL, 0, 0, 0])?;
        }
        let (tmpfs, tmp, new, old) = (c"tmpfs".as_ptr() as usize, c"/tmp".as_ptr() as usize, c"/tmp/new".as_ptr() as usize, c"/tmp/old".as_ptr() as usize);
        call(MOUNT, [0, c"/".as_ptr() as usize, 0, MS_REC_PRIVATE, 0])?;
        call(MOUNT, [tmpfs, tmp, tmpfs, MS_NOSUID_NODEV, 0])?;
        call(MKDIRAT, [AT_FDCWD, new, 0o755, 0, 0])?;
        call(MKDIRAT, [AT_FDCWD, old, 0o755, 0, 0])?;
        call(MOUNT, [tmpfs, new, tmpfs, MS_NOSUID_NODEV, 0])?;
        call(CHDIR, [tmp, 0, 0, 0, 0])?;
        call(PIVOT_ROOT, [c".".as_ptr() as usize, c"old".as_ptr() as usize, 0, 0, 0])?;
        if let Some((from, to)) = &self.tmp {
            call(MKDIRAT, [AT_FDCWD, text(to), 0o755, 0, 0])?;
            call(MOUNT, [text(from), text(to), 0, MS_BIND_REC, 0])?;
        }
        for folder in &self.folders {
            match call(MKDIRAT, [AT_FDCWD, text(folder), 0o755, 0, 0]) {
                Err(e) if e.raw_os_error() == Some(EXISTS) => {}
                other => other.map(drop)?,
            }
        }
        for (from, to) in &self.binds {
            call(MOUNT, [text(from), text(to), 0, MS_BIND_REC, 0])?;
        }
        for (from, to) in &self.devices {
            let fd = call(OPENAT, [AT_FDCWD, text(to), O_CREAT_CLOEXEC, 0o600, 0])?;
            call(CLOSE, [fd, 0, 0, 0, 0])?;
            call(MOUNT, [text(from), text(to), 0, MS_BIND_REC, 0])?;
        }
        if self.proc {
            // the guest is the first process of its own process-id namespace, and the host's /proc is still seen
            // beneath /old: a fresh one of its own namespace is let mounted
            call(MOUNT, [c"proc".as_ptr() as usize, c"/new/proc".as_ptr() as usize, c"proc".as_ptr() as usize, MS_NOSUID_NODEV | MS_NOEXEC, 0])?;
        }
        for (target, link) in &self.links {
            match call(SYMLINKAT, [text(target), AT_FDCWD, text(link), 0, 0]) {
                Err(e) if e.raw_os_error() == Some(EXISTS) => {}
                other => other.map(drop)?,
            }
        }
        call(CHDIR, [c"/new".as_ptr() as usize, 0, 0, 0, 0])?;
        call(PIVOT_ROOT, [c".".as_ptr() as usize, c".".as_ptr() as usize, 0, 0, 0])?;
        call(UMOUNT, [c".".as_ptr() as usize, MNT_DETACH, 0, 0, 0])?;
        call(CHDIR, [c"/".as_ptr() as usize, 0, 0, 0, 0])?;
        call(RESTRICT_SELF, [self.ruleset.as_raw_fd() as usize, 0, 0, 0, 0])?;
        for (resource, bound) in self.limits {
            let both = [bound, bound];
            call(PRLIMIT, [0, resource, both.as_ptr() as usize, 0, 0])?;
        }
        let program = FilterProgram { len: self.filter.len() as u16, filter: self.filter.as_ptr() };
        call(PRCTL, [PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &raw const program as usize, 0, 0])?;
        // Every descriptor above the pipe but the program and the gate is closed now, the one that reports the start
        // to the host among them: the host's start returns while the guest waits at its gate, its program not run.
        let gate = self.gate.as_raw_fd();
        let mut from = 3;
        for keep in [self.program.min(gate), self.program.max(gate), RawFd::MAX] {
            if keep > from {
                ended_on_failure(call(CLOSE_RANGE, [from as usize, keep as usize - 1, 0, 0, 0]));
            }
            from = keep.saturating_add(1);
        }
        let mut opened = 0u8;
        if ended_on_failure(call(READ, [gate as usize, &raw mut opened as usize, 1, 0, 0])) != 1 {
            ended_on_failure(Err(io::ErrorKind::UnexpectedEof.into()));
        }
        let no_environment = [0usize];
        let exec = [self.program as usize, c"".as_ptr() as usize, self.argv.as_ptr() as usize, no_environment.as_ptr() as usize, AT_EMPTY_PATH];
        ended_on_failure(call(EXECVEAT, exec));
        Ok(())
    }
}

/// The result of a step after the host's start returned: a failure ends the process at once (nothing reports it to
/// the host but the end of the guest).
fn ended_on_failure(result: io::Result<usize>) -> usize {
    match result {
        Ok(value) => value,
        Err(_) => loop {
            let _ = call(EXIT_GROUP, [127, 0, 0, 0, 0]);
        },
    }
}

/// The process the host started, once it forked the guest: it closes every descriptor (the guest's pipe and the
/// report of the start are the guest's alone), waits on the guest and ends with the guest's exit code (128 and the
/// signal's number when a signal ended it). The guest is the first process of its process-id namespace: when it
/// ends, every process of that namespace is ended by the kernel.
fn wait_on(guest: usize) -> ! {
    let _ = call(CLOSE_RANGE, [0, u32::MAX as usize, 0, 0, 0]);
    let mut status = 0i32;
    while let Err(e) = call(WAIT4, [guest, &raw mut status as usize, 0, 0, 0]) {
        if e.raw_os_error() != Some(EINTR) {
            break;
        }
    }
    let code = if status & 0x7f == 0 { (status >> 8) & 0xff } else { 128 + (status & 0x7f) };
    loop {
        let _ = call(EXIT_GROUP, [code as usize, 0, 0, 0, 0]);
    }
}

/// The child's steps between its fork and its exec, behind every fence: every descriptor but its standard input,
/// output and error is closed at the exec, however the host opened it (the program it runs is a sealed copy held
/// open until then). Behind the Landlock fence, then, the steps of its [`Confinement`], which end in the exec. Only
/// system calls: nothing that allocates or takes a lock.
pub(super) fn enter(confinement: Option<&Confinement>) -> io::Result<()> {
    call(CLOSE_RANGE, [3, u32::MAX as usize, CLOSE_RANGE_CLOEXEC, 0, 0])?;
    confinement.map_or(Ok(()), Confinement::enter)
}

/// Sends `signal` to every process of the process group `group` (a child is the leader of its own): called before
/// the leader is reaped, or at once when it is, so the number is still its. A group that is gone is nothing.
pub(super) fn signal_group(group: u32, signal: usize) {
    let _ = call(KILL_PROCESS, [(-(group as isize)) as usize, signal, 0, 0, 0]);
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

/// A handle on a process (a pidfd) that stays its own whatever becomes of its number.
pub(super) type ProcessHandle = OwnedFd;

/// A handle on the process `pid`; `None` where it is gone.
pub(super) fn process_handle(pid: u32) -> Option<ProcessHandle> {
    let fd = call(PIDFD_OPEN, [pid as usize, 0, 0, 0, 0]).ok()?;
    #[allow(unsafe_code)] // the descriptor the kernel just made, owned here alone
    // SAFETY: `fd` is a new descriptor that nothing else holds.
    Some(unsafe { OwnedFd::from_raw_fd(fd as RawFd) })
}

/// Waits until the process of `handle` has ended (it runs no more; whoever is its parent reaps it).
pub(super) fn wait_ended(handle: &ProcessHandle) {
    const POLLIN: i16 = 1;
    let mut watched = (handle.as_raw_fd(), POLLIN, 0i16);
    while call(PPOLL, [&raw mut watched as usize, 1, 0, 0, 0]).is_err() {}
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

#[cfg(test)]
mod tests {
    use super::sealed_copy;
    use std::io::{Read, Seek, Write};

    // Guards against other bytes being substituted for the pinned build before exec.
    #[test]
    fn a_sealed_copy_can_be_neither_written_nor_resized() {
        let payload = b"pinned bytes";
        let mut copy = sealed_copy(payload).expect("sealed copy");
        assert!(
            copy.write_all(b"x").is_err(),
            "the sealed copy accepted a write"
        );
        assert!(
            copy.set_len(payload.len() as u64 + 1).is_err(),
            "the sealed copy accepted growth"
        );
        assert!(copy.set_len(0).is_err(), "the sealed copy accepted shrinking");
        copy.rewind().expect("rewind");
        let mut got = Vec::new();
        copy.read_to_end(&mut got).expect("read sealed copy");
        assert_eq!(got, payload, "the sealed copy holds exactly its bytes");
    }
}
