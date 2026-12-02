//! A marketplace with a protocol of its own, as a pack that FILLS `hubs.transport`: the fixture these tests fetch
//! through. It is a pack as a real marketplace's would be: one entry for `hubs.transport.fetch`, its own declared
//! requests (two hosts it names itself), its own read through the broker. The stand-in service it reaches runs on
//! this machine's loopback; no request leaves the machine. The marketplace and its JSON are made up: they stand
//! for no real provider.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, RequestFrame, VerbDecl, Version, read_input};
use pack_hubs::forms::{FetchRequest, FetchedPackage, ListRequest, ListedEntry, Listing, PackageFile, names as form};
use pack_hubs::ports;
use proofs_host::{Route, Seen, Service};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub const PACK: Name = Name::new("market");
pub const HOST_A: &str = "market-a.example";
pub const HOST_B: &str = "market-b.example";
const WIRE: Name = Name::new("market.wire");
const WIRE_GET: Name = Name::new("market.wire.get");
const FETCH: Name = Name::new("market.fetch");
const LIST: Name = Name::new("market.list");
const NOT_FOUND: Name = Name::new("market.no_such_package");

pub struct Market(Declaration);

/// The declaration and the body of the marketplace's pack: hand both to `Build::with_pack`.
pub fn market() -> (Declaration, Market) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![PortDecl::new(WIRE, form::REQUEST_FRAME, form::FAR_ANSWER).with(PortOperation::new(WIRE_GET, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER))];
    let mut fetch = VerbDecl::read(FETCH, form::FETCH_REQUEST, form::FETCHED_PACKAGE).filling(ports::TRANSPORT, ports::TRANSPORT_FETCH).calling(WIRE, WIRE_GET);
    fetch.callers = Callers::CoreOnly;
    let mut list = VerbDecl::read(LIST, form::LIST_REQUEST, form::LISTING).filling(ports::TRANSPORT, ports::TRANSPORT_LIST).calling(WIRE, WIRE_GET);
    list.callers = Callers::CoreOnly;
    d.verbs = vec![fetch, list];
    d.ports_filled = vec![ports::TRANSPORT];
    d.grant_asked.powers = [FETCH, LIST].into_iter().collect();
    d.requests = RequestTable { shapes: [HOST_A, HOST_B].iter().map(|host| RequestShape { host: host.to_string(), method: "GET".into(), path: "/v1/packages/**".into(), class: RequestClass::Read }).collect() };
    d.words.error_words = vec![NOT_FOUND];
    (d.clone(), Market(d))
}

impl CompiledBody for Market {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).expect("an entry of the market");
        if name == &LIST {
            // A search sends the caller's words to the marketplace, as its query.
            let request: ListRequest = postcard::from_bytes(&read_input(verb, &cx.place, input)?.args).expect("the request of hubs.transport.list");
            let host = request.hub.endpoint.trim_start_matches("https://").trim_end_matches('/').to_string();
            let frame = RequestFrame { host, method: "GET".into(), path: "/v1/packages".into(), query: request.query.into_iter().map(|words| ("q".to_string(), words)).collect(), ..RequestFrame::default() };
            let far = FarAnswer::read(&core.call_port(&PortCall::new(WIRE, WIRE_GET), &frame.encode(), None).answered()?).expect("a far answer");
            let listed: serde_json::Value = serde_json::from_slice(&far.body).expect("the marketplace's JSON");
            let entries = listed["packages"].as_array().expect("packages").iter().map(|entry| ListedEntry { ref_string: entry["ref"].as_str().expect("ref").into(), name: entry["name"].as_str().expect("name").into(), version: entry["revision"].as_str().expect("revision").into(), content_hash: None }).collect();
            return Ok(Answer { output: postcard::to_allocvec(&Listing { entries }).expect("plain data"), ..Answer::default() });
        }
        let request: FetchRequest = postcard::from_bytes(&read_input(verb, &cx.place, input)?.args).expect("the request of hubs.transport.fetch");
        // The host of the request is the endpoint of the hub's row, as the caller handed it.
        let host = request.hub.endpoint.trim_start_matches("https://").trim_end_matches('/').to_string();
        let frame = RequestFrame { host, method: "GET".into(), path: format!("/v1/packages/{}", request.ref_string), ..RequestFrame::default() };
        let far = FarAnswer::read(&core.call_port(&PortCall::new(WIRE, WIRE_GET), &frame.encode(), None).answered()?).expect("a far answer");
        if far.status != 200 {
            return Err(Refusal::new(NOT_FOUND, format!("the marketplace answered {}", far.status)));
        }
        let listed: serde_json::Value = serde_json::from_slice(&far.body).expect("the marketplace's JSON");
        let files = listed["files"].as_array().expect("files").iter().map(|file| PackageFile { path: file["path"].as_str().expect("path").into(), content: unhex(file["hex"].as_str().expect("hex")) }).collect();
        let fetched = FetchedPackage { files, revision: listed["revision"].as_str().expect("revision").into(), expected: None };
        Ok(Answer { output: postcard::to_allocvec(&fetched).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).expect("hex")).collect()
}

/// What the marketplace holds: for each ref, a revision and the package's files. A test changes it while the
/// service runs.
pub type Shelf = Arc<Mutex<BTreeMap<String, (String, Vec<PackageFile>)>>>;

/// The marketplace's service on loopback: `GET /v1/packages/<ref>` answers the package as JSON, or 404;
/// `GET /v1/packages` lists what it holds, sifted by `q`.
pub fn service(shelf: &Shelf) -> Service {
    let (shelf, listed) = (shelf.clone(), shelf.clone());
    let list = Route::new("GET", "/v1/packages", move |seen: &Seen| {
        let words = seen.path.split_once("?q=").map(|(_, words)| words.to_string()).unwrap_or_default();
        let packages: Vec<_> = listed.lock().expect("the shelf").iter().filter(|(name, _)| name.contains(&words)).map(|(name, (revision, _))| serde_json::json!({ "ref": name, "name": name.rsplit('/').next(), "revision": revision })).collect();
        proofs_host::Answer::new(200, serde_json::json!({ "packages": packages }).to_string())
    });
    Service::start(vec![list, Route::new("GET", "/v1/packages/*", move |seen: &Seen| {
        let name = seen.path.trim_start_matches("/v1/packages/").to_string();
        match shelf.lock().expect("the shelf").get(&name) {
            Some((revision, files)) => {
                let files: Vec<_> = files.iter().map(|file| serde_json::json!({ "path": file.path, "hex": hex(&file.content) })).collect();
                proofs_host::Answer::new(200, serde_json::json!({ "revision": revision, "files": files }).to_string())
            }
            None => proofs_host::Answer::new(404, r#"{"error":"no such package"}"#),
        }
    })])
}
