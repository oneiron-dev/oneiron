//! A plain read of any host at the Gate's read door (need G26): what leaves under the row that names no
//! host, what never does, and the floor judged at the door and at the port.

use super::*;
use crate::effect::plain_read::{Floor, PlainRead};
use core_decls::secret::{Destination as LoginDestination, RequestClass, RequestShape};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::{FarAnswer, LookUpFrame, PortCall};
use std::net::SocketAddr;

const PAGES: Name = Name::new("pages");
const READ: Name = Name::new("pages.read");
const EXIT: Name = Name::new("pages.exit");
const FLOOR: Name = Name::new("pages.floor");

fn list(entries: &[&str]) -> Value {
    Value::List(
        entries
            .iter()
            .map(|entry| Value::Text((*entry).into()))
            .collect(),
    )
}

/// Tables with the pack `pages`: a paid `GET` at a host it names, and `row`, its row of any host.
fn tables_of_pages(row: RequestShape) -> Tables {
    let mut core = Declaration::new(core_pack::CORE, Version::new(0, 0, 1));
    core.body = BodyForm::Compiled;
    core.kinds = crate::kinds::kinds();
    core.keys = vec![crate::tables::keep_what_was_sent_key()];
    let mut pages = Declaration::new(PAGES, Version::new(1, 0, 0));
    pages.body = BodyForm::Compiled;
    let form = Name::new("pages.page");
    pages.verbs = vec![VerbDecl::read(READ, form.clone(), form.clone())];
    pages.ports_offered = vec![PortDecl::new(EXIT, form.clone(), form)];
    let held = list(&[
        "127.0.0.0/8",
        "::1",
        "localhost",
        "10.0.0.0/8",
        "169.254.0.0/16",
    ]);
    pages.keys = vec![KeyDecl::new(
        FLOOR,
        held.clone(),
        held,
        CompareRule::SupersetIsStricter,
    )];
    let paid = RequestShape {
        host: "search.example".into(),
        method: "GET".into(),
        path: "/paid".into(),
        class: RequestClass::Pay,
    };
    pages.requests.shapes = vec![paid, row];
    core_pack::put_together(&core, &[pages]).expect("the tables of the pack put together")
}

/// A port that sends plain reads: it keeps each with its wire request, once the read's floor let
/// the one address through that every name leads to here.
struct Exit {
    leads_to: SocketAddr,
    sent: Mutex<Vec<(PlainRead, WireRequest)>>,
}

impl OutsidePort for Exit {
    fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
        panic!("a plain read of any host is sent as one, never as another send")
    }
    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        panic!("a read outside has no look-up")
    }
    fn send_plain_read(
        &self,
        _act: Id,
        request: &[u8],
        read: &PlainRead,
    ) -> Result<SendOutcome, Refusal> {
        read.outside_the_floor(vec![self.leads_to])?;
        let wire = WireRequest::read(request).expect("a wire request");
        self.sent
            .lock()
            .expect("the port's lock")
            .push((read.clone(), wire));
        Ok(SendOutcome::Sent {
            answer: framed(FAKE_KEY.as_bytes()),
        })
    }
}

/// A Gate with the pack in force, and its port, whose every name leads to `leads_to`.
fn gate_of_pages(row: RequestShape, leads_to: &str) -> (Gate, Arc<Exit>) {
    let mut g = gate_with(None, true);
    g.tables = Arc::new(tables_of_pages(row));
    let leads_to = leads_to.parse().expect("a socket address");
    let exit = Arc::new(Exit {
        leads_to,
        sent: Mutex::default(),
    });
    g.ports.outside.insert(EXIT, exit.clone());
    (g, exit)
}

fn any_host() -> RequestShape {
    RequestShape::a_plain_read_of_any_host_under(&FLOOR)
}

const OUTSIDE: &str = "203.0.113.9:443";

fn get(host: &str, path: &str) -> RequestFrame {
    let (host, method, path) = (host.into(), "GET".into(), path.into());
    RequestFrame {
        host,
        method,
        path,
        ..RequestFrame::default()
    }
}

fn read_page(g: &mut Gate, call: PortCall, asked: &RequestFrame) -> Result<Vec<u8>, Refusal> {
    let act = header("a read", READ, Origin::Host);
    read_outside(g, &act, None, &call, 0, &asked.encode(), false, times(100))
}

fn exit_call() -> PortCall {
    PortCall::new(EXIT, Name::new("pages.exit.page"))
}

/// Refused with `word`: nothing was handed to the port, and no leaving is recorded.
fn refused_at_the_door(g: &mut Gate, exit: &Exit, asked: &RequestFrame, word: Name) {
    let refusal = read_page(g, exit_call(), asked).expect_err("it does not leave");
    assert_eq!(refusal.word, word, "{asked:?}: {refusal:?}");
    assert!(
        exit.sent.lock().expect("the port's lock").is_empty(),
        "{asked:?}"
    );
    let left = g.store.snapshot().scan(&crate::kinds::TABLE_READ_LEFT, &[]);
    assert!(left.is_empty(), "no leaving is recorded: {asked:?}");
}

/// A bare `GET` to a host no row names leaves as a plain read: the port is handed the host, the port
/// its address names or its scheme's own, and a wire request with no login, no header and no body.
/// Its leaving is recorded, and its answer comes back with a value the keystore knows masked.
#[test]
fn a_bare_get_to_a_host_no_row_names_leaves_as_a_plain_read() {
    let (mut g, exit) = gate_of_pages(any_host(), OUTSIDE);
    kept_secret(&mut g);
    let cases = [
        (exit_call(), "News.Example.", "news.example", 443),
        (exit_call(), "news.example:8443", "news.example", 8443),
        (
            exit_call().in_the_clear(),
            "news.example",
            "news.example",
            80,
        ),
        (exit_call(), "[2001:db8::7]:8443", "2001:db8::7", 8443),
    ];
    for (call, asked, host, port) in cases {
        let clear = call.in_the_clear;
        let answer = read_page(&mut g, call, &get(asked, "/caf%C3%A9/")).expect("it leaves");
        let far = FarAnswer::read(&answer).expect("the contract's form");
        assert!(
            !contains(&far.body, FAKE_KEY.as_bytes()),
            "a kept value is masked"
        );
        let (read, wire) = exit
            .sent
            .lock()
            .expect("the port's lock")
            .pop()
            .expect("sent");
        assert_eq!(
            (read.host(), read.port(), read.in_the_clear()),
            (host, port, clear)
        );
        assert_eq!(
            (wire.destination.as_str(), wire.path.as_str()),
            (asked, "/caf%C3%A9/")
        );
        assert!(wire.header.is_none() && wire.headers.is_empty() && wire.payload.is_empty());
    }
    let left = g.store.snapshot().scan(&crate::kinds::TABLE_READ_LEFT, &[]);
    assert_eq!(left.len(), 1, "one record says that the act's read left");
}

/// The row of any host covers a bare `GET` alone. Another method, a kept login, a header of its own,
/// a body or a look-up is no plain read: nothing leaves, whatever the host.
#[test]
fn a_request_that_could_carry_a_secret_or_change_the_far_side_is_no_plain_read() {
    let (mut g, exit) = gate_of_pages(any_host(), OUTSIDE);
    let login = LoginUse {
        login: id("a kept login"),
        account: id("account"),
        destination: LoginDestination {
            host: "news.example".into(),
            subdomains: false,
        },
    };
    let bare = get("news.example", "/a");
    let cases = [
        RequestFrame {
            method: "POST".into(),
            ..bare.clone()
        },
        RequestFrame {
            method: "HEAD".into(),
            ..bare.clone()
        },
        RequestFrame {
            method: "get".into(),
            ..bare.clone()
        },
        RequestFrame {
            login: Some(login),
            ..bare.clone()
        },
        RequestFrame {
            headers: vec![("cookie".into(), "a=b".into())],
            ..bare.clone()
        },
        RequestFrame {
            body: b"a private row".to_vec(),
            ..bare.clone()
        },
        RequestFrame {
            look_up: Some(LookUpFrame::default()),
            ..bare
        },
    ];
    for asked in cases {
        refused_at_the_door(&mut g, &exit, &asked, words::READ_NOT_A_READ);
    }
}

/// A host the floor holds is refused at the door by the floor's word, however it is spelt, and so is a
/// destination no floor can judge. The port is not asked.
#[test]
fn a_destination_the_floor_holds_or_cannot_judge_is_refused_at_the_door() {
    let (mut g, exit) = gate_of_pages(any_host(), OUTSIDE);
    let held = [
        "127.0.0.1",
        "127.8.9.10:8080",
        "[::1]",
        "[::ffff:127.0.0.1]:80",
        "[::ffff:7f00:1]",
        "[64:ff9b::a00:1]",
        "169.254.169.254",
        "10.255.0.1:443",
        "localhost",
        "LOCALHOST.:80",
        "deep.under.localhost",
    ];
    // Spellings a resolver may read as an address, and texts that are no host.
    let unjudged = [
        "127.1",
        "2130706433",
        "0x7f000001",
        "0177.0.0.0x1:80",
        "ada@127.0.0.1",
        "127.0.0.1 ",
        "[fe80::1%251]",
        "[::1",
        "news.example:",
        "news.example:+80",
        "news.example:99999",
        "news..example",
        "",
    ];
    for host in held.into_iter().chain(unjudged) {
        refused_at_the_door(&mut g, &exit, &get(host, "/"), words::DESTINATION_REFUSED);
    }
}

/// The port judges the addresses a name leads to by the same floor: one the floor holds refuses the
/// read with the floor's word, though its name passed the door, and the refusal names no address.
#[test]
fn a_name_that_leads_into_the_floor_is_refused_at_the_port_by_the_same_word() {
    for inside in [
        "127.0.0.1:443",
        "[::ffff:10.0.0.1]:443",
        "169.254.169.254:80",
    ] {
        let (mut g, exit) = gate_of_pages(any_host(), inside);
        let refusal = read_page(&mut g, exit_call(), &get("news.example", "/")).expect_err(inside);
        assert_eq!(refusal.word, words::DESTINATION_REFUSED, "{refusal:?}");
        assert!(!refusal.to_string().contains("10.0.0.1"), "{refusal}");
        assert!(exit.sent.lock().expect("the port's lock").is_empty());
    }
    // One address inside refuses the read whole, whatever stands beside it.
    let (mut g, exit) = gate_of_pages(any_host(), OUTSIDE);
    read_page(&mut g, exit_call(), &get("news.example", "/")).expect("it leaves");
    let (read, _) = exit
        .sent
        .lock()
        .expect("the port's lock")
        .pop()
        .expect("sent");
    let address = |text: &str| text.parse::<SocketAddr>().expect("a socket address");
    let beside = vec![address(OUTSIDE), address("127.0.0.1:443")];
    let refusal = read
        .outside_the_floor(beside)
        .expect_err("one of the two is inside");
    assert_eq!(refusal.word, words::DESTINATION_REFUSED);
    let outside = vec![address(OUTSIDE), address("[2001:db8::7]:443")];
    assert_eq!(read.outside_the_floor(outside.clone()).ok(), Some(outside));
}

/// A row that names a host sorts a request first: its paid `GET` is no plain read, in that spelling or
/// in another. A path no row of that host covers is one.
#[test]
fn a_row_that_names_a_host_is_never_read_past() {
    let (mut g, exit) = gate_of_pages(any_host(), OUTSIDE);
    let paid = [
        ("search.example", "/paid"),
        ("SEARCH.example", "/paid"),
        ("search.example.", "/paid"),
        ("search.example:443", "/paid"),
        ("search.example", "/paid/"),
        ("search.example", "/%70aid"),
        ("search.example", "/a/../paid"),
    ];
    for (host, path) in paid {
        refused_at_the_door(&mut g, &exit, &get(host, path), words::READ_NOT_A_READ);
    }
    read_page(&mut g, exit_call(), &get("search.example", "/about")).expect("no row covers it");
}

/// The row lends its hosts to nothing but the read door: an effect outside and a look-up to a host no
/// other row names are refused as without it.
#[test]
fn no_effect_and_no_look_up_leaves_under_the_row_of_any_host() {
    let (g, _) = gate_of_pages(any_host(), OUTSIDE);
    let asked = get("news.example", "/a");
    let effect = declared(&g.tables, &g.store.snapshot(), &READ, &asked).expect_err("no effect");
    assert_eq!(effect.word, words::REQUEST_NOT_DECLARED);
    let look_up = broker::sorted_as_a_read(&g, &READ, &asked.encode()).expect_err("no look-up");
    assert_eq!(look_up.word, words::READ_NOT_A_READ);
}

/// The row stands on its floor. One whose Setting is not the pack's own, or whose shape is not the
/// row's one shape, covers nothing; a floor with an entry that does not read lets nothing leave.
#[test]
fn a_row_of_any_host_without_a_floor_that_reads_covers_nothing() {
    let no_rows = [
        RequestShape::a_plain_read_of_any_host_under(&Name::new("mail.floor")),
        RequestShape::a_plain_read_of_any_host_under(&Name::new("pagesx.floor")),
        RequestShape {
            path: "/*".into(),
            ..any_host()
        },
    ];
    for row in no_rows {
        let (mut g, exit) = gate_of_pages(row, OUTSIDE);
        refused_at_the_door(
            &mut g,
            &exit,
            &get("news.example", "/"),
            words::READ_NOT_A_READ,
        );
    }
    let no_key = RequestShape::a_plain_read_of_any_host_under(&Name::new("pages.no_such_key"));
    let (mut g, exit) = gate_of_pages(no_key, OUTSIDE);
    refused_at_the_door(
        &mut g,
        &exit,
        &get("news.example", "/"),
        words::DESTINATION_REFUSED,
    );
    let unread = [
        "10.0.0.0/33",
        "10.0.0.0\\8",
        "127.1",
        "*.internal",
        "",
        "::1/129",
        "a/8",
    ];
    for entry in unread {
        let refusal = Floor::read(&FLOOR, &list(&["localhost", entry])).expect_err(entry);
        assert_eq!(refusal.word, words::DESTINATION_REFUSED, "{refusal:?}");
    }
    assert!(
        Floor::read(&FLOOR, &Value::Text("localhost".into())).is_err(),
        "it is no list"
    );
    assert!(
        Floor::read(&FLOOR, &Value::List(vec![Value::Int(10)])).is_err(),
        "nor a text"
    );
}

/// A port that does not fill the plain read is closed to it: it is refused, and not sent another way.
#[test]
fn a_port_that_sends_no_plain_read_sends_it_in_no_other_way() {
    let (mut g, _) = gate_of_pages(any_host(), OUTSIDE);
    let script = Script::new();
    g.ports
        .outside
        .insert(EXIT, Arc::new(ScriptedPort(script.clone())));
    let refusal = read_page(&mut g, exit_call(), &get("news.example", "/")).expect_err("closed");
    assert_eq!(refusal.word, crate::words::NOT_AVAILABLE_HERE);
    assert_eq!(script.sends(), 0);
}
