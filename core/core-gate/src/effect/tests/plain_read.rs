use super::*;
use crate::effect::plain_read::PlainRead;
use core_decls::secret::{RequestClass, RequestShape};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::PortCall;
use std::sync::atomic::{AtomicUsize, Ordering};

const PAGES: Name = Name::new("pages");
const READ: Name = Name::new("pages.read");
const EXIT: Name = Name::new("pages.exit");
const FLOOR: Name = Name::new("pages.floor");

fn gate_of_pages() -> (Gate, Arc<Exit>) {
    let mut pages = Declaration::new(PAGES, Version::new(1, 0, 0));
    pages.body = BodyForm::Compiled;
    let form = Name::new("pages.page");
    pages.verbs = vec![VerbDecl::read(READ, form.clone(), form.clone())];
    pages.ports_offered = vec![PortDecl::new(EXIT, form.clone(), form)];
    let blocked = [
        "127.0.0.0/8",
        "::1",
        "localhost",
        "10.0.0.0/8",
        "169.254.0.0/16",
    ];
    let held = Value::List(blocked.into_iter().map(|s| Value::Text(s.into())).collect());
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
    pages.requests.shapes = vec![paid, RequestShape::a_plain_read_of_any_host_under(&FLOOR)];
    let mut g = gate_with(None, true);
    g.tables = Arc::new(tables_for(pages));
    let exit = Arc::new(Exit::default());
    g.ports.outside.insert(EXIT, exit.clone());
    (g, exit)
}

#[derive(Default)]
struct Exit {
    sent: AtomicUsize,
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
        read.outside_the_floor(vec!["203.0.113.9:443".parse().unwrap()])?;
        WireRequest::read(request).expect("a wire request");
        self.sent.fetch_add(1, Ordering::Relaxed);
        Ok(SendOutcome::Sent {
            answer: framed(FAKE_KEY.as_bytes()),
        })
    }
}

fn get(host: &str, path: &str) -> RequestFrame {
    RequestFrame {
        host: host.into(),
        method: "GET".into(),
        path: path.into(),
        ..RequestFrame::default()
    }
}

fn read_page(g: &mut Gate, asked: &RequestFrame) -> Result<Vec<u8>, Refusal> {
    let act = header("a read", READ, Origin::Host);
    let call = PortCall::new(EXIT, Name::new("pages.exit.page"));
    read_outside(g, &act, None, &call, 0, &asked.encode(), false, times(100))
}

fn refused_at_the_door(g: &mut Gate, exit: &Exit, asked: &RequestFrame, word: Name) {
    let refusal = read_page(g, asked).expect_err("it does not leave");
    assert_eq!(refusal.word, word, "{asked:?}: {refusal:?}");
    assert_eq!(exit.sent.load(Ordering::Relaxed), 0, "{asked:?}");
    let left = g.store.snapshot().scan(&crate::kinds::TABLE_READ_LEFT, &[]);
    assert!(left.is_empty(), "no leaving is recorded: {asked:?}");
}

#[test]
fn a_destination_the_floor_holds_or_cannot_judge_is_refused_at_the_door() {
    let (mut g, exit) = gate_of_pages();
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

#[test]
fn a_row_that_names_a_host_is_never_read_past() {
    let (mut g, exit) = gate_of_pages();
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
    read_page(&mut g, &get("search.example", "/about")).expect("no row covers it");
    assert_eq!(exit.sent.load(Ordering::Relaxed), 1);
}

// Loss: a private row leaves in the body or a header of a GET under the any-host floor, with no admission for it.
#[test]
fn a_request_with_a_body_or_its_own_header_is_no_plain_read() {
    let (mut g, exit) = gate_of_pages();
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
