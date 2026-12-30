//! A use without showing (step 3, 1.2, row "use"; DESIGN.md 4.3 item 10; step 2, seam 10).
//!
//! "The broker adds the auth or signs the request, then sends the request itself" (ARCH-0069
//! `#credential-broker`). What is here: the binding of account, destination and purpose that a
//! caller's Grant must name; the check that a request matches it; the pack's table of request
//! classes (handle D10) and the sorting of a request by it; the placing of the value into one
//! request; and the stripping of the value from the answer. The send itself leaves the core (a
//! port of the host) and is not built here. The judgement of the Grant is the Gate's.

use crate::custody::{CustodyReceipt, CustodyRecord, KEPT_VALUE_LIFE, ValueMove, ValueState, must_be_kept, open_version};
use crate::envelope::wipe_vec;
use crate::renewal::{RenewalClient, must_not_be_ended};
use crate::{Keystore, SecretId, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use serde::{Deserialize, Serialize};
use std::fmt;

pub use core_decls::secret::{RequestClass, RequestShape, RequestTable};

pub use core_decls::secret::Destination;

mod release_prefix;
pub use release_prefix::ReleasePrefix;

/// True when `name` is a syntactically plain DNS hostname (no scheme, path, query, fragment,
/// userinfo, whitespace, control byte, or empty label).
fn is_plain_hostname(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

enum ParsedHost {
    Dns(String),
    Ip(std::net::IpAddr),
}

/// Parses a destination host authority (`host`, `host:port`, `ipv4`, `ipv4:port`, `[ipv6]`, or
/// `[ipv6]:port`), rejecting malformed labels, userinfo, queries, fragments, invalid ports, or
/// unbracketed IPv6 literals.
fn parse_destination_host(raw: &str) -> Option<(ParsedHost, Option<u16>)> {
    let end = if raw.starts_with('[') {
        raw.find(']')? + 1
    } else {
        raw.find(':').unwrap_or(raw.len())
    };
    let (host, rest) = raw.split_at(end);
    let port = match rest.strip_prefix(':') {
        Some(port_str) => {
            let port: u16 = port_str.parse().ok()?;
            if port == 0 || port_str != port.to_string() {
                return None;
            }
            Some(port)
        }
        None if rest.is_empty() => None,
        None => return None,
    };
    if let Some(inner) = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
    {
        let ip: std::net::Ipv6Addr = inner.parse().ok()?;
        return Some((ParsedHost::Ip(std::net::IpAddr::V6(ip)), port));
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        return Some((ParsedHost::Ip(std::net::IpAddr::V4(ip)), port));
    }
    let dns = host
        .strip_suffix('.')
        .unwrap_or(host)
        .to_ascii_lowercase();
    is_plain_hostname(&dns).then_some((ParsedHost::Dns(dns), port))
}

/// True when a request to `host` goes where `destination` says: the host itself, or one of its subdomains when the
/// destination keeps the subdomain match (ARCH-0069 `#door-reads-model`). The value is `core-decls`'; the rule is here.
pub fn destination_admits(destination: &Destination, host: &str) -> bool {
    let (Some((host, host_port)), Some((own, own_port))) = (
        parse_destination_host(host),
        parse_destination_host(&destination.host),
    ) else {
        return false;
    };
    if host_port != own_port {
        return false;
    }
    match (host, own) {
        (ParsedHost::Ip(h), ParsedHost::Ip(o)) => h == o,
        (ParsedHost::Dns(h), ParsedHost::Dns(o)) => {
            h == o
                || (destination.subdomains
                    && h.len() > o.len() + 1
                    && h.ends_with(&o)
                    && h.as_bytes()[h.len() - o.len() - 1] == b'.')
        }
        _ => false,
    }
}

/// The binding a use must name: the account at the outside service, the destination, and the
/// purpose the verb declared (DESIGN.md 4.3 item 10). A kept value carries the bindings the owner
/// gave it; a caller's Grant names one of them.
///
/// Second pass (gate-g7-11, gate-g7-12): this is the ONE type of "what a use is bound to". A Grant
/// carries the bindings it allows as `Binding`s, and a verb's declaration names its purpose as the
/// `Name` this type's `purpose` holds; [`Binding::check_use`] and [`admit_bound_use`] check all three
/// against a request. No second type of the same three fields is made (one name per concept).
// TRIAL[secret-15]: the brief's `UseBinding` (account, destination, purpose) is this type; a second type of the same three fields would be a second name for one concept.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Binding {
    /// The account, by id (the account itself is a pack's or Memory's row).
    pub account: Id,
    pub destination: Destination,
    /// The purpose the verb declared (`mail.message.send`).
    pub purpose: Name,
}

impl Binding {
    /// One use against this binding, the one the caller's Grant carries: its purpose is the one
    /// the verb declared (else `secret.purpose_not_declared`), and the request goes to its
    /// destination (else `secret.wrong_destination`). That the binding is one of the kept value's
    /// own is [`admit_use`]'s check.
    pub fn check_use(&self, declared_purpose: &Name, request: &OutsideRequest) -> Result<(), Refusal> {
        if &self.purpose != declared_purpose {
            return Err(Refusal::new(
                words::PURPOSE_NOT_DECLARED,
                format!("the Grant binds the purpose {}, and the verb declared {}", self.purpose, declared_purpose),
            ));
        }
        if !destination_admits(&self.destination, &request.host) {
            return Err(Refusal::new(words::WRONG_DESTINATION, format!("the binding does not send to {}", request.host)));
        }
        Ok(())
    }
}

/// How the broker carries a value in a request. The broker's own: a new way to carry a value is
/// a change to this crate, never a pack's declaration (step 2, 3.10; R14). Signing a request
/// (the "sign" placement of ARCH-0069) is not built in the trial.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Placement {
    /// `authorization: Bearer <value>`.
    BearerHeader,
    /// The value alone, in the header of this name (`x-api-key`).
    Header(String),
    /// A login that renews itself (the mail design's gap mail-4). The kept value is never placed in a request
    /// of a caller: it is sent in the body of one request to `issuer` at `path` ([`renewal_request`]) and buys
    /// a short-lived value, which goes into `authorization: Bearer <short-lived value>` ([`place_renewed`]).
    BearerRenewed { issuer: Destination, path: String },
    /// As [`Placement::BearerRenewed`], for a login that was given to a client the issuer knows: the renewal
    /// names the client by its id, and a confidential client by its secret too ([`RenewalClient`]). A variant of
    /// its own, added last: a placement also travels positionally (a put's args, a custody row), where a variant
    /// cannot grow a field.
    BearerRenewedByClient { issuer: Destination, path: String, client: RenewalClient },
    /// The secret of a confidential client at `issuer`, a kept value of its own. It goes in the body of a renewal
    /// to this issuer, for a login whose placement names it by its handle, and into no request of a caller.
    ClientSecret { issuer: Destination },
}

/// The kind of a kept value's [`Placement`], carrying none of its members: safe to list without
/// disclosing a header name, a renewal issuer or path, or a confidential client's secret handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlacementKind {
    BearerHeader,
    Header,
    BearerRenewed,
    BearerRenewedByClient,
    ClientSecret,
}

impl Placement {
    /// The kind of this placement, with none of its members carried.
    pub fn kind(&self) -> PlacementKind {
        match self {
            Placement::BearerHeader => PlacementKind::BearerHeader,
            Placement::Header(_) => PlacementKind::Header,
            Placement::BearerRenewed { .. } => PlacementKind::BearerRenewed,
            Placement::BearerRenewedByClient { .. } => PlacementKind::BearerRenewedByClient,
            Placement::ClientSecret { .. } => PlacementKind::ClientSecret,
        }
    }

    /// The issuer, the path and the client of a login that renews itself; `None` for a value that does not.
    pub fn renewal(&self) -> Option<(&Destination, &str, Option<&RenewalClient>)> {
        match self {
            Placement::BearerRenewed { issuer, path } => Some((issuer, path, None)),
            Placement::BearerRenewedByClient { issuer, path, client } => Some((issuer, path, Some(client))),
            Placement::BearerHeader | Placement::Header(_) | Placement::ClientSecret { .. } => None,
        }
    }
}

/// How a request was sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Classified {
    Listed(RequestClass),
    /// No row names the shape. Secret sorts and does not refuse: the Gate refuses a PACK's request that no row of
    /// its own table covers, with a login or without (the core audit's H6); a verb of the core's own is not held to
    /// a pack's table.
    Unlisted,
}

/// An outside request as the broker will send it (only what the table and the binding read).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideRequest {
    pub host: String,
    pub method: String,
    pub path: String,
}

fn segments(path: &str) -> Vec<&str> {
    path.split('/').filter(|s| !s.is_empty()).collect()
}

/// True when `path` matches the pattern `pattern` (see [`RequestShape`]).
pub fn path_matches(pattern: &str, path: &str) -> bool {
    let pat = segments(pattern);
    let got = segments(path.split(['?', '#']).next().unwrap_or(""));
    let mut i = 0;
    while i < pat.len() {
        if pat[i] == "**" && i + 1 == pat.len() {
            return true;
        }
        match got.get(i) {
            Some(seg) if pat[i] == "*" || pat[i] == *seg => i += 1,
            _ => return false,
        }
    }
    got.len() == pat.len()
}

/// True when the path before its query is plain: it starts with `/`, and holds no escape (`%`), no
/// backslash, no `.` or `..` segment, no empty segment (so no trailing `/` and no `//`), no fragment
/// and no byte outside visible ASCII. What the service resolves is then what the pack's table sorted.
/// The old `check_path` refused the same; a request the Gate takes for the broker meets it.
// PORTED FROM crates/oneiron-broker/src/call.rs (`check_path`: the path in plain form, no escapes and no dot segments, checked before any key is read).
pub fn plain_path(path: &str) -> bool {
    let route = path.split('?').next().unwrap_or("");
    let Some(rest) = route.strip_prefix('/') else { return false };
    !path.contains('#')
        && path.bytes().all(|b| (0x21..=0x7e).contains(&b))
        && route.bytes().all(|b| b != b'%' && b != b'\\')
        && (rest.is_empty() || rest.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != ".."))
}

/// Sorts a request without a login by the pack's table: [`classify_for`] with no login's destination.
pub fn classify(table: &RequestTable, request: &OutsideRequest) -> Classified {
    classify_for(table, request, None)
}

/// Sorts a request by the pack's table: the first row whose host, method and path match. A row at
/// [`RequestShape::BOUND_LOGIN_DESTINATION`] matches only where the request names a kept login (`login`, its binding's
/// destination) and goes there.
// CHOICE[C73]: D10 is pack data; placing the value and stripping the answer stay the broker's; a PACK's request leaves only under a row of its own table, with a kept login or without (the core audit's H6; the Gate refuses an unlisted one), and a row whose host is known only at run time names the bound login's destination; the core's own verbs are held to the binding alone.
pub fn classify_for(table: &RequestTable, request: &OutsideRequest, login: Option<&Destination>) -> Classified {
    let host_matches = |row: &str| match row {
        RequestShape::BOUND_LOGIN_DESTINATION => login.is_some_and(|d| destination_admits(d, &request.host)),
        row => row.eq_ignore_ascii_case(&request.host),
    };
    table
        .shapes
        .iter()
        .find(|s| host_matches(&s.host) && s.method.eq_ignore_ascii_case(&request.method) && path_matches(&s.path, &request.path))
        .map_or(Classified::Unlisted, |s| Classified::Listed(s.class))
}

/// What a use asks.
#[derive(Clone, Debug)]
pub struct UseAsk {
    /// The binding the caller's Grant names; `None` when it names none.
    pub granted: Option<Binding>,
    pub request: OutsideRequest,
    /// The hold on a line, when the use can incur a charge. Line is above Secret: an id.
    pub hold: Option<Id>,
}

/// A use the Gate may go on with: its receipt, and the ticket [`place`] consumes. One admission
/// places one request; a replay is a new use and is judged again (SE-3).
#[derive(Debug)]
pub struct AdmittedUse {
    pub receipt: CustodyReceipt,
    pub class: Classified,
    secret: SecretId,
    version: u32,
    request: OutsideRequest,
}

impl AdmittedUse {
    /// The version of the kept value this use opens: what was bought with it belongs to this version alone.
    pub fn version(&self) -> u32 {
        self.version
    }
}

/// What a use asks when each part comes from its own source (step 3, 1.2, row "use without
/// showing": "a caller whose Grant binds this account, this destination and this purpose").
#[derive(Clone, Debug)]
pub struct BoundUseAsk {
    /// The binding the caller's Grant carries; `None` when it carries none.
    pub granted: Option<Binding>,
    /// The purpose the verb's declaration names; `None` when it names none.
    pub declared_purpose: Option<Name>,
    pub request: OutsideRequest,
    /// The hold on a line, when the use can incur a charge.
    pub hold: Option<Id>,
}

/// Admits one use bound to its three sources: the Grant's binding, the verb's declared purpose and
/// the request ([`Binding::check_use`]), then as [`admit_use`] does. Refused with
/// `secret.no_binding` when the Grant carries none and `secret.no_declared_purpose` when the verb
/// declares none: a use is never bound to a purpose the caller names by itself (gate-g7-12).
pub fn admit_bound_use(record: &CustodyRecord, ask: BoundUseAsk, table: &RequestTable) -> Result<AdmittedUse, Refusal> {
    let granted = ask
        .granted
        .ok_or_else(|| Refusal::new(words::NO_BINDING, "a missing binding refuses the call (ARCH-0069 #broker-grant-check)"))?;
    let declared = ask
        .declared_purpose
        .ok_or_else(|| Refusal::new(words::NO_DECLARED_PURPOSE, "the verb declares no purpose for a use of a kept value"))?;
    granted.check_use(&declared, &ask.request)?;
    admit_use(record, UseAsk { granted: Some(granted), request: ask.request, hold: ask.hold }, table)
}

/// Admits one use without showing (row "use"): the value is kept, the Grant names a binding, the
/// binding is the value's, the request goes where the binding says, and a paid use names its hold
/// (LN-4). Called at each use, with the record as it stands now (SE-3).
///
/// The binding and its purpose are the caller's to name here; [`admit_bound_use`] takes them from
/// the Grant and the verb's declaration.
pub fn admit_use(record: &CustodyRecord, ask: UseAsk, table: &RequestTable) -> Result<AdmittedUse, Refusal> {
    let holds = ask.hold.is_some();
    let (admitted, paid) = judged_but_for_its_hold(record, ask, table)?;
    if paid && !holds {
        let why = "a paid use needs a hold on its line (LN-4)";
        return Err(Refusal::new(words::PAID_WITHOUT_HOLD, why));
    }
    Ok(admitted)
}

/// Admits the use of one PAID READ that no line covers (need WEB-N2: one search a provider charges for). It is the
/// one paid use that goes with no hold, by the money rule its row states: a search no signed limit covers is not
/// refused for want of a hold; it is sent and recorded, and the provider's own plan ends it. Every other check is
/// [`admit_use`]'s, and only a request the pack's table sorts as `Pay` is admitted here: a paid value placed in any
/// other request needs its hold as before (LN-4). The Gate asks for it at a read outside alone, and places the value
/// once the record that the read leaves is committed. The use's receipt says what it was: `Pay`, with no hold.
pub fn admit_uncovered_paid_read(record: &CustodyRecord, ask: UseAsk, table: &RequestTable) -> Result<AdmittedUse, Refusal> {
    let (admitted, _) = judged_but_for_its_hold(record, ask, table)?;
    if admitted.class != Classified::Listed(RequestClass::Pay) {
        let why = "only a request its pack's table sorts as `Pay` is a paid read; any other paid \
                   use needs a hold on its line (LN-4)";
        return Err(Refusal::new(words::PAID_WITHOUT_HOLD, why));
    }
    Ok(admitted)
}

/// Every check of a use but its hold, and whether the use is a paid one: that one word is its callers' to judge.
fn judged_but_for_its_hold(record: &CustodyRecord, ask: UseAsk, table: &RequestTable) -> Result<(AdmittedUse, bool), Refusal> {
    must_be_kept(record)?;
    KEPT_VALUE_LIFE.go(record.state, ValueMove::Use, ValueState::Kept)?;
    let binding = ask
        .granted
        .ok_or_else(|| Refusal::new(words::NO_BINDING, "a missing binding refuses the call (ARCH-0069 #broker-grant-check)"))?;
    if !record.bindings.contains(&binding) {
        return Err(Refusal::new(words::BINDING_NOT_ON_RECORD, "the binding the Grant names is not one of this value's"));
    }
    if !destination_admits(&binding.destination, &ask.request.host) {
        return Err(Refusal::new(words::WRONG_DESTINATION, format!("the binding does not send to {}", ask.request.host)));
    }
    if !plain_path(&ask.request.path) {
        return Err(Refusal::new(words::PATH_NOT_PLAIN, "the request's path is not plain (an escape, a dot segment, an empty segment or a fragment): the pack's table cannot sort it"));
    }
    let class = classify_for(table, &ask.request, Some(&binding.destination));
    // TRIAL[secret-6]: a use is paid when the owner marked the value paid, or when the pack's table sorts the request as "pay".
    let paid = record.paid || class == Classified::Listed(RequestClass::Pay);
    let version = record.version();
    let receipt = CustodyReceipt::Used {
        secret: record.id,
        version,
        binding,
        host: ask.request.host.clone(),
        method: ask.request.method.clone(),
        path: ask.request.path.clone(),
        class: match class {
            Classified::Listed(c) => Some(c),
            Classified::Unlisted => None,
        },
        hold: ask.hold,
    };
    Ok((AdmittedUse { receipt, class, secret: record.id, version, request: ask.request }, paid))
}

/// One request with the value placed in it, for the broker's send. The value is in no field a
/// caller can print; the sender reads the header with [`PlacedRequest::secret_header`], and the
/// answer is stripped with [`PlacedRequest::strip_answer`] before it goes back. Wiped when dropped.
pub struct PlacedRequest {
    pub host: String,
    pub method: String,
    pub path: String,
    header_name: String,
    header_value: Vec<u8>,
    value: Vec<u8>,
    /// For a login that renews itself: the kept value behind the short-lived one that was placed. Empty otherwise.
    kept: Vec<u8>,
    /// For a login with a confidential client ([`place_renewed_for_client`]): the client's secret. Empty otherwise.
    client_secret: Vec<u8>,
}

impl PlacedRequest {
    /// True when the value placed is the short-lived value of a login that renews itself.
    pub fn renewed(&self) -> bool {
        !self.kept.is_empty()
    }
    /// The header that carries the value: for the sender only.
    pub fn secret_header(&self) -> (&str, &[u8]) {
        (&self.header_name, &self.header_value)
    }
    /// The answer with every form of the value stripped, and of the two values that go to the issuer alone, in
    /// ONE pass over the answer's bytes ([`strip_values`]): the mark written for one value is never read by a
    /// later pass, and what is left is checked against the forms of all three.
    pub fn strip_answer(&self, answer: &[u8]) -> Vec<u8> {
        strip_values(answer, &self.values())
    }
    /// The three values no answer may hand on: the placed one, the kept one behind it, the client's secret.
    fn values(&self) -> [&[u8]; 3] {
        [&self.value, &self.kept, &self.client_secret]
    }
}

impl Drop for PlacedRequest {
    fn drop(&mut self) {
        wipe_vec(&mut self.header_value);
        wipe_vec(&mut self.value);
        wipe_vec(&mut self.kept);
        wipe_vec(&mut self.client_secret);
    }
}

impl fmt::Debug for PlacedRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PlacedRequest({} {}{}, header {})", self.method, self.host, self.path, self.header_name)
    }
}

/// Places the value of an admitted use into its request. The admission is consumed.
pub fn place(keystore: &Keystore, record: &CustodyRecord, admitted: AdmittedUse) -> Result<PlacedRequest, Refusal> {
    if record.id != admitted.secret {
        return Err(Refusal::new(words::WRONG_SECRET, "the record is of another value"));
    }
    must_be_kept(record)?;
    let header = match &record.placement {
        Placement::BearerHeader => None,
        Placement::Header(name) => Some(name.to_ascii_lowercase()),
        // The rule of a login that renews itself and of a client's secret: the kept value goes to its issuer and
        // nowhere else. Refused before the value is opened.
        Placement::BearerRenewed { .. } | Placement::BearerRenewedByClient { .. } | Placement::ClientSecret { .. } => {
            return Err(Refusal::new(words::WRONG_SECRET, "the kept value of a login that renews itself, and the secret of its client, are never placed in a request: the short-lived value a renewal buys is"));
        }
    };
    let mut value = open_version(keystore, record, admitted.version)?;
    if !watchable(&value) {
        wipe_vec(&mut value);
        return Err(Refusal::new(words::VALUE_NOT_WATCHABLE, "the value is too short, holds `%` or the redaction mark, lies inside the mark, or is not visible ASCII: its stripping from an answer could not be sure, so it is not placed"));
    }
    let (header_name, header_value) = match header {
        Some(name) => (name, value.clone()),
        None => {
            // Sized once: a buffer that grows leaves an unwiped copy behind.
            let mut v = Vec::with_capacity(7 + value.len());
            v.extend_from_slice(b"Bearer ");
            v.extend_from_slice(&value);
            ("authorization".to_string(), v)
        }
    };
    let r = admitted.request;
    Ok(PlacedRequest { host: r.host, method: r.method, path: r.path, header_name, header_value, value, kept: Vec::new(), client_secret: Vec::new() })
}

/// The one request by which a login that renews itself buys its short-lived value: where it goes, and its body,
/// which holds the kept value and, when the login names a client, the client's id and secret
/// (`grant_type=refresh_token&refresh_token=<the value>&client_id=<id>&client_secret=<secret>`, each
/// percent-encoded). It prints no byte of its body and is wiped when dropped.
pub struct RenewalRequest {
    pub issuer: Destination,
    pub path: String,
    body: Vec<u8>,
}

impl RenewalRequest {
    /// The body: for the sender only.
    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

impl Drop for RenewalRequest {
    fn drop(&mut self) {
        wipe_vec(&mut self.body);
    }
}

impl fmt::Debug for RenewalRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RenewalRequest(POST {}{}, a body of {} bytes)", self.issuer.host, self.path, self.body.len())
    }
}

/// `&name=` and the percent-encoded value, onto a body sized before; the encoded copy made here is wiped.
fn push_form_field(body: &mut Vec<u8>, name: &[u8], value: &[u8]) {
    let mut encoded = percent_encoded(value, b"0123456789ABCDEF");
    body.extend_from_slice(name);
    body.extend_from_slice(&encoded);
    wipe_vec(&mut encoded);
}

/// The secret of the confidential client a login names, opened for one renewal to `issuer`. `client` is the custody
/// record the Gate read by the handle `named`. Refused with `secret.client_not_connected`, which says what to
/// connect, when that record is not in custody; and with `secret.wrong_secret` when it is not kept as the secret
/// of a client at this issuer: a login cannot send any other kept value to its issuer by naming it.
fn open_client_secret(keystore: &Keystore, issuer: &Destination, named: crate::Handle, client: Option<&CustodyRecord>) -> Result<Vec<u8>, Refusal> {
    let Some(client) = client.filter(|c| c.id == named.0 && c.state == ValueState::Kept) else {
        return Err(Refusal::new(words::CLIENT_NOT_CONNECTED, format!("the login names the secret of its client as {}, and no such value is in custody: connect the client's secret for the issuer {} (a put with the placement of a client's secret, or a rotation of that value), then use the login again", named.text(), issuer.host)));
    };
    if client.placement != (Placement::ClientSecret { issuer: issuer.clone() }) {
        return Err(Refusal::new(words::WRONG_SECRET, format!("the value {} is not kept as the secret of a client at the issuer {}: it does not go there", named.text(), issuer.host)));
    }
    open_version(keystore, client, client.version())
}

/// The renewal of the value an admitted use names. `None`: the value does not renew itself, and [`place`] places it.
/// `client` is the custody record of the client's secret, which the Gate reads by the handle the login's placement
/// names ([`RenewalClient::secret`]); `None` where the login names no confidential client. The body goes to the
/// issuer the login's placement names and nowhere else; it can NOT reach a kept value that is not this login's or
/// the secret of a client at this same issuer.
pub fn renewal_request(keystore: &Keystore, record: &CustodyRecord, client: Option<&CustodyRecord>, admitted: &AdmittedUse) -> Result<Option<RenewalRequest>, Refusal> {
    let Some((issuer, path, named)) = record.placement.renewal() else { return Ok(None) };
    if record.id != admitted.secret {
        return Err(Refusal::new(words::WRONG_SECRET, "the record is of another value"));
    }
    must_be_kept(record)?;
    must_not_be_ended(record)?;
    let client_id = named.map_or("", RenewalClient::id);
    let mut client_secret = match named.and_then(RenewalClient::secret) {
        Some(handle) => open_client_secret(keystore, issuer, handle, client)?,
        None => Vec::new(),
    };
    let mut value = match open_version(keystore, record, admitted.version) {
        Ok(value) => value,
        Err(refused) => {
            wipe_vec(&mut client_secret);
            return Err(refused);
        }
    };
    // Sized once: a buffer that grows leaves an unwiped copy behind.
    let sized = b"grant_type=refresh_token&refresh_token=&client_id=&client_secret=".len() + 3 * (value.len() + client_id.len() + client_secret.len());
    let mut body = Vec::with_capacity(sized);
    body.extend_from_slice(b"grant_type=refresh_token");
    push_form_field(&mut body, b"&refresh_token=", &value);
    wipe_vec(&mut value);
    if named.is_some() {
        push_form_field(&mut body, b"&client_id=", client_id.as_bytes());
    }
    if !client_secret.is_empty() {
        push_form_field(&mut body, b"&client_secret=", &client_secret);
        wipe_vec(&mut client_secret);
    }
    assert!(body.len() <= sized, "the body of a renewal never grows past the size it was given");
    Ok(Some(RenewalRequest { issuer: issuer.clone(), path: path.to_string(), body }))
}

/// Places the short-lived value a renewal bought into the request of an admitted use of a login that renews
/// itself. The answer is then stripped of the short-lived value AND of the kept one. The admission is consumed.
/// A short-lived value that repeats the kept value is refused with `secret.short_lived_value_repeats_a_kept_one`:
/// the request goes to the caller's host, and the kept value goes to its issuer alone. This door is handed no
/// client's record: it is [`place_renewed_for_client`] with none, so a login that names a client's secret is
/// REFUSED here with `secret.client_not_connected` and nothing is placed. The checked door, handed the client's
/// record, is the one way for such a login: only it can hold the client's secret out of the request.
pub fn place_renewed(keystore: &Keystore, record: &CustodyRecord, admitted: AdmittedUse, short_lived: &[u8]) -> Result<PlacedRequest, Refusal> {
    place_renewed_for_client(keystore, record, None, admitted, short_lived)
}

/// [`place_renewed`], handed the custody record of the secret of the login's client as [`renewal_request`] is
/// (`None` where the login names no confidential client): a short-lived value that repeats the client's secret
/// is refused as one that repeats the kept value is. It can NOT reach a kept value that is not this login's or
/// the secret of a client at this login's issuer.
pub fn place_renewed_for_client(keystore: &Keystore, record: &CustodyRecord, client: Option<&CustodyRecord>, admitted: AdmittedUse, short_lived: &[u8]) -> Result<PlacedRequest, Refusal> {
    let client_secret = match record.placement.renewal().and_then(|(issuer, _, named)| Some((issuer, named?.secret()?))) {
        Some((issuer, handle)) => open_client_secret(keystore, issuer, handle, client)?,
        None => Vec::new(),
    };
    place_bought(keystore, record, client_secret, admitted, short_lived)
}

fn place_bought(keystore: &Keystore, record: &CustodyRecord, mut client_secret: Vec<u8>, admitted: AdmittedUse, short_lived: &[u8]) -> Result<PlacedRequest, Refusal> {
    let placed = (|| {
        if record.id != admitted.secret || record.placement.renewal().is_none() {
            return Err(Refusal::new(words::WRONG_SECRET, "the record is of another value, or of one that does not renew itself"));
        }
        must_be_kept(record)?;
        must_not_be_ended(record)?;
        if !watchable(short_lived) {
            return Err(Refusal::new(words::VALUE_NOT_WATCHABLE, "the short-lived value the issuer gave could not be stripped from an answer for sure, so it is not placed"));
        }
        let mut kept = open_version(keystore, record, admitted.version)?;
        let repeats = |issuers_alone: &[u8]| !issuers_alone.is_empty() && short_lived.windows(issuers_alone.len()).any(|run| run == issuers_alone);
        if repeats(&kept) || repeats(&client_secret) {
            wipe_vec(&mut kept);
            return Err(Refusal::new(words::SHORT_LIVED_VALUE_REPEATS_A_KEPT_ONE, "the issuer's answer gave, as the short-lived value, the kept value of this login or the secret of its client; those go to the issuer alone, so nothing was placed and no request was sent"));
        }
        let mut header_value = Vec::with_capacity(7 + short_lived.len());
        header_value.extend_from_slice(b"Bearer ");
        header_value.extend_from_slice(short_lived);
        let r = admitted.request;
        Ok(PlacedRequest { host: r.host, method: r.method, path: r.path, header_name: "authorization".to_string(), header_value, value: short_lived.to_vec(), kept, client_secret: std::mem::take(&mut client_secret) })
    })();
    // Wiped where nothing was placed; a placed request holds it for the strip and wipes it when dropped.
    wipe_vec(&mut client_secret);
    placed
}

/// Bytes that came back from outside, as they may be shown or written: [`release_all`] with no value beside the
/// placed request's. Where that end withholds the answer, this door, which answers with bytes, gives [`WITHHELD`]
/// and no byte of the answer.
pub fn release(keystore: &Keystore, placed: Option<&PlacedRequest>, bytes: &[u8]) -> Vec<u8> {
    release_all(keystore, placed, &[], bytes).unwrap_or_else(|_| withheld_bytes(Some(keystore), &placed.map_or([&[][..]; 3], PlacedRequest::values)))
}

/// THE ONE RELEASE of bytes that came back from outside, handed EVERY value at once: the three of the placed
/// request (the placed value, the kept value behind it, the client's secret), each of `also` (values a caller
/// holds in plain: the short-lived values of other logins it has cached; an empty one is none), and every value
/// this keystore knows. Every form of the values handed in plain becomes [`STRIPPED`], every known value its
/// handle (SC12), and then the bytes that would leave are judged ONCE ([`holds_a_value`]): where they still hold
/// a value, or a mark completed one, the answer is withheld with `secret.answer_withheld` and no byte of it is
/// given, also not in the refusal's sentence. It can NOT reach a value: it reads the ones it is handed.
pub fn release_all(keystore: &Keystore, placed: Option<&PlacedRequest>, also: &[&[u8]], bytes: &[u8]) -> Result<Vec<u8>, Refusal> {
    let mut values: Vec<&[u8]> = placed.map_or(Vec::new(), |placed| placed.values().to_vec());
    values.extend_from_slice(also);
    released(Some(keystore), &values, bytes)
}

/// What a door that answers with bytes gives in place of a withheld answer: the word of the refusal.
pub const WITHHELD: &[u8] = b"secret.answer_withheld";

/// The fixed start of the mark a handle writes in place of a known value (`[secret:<id>]`): the one place of that
/// text, which `Handle::text` writes and [`holds_a_mark`] refuses.
pub const HANDLE_MARK: &str = "[secret:";

/// True when `value` holds the text of a mark that is written in place of a value: [`STRIPPED`], or the fixed
/// start of a handle's mark. Such a value is refused where it would be kept (`custody::deposit`, with
/// `secret.value_holds_a_mark`) and where it would be placed ([`watchable`]).
pub fn holds_a_mark(value: &[u8]) -> bool {
    mark_held(value).is_some()
}

/// Which mark's text `value` holds, said in words that are not the mark (a refusal says them, and never the
/// value or the mark): `None` where it holds none. It can NOT reach a value: it reads the bytes it is handed.
pub fn mark_held(value: &[u8]) -> Option<&'static str> {
    let holds = |mark: &[u8]| value.windows(mark.len()).any(|w| w == mark);
    if holds(STRIPPED) {
        Some("the mark of a stripped value")
    } else {
        holds(HANDLE_MARK.as_bytes()).then_some("the start of a handle's mark")
    }
}

/// The end of EVERY door of release and strip. The marks are written (the forms of `values`, then, with a
/// keystore, its known values; neither cuts a character of an answer that is valid text), and the bytes that
/// would leave are judged once by [`holds_a_value`]: on a match they are wiped and the answer is refused whole.
pub(crate) fn released(keystore: Option<&Keystore>, values: &[&[u8]], answer: &[u8]) -> Result<Vec<u8>, Refusal> {
    let (mut b64, mut forms) = forms_of_all(values);
    let mut out = if forms.is_empty() {
        if keystore.is_some_and(Keystore::knows_a_value) {
            strip_nested(answer).unwrap_or_else(|| answer.to_vec())
        } else {
            answer.to_vec()
        }
    } else {
        with_forms_stripped(answer, &forms, &b64)
    };
    if let Some(keystore) = keystore {
        let masked = keystore.with_known_masked(&out);
        wipe_vec(&mut out);
        out = masked;
    }
    let withheld = holds_a_value(keystore, &forms, &b64, &out).then(|| answer_withheld(keystore, &forms, &b64));
    for f in forms.iter_mut().chain(b64.iter_mut()) {
        wipe_vec(f);
    }
    match withheld {
        Some(refusal) => {
            wipe_vec(&mut out);
            Err(refusal)
        }
        None => Ok(out),
    }
}

/// The refusal of a withheld answer: a word of its own and a fixed sentence, with no byte of the answer. The
/// sentence leaves too, so the same final check judges it: where a value stands in it, nothing is said.
fn answer_withheld(keystore: Option<&Keystore>, forms: &[Vec<u8>], b64: &[Vec<u8>]) -> Refusal {
    const WHY: &str = "the answer from outside still held a kept value after every mark was written, or a mark completed one: nothing of the answer is handed on";
    Refusal::new(words::ANSWER_WITHHELD, if holds_a_value(keystore, forms, b64, WHY.as_bytes()) { "" } else { WHY })
}

/// THE FINAL CHECK, the one place that judges bytes that would leave: true when `bytes`, as they are or under
/// the escapes the strip reads (JSON, percent: the bytes of every decoding step, [`some_decoding`]; each layer
/// also read per byte, [`layer_or_its_bytes_hold`]), hold a form of a value handed in plain (`forms`; `b64` also where blanks wrap
/// it) or, at any byte, a value the keystore knows.
fn holds_a_value(keystore: Option<&Keystore>, forms: &[Vec<u8>], b64: &[Vec<u8>], bytes: &[u8]) -> bool {
    (!forms.is_empty() && some_layer_holds(bytes, &|layer| holds_a_form(layer, forms, b64)))
        || keystore.is_some_and(|keystore| keystore.knows_a_value() && some_layer_holds(bytes, &|layer| keystore.holds_known_bytes(layer)))
}

/// True when `holds` says so of `bytes` as they are or of the bytes of a decoding step under them ([`some_decoding`]).
fn some_layer_holds(bytes: &[u8], holds: &dyn Fn(&[u8]) -> bool) -> bool {
    some_decoding(bytes, None, 2 * NESTED_DEPTH, &mut |layer, _| layer_or_its_bytes_hold(layer, holds))
}

/// Visits `bytes` and every decoding step under them ([`some_decoding`]), plus each layer read per
/// byte when it contains 2-byte UTF-8 characters up to U+00FF (`0xc2`/`0xc3` + continuation).
/// Stops early and returns `true` as soon as `visit` returns `true`; every temporary buffer is
/// wiped before returning.
pub(crate) fn visit_decoded_layers(bytes: &[u8], visit: &mut dyn FnMut(&[u8]) -> bool) -> bool {
    some_decoding(bytes, None, 2 * NESTED_DEPTH, &mut |layer, _| {
        if visit(layer) {
            return true;
        }
        let two = |i: usize| {
            matches!(layer[i], 0xc2 | 0xc3) && layer.get(i + 1).is_some_and(|b| b & 0xc0 == 0x80)
        };
        if !(0..layer.len()).any(two) {
            return false;
        }
        let mut per_byte = Vec::with_capacity(layer.len());
        let mut i = 0;
        while i < layer.len() {
            let wide = two(i);
            per_byte.push(if wide {
                (layer[i] & 0x03) << 6 | (layer[i + 1] & 0x3f)
            } else {
                layer[i]
            });
            i += if wide { 2 } else { 1 };
        }
        let held = visit(&per_byte);
        wipe_vec(&mut per_byte);
        held
    })
}

/// THE ONE WALK of the strip's decoding, for the masking and for the final check: `visit` is handed `layer` and
/// then, until it says true, the bytes of EVERY decoding step under it, each a layer of its own: JSON string
/// unescaping and percent decoding, in every order, `steps` deep (the two passes of each of [`NESTED_DEPTH`]
/// layers). With `at`, the span of the answer each byte of `layer` stands for, each layer comes with its spans.
/// A step that changes nothing ends its branch; each layer made here is wiped.
fn some_decoding(layer: &[u8], at: Option<&[Span]>, steps: usize, visit: &mut dyn FnMut(&[u8], Option<&[Span]>) -> bool) -> bool {
    visit(layer, at)
        || (steps > 0
            && [json_escape_at as Escape, percent_escape_at].into_iter().any(|escape| {
                let (mut next, next_at) = decoded_mapped(layer, at, escape);
                let held = next != layer && some_decoding(&next, next_at.as_deref(), steps - 1, visit);
                wipe_vec(&mut next);
                held
            }))
}

/// The bytes of the answer (from, to) that one byte of a decoded layer stands for.
type Span = (usize, usize);

/// True when `holds` says so of `layer`, or of `layer` read PER BYTE: each character up to U+00FF that stands in
/// it as two bytes of UTF-8, taken as its one byte. A far side that writes a value that is no text into JSON byte
/// by byte spells it so, with escapes (which the decoder reads to those characters) or without. The copy is wiped.
fn layer_or_its_bytes_hold(layer: &[u8], holds: &dyn Fn(&[u8]) -> bool) -> bool {
    if holds(layer) {
        return true;
    }
    let two = |i: usize| matches!(layer[i], 0xc2 | 0xc3) && layer.get(i + 1).is_some_and(|b| b & 0xc0 == 0x80);
    if !(0..layer.len()).any(two) {
        return false;
    }
    let mut per_byte = Vec::with_capacity(layer.len());
    let mut i = 0;
    while i < layer.len() {
        let wide = two(i);
        per_byte.push(if wide { (layer[i] & 0x03) << 6 | (layer[i + 1] & 0x3f) } else { layer[i] });
        i += if wide { 2 } else { 1 };
    }
    let held = holds(&per_byte);
    wipe_vec(&mut per_byte);
    held
}

/// [`WITHHELD`], or nothing where a value stands in that word itself: a door that answers with bytes hands on
/// no known value in its notice either.
pub(crate) fn withheld_bytes(keystore: Option<&Keystore>, values: &[&[u8]]) -> Vec<u8> {
    let (mut b64, mut forms) = forms_of_all(values);
    let held = holds_a_value(keystore, &forms, &b64, WITHHELD);
    for f in forms.iter_mut().chain(b64.iter_mut()) {
        wipe_vec(f);
    }
    if held { Vec::new() } else { WITHHELD.to_vec() }
}

/// The host's door to the outside world: it sends one placed request and gives back the answer's
/// bytes. The core holds no network (the move's rule: no network below the host); the host fills
/// this port, and only [`use_through`] hands it a placed request.
///
/// The port's contract, from the old broker (`send.rs`): verified TLS to the request's host only,
/// no redirect, no retry, no proxy, no decoding of the answer (an answer under a content coding is
/// refused, not stripped), so the answer stripped here is the answer the caller reads.
pub trait OutsideSend {
    fn send(&mut self, request: &PlacedRequest) -> Result<Vec<u8>, Refusal>;
}

/// One use, from the admission to the answer the caller may see: the value is placed, the host's
/// port sends the request, and every form of the placed value is stripped from the answer AND
/// from a refusal of the port, then every value this keystore knows (each version of each kept
/// value, so also one rotated away) is masked by its handle (SC12). Nothing of the value goes back.
// PORTED FROM crates/oneiron-broker/src/ (the rule: the broker places the key on the request,
// sends it itself and gives back a stripped answer; the outside request is a port the host fills).
pub fn use_through(keystore: &Keystore, record: &CustodyRecord, admitted: AdmittedUse, port: &mut dyn OutsideSend) -> Result<Vec<u8>, Refusal> {
    let placed = place(keystore, record, admitted)?;
    match port.send(&placed) {
        Ok(mut answer) => {
            let out = release_all(keystore, Some(&placed), &[], &answer);
            wipe_vec(&mut answer);
            out
        }
        Err(mut refused) => {
            // The port's sentence is wiped where it stood. What is said is that sentence with its marks, which is
            // valid text as it was, or the checked sentence of a withheld answer: never a lossy copy of the port's.
            let mut said = std::mem::take(&mut refused.why).into_bytes();
            let why = release_all(keystore, Some(&placed), &[], &said).map_or_else(|withheld| withheld.why, |bytes| String::from_utf8(bytes).unwrap_or_default());
            wipe_vec(&mut said);
            // The port's word is a name the port made: it is handed on only where the release leaves it as it is.
            let word = refused.word.as_str().as_bytes();
            let word = if release_all(keystore, Some(&placed), &[], word).is_ok_and(|left| left == word) { refused.word } else { words::ANSWER_WITHHELD };
            Err(Refusal::new(word, why))
        }
    }
}

/// The replacement for a stripped value.
pub const STRIPPED: &[u8] = b"[redacted]";

/// The fewest bytes a value the broker places may have: a shorter one is found by chance in answers.
pub const MIN_PLACED_LEN: usize = 8;

/// True when every form of `value` can be found again in an answer, so a placed value can be
/// stripped, and no stripped answer holds it.
/// [`place`] refuses a value that is not; the Gate can ask it at a put meant for the broker, so the
/// Owner learns it then and not at the first use.
// PORTED FROM crates/oneiron-broker/src/strip.rs (the watchable rule): a key outside the URL-byte alphabet, holding `%`, shorter than 8 or holding the redaction mark is refused, never injected.
pub fn watchable(value: &[u8]) -> bool {
    value.len() >= MIN_PLACED_LEN
        && value.iter().all(|b| (0x21..=0x7e).contains(b) && *b != b'%')
        && !holds_a_mark(value)
        // A value inside the mark would stand in every stripped answer.
        && !STRIPPED.windows(value.len()).any(|w| w == value)
}

/// Removes every form of `value` from `answer`: the raw bytes (so also `Bearer <value>`), its JSON
/// escapes, its base64 (standard and URL-safe, with and without padding, at any byte offset of a
/// longer stream, wrapped over lines) and its percent-encoded forms (ARCH-0069
/// `#model-adapter-strip-forms`), also under nested escapes ([`NESTED_DEPTH`]). Each becomes [`STRIPPED`].
pub fn strip_value(answer: &[u8], value: &[u8]) -> Vec<u8> {
    strip_values(answer, &[value])
}

/// [`strip_value`] for several values at once (an empty one is none): the forms of all are looked for in one pass
/// over the answer, and the cover check after it holds what is left to the forms of ALL of them. So a mark
/// written for one value cannot complete another that a pass of its own would already have looked for.
pub fn strip_values(answer: &[u8], values: &[&[u8]]) -> Vec<u8> {
    released(None, values, answer).unwrap_or_else(|_| withheld_bytes(None, values))
}

/// The forms of every value of `values` (an empty one is none), merged: the base64 forms apart, and all forms.
fn forms_of_all(values: &[&[u8]]) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let (mut b64, mut forms) = (Vec::new(), Vec::new());
    for value in values.iter().filter(|value| !value.is_empty()) {
        let (b64_of_one, forms_of_one) = forms_of(value);
        b64.extend(b64_of_one);
        forms.extend(forms_of_one);
    }
    longest_first_wiping_repeats(&mut b64);
    longest_first_wiping_repeats(&mut forms);
    (b64, forms)
}

/// The passes that write [`STRIPPED`] for the forms: wrapped base64, runs escaped too deep, the plain pass, the
/// cover check. A form that starts or ends inside a character of an answer that is valid text is not cut (the
/// other passes cut at ASCII bytes only); [`released`] then judges what is left.
fn with_forms_stripped(answer: &[u8], forms: &[Vec<u8>], b64: &[Vec<u8>]) -> Vec<u8> {
    let mut unwrapped = strip_wrapped(answer, b64);
    let answer = unwrapped.as_deref().unwrap_or(answer);
    let mut undecoded = strip_nested(answer);
    let answer = undecoded.as_deref().unwrap_or(answer);
    let text = std::str::from_utf8(answer).ok();
    let (out, _) = strip_forms_before(answer, forms, answer.len(), &|at| text.is_none_or(|text| text.is_char_boundary(at)));
    let out = strip_uncovered(out, forms, b64);
    // Every buffer made here that held a form of a value is wiped, the passes' copies too.
    for f in unwrapped.iter_mut().chain(undecoded.iter_mut()) {
        wipe_vec(f);
    }
    out
}

/// The cover check after the plain pass: each match of a form the strip promises (`forms`, and the
/// base64 forms `b64` also where blanks wrap them) in a decoding of what is left (up to
/// [`NESTED_DEPTH`] layers) is one the plain pass did not cover, and the runs its bytes stand in go
/// whole. Nothing is counted. A match still found after a few rounds (only a value that
/// [`watchable`] refuses) leaves the answer as [`STRIPPED`] alone: over-strip, never pass.
fn strip_uncovered(mut out: Vec<u8>, forms: &[Vec<u8>], b64: &[Vec<u8>]) -> Vec<u8> {
    let edge = |b: u8| b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'<' | b'>');
    for _ in 0..4 {
        let mut hits = decoded_matches(&out, forms, b64);
        if hits.is_empty() {
            return out;
        }
        // One scan of the bytes for all hits: a hit inside a run already found is not scanned again.
        hits.sort_unstable();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (start, end) in hits {
            let floor = match runs.last_mut() {
                Some(run) if end <= run.1 => continue,
                Some(run) if start < run.1 => {
                    run.1 = out[end..].iter().position(|&b| edge(b)).map_or(out.len(), |k| end + k);
                    continue;
                }
                Some(run) => run.1,
                None => 0,
            };
            let from = out[floor..start].iter().rposition(|&b| edge(b)).map_or(floor, |k| floor + k + 1);
            let to = out[end..].iter().position(|&b| edge(b)).map_or(out.len(), |k| end + k);
            runs.push((from, to));
        }
        let next = with_spans_stripped(&out, &runs);
        wipe_vec(&mut out);
        out = next;
    }
    wipe_vec(&mut out);
    STRIPPED.to_vec()
}

/// `answer` with each span (in order, apart) replaced by [`STRIPPED`], in one buffer sized before the
/// first copy: a buffer that grows leaves an unwiped copy of the bytes it held behind.
fn with_spans_stripped(answer: &[u8], spans: &[(usize, usize)]) -> Vec<u8> {
    let cut: usize = spans.iter().map(|(start, end)| end - start).sum();
    let mut out = Vec::with_capacity(answer.len() - cut + spans.len() * STRIPPED.len());
    let mut last = 0;
    for &(start, end) in spans {
        out.extend_from_slice(&answer[last..start]);
        out.extend_from_slice(STRIPPED);
        last = end;
    }
    out.extend_from_slice(&answer[last..]);
    out
}

/// True for the blanks that wrap a base64 line.
fn blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// `bytes` with their blanks left out, each with its offset in `bytes`; both sized before the first copy.
fn blanks_left_out(bytes: &[u8]) -> (Vec<u8>, Vec<usize>) {
    let (mut compact, mut at) = (Vec::with_capacity(bytes.len()), Vec::with_capacity(bytes.len()));
    for (i, &b) in bytes.iter().enumerate().filter(|(_, b)| !blank(**b)) {
        compact.push(b);
        at.push(i);
    }
    (compact, at)
}

/// True when `layer` holds one of `forms`, or one of `b64` once its blanks are left out.
fn holds_a_form(layer: &[u8], forms: &[Vec<u8>], b64: &[Vec<u8>]) -> bool {
    let holds = |hay: &[u8], fs: &[Vec<u8>]| fs.iter().any(|f| hay.windows(f.len()).any(|w| w == f.as_slice()));
    if holds(layer, forms) {
        return true;
    }
    if !layer.iter().any(|&b| blank(b)) {
        return false;
    }
    let (mut compact, _) = blanks_left_out(layer);
    let held = holds(&compact, b64);
    wipe_vec(&mut compact);
    held
}

/// Pushes, for each match of each of `forms` in `layer`, the span of answer bytes it stands for.
fn push_spans_of(layer: &[u8], at: &[(usize, usize)], forms: &[Vec<u8>], hits: &mut Vec<(usize, usize)>) {
    for f in forms {
        let mut from = 0;
        while let Some(k) = layer.get(from..).and_then(|rest| rest.windows(f.len()).position(|w| w == f.as_slice())) {
            hits.push((at[from + k].0, at[from + k + f.len() - 1].1));
            from += k + 1;
        }
    }
}

/// Where in `answer` each match of a promised form stands (each of `forms`, and each of `b64` also
/// where blanks wrap it), in the answer as it is and in the bytes of every decoding step under it (the
/// walk of the final check, [`some_decoding`]): the span of answer bytes it is decoded from. Spans are
/// kept only once a layer is seen to hold a form.
fn decoded_matches(answer: &[u8], forms: &[Vec<u8>], b64: &[Vec<u8>]) -> Vec<Span> {
    let mut hits = Vec::new();
    if some_layer_holds(answer, &|layer| holds_a_form(layer, forms, b64)) {
        let at: Vec<Span> = (0..answer.len()).map(|i| (i, i + 1)).collect();
        some_decoding(answer, Some(&at), 2 * NESTED_DEPTH, &mut |layer, at| {
            let at = at.unwrap_or_default();
            push_spans_of(layer, at, forms, &mut hits);
            if layer.iter().any(|&b| blank(b)) {
                let (mut compact, places) = blanks_left_out(layer);
                let compact_at: Vec<Span> = places.iter().map(|&k| at[k]).collect();
                push_spans_of(&compact, &compact_at, b64, &mut hits);
                wipe_vec(&mut compact);
            }
            false
        });
    }
    hits
}

/// One pass of `escape` over `bytes`; an escape that does not read stays as it is. With `at`, each byte out
/// keeps the span of the answer it stands for.
fn decoded_mapped(bytes: &[u8], at: Option<&[Span]>, escape: Escape) -> (Vec<u8>, Option<Vec<Span>>) {
    let (mut out, mut out_at) = (Vec::with_capacity(bytes.len()), at.map(|at| Vec::with_capacity(at.len())));
    each_decoded(bytes, escape, |b, i, n| {
        out.push(b);
        if let (Some(at), Some(out_at)) = (at, out_at.as_mut()) {
            out_at.push((at[i].0, at[i + n - 1].1));
        }
    });
    (out, out_at)
}

/// The forms of `value` one match finds: its base64 forms apart (the wrapped pass reads them), and
/// every form, longest first.
fn forms_of(value: &[u8]) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let mut b64 = Vec::new();
    for (alphabet, pad) in [(B64_STANDARD, true), (B64_STANDARD, false), (B64_URL, true), (B64_URL, false)] {
        b64.push(base64(value, alphabet, pad));
    }
    // PORTED FROM crates/oneiron-broker/src/strip.rs (FIX 6103, the offset cores): inside a longer base64 stream the value
    // starts at any byte offset; the characters that encode only its bytes are the same whatever stands around it.
    for alphabet in [B64_STANDARD, B64_URL] {
        for skip in 0..3 {
            let whole = (value.len().saturating_sub(skip) / 3) * 3;
            if whole >= 6 {
                b64.push(base64(&value[skip..skip + whole], alphabet, false));
            }
        }
    }
    longest_first_wiping_repeats(&mut b64);
    let mut forms = vec![value.to_vec(), json_escaped(value, true), json_escaped(value, false)];
    forms.extend(b64.iter().cloned());
    forms.push(percent_encoded(value, b"0123456789ABCDEF"));
    forms.push(percent_encoded(value, b"0123456789abcdef"));
    longest_first_wiping_repeats(&mut forms);
    (b64, forms)
}

/// Sorts forms longest first and drops a form equal to one before it, wiping the one it drops.
fn longest_first_wiping_repeats(forms: &mut Vec<Vec<u8>>) {
    forms.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    forms.dedup_by(|later, earlier| {
        let repeat = later == earlier;
        if repeat {
            wipe_vec(later);
        }
        repeat
    });
}

/// Replaces each form that STARTS before `limit`, longest first; gives the bytes out and where it
/// stopped (at `limit` or past it, at the end of a form that started before it).
fn strip_forms_before(answer: &[u8], forms: &[Vec<u8>], limit: usize, may_cut: &dyn Fn(usize) -> bool) -> (Vec<u8>, usize) {
    // Sized once for the most marks the shortest form allows: a buffer that grows leaves an unwiped copy behind.
    let shortest = forms.iter().map(Vec::len).min().unwrap_or(1).max(1);
    let mut out = Vec::with_capacity(answer.len() + (answer.len() / shortest) * STRIPPED.len().saturating_sub(shortest));
    let mut i = 0;
    'next: while i < limit {
        for f in forms {
            if answer[i..].starts_with(f) && may_cut(i) && may_cut(i + f.len()) {
                out.extend_from_slice(STRIPPED);
                i += f.len();
                continue 'next;
            }
        }
        out.push(answer[i]);
        i += 1;
    }
    (out, i)
}

/// A reply that arrives in parts (a stream, a media body), stripped as its parts pass: every plain
/// form and offset core of the placed value is replaced, also one that an edge between two parts
/// cuts, since as many bytes as the longest form are held back, and no character of a stream that is valid text
/// is cut. No mark is written here for a form wrapped over lines or under nested escapes: the final check reads
/// those in each part with the last bytes that left, and withholds the rest where one stands there; one that is
/// longer than those bytes and leaves in smaller parts is found only by the whole answer's release
/// ([`release_all`]). A stream is never cut for holding the value in a plain form (SC5): the value becomes its
/// mark and the stream goes on. Where what would leave still holds a value, the rest is withheld ([`StreamStrip::withheld`]).
// PORTED FROM crates/oneiron-broker/src/send/reply_forms.rs (FIX 6103: streamed and binary replies redact each form at its bytes as chunks pass).
pub struct StreamStrip {
    forms: Vec<Vec<u8>>,
    /// The base64 forms apart: the final check reads them also where blanks wrap them.
    b64: Vec<Vec<u8>>,
    held: Vec<u8>,
    keep: usize,
    /// The last `keep` bytes that left: a mark in the next part is judged with them.
    left: Vec<u8>,
    withheld: bool,
    /// False once the bytes seen are no valid text: from then on there is no character to cut.
    text: bool,
}

impl fmt::Debug for StreamStrip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "StreamStrip({} bytes held)", self.held.len())
    }
}

impl StreamStrip {
    /// A strip for the answer of one placed request: of the placed value, the kept value behind it and the
    /// client's secret.
    pub fn of(placed: &PlacedRequest) -> StreamStrip {
        let (b64, forms) = forms_of_all(&placed.values());
        // One byte more than hides the longest form: the byte after a form is read before the form is cut out.
        let keep = forms.iter().map(Vec::len).max().unwrap_or(1);
        StreamStrip { forms, b64, held: Vec::new(), keep, left: Vec::new(), withheld: false, text: true }
    }
    /// True once the rest of the stream is withheld: a part, with the bytes that left before it, would have held
    /// a form of a value after its marks were written, or held a form that may not be cut (it starts or ends inside
    /// a character of valid text). Bytes that left before hold none; no later part is given.
    pub fn withheld(&self) -> bool {
        self.withheld
    }
    /// Takes the next part; gives back the bytes that may be released now.
    pub fn feed(&mut self, part: &[u8]) -> Vec<u8> {
        if self.withheld {
            return Vec::new();
        }
        // A growth of the held bytes wipes the buffer it leaves: they are not yet stripped.
        crate::envelope::reserve_wiping(&mut self.held, part.len());
        self.held.extend_from_slice(part);
        if self.held.len() <= self.keep {
            return Vec::new();
        }
        // What stays held starts between two characters, so the next part is read with whole characters before it.
        let text = self.still_text(false);
        let mut limit = self.held.len() - self.keep;
        while limit > (self.held.len() - self.keep).saturating_sub(3) && !between_characters(text, &self.held, limit) {
            limit -= 1;
        }
        let uncut = std::cell::Cell::new(false);
        let (out, stopped) = strip_forms_before(&self.held, &self.forms, limit, &|at| {
            let may = between_characters(text, &self.held, at);
            uncut.set(uncut.get() || !may);
            may
        });
        // A form that starts before the limit and may not be cut is whole in the held bytes: the stream is
        // withheld at once, before a byte of that form is among the bytes that leave.
        self.withheld = uncut.get();
        let mut rest = self.held.split_off(stopped);
        std::mem::swap(&mut self.held, &mut rest);
        wipe_vec(&mut rest);
        self.judged(out)
    }
    /// The end of the stream: the bytes held back, stripped; nothing where the stream was withheld ([`StreamStrip::end`] says so).
    pub fn finish(self) -> Vec<u8> {
        self.end().unwrap_or_default()
    }
    /// [`StreamStrip::finish`] that tells a withheld stream from one that ended: `secret.answer_withheld` where a
    /// part of it, or this end, was withheld.
    pub fn end(mut self) -> Result<Vec<u8>, Refusal> {
        let text = self.still_text(true);
        let (out, _) = strip_forms_before(&self.held, &self.forms, self.held.len(), &|at| between_characters(text, &self.held, at));
        wipe_vec(&mut self.held);
        let out = self.judged(out);
        if self.withheld { Err(answer_withheld(None, &self.forms, &self.b64)) } else { Ok(out) }
    }
    /// True while the bytes seen can be valid text, as the whole answer's pass asks of the whole answer. The held
    /// bytes of such a stream start between two characters, so they are read alone; a character that their end
    /// cuts is text until the stream ends there (`at_end`).
    fn still_text(&mut self, at_end: bool) -> bool {
        self.text = self.text && std::str::from_utf8(&self.held).map_or_else(|e| !at_end && e.error_len().is_none(), |_| true);
        self.text
    }
    /// The stream's end of THE FINAL CHECK ([`holds_a_value`], the function that judges a whole answer): `out`
    /// leaves only when it holds no value, read with the last bytes that left before it (a mark can complete a
    /// value across an edge). Otherwise it is wiped, and the rest of the stream is withheld: what left cannot be
    /// taken back. The check reads `keep` bytes back and no keystore: a spelling longer than that which left in
    /// small parts, and a value that only a keystore knows, are the whole answer's to find ([`release_all`]).
    fn judged(&mut self, mut out: Vec<u8>) -> Vec<u8> {
        let mut seen = Vec::with_capacity(self.left.len() + out.len());
        seen.extend_from_slice(&self.left);
        seen.extend_from_slice(&out);
        self.withheld |= holds_a_value(None, &self.forms, &self.b64, &seen);
        if self.withheld {
            for buffer in [&mut out, &mut seen, &mut self.held, &mut self.left] {
                wipe_vec(buffer);
            }
            return out;
        }
        self.left = seen.split_off(seen.len().saturating_sub(self.keep));
        out
    }
}

impl Drop for StreamStrip {
    fn drop(&mut self) {
        wipe_vec(&mut self.held);
        wipe_vec(&mut self.left);
        for f in self.forms.iter_mut().chain(self.b64.iter_mut()) {
            wipe_vec(f);
        }
    }
}

/// True when `at` is not inside a character of `bytes`: the byte there continues none that a lead byte within
/// the three before it opens. In valid text these are its character boundaries; bytes that are no text (`text`
/// is false) have no character to cut, and every place of them is one.
fn between_characters(text: bool, bytes: &[u8], at: usize) -> bool {
    let continues = |b: u8| b & 0xc0 == 0x80;
    !text
        || !bytes.get(at).is_some_and(|&b| continues(b))
        || !(1..=at.min(3)).any(|back| {
            let width = match bytes[at - back] {
                0xc0..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf7 => 4,
                _ => 0,
            };
            width > back && bytes[at - back + 1..at].iter().all(|&b| continues(b))
        })
}

/// Strips each base64 form of the value that whitespace cuts (a wrapped line of MIME or PEM), from
/// the first of its characters through the last. `None` when there is none.
// PORTED FROM crates/oneiron-broker/src/strip.rs (FIX 8560, 11564: base64 matched wrapped across whitespace).
fn strip_wrapped(answer: &[u8], b64: &[Vec<u8>]) -> Option<Vec<u8>> {
    if !answer.iter().any(|&b| blank(b)) {
        return None;
    }
    let (mut compact, at) = blanks_left_out(answer);
    let mut spans = Vec::new();
    let mut i = 0;
    'next: while i < compact.len() {
        for f in b64 {
            if compact[i..].starts_with(f) {
                let (start, end) = (at[i], at[i + f.len() - 1] + 1);
                if answer[start..end].iter().any(|&b| blank(b)) {
                    spans.push((start, end));
                }
                i += f.len();
                continue 'next;
            }
        }
        i += 1;
    }
    wipe_vec(&mut compact);
    (!spans.is_empty()).then(|| with_spans_stripped(answer, &spans))
}

/// How many layers of percent and JSON escapes are decoded to find the value; a run still escaped
/// past them is stripped whole (over-strip, never pass).
pub const NESTED_DEPTH: usize = 3;

/// Strips each run (a stretch between blanks, quotes and angle brackets) that is still escaped after
/// [`NESTED_DEPTH`] layers of percent and JSON escapes. A run that shows the value within them is the
/// cover check's ([`strip_uncovered`]), after the plain pass. `None` when there is none.
// PORTED FROM crates/oneiron-broker/src/strip.rs (FIX 8560, 11564: runs decoded through JSON and percent up to depth 3 in any order; deeper runs redacted whole).
fn strip_nested(answer: &[u8]) -> Option<Vec<u8>> {
    let edge = |b: u8| b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'<' | b'>');
    let mut spans = Vec::new();
    let mut i = 0;
    while i < answer.len() {
        if edge(answer[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < answer.len() && !edge(answer[i]) {
            i += 1;
        }
        let run = &answer[start..i];
        if !run.iter().any(|b| matches!(b, b'%' | b'\\')) {
            continue;
        }
        let mut layer = run.to_vec();
        let mut deeper = true;
        for _ in 0..=NESTED_DEPTH {
            let next = decoded_layer(&layer);
            let unchanged = next == layer;
            wipe_vec(&mut layer);
            layer = next;
            if unchanged {
                deeper = false;
                break;
            }
        }
        wipe_vec(&mut layer);
        if deeper {
            spans.push((start, i));
        }
    }
    (!spans.is_empty()).then(|| with_spans_stripped(answer, &spans))
}

/// One layer of the strip's decoding: JSON string unescaping, then percent decoding.
fn decoded_layer(bytes: &[u8]) -> Vec<u8> {
    let (mut json, _) = decoded_mapped(bytes, None, json_escape_at);
    let (out, _) = decoded_mapped(&json, None, percent_escape_at);
    wipe_vec(&mut json);
    out
}

/// What an escape at `i` of the bytes stands for: the bytes (one byte, or the UTF-8 of one character: at most
/// four), how many of them, and how many bytes the escape reads.
type Escape = fn(&[u8], usize) -> Option<([u8; 4], usize, usize)>;

/// The one walk of an escape over `bytes`: hands each byte out with the offset its escape starts at and the
/// bytes that reads; an escape that does not read is its own byte.
fn each_decoded(bytes: &[u8], escape: Escape, mut emit: impl FnMut(u8, usize, usize)) {
    let mut i = 0;
    while i < bytes.len() {
        let (decoded, count, n) = escape(bytes, i).unwrap_or(([bytes[i], 0, 0, 0], 1, 1));
        for &b in &decoded[..count] {
            emit(b, i, n);
        }
        i += n;
    }
}

/// THE ONE DECODER of the percent form, for the masking and for the final check: the byte `%XX` at `i` stands for.
fn percent_escape_at(bytes: &[u8], i: usize) -> Option<([u8; 4], usize, usize)> {
    if bytes[i] != b'%' || i + 2 >= bytes.len() {
        return None;
    }
    let (h, l) = (core_base::hex::nibble_any_case(bytes[i + 1])?, core_base::hex::nibble_any_case(bytes[i + 2])?);
    Some(([h << 4 | l, 0, 0, 0], 1, 3))
}

/// THE ONE DECODER of a JSON string escape, for the masking and for the final check, so the two never read an
/// answer differently: every escape the grammar has (`\"`, `\\`, `\/`, `\b`, `\f`, `\n`, `\r`, `\t`, `\uXXXX`),
/// to the UTF-8 of its character; a `\u` of a high surrogate reads the low one after it, as one character.
/// Half of a pair, and an escape the grammar does not have, do not read.
fn json_escape_at(bytes: &[u8], i: usize) -> Option<([u8; 4], usize, usize)> {
    if bytes[i] != b'\\' {
        return None;
    }
    let one = |b: u8| Some(([b, 0, 0, 0], 1, 2));
    match *bytes.get(i + 1)? {
        b @ (b'"' | b'\\' | b'/') => one(b),
        b'b' => one(0x08),
        b'f' => one(0x0c),
        b'n' => one(b'\n'),
        b'r' => one(b'\r'),
        b't' => one(b'\t'),
        b'u' => {
            let unit = |at: usize| {
                let digits = bytes.get(at..at + 6).filter(|escape| escape.starts_with(b"\\u"))?;
                digits[2..].iter().try_fold(0u32, |n, &b| core_base::hex::nibble_any_case(b).map(|d| n << 4 | u32::from(d)))
            };
            let (code, read) = match unit(i)? {
                high @ 0xd800..=0xdbff => (0x1_0000 + ((high - 0xd800) << 10) + (unit(i + 6).filter(|low| (0xdc00..=0xdfff).contains(low))? - 0xdc00), 12),
                code => (code, 6),
            };
            let mut utf8 = [0; 4];
            let count = char::from_u32(code)?.encode_utf8(&mut utf8).len();
            Some((utf8, count, read))
        }
        _ => None,
    }
}

fn json_escaped(value: &[u8], escape_slash: bool) -> Vec<u8> {
    // The longest escape is six bytes: sized once, so no unwiped copy is left by a growth.
    let mut out = Vec::with_capacity(value.len() * 6);
    for &b in value {
        match b {
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'/' if escape_slash => out.extend_from_slice(b"\\/"),
            0x00..=0x1f => out.extend_from_slice(format!("\\u{b:04x}").as_bytes()),
            _ => out.push(b),
        }
    }
    out
}

const B64_STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const B64_URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64(value: &[u8], alphabet: &[u8; 64], pad: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len().div_ceil(3) * 4);
    for chunk in value.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        let chars = chunk.len() + 1;
        for k in 0..4 {
            if k < chars {
                out.push(alphabet[((n >> (18 - 6 * k)) & 63) as usize]);
            } else if pad {
                out.push(b'=');
            }
        }
    }
    out
}

/// The one percent encoder of the workspace: every byte outside the unreserved set written as `%XX`, with the
/// sixteen digits given. The masks of a kept value use it, and a host writes a request's query with it.
pub fn percent_encoded(value: &[u8], hex: &[u8; 16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len() * 3);
    for &b in value {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b);
        } else {
            out.extend_from_slice(&[b'%', hex[(b >> 4) as usize], hex[(b & 15) as usize]]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_sorted_by_the_packs_table_and_an_unlisted_shape_passes_as_unlisted() {
        let table = RequestTable {
            shapes: vec![
                RequestShape { host: "api.github.com".into(), method: "GET".into(), path: "/repos/*/*/issues".into(), class: RequestClass::Read },
                RequestShape { host: "api.github.com".into(), method: "DELETE".into(), path: "/repos/**".into(), class: RequestClass::Destructive },
                RequestShape { host: "api.stripe.com".into(), method: "POST".into(), path: "/v1/charges".into(), class: RequestClass::Pay },
            ],
        };
        let req = |host: &str, method: &str, path: &str| OutsideRequest { host: host.into(), method: method.into(), path: path.into() };
        assert_eq!(classify(&table, &req("api.github.com", "get", "/repos/a/b/issues?page=2")), Classified::Listed(RequestClass::Read));
        assert_eq!(classify(&table, &req("api.github.com", "DELETE", "/repos/a/b")), Classified::Listed(RequestClass::Destructive));
        assert_eq!(classify(&table, &req("api.github.com", "GET", "/repos/a/b/issues/7")), Classified::Unlisted);
        assert_eq!(classify(&table, &req("api.stripe.com", "POST", "/v1/charges")), Classified::Listed(RequestClass::Pay));
        assert_eq!(classify(&table, &req("example.org", "GET", "/")), Classified::Unlisted);
    }

    #[test]
    fn a_destination_admits_its_host_and_its_subdomains_only_when_it_says_so() {
        let exact = Destination { host: "api.openai.com".into(), subdomains: false };
        let wide = Destination { host: "googleapis.com".into(), subdomains: true };
        assert!(destination_admits(&exact, "API.openai.com"));
        assert!(!destination_admits(&exact, "eu.api.openai.com"));
        assert!(destination_admits(&wide, "gmail.googleapis.com"));
        assert!(!destination_admits(&wide, "evilgoogleapis.com"));
    }

    #[test]
    fn the_value_under_nested_percent_and_json_escapes_is_stripped_and_a_deeper_run_goes_whole() {
        let value = b"tok/en+value-1";
        let once = percent_encoded(value, b"0123456789ABCDEF");
        let twice = percent_encoded(&once, b"0123456789abcdef");
        let json_in_percent = percent_encoded(&json_escaped(value, true), b"0123456789ABCDEF");
        assert_eq!(strip_value(&[&b"next="[..], &once, b" done"].concat(), value), [&b"next="[..], STRIPPED, b" done"].concat(), "one layer: the plain form");
        let every_byte: Vec<u8> = value.iter().flat_map(|b| format!("%{b:02x}").into_bytes()).collect();
        for hidden in [&twice, &json_in_percent, &every_byte] {
            let answer = [&b"next="[..], hidden, b" done"].concat();
            assert_eq!(strip_value(&answer, value), [STRIPPED, b" done"].concat(), "{}", String::from_utf8_lossy(hidden));
        }
        // Four layers: the run goes whole, whatever it holds.
        let mut deep = b"x".to_vec();
        for _ in 0..5 {
            deep = percent_encoded(&[&b"%"[..], &deep].concat(), b"0123456789ABCDEF");
        }
        assert_eq!(strip_value(&[&deep[..], b" kept"].concat(), value), [STRIPPED, b" kept"].concat());
        // Prose with an escape that does not hide the value is left alone.
        assert_eq!(strip_value(b"50% off a%20b", value), b"50% off a%20b");
    }

    /// The second reader's MED: a run that holds one plain form and a second occurrence escaped
    /// otherwise goes whole; the plain pass alone would leave the second.
    #[test]
    fn a_run_with_a_plain_form_and_a_second_escaped_occurrence_goes_whole() {
        let value = b"tok/en+value-1";
        let once = percent_encoded(value, b"0123456789ABCDEF");
        let lower_every_byte: Vec<u8> = value.iter().flat_map(|b| format!("%{b:02x}").into_bytes()).collect();
        let answer = [&b"a="[..], &once, b"&b=", &lower_every_byte, b" done"].concat();
        assert_eq!(strip_value(&answer, value), [STRIPPED, b" done"].concat(), "{}", String::from_utf8_lossy(&answer));
        // Two plain forms in one run: the plain pass strips each.
        let answer = [&b"a="[..], &once, b"&b=", &json_escaped(value, true), b" done"].concat();
        assert_eq!(strip_value(&answer, value), [&b"a="[..], STRIPPED, b"&b=", STRIPPED, b" done"].concat());
        // One plain form alone keeps the run around it.
        assert_eq!(strip_value(&[&b"a="[..], &once, b"&b=2 done"].concat(), value), [&b"a="[..], STRIPPED, b"&b=2 done"].concat());
    }

    /// The tests' own layer of decoding, written apart from the strip's so a fault in the strip's
    /// decoder is not also the oracle's: JSON string escapes (`\"`, `\\`, `\/`, `\n`, `\r`, `\t`, `\u00XX`), then
    /// percent escapes in either case of hex.
    fn layer_decoded_apart(bytes: &[u8]) -> Vec<u8> {
        let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16)).map(|d| d as u8);
        let mut json = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let unicode = (bytes[i..].starts_with(b"\\u00")).then(|| Some(hex(bytes.get(i + 4))? << 4 | hex(bytes.get(i + 5))?)).flatten();
            match (bytes[i], bytes.get(i + 1), unicode) {
                (_, _, Some(b)) => (json.push(b), i += 6),
                (b'\\', Some(&c @ (b'"' | b'\\' | b'/')), _) => (json.push(c), i += 2),
                (b'\\', Some(b'n'), _) => (json.push(b'\n'), i += 2),
                (b'\\', Some(b'r'), _) => (json.push(b'\r'), i += 2),
                (b'\\', Some(b't'), _) => (json.push(b'\t'), i += 2),
                (b, _, _) => (json.push(b), i += 1),
            };
        }
        let mut out = Vec::new();
        let mut i = 0;
        while i < json.len() {
            match (json[i], hex(json.get(i + 1)), hex(json.get(i + 2))) {
                (b'%', Some(h), Some(l)) => (out.push(h << 4 | l), i += 3),
                (b, _, _) => (out.push(b), i += 1),
            };
        }
        out
    }

    /// The second reader's HIGH: no decoding of a stripped answer holds the value, however the
    /// plain forms and the escaped occurrences overlap or repeat. Random values over the whole
    /// watchable alphabet, random nestings of every escape the strip reads (percent in either case
    /// of hex, every byte or only the needed ones; JSON with and without `\/`, and as `\u00XX`), up to
    /// [`NESTED_DEPTH`] layers, side by side, overlapping and next to plain forms.
    #[test]
    fn no_decoding_of_a_stripped_answer_holds_the_value_under_any_nesting_of_the_escapes_the_strip_reads() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below as u64) as usize
        };
        assert!(!watchable(b"redacted") && !watchable(b"[redacted"), "a value inside the mark is refused: every stripped answer would hold it");
        let alphabet: Vec<u8> = (0x21..=0x7e).filter(|b| *b != b'%').collect();
        for case in 0..4000 {
            let value: Vec<u8> = (0..8 + next(17)).map(|_| alphabet[next(alphabet.len())]).collect();
            assert!(watchable(&value));
            let mut answer = b"KEEP ".to_vec();
            for _ in 0..1 + next(3) {
                let mut piece = match next(4) {
                    0 => value.clone(),
                    1 => [&value[..], &value[next(value.len())..]].concat(),
                    2 => [&value[..next(value.len())], &value[..]].concat(),
                    _ => base64(&value, if next(2) == 0 { B64_STANDARD } else { B64_URL }, next(2) == 0),
                };
                for _ in 0..next(NESTED_DEPTH + 1) {
                    piece = match next(6) {
                        0 => percent_encoded(&piece, b"0123456789ABCDEF"),
                        1 => percent_encoded(&piece, b"0123456789abcdef"),
                        2 => piece.iter().flat_map(|b| format!("%{b:02x}").into_bytes()).collect(),
                        3 => json_escaped(&piece, true),
                        4 => json_escaped(&piece, false),
                        _ => piece.iter().flat_map(|b| format!("\\u{b:04X}").into_bytes()).collect(),
                    };
                }
                answer.extend_from_slice([&b""[..], b"&k=", b" ", b"\"", b"=", b"%20"][next(6)]);
                answer.extend_from_slice(&piece);
                if next(2) == 0 {
                    answer.extend_from_slice(&value);
                }
            }
            answer.extend_from_slice(b" KEEP");
            let out = strip_value(&answer, &value);
            // The value, and its whole base64 in both alphabets with and without padding, in no layer.
            let mut promised = vec![value.clone()];
            for alphabet in [B64_STANDARD, B64_URL] {
                promised.push(base64(&value, alphabet, false));
            }
            let mut layer = out.clone();
            for depth in 0..=NESTED_DEPTH {
                for form in &promised {
                    assert!(!layer.windows(form.len()).any(|w| w == form.as_slice()), "case {case}, depth {depth}, form {}: {} -> {}", String::from_utf8_lossy(form), String::from_utf8_lossy(&answer), String::from_utf8_lossy(&out));
                }
                layer = layer_decoded_apart(&layer);
            }
            assert!(out.starts_with(b"KEEP ") && out.ends_with(b" KEEP"), "case {case}: over-stripped {}", String::from_utf8_lossy(&out));
        }
    }

    /// The door the Gate calls: an answer that carries the value's base64 inside a JSON string whose
    /// every byte is percent-encoded comes out of [`PlacedRequest::strip_answer`] without it, under any
    /// alphabet and padding, and the words around it stay.
    #[test]
    fn a_placed_requests_answer_releases_no_base64_of_the_value_inside_a_layer_of_escapes() {
        let value = b"a-value-of-forty-bytes-that-is-no-key-01".to_vec();
        let placed = PlacedRequest { host: "h".into(), method: "GET".into(), path: "/".into(), header_name: "authorization".into(), header_value: Vec::new(), value: value.clone(), kept: Vec::new(), client_secret: Vec::new() };
        for (alphabet, pad) in [(B64_STANDARD, true), (B64_STANDARD, false), (B64_URL, true), (B64_URL, false)] {
            let encoded = base64(&value, alphabet, pad);
            let escaped: Vec<u8> = json_escaped(&encoded, true).iter().flat_map(|b| format!("%{b:02x}").into_bytes()).collect();
            let answer = [&b"{\"note\": \"before\", \"blob\": \""[..], &escaped, b"\", \"after\": 1}"].concat();
            let out = placed.strip_answer(&answer);
            let mut layer = out.clone();
            for _ in 0..=NESTED_DEPTH {
                assert!(!layer.windows(encoded.len()).any(|w| w == encoded.as_slice()), "{}", String::from_utf8_lossy(&out));
                layer = layer_decoded_apart(&layer);
            }
            // The run goes as a mark; a padding left beside it (`%3d`) holds nothing of the value.
            assert!(out.starts_with(&[&b"{\"note\": \"before\", \"blob\": \""[..], STRIPPED].concat()) && out.ends_with(b"\", \"after\": 1}"), "{}", String::from_utf8_lossy(&out));
        }
    }

    /// The second reader's MED and LOW on run 5: the value's base64 wrapped over lines INSIDE a
    /// decoded layer comes out of [`PlacedRequest::strip_answer`] without it: wrapped by JSON's own
    /// `\n`, `\r\n` and `\t` escapes in a JSON string, by `%0d%0a`, and by real CR LF under a JSON
    /// and a percent layer. No layer of the answer, with its blanks left out, holds the base64.
    #[test]
    fn a_placed_requests_answer_releases_no_base64_of_the_value_wrapped_inside_a_layer_of_escapes() {
        let value = b"a-value-of-forty-bytes-that-is-no-key-01".to_vec();
        let placed = PlacedRequest { host: "h".into(), method: "GET".into(), path: "/".into(), header_name: "authorization".into(), header_value: Vec::new(), value: value.clone(), kept: Vec::new(), client_secret: Vec::new() };
        for (alphabet, pad) in [(B64_STANDARD, true), (B64_STANDARD, false), (B64_URL, true), (B64_URL, false)] {
            let encoded = base64(&value, alphabet, pad);
            let core = base64(&value, alphabet, false);
            let wrapped_by = |joint: &[u8]| encoded.chunks(20).collect::<Vec<_>>().join(joint);
            let under_two_layers: Vec<u8> = json_escaped(&wrapped_by(b"\r\n"), true).iter().flat_map(|b| format!("%{b:02x}").into_bytes()).collect();
            for blob in [wrapped_by(br"\n"), wrapped_by(br"\r\n"), wrapped_by(br"\t"), wrapped_by(b"%0d%0a"), under_two_layers] {
                let answer = [&b"{\"note\": \"before\", \"blob\": \""[..], &blob, b"\", \"after\": 1}"].concat();
                let out = placed.strip_answer(&answer);
                let mut layer = out.clone();
                for depth in 0..=NESTED_DEPTH {
                    let compact: Vec<u8> = layer.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
                    assert!(!compact.windows(core.len()).any(|w| w == core.as_slice()), "depth {depth}: {}", String::from_utf8_lossy(&out));
                    layer = layer_decoded_apart(&layer);
                }
                assert!(out.starts_with(&[&b"{\"note\": \"before\", \"blob\": \""[..], STRIPPED].concat()) && out.ends_with(b"\", \"after\": 1}"), "{}", String::from_utf8_lossy(&out));
            }
        }
    }

    #[test]
    fn a_reply_in_parts_is_stripped_as_it_passes_also_where_an_edge_cuts_a_form() {
        let value = b"a-value-of-forty-bytes-that-is-no-key-01".to_vec();
        let placed = PlacedRequest { host: "h".into(), method: "GET".into(), path: "/".into(), header_name: "authorization".into(), header_value: Vec::new(), value: value.clone(), kept: Vec::new(), client_secret: Vec::new() };
        let answer = [&b"start "[..], &value, b" mid ", &base64(&value, B64_URL, false), b" end"].concat();
        let (whole, _) = strip_forms_before(&answer, &forms_of(&value).1, answer.len(), &|_| true);
        for size in [1, 3, 7, 40, 1000] {
            let mut strip = StreamStrip::of(&placed);
            let mut out = Vec::new();
            for part in answer.chunks(size) {
                out.extend(strip.feed(part));
            }
            out.extend(strip.finish());
            assert_eq!(out, whole, "parts of {size}");
        }
        assert_eq!(whole, [&b"start "[..], STRIPPED, b" mid ", STRIPPED, b" end"].concat());
    }

    #[test]
    fn the_base64_of_the_value_wrapped_over_lines_is_stripped() {
        let value = b"a-value-of-forty-bytes-that-is-no-key-01";
        let encoded = base64(&[&b"head "[..], value, b" tail"].concat(), B64_STANDARD, true);
        for width in [4, 16, 76] {
            let wrapped: Vec<u8> = encoded.chunks(width).collect::<Vec<_>>().join(&b"\r\n"[..]);
            let stripped = strip_value(&wrapped, value);
            assert!(stripped.windows(STRIPPED.len()).any(|w| w == STRIPPED), "width {width}");
            let rest: Vec<u8> = stripped.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
            let core = base64(&value[1..40], B64_STANDARD, false);
            assert!(!rest.windows(core.len()).any(|w| w == core.as_slice()), "width {width}");
        }
        assert_eq!(strip_value(b"no value here\n", value), b"no value here\n");
    }

    #[test]
    fn the_base64_of_the_value_at_any_offset_of_a_longer_stream_is_stripped() {
        let value = b"a-value-of-forty-bytes-that-is-no-key-01";
        for (before, after) in [(&b""[..], &b"!"[..]), (b"x", b""), (b"xy", b"tail"), (b"xyz", b"q")] {
            let stream = [before, &value[..], after].concat();
            for alphabet in [B64_STANDARD, B64_URL] {
                let encoded = base64(&stream, alphabet, true);
                let stripped = strip_value(&encoded, value);
                assert!(stripped.windows(STRIPPED.len()).any(|w| w == STRIPPED), "offset {}", before.len());
                // At most the two edge characters on each side of the value's bytes remain of them.
                assert!(stripped.len() <= encoded.len() - (value.len() * 4 / 3) + STRIPPED.len() + 8, "offset {}", before.len());
            }
        }
    }

    #[test]
    fn broker_strips_nested_when_forms_empty_and_validates_host_and_query() {
        use crate::SecretValue;
        use crate::custody::{PutAsk, PutBy, put};
        use core_base::fingerprint::Purpose;
        use core_rows::scope::{Moment, Place};

        let p = Purpose::new("test.broker.t3_nested_host_query");
        let owner = Id::of(p, &[b"owner"]);
        let account = Id::of(p, &[b"account"]);
        let place = Place::whole_world(Id::of(p, &[b"world"]));
        let secret = b"sk-nested-empty-forms-0123456789";

        let mut ks = Keystore::in_memory();
        let ask = PutAsk {
            place,
            bindings: vec![Binding {
                account,
                destination: Destination {
                    host: "api.example.com".into(),
                    subdomains: false,
                },
                purpose: Name::new("mail.message.send"),
            }],
            placement: Placement::BearerHeader,
            paid: false,
            by: PutBy::Owner(owner),
            now: Moment(10),
        };
        put(&mut ks, SecretValue::new(secret.to_vec()), ask).expect("put secret");

        // Build > NESTED_DEPTH percent-encoded and mixed JSON+percent runs hiding the secret:
        // with forms.is_empty(), strip_nested must still run when keystore.knows_a_value().
        let mut deep_percent: Vec<u8> = secret
            .iter()
            .flat_map(|b| format!("%{b:02x}").into_bytes())
            .collect();
        for _ in 0..6 {
            deep_percent = percent_encoded(&deep_percent, b"0123456789ABCDEF");
        }
        let mut deep_json_percent: Vec<u8> = secret
            .iter()
            .flat_map(|b| format!("\\u00{b:02x}").into_bytes())
            .collect();
        for _ in 0..4 {
            deep_json_percent = percent_encoded(&deep_json_percent, b"0123456789ABCDEF");
            deep_json_percent = json_escaped(&deep_json_percent, true);
        }

        for (label, encoded) in [
            ("deep_percent", &deep_percent),
            ("deep_json_percent", &deep_json_percent),
        ] {
            let answer = [&b"before "[..], encoded.as_slice(), b" after"].concat();
            let expected = [&b"before "[..], STRIPPED, b" after"].concat();

            // broker::released with empty forms strips the nested run.
            let got = released(Some(&ks), &[], &answer).expect(label);
            assert_eq!(got, expected, "released ({label})");

            // ReleasePrefix::marked directly with empty forms strips the nested run.
            let prefix = ReleasePrefix::new(&ks, None, &[]);
            assert_eq!(prefix.marked(&answer), expected, "marked ({label})");

            // ReleasePrefix streaming across arbitrary chunks strips the nested run.
            let mut stream = ReleasePrefix::new(&ks, None, &[]);
            let mut out = Vec::new();
            for chunk in answer.chunks(7) {
                out.extend_from_slice(&stream.feed(chunk).expect(label));
            }
            out.extend_from_slice(&stream.finish().expect(label));
            assert!(out.starts_with(b"before "), "stream prefix ({label})");
            assert!(out.ends_with(b" after"), "stream suffix ({label})");
            assert!(
                out.windows(STRIPPED.len()).any(|w| w == STRIPPED),
                "stream redacted ({label})"
            );
            assert!(
                !out.windows(secret.len()).any(|w| w == secret),
                "stream secret leaked ({label})"
            );
            assert!(
                !out.contains(&b'%') && !out.contains(&b'\\'),
                "stream escape leaked ({label})"
            );
        }

        // Shallow 1-layer percent and JSON encodings of the keystore secret with empty forms are
        // withheld by the final check in both released and ReleasePrefix.
        let one_percent: Vec<u8> = secret
            .iter()
            .flat_map(|b| format!("%{b:02x}").into_bytes())
            .collect();
        let one_json: Vec<u8> = secret
            .iter()
            .flat_map(|b| format!("\\u00{b:02x}").into_bytes())
            .collect();
        for (label, encoded) in [("one_percent", &one_percent), ("one_json", &one_json)] {
            let err = released(Some(&ks), &[], encoded).expect_err(label);
            assert_eq!(err.word, words::ANSWER_WITHHELD, "released ({label})");
            let mut stream = ReleasePrefix::new(&ks, None, &[]);
            let res = stream
                .feed(encoded)
                .and_then(|_| stream.finish());
            assert_eq!(
                res.expect_err(label).word,
                words::ANSWER_WITHHELD,
                "ReleasePrefix ({label})"
            );
        }

        // An empty keystore (knows_a_value() == false) leaves nested runs untouched.
        let empty_ks = Keystore::in_memory();
        assert_eq!(
            released(Some(&empty_ks), &[], &deep_percent).expect("empty keystore"),
            deep_percent
        );

        // destination_admits rejects malformed hostnames and empty hosts while preserving valid
        // host, subdomain, and explicit authority port/IPv6 matches.
        let wide = Destination {
            host: "googleapis.com".into(),
            subdomains: true,
        };
        assert!(destination_admits(&wide, "gmail.googleapis.com"));
        assert!(destination_admits(&wide, "gmail.googleapis.com."));
        for bad in [
            "attacker.example?.googleapis.com",
            "",
            ".",
            ".googleapis.com",
            "a..googleapis.com",
            "-bad.googleapis.com",
            "bad-.googleapis.com",
            "user@googleapis.com",
            "attacker.example/googleapis.com",
            "attacker.example#googleapis.com",
            "gmail.googleapis.com:443",
            "gmail.googleapis.com\r\n",
        ] {
            assert!(!destination_admits(&wide, bad), "must reject {bad:?}");
        }
        let empty_dest = Destination {
            host: String::new(),
            subdomains: true,
        };
        assert!(!destination_admits(&empty_dest, "googleapis.com"));

        let with_port = Destination {
            host: "box.example:9443".into(),
            subdomains: false,
        };
        assert!(destination_admits(&with_port, "box.example:9443"));
        assert!(!destination_admits(&with_port, "box.example:443"));
        assert!(!destination_admits(&with_port, "box.example"));
        let v6_port = Destination {
            host: "[::1]:8080".into(),
            subdomains: false,
        };
        assert!(destination_admits(&v6_port, "[::1]:8080"));
        assert!(!destination_admits(&v6_port, "[::1]:9090"));

        // plain_path rejects CR/LF and other control/non-visible bytes in query strings while
        // still accepting valid percent-encoded query strings.
        assert!(plain_path("/v1/items?a=1&b=hello%20world"));
        for bad_path in [
            "/v1/items?a=1\r\nX-Injected: yes",
            "/v1/items?a=1\r",
            "/v1/items?a=1\n",
            "/v1/items?a=1\0",
            "/v1/items?a=1 2",
            "/v1/items?a=1\x7f",
        ] {
            assert!(!plain_path(bad_path), "must reject {bad_path:?}");
        }
    }
}
