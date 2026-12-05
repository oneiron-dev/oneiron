//! A hub's transport as a pack that FILLS `hubs.transport`: the fixture through which these tests give the real
//! hubs pack a package to fetch, so that an origin row stands. It answers from a shelf in memory; it stands for
//! no real provider and reaches nothing.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version, read_input};
use pack_hubs::forms::{FetchRequest, FetchedPackage, Listing, PackageFile, names as form};
use pack_hubs::ports;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub const PACK: Name = Name::new("shelf");
const FETCH: Name = Name::new("shelf.fetch");
const LIST: Name = Name::new("shelf.list");
const NOT_FOUND: Name = Name::new("shelf.no_such_package");

/// What the shelf holds: for each ref, the package's files.
pub type Held = Arc<Mutex<BTreeMap<String, Vec<PackageFile>>>>;

pub struct Shelf(Declaration, Held);

pub fn shelf(held: &Held) -> (Declaration, Shelf) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let entry = |name: Name, input: Name, output: Name, operation: Name| VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::read(name, input, output).filling(ports::TRANSPORT, operation) };
    d.verbs = vec![entry(FETCH, form::FETCH_REQUEST, form::FETCHED_PACKAGE, ports::TRANSPORT_FETCH), entry(LIST, form::LIST_REQUEST, form::LISTING, ports::TRANSPORT_LIST)];
    d.ports_filled = vec![ports::TRANSPORT];
    d.grant_asked.powers = [FETCH, LIST].into_iter().collect();
    d.words.error_words = vec![NOT_FOUND];
    (d.clone(), Shelf(d, held.clone()))
}

impl CompiledBody for Shelf {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).expect("an entry of the shelf");
        let args = read_input(verb, &cx.place, input)?.args;
        if name == &LIST {
            return Ok(Answer { output: postcard::to_allocvec(&Listing { entries: Vec::new() }).expect("plain data"), ..Answer::default() });
        }
        let request: FetchRequest = postcard::from_bytes(&args).expect("the request of hubs.transport.fetch");
        let files = self.1.lock().expect("the shelf").get(&request.ref_string).cloned().ok_or_else(|| Refusal::new(NOT_FOUND, "the shelf holds no such package"))?;
        let fetched = FetchedPackage { files, revision: "rev-1".into(), expected: None };
        Ok(Answer { output: postcard::to_allocvec(&fetched).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
