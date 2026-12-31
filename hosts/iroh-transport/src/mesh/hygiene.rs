//! Limits on peer-supplied dial candidates and on the wait between attempts.
use core_base::fingerprint::{Id, Purpose};
use core_machine::MachineId;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

/// Probe at most this many distinct direct paths, even in a larger valid ticket.
pub const MAX_PEER_DIRECT_ADDRS: usize = 16;

fn is_admissible_direct_addr(addr: SocketAddr) -> bool {
    if addr.port() == 0 {
        return false;
    }
    // Apply the same rules to IPv4-mapped IPv6, without rewriting an accepted address.
    match addr.ip().to_canonical() {
        IpAddr::V4(ip) => matches!(ip.octets()[0], 1..=223) && !ip.is_link_local(),
        IpAddr::V6(ip) => !ip.is_unspecified() && !ip.is_multicast() && !ip.is_unicast_link_local(),
    }
}

pub(crate) fn sanitize_direct_addrs(
    addrs: impl IntoIterator<Item = SocketAddr>,
) -> Vec<SocketAddr> {
    let mut direct = Vec::new();
    for addr in addrs {
        if is_admissible_direct_addr(addr) && !direct.contains(&addr) {
            direct.push(addr);
            if direct.len() == MAX_PEER_DIRECT_ADDRS {
                break;
            }
        }
    }
    direct
}

/// Spread retries over the available quarter-window, never past the maximum.
pub(super) fn jittered_redial_delay(
    base: Duration,
    me: MachineId,
    peer: MachineId,
    attempt: u32,
    max: Duration,
) -> Duration {
    const REDIAL: Purpose = Purpose::new("iroh.redial-jitter");
    let base = base.min(max);
    let window = (base / 4).min(max - base);
    if window.is_zero() {
        return base;
    }
    let id = Id::of(
        REDIAL,
        &[
            &me.0.to_stored(),
            &peer.0.to_stored(),
            &attempt.to_le_bytes(),
        ],
    );
    let sample = u64::from_le_bytes(*id.as_bytes().first_chunk().unwrap());
    let nanos = u128::from(sample) % (window.as_nanos() + 1);
    base + Duration::from_nanos(nanos as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unroutable_and_mapped_bogons_are_not_dial_candidates() {
        let rejected = [
            "127.0.0.1:0",
            "0.0.0.0:1",
            "0.1.2.3:1",
            "169.254.1.2:1",
            "224.0.0.1:1",
            "239.255.255.255:1",
            "240.0.0.1:1",
            "255.255.255.255:1",
            "[::]:1",
            "[fe80::1]:1",
            "[febf::1]:1",
            "[ff02::1]:1",
            "[::ffff:0.1.2.3]:1",
            "[::ffff:169.254.1.2]:1",
            "[::ffff:224.0.0.1]:1",
            "[::ffff:255.255.255.255]:1",
        ];
        assert!(sanitize_direct_addrs(rejected.map(|s| s.parse().unwrap())).is_empty());
    }

    #[test]
    fn unicast_lan_tailnet_and_loopback_keep_their_ticket_order() {
        use std::net::{Ipv4Addr, Ipv6Addr};

        let tailnet = Ipv4Addr::new(100, 64, 0, 1);
        let valid = [
            SocketAddr::from(([8, 8, 8, 8], 1)),
            "[2606:4700:4700::1111]:2".parse().unwrap(),
            SocketAddr::from(([192, 168, 1, 1], 3)),
            SocketAddr::from(([10, 0, 0, 1], 4)),
            SocketAddr::from(([172, 16, 0, 1], 5)),
            SocketAddr::from((tailnet, 6)),
            SocketAddr::from((Ipv4Addr::LOCALHOST, 7)),
            SocketAddr::from((Ipv6Addr::LOCALHOST, 8)),
            SocketAddr::from((tailnet.to_ipv6_mapped(), 9)),
        ];
        assert_eq!(sanitize_direct_addrs(valid), valid);
    }

    #[test]
    fn only_distinct_admissible_candidates_consume_the_probe_budget() {
        let first = SocketAddr::from(([127, 0, 0, 1], 99));
        let rest = (1..=32).map(|port| SocketAddr::from(([127, 0, 0, 1], port)));
        let prefix = [first, "224.0.0.1:1".parse().unwrap(), first];
        let direct = sanitize_direct_addrs(prefix.into_iter().chain(rest));
        assert_eq!(direct.len(), MAX_PEER_DIRECT_ADDRS);
        assert_eq!(direct[0], first);
        assert_eq!(direct.last().unwrap().port(), 15);
    }

    #[test]
    fn scheduled_retries_stay_spread_on_wake_and_after_a_long_outage() {
        use crate::mesh::{REDIAL_FIRST, REDIAL_LONGEST, Redial};

        let now = tokio::time::Instant::now();
        let me = MachineId::of(&[b"local"]);
        let a = MachineId::of(&[b"a"]);
        let b = MachineId::of(&[b"b"]);
        let wait = |peer, attempt| Redial::new(me, peer, attempt, now).at - now;
        assert_ne!(wait(a, 0), wait(b, 0));
        assert_ne!(wait(a, u32::MAX), wait(b, u32::MAX));
        for peer in [a, b] {
            assert!(wait(peer, 0) <= REDIAL_FIRST / 4);
            let late = wait(peer, u32::MAX);
            assert!((Duration::from_secs(24)..=REDIAL_LONGEST).contains(&late));
        }
    }

    #[test]
    fn redial_jitter_is_bounded_repeatable_and_spreads_peers_and_attempts() {
        let me = MachineId::of(&[b"local"]);
        let peer = MachineId::of(&[b"peer"]);
        let other = MachineId::of(&[b"other"]);
        let base = Duration::from_millis(250);
        let max = Duration::from_secs(30);
        let delay = |to, n| jittered_redial_delay(base, me, to, n, max);
        assert_ne!(delay(peer, 1), delay(other, 1));
        assert_ne!(delay(peer, 1), delay(peer, 2));
        assert_ne!(
            delay(peer, 1),
            jittered_redial_delay(base, other, peer, 1, max)
        );
        for base in [base, Duration::from_secs(29), max] {
            for attempt in 0..64 {
                let wait = jittered_redial_delay(base, me, peer, attempt, max);
                assert_eq!(wait, jittered_redial_delay(base, me, peer, attempt, max));
                assert!((base..=(base + base / 4).min(max)).contains(&wait));
            }
        }
    }
}
