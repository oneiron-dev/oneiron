//! The stand-in mail server on loopback: it speaks the subset of the server's JMAP interface the pack uses (the
//! session resource, `x:Domain/query`, `x:Domain/get`, `x:Account/query`, `x:Account/get`, `x:Account/set` with
//! `create`). Shapes: the old driver's requests and what it read of the answers (old `stalwart.rs`), in the envelopes
//! of RFC 8620 (session 2; `/get` 5.1; `/set` 5.3; `/query` 5.5). It checks the path, the method in the body and the
//! bearer, and refuses what the real one refuses: 401 with no bearer; an unknown method is JMAP's `unknownMethod`; a
//! second create of a name that stands is `notCreated` (the server's name and domain are unique; RFC 8620's
//! `alreadyExists` is the word here, the server's own type is not read by the pack); an update of a property the
//! account does not have is `notUpdated` `invalidProperties` (RFC 8620, 5.3), never echoed as updated. Every
//! account made is counted.

use proofs_host::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

pub const HOST: &str = "mail.example.test";
pub const DOMAIN: &str = "example.test";
/// The made-up key of the server; the test binds it and scans for it.
pub const KEY: &str = "stand-in-token-0001";

#[derive(Default)]
pub struct Accounts(pub Vec<(String, String)>);

pub fn start(accounts: Arc<Mutex<Accounts>>) -> Service {
    let bearer = |seen: &Seen| seen.headers.iter().any(|(n, v)| n.eq_ignore_ascii_case("authorization") && v == &format!("Bearer {KEY}"));
    let session = move |seen: &Seen| {
        if !bearer(seen) { return Answer::new(401, "{}"); }
        let caps = json!({"urn:ietf:params:jmap:core": {}, "urn:ietf:params:jmap:mail": {}, "urn:ietf:params:jmap:submission": {}, "urn:stalwart:jmap": {}});
        let session = json!({"capabilities": caps, "accounts": {}, "primaryAccounts": {}, "username": "stand-in-admin", "apiUrl": format!("https://{HOST}/jmap/"),
            "downloadUrl": format!("https://{HOST}/jmap/download/{{accountId}}/{{blobId}}/{{name}}?accept={{type}}"), "uploadUrl": format!("https://{HOST}/jmap/upload/{{accountId}}/"),
            "eventSourceUrl": format!("https://{HOST}/jmap/eventsource/?types={{types}}&closeafter={{closeafter}}&ping={{ping}}"), "state": "s0"});
        Answer::new(200, session.to_string())
    };
    let api = move |seen: &Seen| {
        if !bearer(seen) { return Answer::new(401, "{}"); }
        let Ok(asked) = serde_json::from_slice::<Value>(&seen.body) else { return Answer::new(400, "{}") };
        let call = &asked["methodCalls"][0];
        let (method, args, tag) = (call[0].as_str().unwrap_or(""), &call[1], call[2].clone());
        let mut held = accounts.lock().unwrap();
        let query = |ids: Vec<String>| json!({"accountId": "0", "queryState": "q0", "canCalculateChanges": false, "position": 0, "ids": ids});
        let get = |found: Vec<Value>, asked: &Value| {
            let missing: Vec<&Value> = asked.as_array().into_iter().flatten().filter(|id| !found.iter().any(|f| &f["id"] == *id)).collect();
            json!({"accountId": "0", "state": "g0", "list": found, "notFound": missing})
        };
        let domain = json!({"id": "d1", "name": DOMAIN, "isEnabled": true, "catchAllAddress": null, "memberTenantId": null});
        let result = match method {
            "x:Domain/query" if args["filter"]["name"] == DOMAIN => query(vec!["d1".into()]),
            "x:Domain/query" => query(Vec::new()),
            "x:Domain/get" => get(args["ids"].as_array().into_iter().flatten().filter(|id| *id == "d1").map(|_| domain.clone()).collect(), &args["ids"]),
            "x:Account/query" if args["filter"]["domainId"] != "d1" => query(Vec::new()),
            "x:Account/query" => query(held.0.iter().filter(|(_, n)| args["filter"]["name"] == n.as_str()).map(|(id, _)| id.clone()).collect()),
            "x:Account/get" => get(held.0.iter().filter(|(id, _)| args["ids"].as_array().into_iter().flatten().any(|a| a == id.as_str())).map(|(id, n)| json!({"id": id, "name": n, "domainId": "d1", "@type": "User", "memberTenantId": null})).collect(), &args["ids"]),
            "x:Account/set" if args.get("destroy").is_some() => return Answer::new(500, "a destroy reached the stand-in"),
            "x:Account/set" if args.get("create").is_some() => {
                let name = args["create"]["mailbox"]["name"].as_str().unwrap_or("").to_string();
                if held.0.iter().any(|(_, n)| n == &name) {
                    json!({"accountId": "0", "oldState": "g0", "newState": "g0", "notCreated": {"mailbox": {"type": "alreadyExists"}}})
                } else {
                    let id = format!("a{}", held.0.len() + 1);
                    held.0.push((id.clone(), name));
                    json!({"accountId": "0", "oldState": "g0", "newState": "g1", "created": {"mailbox": {"id": id}}})
                }
            }
            "x:Account/set" => json!({"accountId": "0", "oldState": "g0", "newState": "g0", "notUpdated": args["update"].as_object().map(|u| u.keys().map(|k| (k.clone(), json!({"type": "invalidProperties"}))).collect::<serde_json::Map<_, _>>()).unwrap_or_default()}),
            _ => return Answer::new(200, json!({"methodResponses": [["error", {"type": "unknownMethod"}, tag]]}).to_string()),
        };
        Answer::new(200, json!({"methodResponses": [[method, result, tag]], "sessionState": "s0"}).to_string())
    };
    Service::start(vec![Route::new("GET", "/.well-known/jmap", session), Route::new("POST", "/jmap/", api)])
}
