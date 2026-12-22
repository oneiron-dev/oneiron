//! The vault of the pack's tests and a renderer pack. The renderer fills `web.render` as a browser pack would
//! (old `crates/oneiron-web-fetch/src/web_fetch.rs`, `HeadlessRenderer`: one navigation, the page, where it landed,
//! its links): it answers from the pages a test gives it, so a test can change a page between two keeps. The plain
//! read leaves through `web.exit.page`. A base host that reaches no destination fills no `web.exit`, so the plain
//! read is not installed there (`gate.not_available_here`) and the ladder goes on to the renderer; a host that
//! reaches a web server fills it, and reads the page from that server (`host_exit.rs`).

#![allow(dead_code)]

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version};
use pack_web_access::forms::{RenderAnswer, RenderFailure, RenderRequest, Rendered, names as form};
use pack_web_access::{body, declaration, keys, ports};
pub use proofs_host::{Build, Service, Vault, decode, done, refused};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("web.gate_test");

/// A world of the vault for the kept pages, and another one beside it.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// The renderer pack's name, as `web.render.order` names it.
pub const RENDERER: Name = Name::new("renderer");
const RENDER_ENTRY: Name = Name::new("renderer.render");
const NOT_FOUND: Name = Name::new("renderer.not_found");

/// The pages the renderer answers with, by address: title, text, links, and where it lands when that is another
/// address (an alias of a page).
pub type Pages = Arc<Mutex<BTreeMap<String, (String, String, Vec<String>, Option<String>)>>>;

pub struct Renderer {
    declaration: Declaration,
    pages: Pages,
}

fn renderer_declaration() -> Declaration {
    let mut d = Declaration::new(RENDERER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(RENDER_ENTRY, form::RENDER_REQUEST, form::RENDER_ANSWER).filling(ports::RENDER, ports::RENDER_RENDER)];
    d.ports_filled = vec![ports::RENDER];
    d.grant_asked.powers = [RENDER_ENTRY].into_iter().collect();
    d.words.error_words = vec![NOT_FOUND];
    d
}

impl CompiledBody for Renderer {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(NOT_FOUND, "unreadable"))?.args;
        let asked: RenderRequest = postcard::from_bytes(&args).map_err(|_| Refusal::new(NOT_FOUND, "unreadable"))?;
        let answer = match self.pages.lock().expect("the pages").get(&asked.address) {
            Some((title, text, links, landing)) => {
                let landed = landing.clone().unwrap_or_else(|| asked.address.clone());
                RenderAnswer::Rendered(Rendered { text: text.clone(), title: title.clone(), address: landed.clone(), final_address: Some(landed), links: links.clone() })
            }
            None => RenderAnswer::Failed { failure: RenderFailure::Transport, word: NOT_FOUND },
        };
        Ok(Answer { output: postcard::to_allocvec(&answer).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A rooted vault with the web pack and the renderer installed by the core's verb, and the Owner's order of
/// renderers: the plain read first, then the renderer.
pub fn vault_with_renderer() -> (Vault, Pages) {
    let pages: Pages = Arc::default();
    let renderer = Renderer { declaration: renderer_declaration(), pages: pages.clone() };
    let build = Build::default().with_pack(declaration(), body()).with_pack(renderer_declaration(), renderer);
    (vault_of(build, &[]), pages)
}

/// The same vault on a base host whose network leads `host` to the stand-in web server `service`: the host then
/// fills `web.exit`, and the Gate judges each plain read.
pub fn vault_with_renderer_reaching(host: &str, service: &Service) -> (Vault, Pages) {
    vault_with_renderer_on(|build| build.reaching(host, service))
}

/// The same vault on a base host whose network is as `network` makes it.
pub fn vault_with_renderer_on(network: impl FnOnce(Build) -> Build) -> (Vault, Pages) {
    let pages: Pages = Arc::default();
    let renderer = Renderer { declaration: renderer_declaration(), pages: pages.clone() };
    let build = Build::default().with_pack(declaration(), body());
    let build = build.with_pack(renderer_declaration(), renderer);
    (vault_of(network(build), &[]), pages)
}

/// The same vault with one more pack of a test beside the renderer, installed after it.
pub fn vault_with_renderer_and(pages: Pages, other: Declaration, other_body: impl CompiledBody + Send + Sync + 'static) -> (Vault, Pages) {
    let renderer = Renderer { declaration: renderer_declaration(), pages: pages.clone() };
    let build = Build::default().with_pack(declaration(), body()).with_pack(renderer_declaration(), renderer).with_pack(other.clone(), other_body);
    (vault_of(build, &[other]), pages)
}

fn vault_of(build: Build, others: &[Declaration]) -> Vault {
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&renderer_declaration());
    others.iter().for_each(|other| drop(vault.install(other)));
    let order = Value::List(vec![Value::Text("plain".into()), Value::Text(RENDERER.as_str().into())]);
    done(vault.set(None, keys::RENDER_ORDER, order), &keys::RENDER_ORDER);
    vault
}

/// A page the renderer answers with: its text is long enough for the ladder's minimum.
pub fn page(pages: &Pages, address: &str, title: &str, text: &str, links: &[&str]) {
    let text = format!("{text} {}", "and more words of the page ".repeat(12));
    pages.lock().expect("the pages").insert(address.into(), (title.into(), text, links.iter().map(|l| l.to_string()).collect(), None));
}

/// An address the renderer answers with the page at `landing`, landing there (a redirect a browser followed).
pub fn alias(pages: &Pages, address: &str, landing: &str) {
    let mut pages = pages.lock().expect("the pages");
    let (title, text, links, _) = pages.get(landing).cloned().expect("the landing is a page");
    pages.insert(address.into(), (title, text, links, Some(landing.into())));
}
