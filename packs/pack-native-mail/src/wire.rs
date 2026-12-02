// PORTED FROM crates/oneiron/src/channel_identity_provider/stalwart.rs and native_mail.rs @ fc850abbb26
//! The server's interface as values: the requests the entries build and the reading of the answers. Pure.
//! The shapes are the old driver's for the server's 0.16 JMAP interface: one session resource, then every method
//! as a POST to the session's `apiUrl` with the method in the JSON body. The server's key is never here: a request
//! names the handle of its kept login and the broker places the value.

use core_pack_api::FarAnswer;
use core_pack_api::RequestFrame;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::secret::Destination;
use core_pack_api::outside::LoginUse;
use serde_json::{Value, json};

/// The server's own session resource (RFC 8620, 2.2). The old driver asked the configured session address and
/// followed no redirect (old `stalwart.rs` 141-155); the server's `/.well-known/jmap` answers a redirect to this
/// path (server release 0.16.0, `crates/http/src/request.rs`), so it is asked directly and no redirect is followed
/// with the kept login. The host is the Setting.
pub const SESSION_PATH: &str = "/jmap/session";
const CORE: &str = "urn:ietf:params:jmap:core";
const MAIL: &str = "urn:ietf:params:jmap:mail";
const SUBMISSION: &str = "urn:ietf:params:jmap:submission";
const STALWART: &str = "urn:stalwart:jmap";
/// The capabilities a session must offer, and the `using` of every call, in the old driver's order.
pub const USING: [&str; 4] = [CORE, MAIL, SUBMISSION, STALWART];
/// The tag of the one method call of a request (old `"mail"`).
const CALL_TAG: &str = "mail";
/// The longest reference this pack hands back (old `native_mail.rs` 305-309: a receipt over 512 bytes was refused).
pub const REFERENCE_AT_MOST: usize = 512;
/// The most domains one query reads: a server that answers this many may hold another eligible one (MED 5).
const DOMAINS_AT_MOST: usize = 16;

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
    /// The server's list does not hold exactly one eligible domain, or it is not the asked one.
    DomainUnfit,
    /// The address is not on the domain, or names another identity's derived mailbox.
    AddressUnfit,
    /// The account answered is not the user account of that name on that domain, outside any tenant.
    AccountUnfit,
    /// A report of the server's host is older than one already told (old `reputation.rs` 210-219).
    Stale,
    /// A report's observation was told before with other counts (old `reputation.rs` 241-245).
    Reused,
    /// A report's observation was erased (old `reputation.rs` 236-240).
    Erased,
    /// A report names no verified evidence of the host (old `reputation.rs` 178-184).
    NoEvidence,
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
            Fault::Stale => "stale",
            Fault::Reused => "reused",
            Fault::Erased => "erased",
            Fault::NoEvidence => "no_evidence",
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

/// The path of the interface, read from the server's own session answer: joined to the session's address and kept
/// only on its origin, with no user part (old `connect`: `session_url.join(apiUrl)`, `require_same_origin`), by the
/// URL library the old driver's client used. The session's address is `https://<server>/jmap/session`: the old
/// driver's loopback `http` exception has no place here, the host is a Setting. A query or a fragment is refused: a
/// request frame carries a path, and the old driver never sent one.
pub fn api_path(server: &str, answer: &FarAnswer) -> Result<String, Fault> {
    let session = read_json(answer)?;
    if !USING.iter().all(|cap| session.get("capabilities").and_then(|caps| caps.get(*cap)).is_some()) {
        return Err(Fault::NoCapability);
    }
    let base = url::Url::parse(&format!("https://{server}{SESSION_PATH}")).map_err(|_| Fault::OtherOrigin)?;
    let api = base.join(text(&session, "apiUrl")?).map_err(|_| Fault::OtherOrigin)?;
    if api.origin() != base.origin() || !api.username().is_empty() || api.password().is_some() || api.query().is_some() || api.fragment().is_some() {
        return Err(Fault::OtherOrigin);
    }
    // The old `connect` refused a session with no download address, though only the fetch (`mail`'s) uses it.
    text(&session, "downloadUrl")?;
    // The server routes its interface with and without the final slash (release 0.16.0, `crates/http/src/request.rs`);
    // the path is sent without it (NMAIL-PATH-SLASH, light: it bites a server that takes the slashed path alone).
    let path = api.path();
    Ok(path.strip_suffix('/').filter(|p| !p.is_empty()).unwrap_or(path).to_string())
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

/// The server's domains (the old driver was handed the instance's one domain and its id, old `stalwart.rs` 202-209;
/// no place names it here, so the server's own list must hold exactly one eligible domain).
pub fn domain_query() -> (&'static str, Value) {
    ("x:Domain/query", json!({ "accountId": "0", "limit": DOMAINS_AT_MOST }))
}

/// The domains read back, with the properties the old `check_domain` read.
pub fn domain_get(ids: &[String]) -> (&'static str, Value) {
    ("x:Domain/get", json!({ "accountId": "0", "ids": ids, "properties": ["id", "name", "isEnabled", "catchAllAddress", "memberTenantId"] }))
}

/// The ids a domain query answered, when fewer than the query's limit (so no domain is left unread).
pub fn domain_ids(result: &Value) -> Result<Vec<String>, Fault> {
    let ids = result.get("ids").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    let ids: Vec<String> = ids.iter().map(|id| id.as_str().filter(|id| !id.is_empty()).map(str::to_string).ok_or(Fault::Unreadable)).collect::<Result<_, _>>()?;
    if ids.is_empty() || ids.len() >= DOMAINS_AT_MOST { Err(Fault::DomainUnfit) } else { Ok(ids) }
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

// The old driver sent no close (old `stalwart.rs` builds `x:Account/set` with `create` only), and no property of the
// server's account that closes it and keeps its mail is shown by the old code: no close is built (`release` answers
// `identity.not_offered`).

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
        [id] => id.as_str().filter(|id| !id.is_empty()).map(|id| Some(id.to_string())).ok_or(Fault::Unreadable),
        _ => Err(Fault::AccountUnfit),
    }
}

/// The domain fits (old `check_domain`, old `mailbox_local_part`'s managed domain): of the server's list exactly ONE
/// is eligible (enabled, no catch-all, of no tenant), and it is the asked domain by its exact name. Its id.
pub fn domain_fits(result: &Value, domain: &str) -> Result<String, Fault> {
    let list = result.get("list").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    let eligible = |d: &&Value| d.get("isEnabled").and_then(Value::as_bool) == Some(true) && d.get("catchAllAddress").is_none_or(Value::is_null) && d.get("memberTenantId").is_none_or(Value::is_null);
    match list.iter().filter(eligible).collect::<Vec<_>>().as_slice() {
        [one] if one.get("name").and_then(Value::as_str) == Some(domain) => text(one, "id").map(str::to_string),
        _ => Err(Fault::DomainUnfit),
    }
}

/// The account fits (old `mailbox`): exactly one, the name, the domain, a user, of no tenant.
pub fn account_fits(result: &Value, name: &str, domain_id: &str) -> Result<(), Fault> {
    let list = result.get("list").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    let fits = |a: &Value| a.get("name").and_then(Value::as_str) == Some(name) && a.get("domainId").and_then(Value::as_str) == Some(domain_id) && a.get("@type").and_then(Value::as_str) == Some("User") && a.get("memberTenantId").is_none_or(Value::is_null);
    if list.len() == 1 && fits(&list[0]) { Ok(()) } else { Err(Fault::AccountUnfit) }
}

/// The local part and the domain of a mailbox address, as the old `split_email_address`, `normalize_domain` and
/// `mailbox_local_part` read it: one `@` and at most 254 bytes; a local part of at most 64 bytes of `a-z0-9-._+`,
/// in lower case (so `Agent@` and `agent@` name ONE account); a domain trimmed of its final dots, in lower case, at
/// most 253 bytes of `a-z0-9-.`, no empty label and none that starts or ends with `-`. A local part of the derived
/// form `mail-<32 hex>` must be `identity`'s own (`derived_local_part`), so no identity takes another's mailbox.
pub fn mailbox_parts(address: &str, identity: Id) -> Result<(String, String), Fault> {
    let address = address.trim();
    let (local, domain) = address.split_once('@').ok_or(Fault::AddressUnfit)?;
    let (local, domain) = (local.to_ascii_lowercase(), domain.trim().trim_end_matches('.').to_ascii_lowercase());
    let local_fits = !local.is_empty() && local.len() <= 64 && local.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._+".contains(&b));
    let label_fits = |label: &str| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-') && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if address.len() > 254 || !local_fits || domain.is_empty() || domain.len() > 253 || !domain.split('.').all(label_fits) {
        return Err(Fault::AddressUnfit);
    }
    if let Some(hex) = local.strip_prefix("mail-")
        && hex.len() == DERIVED_HEX
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
        && local != derived_local_part(identity)
    {
        return Err(Fault::AddressUnfit);
    }
    Ok((local, domain))
}

/// Hex digits of a derived local part: the old `EntityId` was 16 bytes (old `native_mail.rs` `mailbox_local_part`).
const DERIVED_HEX: usize = 32;

/// The local part this pack derives for an identity (old `address_for_identity`: `mail-<id>`): the first 16 bytes of
/// the id's hash, so `mail-` and 32 hex digits stay inside the 64 bytes of a local part (RFC 5321, 4.5.3.1.1).
pub fn derived_local_part(identity: Id) -> String {
    format!("mail-{}", core_pack_api::base::hex::encode(&identity.as_bytes()[..DERIVED_HEX / 2]))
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
