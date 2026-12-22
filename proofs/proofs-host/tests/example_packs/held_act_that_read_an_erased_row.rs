//! A held act that READ a row ends when that row is erased or redacted, whatever its body named (the packs' need
//! TAG-N8): the Gate's own record of what an act's view served travels with every act its body starts. So the
//! words of an erased row do not stay in what the Gate keeps of a held or waiting act, and the Owner's later yes
//! sends nothing. Through the base host in a rooted vault: install, call, the Owner's erase or redaction, ticks.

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

pub(super) const WORDS: &[u8] = b"zebra-quartz";

/// A rooted vault whose member Bea chose `platform-a`, whose entry is what `first` says: a SEND (held for the
/// Owner), a relay that hands the text on to `platform-b` (a send) and waits on it, or a read.
pub(super) fn vault(first: Encodes) -> (Vault, proofs_host::LetIn) {
    let (first, first_body) = filler("platform-a", first);
    let (last, last_body) = filler("platform-b", Encodes::Sending);
    let build = Build::default().with_pack(platforms::declaration(), platforms::body()).with_pack(first.clone(), first_body).with_pack(last.clone(), last_body).with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(build);
    for declaration in [platforms::declaration(), first, last, library::declaration()] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &Choice { platform: Name::new("platform-a") }, home());
    (vault, bea)
}

/// Bea quotes a page: the body reads it and hands its words on with no envelope. The act that is held keeps them.
pub(super) fn quote_held(vault: &mut Vault, bea: &proofs_host::LetIn, text: &str) -> Id {
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: text.into() }, home());
    let held = vault.call_as(&bea.key, verbs::QUOTE_PAGE, &page, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the member's act is held with its filler: {held:?}");
    page
}

fn redact(vault: &mut Vault, page: Id) {
    let redaction = Redaction { key: record_key(RecordId(page)), text: "taken back".into() };
    let redacted = vault.owner_frame(REDACT, ActInput { place: Some(home()), args: postcard::to_allocvec(&redaction).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(redacted, &REDACT);
}

/// What the Gate keeps of held and waiting acts that holds the words.
fn kept_by_the_gate(vault: &mut Vault) -> Vec<String> {
    vault.tables_holding(WORDS).into_iter().filter(|table| table.starts_with("gate.held") || table.starts_with("gate.waiting")).collect()
}
