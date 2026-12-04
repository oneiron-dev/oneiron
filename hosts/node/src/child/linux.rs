//! The supervisor's system calls on Linux, raw (the workspace keeps no libc): the kill of a child's process group.

use std::io;

#[cfg(target_arch = "x86_64")]
mod numbers {
    pub const KILL_PROCESS: usize = 62;
}
#[cfg(target_arch = "aarch64")]
mod numbers {
    pub const KILL_PROCESS: usize = 129;
}
use numbers::KILL_PROCESS;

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

/// Kills every process of the process group `group` (a child is the leader of its own): called before the leader is
/// reaped, or at once when it is, so the number is still its. A group that is gone is nothing.
pub(super) fn kill_group(group: u32) {
    const SIGKILL: usize = 9;
    let _ = call(KILL_PROCESS, [(-(group as isize)) as usize, SIGKILL, 0, 0, 0]);
}
