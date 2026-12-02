//! The stand-in mail server on loopback: it speaks the subset of the server's JMAP interface the pack uses (the
//! session resource, `x:Domain/query`, `x:Domain/get`, `x:Account/query`, `x:Account/get`, `x:Account/set` with
//! `create` and `update`), in the JSON shapes the old driver read. It checks the path, the method in the body and
//! the bearer, and refuses what the real one refuses (401 with no bearer; an unknown method answers JMAP's
//! `error` / `unknownMethod`). Every account made is counted.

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
        Answer::new(200, json!({"capabilities": caps, "apiUrl": format!("https://{HOST}/jmap/"), "downloadUrl": "/jmap/download/{accountId}/{blobId}/{name}?type={type}"}).to_string())
    };
    let api = move |seen: &Seen| {
        if !bearer(seen) { return Answer::new(401, "{}"); }
        let Ok(asked) = serde_json::from_slice::<Value>(&seen.body) else { return Answer::new(400, "{}") };
        let call = &asked["methodCalls"][0];
        let (method, args, tag) = (call[0].as_str().unwrap_or(""), &call[1], call[2].clone());
        let mut held = accounts.lock().unwrap();
        let result = match method {
            "x:Domain/query" if args["filter"]["name"] == DOMAIN => json!({"ids": ["d1"]}),
            "x:Domain/query" => json!({"ids": []}),
            "x:Domain/get" => json!({"list": [{"id": "d1", "name": DOMAIN, "isEnabled": true, "catchAllAddress": null, "memberTenantId": null}]}),
            "x:Account/query" => json!({"ids": held.0.iter().filter(|(_, n)| args["filter"]["name"] == n.as_str()).map(|(id, _)| id.clone()).collect::<Vec<_>>()}),
            "x:Account/get" => json!({"list": held.0.iter().filter(|(id, _)| args["ids"][0] == id.as_str()).map(|(id, n)| json!({"id": id, "name": n, "domainId": "d1", "@type": "User", "memberTenantId": null})).collect::<Vec<_>>()}),
            "x:Account/set" if args.get("destroy").is_some() => return Answer::new(500, "a destroy reached the stand-in"),
            "x:Account/set" if args.get("create").is_some() => {
                let id = format!("a{}", held.0.len() + 1);
                held.0.push((id.clone(), args["create"]["mailbox"]["name"].as_str().unwrap_or("").to_string()));
                json!({"created": {"mailbox": {"id": id}}})
            }
            "x:Account/set" => json!({"updated": args["update"].as_object().map(|u| u.keys().map(|k| (k.clone(), Value::Null)).collect::<serde_json::Map<_, _>>()).unwrap_or_default()}),
            _ => return Answer::new(200, json!({"methodResponses": [["error", {"type": "unknownMethod"}, tag]]}).to_string()),
        };
        Answer::new(200, json!({"methodResponses": [[method, result, tag]]}).to_string())
    };
    Service::start(vec![Route::new("GET", "/.well-known/jmap", session), Route::new("POST", "/jmap/", api)])
}
