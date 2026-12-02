//! The plain read through the base host's own exit: a host whose network reaches a stand-in web server fills
//! `web.exit`, and the Gate judges the request before it leaves.

use crate::harness::*;
use pack_web_access::forms::FetchArgs;
use pack_web_access::verbs;
use proofs_host::{Answer, Route};

/// HIGH 1 of the second reading, through the base host: the Gate refuses the plain read of a page to a host no row
/// of the pack's requests sorts as a read (`gate.read_outside_not_a_read`: no row "any host, read" exists, G26). That
/// refusal of the destination ends the ladder: the renderer, which holds the same page, is not handed the address,
/// and nothing reaches the web server. Pins G26 as today: when G26 lands the page is read from the server.
#[test]
fn the_gates_refusal_of_an_undeclared_host_ends_the_ladder_and_nothing_leaves() {
    let html = "<html><head><title>Herons</title></head><body><p>the grey heronry by the weir</p></body></html>";
    let service = Service::start(vec![Route::new("GET", "/heron", move |_| Answer::new(200, html))]);
    let (mut vault, pages) = vault_with_renderer_reaching("pages.example.com", &service);
    page(&pages, "https://pages.example.com/heron", "Herons", "the grey heronry by the weir", &[]);
    let refusal = refused(vault.owner_answer(verbs::FETCH, &FetchArgs { address: "https://pages.example.com/heron".into() }, home()));
    assert_eq!(refusal.word.as_str(), "gate.read_outside_not_a_read", "the host's refusal ends the ladder before the renderer: {refusal:?}");
    assert!(service.seen().is_empty(), "nothing reached the web server");
}
