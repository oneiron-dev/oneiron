//! The sentences of the gate (pack brief web-access, section 6) that can be proved on the core as it is, each
//! named as its sentence or as the half of it that is proved. The others are NOT PASSED with their need in
//! `NOTES.md`: a request with no secret to any host (G26) for every sentence that reads a page from a web server.

use crate::harness::*;
use core_gate::core_body::part_a::memory as memory_verbs;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use pack_web_access::forms::{CrawlArgs, KeepArgs, Kept, PageFailed, Walked};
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

/// The version rows of one kept page: Memory's document edits of its Entity, with the source each was stored with.
fn versions_of(vault: &mut Vault, page: core_pack_api::base::fingerprint::Id) -> Vec<core_memory::Source> {
    let edits: Vec<core_memory::DocumentEdit> = vault.rows_of(&core_memory::shapes::TABLE_DOCUMENT);
    vault.reopen();
    edits.into_iter().filter(|edit| edit.entity.0 == page).map(|edit| edit.source).collect()
}

/// Memory's rows (entities, documents, the words index): what a keep that writes nothing must leave as it was.
fn memory_rows(vault: &mut Vault) -> Vec<(core_pack_api::rows::store::RowKey, core_pack_api::rows::store::Row)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("memory.")).collect();
    vault.reopen();
    rows
}

fn words_query(words: &str) -> memory_verbs::SearchQuery {
    memory_verbs::SearchQuery { words: Some(words.into()), vector: None, tables: vec![TABLE_ENTITY], limit: 0 }
}

/// Sentences 2, 7 and 8, PROVED ON ONE PATH ONLY: a page that reached the pack through a filler of `web.render`
/// (the renderer pack of `harness.rs`). A page read from a web server the host runs is not proved (G26).
/// Sentence 2: the first keep stores one version row whose stored source is `imported`; a keep of the same text
/// leaves Memory's rows exactly as they were; a changed text is a second version row of the same page.
/// Sentence 7: a member who cannot read the home place finds the page neither by words at her place, nor by a
/// search or a read by its address aimed at the home place.
/// Sentence 8: the Owner's search finds the page by its words before the erase and finds nothing after it, and a
/// scan of every stored row holds no word of either version and not the address; the vault is opened again with no
/// pack compiled in, so no body of this pack runs in the erase.
#[test]
fn a_kept_page_is_one_version_per_text_hidden_from_another_place_and_erased_whole() {
    let (mut vault, pages) = vault_with_renderer();
    let address = "https://pages.example.com/heron";
    page(&pages, address, "Herons", "the grey heronry by the weir", &[]);
    let keep = KeepArgs { address: address.into() };
    let first: Kept = vault.owner(verbs::KEEP, &keep, home());
    assert_eq!(versions_of(&mut vault, first.page), vec![core_memory::Source::Imported], "one version row, stored as imported");
    let before = memory_rows(&mut vault);
    let again: Kept = vault.owner(verbs::KEEP, &keep, home());
    assert_eq!((first.word.clone(), again.word.clone(), again.page), (words::KEPT, words::SAME_VERSION, first.page), "the same text writes nothing");
    assert!(memory_rows(&mut vault) == before, "a keep of the same text leaves Memory's rows as they were");
    page(&pages, address, "Herons", "the heronry moved upstream of the mill", &[]);
    let changed: Kept = vault.owner(verbs::KEEP, &keep, home());
    assert_eq!((changed.word.clone(), changed.page), (words::KEPT, first.page), "a changed text is a new version of the same page");
    assert_ne!(changed.hash, first.hash);
    assert_eq!(versions_of(&mut vault, first.page).len(), 2, "two texts, two version rows");
    for words in ["upstream", "heronry"] {
        let found: Vec<memory_verbs::SearchHit> = vault.owner(memory_verbs::SEARCH, &words_query(words), home());
        assert_eq!(found.iter().map(|hit| hit.key.clone()).collect::<Vec<_>>(), vec![core_pack_api::rows::store::RowKey::by_id(TABLE_ENTITY, first.page)], "the Owner finds the page by {words:?}");
    }
    let mia = vault.let_in("Mia", Some(elsewhere()));
    let hers: Vec<memory_verbs::SearchHit> = decode(&done(vault.call_as(&mia.key, memory_verbs::SEARCH, &words_query("upstream"), elsewhere()), &memory_verbs::SEARCH).0);
    assert!(hers.is_empty(), "a member of another place searches at hers and does not find it by words");
    let page_key = core_pack_api::rows::store::RowKey::by_id(TABLE_ENTITY, first.page);
    let aimed = refused(vault.call_as(&mia.key, memory_verbs::SEARCH, &words_query("upstream"), home()));
    assert_eq!(aimed.word, core_grant::words::MISSING_POWER, "her search aimed at the home place: {aimed:?}");
    let by_address = refused(vault.call_as(&mia.key, memory_verbs::READ_ROW, &page_key, home()));
    assert_eq!(by_address.word, core_grant::words::MISSING_POWER, "her read of the page by its address at the home place: {by_address:?}");
    let at_hers: Option<memory_verbs::SeenRow> = decode(&done(vault.call_as(&mia.key, memory_verbs::READ_ROW, &page_key, elsewhere()), &memory_verbs::READ_ROW).0);
    assert_eq!(at_hers, None, "her read of the page by its address at her place answers nothing");
    assert!(!vault.tables_holding(b"heronry by the weir").is_empty() && !vault.tables_holding(b"upstream of the mill").is_empty(), "both versions' words are stored before the erase");
    // The erase is the core's: the vault is opened again with no pack compiled in, so no body of this pack runs.
    vault.build = Build::default();
    vault.reopen();
    vault.erase(&page_key, home());
    for words in ["upstream", "heronry", "weir", "mill"] {
        let found: Vec<memory_verbs::SearchHit> = vault.owner(memory_verbs::SEARCH, &words_query(words), home());
        assert!(found.is_empty(), "the Owner's search for {words:?} finds nothing after the erase: {found:?}");
    }
    for words in [&b"heronry by the weir"[..], b"upstream of the mill", b"pages.example.com/heron"] {
        assert_eq!(vault.tables_holding(words), Vec::<String>::new(), "no row holds {:?} after the erase", String::from_utf8_lossy(words));
    }
}

/// Sentence 6, PROVED ON ONE PATH ONLY (pages through a filler of `web.render`; a web server the host runs is G26):
/// a walk of three pages lands them in one commit (every page row carries the one act that wrote it); a second
/// run writes nothing (Memory's rows are equal before and after it). The walk closed in the middle is not tried.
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
    let acts: std::collections::BTreeSet<_> = vault.stored_rows().into_iter().filter(|(key, _)| walked.landed.iter().any(|kept| *key == core_pack_api::rows::store::RowKey::by_id(TABLE_ENTITY, kept.page))).map(|(_, row)| row.stamp.basis).collect();
    vault.reopen();
    assert_eq!(acts.len(), 1, "the three pages are written by one act, in one commit");
    let before = memory_rows(&mut vault);
    let again: Walked = vault.owner(verbs::CRAWL, &walk, home());
    assert!(again.landed.iter().all(|kept| kept.word == words::SAME_VERSION), "a second run writes nothing: {again:?}");
    assert!(memory_rows(&mut vault) == before, "a second run leaves Memory's rows as they were");
}

/// The walk's alias rule (old `ladder.rs`, `completed_finals`; the second reading's LOW line): two addresses of a
/// walk that land on one final address land ONE page; the second try is spent and lands nothing.
#[test]
fn two_addresses_of_a_walk_that_land_on_one_final_address_land_one_page() {
    let (mut vault, pages) = vault_with_renderer();
    let site = "https://site.example.com";
    page(&pages, &format!("{site}/home"), "Home", "the one page two addresses land on", &[]);
    page(&pages, &format!("{site}/"), "Start", "the start of the walk with two links", &["/old", "/new"]);
    alias(&pages, &format!("{site}/old"), &format!("{site}/home"));
    alias(&pages, &format!("{site}/new"), &format!("{site}/home"));
    let walked: Walked = vault.owner(verbs::CRAWL, &CrawlArgs { seed: format!("{site}/"), tries: 10, other_sites: false }, home());
    assert_eq!((walked.landed.len(), walked.failed.len(), walked.not_tried), (2, 0, 0), "the start and one landing: {walked:?}");
    assert_eq!(vault.tables_holding(b"the one page two addresses land on").iter().filter(|t| t.starts_with("memory.document")).count(), 1, "one version row of the landing");
}

/// What stays after an erase (the lead's ruling: old `crates/oneiron/src/memory/web_fetch.rs` refused to recreate
/// an erased revision, "an erased web source revision cannot be recreated"): after the Owner's erase, a keep of the
/// same revision by the same writer at the same place is refused `memory.row_erased` and writes nothing. The fence
/// is the core's shut key, a fingerprint of the writer, the place and the address: no row holds the address or a
/// word of the page. Stricter than the old rule, as built: a changed text of that address is refused too (the
/// core keeps the page's whole key shut; core news page 18).
#[test]
fn a_page_kept_again_after_its_erase_is_refused_and_the_fence_holds_no_address() {
    let (mut vault, pages) = vault_with_renderer();
    let address = "https://pages.example.com/egret";
    page(&pages, address, "Egrets", "the little egret on the salt marsh", &[]);
    let keep = KeepArgs { address: address.into() };
    let first: Kept = vault.owner(verbs::KEEP, &keep, home());
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(TABLE_ENTITY, first.page), home());
    let again = refused(vault.owner_answer(verbs::KEEP, &keep, home()));
    assert_eq!(again.word.as_str(), "memory.row_erased", "the same revision is not recreated: {again:?}");
    page(&pages, address, "Egrets", "the egrets left the salt marsh in autumn", &[]);
    let changed = refused(vault.owner_answer(verbs::KEEP, &keep, home()));
    assert_eq!(changed.word.as_str(), "memory.row_erased", "as built a changed text is refused too: {changed:?}");
    for words in [&b"little egret on the salt marsh"[..], b"left the salt marsh", b"pages.example.com/egret"] {
        assert_eq!(vault.tables_holding(words), Vec::<String>::new(), "no row holds {:?} after the erase and the refused keeps", String::from_utf8_lossy(words));
    }
}

/// An erased page in a walk (the second reading of run 3, MED land.rs:119): Memory's `memory.row_erased` for one
/// page is passed over. The Owner erases one page of a site and walks it again: the other pages land, the erased one
/// is named as failed with that word, and nothing of it comes back.
#[test]
fn a_walk_after_one_page_is_erased_lands_the_others_and_names_the_erased_one_as_failed() {
    let (mut vault, pages) = vault_with_renderer();
    let site = "https://wood.example.com";
    page(&pages, &format!("{site}/"), "Wood", "the start of the wood walk", &["/owl", "/jay"]);
    page(&pages, &format!("{site}/jay"), "Jay", "the jay buries acorns", &[]);
    page(&pages, &format!("{site}/owl"), "Owl", "the tawny owl calls at dusk", &[]);
    let walk = CrawlArgs { seed: format!("{site}/"), tries: 10, other_sites: false };
    let first: Walked = vault.owner(verbs::CRAWL, &walk, home());
    assert_eq!(first.landed.len(), 3, "{first:?}");
    // The walk reads the start, then its links in their sorted order: `/jay`, then `/owl`. The Owner erases `/owl`.
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(TABLE_ENTITY, first.landed[2].page), home());
    let again: Walked = vault.owner(verbs::CRAWL, &walk, home());
    assert_eq!(again.landed.iter().map(|kept| kept.page).collect::<Vec<_>>(), vec![first.landed[0].page, first.landed[1].page], "the other pages land: {again:?}");
    assert_eq!(again.failed, vec![PageFailed { address: format!("{site}/owl"), word: core_pack_api::base::register::Name::new("memory.row_erased") }], "the erased page is named as failed");
    assert_eq!(vault.tables_holding(b"tawny owl calls at dusk"), Vec::<String>::new(), "nothing of the erased page comes back");
}
