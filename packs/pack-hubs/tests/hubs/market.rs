//! Loopback transport. Listing and fetch go through the broker under the marketplace's grant.
use core_pack_api::base::{
    hex,
    register::{Name, Refusal},
};
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::{
    Callers, CoreCalls, Declaration, FarAnswer, PortCall, PortDecl, PortOperation, Reach, RequestFrame, VerbDecl,
    Version,
};
use pack_hubs::forms::{
    FetchRequest, FetchedPackage, ListRequest, ListedEntry, Listing, PackageFile, names as form,
};
use pack_hubs::ports;
use proofs_host::{Answer, Route, Service, decode, models::encode};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub const PACK: Name = Name::new("market");
pub const HOST_A: &str = "market-a.example";
pub const HOST_B: &str = "market-b.example";
const WIRE: Name = Name::new("market.wire");
const GET: Name = Name::new("market.wire.get");
const FETCH: Name = Name::new("market.fetch");
const LIST: Name = Name::new("market.list");
const NOT_FOUND: Name = Name::new("market.no_such_package");
const INDEX: &str = "/v1/packages";

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    let op = PortOperation::new(GET, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER);
    d.ports_offered = vec![PortDecl::new(WIRE, form::REQUEST_FRAME, form::FAR_ANSWER).with(op)];
    for (verb, input, output, fill) in [
        (FETCH, form::FETCH_REQUEST, form::FETCHED_PACKAGE, ports::TRANSPORT_FETCH),
        (LIST, form::LIST_REQUEST, form::LISTING, ports::TRANSPORT_LIST),
    ] {
        let mut v = VerbDecl::read(verb.clone(), input, output).filling(ports::TRANSPORT, fill).calling(WIRE, GET);
        v.callers = Callers::CoreOnly;
        d.verbs.push(v);
        d.grant_asked.powers.insert(verb);
    }
    d.ports_filled = vec![ports::TRANSPORT];
    let shapes = [HOST_A, HOST_B].map(|host| RequestShape {
        host: host.into(),
        method: "GET".into(),
        path: format!("{INDEX}/**"),
        class: RequestClass::Read,
    });
    d.requests = RequestTable { shapes: shapes.into() };
    d.words.error_words = vec![NOT_FOUND];
    d
}

pub fn answer(core: &dyn CoreCalls, name: &Name, args: &[u8]) -> Result<Vec<u8>, Refusal> {
    let (hub, path, query) = if name == &LIST {
        let req: ListRequest = decode(args);
        (req.hub, INDEX.to_owned(), req.query.into_iter().map(|words| ("q".into(), words)).collect())
    } else {
        assert_eq!(name, &FETCH);
        let req: FetchRequest = decode(args);
        (req.hub, format!("{INDEX}/{}", hex::encode(req.ref_string.as_bytes())), Vec::new())
    };
    let host = hub.endpoint.trim_start_matches("https://").trim_end_matches('/').into();
    let frame = RequestFrame { host, method: "GET".into(), path, query, ..Default::default() };
    let bytes = core.call_port(&PortCall::new(WIRE, GET), &frame.encode(), None).answered()?;
    let far = FarAnswer::read(&bytes).unwrap();
    if far.status != 200 {
        return Err(Refusal::new(NOT_FOUND, format!("the marketplace answered {}", far.status)));
    }
    Ok(far.body)
}

pub type Shelf = Arc<Mutex<BTreeMap<String, (String, Vec<PackageFile>)>>>;
pub fn service(shelf: &Shelf) -> Service {
    let (index, shelf) = (shelf.clone(), shelf.clone());
    let list = Route::new("GET", INDEX, move |seen| {
        let query = seen.path.split_once("?q=").map_or("", |(_, q)| q);
        let entries = index
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name.contains(query))
            .map(|(path, (revision, _))| ListedEntry {
                ref_string: path.clone(),
                name: path.rsplit('/').next().unwrap().into(),
                version: revision.clone(),
                content_hash: None,
            })
            .collect();
        Answer::new(200, encode(&Listing { entries }))
    });
    let fetch = Route::new("GET", "/v1/packages/*", move |seen| {
        let key = seen.path.trim_start_matches("/v1/packages/");
        let name = String::from_utf8(hex::decode_vec(key).unwrap()).unwrap();
        match shelf.lock().unwrap().get(&name) {
            Some((revision, files)) => Answer::new(
                200,
                encode(&FetchedPackage { files: files.clone(), revision: revision.clone(), expected: None }),
            ),
            None => Answer::new(404, "no such package"),
        }
    });
    Service::start(vec![list, fetch])
}
