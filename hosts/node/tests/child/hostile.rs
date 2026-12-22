//! A hostile child's moves against the supervisor (the second reading of the supervisor, its HIGH lines): each test
//! makes the move and proves the door that stops it. The child scripts answer through [`ASK`]: they echo the tag the
//! host put before each request, as an honest organ does.

use super::{BUDGET_SETTING, gone, grant, handles_beyond_the_first_three, organ, pinned};
use core_pack::words::ORGAN_FRAME;
use core_pack_api::ContentHash;
use host_node::child::{CHILD_ENDED, CHILD_REVOKED, ChildBudget, ChildPolicy, ChildSpec, Fence, LANDLOCK_FENCE, PROCESS_FENCE, Supervisor};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::time::Duration;

/// The Python of a child that reads one request (its tag is the first 16 bytes) and answers with that tag.
pub(super) const ASK: &str = "import os, sys\n\
def ask():\n    n = int.from_bytes(sys.stdin.buffer.read(5)[:4], 'little')\n    return sys.stdin.buffer.read(n)[:16]\n\
def answer(tag, out):\n    sys.stdout.buffer.write((len(tag) + len(out)).to_bytes(4, 'little') + b'\\0' + tag + out)\n    sys.stdout.buffer.flush()\n";

/// A request of at least 16 bytes.
pub(super) const REQUEST: &[u8] = b"a request of the host's";

pub(super) fn python(script: &str) -> host_node::child::PinnedBuild {
    pinned("/usr/bin/python3", &["-I", "-S", "-c", &format!("{ASK}{script}")])
}

fn landlock() -> Option<Fence> {
    super::landlock::proved()
}

/// Leaves `fd` open across an exec, as a library of the host's might (one that opens without close-on-exec).
#[allow(unsafe_code)] // one fcntl(F_SETFD, 0): the test makes the descriptor a careless library would leave
fn leave_open_across_exec(fd: i32) {
    // SAFETY: the call passes integers only.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!("syscall", inlateout("rax") 72isize => _, in("rdi") fd as isize, in("rsi") 2isize, in("rdx") 0isize,
            lateout("rcx") _, lateout("r11") _, options(nostack));
    }
    // SAFETY: as above.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        std::arch::asm!("svc 0", in("x8") 25usize, inlateout("x0") fd as isize => _, in("x1") 2isize, in("x2") 0isize, options(nostack));
    }
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{fd}")).expect("the descriptor's flags");
    let flags = info.lines().find_map(|l| l.strip_prefix("flags:")).and_then(|f| u32::from_str_radix(f.trim(), 8).ok()).expect("flags");
    assert_eq!(flags & 0o2_000_000, 0, "the descriptor is left open across an exec");
}
