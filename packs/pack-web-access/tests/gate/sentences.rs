//! The sentences of the gate (pack brief web-access, section 6) that can be proved on the core as it is, each
//! named as its sentence or as the half of it that is proved. The others are NOT PASSED with their need in
//! `NOTES.md`. A page read from a web server through the base host (G26) is in `host_exit.rs`.

use crate::harness::*;
use core_gate::core_body::part_a::memory as memory_verbs;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use pack_web_access::forms::{CrawlArgs, KeepArgs, Kept, Walked};
use pack_web_access::{keys, verbs, words};

/// The version rows of one kept page, with the source each was stored with: the text its Entity was born with is a
/// document edit of Memory's old form, and each text after it is a text operation, told apart by the row's key.
fn versions_of(vault: &mut Vault, page: core_pack_api::base::fingerprint::Id) -> Vec<core_memory::Source> {
    let rows = vault.stored_rows();
    vault.reopen();
    let mut versions = Vec::new();
    for (key, row) in rows {
        if let Some((entity, _)) = core_memory::text_ops::op_of_key(&key) {
            let operation = row.read::<core_memory::text_ops::OpRow>().expect("a text operation");
            versions.extend((entity.0 == page).then_some(operation.source));
        } else if let Some((entity, ..)) = core_memory::keys::document_key_parts(&key) {
            let edit = row.read::<core_memory::DocumentEdit>().expect("a document edit");
            versions.extend((entity.0 == page).then_some(edit.source));
        }
    }
    versions
}

/// Memory's rows (entities, documents, the words index): what a keep that writes nothing must leave as it was.
fn memory_rows(vault: &mut Vault) -> Vec<(core_pack_api::rows::store::RowKey, core_pack_api::rows::store::Row)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("memory.")).collect();
    vault.reopen();
    rows
}

fn words_query(words: &str) -> memory_verbs::SearchQuery {
    memory_verbs::SearchQuery { words: Some(words.into()), vector: None, tables: vec![TABLE_ENTITY], limit: 0, inside: Vec::new() }
}

/// Sentences 2, 7 and 8, PROVED ON ONE PATH ONLY: a page that reached the pack through a filler of `web.render`
/// (the renderer pack of `harness.rs`). A page kept from a web server through the base host is not tried.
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
    assert_eq!(
        versions_of(&mut vault, first.page),
        [core_memory::Source::Imported; 2],
        "two texts, two version rows, each stored as imported"
    );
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

/// With nothing set the caller of a walk decides whether it leaves the seed's site: asked to, it follows a link to
/// another site, and not asked to it stays. The Owner's switch off keeps every walk where it started.
#[test]
fn a_walk_that_asks_for_other_sites_follows_them_until_the_owner_turns_that_off() {
    let (mut vault, pages) = vault_with_renderer();
    page(
        &pages,
        "https://site.example.com/",
        "Start",
        "the start of the walk",
        &["https://other.example.org/"],
    );
    page(
        &pages,
        "https://other.example.org/",
        "Beside",
        "a page of another site",
        &[],
    );
    let walk = |vault: &mut Vault, other_sites| -> usize {
        let walked: Walked = vault.owner(
            verbs::CRAWL,
            &CrawlArgs {
                seed: "https://site.example.com/".into(),
                tries: 10,
                other_sites,
            },
            home(),
        );
        walked.landed.len()
    };
    assert_eq!(
        (walk(&mut vault, false), walk(&mut vault, true)),
        (1, 2),
        "the caller decides"
    );
    done(
        vault.set(None, keys::CRAWL_OTHER_SITES, Value::Bool(false)),
        &keys::CRAWL_OTHER_SITES,
    );
    assert_eq!(
        walk(&mut vault, true),
        1,
        "no walk leaves once the Owner turned it off"
    );
}
