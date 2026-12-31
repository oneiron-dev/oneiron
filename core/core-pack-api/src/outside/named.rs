//! A named send (row named-send-and-reply-contract): one Owner entry of a wire's `<wire>.servers`
//! map, read strictly ([`Endpoint`]), and the envelope one named request is built in ([`Frame`]);
//! beside them, what a pack's reader of a named answer yields ([`Reader`]) and what the core keeps
//! of a named send for the act's run again ([`Outcome`]).
//!
//! Forms only: no request path of this cut reads them, and nothing leaves by them. A legacy
//! [`RequestFrame`] is written, read and sent as before; a named frame is none, and no request's
//! bytes read as a named frame.
//!
//! Every refusal here ends in one of [`words`] with a fixed sentence: it never repeats what it was
//! handed, so a token or a password written into an entry or a path reaches no receipt and no log.

use crate::outside::RequestFrame;
use crate::outside::socket::SocketTerms;
use core::net::{Ipv4Addr, Ipv6Addr};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::setting::Value;
use core_rows::form;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The words a named endpoint, a path of one and a named frame are refused with. Not in
/// [`crate::words::ALL`] yet: no request path of this cut refuses with them.
pub mod words {
    use core_base::register::Name;
    /// The entry is not a named endpoint map, lacks a URL, or has a malformed value.
    pub const SHAPE: Name = Name::new("pack.named_shape");
    /// The URL is neither `https://` nor `http://`, or plain `http` reaches a host that is not a
    /// literal loopback address.
    pub const SCHEME: Name = Name::new("pack.named_scheme");
    /// The URL names a user, or a user and a password, before its host.
    pub const USERINFO: Name = Name::new("pack.named_userinfo");
    /// The URL or the path carries a query or a fragment.
    pub const QUERY_OR_FRAGMENT: Name = Name::new("pack.named_query_or_fragment");
    /// The host or the port does not read.
    pub const AUTHORITY: Name = Name::new("pack.named_authority");
    /// The path does not start with a slash, or a segment of it is empty inside it, a dot segment,
    /// percent-encoded or of other characters than letters, digits and `-._~`.
    pub const PATH: Name = Name::new("pack.named_path");
    /// The URL or the path holds a control character.
    pub const CONTROL: Name = Name::new("pack.named_control");
    /// The login's handle without the account's, or the account's without the login's, or a handle
    /// that is not the hex of an id.
    pub const HANDLES: Name = Name::new("pack.named_handles");
    /// The transport is neither `json` nor `sse`, or the entry names none: none is inferred.
    pub const TRANSPORT: Name = Name::new("pack.named_transport");
    /// The bytes are no named frame.
    pub const FRAME: Name = Name::new("pack.named_frame");
    /// Every word above.
    pub const ALL: &[Name] = &[
        SHAPE,
        SCHEME,
        USERINFO,
        QUERY_OR_FRAGMENT,
        AUTHORITY,
        PATH,
        CONTROL,
        HANDLES,
        TRANSPORT,
        FRAME,
    ];
}

/// The purpose of an endpoint's digest ([`Endpoint::digest`]).
pub const PURPOSE_ENDPOINT: Purpose = Purpose::new("pack.named_endpoint");

/// How a named endpoint answers: one JSON answer, or a stream of server-sent events. Read from its
/// text alone: a transport is never inferred from a URL, a path or a header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Json,
    Sse,
}

impl Transport {
    /// The transport this text names: `json` or `sse`, and nothing else (no other case, no blank).
    pub fn parse(text: &str) -> Result<Transport, Refusal> {
        match text {
            "json" => Ok(Transport::Json),
            "sse" => Ok(Transport::Sse),
            _ => Err(Refusal::new(words::TRANSPORT, "a transport is json or sse")),
        }
    }

    /// Its text, as an entry writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            Transport::Json => "json",
            Transport::Sse => "sse",
        }
    }
}

const URL: &str = "url";
const TRANSPORT: &str = "transport";
const SOCKET: &str = "socket";
const LOGIN: &str = "login";
const ACCOUNT: &str = "account";
const USAGE_URL: &str = "usage_url";
const ON_DEVICE: &str = "on_device";
/// The keys an entry may hold; an entry with another one is refused.
const KEYS: [&str; 7] = [URL, TRANSPORT, SOCKET, LOGIN, ACCOUNT, USAGE_URL, ON_DEVICE];

/// One Owner entry of a `<wire>.servers` map, read strictly ([`Endpoint::parse`]): the fields are
/// its canonical reading, and [`Endpoint::value`] writes it back as the one map it reads from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The authority a request goes to, with its effective port whether the URL writes it or
    /// leaves the scheme's default (`box.example:9443`, `box.example:443`, `[::1]:8080`); the
    /// port alone is [`Endpoint::port`].
    pub host: String,
    /// The name TLS verifies, with no port and no brackets: `box.example`, `::1`.
    pub server_name: String,
    /// What every request's path starts with: `""`, or plain segments with no trailing slash
    /// (`/infer/v1`).
    pub base: String,
    /// The effective port: the one the URL writes, else 443 for `https` and 80 for `http`.
    pub port: u16,
    /// True for `https`; false for `http`, which reaches a literal loopback address alone.
    pub tls: bool,
    /// The kept login's handle: named together with `account`, or neither is.
    pub login: Option<Id>,
    /// The account's handle at the far side: named together with `login`, or neither is.
    pub account: Option<Id>,
    pub transport: Transport,
    /// Socket terms offered by this entry alone. `transport` remains the HTTP fallback.
    pub socket: Option<SocketTerms>,
    /// Where a person reads the endpoint's usage: shown, never fetched, and read as strictly as the
    /// URL, so it carries no credential (no user, no query, no fragment).
    pub usage_url: Option<String>,
    /// Explicit Owner attestation that a canonical literal loopback endpoint (`127.0.0.1` or
    /// `::1`) runs strictly on this machine and never relays off-device. Defaults strictly to
    /// `false` when omitted.
    pub on_device: bool,
    /// The id of this entry's canonical map ([`Endpoint::value`]) under [`PURPOSE_ENDPOINT`]: of
    /// the entry alone, whatever else the map of servers holds. Another base, port, transport,
    /// handle, usage URL, `on_device` flag or set of socket terms is another digest.
    pub digest: Id,
}

impl Endpoint {
    /// Reads one entry of a `<wire>.servers` map: `url` and `transport`, optional `login` and
    /// `account` (the hex of an id each, both or neither), optional `usage_url`, an optional
    /// `socket` map and an optional boolean `on_device` attestation (defaulting to `false`,
    /// accepted as `true` only on canonical literal loopback `127.0.0.1` or `::1`). A URL is
    /// `https://`, or `http://` to a literal loopback address (`127.0.0.1`, `[::1]`); then a host
    /// in lower case (a name, an IPv4 address, or an IPv6 address in brackets, each written its one
    /// way), an optional port, and an optional base of plain segments. Refused, each with its word
    /// ([`words`]): another type or key, a user before the host, a query, a fragment, a dot,
    /// percent-encoded or empty segment inside the path, a control character, a host or a port that
    /// does not read, one handle without the other, another transport or none, or a non-boolean or
    /// non-canonical-loopback `on_device`.
    pub fn parse(value: &Value) -> Result<Endpoint, Refusal> {
        let entry = entry(value)?;
        let url = Url::read(text(entry, URL)?.ok_or_else(|| shape("the entry names no url"))?)?;
        let transport = text(entry, TRANSPORT)?
            .ok_or_else(|| Refusal::new(words::TRANSPORT, "the entry names no transport"))?;
        let transport = Transport::parse(transport)?;
        let (login, account) = handles(text(entry, LOGIN)?, text(entry, ACCOUNT)?)?;
        let usage_url = text(entry, USAGE_URL)?
            .map(Url::read)
            .transpose()?
            .map(|url| url.text());
        let socket = entry.get(SOCKET).map(SocketTerms::parse).transpose()?;
        let on_device = match entry.get(ON_DEVICE) {
            None => false,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => return Err(shape("on_device is a boolean")),
        };
        if on_device && !matches!(url.name.as_str(), "127.0.0.1" | "::1") {
            return Err(shape("on_device requires a canonical loopback host"));
        }
        let canonical = entry_value(
            url.text(),
            transport,
            login,
            account,
            usage_url.as_deref(),
            socket,
            on_device,
        );
        Ok(Endpoint {
            host: with_port(&url.name, url.port),
            server_name: url.name,
            base: url.base,
            port: url.port,
            tls: url.tls,
            login,
            account,
            transport,
            socket,
            usage_url,
            on_device,
            digest: digest_of(&canonical),
        })
    }

    /// The entry as its one map: the URL written its canonical way (no default port, no trailing
    /// slash), the transport, and the handles, usage URL, socket terms and `on_device: true` when
    /// set (`on_device: false` is omitted). [`Endpoint::parse`] reads it back as this endpoint.
    pub fn value(&self) -> Value {
        let url = url_text(self.tls, &self.server_name, self.port, &self.base);
        let usage_url = self.usage_url.as_deref();
        entry_value(
            url,
            self.transport,
            self.login,
            self.account,
            usage_url,
            self.socket,
            self.on_device,
        )
    }

    /// The path of a request to this endpoint: the base, then `suffix`, which starts with a slash
    /// and is plain segments, with one trailing slash at most. With a root base it is `suffix`;
    /// with `/infer/v1`, `/chat` gives `/infer/v1/chat`: never two slashes in a row, never a dot
    /// segment. Refused with the words of a URL's path, repeating nothing of `suffix`.
    pub fn path(&self, suffix: &str) -> Result<String, Refusal> {
        clean(suffix)?;
        if suffix != "/" {
            plain_path(suffix.strip_suffix('/').unwrap_or(suffix))?;
        }
        Ok(format!("{}{suffix}", self.base))
    }
}

/// The map of an entry, with no key but a named endpoint's.
fn entry(value: &Value) -> Result<&BTreeMap<String, Value>, Refusal> {
    let entry = value
        .as_map()
        .ok_or_else(|| shape("a named endpoint is a map"))?;
    match entry.keys().all(|key| KEYS.contains(&key.as_str())) {
        true => Ok(entry),
        false => Err(shape("the entry holds a key a named endpoint has not")),
    }
}

/// The text under `key`, when the entry names one.
fn text<'a>(entry: &'a BTreeMap<String, Value>, key: &str) -> Result<Option<&'a str>, Refusal> {
    match entry.get(key) {
        None => Ok(None),
        Some(Value::Text(text)) => Ok(Some(text)),
        Some(_) => Err(shape("a value of the entry is not text")),
    }
}

fn shape(why: &str) -> Refusal {
    Refusal::new(words::SHAPE, why)
}

/// The login's and the account's handles: both, or neither.
fn handles(
    login: Option<&str>,
    account: Option<&str>,
) -> Result<(Option<Id>, Option<Id>), Refusal> {
    match (login, account) {
        (Some(login), Some(account)) => Ok((Some(handle(login)?), Some(handle(account)?))),
        (None, None) => Ok((None, None)),
        _ => Err(Refusal::new(
            words::HANDLES,
            "a login and an account are named together",
        )),
    }
}

/// An id from the one hex it is written as ([`Id::to_hex`]).
fn handle(text: &str) -> Result<Id, Refusal> {
    let id = core_base::hex::decode::<33>(text).and_then(|stored| Id::from_stored(&stored));
    id.ok_or_else(|| Refusal::new(words::HANDLES, "a handle is the hex of an id"))
}

/// The one map an entry is written as.
fn entry_value(
    url: String,
    transport: Transport,
    login: Option<Id>,
    account: Option<Id>,
    usage_url: Option<&str>,
    socket: Option<SocketTerms>,
    on_device: bool,
) -> Value {
    let named = [
        (URL, Some(url)),
        (TRANSPORT, Some(transport.as_str().to_string())),
        (LOGIN, login.map(|id| id.to_hex())),
        (ACCOUNT, account.map(|id| id.to_hex())),
        (USAGE_URL, usage_url.map(str::to_string)),
    ];
    let entry = named
        .into_iter()
        .filter_map(|(key, text)| Some((key.to_string(), Value::Text(text?))));
    let offer = socket.map(|terms| (SOCKET.to_string(), terms.value()));
    let local = on_device.then(|| (ON_DEVICE.to_string(), Value::Bool(true)));
    Value::Map(entry.chain(offer).chain(local).collect())
}

fn digest_of(entry: &Value) -> Id {
    let stored = form::encode(entry).expect("a named entry is plain data");
    form::pin_of_stored(PURPOSE_ENDPOINT, &stored)
}

/// A URL read strictly: its scheme, its host's name, its effective port and its base.
struct Url {
    tls: bool,
    name: String,
    port: u16,
    base: String,
}

impl Url {
    fn read(text: &str) -> Result<Url, Refusal> {
        clean(text)?;
        let (tls, rest) = scheme(text)?;
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        if authority.contains('@') {
            return Err(Refusal::new(
                words::USERINFO,
                "a url names no user before its host",
            ));
        }
        let (host, port) = host_and_port(authority, tls)?;
        if !tls && !host.loopback {
            let why = "plain http reaches a literal loopback address alone";
            return Err(Refusal::new(words::SCHEME, why));
        }
        Ok(Url {
            tls,
            name: host.name,
            port,
            base: base(path)?,
        })
    }

    fn text(&self) -> String {
        url_text(self.tls, &self.name, self.port, &self.base)
    }
}

/// A text a URL or a path may be: no control character, no query and no fragment.
fn clean(text: &str) -> Result<(), Refusal> {
    if text.chars().any(char::is_control) {
        return Err(Refusal::new(
            words::CONTROL,
            "a url or a path holds a control character",
        ));
    }
    if text.contains(['?', '#']) {
        let why = "a url or a path carries a query or a fragment";
        return Err(Refusal::new(words::QUERY_OR_FRAGMENT, why));
    }
    Ok(())
}

/// True for `https://`, false for `http://`, and what follows it.
fn scheme(text: &str) -> Result<(bool, &str), Refusal> {
    if let Some(rest) = text.strip_prefix("https://") {
        return Ok((true, rest));
    }
    let plain = text.strip_prefix("http://").map(|rest| (false, rest));
    plain.ok_or_else(|| Refusal::new(words::SCHEME, "a url is https:// or http://"))
}

fn default_port(tls: bool) -> u16 {
    if tls { 443 } else { 80 }
}

/// A host's name as a URL writes it: an IPv6 address in brackets.
fn bracketed(name: &str) -> String {
    match name.contains(':') {
        true => format!("[{name}]"),
        false => name.to_string(),
    }
}

/// The authority a request goes to: the host and its effective port.
fn with_port(name: &str, port: u16) -> String {
    format!("{}:{port}", bracketed(name))
}

/// A URL written its one way: the default port left out.
fn url_text(tls: bool, name: &str, port: u16, base: &str) -> String {
    let scheme = if tls { "https" } else { "http" };
    match port == default_port(tls) {
        true => format!("{scheme}://{}{base}", bracketed(name)),
        false => format!("{scheme}://{}{base}", with_port(name, port)),
    }
}

/// A host read strictly, and whether it is a literal loopback address.
struct Host {
    name: String,
    loopback: bool,
}

fn host_and_port(authority: &str, tls: bool) -> Result<(Host, u16), Refusal> {
    let malformed = || Refusal::new(words::AUTHORITY, "the host or the port does not read");
    let (host, port) = split_port(authority).ok_or_else(malformed)?;
    let host = read_host(host).ok_or_else(malformed)?;
    let port = match port {
        Some(port) => read_port(port).ok_or_else(malformed)?,
        None => default_port(tls),
    };
    Ok((host, port))
}

/// An authority's host and port: `name`, `name:port`, `[address]`, `[address]:port`.
fn split_port(authority: &str) -> Option<(&str, Option<&str>)> {
    let end = match authority.starts_with('[') {
        true => authority.find(']')? + 1,
        false => authority.find(':').unwrap_or(authority.len()),
    };
    let (host, rest) = authority.split_at(end);
    match rest.strip_prefix(':') {
        Some(port) => Some((host, Some(port))),
        None => rest.is_empty().then_some((host, None)),
    }
}

/// A port written its one way: digits with no leading zero, 1 to 65535.
fn read_port(text: &str) -> Option<u16> {
    let port: u16 = text.parse().ok()?;
    (port != 0 && text == port.to_string()).then_some(port)
}

/// A host: an IPv6 address in brackets, an IPv4 address, or a name. A host whose last label reads
/// as a number to a browser is an IPv4 address or nothing.
fn read_host(text: &str) -> Option<Host> {
    if let Some(address) = text
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        // Only the canonical, all-hex IPv6 spelling, never a dotted IPv4 tail or a zone.
        let ip: Ipv6Addr = address.parse().ok()?;
        let name = ip.to_string();
        return (name == address && !address.contains('.')).then_some(Host {
            name,
            loopback: ip.is_loopback(),
        });
    }
    if ends_in_a_number(text) {
        let ip: Ipv4Addr = text.parse().ok()?;
        return Some(Host {
            name: ip.to_string(),
            loopback: ip.is_loopback(),
        });
    }
    dns_name(text).then(|| Host {
        name: text.to_string(),
        loopback: false,
    })
}

/// True when the last label is digits, or `0x` and hex digits: a browser reads such a host as an
/// IPv4 address.
fn ends_in_a_number(host: &str) -> bool {
    let last = host.rsplit('.').next().unwrap_or(host);
    match last.strip_prefix("0x").or_else(|| last.strip_prefix("0X")) {
        Some(digits) => digits.bytes().all(|byte| byte.is_ascii_hexdigit()),
        None => !last.is_empty() && last.bytes().all(|byte| byte.is_ascii_digit()),
    }
}

/// A host name in lower case: labels of letters, digits and inner hyphens, 1 to 63 bytes each,
/// 253 in all.
fn dns_name(text: &str) -> bool {
    text.len() <= 253 && text.split('.').all(label)
}

fn label(text: &str) -> bool {
    let plain = text
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    (1..=63).contains(&text.len()) && plain && !text.starts_with('-') && !text.ends_with('-')
}

/// The base of an endpoint: `""` for no path or `/`, else its plain segments, no trailing slash.
fn base(path: &str) -> Result<String, Refusal> {
    let base = path.strip_suffix('/').unwrap_or(path);
    if !base.is_empty() {
        plain_path(base)?;
    }
    Ok(base.to_string())
}

/// A path of plain segments: a slash first, and no segment empty, `.` or `..`, or holding other
/// bytes than letters, digits and `-._~` (no percent sign: nothing is encoded).
fn plain_path(path: &str) -> Result<(), Refusal> {
    let segments = path.strip_prefix('/').map(|rest| rest.split('/'));
    match segments.is_some_and(|mut segments| segments.all(plain_segment)) {
        true => Ok(()),
        false => Err(Refusal::new(
            words::PATH,
            "a path is plain segments, each after one slash",
        )),
    }
}

fn plain_segment(segment: &str) -> bool {
    let plain = segment
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte));
    plain && !segment.is_empty() && segment != "." && segment != ".."
}

/// What a named request is quoted by, as the body that builds it says: the model and the tokens.
/// It authorizes nothing: a host's trusted issuer reads it beside what it trusts, and what is
/// reserved is the issuer's to say.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    /// The model the request names.
    pub model: String,
    /// The tokens of the request's context, as the body counted them.
    pub context_tokens: u64,
    /// The most tokens the answer may hold.
    pub max_output_tokens: u64,
}

/// The first bytes of every named frame ([`Frame::encode`]). No stored form starts with a zero (its
/// first byte is its version, one or more): no request's bytes and no other form read as a named
/// frame, and a named frame reads as none of them.
const FRAME_TAG: &[u8] = b"\0named-frame.1\0";

/// One named request, as a body builds it: the endpoint by the key of its map, its name there and
/// its digest, the transport its answer is read with, the request itself and its quote. Its bytes
/// are tagged ([`Frame::encode`]); [`Frame::read`] takes those and no others.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    /// The Setting key whose map names the endpoint (`<wire>.servers`).
    pub key: Name,
    /// The entry's name in that map.
    pub name: String,
    /// The entry's digest ([`Endpoint::digest`]) when the request was built: an entry changed since
    /// has another one.
    pub digest: Id,
    pub transport: Transport,
    /// The request, built as every request is; its host and path are the endpoint's
    /// ([`Endpoint::host`], [`Endpoint::path`]).
    pub request: RequestFrame,
    pub quote: Quote,
}

impl Frame {
    /// The frame's bytes: the tag, then its stored form.
    pub fn encode(&self) -> Vec<u8> {
        let stored =
            form::encode(self).expect("a named frame is plain data: names, texts, ids, bytes");
        [FRAME_TAG, &stored].concat()
    }

    /// The frame these bytes are, read strictly: only bytes [`Self::encode`] wrote. Bytes without
    /// the tag (a request's, an opaque body) are refused, and so are tagged bytes that are not one
    /// frame's stored form exactly (cut, longer, changed); never read as a request in its place.
    /// The refusal repeats nothing of the bytes.
    pub fn read(bytes: &[u8]) -> Result<Frame, Refusal> {
        let frame = bytes
            .strip_prefix(FRAME_TAG)
            .and_then(|stored| form::decode(stored).ok());
        frame.ok_or_else(|| Refusal::new(words::FRAME, "the bytes are no named frame"))
    }
}

/// One port event a pack's reader made of what the core released of a named answer: the event's
/// bytes, as they are handed on, and the content it carries, which the release checks read (the
/// words a model wrote). Empty content: the event carries none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Piece {
    pub event: Vec<u8>,
    pub content: String,
}

/// Token counts as reported, with zero for any count not named. Input already includes
/// cache reads and writes; output already includes reasoning. Do not add them again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
}

/// The amount the far side stated in a declared unit, never computed from usage or a catalogue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Price {
    pub amount: u64,
    pub unit: Name,
}

/// The far side may report either part independently. Missing is distinct from a reported zero.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reported {
    pub usage: Option<Usage>,
    pub price: Option<Price>,
}

/// One finished answer in the pack's own form and what its reader found reported alongside it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finished {
    #[serde(with = "core_rows::form::bytes")]
    pub answer: Vec<u8>,
    pub reported: Reported,
}

/// A pack's reader of ONE named send's answer ([`crate::CompiledBody::named_reader`]). The core
/// hands it what it released of the answer, in order: the head once, each chunk of the body, then
/// the end. The reader reads the far side's own form, which the core does not: the core reads the
/// pieces it yields, in order, and at the end one finished answer.
/// It can NOT reach the vault, the core or the kept login: it is handed bytes and answers bytes.
pub trait Reader: Send {
    /// The answer's head: its status and its headers.
    fn head(&mut self, status: u16, headers: &[(String, String)]) -> Result<Vec<Piece>, Refusal>;
    /// The next chunk of the answer's body.
    fn body(&mut self, chunk: &[u8]) -> Result<Vec<Piece>, Refusal>;
    /// Flush any buffered pieces for release checks before the final answer. Consuming the
    /// reader prevents a second finish or another chunk after the end.
    fn end(self: Box<Self>) -> Result<(Vec<Piece>, Finished), Refusal>;
}

/// A reader shows its kind alone: nothing of what it was handed or holds.
impl std::fmt::Debug for dyn Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("named::Reader")
    }
}

/// What became of the named send a filler act started, as the core kept it for the act's run again
/// ([`crate::CoreCalls::named_outcome`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// The answer was read whole.
    Finished(Finished),
    /// It surely did not leave: the word it failed with.
    Failed { word: Name },
    /// Nobody can tell whether the far side took it.
    Unknown,
}
