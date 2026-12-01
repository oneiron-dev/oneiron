//! The sentences of the gate (pack brief web-access, section 6) that can be proved on the core as it is, each
//! named as its sentence or as the half of it that is proved. The others are NOT PASSED with their need in
//! `NOTES.md`: a request with no secret to any host (G26) for every sentence that reads a page from a web server.

use crate::harness::*;
use core_gate::core_body::part_a::memory as memory_verbs;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use pack_web_access::forms::{CrawlArgs, KeepArgs, Kept, Walked};
use pack_web_access::{keys, verbs, words};

/// Sentence 3, its second half: an Owner who shortens `web.destinations.floor` leaves a row in the list of
/// changes, and a member cannot. As built a member holds no power of the core's `setting.set` at the vault, so her
/// refusal is that missing power and does not by itself prove the risky mark; the mark is the declaration's
/// (`src/tests.rs`, `the_floor_on_destinations_is_the_one_risky_key`).
#[test]
fn an_owner_who_shortens_the_destinations_floor_leaves_a_row_in_the_list_of_changes_and_a_member_cannot() {
    let (mut vault, _pages) = vault_with_renderer();
    let mia = vault.let_in("Mia", Some(home()));
    let shorter = Value::List(vec![Value::Text("169.254.169.254".into())]);
    let changes = |vault: &mut Vault| vault.stored_rows().into_iter().filter(|(key, _)| key.table == core_setting::TABLE_CHANGE).count();
    let before = changes(&mut vault);
    vault.reopen();
    let member = refused(vault.set(Some(mia.key.clone()), keys::DESTINATIONS_FLOOR, shorter.clone()));
    assert_eq!(member.word, core_grant::words::MISSING_POWER, "{member:?}");
    match vault.set(None, keys::DESTINATIONS_FLOOR, shorter) {
        core_gate::types::CallAnswer::Done { .. } => {}
        core_gate::types::CallAnswer::Held { .. } => drop(vault.confirm_the_one_open_ask()),
        other => panic!("the Owner shortens the floor: {other:?}"),
    }
    assert_eq!(changes(&mut vault), before + 1, "the Owner's change leaves one row in the list of changes, the member's none");
}

/// Sentences 2, 7 and 8 on the pack's side (a page that reached the pack through a filler of `web.render`): a keep
/// of the same page twice leaves one version and writes nothing the second time; a changed text is a second version
/// of the same page; a member at another place does not find it by words; the Owner's erase, with the pack's body
/// switched off, leaves no word of any version anywhere.
#[test]
fn a_kept_page_is_one_version_per_text_hidden_from_another_place_and_erased_whole() {
    let (mut vault, pages) = vault_with_renderer();
    let address = "https://pages.example.com/heron";
    page(&pages, address, "Herons", "the grey heronry by the weir", &[]);
    let keep = KeepArgs { address: address.into() };
    let first: Kept = vault.owner(verbs::KEEP, &keep, home());
    let again: Kept = vault.owner(verbs::KEEP, &keep, home());
    assert_eq!((first.word.clone(), again.word.clone(), again.page), (words::KEPT, words::SAME_VERSION, first.page), "the same text writes nothing");
    page(&pages, address, "Herons", "the heronry moved upstream of the mill", &[]);
    let changed: Kept = vault.owner(verbs::KEEP, &keep, home());
    assert_eq!((changed.word.clone(), changed.page), (words::KEPT, first.page), "a changed text is a new version of the same page");
    assert_ne!(changed.hash, first.hash);
    let query = memory_verbs::SearchQuery { words: Some("upstream".into()), vector: None, tables: vec![TABLE_ENTITY], limit: 0 };
    let found: Vec<memory_verbs::SearchHit> = vault.owner(memory_verbs::SEARCH, &query, home());
    assert_eq!(found.len(), 1, "the Owner finds the page by its words");
    let mia = vault.let_in("Mia", Some(elsewhere()));
    let hers: Vec<memory_verbs::SearchHit> = decode(&done(vault.call_as(&mia.key, memory_verbs::SEARCH, &query, elsewhere()), &memory_verbs::SEARCH).0);
    assert!(hers.is_empty(), "a member of another place searches and does not find it by words");
    assert!(!vault.tables_holding(b"heronry by the weir").is_empty() && !vault.tables_holding(b"upstream of the mill").is_empty(), "both versions' words are stored before the erase");
    // The erase is the core's: the vault is opened again with no pack compiled in, so no body of this pack runs.
    vault.build = Build::default();
    vault.reopen();
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(TABLE_ENTITY, first.page), home());
    for words in [&b"heronry by the weir"[..], b"upstream of the mill", b"pages.example.com/heron"] {
        assert_eq!(vault.tables_holding(words), Vec::<String>::new(), "no row holds {:?} after the erase", String::from_utf8_lossy(words));
    }
}

/// Sentence 6 on the pack's side: a walk of three pages lands them in one commit; a second run writes nothing.
#[test]
fn a_walk_of_three_pages_lands_them_in_one_commit_and_a_second_run_writes_nothing() {
    let (mut vault, pages) = vault_with_renderer();
    let site = "https://site.example.com";
    page(&pages, &format!("{site}/"), "Home", "the home page of the walk", &["/one", "/two", "https://other.example.org/x"]);
    page(&pages, &format!("{site}/one"), "One", "the first page of the walk", &["/two"]);
    page(&pages, &format!("{site}/two"), "Two", "the second page of the walk", &["/"]);
    let walk = CrawlArgs { seed: format!("{site}/"), tries: 10, other_sites: false };
    let walked: Walked = vault.owner(verbs::CRAWL, &walk, home());
    assert_eq!((walked.landed.len(), walked.failed.len(), walked.not_tried), (3, 0, 0), "three pages, the other site not walked: {walked:?}");
    assert!(walked.landed.iter().all(|kept| kept.word == words::KEPT));
    let again: Walked = vault.owner(verbs::CRAWL, &walk, home());
    assert!(again.landed.iter().all(|kept| kept.word == words::SAME_VERSION), "a second run writes nothing: {again:?}");
}
