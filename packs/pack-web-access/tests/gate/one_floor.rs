//! One floor, read by two rules: the pack's judges the address a hop names (`address::in_floor`), the Gate's
//! judges that host again and every address it leads to (`core_gate::effect::plain_read::Floor`). What one of
//! them held and the other did not would be a way into the floor.

use core_gate::effect::plain_read::Floor;
use core_pack_api::decls::setting::Value;
use pack_web_access::address::in_floor;
use pack_web_access::{declaration, keys};
use proptest::prelude::*;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::Url;

fn floor(entries: Vec<Value>) -> Option<Floor> {
    Floor::read(&keys::DESTINATIONS_FLOOR, &Value::List(entries)).ok()
}

/// The page a hop names at `host`: an address (an IPv6 one in its brackets), or a name.
fn page_at(host: &str) -> Url {
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    Url::parse(&format!("http://{host}/")).expect("a web address")
}

/// The IPv6 address NAT64 carries `v4` in.
fn nat64(v4: Ipv4Addr) -> Ipv6Addr {
    Ipv6Addr::from((0x0064_ff9b_u128 << 96) | u128::from(u32::from(v4)))
}

/// An address of either kind, one that carries an IPv4 address among them.
fn address() -> impl Strategy<Value = IpAddr> {
    prop_oneof![
        any::<Ipv4Addr>().prop_map(IpAddr::V4),
        any::<Ipv6Addr>().prop_map(IpAddr::V6),
        any::<Ipv4Addr>().prop_map(|v4| IpAddr::V6(v4.to_ipv6_mapped())),
        any::<Ipv4Addr>().prop_map(|v4| IpAddr::V6(nat64(v4))),
    ]
}

/// `near` with some of its bits after the first `kept` turned: an address on either side of a network's edge.
fn beside(near: IpAddr, turned: u128, kept: u32) -> IpAddr {
    let turned = turned.checked_shr(kept).unwrap_or(0);
    match near {
        IpAddr::V4(v4) => IpAddr::V4((u32::from(v4) ^ (turned >> 96) as u32).into()),
        IpAddr::V6(v6) => IpAddr::V6((u128::from(v6) ^ turned).into()),
    }
}

/// `address`, carried in an IPv6 address when it is an IPv4 one.
fn carried(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V4(v4) => IpAddr::V6(v4.to_ipv6_mapped()),
        IpAddr::V6(_) => address,
    }
}

/// What the default floor is there to hold, in the standard library's words: this machine, its loopback, the
/// private networks and the link-local addresses, a cloud's metadata; an IPv4 address in whatever carries it.
fn is_inside(address: IpAddr) -> bool {
    let v6 = match address {
        IpAddr::V4(v4) => {
            let metadata = v4 == Ipv4Addr::new(100, 100, 100, 200);
            let this_machine = v4.octets()[0] == 0 || v4.is_loopback();
            return this_machine || v4.is_private() || v4.is_link_local() || metadata;
        }
        IpAddr::V6(v6) => v6,
    };
    let last = Ipv4Addr::from(u128::from(v6) as u32);
    match v6.to_ipv4_mapped().or((nat64(last) == v6).then_some(last)) {
        Some(v4) => is_inside(v4.into()),
        None => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

/// The addresses and the first addresses of the networks of the default floor.
fn default_networks() -> Vec<IpAddr> {
    let entries = default_floor();
    let texts = entries.iter().filter_map(Value::as_text);
    texts
        .filter_map(|text| text.split('/').next().and_then(|first| first.parse().ok()))
        .collect()
}

fn default_floor() -> Vec<Value> {
    let key = declaration()
        .keys
        .into_iter()
        .find(|key| key.name == keys::DESTINATIONS_FLOOR);
    key.and_then(|key| key.default.as_list().map(<[Value]>::to_vec))
        .expect("a list")
}

proptest! {
    /// For every address and every network the two rules agree. A network of more bits than its address has is
    /// no network: the pack's rule holds nothing by it, and the Gate lets nothing leave under it.
    #[test]
    fn the_pack_and_the_gate_judge_an_address_alike(
        net in address(),
        turned in any::<u128>(),
        kept in 0u32..=128,
        bits in 0u32..=128,
    ) {
        let asked = beside(net, turned, kept);
        let entry = format!("{net}/{bits}");
        let floor = floor(vec![Value::Text(entry.clone())]);
        for asked in [asked, carried(asked)] {
            let page = page_at(&asked.to_string());
            let by_the_pack = in_floor(&page, std::slice::from_ref(&entry));
            let by_the_gate = floor.as_ref().is_some_and(|floor| floor.holds_address(asked));
            prop_assert_eq!(by_the_gate, by_the_pack, "{} under {}", asked, entry);
        }
    }

    /// The Gate reads the floor the pack declares, and holds by it every address it is there to hold and no other.
    #[test]
    fn the_gate_holds_by_the_default_floor_what_the_standard_library_calls_inside(
        near in prop::sample::select(default_networks()),
        far in address(),
        turned in any::<u128>(),
        kept in 0u32..=128,
    ) {
        let floor = floor(default_floor()).expect("the default floor reads");
        for asked in [near, beside(near, turned, kept), far] {
            prop_assert_eq!(floor.holds_address(asked), is_inside(asked), "{}", asked);
            prop_assert_eq!(floor.holds(&asked.to_string()), is_inside(asked), "{}", asked);
        }
    }
}

/// The two rules agree on names: a name of the floor holds itself and every name under it, in any case and with
/// its last dot, and no name that only ends in the same letters.
#[test]
fn the_pack_and_the_gate_judge_a_name_alike() {
    let default = default_floor();
    let texts: Vec<String> = default
        .iter()
        .filter_map(Value::as_text)
        .map(str::to_string)
        .collect();
    let floor = floor(default.clone()).expect("the default floor reads");
    let cases = [
        ("localhost", true),
        ("LOCALHOST.", true),
        ("deep.under.localhost", true),
        ("metadata.google.internal", true),
        ("notlocalhost", false),
        ("localhost.example.com", false),
        ("google.internal", false),
        ("pages.example.com", false),
    ];
    for (name, held) in cases {
        assert_eq!(
            (floor.holds(name), in_floor(&page_at(name), &texts)),
            (held, held),
            "{name}"
        );
    }
}
