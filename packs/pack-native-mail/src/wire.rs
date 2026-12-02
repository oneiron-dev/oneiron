// PORTED FROM crates/oneiron/src/channel_identity_provider/stalwart.rs and native_mail.rs @ fc850abbb26
//! The server's interface as values: the requests the entries build and the reading of the answers. Pure.
//! The shapes are the old driver's for the server's 0.16 JMAP interface: one session resource, then every method
//! as a POST to the session's `apiUrl` with the method in the JSON body. The server's key is never here: a request
//! names the handle of its kept login and the broker places the value.

use core_pack_api::FarAnswer;
use core_pack_api::RequestFrame;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::secret::{Destination, RequestClass};
use core_pack_api::outside::LoginUse;
use serde_json::{Value, json};

/// The session resource of a JMAP server (RFC 8620, 2.2). The old driver was handed the whole session address;
/// here the host is the Setting and the path is the standard one.
pub const SESSION_PATH: &str = "/.well-known/jmap";
const CORE: &str = "urn:ietf:params:jmap:core";
const MAIL: &str = "urn:ietf:params:jmap:mail";
const SUBMISSION: &str = "urn:ietf:params:jmap:submission";
const STALWART: &str = "urn:stalwart:jmap";
/// The capabilities a session must offer, and the `using` of every call, in the old driver's order.
pub const USING: [&str; 4] = [CORE, MAIL, SUBMISSION, STALWART];
/// The tag of the one method call of a request (old `"mail"`).
const CALL_TAG: &str = "mail";
/// The class every request of this wire takes once a row can be written (G27): the strictest method used.
pub const STRICTEST_CLASS: RequestClass = RequestClass::Write;
/// The methods this wire builds. No method that destroys (`x:Account/set` with `destroy`) is among them.
pub const METHODS: [&str; 5] = ["x:Domain/query", "x:Domain/get", "x:Account/query", "x:Account/get", "x:Account/set"];
/// The longest id the server may answer for an account or a domain (old: a receipt over 512 bytes was refused).
const ID_AT_MOST: usize = 256;

/// Why a request could not be built or an answer did not read: one word, the `reason` of `Failed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The server is passing through a state (5xx, 429): a later call may not meet it.
    Unavailable,
    /// The server refused the request (another status that is not a success).
    Refused,
    /// The answer is not the interface's form.
    Unreadable,
    /// The session lacks a capability the pack needs.
    NoCapability,
    /// The session's `apiUrl` leaves the server's origin.
    OtherOrigin,
    /// The domain is absent, ambiguous, disabled, a catch-all, or a tenant's.
    DomainUnfit,
    /// The address is not on the domain, or names another identity's derived mailbox.
    AddressUnfit,
    /// The account answered is not the user account of that name on that domain, outside any tenant.
    AccountUnfit,
}

impl Fault {
    pub fn word(self) -> &'static str {
        match self {
            Fault::Unavailable => "unavailable",
            Fault::Refused => "refused",
            Fault::Unreadable => "unreadable",
            Fault::NoCapability => "no_capability",
            Fault::OtherOrigin => "other_origin",
            Fault::DomainUnfit => "domain_unfit",
            Fault::AddressUnfit => "address_unfit",
            Fault::AccountUnfit => "account_unfit",
        }
    }
}

/// The kept login of the server at `server`: its handle, its account, and the one host it may be sent to.
pub fn login_of(server: &str) -> LoginUse {
    let handle = crate::server_login(server);
    LoginUse { login: handle, account: handle, destination: Destination { host: server.trim().to_ascii_lowercase(), subdomains: false } }
}

/// The session request: the first read of every operation.
pub fn session(server: &str) -> RequestFrame {
    RequestFrame { host: server.into(), method: "GET".into(), path: SESSION_PATH.into(), login: Some(login_of(server)), ..RequestFrame::default() }
}

/// The path of the interface, read from the server's own session answer and kept only on the same origin (old
/// `connect`, `require_same_origin`): a path on this host, or an `https` address of exactly this host with no
/// user part. A query or a fragment is refused: the path must be one a row can sort.
pub fn api_path(server: &str, answer: &FarAnswer) -> Result<String, Fault> {
    let session = read_json(answer)?;
    if !USING.iter().all(|cap| session.get("capabilities").and_then(|caps| caps.get(*cap)).is_some()) {
        return Err(Fault::NoCapability);
    }
    let api = text(&session, "apiUrl")?;
    let path = match api.strip_prefix("https://") {
        Some(rest) => {
            let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            let authority = authority.strip_suffix(":443").unwrap_or(authority);
            if authority.contains('@') || !authority.eq_ignore_ascii_case(server) {
                return Err(Fault::OtherOrigin);
            }
            path
        }
        None if api.starts_with('/') && !api.starts_with("//") => api,
        None => return Err(Fault::OtherOrigin),
    };
    if path.is_empty() || path.contains(['?', '#']) {
        return Err(Fault::OtherOrigin);
    }
    Ok(path.to_string())
}

/// One JMAP method call, as the old `raw_call` built it.
pub fn call(server: &str, api_path: &str, method: &str, arguments: Value) -> RequestFrame {
    let body = json!({ "using": USING, "methodCalls": [[method, arguments, CALL_TAG]] });
    RequestFrame {
        host: server.into(),
        method: "POST".into(),
        path: api_path.into(),
        headers: vec![("content-type".into(), "application/json".into())],
        body: serde_json::to_vec(&body).expect("a JSON value encodes"),
        login: Some(login_of(server)),
        ..RequestFrame::default()
    }
}

/// The domain looked for by its name (the old driver was handed its id; here it is found).
pub fn domain_query(domain: &str) -> (&'static str, Value) {
    ("x:Domain/query", json!({ "accountId": "0", "filter": { "name": domain }, "limit": 2 }))
}

/// The domain read back, with the properties the old `check_domain` read.
pub fn domain_get(domain_id: &str) -> (&'static str, Value) {
    ("x:Domain/get", json!({ "accountId": "0", "ids": [domain_id], "properties": ["id", "name", "isEnabled", "catchAllAddress", "memberTenantId"] }))
}

/// The account looked for by its name on the domain (old `mailbox`, `provision_mailbox`).
pub fn account_query(name: &str, domain_id: &str) -> (&'static str, Value) {
    ("x:Account/query", json!({ "accountId": "0", "filter": { "name": name, "domainId": domain_id }, "limit": 2 }))
}

/// The account read back (old `mailbox`).
pub fn account_get(account_id: &str) -> (&'static str, Value) {
    ("x:Account/get", json!({ "accountId": "0", "ids": [account_id], "properties": ["id", "name", "domainId", "@type", "memberTenantId"] }))
}

/// The make of the account, as the old `provision_mailbox` sent it. No mailbox password: the server's key acts
/// for the account; the agent never receives a credential.
pub fn account_make(name: &str, domain_id: &str) -> (&'static str, Value) {
    ("x:Account/set", json!({ "accountId": "0", "create": { "mailbox": { "@type": "User", "name": name, "domainId": domain_id } } }))
}

/// The close of the account: it is disabled and keeps its mail. The old engine had no close; the property is the
/// one the domain carries (`isEnabled`).
// CHOICE[nmail-4]: a release closes and never deletes (the brief, section 9, "What I doubt"; the design lists the delete as not used).
pub fn account_close(account_id: &str) -> (&'static str, Value) {
    ("x:Account/set", json!({ "accountId": "0", "update": { account_id: { "isEnabled": false } } }))
}

/// The result of the one method call of an answer (old `method_result`, `read_response`, `refused`).
pub fn method_result(answer: &FarAnswer, method: &str) -> Result<Value, Fault> {
    let reply = read_json(answer)?;
    let responses = reply.get("methodResponses").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    let response = responses.iter().find(|r| r.get(2).and_then(Value::as_str) == Some(CALL_TAG)).ok_or(Fault::Unreadable)?;
    if response.get(0).and_then(Value::as_str) != Some(method) {
        return Err(Fault::Refused);
    }
    response.get(1).filter(|v| v.is_object()).cloned().ok_or(Fault::Unreadable)
}

/// The one id a query answered: none, or the id (old: "absent or ambiguous" for two).
pub fn one_id(result: &Value) -> Result<Option<String>, Fault> {
    let ids = result.get("ids").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    match ids.as_slice() {
        [] => Ok(None),
        [id] => id.as_str().filter(|id| !id.is_empty() && id.len() <= ID_AT_MOST).map(|id| Some(id.to_string())).ok_or(Fault::Unreadable),
        _ => Err(Fault::AccountUnfit),
    }
}

/// The domain fits (old `check_domain`): exactly one, the exact name, enabled, no catch-all, of no tenant.
pub fn domain_fits(result: &Value, domain: &str) -> Result<(), Fault> {
    let list = result.get("list").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    let fits = |d: &Value| d.get("name").and_then(Value::as_str) == Some(domain) && d.get("isEnabled").and_then(Value::as_bool) == Some(true) && d.get("catchAllAddress").is_none_or(Value::is_null) && d.get("memberTenantId").is_none_or(Value::is_null);
    if list.len() == 1 && fits(&list[0]) { Ok(()) } else { Err(Fault::DomainUnfit) }
}

/// The account fits (old `mailbox`): exactly one, the name, the domain, a user, of no tenant.
pub fn account_fits(result: &Value, name: &str, domain_id: &str) -> Result<(), Fault> {
    let list = result.get("list").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    let fits = |a: &Value| a.get("name").and_then(Value::as_str) == Some(name) && a.get("domainId").and_then(Value::as_str) == Some(domain_id) && a.get("@type").and_then(Value::as_str) == Some("User") && a.get("memberTenantId").is_none_or(Value::is_null);
    if list.len() == 1 && fits(&list[0]) { Ok(()) } else { Err(Fault::AccountUnfit) }
}

/// The make answered the account it made (old: `/created/mailbox/id`, else "refused").
pub fn made_id(result: &Value) -> Result<String, Fault> {
    result.pointer("/created/mailbox/id").and_then(Value::as_str).filter(|id| !id.is_empty() && id.len() <= ID_AT_MOST).map(str::to_string).ok_or(Fault::Refused)
}

/// The close was taken: the account id is among `updated`.
pub fn closed(result: &Value, account_id: &str) -> Result<(), Fault> {
    result.get("updated").and_then(Value::as_object).filter(|u| u.contains_key(account_id)).map(|_| ()).ok_or(Fault::Refused)
}

/// The local part and the domain of a mailbox address (old `mailbox_local_part`, `split_email_address`): the
/// domain in lower case; a local part of the derived `mail-<id>` form must name `identity` itself, so no identity
/// takes another's derived mailbox.
pub fn mailbox_parts(address: &str, identity: Id) -> Result<(String, String), Fault> {
    let (local, domain) = address.trim().rsplit_once('@').ok_or(Fault::AddressUnfit)?;
    let domain = domain.to_ascii_lowercase();
    let local_fits = !local.is_empty() && local.len() <= 64 && !local.starts_with('.') && !local.ends_with('.') && local.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b));
    let domain_fits = !domain.is_empty() && domain.len() <= 253 && domain.split('.').all(|label| !label.is_empty() && label.len() <= 63 && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    if !local_fits || !domain_fits {
        return Err(Fault::AddressUnfit);
    }
    let own = identity.to_hex();
    if let Some(hex) = local.strip_prefix("mail-")
        && hex.len() == own.len()
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
        && !hex.eq_ignore_ascii_case(&own)
    {
        return Err(Fault::AddressUnfit);
    }
    Ok((local.to_string(), domain))
}

fn read_json(answer: &FarAnswer) -> Result<Value, Fault> {
    match answer.status {
        200..=299 => serde_json::from_slice(&answer.body).map_err(|_| Fault::Unreadable),
        429 | 500..=599 => Err(Fault::Unavailable),
        _ => Err(Fault::Refused),
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, Fault> {
    value.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or(Fault::Unreadable)
}
