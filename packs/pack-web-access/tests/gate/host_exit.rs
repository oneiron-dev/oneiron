//! The plain read through the base host's own exit (need G26): a host whose network reaches stand-in web
//! servers fills `web.exit`. The pack and the Gate judge the host each hop names, and the base host every
//! address that host leads to, by the Owner's `web.destinations.floor`.
//!
//! A stand-in server plays a far side under that far side's own name. A [`Forbidden`] server listens on this
//! machine's own loopback, which the default floor holds, and sees a connection made to it with a request or
//! with none.

use crate::harness::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_web_access::forms::{FetchArgs, Page};
use pack_web_access::{RENDERER_PLAIN, declaration, keys, verbs, words};
use proofs_host::{Answer, Authority, Reached, Resolver, Route};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};

/// Distinct from the forbidden listener, even for a floor that judges only the IP, not the port.
const REDIRECT_SERVER: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);

/// A page whose text is long enough for the ladder to stop at the plain read (`web.fetch.min_text_bytes`).
const HERONS: &str = "<html><head><title>Herons</title></head><body><article><p>The grey heronry by the weir \
    is counted each spring by the people of the village, who walk up from the mill before the sun is over the \
    alders and write down every nest that holds a bird.</p><p>A second paragraph tells of the herons that fish \
    the shallows below the mill race in the early morning, standing still for a long time before they strike at \
    the water and carry what they catch back to the tall trees.</p></article></body></html>";

fn heron_page() -> Route {
    Route::new("GET", "/heron", |_| Answer::new(200, HERONS))
}

/// The far side answers `path` with a redirect to `location`, and with a cookie to bring back.
fn redirect(path: &str, location: &str) -> Route {
    let head = format!(
        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nSet-Cookie: session=of-the-first-hop\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n"
    );
    Route::new("GET", path, move |_| Answer::as_written(head.clone()))
}

/// A server nobody may reach, at an address the default floor holds.
struct Forbidden(TcpListener);

impl Forbidden {
    fn new() -> Forbidden {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a loopback port");
        listener.set_nonblocking(true).expect("it waits for nobody");
        Forbidden(listener)
    }

    fn address(&self) -> SocketAddr {
        self.0.local_addr().expect("the port the system picked")
    }

    /// The address of a page on this server, its host spelt as `host`.
    fn page_at(&self, host: &str) -> String {
        format!("http://{host}:{}/latest/meta-data/", self.address().port())
    }
}

/// The Owner's fetch of `address`, refused with `word`. The renderer, which is next in the ladder, holds a page
/// under that address: had it been handed the address, the fetch would have succeeded.
fn refused_fetch(vault: &mut Vault, pages: &Pages, address: &str, word: &Name) {
    page(
        pages,
        address,
        "The renderer's",
        "the page of a renderer that was asked",
        &[],
    );
    let refusal = refused(vault.owner_answer(
        verbs::FETCH,
        &FetchArgs {
            address: address.into(),
        },
        home(),
    ));
    assert_eq!(&refusal.word, word, "{address}: {refusal:?}");
}

#[test]
fn a_valueless_query_reaches_the_server_unchanged_directly_and_after_a_redirect() {
    let service = Service::start(vec![heron_page(), redirect("/first", "/heron?preview")]);
    let (mut vault, _) = vault_with_renderer_reaching("pages.example.com", &service);
    shorten_the_floor(&mut vault, "127.0.0.0/8");
    let mixed = "/heron?preview&empty=&lang=en&preview&tag=a+b%2fc";
    for path in ["/heron?preview", "/first", mixed] {
        let address = format!("https://pages.example.com{path}");
        let read: Page = vault.owner(verbs::FETCH, &FetchArgs { address }, home());
        assert_eq!(read.renderer, RENDERER_PLAIN);
    }
    let seen: Vec<_> = service.seen().into_iter().map(|hop| hop.path).collect();
    assert_eq!(seen, ["/heron?preview", "/first", "/heron?preview", mixed]);
}

/// Names that lead into the floor pass the pack's own rule, which sees no address: the base host refuses them by
/// the same word before it connects. So for a name with one address inside and one beside it, for the opener's own
/// server at a floor address, and for a redirect to such a name. The refusal is the floor's alone: once the Owner
/// takes the loopback off it, the same names are read, in the clear and over TLS, the certificate checked against
/// the name the address holds.
#[test]
fn a_name_that_leads_into_the_floor_is_refused_until_the_owner_shortens_it() {
    let (loopback, outside) = (
        IpAddr::from(Ipv4Addr::LOCALHOST),
        IpAddr::from([203, 0, 113, 9]),
    );
    let mapped = IpAddr::from(Ipv4Addr::LOCALHOST.to_ipv6_mapped());
    let clear = Service::start(vec![heron_page()]);
    let authority = Authority::new();
    let tls = Service::start_over_tls(
        vec![heron_page()],
        authority.certificate_for("inside.example.com"),
    );
    let in_the_clear = |host: &str| format!("http://{host}:{}/heron", clear.address().port());
    let over_tls = |host: &str| format!("https://{host}:{}/heron", tls.address().port());
    let far = Service::start_on(
        REDIRECT_SERVER,
        vec![redirect("/on", &in_the_clear("inside.example.com"))],
    );
    let own = Reached {
        address: clear.address().into(),
        look_up: None,
        over_tls: false,
        leaves_in_the_clear_beyond_this_machine: false,
    };
    let (mut vault, pages) = vault_with_renderer_on(|build| {
        let mut build = build.reaching("pages.example.com", &far);
        let names = [
            ("inside.example.com", vec![loopback]),
            ("mapped.example.com", vec![mapped]),
            ("both.example.com", vec![outside, loopback]),
            ("another.example.com", vec![loopback]),
        ];
        build.network.resolver = Resolver::Fixed(names.map(|(name, at)| (name.into(), at)).into());
        build.network.leads_to.insert("own.example.com".into(), own);
        build.network.more_trusted_roots.push(authority.root());
        build
    });
    permit_redirect_server(&mut vault);
    let refused_first = [
        in_the_clear("inside.example.com"),
        in_the_clear("mapped.example.com"),
        in_the_clear("both.example.com"),
        over_tls("inside.example.com"),
        "http://own.example.com/heron".to_string(),
        "https://pages.example.com/on".to_string(),
    ];
    for address in &refused_first {
        refused_fetch(&mut vault, &pages, address, &words::DESTINATION_REFUSED);
    }
    assert_eq!(far.seen().len(), 1, "the redirect was actually followed");
    assert!(
        clear.seen().is_empty() && tls.seen().is_empty(),
        "nothing reached a server inside the floor"
    );
    assert_eq!(
        tls.heard_without_a_session(),
        Vec::<Vec<u8>>::new(),
        "and no handshake was begun"
    );

    shorten_the_floor(&mut vault, "127.0.0.0/8");
    // Without the two names one of whose addresses a machine may have no way to.
    for address in [0, 3, 4, 5].map(|n| refused_first[n].clone()) {
        let page: Page = vault.owner(verbs::FETCH, &FetchArgs { address }, home());
        assert_eq!(
            (page.renderer, page.title.as_str()),
            (RENDERER_PLAIN, "Herons")
        );
    }
    assert_eq!((clear.seen().len(), tls.seen().len()), (3, 1));
    // The certificate is not for this name: no request leaves, and it is no matter of the floor.
    let address = over_tls("another.example.com");
    let refusal = refused(vault.owner_answer(verbs::FETCH, &FetchArgs { address }, home()));
    assert_eq!(
        (refusal.word, tls.seen().len()),
        (words::NO_RENDERER_SUCCEEDED, 1)
    );
}

/// Permit the redirect source at 127.0.0.2 while keeping the destination at 127.0.0.1 forbidden.
fn permit_redirect_server(vault: &mut Vault) {
    change_floor(vault, "127.0.0.0/8", Some("127.0.0.1"));
}

/// The Owner takes `entry` off the default floor. The key is risky: the change may wait for his confirm.
fn shorten_the_floor(vault: &mut Vault, entry: &str) {
    change_floor(vault, entry, None);
}

fn change_floor(vault: &mut Vault, entry: &str, replacement: Option<&str>) {
    let floor = declaration()
        .keys
        .into_iter()
        .find(|key| key.name == keys::DESTINATIONS_FLOOR);
    let entries = floor
        .and_then(|key| key.default.as_list().map(<[Value]>::to_vec))
        .expect("a list");
    let mut kept: Vec<Value> = entries
        .iter()
        .filter(|held| held.as_text() != Some(entry))
        .cloned()
        .collect();
    assert_eq!(
        kept.len() + 1,
        entries.len(),
        "the default floor holds {entry}"
    );
    if let Some(replacement) = replacement {
        kept.push(Value::Text(replacement.into()));
    }
    if let core_gate::types::CallAnswer::Held { .. } =
        vault.set(None, keys::DESTINATIONS_FLOOR, Value::List(kept))
    {
        drop(vault.confirm_the_one_open_ask());
    }
}

/// A plain read carries no secret, on any hop: with a login in custody that is bound to this very host and to
/// `web.fetch`, each request holds the headers the host writes itself and nothing else: no login, no cookie the
/// hop before it set, no word of where it came from, no body. An address that holds the kept value is refused by
/// the Gate and reaches nobody.
#[test]
fn a_plain_read_carries_no_secret_on_any_hop() {
    use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_secret::broker::{Binding, Destination, Placement};
    const KEY: &str = "stand-in-key-0002-for-a-web-server";
    let service = Service::start(vec![redirect("/first", "/heron"), heron_page()]);
    let (mut vault, pages) = vault_with_renderer_reaching("pages.example.com", &service);
    shorten_the_floor(&mut vault, "127.0.0.0/8");
    let binding = Binding {
        account: Id::of(Purpose::new("web.gate_test"), &[b"an account"]),
        destination: Destination {
            host: "pages.example.com".into(),
            subdomains: true,
        },
        purpose: verbs::FETCH,
    };
    let kept = PutArgs {
        bindings: vec![binding],
        placement: Placement::BearerHeader,
        paid: false,
        value: KEY.as_bytes().to_vec(),
    };
    let _: PutDone = vault.owner(Name::new("secret.put"), &kept, core_vault::log::log_place());
    let first = FetchArgs {
        address: "https://pages.example.com/first".into(),
    };
    let read: Page = vault.owner(verbs::FETCH, &first, home());
    assert_eq!(
        (read.renderer, read.title.as_str()),
        (RENDERER_PLAIN, "Herons")
    );
    let seen = service.seen();
    assert_eq!(seen.len(), 2);
    for hop in &seen {
        let mut names: Vec<String> = hop
            .headers
            .iter()
            .map(|(name, _)| name.to_ascii_lowercase())
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["connection", "content-length", "host", "idempotency-key"],
            "{hop:?}"
        );
        assert!(
            hop.body.is_empty() && !format!("{hop:?}").contains(KEY),
            "{hop:?}"
        );
    }
    let told = format!("https://pages.example.com/heron?key={KEY}");
    refused_fetch(
        &mut vault,
        &pages,
        &told,
        &core_gate::effect::words::REQUEST_CARRIES_LOGIN,
    );
    assert_eq!(
        service.seen().len(),
        2,
        "the address that holds the kept value reached nobody"
    );
}
