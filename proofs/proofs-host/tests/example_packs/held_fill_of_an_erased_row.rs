//! A held fill of a port between packs is BOUND to the row its request was made from (the packs' need CHAN-R5):
//! the words of an erased row do not stay in what the Gate keeps of a held act, and the Owner's later yes sends
//! nothing. Through the base host in a rooted vault: install, call, the Owner's erase and confirm, ticks.

use super::library::{self, PageArgs};
use super::platform_filler::{Encodes, filler, table_encoded};
use super::platforms::{self, Choice, verbs};
use super::{home, rows_in_form};
use core_gate::core_body::part_a::memory::{REDACT, Redaction};
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use proofs_host::{Build, Vault};

/// A rooted vault with the pack that offers the port, one platform whose entry is a SEND (a member's call of it
/// is held for the Owner), and the pack whose pages are sent.
fn vault() -> Vault {
    let (platform, body) = filler("platform-a", Encodes::Sending);
    let build = Build::default().with_pack(platforms::declaration(), platforms::body()).with_pack(platform.clone(), body).with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(build);
    for declaration in [platforms::declaration(), platform, library::declaration()] {
        vault.install(&declaration);
    }
    vault
}

/// A rooted vault whose member's platform is a relay: Bea's send of a page is filled by the relay's entry, BOUND to
/// the page, which hands the text on to a second platform (its entry a send, held for the Owner) and waits on it.
/// The answer: the vault with the relay waiting and the inner fill held, each with the page's words, and the page.
fn relay_waits_on_a_held_send() -> (Vault, Id) {
    let (relay, relay_body) = filler("platform-a", Encodes::RelayingTo("platform-b"));
    let (last, last_body) = filler("platform-b", Encodes::Sending);
    let build = Build::default().with_pack(platforms::declaration(), platforms::body()).with_pack(relay.clone(), relay_body).with_pack(last.clone(), last_body).with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(build);
    for declaration in [platforms::declaration(), relay, last, library::declaration()] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &Choice { platform: Name::new("platform-a") }, home());
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let answer = vault.call_as(&bea.key, verbs::SEND_PAGE, &page, home());
    let kept = vault.tables_holding(b"zebra-quartz");
    vault.reopen();
    assert!(kept.iter().any(|table| table.starts_with("gate.waiting")) && kept.iter().any(|table| table.starts_with("gate.held")), "the relay waits and the fill it waits on is held, each with the words: {kept:?}; the member was answered {answer:?}");
    (vault, page)
}
