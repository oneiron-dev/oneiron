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
            "eventSourceUrl": format!("https://{HOST}/jmap/eventsource/?types={{types}}&closeafter={{closeafter}}&ping={{ping}}"), "state": "s0"});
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
        let error = |kind: &str| Answer::new(200, json!({"methodResponses": [["error", {"type": kind}, tag]], "sessionState": "s0"}).to_string());
        // A registry call on an account the login is no member of: `forbidden` (by the second reader's citation of
        // release 0.16.0 `crates/jmap/src/api/auth.rs` 31-39, not read by this run).
        if args["accountId"] != MANAGER {
            return error("forbidden");
        }
        let mut held = accounts.lock().unwrap();
        // Upstream `crates/jmap/src/registry/query.rs` 252-261, 303-317: the query state is the initial state `n`
        // (`crates/jmap-proto/src/types/state.rs` 127-129); `limit` is honoured.
        let query = |ids: Vec<String>| {
            let limit = args["limit"].as_u64().map_or(ids.len(), |l| l as usize);
            json!({"accountId": MANAGER, "queryState": "n", "canCalculateChanges": false, "position": 0, "ids": ids.into_iter().take(limit).collect::<Vec<_>>()})
        };
        // Upstream `crates/jmap/src/registry/get.rs` 74-87: no state is given; the asked properties are projected.
        let get = |found: Vec<Value>| {
            let missing: Vec<&Value> = args["ids"].as_array().into_iter().flatten().filter(|id| !found.iter().any(|f| &f["id"] == *id)).collect();
            json!({"accountId": MANAGER, "list": found.into_iter().map(|f| projected(f, &args["properties"])).collect::<Vec<_>>(), "notFound": missing})
        };
        let domain = json!({"id": "d1", "name": DOMAIN, "isEnabled": true, "catchAllAddress": null, "memberTenantId": null});
        let asked_ids = |id: &str| args["ids"].as_array().into_iter().flatten().any(|a| a == id);
        let result = match method {
            "x:Domain/query" if args["filter"]["name"].as_str().is_some_and(|name| name != DOMAIN) => query(Vec::new()),
            "x:Domain/query" => query(vec!["d1".into()]),
            "x:Domain/get" => get(if asked_ids("d1") { vec![domain] } else { Vec::new() }),
            "x:Account/query" => query(held.0.iter().filter(|(_, n, d)| args["filter"]["name"] == n.as_str() && args["filter"]["domainId"] == d.as_str()).map(|(id, ..)| id.clone()).collect()),
            "x:Account/get" => get(held.0.iter().filter(|(id, ..)| asked_ids(id)).map(|(id, n, d)| json!({"id": id, "name": n, "domainId": d, "@type": "User", "memberTenantId": null})).collect()),
            "x:Account/set" if args.get("create").is_some() && args.get("update").is_none() && args.get("destroy").is_none() => {
                let made = &args["create"]["mailbox"];
                let (name, domain_id) = (made["name"].as_str().unwrap_or(""), made["domainId"].as_str().unwrap_or(""));
                // Upstream `crates/jmap/src/registry/set.rs` 872-879: the name and the domain are one unique key;
                // a conflict is `primaryKeyViolation`. The states of the set are not read by the pack: left out.
                if made["@type"] != "User" || domain_id != "d1" || name.is_empty() {
                    json!({"accountId": MANAGER, "notCreated": {"mailbox": {"type": "invalidProperties", "properties": ["@type", "domainId", "name"]}}})
                } else if held.0.iter().any(|(_, n, d)| n == name && d == domain_id) {
                    json!({"accountId": MANAGER, "notCreated": {"mailbox": {"type": "primaryKeyViolation"}}})
                } else {
                    let id = format!("a{}", held.0.len() + 1);
                    held.0.push((id.clone(), name.to_string(), domain_id.to_string()));
                    json!({"accountId": MANAGER, "created": {"mailbox": {"id": id}}})
                }
            }
            "x:Account/set" => return Answer::new(500, "not a route of this stand-in: the pack sends no update and no destroy"),
            _ => return error("unknownMethod"),
        };
        Answer::new(200, json!({"methodResponses": [[method, result, tag]], "sessionState": "s0"}).to_string())
    };
    let api_slashed = api.clone();
    // Upstream `crates/http/src/request.rs` 67-85: the interface is routed with and without the final slash.
    Service::start(vec![Route::new("GET", "/.well-known/jmap", well_known), Route::new("GET", "/jmap/session", session), Route::new("POST", "/jmap", api), Route::new("POST", "/jmap/", api_slashed)])
}
