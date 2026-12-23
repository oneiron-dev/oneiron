//! A plain read of any host at the Gate's read door (need G26): what leaves under the row that names no
//! host, what never does, and the floor judged at the door and at the port.

use super::*;
use crate::effect::plain_read::PlainRead;
use core_decls::secret::{RequestClass, RequestShape};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::PortCall;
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

// Loss: a private row leaves in the body or a header of a GET under the any-host floor, with no admission for it.
#[test]
fn a_request_with_a_body_or_its_own_header_is_no_plain_read() {
    let (mut g, exit) = gate_of_pages(any_host(), OUTSIDE);
    let bare = get("news.example", "/a");
    let cases = [
        RequestFrame {
            headers: vec![("cookie".into(), "a=b".into())],
            ..bare.clone()
        },
        RequestFrame {
            body: b"a private row".to_vec(),
            ..bare
        },
    ];
    for asked in cases {
        refused_at_the_door(&mut g, &exit, &asked, words::READ_NOT_A_READ);
    }
}
