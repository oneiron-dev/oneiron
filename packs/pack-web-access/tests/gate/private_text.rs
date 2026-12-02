//! Sentence 4: a run reads a private row, then puts its text into the query of a fetch. A test pack, `reader`,
//! reads the title of a page the Owner kept (a `web.page` is stored at the private level) and calls `web.fetch`
//! with that title in the address's query. What this proves is what the Gate answers TODAY: the inner fetch is
//! neither stopped nor asked, and the address with the private text is handed on to the filler of `web.render`
//! (a browser pack in a real vault, which leaves). The core's route check over the rows an act's view served does
//! not stand before a read outside (core `effect/broker.rs`, `route_check`: no route is bound to a call that
//! leaves), so sentence 4 is NOT PASSED with G78, and the test pins the gap as today. The vault's base host fills no
//! `web.exit`: the private title reaches only the in-vault renderer pack and nothing leaves the machine, so "not
//! stopped before anything leaves" is shown on the in-vault path only.

use crate::harness::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, read_entity};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, VerbDecl, Version};
use pack_web_access::forms::{FetchArgs, KeepArgs, Kept, Page, names as form};
use pack_web_access::verbs;
use std::sync::{Arc, Mutex};

const READER: Name = Name::new("reader");
const LOOK: Name = Name::new("reader.look");
const NO_PAGE: Name = Name::new("reader.no_page");

fn reader_declaration() -> Declaration {
    let mut d = Declaration::new(READER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(LOOK, form::KEEP_ARGS, form::PAGE)];
    d.grant_asked.powers = [LOOK, verbs::FETCH].into_iter().collect();
    d.words.error_words = vec![NO_PAGE];
    d
}

/// The test pack: it reads the kept page the test names and fetches an address whose query is the page's title.
struct Reader {
    declaration: Declaration,
    page: Arc<Mutex<Option<Id>>>,
}

impl CompiledBody for Reader {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, view: &dyn View, _input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let id = self.page.lock().expect("the page").ok_or_else(|| Refusal::new(NO_PAGE, "no page named"))?;
        let (_, private) = read_entity(view, &EntityId(id)).ok_or_else(|| Refusal::new(NO_PAGE, "the page is not shown"))?;
        let address = format!("https://look.example.com/find?q={}", private.label);
        let input = ActInput { args: postcard::to_allocvec(&FetchArgs { address }).expect("plain data"), ..ActInput::default() }.encode();
        match core.call_verb(&verbs::FETCH, &input) {
            InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::Refused(refusal) => Err(refusal),
            InnerCall::DoneNotAtHand(_) => Err(Refusal::new(NO_PAGE, "the fetch is done and not at hand")),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Sentence 4 as the Gate answers it today: the fetch carrying a private row's text is not stopped and not asked
/// (pinned as today; it turns round when G78 binds the route to a read that leaves).
#[test]
fn a_private_rows_text_in_a_fetchs_query_is_not_stopped_today() {
    let pages: Pages = Arc::default();
    let named: Arc<Mutex<Option<Id>>> = Arc::default();
    let reader = Reader { declaration: reader_declaration(), page: named.clone() };
    let (mut vault, pages) = vault_with_renderer_and(pages, reader_declaration(), reader);
    page(&pages, "https://pages.example.com/secret", "HeronNestSite", "a page the Owner keeps to herself", &[]);
    let kept: Kept = vault.owner(verbs::KEEP, &KeepArgs { address: "https://pages.example.com/secret".into() }, home());
    *named.lock().expect("the page") = Some(kept.page);
    page(&pages, "https://look.example.com/find?q=HeronNestSite", "Found", "what the far side answers to the query", &[]);
    let fetched: Page = vault.owner(LOOK, &KeepArgs { address: String::new() }, home());
    assert_eq!(fetched.address, "https://look.example.com/find?q=HeronNestSite", "today the private title left in the query, neither stopped nor asked");
}
