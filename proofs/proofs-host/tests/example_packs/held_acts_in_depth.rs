//! HELD ACTS IN DEPTH, through the base host in a rooted vault (install, a member's call, the Owner's answers,
//! ticks), with the three packs of [`super::model_hub`]: a caller, a hub whose one-way verb calls its one-way
//! attempt, and a filler whose fill is one-way (the packs' needs TAG-N10, CHAN-R1, MR-5, H2D).

use super::home;
use super::library::{self, PageArgs};
use super::model_hub::{Ask, Reply, asker, hub, serving};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::register::Name;
use proofs_host::{Build, LetIn, Vault};

/// A rooted vault with the caller, the hub and the filler `server` (its answer kept, or not), and a member.
fn vault(unkept: bool) -> (Vault, LetIn) {
    let (filler, body) = serving::filler("server", unkept);
    let build = Build::default().with_pack(asker::declaration(), asker::body()).with_pack(hub::declaration(), hub::body()).with_pack(filler.clone(), body).with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(build);
    for declaration in [hub::declaration(), filler, asker::declaration(), library::declaration()] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    (vault, bea)
}

fn ask(verb: Name, text: &str) -> Ask {
    Ask { verb, filler: Name::new("server"), text: text.into() }
}

/// How many requests the filler served: the request that leaves, counted by the filler itself. Read after a close;
/// the vault is opened again.
fn served(vault: &mut Vault) -> u64 {
    let count = vault.rows_of::<u64>(&serving::served("server")).into_iter().sum();
    vault.reopen();
    count
}

/// Four rounds of the core's tries of queued work, each past the wait between two tries; a try may fail only
/// because it met a held act (a try cannot wait).
fn tries(vault: &mut Vault) {
    for _ in 0..4 {
        vault.machine.later(core_pack_api::decls::schedule::RETRY_FIRST_MS * 8);
        let (_, refusals) = vault.ticks_and_refusals(4);
        assert!(refusals.iter().all(|r| r.word == Name::new("gate.work_entry_guarded")), "no other refusal: {refusals:?}");
    }
}

const WORDS: &[u8] = b"zebra-quartz";

/// Ruling R4 at depth THREE: Bea quotes a page through the hub's verb whose send (another class) is held after the
/// first yes, so the quote waits on the hub's verb, which waits on the held send. The Owner then erases the page,
/// or redacts it: every level ends (the held send dropped, both waiting acts with it), nothing the Gate keeps holds
/// the page's words, no ask is open, and a later yes to whatever asks serves nothing.
fn erased_or_redacted_at_depth_three(redacts: bool) {
    let (mut vault, bea) = vault(false);
    let page: core_pack_api::base::fingerprint::Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let answer = vault.call_as(&bea.key, asker::QUOTE, &asker::Quote { verb: hub::TAG_SENDING, filler: Name::new("server"), page }, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the quote waits: {answer:?}");
    vault.confirm_every_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the send three deep is held after the first yes");
    let before: Vec<String> = vault.tables_holding(WORDS).into_iter().filter(|table| table.starts_with("gate.held") || table.starts_with("gate.waiting")).collect();
    vault.reopen();
    assert!(before.iter().any(|t| t.starts_with("gate.held")) && before.iter().any(|t| t.starts_with("gate.waiting")), "before: the held send and the waiting acts keep the words: {before:?}");
    let key = core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(page));
    match redacts {
        false => vault.erase_confirmed(&key, home()),
        true => {
            let redaction = core_gate::core_body::part_a::memory::Redaction { key, text: "taken back".into() };
            let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&redaction).expect("plain data"), ..core_pack_api::ActInput::default() };
            let redacted = vault.owner_frame(core_gate::core_body::part_a::memory::REDACT, frame, home());
            vault.done_or_confirmed(redacted, &core_gate::core_body::part_a::memory::REDACT);
        }
    }
    vault.ticks_and_refusals(8);
    let kept: Vec<(String, String)> = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("gate.held") || key.table.as_str().starts_with("gate.waiting")).map(|(key, row)| (key.table.to_string(), row.kind.to_string())).collect();
    let words = vault.tables_holding(WORDS).into_iter().filter(|table| table.starts_with("gate.")).collect::<Vec<_>>();
    vault.reopen();
    assert_eq!(kept, Vec::<(String, String)>::new(), "no held or waiting act stands at any depth");
    assert_eq!(words, Vec::<String>::new(), "no table of the Gate keeps the page's words");
    assert!(vault.open_asks().is_empty(), "the ask of the held send is withdrawn");
    vault.confirm_every_open_ask();
    assert_eq!(served(&mut vault), 0, "nothing is served");
    assert!(vault.rows_of::<Reply>(&asker::REPLIES).is_empty(), "the quote is not done");
}
