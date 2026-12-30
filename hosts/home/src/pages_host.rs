//! `oneiron host pages`: two loopback backends, each behind a Tailscale Serve origin of its own.
//! The shell's origin shows a page beside its review and hands out files as raw bytes. The
//! content's origin serves the page alone, sandboxed, and nothing else.
//!
//! The forwarder must replace the identity header. It admits a reviewer, not a vault principal:
//! only the configured key, place and fixed set of verbs reach the door.

use core_pack_api::base::{fingerprint::Id, hex, register::Name};
use core_pack_api::rows::store::BlobHash;
use host_mcp::http::Request;
use host_mcp::oauth::http::{self, DEFAULT_OAUTH_IO_TIMEOUT, WireRequest};
use host_node::door::{self, OwnKey};
use pack_artifacts::{file_key, forms, serve_check::check_artifact_path, verbs};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const USAGE: &str = "usage: oneiron host pages --door <path> --as <key> --bind <host:port> \
     --content-bind <host:port> [--content-origin <url>] [--tailnet-header <name>] \
     [--place <place-json>]";

/// Requests answered at once at each origin. The next ones wait in the listener's own queue: a
/// page may ask for more pictures than this in one moment, and none of them is dropped.
const WORKERS: usize = 16;

/// How long a reader may take nothing of a response before its connection is given up. A phone
/// stalls for longer than a request takes to arrive.
const STALLED: Duration = Duration::from_secs(30);

/// The vault is read a stretch at a time, so no download is ever whole in memory.
const STRETCH: u64 = 64 * 1024;

/// Each listener takes a free loopback port unless it is told one.
pub struct PagesConfig {
    pub door: PathBuf,
    pub key_folder: PathBuf,
    pub bind: SocketAddr,
    pub content_bind: SocketAddr,
    /// How a browser reaches the content's listener; none: at its own address.
    pub content_origin: Option<String>,
    pub tailnet_header: String,
    /// As for a door call, null selects the vault's own place.
    pub place: Value,
}

impl PagesConfig {
    pub fn new(door: impl Into<PathBuf>, key_folder: impl Into<PathBuf>) -> Self {
        let local = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        Self {
            door: door.into(),
            key_folder: key_folder.into(),
            bind: local,
            content_bind: local,
            content_origin: None,
            tailnet_header: "Tailscale-User-Login".into(),
            place: Value::Null,
        }
    }
}

fn invalid(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, why)
}

fn local(ip: IpAddr) -> bool {
    ip == Ipv4Addr::LOCALHOST || ip == Ipv6Addr::LOCALHOST
}

fn listen_at(text: &str) -> io::Result<SocketAddr> {
    text.to_socket_addrs()?
        .find(|addr| local(addr.ip()))
        .ok_or_else(|| invalid("pages listeners must be on loopback"))
}

fn options(args: &[String]) -> io::Result<PagesConfig> {
    let mut flags = BTreeMap::new();
    for pair in args.chunks(2) {
        let [flag, value] = pair else {
            return Err(invalid("missing option value"));
        };
        if value.is_empty() || flags.insert(flag.as_str(), value.as_str()).is_some() {
            return Err(invalid("empty or duplicate option"));
        }
    }
    let mut required = |name: &str| {
        let given = flags.remove(name);
        given.ok_or_else(|| invalid(&format!("{name} is not given")))
    };
    let mut config = PagesConfig::new(required("--door")?, required("--as")?);
    config.bind = listen_at(required("--bind")?)?;
    config.content_bind = listen_at(required("--content-bind")?)?;
    config.content_origin = flags.remove("--content-origin").map(str::to_owned);
    if let Some(header) = flags.remove("--tailnet-header") {
        config.tailnet_header = header.into();
    }
    if let Some(place) = flags.remove("--place") {
        config.place = serde_json::from_str(place)?;
    }
    match flags.keys().next() {
        Some(flag) => Err(invalid(&format!("unknown option {flag}"))),
        None => Ok(config),
    }
}

pub(crate) fn command(args: &[String]) -> ExitCode {
    let config = match options(args) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("oneiron host pages: {error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match PagesHost::start(config) {
        Ok(mut host) => {
            let bound = json!({"shell_addr":host.shell_addr, "content_addr":host.content_addr});
            println!("{bound}");
            host.join();
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("oneiron host pages: {error}");
            ExitCode::FAILURE
        }
    }
}

/// This is also the shutdown handle. Dropping it stops both listeners.
pub struct PagesHost {
    pub shell_addr: SocketAddr,
    pub content_addr: SocketAddr,
    stop: Arc<AtomicBool>,
    workers: Vec<(SocketAddr, JoinHandle<()>)>,
}

struct Pages {
    door: PathBuf,
    key: OwnKey,
    place: Value,
    header: String,
    origin: String,
}

#[derive(Clone, Copy)]
enum Site {
    Shell,
    Content,
}

/// The content's origin as a browser writes it, so that the shell can tell it from its own.
fn content_origin(url: &str, shell: SocketAddr) -> io::Result<String> {
    let wrong = || invalid("a content origin is http(s)://<host>[:<port>]");
    let url = url.strip_suffix('/').unwrap_or(url);
    let (scheme, host) = url.split_once("://").ok_or_else(wrong)?;
    let unsaid = match scheme {
        "http" => 80,
        "https" => 443,
        _ => return Err(wrong()),
    };
    let mut authority = http::parse_authority(host).ok_or_else(wrong)?;
    authority.port = authority.port.filter(|port| *port != unsaid);
    let origin = format!("{scheme}://{}", authority.canonical());
    if origin == format!("http://{shell}") {
        return Err(invalid("the content origin must differ from the shell"));
    }
    Ok(origin)
}

impl PagesHost {
    pub fn start(config: PagesConfig) -> io::Result<Self> {
        if !local(config.bind.ip()) || !local(config.content_bind.ip()) {
            return Err(invalid("pages listeners must be on loopback"));
        }
        let header = config.tailnet_header;
        let named = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
        if header.is_empty() || !header.bytes().all(named) {
            return Err(invalid("invalid tailnet header name"));
        }
        let key = OwnKey::open(&config.key_folder).map_err(io::Error::other)?;
        let shell = TcpListener::bind(config.bind)?;
        let content = TcpListener::bind(config.content_bind)?;
        let shell_addr = shell.local_addr()?;
        let content_addr = content.local_addr()?;
        let origin = match config.content_origin {
            Some(url) => content_origin(&url, shell_addr)?,
            None => format!("http://{content_addr}"),
        };
        let pages = Arc::new(Pages {
            door: config.door,
            key,
            place: config.place,
            header,
            origin,
        });
        let mut host = Self {
            shell_addr,
            content_addr,
            stop: Arc::default(),
            workers: Vec::new(),
        };
        for (listener, site) in [(shell, Site::Shell), (content, Site::Content)] {
            let addr = listener.local_addr()?;
            let listener = Arc::new(listener);
            for _ in 0..WORKERS {
                let (listener, pages) = (listener.clone(), pages.clone());
                let stop = host.stop.clone();
                let worker = move || work(&listener, site, &pages, &stop);
                let worker = thread::Builder::new().spawn(worker)?;
                host.workers.push((addr, worker));
            }
        }
        Ok(host)
    }

    fn join(&mut self) {
        for (_, worker) in self.workers.drain(..) {
            let _ = worker.join();
        }
    }

    pub fn shutdown(self) {
        drop(self);
    }
}

impl Drop for PagesHost {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // One connection wakes one worker from its accept: nothing polls while the host is idle.
        for (addr, _) in &self.workers {
            let _ = TcpStream::connect(*addr);
        }
        self.join();
    }
}

fn work(listener: &TcpListener, site: Site, pages: &Pages, stop: &AtomicBool) {
    for incoming in listener.incoming() {
        if stop.load(Ordering::Acquire) {
            return;
        }
        match incoming {
            Ok(stream) => {
                let _ = serve(stream, site, pages);
            }
            // Out of descriptors, as a rule: what waits is still there after a moment.
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

const BAD: &str = "400 Bad Request";
const FORBIDDEN: &str = "403 Forbidden";
const MISSING: &str = "404 Not Found";
const UPSTREAM: &str = "502 Bad Gateway";
/// The vault holds the act for its Owner's word, and applies it once that is given.
const HELD: &str = "202 Accepted";
const PRIVATE: &str = "Cache-Control: private, no-store\r\n";
const ISOLATED: &str = concat!(
    "Content-Security-Policy: sandbox allow-scripts; default-src 'none'; ",
    "img-src 'self' data: blob:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; ",
    "connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'\r\n",
);
const BINARY: &str = "application/octet-stream";

/// An error is the status line that a request gets in place of an answer.
type Answer<T> = Result<T, &'static str>;

enum Body {
    Complete(Vec<u8>),
    Download(Download),
    Redirect,
    NotModified,
}

struct Reply {
    headers: String,
    body: Body,
}

fn serve(mut stream: TcpStream, site: Site, pages: &Pages) -> io::Result<()> {
    stream.set_write_timeout(Some(STALLED))?;
    let peer = stream.peer_addr()?;
    let result = match http::read_http_request(&mut stream, DEFAULT_OAUTH_IO_TIMEOUT)? {
        WireRequest::Empty => return Ok(()),
        WireRequest::Reject(..) => Err(BAD),
        WireRequest::Ready(req) => {
            let mut headers = Vec::new();
            let request = http::borrow_request(&req, &mut headers);
            pages.route(site, peer.ip(), request)
        }
    };
    let (status, reply) = match result {
        Ok(reply) => ("200 OK", reply),
        Err(status) => (
            status,
            Reply {
                headers: format!("{PRIVATE}Content-Type: text/plain\r\n"),
                body: Body::Complete(status.into()),
            },
        ),
    };
    let (status, length) = match &reply.body {
        Body::Redirect => ("307 Temporary Redirect", "Content-Length: 0\r\n".into()),
        Body::NotModified => ("304 Not Modified", String::new()),
        Body::Complete(bytes) => (status, format!("Content-Length: {}\r\n", bytes.len())),
        Body::Download(file) => (status, format!("Content-Length: {}\r\n", file.first.total)),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\n{length}{}\r\n",
        reply.headers
    )?;
    match reply.body {
        Body::Redirect | Body::NotModified => Ok(()),
        Body::Complete(bytes) => stream.write_all(&bytes),
        Body::Download(file) => file.send(pages, &mut stream),
    }
}

fn header<'a>(request: Request<'a>, name: &str) -> Answer<Option<&'a str>> {
    let mut matches = request
        .headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name));
    let first = matches.next().map(|(_, value)| *value);
    if matches.next().is_some() {
        return Err(FORBIDDEN);
    }
    Ok(first)
}

/// An id is its 66 lowercase hex digits. Digits that no id can have name nothing.
fn id(raw: &str) -> Answer<Id> {
    let bytes = hex::decode::<33>(raw).ok_or(BAD)?;
    Id::from_stored(&bytes).ok_or(MISSING)
}

fn admit(peer: IpAddr, identity: Option<&str>) -> Answer<()> {
    if local(peer) && identity.is_some_and(|v| !v.trim().is_empty() && !v.contains(',')) {
        Ok(())
    } else {
        Err(FORBIDDEN)
    }
}

impl Pages {
    fn route(&self, site: Site, peer: IpAddr, request: Request<'_>) -> Answer<Reply> {
        admit(peer, header(request, &self.header)?)?;
        let (path, query) = request
            .target
            .split_once('?')
            .unwrap_or((request.target, ""));
        if let (Site::Shell, Some(endpoint)) = (site, path.strip_prefix("/api/")) {
            return self.review(request, endpoint);
        }
        if request.method != "GET" {
            return Err(FORBIDDEN);
        }
        match site {
            Site::Content => self.content(path.strip_prefix("/u/").ok_or(MISSING)?),
            Site::Shell if path == "/" => self.shell(request, ""),
            Site::Shell => match path.strip_prefix("/p/") {
                Some(file) if hex::is_lower_hex(file, Some(66)) => self.shell(request, file),
                Some(_) => Err(BAD),
                None => self.media(request, path.strip_prefix("/media/").ok_or(MISSING)?, query),
            },
        }
    }

    fn shell(&self, request: Request<'_>, file: &str) -> Answer<Reply> {
        // Serve may expose the shell on a different authority from the bound socket.
        if let Some(host) = header(request, "Host")?
            && self
                .origin
                .split_once("://")
                .is_some_and(|(_, u)| u.eq_ignore_ascii_case(host))
        {
            return Err(FORBIDDEN);
        }
        let html = include_str!("pages_host/shell.html")
            .replace("{{origin}}", &self.origin)
            .replace("{{file}}", file);
        let headers = format!(
            "{PRIVATE}Content-Type: text/html; charset=utf-8\r\n\
             Content-Security-Policy: default-src 'self'; \
             frame-src {}; \
             script-src 'self' 'unsafe-inline'; \
             style-src 'self' 'unsafe-inline'; \
             object-src 'none'; \
             base-uri 'none'\r\n",
            self.origin
        );
        Ok(Reply {
            headers,
            body: Body::Complete(html.into_bytes()),
        })
    }

    // `door::call_as` is host-node's re-export of host-door-client. Only verb arguments
    // come from the route. No HTTP header, door parameter or receipt crosses this boundary.
    fn call(&self, verb: Name, args: &Value) -> Answer<Value> {
        let params = json!({"verb":verb, "place":self.place, "args":args, "omit_raw":true});
        let (mut reply, _) =
            door::call_as(&self.door, &self.key, &params.to_string()).map_err(|_| UPSTREAM)?;
        match reply["result"]["answer"].as_str() {
            Some("done") => reply["result"]
                .get_mut("output")
                .map(Value::take)
                .ok_or(UPSTREAM),
            Some("held") => Err(HELD),
            _ => Err(FORBIDDEN),
        }
    }

    /// A read the vault refuses is told as nothing there. The vault itself does not tell this key
    /// a file that is withheld from one that never was.
    fn read(&self, verb: Name, args: &Value) -> Answer<Value> {
        self.call(verb, args).map_err(|status| match status {
            FORBIDDEN => MISSING,
            other => other,
        })
    }

    fn review(&self, request: Request<'_>, path: &str) -> Answer<Reply> {
        let output = match (request.method, path.split_once('/')) {
            ("GET", Some(("page", file))) => {
                self.read(verbs::PAGE_READ, &json!({"file":id(file)?, "share":null}))?
            }
            ("GET", Some(("review", file))) => {
                self.read(verbs::REVIEW_VIEW, &json!({"artifact":file_key(id(file)?)}))?
            }
            ("POST", None) if path == "comment" => {
                self.call(verbs::COMMENT, &comment(posted(request)?)?)?
            }
            ("POST", None) if path == "settle" => {
                let settle: forms::Settle =
                    serde_json::from_str(posted(request)?).map_err(|_| BAD)?;
                self.call(verbs::REVIEW_BATCH_SETTLE, &json!(settle))?
            }
            // The identity header alone reaches no other verb: no publish and no Setting.
            _ => return Err(FORBIDDEN),
        };
        Ok(Reply {
            headers: format!("{PRIVATE}Content-Type: application/json\r\n"),
            body: Body::Complete(output.to_string().into_bytes()),
        })
    }
}

/// The body of a write. The forwarder names the reviewer on whatever their browser sends, so a
/// write is taken from the shell's own page alone: JSON, which no form of another site can post.
fn posted(request: Request<'_>) -> Answer<&str> {
    if !http::content_type_is(request.headers, "application/json")
        || header(request, "Sec-Fetch-Site")?.is_some_and(|site| site != "same-origin")
    {
        return Err(FORBIDDEN);
    }
    if let Some(origin) = header(request, "Origin")? {
        let host = header(request, "Host")?.ok_or(FORBIDDEN)?;
        if origin != format!("https://{host}") && origin != format!("http://{host}") {
            return Err(FORBIDDEN);
        }
    }
    Ok(request.body)
}

/// A comment as the door takes it. A page's script knows an artifact by the id in its address and
/// a passage by its `start` and `end`: both are written here as the form has them.
fn comment(body: &str) -> Answer<Value> {
    let mut asked: Value = serde_json::from_str(body).map_err(|_| BAD)?;
    if let Some(file) = asked["artifact"].as_str() {
        asked["artifact"] = json!(file_key(id(file)?));
    }
    if let Some(locator) = asked
        .pointer_mut("/on/NewThread/locator")
        .filter(|v| v.is_object())
    {
        let span: forms::TextSpan = serde_json::from_value(locator.take()).map_err(|_| BAD)?;
        *locator = json!(postcard::to_allocvec(&span).map_err(|_| BAD)?);
    }
    let asked: forms::CommentAsked = serde_json::from_value(asked).map_err(|_| BAD)?;
    Ok(json!(asked))
}

/// What each verb that hands out bytes answers: a stretch, and the BLAKE3 and length of the whole.
#[derive(Deserialize)]
struct Chunk {
    version: Option<u64>,
    hash: BlobHash,
    total: u64,
    media_type: Option<String>,
    bytes: Vec<u8>,
}

struct Download {
    verb: Name,
    args: Value,
    first: Chunk,
}

impl Download {
    fn read(pages: &Pages, verb: &Name, args: &mut Value, from: u64) -> Answer<Chunk> {
        args["from"] = json!(from);
        args["len"] = json!(STRETCH);
        let output = pages.read(verb.clone(), args)?;
        let chunk: Chunk = serde_json::from_value(output).map_err(|_| UPSTREAM)?;
        let remaining = chunk.total.checked_sub(from).ok_or(UPSTREAM)?;
        if chunk.bytes.len() as u64 != remaining.min(STRETCH) {
            return Err(UPSTREAM);
        }
        Ok(chunk)
    }

    fn start(pages: &Pages, verb: Name, mut args: Value) -> Answer<Self> {
        let first = Self::read(pages, &verb, &mut args, 0)?;
        if verb == verbs::READ {
            args["version"] = json!(first.version.ok_or(UPSTREAM)?);
        }
        Ok(Self { verb, args, first })
    }

    fn send(mut self, pages: &Pages, stream: &mut TcpStream) -> io::Result<()> {
        stream.write_all(&self.first.bytes)?;
        let mut sent = self.first.bytes.len() as u64;
        while sent < self.first.total {
            let next =
                Self::read(pages, &self.verb, &mut self.args, sent).map_err(io::Error::other)?;
            // A pointer can be moved or access withdrawn mid-response. Invalidate
            // the short transfer rather than finish it with different bytes.
            if next.hash != self.first.hash || next.total != self.first.total {
                return Err(io::Error::other("file changed during download"));
            }
            stream.write_all(&next.bytes)?;
            sent += next.bytes.len() as u64;
        }
        Ok(())
    }
}

impl Pages {
    /// The published pointer is looked at first and then the preview, as the vault does for a
    /// version asked by its number. Each verb judges the pointer's tier for this key, and a
    /// version that no pointer names is never read in their place.
    fn content(&self, target: &str) -> Answer<Reply> {
        let has_slash = target.contains('/');
        let (file, path) = target.split_once('/').unwrap_or((target, ""));
        let file_id = id(file)?;
        let artifact = file_key(file_id);
        let path = tree_path(path)?;
        let entry = if path.is_empty() { "index.html" } else { &path };
        let pointers = [forms::Pointer::Published, forms::Pointer::Preview];
        let file = pointers
            .into_iter()
            .flat_map(|pointer| {
                let at = forms::TreeAt::Pointer(pointer);
                let file =
                    json!({"artifact":artifact, "pointer":pointer, "link":null, "path":path});
                let tree = json!({"artifact":artifact, "at":at, "path":entry});
                [(verbs::SERVE, file), (verbs::TREE_READ, tree)]
            })
            .map(|(verb, args)| Download::start(self, verb, args))
            .find(|found| !matches!(found, Err(MISSING)))
            .unwrap_or(Err(MISSING))?;
        // Relative links in a tree's index need the directory URL as their base.
        if !has_slash && file.verb == verbs::TREE_READ {
            return Ok(Reply {
                headers: format!("{ISOLATED}{PRIVATE}Location: /u/{}/\r\n", file_id.to_hex()),
                body: Body::Redirect,
            });
        }
        let mut kind = match &file.first.media_type {
            Some(raw) => media_type(raw),
            None => tree_type(entry).to_owned(),
        };
        // The vault reads text as UTF-8. No browser does so for a page that does not say it.
        if kind.starts_with("text/") && !kind.contains(';') {
            kind.push_str("; charset=utf-8");
        }
        Ok(Reply {
            headers: format!("{ISOLATED}{PRIVATE}Content-Type: {kind}\r\n"),
            body: Body::Download(file),
        })
    }

    fn media(&self, request: Request<'_>, target: &str, query: &str) -> Answer<Reply> {
        let px = preview(query)?;
        let file = match target.split('/').collect::<Vec<_>>().as_slice() {
            ["artifact", file] => {
                let args = json!({"artifact": file_key(id(file)?), "version":null});
                Download::start(self, verbs::READ, args)?
            }
            ["turn", room, turn, part] => {
                let args = json!({"room":id(room)?, "turn":id(turn)?, "part":id(part)?});
                Download::start(self, pack_talk::verbs::READ_TURN_FILE, args)?
            }
            _ => return Err(MISSING),
        };
        let hash = file.first.hash.to_hex();
        let tag = match px {
            Some(size) => format!("\"{hash}-px{size}\""),
            None => format!("\"{hash}\""),
        };
        let mut headers = format!(
            "ETag: {tag}\r\nCache-Control: private, max-age=31536000, immutable\r\n\
             Content-Security-Policy: script-src 'none'\r\n"
        );
        // No image codec is linked by this host. Never label the original a resize.
        if px.is_some() {
            headers.push_str("X-Oneiron-Preview: original\r\n");
        }
        let body = if matches_tag(request, &tag) {
            Body::NotModified
        } else {
            let raw = file.first.media_type.as_deref().unwrap_or(BINARY);
            headers.push_str(&format!("Content-Type: {}\r\n", safe_media(raw)));
            Body::Download(file)
        };
        Ok(Reply { headers, body })
    }
}

fn matches_tag(request: Request<'_>, tag: &str) -> bool {
    request
        .headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("If-None-Match"))
        .flat_map(|(_, tags)| tags.split(','))
        .map(str::trim)
        .any(|value| value == "*" || value.strip_prefix("W/").unwrap_or(value) == tag)
}

fn preview(query: &str) -> Answer<Option<u64>> {
    let params = http::parse_form_unique(query).map_err(|_| BAD)?;
    let Some(raw) = params.get("max_px") else {
        return Ok(None);
    };
    let n = raw.parse::<u64>().map_err(|_| BAD)?;
    Ok(Some(n.clamp(64, 4096)))
}

/// A path under a page, its escapes read once and then judged as the vault judges a tree's paths.
fn tree_path(raw: &str) -> Answer<String> {
    if raw.is_empty() {
        return Ok(String::new());
    }
    let mut bytes = raw.bytes();
    let mut decoded = Vec::with_capacity(raw.len());
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hi = bytes.next().and_then(hex::nibble_any_case).ok_or(BAD)?;
            let lo = bytes.next().and_then(hex::nibble_any_case).ok_or(BAD)?;
            decoded.push(hi * 16 + lo);
        } else {
            decoded.push(b);
        }
    }
    let path = String::from_utf8(decoded).map_err(|_| BAD)?;
    check_artifact_path(&path).map_err(|_| BAD)?;
    Ok(path)
}

fn tree_type(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        _ => BINARY,
    }
}

/// A stored type as a header may carry it: its two names and its charset, and nothing else a
/// writer put there. It ends no header, and no second type hides in it.
fn media_type(raw: &str) -> String {
    let token = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&b))
    };
    let mut parts = raw.split(';').map(str::trim);
    let bare = parts.next().unwrap_or("").to_ascii_lowercase();
    if !bare
        .split_once('/')
        .is_some_and(|(top, sub)| token(top) && token(sub))
    {
        return BINARY.into();
    }
    let charset = parts
        .filter_map(|part| part.split_once('='))
        .find(|(name, _)| name.eq_ignore_ascii_case("charset"))
        .map(|(_, value)| value.trim_matches('"'))
        .filter(|value| token(value));
    match charset {
        Some(charset) => format!("{bare}; charset={charset}"),
        None => bare,
    }
}

/// The same on the shell's own origin, where a type that a browser runs as a document is told as
/// plain bytes: HTML, any XML (each can hold a script, as SVG does), and a parcel of such parts.
fn safe_media(raw: &str) -> String {
    let kind = media_type(raw);
    let bare = kind.split(';').next().unwrap_or("");
    let runs = bare == "text/html"
        || ["/xml", "+xml", "/xsl"].iter().any(|x| bare.ends_with(*x))
        || ["message/", "multipart/"]
            .iter()
            .any(|x| bare.starts_with(*x));
    if runs { BINARY.into() } else { kind }
}

#[test]
fn only_the_local_forwarder_can_supply_identity() {
    let identity = Some("reviewer@example.org");
    assert_eq!(
        admit("192.0.2.1".parse().unwrap(), identity),
        Err(FORBIDDEN)
    );
    assert_eq!(
        admit("::ffff:192.0.2.1".parse().unwrap(), identity),
        Err(FORBIDDEN)
    );
    assert!(admit(Ipv6Addr::LOCALHOST.into(), identity).is_ok());
}
