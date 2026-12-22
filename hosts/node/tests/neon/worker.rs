//! Test-only CPU native worker speaking `observe CONFIG` and `serve CONFIG SOCKET` plus Codec v1
//! (`hello`, `generate`, `cancel`, `drain`, `shutdown`) for proving Linux confinement of
//! `host_node::child::native`.
//!
//! System-level behaviour matches the real runtime:
//! 1. Reads its strict config JSON file by path from `argv`.
//! 2. Takes fd 0, verifies it is strictly `O_RDONLY` (cannot write) and carries the write/grow/
//!    shrink seals, reads whole bytes from offset 0, hashes them with plain BLAKE3, and closes fd 0.
//! 3. Opens `/dev/urandom` to draw a 32-hex process `epoch`.
//! 4. Opens `/proc/self/exe` directly to SHA-256 hash its own running image after `execveat`.
//! 5. In `serve` mode, verifies all 8 pins before binding, verifies the socket directory is mode
//!    `0700` owned by its own uid, binds the `AF_UNIX` socket, sets mode `0600`, prints `ready`
//!    on stdout, verifies each peer's uid via `SO_PEERCRED`, spawns a thread per call, and
//!    receives sealed read-only prompt region descriptors via `SCM_RIGHTS`.

use std::collections::BTreeMap;
use std::fs::{self, File, Permissions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const RUNTIME_NAME: &str = "neon-cpu-test";
const BACKEND_NAME: &str = "cpu";
const LIBRARY_VERSION: &str = "1.0.0-test";
const FEATURE_CPU: &str = "cpu";
const MAX_FRAME_PAYLOAD: u64 = 64 * 1024 * 1024;

#[cfg(target_arch = "x86_64")]
mod sys {
    pub const WRITE: usize = 1;
    pub const SENDMSG: usize = 46;
    pub const RECVMSG: usize = 47;
    pub const GETSOCKOPT: usize = 55;
    pub const FCNTL: usize = 72;
    pub const GETEUID: usize = 107;
}

#[cfg(target_arch = "aarch64")]
mod sys {
    pub const WRITE: usize = 64;
    pub const SENDMSG: usize = 211;
    pub const RECVMSG: usize = 212;
    pub const GETSOCKOPT: usize = 209;
    pub const FCNTL: usize = 25;
    pub const GETEUID: usize = 175;
}

const F_GETFD: usize = 1;
const F_GETFL: usize = 3;
const F_GET_SEALS: usize = 1034;
const O_ACCMODE: usize = 3;
const O_RDONLY: usize = 0;
const F_SEAL_SHRINK: usize = 2;
const F_SEAL_GROW: usize = 4;
const F_SEAL_WRITE: usize = 8;
const REQUIRED_SEALS: usize = F_SEAL_WRITE | F_SEAL_GROW | F_SEAL_SHRINK;

const SOL_SOCKET: i32 = 1;
const SO_PEERCRED: i32 = 17;
const SCM_RIGHTS: i32 = 1;
const MSG_CTRUNC: i32 = 0x8;
const MSG_NOSIGNAL: usize = 0x4000;
const MSG_CMSG_CLOEXEC: usize = 0x4000_0000;
const EINTR: i32 = 4;
const EBADF: i32 = 9;

#[repr(C)]
struct IoVec {
    iov_base: *mut u8,
    iov_len: usize,
}

#[repr(C)]
struct MsgHdr {
    msg_name: *mut u8,
    msg_namelen: u32,
    msg_iov: *mut IoVec,
    msg_iovlen: usize,
    msg_control: *mut u8,
    msg_controllen: usize,
    msg_flags: i32,
}

#[repr(C)]
struct CmsgHdr {
    cmsg_len: usize,
    cmsg_level: i32,
    cmsg_type: i32,
}

#[repr(C)]
struct Ucred {
    pid: i32,
    uid: u32,
    gid: u32,
}

fn syscall5(number: usize, args: [usize; 5]) -> io::Result<usize> {
    let result: isize;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!(
            "syscall",
            inlateout("rax") number as isize => result,
            in("rdi") args[0],
            in("rsi") args[1],
            in("rdx") args[2],
            in("r10") args[3],
            in("r8") args[4],
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack)
        );
    }
    #[cfg(target_arch = "aarch64")]
    unsafe {
        std::arch::asm!(
            "svc 0",
            in("x8") number,
            inlateout("x0") args[0] as isize => result,
            in("x1") args[1],
            in("x2") args[2],
            in("x3") args[3],
            in("x4") args[4],
            options(nostack)
        );
    }
    if result < 0 {
        Err(io::Error::from_raw_os_error(-result as i32))
    } else {
        Ok(result as usize)
    }
}

fn geteuid() -> u32 {
    syscall5(sys::GETEUID, [0; 5]).unwrap_or(u32::MAX as usize) as u32
}

fn check_no_extra_inherited_fds() -> Result<(), String> {
    for fd in 3..64 {
        match syscall5(sys::FCNTL, [fd, F_GETFD, 0, 0, 0]) {
            Err(err) if err.raw_os_error() == Some(EBADF) => {}
            Ok(_) => return Err(format!("unexpected inherited fd {fd}")),
            Err(err) => return Err(format!("fcntl F_GETFD on fd {fd} failed: {err}")),
        }
    }
    Ok(())
}

fn read_and_verify_sealed_ro_fd(fd: RawFd, expected_len: Option<u64>) -> Result<Vec<u8>, String> {
    let flags = syscall5(sys::FCNTL, [fd as usize, F_GETFL, 0, 0, 0])
        .map_err(|e| format!("F_GETFL on fd {fd} failed: {e}"))?;
    if (flags & O_ACCMODE) != O_RDONLY {
        return Err(format!("fd {fd} is not O_RDONLY (flags={flags:#x})"));
    }
    let probe = [0u8; 1];
    if syscall5(sys::WRITE, [fd as usize, probe.as_ptr() as usize, 1, 0, 0]).is_ok() {
        return Err(format!("write to fd {fd} unexpectedly succeeded"));
    }
    let seals = syscall5(sys::FCNTL, [fd as usize, F_GET_SEALS, 0, 0, 0])
        .map_err(|e| format!("F_GET_SEALS on fd {fd} failed: {e}"))?;
    if (seals & REQUIRED_SEALS) != REQUIRED_SEALS {
        return Err(format!(
            "fd {fd} missing required seals (got {seals:#x}, need {REQUIRED_SEALS:#x})"
        ));
    }
    // SAFETY: Caller hands ownership of `fd` to this function, which reads and closes it.
    let mut file = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    let meta_len = file
        .metadata()
        .map_err(|e| format!("fstat fd {fd} failed: {e}"))?
        .len();
    if let Some(wanted) = expected_len
        && meta_len != wanted
    {
        return Err(format!("fd {fd} length {meta_len} != expected {wanted}"));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("seek fd {fd} failed: {e}"))?;
    let mut bytes = Vec::with_capacity(usize::try_from(meta_len).unwrap_or(0));
    file.read_to_end(&mut bytes)
        .map_err(|e| format!("read fd {fd} failed: {e}"))?;
    if bytes.len() as u64 != meta_len {
        return Err(format!(
            "fd {fd} read length {} != fstat length {meta_len}",
            bytes.len()
        ));
    }
    drop(file);
    Ok(bytes)
}

fn draw_epoch_from_urandom() -> Result<String, String> {
    let mut file = File::open("/dev/urandom").map_err(|e| format!("open /dev/urandom: {e}"))?;
    let mut raw = [0u8; 16];
    file.read_exact(&mut raw)
        .map_err(|e| format!("read /dev/urandom: {e}"))?;
    Ok(to_hex(&raw))
}

fn hash_self_exe_sha256() -> Result<String, String> {
    let mut file = File::open("/proc/self/exe").map_err(|e| format!("open /proc/self/exe: {e}"))?;
    let mut exe_bytes = Vec::new();
    file.read_to_end(&mut exe_bytes)
        .map_err(|e| format!("read /proc/self/exe: {e}"))?;
    if exe_bytes.is_empty() {
        return Err("/proc/self/exe was empty".into());
    }
    Ok(to_hex(&sha256(&exe_bytes)))
}

fn peer_uid(stream: &UnixStream) -> Result<u32, String> {
    let mut cred = Ucred {
        pid: -1,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = size_of::<Ucred>() as u32;
    syscall5(
        sys::GETSOCKOPT,
        [
            stream.as_raw_fd() as usize,
            SOL_SOCKET as usize,
            SO_PEERCRED as usize,
            (&raw mut cred) as usize,
            (&raw mut len) as usize,
        ],
    )
    .map_err(|e| format!("SO_PEERCRED failed: {e}"))?;
    if len != size_of::<Ucred>() as u32 {
        return Err("SO_PEERCRED length mismatch".into());
    }
    Ok(cred.uid)
}

fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 0x0f) as usize] as char);
    }
    out
}

// -----------------------------------------------------------------------------
// Plain BLAKE3 (official reference Merkle-tree algorithm, 32-byte output)
// -----------------------------------------------------------------------------

mod blake3_ref {
    const BLOCK_LEN: usize = 64;
    const CHUNK_LEN: usize = 1024;
    const CHUNK_START: u32 = 1 << 0;
    const CHUNK_END: u32 = 1 << 1;
    const PARENT: u32 = 1 << 2;
    const ROOT: u32 = 1 << 3;

    const IV: [u32; 8] = [
        0x6A09_E667,
        0xBB67_AE85,
        0x3C6E_F372,
        0xA54F_F53A,
        0x510E_527F,
        0x9B05_688C,
        0x1F83_D9AB,
        0x5BE0_CD19,
    ];

    const MSG_PERMUTATION: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];

    fn g(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, mx: u32, my: u32) {
        state[a] = state[a].wrapping_add(state[b]).wrapping_add(mx);
        state[d] = (state[d] ^ state[a]).rotate_right(16);
        state[c] = state[c].wrapping_add(state[d]);
        state[b] = (state[b] ^ state[c]).rotate_right(12);
        state[a] = state[a].wrapping_add(state[b]).wrapping_add(my);
        state[d] = (state[d] ^ state[a]).rotate_right(8);
        state[c] = state[c].wrapping_add(state[d]);
        state[b] = (state[b] ^ state[c]).rotate_right(7);
    }

    fn round(state: &mut [u32; 16], m: &[u32; 16]) {
        g(state, 0, 4, 8, 12, m[0], m[1]);
        g(state, 1, 5, 9, 13, m[2], m[3]);
        g(state, 2, 6, 10, 14, m[4], m[5]);
        g(state, 3, 7, 11, 15, m[6], m[7]);
        g(state, 0, 5, 10, 15, m[8], m[9]);
        g(state, 1, 6, 11, 12, m[10], m[11]);
        g(state, 2, 7, 8, 13, m[12], m[13]);
        g(state, 3, 4, 9, 14, m[14], m[15]);
    }

    fn permute(m: &mut [u32; 16]) {
        let mut next = [0u32; 16];
        for i in 0..16 {
            next[i] = m[MSG_PERMUTATION[i]];
        }
        *m = next;
    }

    fn compress(
        cv: &[u32; 8],
        block_words: &[u32; 16],
        counter: u64,
        block_len: u32,
        flags: u32,
    ) -> [u32; 16] {
        let mut state = [
            cv[0],
            cv[1],
            cv[2],
            cv[3],
            cv[4],
            cv[5],
            cv[6],
            cv[7],
            IV[0],
            IV[1],
            IV[2],
            IV[3],
            counter as u32,
            (counter >> 32) as u32,
            block_len,
            flags,
        ];
        let mut m = *block_words;
        for i in 0..7 {
            round(&mut state, &m);
            if i < 6 {
                permute(&mut m);
            }
        }
        for i in 0..8 {
            state[i] ^= state[i + 8];
            state[i + 8] ^= cv[i];
        }
        state
    }

    fn words_from_le(block: &[u8; BLOCK_LEN]) -> [u32; 16] {
        let mut words = [0u32; 16];
        for (w, chunk) in words.iter_mut().zip(block.chunks_exact(4)) {
            *w = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        words
    }

    fn first_8(words: [u32; 16]) -> [u32; 8] {
        [
            words[0], words[1], words[2], words[3], words[4], words[5], words[6], words[7],
        ]
    }

    struct Output {
        input_cv: [u32; 8],
        block_words: [u32; 16],
        counter: u64,
        block_len: u32,
        flags: u32,
    }

    impl Output {
        fn chaining_value(&self) -> [u32; 8] {
            first_8(compress(
                &self.input_cv,
                &self.block_words,
                self.counter,
                self.block_len,
                self.flags,
            ))
        }

        fn root_bytes(&self) -> [u8; 32] {
            let words = compress(
                &self.input_cv,
                &self.block_words,
                0,
                self.block_len,
                self.flags | ROOT,
            );
            let mut out = [0u8; 32];
            for (i, w) in words[..8].iter().enumerate() {
                out[i * 4..(i + 1) * 4].copy_from_slice(&w.to_le_bytes());
            }
            out
        }
    }

    struct ChunkState {
        cv: [u32; 8],
        chunk_counter: u64,
        block: [u8; BLOCK_LEN],
        block_len: usize,
        blocks_compressed: u8,
    }

    impl ChunkState {
        fn new(chunk_counter: u64) -> Self {
            Self {
                cv: IV,
                chunk_counter,
                block: [0u8; BLOCK_LEN],
                block_len: 0,
                blocks_compressed: 0,
            }
        }

        fn len(&self) -> usize {
            BLOCK_LEN * (self.blocks_compressed as usize) + self.block_len
        }

        fn start_flag(&self) -> u32 {
            if self.blocks_compressed == 0 {
                CHUNK_START
            } else {
                0
            }
        }

        fn update(&mut self, mut input: &[u8]) {
            while !input.is_empty() {
                if self.block_len == BLOCK_LEN {
                    let words = words_from_le(&self.block);
                    self.cv = first_8(compress(
                        &self.cv,
                        &words,
                        self.chunk_counter,
                        BLOCK_LEN as u32,
                        self.start_flag(),
                    ));
                    self.blocks_compressed += 1;
                    self.block = [0u8; BLOCK_LEN];
                    self.block_len = 0;
                }
                let take = (BLOCK_LEN - self.block_len).min(input.len());
                self.block[self.block_len..self.block_len + take].copy_from_slice(&input[..take]);
                self.block_len += take;
                input = &input[take..];
            }
        }

        fn output(&self) -> Output {
            Output {
                input_cv: self.cv,
                block_words: words_from_le(&self.block),
                counter: self.chunk_counter,
                block_len: self.block_len as u32,
                flags: self.start_flag() | CHUNK_END,
            }
        }
    }

    fn parent_output(left: [u32; 8], right: [u32; 8]) -> Output {
        let mut block_words = [0u32; 16];
        block_words[..8].copy_from_slice(&left);
        block_words[8..].copy_from_slice(&right);
        Output {
            input_cv: IV,
            block_words,
            counter: 0,
            block_len: BLOCK_LEN as u32,
            flags: PARENT,
        }
    }

    pub fn hash(mut input: &[u8]) -> [u8; 32] {
        let mut chunk_state = ChunkState::new(0);
        let mut cv_stack: Vec<[u32; 8]> = Vec::new();

        while !input.is_empty() {
            if chunk_state.len() == CHUNK_LEN {
                let mut new_cv = chunk_state.output().chaining_value();
                let mut total_chunks = chunk_state.chunk_counter + 1;
                while total_chunks & 1 == 0 {
                    let left = cv_stack.pop().expect("cv stack");
                    new_cv = parent_output(left, new_cv).chaining_value();
                    total_chunks >>= 1;
                }
                cv_stack.push(new_cv);
                chunk_state = ChunkState::new(chunk_state.chunk_counter + 1);
            }
            let want = CHUNK_LEN - chunk_state.len();
            let take = want.min(input.len());
            chunk_state.update(&input[..take]);
            input = &input[take..];
        }

        let mut output = chunk_state.output();
        while let Some(left) = cv_stack.pop() {
            output = parent_output(left, output.chaining_value());
        }
        output.root_bytes()
    }
}

// -----------------------------------------------------------------------------
// SHA-256 (FIPS 180-4)
// -----------------------------------------------------------------------------

fn sha256(input: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = input.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut out = [0u8; 32];
    for (i, w) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&w.to_be_bytes());
    }
    out
}

// -----------------------------------------------------------------------------
// Strict JSON parser (rejects duplicate keys) and encoder
// -----------------------------------------------------------------------------

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Uint(u64),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

impl Json {
    fn as_obj(&self) -> Option<&BTreeMap<String, Json>> {
        match self {
            Json::Obj(m) => Some(m),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Uint(n) => Some(*n),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Uint(n) => Some(*n as f64),
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Json, String> {
        std::str::from_utf8(bytes).map_err(|_| "invalid UTF-8 JSON".to_string())?;
        let mut p = Parser { src: bytes, pos: 0 };
        let val = p.value()?;
        p.skip_ws();
        if p.pos != p.src.len() {
            return Err("trailing data after JSON value".into());
        }
        Ok(val)
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.src.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn value(&mut self) -> Result<Json, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.literal(b"true", Json::Bool(true)),
            Some(b'f') => self.literal(b"false", Json::Bool(false)),
            Some(b'n') => self.literal(b"null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err("unexpected token in JSON".into()),
        }
    }

    fn literal(&mut self, word: &[u8], val: Json) -> Result<Json, String> {
        if self.src.get(self.pos..self.pos + word.len()) == Some(word) {
            self.pos += word.len();
            Ok(val)
        } else {
            Err("invalid JSON literal".into())
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.pos += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Obj(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err("expected string key in JSON object".into());
            }
            let key = self.string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err("expected ':' in JSON object".into());
            }
            self.pos += 1;
            let val = self.value()?;
            if map.insert(key, val).is_some() {
                return Err("duplicate key in JSON object".into());
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Json::Obj(map));
                }
                _ => return Err("expected ',' or '}' in JSON object".into()),
            }
        }
    }

    fn array(&mut self) -> Result<Json, String> {
        self.pos += 1;
        let mut arr = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Arr(arr));
        }
        loop {
            arr.push(self.value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Json::Arr(arr));
                }
                _ => return Err("expected ',' or ']' in JSON array".into()),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.src.get(self.pos).ok_or("unterminated escape")?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.src.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return Err("unpaired high surrogate".into());
                            }
                            self.pos += 2;
                            let low = self.hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err("invalid low surrogate".into());
                            }
                            let cp = 0x10000
                                + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
                            out.push(char::from_u32(cp).ok_or("invalid surrogate scalar")?);
                        } else {
                            out.push(
                                char::from_u32(u32::from(code)).ok_or("invalid unicode escape")?,
                            );
                        }
                    }
                    _ => return Err("invalid JSON string escape".into()),
                }
            } else if b < 0x20 {
                return Err("unescaped control character in JSON string".into());
            } else {
                let s = std::str::from_utf8(&self.src[self.pos..]).map_err(|_| "bad UTF-8")?;
                let ch = s.chars().next().ok_or("unexpected EOF")?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err("unterminated JSON string".into())
    }

    fn hex4(&mut self) -> Result<u16, String> {
        let slice = self
            .src
            .get(self.pos..self.pos + 4)
            .ok_or("short \\u escape")?;
        let text = std::str::from_utf8(slice).map_err(|_| "bad \\u escape")?;
        self.pos += 4;
        u16::from_str_radix(text, 16).map_err(|_| "invalid hex in \\u".into())
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        let mut is_float = false;
        if self.peek() == Some(b'-') {
            is_float = true;
            self.pos += 1;
        }
        while let Some(b'0'..=b'9') = self.peek() {
            self.pos += 1;
        }
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
        }
        let text = std::str::from_utf8(&self.src[start..self.pos]).map_err(|_| "bad number")?;
        if !is_float && let Ok(u) = text.parse::<u64>() {
            return Ok(Json::Uint(u));
        }
        let f: f64 = text.parse().map_err(|_| "invalid JSON number")?;
        if !f.is_finite() {
            return Err("non-finite JSON number".into());
        }
        Ok(Json::Num(f))
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(&mut out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// -----------------------------------------------------------------------------
// Config and Identity
// -----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct Identity {
    model: String,
    tokenizer: String,
    template: String,
    runtime: String,
    features: String,
    backend: String,
    library_version: String,
    kernel_sha256: String,
}

impl Identity {
    fn to_json_fields(&self, backend_epoch: Option<&str>) -> String {
        let mut s = format!(
            "\"model\":{},\"tokenizer\":{},\"template\":{},\"runtime\":{},\"features\":{},\"backend\":{},\"library_version\":{},\"kernel_sha256\":{}",
            json_escape(&self.model),
            json_escape(&self.tokenizer),
            json_escape(&self.template),
            json_escape(&self.runtime),
            json_escape(&self.features),
            json_escape(&self.backend),
            json_escape(&self.library_version),
            json_escape(&self.kernel_sha256),
        );
        if let Some(ep) = backend_epoch {
            s.push_str(&format!(",\"backend_epoch\":{}", json_escape(ep)));
        }
        s
    }

    fn worker_json(&self, epoch: &str) -> String {
        format!(
            "{{\"kind\":\"neon-decode\",\"backend\":{},\"identity\":{{{}}},\"build_evidence\":\"unknown\"}}",
            json_escape(&self.backend),
            self.to_json_fields(Some(epoch)),
        )
    }
}

struct LaunchConfig {
    pages: u32,
    pins: Option<Identity>,
}

fn parse_config(path: &Path, require_pins: bool) -> Result<LaunchConfig, String> {
    let bytes = fs::read(path).map_err(|e| format!("read config {}: {e}", path.display()))?;
    let val = Parser::parse(&bytes)?;
    let obj = val.as_obj().ok_or("config must be a JSON object")?;
    let expected_keys = if require_pins { 4 } else { 3 };
    if obj.len() != expected_keys {
        return Err(format!(
            "config must have exactly {expected_keys} keys, got {}",
            obj.len()
        ));
    }
    let pages_u64 = obj
        .get("pages")
        .and_then(Json::as_u64)
        .ok_or("config missing positive integer pages")?;
    let pages = u32::try_from(pages_u64).map_err(|_| "pages out of range")?;
    if pages == 0 {
        return Err("pages must be > 0".into());
    }
    let enc = obj
        .get("input_encoding")
        .and_then(Json::as_str)
        .ok_or("config missing input_encoding")?;
    if enc != "text_json" {
        return Err(format!("unsupported config input_encoding {enc}"));
    }
    let model_fd = obj
        .get("model_fd")
        .and_then(Json::as_u64)
        .ok_or("config missing model_fd")?;
    if model_fd != 0 {
        return Err(format!("model_fd must be 0, got {model_fd}"));
    }
    let pins = if require_pins {
        let pins_obj = obj
            .get("pins")
            .and_then(Json::as_obj)
            .ok_or("serve config missing pins object")?;
        if pins_obj.len() != 8 {
            return Err(format!("pins must have 8 keys, got {}", pins_obj.len()));
        }
        let get_str = |k: &str| -> Result<String, String> {
            pins_obj
                .get(k)
                .and_then(Json::as_str)
                .map(str::to_string)
                .ok_or_else(|| format!("pins missing string key {k}"))
        };
        Some(Identity {
            model: get_str("model")?,
            tokenizer: get_str("tokenizer")?,
            template: get_str("template")?,
            runtime: get_str("runtime")?,
            features: get_str("features")?,
            backend: get_str("backend")?,
            library_version: get_str("library_version")?,
            kernel_sha256: get_str("kernel_sha256")?,
        })
    } else {
        None
    };
    Ok(LaunchConfig { pages, pins })
}

// -----------------------------------------------------------------------------
// Framed AF_UNIX + SCM_RIGHTS I/O
// -----------------------------------------------------------------------------

fn cmsg_align(len: usize) -> usize {
    let align = size_of::<usize>();
    (len.saturating_add(align - 1)) & !(align - 1)
}

fn extract_scm_rights_fds(control: &[u8]) -> Vec<OwnedFd> {
    let mut fds = Vec::new();
    let mut pos = 0usize;
    let hdr_size = size_of::<CmsgHdr>();
    while pos.saturating_add(hdr_size) <= control.len() {
        let mut hdr_bytes = [0u8; size_of::<CmsgHdr>()];
        hdr_bytes.copy_from_slice(&control[pos..pos + hdr_size]);
        let hdr: CmsgHdr = unsafe { std::mem::transmute(hdr_bytes) };
        if hdr.cmsg_len < hdr_size || pos.saturating_add(hdr.cmsg_len) > control.len() {
            break;
        }
        if hdr.cmsg_level == SOL_SOCKET && hdr.cmsg_type == SCM_RIGHTS {
            let data = &control[pos + hdr_size..pos + hdr.cmsg_len];
            for chunk in data.chunks_exact(size_of::<i32>()) {
                let fd = i32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                if fd >= 0 {
                    fds.push(unsafe { OwnedFd::from_raw_fd(fd) });
                }
            }
        }
        let step = cmsg_align(hdr.cmsg_len);
        if step == 0 {
            break;
        }
        pos = pos.saturating_add(step);
    }
    fds
}

struct ReceivedFrame {
    payload: Vec<u8>,
    first_read_len: usize,
    fds: Vec<OwnedFd>,
}

fn recv_chunk(fd: RawFd, buf: &mut [u8]) -> Result<(usize, Vec<OwnedFd>), String> {
    let mut control_words = [0u64; 32];
    loop {
        let mut iov = [IoVec {
            iov_base: buf.as_mut_ptr(),
            iov_len: buf.len(),
        }];
        let control_len = size_of_val(&control_words);
        let mut msg = MsgHdr {
            msg_name: std::ptr::null_mut(),
            msg_namelen: 0,
            msg_iov: iov.as_mut_ptr(),
            msg_iovlen: 1,
            msg_control: control_words.as_mut_ptr().cast(),
            msg_controllen: control_len,
            msg_flags: 0,
        };
        match syscall5(
            sys::RECVMSG,
            [fd as usize, (&raw mut msg) as usize, MSG_CMSG_CLOEXEC, 0, 0],
        ) {
            Ok(n) => {
                let used = msg.msg_controllen.min(control_len);
                let control = unsafe {
                    std::slice::from_raw_parts(control_words.as_ptr().cast::<u8>(), used)
                };
                let fds = extract_scm_rights_fds(control);
                if (msg.msg_flags & MSG_CTRUNC) != 0 {
                    return Err("control message truncated".into());
                }
                return Ok((n, fds));
            }
            Err(err) if err.raw_os_error() == Some(EINTR) => continue,
            Err(err) => return Err(format!("recvmsg failed: {err}")),
        }
    }
}

fn recv_frame(fd: RawFd) -> Result<Option<ReceivedFrame>, String> {
    let mut header = [0u8; 8];
    let mut got = 0usize;
    let mut first_read_len = 0usize;
    let mut fds = Vec::new();
    while got < 8 {
        let (n, mut chunk_fds) = recv_chunk(fd, &mut header[got..])?;
        if n == 0 {
            if got == 0 {
                return Ok(None);
            }
            return Err("EOF mid-frame header".into());
        }
        if got == 0 {
            first_read_len = n;
            fds.append(&mut chunk_fds);
        } else {
            drop(chunk_fds);
        }
        got += n;
    }
    let len = u64::from_be_bytes(header);
    if len > MAX_FRAME_PAYLOAD {
        return Err(format!("frame payload length {len} exceeds maximum"));
    }
    let mut payload = vec![0u8; len as usize];
    let mut off = 0usize;
    while off < payload.len() {
        let (n, extra_fds) = recv_chunk(fd, &mut payload[off..])?;
        drop(extra_fds);
        if n == 0 {
            return Err("EOF mid-frame payload".into());
        }
        off += n;
    }
    Ok(Some(ReceivedFrame {
        payload,
        first_read_len,
        fds,
    }))
}

fn send_frame(writer: &Mutex<UnixStream>, payload: &[u8]) -> Result<(), String> {
    let stream = writer.lock().unwrap_or_else(|e| e.into_inner());
    let fd = stream.as_raw_fd();
    let header = (payload.len() as u64).to_be_bytes();
    for mut slice in [&header[..], payload] {
        while !slice.is_empty() {
            let mut iov = [IoVec {
                iov_base: slice.as_ptr().cast_mut(),
                iov_len: slice.len(),
            }];
            let msg = MsgHdr {
                msg_name: std::ptr::null_mut(),
                msg_namelen: 0,
                msg_iov: iov.as_mut_ptr(),
                msg_iovlen: 1,
                msg_control: std::ptr::null_mut(),
                msg_controllen: 0,
                msg_flags: 0,
            };
            match syscall5(
                sys::SENDMSG,
                [fd as usize, (&raw const msg) as usize, MSG_NOSIGNAL, 0, 0],
            ) {
                Ok(0) => return Err("socket closed on write".into()),
                Ok(n) => slice = &slice[n..],
                Err(err) if err.raw_os_error() == Some(EINTR) => continue,
                Err(err) => return Err(format!("sendmsg failed: {err}")),
            }
        }
    }
    Ok(())
}

fn send_envelope(
    writer: &Mutex<UnixStream>,
    op: &str,
    request_id: u64,
    epoch: &str,
    body_json: &str,
) -> Result<(), String> {
    let json = format!(
        "{{\"v\":1,\"op\":{},\"request_id\":{request_id},\"epoch\":{},\"body\":{body_json}}}",
        json_escape(op),
        json_escape(epoch),
    );
    send_frame(writer, json.as_bytes())
}

fn send_call_event(
    writer: &Mutex<UnixStream>,
    op: &str,
    request_id: u64,
    epoch: &str,
    seq: u64,
    body_json: &str,
) -> Result<(), String> {
    let json = format!(
        "{{\"v\":1,\"op\":{},\"request_id\":{request_id},\"epoch\":{},\"seq\":{seq},\"body\":{body_json}}}",
        json_escape(op),
        json_escape(epoch),
    );
    send_frame(writer, json.as_bytes())
}

// -----------------------------------------------------------------------------
// Serve Loop & Deterministic CPU Continuation
// -----------------------------------------------------------------------------

struct ActiveCalls {
    flags: BTreeMap<u64, Arc<AtomicBool>>,
    handles: Vec<JoinHandle<()>>,
}

fn join_all(calls: &Mutex<ActiveCalls>) {
    let handles = {
        let mut guard = calls.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut guard.handles)
    };
    for h in handles {
        let _ = h.join();
    }
}

fn serve_connection(
    stream: UnixStream,
    identity: Arc<Identity>,
    epoch: Arc<String>,
    pages: u32,
) -> Result<(), String> {
    let my_uid = geteuid();
    let client_uid = peer_uid(&stream)?;
    if client_uid != my_uid {
        return Err(format!("peer uid {client_uid} != worker uid {my_uid}"));
    }

    let read_fd = stream.as_raw_fd();
    let writer = Arc::new(Mutex::new(stream));
    let active = Arc::new(Mutex::new(ActiveCalls {
        flags: BTreeMap::new(),
        handles: Vec::new(),
    }));
    let mut draining = false;

    while let Some(frame) = recv_frame(read_fd)? {
        let val = Parser::parse(&frame.payload)?;
        let obj = val.as_obj().ok_or("frame payload must be a JSON object")?;
        if obj.get("v").and_then(Json::as_u64) != Some(1) {
            return Err("unsupported codec version".into());
        }
        let op = obj
            .get("op")
            .and_then(Json::as_str)
            .ok_or("frame missing op")?;
        let request_id = obj
            .get("request_id")
            .and_then(Json::as_u64)
            .ok_or("frame missing request_id")?;
        let req_epoch = obj.get("epoch").and_then(Json::as_str);
        let body = obj.get("body").and_then(Json::as_obj);

        match op {
            "hello" => {
                drop(frame.fds);
                let hello_body = format!(
                    "{{\"schema\":1,\"model\":{},\"worker\":{},\"epoch\":{},\"versions\":{{\"neon-decode\":{},\"kernel\":{}}},\"stats\":{{\"gpu_bytes\":0,\"cache_pages\":{pages}}},\"capabilities\":{{\"ops\":[\"hello\",\"generate\",\"cancel\",\"stats\",\"drain\",\"shutdown\"],\"input_encodings\":[\"text_json\"],\"stream\":true,\"tool_calls\":false,\"token_ids\":true,\"drafting\":false,\"scheduling\":\"serial\"}}}}",
                    json_escape(&identity.model),
                    identity.worker_json(&epoch),
                    json_escape(&epoch),
                    json_escape(&identity.library_version),
                    json_escape(&identity.kernel_sha256),
                );
                send_envelope(&writer, "hello", request_id, &epoch, &hello_body)?;
            }
            "stats" => {
                drop(frame.fds);
                let stats_body = format!("{{\"gpu_bytes\":0,\"cache_pages\":{pages}}}");
                send_envelope(&writer, "stats", request_id, &epoch, &stats_body)?;
            }
            "generate" => {
                if let Some(ep) = req_epoch
                    && ep != epoch.as_str()
                {
                    drop(frame.fds);
                    send_envelope(
                        &writer,
                        "refused",
                        request_id,
                        &epoch,
                        "{\"code\":\"epoch_mismatch\",\"message\":\"epoch_mismatch\"}",
                    )?;
                    continue;
                }
                if draining {
                    drop(frame.fds);
                    send_envelope(
                        &writer,
                        "refused",
                        request_id,
                        &epoch,
                        "{\"code\":\"draining\",\"message\":\"draining\"}",
                    )?;
                    continue;
                }
                let Some(body) = body else {
                    drop(frame.fds);
                    send_envelope(
                        &writer,
                        "refused",
                        request_id,
                        &epoch,
                        "{\"code\":\"invalid_request\",\"message\":\"invalid_request\"}",
                    )?;
                    continue;
                };
                handle_generate(
                    request_id,
                    body,
                    frame.first_read_len,
                    frame.fds,
                    pages,
                    Arc::clone(&identity),
                    Arc::clone(&epoch),
                    Arc::clone(&writer),
                    Arc::clone(&active),
                )?;
            }
            "cancel" => {
                drop(frame.fds);
                let target_id = body
                    .and_then(|b| b.get("request_id"))
                    .and_then(Json::as_u64)
                    .unwrap_or(request_id);
                let guard = active.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(flag) = guard.flags.get(&target_id) {
                    flag.store(true, Ordering::SeqCst);
                }
            }
            "drain" => {
                drop(frame.fds);
                draining = true;
                join_all(&active);
                send_envelope(&writer, "drained", request_id, &epoch, "{\"drained\":true}")?;
            }
            "shutdown" => {
                drop(frame.fds);
                join_all(&active);
                send_envelope(&writer, "shutdown", request_id, &epoch, "{}")?;
                break;
            }
            _ => {
                drop(frame.fds);
                send_envelope(
                    &writer,
                    "refused",
                    request_id,
                    &epoch,
                    "{\"code\":\"invalid_request\",\"message\":\"invalid_request\"}",
                )?;
            }
        }
    }

    join_all(&active);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn handle_generate(
    request_id: u64,
    body: &BTreeMap<String, Json>,
    first_read_len: usize,
    mut fds: Vec<OwnedFd>,
    pages: u32,
    identity: Arc<Identity>,
    epoch: Arc<String>,
    writer: Arc<Mutex<UnixStream>>,
    active: Arc<Mutex<ActiveCalls>>,
) -> Result<(), String> {
    let refuse = |code: &str| -> Result<(), String> {
        let msg = format!("{{\"code\":{c},\"message\":{c}}}", c = json_escape(code));
        send_envelope(&writer, "refused", request_id, &epoch, &msg)
    };

    let Some(input) = body.get("input").and_then(Json::as_obj) else {
        return refuse("invalid_request");
    };
    let encoding = input.get("encoding").and_then(Json::as_str).unwrap_or("");
    if encoding != "text_json" {
        return refuse("unsupported_encoding");
    }
    let fd_index = input.get("fd_index").and_then(Json::as_u64);
    let offset = input.get("offset").and_then(Json::as_u64);
    let length = input.get("length").and_then(Json::as_u64);
    if fd_index != Some(0) || offset != Some(0) {
        return refuse("invalid_input");
    }
    let Some(length) = length else {
        return refuse("invalid_input");
    };
    // Verify SCM_RIGHTS arrived with the single first ancillary byte write.
    if first_read_len != 1 || fds.len() != 1 {
        return refuse("invalid_input");
    }
    let region_owned = fds.remove(0);
    use std::os::fd::IntoRawFd;
    let region_raw = region_owned.into_raw_fd();
    let Ok(region_bytes) = read_and_verify_sealed_ro_fd(region_raw, Some(length)) else {
        return refuse("invalid_input");
    };

    // Strict text_json object: exactly one key "text" (string), no literal U+2581.
    let Ok(region_val) = Parser::parse(&region_bytes) else {
        return refuse("invalid_input");
    };
    let Some(region_obj) = region_val.as_obj() else {
        return refuse("invalid_input");
    };
    if region_obj.len() != 1 {
        return refuse("invalid_input");
    }
    let Some(prompt_text) = region_obj.get("text").and_then(Json::as_str) else {
        return refuse("invalid_input");
    };
    if prompt_text.contains('\u{2581}') {
        return refuse("invalid_input");
    }
    let prompt_text = prompt_text.to_string();

    // Strict params validation.
    let Some(params) = body.get("params").and_then(Json::as_obj) else {
        return refuse("invalid_request");
    };
    for key in params.keys() {
        if !matches!(
            key.as_str(),
            "temperature"
                | "top_k"
                | "top_p"
                | "max_tokens"
                | "seed"
                | "return_token_ids"
                | "model"
                | "min_p"
        ) {
            return refuse("invalid_request");
        }
    }
    if let Some(min_p) = params.get("min_p")
        && min_p.as_f64() != Some(0.0)
    {
        return refuse("invalid_request");
    }
    if let Some(model_val) = params.get("model")
        && model_val.as_str() != Some(identity.model.as_str())
    {
        return refuse("invalid_request");
    }
    let temperature = params
        .get("temperature")
        .and_then(Json::as_f64)
        .unwrap_or(0.0);
    if !temperature.is_finite() || temperature < 0.0 {
        return refuse("invalid_request");
    }
    if let Some(top_p_val) = params.get("top_p") {
        let Some(top_p) = top_p_val.as_f64() else {
            return refuse("invalid_request");
        };
        if !top_p.is_finite() || top_p <= 0.0 || top_p > 1.0 {
            return refuse("invalid_request");
        }
    }
    let max_tokens = params.get("max_tokens").and_then(Json::as_u64).unwrap_or(0);
    if max_tokens == 0 {
        return refuse("invalid_request");
    }
    let seed = params.get("seed").and_then(Json::as_u64).unwrap_or(0) as u32;
    let return_token_ids = params
        .get("return_token_ids")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let stream = body.get("stream").and_then(Json::as_bool).unwrap_or(false);

    let prompt_tokens = prompt_text.len() as u64 + 1;
    let max_ctx = u64::from(pages) * 256;
    if prompt_tokens.saturating_add(max_tokens) > max_ctx {
        return refuse("invalid_input");
    }

    let cancelled = Arc::new(AtomicBool::new(false));
    let cancel_for_thread = Arc::clone(&cancelled);
    let active_for_thread = Arc::clone(&active);

    let handle = thread::Builder::new()
        .name(format!("neon-call-{request_id}"))
        .stack_size(512 * 1024)
        .spawn(move || {
            run_generate_call(
                request_id,
                &prompt_text,
                max_tokens,
                temperature,
                seed,
                return_token_ids,
                stream,
                &identity,
                &epoch,
                &writer,
                &cancel_for_thread,
            );
            let mut guard = active_for_thread.lock().unwrap_or_else(|e| e.into_inner());
            guard.flags.remove(&request_id);
        })
        .map_err(|e| format!("spawn call thread failed: {e}"))?;

    let mut guard = active.lock().unwrap_or_else(|e| e.into_inner());
    guard.flags.insert(request_id, cancelled);
    guard.handles.push(handle);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_generate_call(
    request_id: u64,
    prompt: &str,
    max_tokens: u64,
    temperature: f64,
    seed: u32,
    return_token_ids: bool,
    stream: bool,
    identity: &Identity,
    epoch: &str,
    writer: &Mutex<UnixStream>,
    cancelled: &AtomicBool,
) {
    let started = Instant::now();
    let mut seq = 1u64;
    if stream {
        let _ = send_call_event(writer, "accepted", request_id, epoch, seq, "{}");
        seq += 1;
        for _ in 0..max_tokens {
            if cancelled.load(Ordering::SeqCst) {
                let _ = send_call_event(
                    writer,
                    "released",
                    request_id,
                    epoch,
                    seq,
                    "{\"outcome\":\"cancelled\"}",
                );
                return;
            }
            thread::sleep(Duration::from_millis(15));
        }
        if cancelled.load(Ordering::SeqCst) {
            let _ = send_call_event(
                writer,
                "released",
                request_id,
                epoch,
                seq,
                "{\"outcome\":\"cancelled\"}",
            );
            return;
        }
    }

    // Deterministic CPU token synthesis (BOS=1, byte tokens = byte+2, EOS=0).
    let mut prompt_ids: Vec<u32> = Vec::with_capacity(prompt.len() + 1);
    prompt_ids.push(1);
    for b in prompt.as_bytes() {
        prompt_ids.push(u32::from(*b) + 2);
    }
    let mut prompt_le = Vec::with_capacity(prompt_ids.len() * 4);
    for id in &prompt_ids {
        prompt_le.extend_from_slice(&id.to_le_bytes());
    }
    let prompt_ids_sha256 = to_hex(&sha256(&prompt_le));

    let alphabet = b"abcdefghijklmnopqrstuvwxyz ";
    let mut state: u32 = seed ^ (prompt.len() as u32).wrapping_mul(0x9e37_79b9);
    let mut content = String::new();
    let mut out_ids: Vec<u32> = Vec::new();
    let count = max_tokens.min(64) as usize;
    for i in 0..count {
        let idx = if temperature == 0.0 {
            (prompt.len() + i) % alphabet.len()
        } else {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state as usize) % alphabet.len()
        };
        let byte = alphabet[idx];
        content.push(byte as char);
        out_ids.push(u32::from(byte) + 2);
    }

    let finish_reason = if count as u64 == max_tokens {
        "length"
    } else {
        "stop"
    };
    let extra_ids = if return_token_ids {
        let ids_str: Vec<String> = out_ids.iter().map(u32::to_string).collect();
        format!(
            ",\"token_ids\":[{}],\"prompt_ids_sha256\":{}",
            ids_str.join(","),
            json_escape(&prompt_ids_sha256),
        )
    } else {
        String::new()
    };
    let prompt_tokens = prompt_ids.len();
    let completion_tokens = out_ids.len();
    let total_tokens = prompt_tokens + completion_tokens;
    let ttft_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    let final_body = format!(
        "{{\"outcome\":\"done\",\"model\":{},\"message\":{{\"role\":\"assistant\",\"content\":{}}},\"finish_reason\":{},\"usage\":{{\"prompt_tokens\":{prompt_tokens},\"completion_tokens\":{completion_tokens},\"total_tokens\":{total_tokens},\"inference_calls\":[{{\"worker\":{},\"output_tokens\":{completion_tokens},\"end_reason\":{},\"ttft_us\":{ttft_us}}}]}}{extra_ids}}}",
        json_escape(&identity.model),
        json_escape(&content),
        json_escape(finish_reason),
        identity.worker_json(epoch),
        json_escape(finish_reason),
    );

    if !stream {
        let _ = send_call_event(writer, "accepted", request_id, epoch, seq, "{}");
        seq += 1;
    }
    let _ = send_call_event(writer, "admitted", request_id, epoch, seq, "{}");
    seq += 1;
    let _ = send_call_event(writer, "first_token", request_id, epoch, seq, "{}");
    seq += 1;
    let _ = send_call_event(writer, "final", request_id, epoch, seq, &final_body);
}

fn run() -> Result<(), String> {
    check_no_extra_inherited_fds()?;
    if std::env::vars_os().next().is_some() {
        return Err("worker environment must be empty".into());
    }
    if std::env::current_dir().map_err(|e| format!("getcwd: {e}"))? != Path::new("/") {
        return Err("worker cwd must be /".into());
    }

    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("");
    let (config_path, socket_path) = match mode {
        "observe" if args.len() == 3 => (Path::new(&args[2]), None),
        "serve" if args.len() == 4 => (Path::new(&args[2]), Some(Path::new(&args[3]))),
        _ => return Err("usage: worker observe CONFIG | serve CONFIG SOCKET".into()),
    };

    let config = parse_config(config_path, socket_path.is_some())?;
    let model_bytes = read_and_verify_sealed_ro_fd(0, None)?;
    let model_hash = format!("blake3:{}", to_hex(&blake3_ref::hash(&model_bytes)));
    let epoch = draw_epoch_from_urandom()?;
    let exe_sha256 = hash_self_exe_sha256()?;

    let identity = Identity {
        model: model_hash.clone(),
        tokenizer: model_hash,
        template: "none".into(),
        runtime: RUNTIME_NAME.into(),
        features: FEATURE_CPU.into(),
        backend: BACKEND_NAME.into(),
        library_version: LIBRARY_VERSION.into(),
        kernel_sha256: exe_sha256,
    };

    match socket_path {
        None => {
            let line = format!("{{{}}}\n", identity.to_json_fields(None));
            let mut out = io::stdout().lock();
            out.write_all(line.as_bytes())
                .and_then(|()| out.flush())
                .map_err(|e| format!("stdout write failed: {e}"))?;
            Ok(())
        }
        Some(sock_path) => {
            let Some(expected_pins) = config.pins else {
                return Err("serve config missing pins".into());
            };
            if expected_pins != identity {
                return Err("pins mismatch before bind".into());
            }
            let sock_dir = sock_path.parent().ok_or("socket path has no parent")?;
            let dir_meta =
                fs::symlink_metadata(sock_dir).map_err(|e| format!("stat socket dir: {e}"))?;
            let my_uid = geteuid();
            if !dir_meta.is_dir() || (dir_meta.mode() & 0o777) != 0o700 || dir_meta.uid() != my_uid
            {
                return Err("socket directory must be mode 0700 owned by worker uid".into());
            }
            let listener =
                UnixListener::bind(sock_path).map_err(|e| format!("bind socket: {e}"))?;
            fs::set_permissions(sock_path, Permissions::from_mode(0o600))
                .map_err(|e| format!("chmod socket 0600: {e}"))?;

            {
                let mut out = io::stdout().lock();
                out.write_all(b"ready\n")
                    .and_then(|()| out.flush())
                    .map_err(|e| format!("write ready: {e}"))?;
            }

            let (stream, _) = listener.accept().map_err(|e| format!("accept: {e}"))?;
            let res = serve_connection(stream, Arc::new(identity), Arc::new(epoch), config.pages);
            drop(listener);
            let _ = fs::remove_file(sock_path);
            res
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
