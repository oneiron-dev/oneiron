//! The stand-in mail server on loopback: it speaks the subset of the server's JMAP interface the pack uses, as the
//! server's release 0.16.0 answers it (upstream files named per line) and as the old driver asked it (old
//! `crates/oneiron/src/channel_identity_provider/stalwart.rs`), in the envelopes of RFC 8620. It checks the bearer, the
//! `using` list, the management account the session names (`c7`, not `0`), and counts every account made. A request the pack must never send (an update, a
//! destroy) is not answered as the provider would: it is a route assertion (500 with "not a route"), and the tests
//! scan what the stand-in saw.

use proofs_host::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

pub const HOST: &str = "mail.example.test";
pub const DOMAIN: &str = "example.test";
/// The made-up key of the server; the test binds it and scans for it.
pub const KEY: &str = "stand-in-token-0001";
/// The capabilities of every call (old `stalwart.rs`, `CORE, MAIL, SUBMISSION, STALWART`).
const USING: [&str; 4] = ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail", "urn:ietf:params:jmap:submission", "urn:stalwart:jmap"];
/// The signed-in login's own account, which holds the management capability: not `0`.
const MANAGER: &str = "c7";
/// A state of the session and of every answer: hex, as the server writes a state (by the second reader's citation of
/// release 0.16.0 `crates/jmap-proto/src/response/mod.rs` 164-166, not read by this run).
const STATE: &str = "1f";
/// The most ids this stand-in answers in one query page: a query asking more is clamped and the answer names the
/// effective `limit` (by the second reader's citation of release 0.16.0 `crates/jmap/src/api/query.rs` 33-68, not read
/// by this run). No gate door asks for more than the clamp; the scripted core
/// of the unit tests witnesses a clamped page (`a_server_that_clamps_its_query_page_makes_nothing`).
const QUERY_AT_MOST: usize = 8;

/// The accounts made: (id, name, domain id).
#[derive(Default)]
pub struct Accounts(pub Vec<(String, String, String)>);

/// Only the asked properties of an object, its id always (upstream `crates/jmap/src/registry/get.rs` 375-380).
fn projected(object: Value, properties: &Value) -> Value {
    let Some(asked) = properties.as_array() else { return object };
    let keep = |key: &String| key == "id" || asked.iter().any(|p| p == key.as_str());
    Value::Object(object.as_object().into_iter().flatten().filter(|(k, _)| keep(k)).map(|(k, v)| (k.clone(), v.clone())).collect())
}

pub fn start(accounts: Arc<Mutex<Accounts>>) -> Service {
    start_with(accounts, false)
}

/// The same server, except that the answer to a make that it carried out is lost on the way back: the connection
/// closes with no byte written (sentence 2, a make whose answer never arrives).
pub fn start_losing_the_makes_answer(accounts: Arc<Mutex<Accounts>>) -> Service {
    start_with(accounts, true)
}

fn start_with(accounts: Arc<Mutex<Accounts>>, lose_the_makes_answer: bool) -> Service {
    let bearer = |seen: &Seen| seen.headers.iter().any(|(n, v)| n.eq_ignore_ascii_case("authorization") && v == &format!("Bearer {KEY}"));
    // Upstream `crates/http/src/request.rs` 193, 253-257: the well-known path answers a redirect to the session.
    let well_known = |_: &Seen| Answer::as_written("HTTP/1.1 307 Temporary Redirect\r\nLocation: /jmap/session\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    let session = move |seen: &Seen| {
        if !bearer(seen) {
            return Answer::new(401, "{}");
        }
        // The session of the signed-in login names its own account (RFC 8620 2). The management capability is on
        // that account and in `primaryAccounts`, never at the top level (by the second reader's citation of release
        // 0.16.0 `crates/jmap/src/api/session.rs` 31-58, 92-115, not read by this run).
        let caps: serde_json::Map<String, Value> = USING[..3].iter().map(|c| (c.to_string(), json!({}))).collect();
        let account = json!({"name": "stand-in-admin", "isPersonal": true, "isReadOnly": false, "accountCapabilities": {USING[1]: {}, USING[2]: {}, USING[3]: {}}});
        let primary: serde_json::Map<String, Value> = USING[1..].iter().map(|c| (c.to_string(), json!(MANAGER))).collect();
        let session = json!({"capabilities": caps, "accounts": {MANAGER: account}, "primaryAccounts": primary, "username": "stand-in-admin", "apiUrl": format!("https://{HOST}/jmap/"),
            "downloadUrl": format!("https://{HOST}/jmap/download/{{accountId}}/{{blobId}}/{{name}}?accept={{type}}"), "uploadUrl": format!("https://{HOST}/jmap/upload/{{accountId}}/"),
            "eventSourceUrl": format!("https://{HOST}/jmap/eventsource/?types={{types}}&closeafter={{closeafter}}&ping={{ping}}"), "state": STATE});
        Answer::new(200, session.to_string())
    };
    let api = move |seen: &Seen| {
        if !bearer(seen) {
            return Answer::new(401, "{}");
        }
        let Ok(asked) = serde_json::from_slice::<Value>(&seen.body) else { return Answer::new(400, "{}") };
        // RFC 8620 3.6.1: a capability the request needs and does not name is a request-level error.
        if !USING.iter().all(|cap| asked["using"].as_array().is_some_and(|using| using.iter().any(|u| u == cap))) {
            return Answer::new(400, json!({"type": "urn:ietf:params:jmap:error:unknownCapability", "status": 400}).to_string());
        }
        let call = &asked["methodCalls"][0];
        let (method, args, tag) = (call[0].as_str().unwrap_or(""), &call[1], call[2].clone());
        let error = |kind: &str| Answer::new(200, json!({"methodResponses": [["error", {"type": kind}, tag]], "sessionState": STATE}).to_string());
        // A registry call on an account the login is no member of: `forbidden` (by the second reader's citation of
        // release 0.16.0 `crates/jmap/src/api/auth.rs` 31-39, not read by this run).
        if args["accountId"] != MANAGER {
            return error("forbidden");
        }
        let mut held = accounts.lock().unwrap();
        // Upstream `crates/jmap/src/registry/query.rs` 252-261, 303-317: the query state is the initial state `n`
        // (`crates/jmap-proto/src/types/state.rs` 127-129). The asked `limit` is honoured up to `QUERY_AT_MOST`; a
        // clamped page names its effective `limit`. No `canCalculateChanges` is invented (MED 17 of the third reading).
        let query = |ids: Vec<String>| {
            let asked = args["limit"].as_u64().map_or(QUERY_AT_MOST, |l| l as usize);
            let mut page = json!({"accountId": MANAGER, "queryState": "n", "position": 0, "ids": ids.into_iter().take(asked.min(QUERY_AT_MOST)).collect::<Vec<_>>()});
            if asked > QUERY_AT_MOST {
                page["limit"] = json!(QUERY_AT_MOST);
            }
            page
        };
        // Upstream `crates/jmap/src/registry/get.rs` 74-87: no state is given; the asked properties are projected.
        let get = |found: Vec<Value>| {
            let missing: Vec<&Value> = args["ids"].as_array().into_iter().flatten().filter(|id| !found.iter().any(|f| &f["id"] == *id)).collect();
            json!({"accountId": MANAGER, "list": found.into_iter().map(|f| projected(f, &args["properties"])).collect::<Vec<_>>(), "notFound": missing})
        };
        let domain = json!({"id": "d1", "name": DOMAIN, "isEnabled": true, "catchAllAddress": null, "memberTenantId": null});
        let asked_ids = |id: &str| args["ids"].as_array().into_iter().flatten().any(|a| a == id);
        // LOW of the third reading: a get with no `ids` reads the whole registry at the server; the pack always names
        // its ids, so a get without them is a fixture failure here, not a simulated empty lookup.
        if method.ends_with("/get") && !args["ids"].is_array() {
            return Answer::new(500, "not a route of this stand-in: the pack names the ids of every get");
        }
        let result = match method {
            "x:Domain/query" if args["filter"]["name"].as_str().is_some_and(|name| name != DOMAIN) => query(Vec::new()),
            "x:Domain/query" => query(vec!["d1".into()]),
            "x:Domain/get" => get(if asked_ids("d1") { vec![domain] } else { Vec::new() }),
            "x:Account/query" => query(held.0.iter().filter(|(_, n, d)| args["filter"]["name"] == n.as_str() && args["filter"]["domainId"] == d.as_str()).map(|(id, ..)| id.clone()).collect()),
            "x:Account/get" => get(held.0.iter().filter(|(id, ..)| asked_ids(id)).map(|(id, n, d)| json!({"id": id, "name": n, "domainId": d, "@type": "User", "memberTenantId": null})).collect()),
            "x:Account/set" if args.get("create").is_some() && args.get("update").is_none() && args.get("destroy").is_none() => {
                // The one creation of the make, under the creation id the pack made from the request's key.
                let Some((creation, made)) = args["create"].as_object().and_then(|c| c.iter().next()) else { return error("invalidArguments") };
                let (name, domain_id) = (made["name"].as_str().unwrap_or(""), made["domainId"].as_str().unwrap_or(""));
                // By the second reader's citation of upstream `crates/jmap/src/registry/set.rs` 294-309, 618-650 and
                // 869-879 (not read by this run, and no answer of the release was captured): each invalid property is
                // named on its own; the name and the domain are one unique key, and a conflict is
                // `primaryKeyViolation` naming the standing object and the key's properties.
                let invalid = |property: &str| json!({"accountId": MANAGER, "notCreated": {creation: {"type": "invalidProperties", "properties": [property]}}});
                if made["@type"] != "User" {
                    invalid("@type")
                } else if domain_id != "d1" {
                    invalid("domainId")
                } else if name.is_empty() {
                    invalid("name")
                } else if let Some((standing, ..)) = held.0.iter().find(|(_, n, d)| n == name && d == domain_id) {
                    json!({"accountId": MANAGER, "notCreated": {creation: {"type": "primaryKeyViolation", "objectId": standing, "properties": ["name", "domainId"]}}})
                } else {
                    let id = format!("a{}", held.0.len() + 1);
                    held.0.push((id.clone(), name.to_string(), domain_id.to_string()));
                    if lose_the_makes_answer {
                        return Answer::as_written(Vec::new());
                    }
                    json!({"accountId": MANAGER, "created": {creation: {"id": id}}})
                }
            }
            "x:Account/set" => return Answer::new(500, "not a route of this stand-in: the pack sends no update and no destroy"),
            _ => return error("unknownMethod"),
        };
        Answer::new(200, json!({"methodResponses": [[method, result, tag]], "sessionState": STATE}).to_string())
    };
    let api_slashed = api.clone();
    // Upstream `crates/http/src/request.rs` 67-85: the interface is routed with and without the final slash.
    Service::start(vec![Route::new("GET", "/.well-known/jmap", well_known), Route::new("GET", "/jmap/session", session), Route::new("POST", "/jmap", api), Route::new("POST", "/jmap/", api_slashed)])
}
