//! Sentence 1 and the brief's DROP invariant ("nothing that records a call holds its query, its address or its
//! results"), against the Gate's kept answers: `web.fetch` and `web.search` are declared writes (the lead's ruling),
//! and the Gate keeps a write's answer for a repeat in a row no erase reaches (the guide, part 3). Both say
//! `answer_not_kept`, as `web.crawl` does: a look's page and a search's hits are handed to the caller and kept in no
//! row. A test pack, `birdsource`, fills `web.source` as a pack inside the vault would.

use crate::harness::*;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version};
use pack_web_access::forms::{FetchArgs, Hit, Hits, KeepArgs, Kept, Page, SearchArgs, names as form};
use pack_web_access::{keys, ports, verbs};
use std::sync::Arc;

const SOURCE: Name = Name::new("birdsource");
const QUERY: Name = Name::new("birdsource.query");

fn source_declaration() -> Declaration {
    let mut d = Declaration::new(SOURCE, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(QUERY, form::SOURCE_QUERY, form::HITS).filling(ports::SOURCE, ports::SOURCE_QUERY)];
    d.ports_filled = vec![ports::SOURCE];
    d.grant_asked.powers = [QUERY].into_iter().collect();
    d
}

/// The source: one hit for every question.
struct Source {
    declaration: Declaration,
}

impl CompiledBody for Source {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let hit = Hit { title: "Kingfisher Ledger".into(), address: "https://birds.example.net/kingfisher".into(), snippet: "the blue flash over the millpond".into() };
        let hits = Hits { provider: SOURCE, hits: vec![hit], cost_millionths: None };
        Ok(Answer { output: postcard::to_allocvec(&hits).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn no_row_holds(vault: &mut Vault, what: &[&[u8]], when: &str) {
    for words in what {
        assert_eq!(vault.tables_holding(words), Vec::<String>::new(), "{when}: no row holds {:?}", String::from_utf8_lossy(words));
    }
    vault.reopen();
}

/// Sentence 1, the door of the second mend: the Owner fetches a page with words of its own and keeps nothing; a scan
/// of every stored row finds its words, its title and its address in no table. The same for a search through a
/// filler of `web.source`: no row holds a hit's title, address or snippet, or the query.
#[test]
fn a_fetch_and_a_search_through_a_filler_leave_no_word_title_or_address_in_any_row() {
    let (mut vault, pages) = vault_with_renderer_and(Arc::default(), source_declaration(), Source { declaration: source_declaration() });
    let address = "https://pages.example.com/wagtail";
    page(&pages, address, "Wagtail Almanac", "the pied wagtail bobs along the gutter", &[]);
    let fetched: Page = vault.owner(verbs::FETCH, &FetchArgs { address: address.into() }, home());
    assert_eq!((fetched.title.as_str(), fetched.address.as_str()), ("Wagtail Almanac", address), "the caller is handed the page");
    no_row_holds(&mut vault, &[b"pied wagtail bobs along the gutter", b"Wagtail Almanac", b"pages.example.com/wagtail"], "after a fetch");
    done(vault.set(None, keys::SEARCH_PROVIDER, Value::Text(SOURCE.as_str().into())), &keys::SEARCH_PROVIDER);
    let found: Hits = vault.owner(verbs::SEARCH, &SearchArgs { query: "dipper nesting beneath a footbridge".into(), results: None }, home());
    assert_eq!(found.hits.len(), 1, "the caller is handed the hits: {found:?}");
    no_row_holds(&mut vault, &[b"blue flash over the millpond", b"Kingfisher Ledger", b"birds.example.net/kingfisher", b"dipper nesting beneath a footbridge"], "after a search");
}

/// The brief's DROP invariant with an erase: the Owner fetches a page, then keeps it, then erases it; no row holds
/// a word of it, its title or its address after the erase (the fetch's answer is not kept beside the page).
#[test]
fn a_page_fetched_then_kept_then_erased_leaves_nothing_of_it_in_any_row() {
    let (mut vault, pages) = vault_with_renderer();
    let address = "https://pages.example.com/plover";
    page(&pages, address, "Plover Notebook", "the ringed plover runs along the shingle", &[]);
    let _: Page = vault.owner(verbs::FETCH, &FetchArgs { address: address.into() }, home());
    let kept: Kept = vault.owner(verbs::KEEP, &KeepArgs { address: address.into() }, home());
    vault.erase(&RowKey::by_id(TABLE_ENTITY, kept.page), home());
    no_row_holds(&mut vault, &[b"ringed plover runs along the shingle", b"Plover Notebook", b"pages.example.com/plover"], "after the fetch, the keep and the erase");
}
