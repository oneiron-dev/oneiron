//! Darwin `<sys/proc_info.h>` socket descriptors shared by the door and the home embedder.

use std::mem::offset_of;
use std::net::{Ipv4Addr, SocketAddrV4};

#[cfg(target_os = "macos")]
pub const PROC_ALL_PIDS: u32 = 1;
#[cfg(target_os = "macos")]
pub const PROC_PIDFDSOCKETINFO: libc::c_int = 3;
pub const SOCKINFO_TCP: libc::c_int = 2;
pub const TSI_S_LISTEN: libc::c_int = 1;
pub const INI_IPV4: u8 = 0x1;
pub const DARWIN_AF_INET: libc::c_int = 2;
pub const DARWIN_SOCK_STREAM: libc::c_int = 1;
pub const SOCK_MAXADDRLEN: usize = 255;

#[cfg(target_os = "macos")]
const _: () = {
    assert!(DARWIN_AF_INET == libc::AF_INET);
    assert!(DARWIN_SOCK_STREAM == libc::SOCK_STREAM);
    assert!(SOCK_MAXADDRLEN == libc::SOCK_MAXADDRLEN as usize);
    assert!(size_of::<VinfoStat>() == size_of::<libc::vinfo_stat>());
};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProcFileInfo {
    pub fi_openflags: u32,
    pub fi_status: u32,
    pub fi_offset: i64,
    pub fi_type: i32,
    pub fi_guardflags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VinfoStat {
    pub vst_dev: u32,
    pub vst_mode: u16,
    pub vst_nlink: u16,
    pub vst_ino: u64,
    pub vst_uid: u32,
    pub vst_gid: u32,
    pub vst_atime: i64,
    pub vst_atimensec: i64,
    pub vst_mtime: i64,
    pub vst_mtimensec: i64,
    pub vst_ctime: i64,
    pub vst_ctimensec: i64,
    pub vst_birthtime: i64,
    pub vst_birthtimensec: i64,
    pub vst_size: i64,
    pub vst_blocks: i64,
    pub vst_blksize: i32,
    pub vst_flags: u32,
    pub vst_gen: u32,
    pub vst_rdev: u32,
    pub vst_qspare: [i64; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SockbufInfo {
    pub sbi_cc: u32,
    pub sbi_hiwat: u32,
    pub sbi_mbcnt: u32,
    pub sbi_mbmax: u32,
    pub sbi_lowat: u32,
    pub sbi_flags: i16,
    pub sbi_timeo: i16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct In4In6Addr {
    pub i46a_pad32: [u32; 3],
    pub i46a_addr4: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union InSockinfoAddr {
    pub ina_46: In4In6Addr,
    pub ina_6: [u8; 16],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct InSockinfoV4 {
    pub in4_tos: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct InSockinfoV6 {
    pub in6_hlim: u8,
    pub in6_cksum: libc::c_int,
    pub in6_ifindex: u16,
    pub in6_hops: i16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct InSockinfo {
    pub insi_fport: libc::c_int,
    pub insi_lport: libc::c_int,
    pub insi_gencnt: u64,
    pub insi_flags: u32,
    pub insi_flow: u32,
    pub insi_vflag: u8,
    pub insi_ip_ttl: u8,
    pub rfu_1: u32,
    pub insi_faddr: InSockinfoAddr,
    pub insi_laddr: InSockinfoAddr,
    pub insi_v4: InSockinfoV4,
    pub insi_v6: InSockinfoV6,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TcpSockinfo {
    pub tcpsi_ini: InSockinfo,
    pub tcpsi_state: libc::c_int,
    pub tcpsi_timer: [libc::c_int; 4],
    pub tcpsi_mss: libc::c_int,
    pub tcpsi_flags: u32,
    pub rfu_1: u32,
    pub tcpsi_tp: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct UnSockinfo {
    pub unsi_conn_so: u64,
    pub unsi_conn_pcb: u64,
    pub unsi_addr: [u8; SOCK_MAXADDRLEN],
    pub unsi_caddr: [u8; SOCK_MAXADDRLEN],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union SocketProto {
    pub pri_in: InSockinfo,
    pub pri_tcp: TcpSockinfo,
    pub pri_un: UnSockinfo,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SocketInfo {
    pub soi_stat: VinfoStat,
    pub soi_so: u64,
    pub soi_pcb: u64,
    pub soi_type: libc::c_int,
    pub soi_protocol: libc::c_int,
    pub soi_family: libc::c_int,
    pub soi_options: i16,
    pub soi_linger: i16,
    pub soi_state: i16,
    pub soi_qlen: i16,
    pub soi_incqlen: i16,
    pub soi_qlimit: i16,
    pub soi_timeo: i16,
    pub soi_error: u16,
    pub soi_oobmark: u32,
    pub soi_rcv: SockbufInfo,
    pub soi_snd: SockbufInfo,
    pub soi_kind: libc::c_int,
    pub rfu_1: u32,
    pub soi_proto: SocketProto,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SocketFdInfo {
    pub pfi: ProcFileInfo,
    pub psi: SocketInfo,
}

const _: () = {
    assert!(size_of::<ProcFileInfo>() == 24);
    assert!(size_of::<VinfoStat>() == 136);
    assert!(size_of::<SockbufInfo>() == 24);
    assert!(size_of::<In4In6Addr>() == 16);
    assert!(size_of::<InSockinfo>() == 80);
    assert!(size_of::<TcpSockinfo>() == 120);
    assert!(size_of::<UnSockinfo>() == 528);
    assert!(size_of::<SocketProto>() == 528);
    assert!(size_of::<SocketInfo>() == 768);
    assert!(size_of::<SocketFdInfo>() == 792);

    assert!(offset_of!(SocketFdInfo, psi) == 24);
    assert!(offset_of!(SocketInfo, soi_so) == 136);
    assert!(offset_of!(SocketInfo, soi_type) == 152);
    assert!(offset_of!(SocketInfo, soi_family) == 160);
    assert!(offset_of!(SocketInfo, soi_options) == 164);
    assert!(offset_of!(SocketInfo, soi_kind) == 232);
    assert!(offset_of!(SocketInfo, soi_proto) == 240);
    assert!(offset_of!(In4In6Addr, i46a_addr4) == 12);
    assert!(offset_of!(InSockinfo, insi_lport) == 4);
    assert!(offset_of!(InSockinfo, insi_gencnt) == 8);
    assert!(offset_of!(InSockinfo, insi_vflag) == 24);
    assert!(offset_of!(InSockinfo, insi_laddr) == 48);
    assert!(offset_of!(TcpSockinfo, tcpsi_state) == 80);
};

/// Extracts `(socket_id, addr)` from a populated Darwin `socket_fdinfo` iff it describes a
/// listening IPv4 TCP socket (`AF_INET`, `SOCK_STREAM`, `SOCKINFO_TCP`, `TSI_S_LISTEN`,
/// `INI_IPV4`).
pub fn listening_ipv4_tcp(info: &SocketFdInfo, pid: i32, fd: i32) -> Option<(u64, SocketAddrV4)> {
    let psi = &info.psi;
    if psi.soi_family != DARWIN_AF_INET
        || psi.soi_type != DARWIN_SOCK_STREAM
        || psi.soi_kind != SOCKINFO_TCP
    {
        return None;
    }
    #[allow(unsafe_code)]
    // SAFETY: `soi_kind == SOCKINFO_TCP` selects the `pri_tcp` union variant populated by XNU.
    let tcp = unsafe { psi.soi_proto.pri_tcp };
    if tcp.tcpsi_state != TSI_S_LISTEN || (tcp.tcpsi_ini.insi_vflag & INI_IPV4) == 0 {
        return None;
    }
    let raw_port = u16::try_from(tcp.tcpsi_ini.insi_lport).ok()?;
    let port = u16::from_be(raw_port);
    if port == 0 {
        return None;
    }
    #[allow(unsafe_code)]
    // SAFETY: `INI_IPV4` selects the `ina_46` union variant containing the IPv4 `in_addr`.
    let s_addr = unsafe { tcp.tcpsi_ini.insi_laddr.ina_46.i46a_addr4 };
    let ip = Ipv4Addr::from(s_addr.to_ne_bytes());
    let socket_id = darwin_socket_id(psi.soi_so, tcp.tcpsi_ini.insi_gencnt, pid, fd);
    Some((socket_id, SocketAddrV4::new(ip, port)))
}
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Derives a deterministic, non-zero 64-bit identity for a Darwin kernel TCP socket.
///
/// Prefers the kernel socket handle (`soi_so`) combined with the monotonic `inpcb` generation
/// count (`insi_gencnt`) so inherited FDs share one identity while a listener replacement on the
/// same port (even reusing a kernel slab slot) produces a distinct identity. Falls back
/// deterministically to `(pid, fd)` if both kernel handles are zero.
pub(super) fn darwin_socket_id(soi_so: u64, insi_gencnt: u64, pid: i32, fd: i32) -> u64 {
    let raw = if soi_so != 0 || insi_gencnt != 0 {
        splitmix64(soi_so ^ splitmix64(insi_gencnt))
    } else {
        let pid_bits = u64::from(u32::try_from(pid).unwrap_or(0));
        let fd_bits = u64::from(u32::try_from(fd).unwrap_or(0));
        splitmix64((pid_bits << 32) | fd_bits)
    };
    if raw == 0 { 1 } else { raw }
}

#[cfg(target_os = "macos")]
pub(super) fn socket_info(pid: i32, fd: i32) -> std::io::Result<SocketFdInfo> {
    let size = size_of::<SocketFdInfo>() as libc::c_int;
    // SAFETY: SocketFdInfo matches Darwin's socket_fdinfo. Its fields are integers
    // or unions of integers, zero is valid, and the buffer lives for the call.
    let (rc, info) = unsafe {
        let mut info: SocketFdInfo = std::mem::zeroed();
        let rc = libc::proc_pidfdinfo(pid, fd, PROC_PIDFDSOCKETINFO, (&raw mut info).cast(), size);
        (rc, info)
    };
    if rc == size {
        Ok(info)
    } else if rc <= 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Err(std::io::Error::other("short Darwin socket record"))
    }
}

// macOS exposes SO_ACCEPTCONN in libproc even when getsockopt reports ENOPROTOOPT.
#[cfg(target_os = "macos")]
pub(crate) fn unix_listener(fd: std::os::fd::RawFd) -> std::io::Result<bool> {
    const SOCKINFO_UN: i32 = 3;
    let info = socket_info(std::process::id() as i32, fd)?.psi;
    Ok(info.soi_kind == SOCKINFO_UN
        && info.soi_family == libc::AF_UNIX
        && info.soi_type == libc::SOCK_STREAM
        && i32::from(info.soi_options) & libc::SO_ACCEPTCONN != 0)
}
