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
/// The interface's path as the server's release 0.16.0 names it in the session (`apiUrl`: `/jmap/`), without its
/// final slash (`interface`): the one path of the pack's declared POST row.
pub const API_PATH: &str = "/jmap";
const CORE: &str = "urn:ietf:params:jmap:core";
const MAIL: &str = "urn:ietf:params:jmap:mail";
const SUBMISSION: &str = "urn:ietf:params:jmap:submission";
const STALWART: &str = "urn:stalwart:jmap";
/// The `using` of every POST, in the old driver's order (old `stalwart.rs` `raw_call`).
pub const USING: [&str; 4] = [CORE, MAIL, SUBMISSION, STALWART];
/// The capabilities the session must list at its top level (the old driver's check, less the management one).
const SERVER_CAPABILITIES: [&str; 3] = [CORE, MAIL, SUBMISSION];
/// The management capability: the server lists it in the signed-in account's `accountCapabilities` and names that
/// account in `primaryAccounts`, NOT among the top-level `capabilities` (HIGH 1 of the third reading, by the second
/// reader's citation of the server's release 0.16.0 `crates/jmap/src/api/session.rs` 31-58 and 92-115, not read by
/// this run). The old driver looked for it at the top level (old `stalwart.rs` 157-167).
pub const MANAGEMENT: &str = STALWART;
/// The tag of the one method call of a request (old `"mail"`).
const CALL_TAG: &str = "mail";
/// The longest reference this pack hands back (old `native_mail.rs` 305-309: a receipt over 512 bytes was refused).
pub const REFERENCE_AT_MOST: usize = 512;
/// The most domains one query reads: a server that answers this many may hold another eligible one (MED 5).
const DOMAINS_AT_MOST: usize = 16;
/// The most accounts one query of a name reads: two is "absent or ambiguous" (old `stalwart.rs` `mailbox`).
const ACCOUNTS_AT_MOST: usize = 2;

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
    /// The login cannot manage accounts on this server: its session names no management account, or the server
    /// answers `forbidden` to a registry call on it.
    NotManager,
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
            Fault::NotManager => "not_manager",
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

/// The kept login `login` of the server at `server`: the kept value's id, the account its binding names (the handle
/// the pack derives from the host, `server_login`), and the one host it may be sent to.
pub fn login_of(server: &str, login: Id) -> LoginUse {
    LoginUse { login, account: crate::server_login(server), destination: Destination { host: server.trim().to_ascii_lowercase(), subdomains: false } }
}

/// The id of a kept login as `nativemail.login` holds it (the hex of its stored form); none for any other text.
pub fn login_id(text: &str) -> Option<Id> {
    core_pack_api::base::hex::decode::<33>(text.trim()).and_then(|stored| Id::from_stored(&stored))
}

/// The session request: the first read of every operation.
pub fn session(server: &str, login: Id) -> RequestFrame {
    RequestFrame { host: server.into(), method: "GET".into(), path: SESSION_PATH.into(), login: Some(login_of(server, login)), ..RequestFrame::default() }
}

/// What the session gives every later call: the interface's path and the management account of the signed-in login.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    pub path: String,
    /// The id the session names in `primaryAccounts` for the management capability: every registry call names it
    /// (HIGH 2 of the third reading: no literal id; the old driver sent `"0"`, old `stalwart.rs` 204 and 274-290).
    pub account: String,
}

/// The management account of the signed-in login: `primaryAccounts[MANAGEMENT]`, an account the session lists with
/// the management capability in its own `accountCapabilities` (RFC 8620 2, `accounts` and `primaryAccounts`).
fn management_account(session: &Value) -> Result<String, Fault> {
    let id = session.get("primaryAccounts").and_then(|p| p.get(MANAGEMENT)).and_then(Value::as_str).filter(|id| !id.is_empty()).ok_or(Fault::NotManager)?;
    let listed = session.get("accounts").and_then(|a| a.get(id)).and_then(|a| a.get("accountCapabilities")).and_then(|c| c.get(MANAGEMENT));
    listed.map(|_| id.to_string()).ok_or(Fault::NotManager)
}

/// The path of the interface, read from the server's own session answer: joined to the session's address and kept
/// only on its origin, with no user part (old `connect`: `session_url.join(apiUrl)`, `require_same_origin`), by the
/// URL library the old driver's client used. The session's address is `https://<server>/jmap/session`: the old
/// driver's loopback `http` exception has no place here, the host is a Setting. A query or a fragment is refused: a
/// request frame carries a path, and the old driver never sent one.
pub fn interface(server: &str, answer: &FarAnswer) -> Result<Interface, Fault> {
    let session = read_json(answer)?;
    if !SERVER_CAPABILITIES.iter().all(|cap| session.get("capabilities").and_then(|caps| caps.get(*cap)).is_some()) {
        return Err(Fault::NoCapability);
    }
    let account = management_account(&session)?;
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
    Ok(Interface { path: path.strip_suffix('/').filter(|p| !p.is_empty()).unwrap_or(path).to_string(), account })
}

/// One JMAP method call, as the old `raw_call` built it.
pub fn call(server: &str, login: Id, api_path: &str, method: &str, arguments: Value) -> RequestFrame {
    let body = json!({ "using": USING, "methodCalls": [[method, arguments, CALL_TAG]] });
    RequestFrame {
        host: server.into(),
        method: "POST".into(),
        path: api_path.into(),
        headers: vec![("content-type".into(), "application/json".into())],
        body: serde_json::to_vec(&body).expect("a JSON value encodes"),
        login: Some(login_of(server, login)),
        ..RequestFrame::default()
    }
}

/// The server's domains (the old driver was handed the instance's one domain and its id, old `stalwart.rs` 202-209;
/// no place names it here, so the server's own list must hold exactly one eligible domain).
pub fn domain_query(account: &str) -> (&'static str, Value) {
    ("x:Domain/query", json!({ "accountId": account, "limit": DOMAINS_AT_MOST }))
}

/// The domains read back, with the properties the old `check_domain` read.
pub fn domain_get(account: &str, ids: &[String]) -> (&'static str, Value) {
    ("x:Domain/get", json!({ "accountId": account, "ids": ids, "properties": ["id", "name", "isEnabled", "catchAllAddress", "memberTenantId"] }))
}

/// The ids of a query's page, only when the page is WHOLE: a page as long as the query's limit, or as long as the
/// lower `limit` the server answers when it clamps the asked one, or shorter than the `total` it answers, may be cut
/// short and is no list (MED 5; the clamp and its `limit` by the second reader's citation of the server's release
/// 0.16.0 `crates/jmap/src/api/query.rs` 33-65, not read by this run; `total`: RFC 8620 5.5). `cut`: the fault then.
fn whole_ids(result: &Value, asked: usize, cut: Fault) -> Result<Vec<String>, Fault> {
    let ids = result.get("ids").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    let ids: Vec<String> = ids.iter().map(|id| id.as_str().filter(|id| !id.is_empty()).map(str::to_string).ok_or(Fault::Unreadable)).collect::<Result<_, _>>()?;
    let limit = result.get("limit").and_then(Value::as_u64).map_or(asked, |l| asked.min(l as usize));
    let total = result.get("total").and_then(Value::as_u64).map(|t| t as usize);
    if ids.len() >= limit || total.is_some_and(|t| t > ids.len()) { Err(cut) } else { Ok(ids) }
}

/// The ids a domain query answered, when the page is whole and holds one or more (so no domain is left unread).
pub fn domain_ids(result: &Value) -> Result<Vec<String>, Fault> {
    let ids = whole_ids(result, DOMAINS_AT_MOST, Fault::DomainUnfit)?;
    if ids.is_empty() { Err(Fault::DomainUnfit) } else { Ok(ids) }
}

/// The account looked for by its name on the domain (old `mailbox`, `provision_mailbox`).
pub fn account_query(account: &str, name: &str, domain_id: &str) -> (&'static str, Value) {
    ("x:Account/query", json!({ "accountId": account, "filter": { "name": name, "domainId": domain_id }, "limit": ACCOUNTS_AT_MOST }))
}

/// The account read back (old `mailbox`).
pub fn account_get(account: &str, account_id: &str) -> (&'static str, Value) {
    ("x:Account/get", json!({ "accountId": account, "ids": [account_id], "properties": ["id", "name", "domainId", "@type", "memberTenantId"] }))
}

/// The make of the account, as the old `provision_mailbox` sent it. No mailbox password: the server's key acts
/// for the account; the agent never receives a credential. The creation id is made from the request's key (never a
/// clock), so the same request made twice sends the same bytes and the answer is bound to the request (MED 4).
pub fn account_make(account: &str, key: Id, name: &str, domain_id: &str) -> (&'static str, Value) {
    ("x:Account/set", json!({ "accountId": account, "create": { creation_id(key): { "@type": "User", "name": name, "domainId": domain_id } } }))
}

/// The creation id of the make: `m` and the make key's stored form in hex (67 characters; RFC 8620 5.3: an id of 1
/// to 255 characters of the URL-safe base64 alphabet). The WHOLE key: the outcome entry reads it back from the
/// server's answer and tells the offerer under it (`identity.provider.make_told`).
pub fn creation_id(key: Id) -> String {
    format!("m{}", core_pack_api::base::hex::encode(&key.to_stored()))
}

/// The make key a creation id of this wire names; none for any other text.
fn creation_key(text: &str) -> Option<Id> {
    text.strip_prefix('m').and_then(core_pack_api::base::hex::decode::<33>).and_then(|stored| Id::from_stored(&stored))
}

// The old driver sent no close (old `stalwart.rs` builds `x:Account/set` with `create` only), and no property of the
// server's account that closes it and keeps its mail is shown by the old code: no close is built (`release` answers
// `identity.not_offered`).

/// The far side's answer to the make, read (MED 7 of the third reading; old `stalwart.rs` 290-298): the set's
/// `created` must hold the ONE creation of the make, a creation id this wire makes (`m` and the make key), with its
/// account's id; a `notCreated` that holds it is the server's proof that nothing was made. The key is named only
/// then: an answer that names no creation of this wire (a set error, a status that is no success, bytes that do not
/// read) proves nothing either way and names no key.
pub fn make_read(answer: &FarAnswer) -> (Option<Id>, crate::forms::MakeRead) {
    use crate::forms::MakeRead;
    let result = match method_result(answer, "x:Account/set") {
        Ok(result) => result,
        Err(fault) => return (None, MakeRead::NotCreated { reason: fault.word().into() }),
    };
    let one = |field: &str| match result.get(field).and_then(Value::as_object).map(|m| m.iter().collect::<Vec<_>>()).as_deref() {
        Some([(key, value)]) => creation_key(key).map(|key| (key, (*value).clone())),
        _ => None,
    };
    if let Some((key, account)) = one("created").and_then(|(key, made)| made.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).map(|id| (key, id.to_string()))) {
        return (Some(key), MakeRead::Created { account });
    }
    match one("notCreated") {
        Some((key, error)) => (Some(key), MakeRead::NotCreated { reason: error.get("type").and_then(Value::as_str).unwrap_or(Fault::Unreadable.word()).into() }),
        None => (None, MakeRead::NotCreated { reason: Fault::Unreadable.word().into() }),
    }
}

/// The set error type of a creation refused because an object of that unique name already exists: an account
/// stands, so the make is never told as not made. The server's own type, as the second reading names it (not one of
/// RFC 8620 5.3's, not in the old code; the server's source was not read by this run).
pub const NAME_TAKEN: &str = "primaryKeyViolation";

/// The server's word when it refused this wire's one call as a whole: a method-level `error` for the call's tag of
/// any type but `serverPartialFail` (RFC 8620 3.6.2: with that one exception, a method that answers an error changed
/// nothing). None for anything else (a result, a partial failure, a status that is no success, bytes that do not
/// read): no proof either way.
pub fn call_refused(answer: &FarAnswer) -> Option<String> {
    let reply = read_json(answer).ok()?;
    let response = reply.get("methodResponses")?.as_array()?.iter().find(|r| r.get(2).and_then(Value::as_str) == Some(CALL_TAG))?;
    let word = response.get(1)?.get("type")?.as_str()?;
    (response.get(0)?.as_str()? == "error" && word != "serverPartialFail").then(|| word.to_string())
}

/// The result of the one method call of an answer (old `method_result`, `read_response`, `refused`).
pub fn method_result(answer: &FarAnswer, method: &str) -> Result<Value, Fault> {
    let reply = read_json(answer)?;
    let responses = reply.get("methodResponses").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    let response = responses.iter().find(|r| r.get(2).and_then(Value::as_str) == Some(CALL_TAG)).ok_or(Fault::Unreadable)?;
    if response.get(0).and_then(Value::as_str) != Some(method) {
        // A registry call on an account the login is no member of (and does not impersonate): `forbidden` (by the
        // second reader's citation of the server's release 0.16.0 `crates/jmap/src/api/auth.rs` 31-39 and
        // `crates/common/src/auth/access_token.rs` 473-477, not read by this run).
        let forbidden = response.get(0).and_then(Value::as_str) == Some("error") && response.get(1).and_then(|e| e.get("type")).and_then(Value::as_str) == Some("forbidden");
        return Err(if forbidden { Fault::NotManager } else { Fault::Refused });
    }
    response.get(1).filter(|v| v.is_object()).cloned().ok_or(Fault::Unreadable)
}

/// The one id an account query answered: none, or the id (old: "absent or ambiguous" for two). None only when the
/// page is whole: a page the server cut short is no "no account yet" (MED 4).
pub fn one_id(result: &Value) -> Result<Option<String>, Fault> {
    let ids = whole_ids(result, ACCOUNTS_AT_MOST, Fault::AccountUnfit)?;
    Ok(ids.into_iter().next())
}

/// The domain fits (old `check_domain`, old `mailbox_local_part`'s managed domain): every object answered is one
/// the get asked for by its id (MED 8's twin), and of the eligible ones (enabled, no catch-all, of no tenant):
/// with the Owner's `nativemail.domain` set (`configured`), the asked domain is it and the list holds it by its exact
/// name; with it empty, exactly ONE is eligible and it is the asked domain. Its id, read back at each provision.
pub fn domain_fits(result: &Value, asked_ids: &[String], domain: &str, configured: Option<&str>) -> Result<String, Fault> {
    let list = result.get("list").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    if !list.iter().all(|d| d.get("id").and_then(Value::as_str).is_some_and(|id| asked_ids.iter().any(|a| a == id))) {
        return Err(Fault::Unreadable);
    }
    let eligible = |d: &&Value| d.get("isEnabled").and_then(Value::as_bool) == Some(true) && d.get("catchAllAddress").is_none_or(Value::is_null) && d.get("memberTenantId").is_none_or(Value::is_null);
    let eligible: Vec<&Value> = list.iter().filter(eligible).collect();
    let named = |d: &&&Value| d.get("name").and_then(Value::as_str) == Some(domain);
    let found = match configured {
        Some(bound) if bound != domain => None,
        Some(_) => match eligible.iter().filter(named).collect::<Vec<_>>().as_slice() { [one] => Some(**one), _ => None },
        None => match eligible.as_slice() { [one] if named(&one) => Some(*one), _ => None },
    };
    found.ok_or(Fault::DomainUnfit).and_then(|one| text(one, "id").map(str::to_string))
}

/// The account fits (old `mailbox`): exactly one, the one asked for by its id (MED 8: an object with no id or another
/// id is refused before anything binds it), the name, the domain, a user, of no tenant.
pub fn account_fits(result: &Value, account_id: &str, name: &str, domain_id: &str) -> Result<(), Fault> {
    let list = result.get("list").and_then(Value::as_array).ok_or(Fault::Unreadable)?;
    let fits = |a: &Value| a.get("id").and_then(Value::as_str) == Some(account_id) && a.get("name").and_then(Value::as_str) == Some(name) && a.get("domainId").and_then(Value::as_str) == Some(domain_id) && a.get("@type").and_then(Value::as_str) == Some("User") && a.get("memberTenantId").is_none_or(Value::is_null);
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
