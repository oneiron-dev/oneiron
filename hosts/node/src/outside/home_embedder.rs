//! The vault's embedder at home: one process on this machine's loopback that this host starts, proves and ends, asked
//! over a wire the engine speaks (`openai.embed`, `infinity.embed`) and bound to the index as a supervised channel
//! (`Gate::bind_index_embedder`). Whatever model its server holds serves.
//!
//! WHICH ONE is the Owner's word, in one place: the role [`ROLE`] of the model routes (`model.roles`, else the season
//! in force) names an offer. Its provider says the address (`127.0.0.1:<port>`), the base path and the codec; its
//! model, the provider's name for it and what it states for the two roles below make the space of the vectors. THE
//! PROGRAM that serves it is this machine's and stands in no row: the opener names one for each provider
//! ([`crate::Opening::embedders`], `run --embedder`). It runs as the host's user, unconfined, as the Owner's own
//! programs do. An offer whose provider has no program here, another address, another codec or a login, and one that
//! states a body field the request holds itself, is not served, and the host says why on its error output. With the
//! role cleared, the process ends and the index answers as it did before.
//!
//! EVERY REQUEST SAYS WHAT ITS TEXTS ARE, a question or documents ([`EmbedRole`]). Neither wire has a word for that, so
//! the offer states it, by one means or by both: what goes before each text, `question_prefix` and `document_prefix`
//! (some models want `query: ` and `passage: `), and what the body holds beside the wire's own fields,
//! `question_fields` and `document_fields` (some servers read `input_type` or `task`). Each is empty unless the Owner
//! puts it. Another prefix or another field is another space: the index is filled again, and no vector made with one
//! is compared with a question asked with another.
//!
//! WHAT IS PROVED before a word is handed over: nobody listened at the address when the process was started, the
//! process lives, every socket that listens there is held by the process's own group, and it gives a word a vector.
//! A socket's holder is read on Linux (through `/proc`) and on macOS (through `libproc`); any other system fails
//! closed until it has an equivalent check. A process that ended is started again; until then, and while its
//! listener is not the one that was proved, nothing is handed over.
//!
//! NO WRITE WAITS: the Gate's tick hands the texts over and takes the vectors that came in ([`Embedder`]), and one
//! thread beside the loop asks the server, a few texts at a time. A QUESTION is asked on the turn that answers it, for
//! [`QUESTION`] at most; once one waited for nothing, no other waits until the server has answered something.

use super::http::{Address, HttpPort, Network, Reached, Resolver};
use super::process::WATCH;
use crate::detached::nearest_rows;
use core_base::fingerprint::{Id, Purpose};
use core_gate::Gate;
use core_gate::effect::{OutsidePort, SendOutcome, WireRequest};
use core_gate::host::model_channel::{ChannelKind, Link, ModelPath, ModelPort, Session, Transport};
use core_gate::model_routes::{self, Endpoint};
use core_gate::tables::ports::EMBEDDER;
use core_memory::index::{Embedder, PURPOSE_SPACE, WORK_VECTOR, text_fingerprint, unnamed_space};
use core_pack_api::decls::setting::Value;
use core_pack_api::{CompiledBody, FarAnswer, PortCall};
use core_rows::scope::Place;
use core_rows::store::View;
use core_secret::broker::PlacedRequest;
use core_vault::log::{identity, log_place};
use pack_model_routing::forms::{Bind, CallKind, Locality, Model, OfferRow, Provider, Season};
use pack_model_routing::role_binding::{self, BindingFrom};
use pack_model_routing::{keys, kinds};
use pack_model_wire::embed::{EmbedPrefixes, EmbedRole, EmbedShape, OPENAI_PATH};
use pack_model_wire::{Wire, forms as slot};
use rustls::pki_types::ServerName;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, TcpListener};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{
    Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard,
};
use std::time::{Duration, Instant};
use zeroize::{Zeroize, Zeroizing};

/// The role of the model routes that names the vault's embedder.
pub const ROLE: &str = "retrieval_embedder";

/// The programs an opener names: for each provider of `model.provider`, the program that serves it on this machine
/// and its arguments. In each, `{host}`, `{port}` and `{model}` stand for the provider's address and for the offer's
/// name of the model.
pub type Programs = BTreeMap<String, Vec<String>>;

/// The variable that names programs to a host that is started with no flag of them: one on each line, each as
/// `run --embedder` takes it.
pub const PROGRAMS_VAR: &str = "ONEIRON_EMBEDDER";

/// The longest a reader waits for the vector of a question.
pub const QUESTION: Duration = Duration::from_secs(1);
/// A question with less time left is not asked, and one that has this much left when it was let wait waited for
/// nothing: a request's own time is counted in whole milliseconds.
const A_MOMENT: Duration = Duration::from_millis(5);
/// The longest a request of the fill may take, on its own thread.
const FILL: Duration = Duration::from_secs(60);
/// The most texts that wait for the server, and the most one request takes. A request takes fewer when that many
/// take longer than [`A_BATCH`]: a question that comes meanwhile waits behind it.
const WINDOW: usize = 64;
const TEXTS: usize = 32;
const A_BATCH: Duration = Duration::from_millis(250);
/// The most bytes of one answer.
const LARGEST_ANSWER: usize = 64 << 20;
/// A text that is refused is not cut shorter than this.
const SHORTEST: usize = 64;
/// What a server is asked to prove that it answers.
const A_WORD: &str = "ready";
/// A vector nobody took for so long is of a text that is gone.
const UNTAKEN: Duration = Duration::from_secs(60);
/// How often a server that comes up, or that has nothing to do, is looked at.
const COMES_UP: Duration = Duration::from_millis(100);
const IDLE: Duration = Duration::from_secs(1);
/// The pause of a server at fault, twice as long each time until it answers.
const PAUSE: Duration = Duration::from_millis(250);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

const SESSION: Purpose = Purpose::new("host.embedder.session");
const REQUEST: Purpose = Purpose::new("host.embedder.request");
const MAX_DIAGNOSTICS: usize = 64;
static STARTED: AtomicU64 = AtomicU64::new(0);

/// One program as `run --embedder` takes it: `<provider>=<JSON array of the program and its arguments>`.
pub(crate) fn read_program(named: &str) -> Result<(String, Vec<String>), String> {
    let wrong =
        || format!("an embedder is <provider>=[\"<program>\", \"<argument>\", ...]: {named}");
    let (provider, words) = named.split_once('=').ok_or_else(wrong)?;
    let words: Vec<String> = serde_json::from_str(words).map_err(|_| wrong())?;
    if provider.is_empty() || words.first().is_none_or(String::is_empty) {
        return Err(wrong());
    }
    Ok((provider.to_string(), words))
}

/// The programs [`PROGRAMS_VAR`] names.
pub(crate) fn programs_from_env() -> Result<Programs, String> {
    let named = std::env::var(PROGRAMS_VAR).unwrap_or_default();
    let lines = named.lines().map(str::trim);
    lines
        .filter(|line| !line.is_empty())
        .map(read_program)
        .collect()
}

/// Credential-free fingerprint of a remote login bound to a remote route: carries only handles and
/// the custody row version so rotation or revocation triggers a clean rebind without storing secret bytes.
#[derive(Clone, PartialEq, Eq)]
struct RemoteLogin {
    login: Id,
    account: Id,
    custody_version: Id,
}

/// Validated remote HTTPS embedding endpoint: off-loopback, mandatory TLS (`over_tls: true`),
/// canonical `scope.model_routes` target fingerprint, and optional broker-validated login metadata.
#[derive(Clone, PartialEq, Eq)]
struct RemoteTarget {
    provider: String,
    codec: String,
    server_name: String,
    raw_host: String,
    port: u16,
    address: Address,
    target_id: Id,
    login: Option<RemoteLogin>,
}

/// Where an embedding route runs: either a supervised local loopback program (`Destination::Home`)
/// or a remote named HTTPS server (`Destination::External(target_id)`). Making these distinct
/// variants makes a plaintext remote route or a loopback remote route unrepresentable.
#[derive(Clone, PartialEq, Eq)]
enum RouteTarget {
    Local {
        address: SocketAddrV4,
        program: Vec<String>,
    },
    Remote(RemoteTarget),
}

/// What the role names, as this host serves it: a change of any part ends one server and starts another.
#[derive(Clone, PartialEq, Eq)]
struct Route {
    model: String,
    wire_model: String,
    base_path: String,
    shape: EmbedShape,
    prefixes: EmbedPrefixes,
    question_fields: BTreeMap<String, String>,
    document_fields: BTreeMap<String, String>,
    target: RouteTarget,
}

impl Route {
    /// The space of the vectors it gives. The offer's prefixes and its body fields are part of it, each role's in a
    /// place of its own, since a vector made with one says nothing beside a vector made with another. An offer that
    /// states no field keeps the space it had before an offer could, and so does one that states no prefix either: its
    /// index is not filled again.
    fn space(&self) -> Id {
        let EmbedPrefixes { question, document } = &self.prefixes;
        let names = [&self.model, &self.wire_model, question, document].map(|name| name.as_bytes());
        // Postcard writes how many fields a set holds and how long each name and each value is: no two sets that differ
        // have the same bytes.
        let sets = [&self.question_fields, &self.document_fields];
        let written = sets.map(|fields| postcard::to_allocvec(fields).expect("plain data"));
        let parts: Vec<&[u8]> = names
            .into_iter()
            .chain(written.iter().map(Vec::as_slice))
            .collect();
        let stated = if sets.iter().any(|fields| !fields.is_empty()) {
            6
        } else if question.is_empty() && document.is_empty() {
            2
        } else {
            4
        };
        Id::of(PURPOSE_SPACE, &parts[..stated])
    }

    /// What the body of a request holds beside the wire's own fields, by the role of its texts. Cohere has a word of
    /// its own for the role (`input_type`), and is handed nothing an offer states for it.
    fn fields(&self, role: EmbedRole) -> BTreeMap<String, String> {
        let stated = match role {
            EmbedRole::Question => &self.question_fields,
            EmbedRole::Document => &self.document_fields,
        };
        match self.shape {
            EmbedShape::OpenAi | EmbedShape::Infinity | EmbedShape::Jina => stated.clone(),
            EmbedShape::Cohere => BTreeMap::new(),
        }
    }

    fn destination(&self) -> String {
        match &self.target {
            RouteTarget::Local { address, .. } => address.to_string(),
            RouteTarget::Remote(remote) => remote.server_name.clone(),
        }
    }

    fn display_endpoint(&self) -> String {
        match &self.target {
            RouteTarget::Local { address, .. } => address.to_string(),
            RouteTarget::Remote(remote) => {
                format!("https://{}:{}", remote.server_name, remote.port)
            }
        }
    }

    fn is_remote(&self) -> bool {
        matches!(self.target, RouteTarget::Remote(_))
    }

    fn requires_login(&self) -> bool {
        matches!(&self.target, RouteTarget::Remote(remote) if remote.login.is_some())
    }

    fn channel_kind(&self) -> ChannelKind {
        match &self.target {
            RouteTarget::Local { .. } => ChannelKind::Supervised,
            RouteTarget::Remote(remote) => ChannelKind::External(remote.target_id),
        }
    }
}

struct ParsedHost {
    raw_lower: String,
    server_name: String,
    explicit_port: Option<u16>,
    ip: Option<IpAddr>,
    is_loopback: bool,
}

fn parse_port(text: &str) -> Result<u16, String> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err("has an invalid port".into());
    }
    let port: u16 = text
        .parse()
        .map_err(|_| "has an invalid port".to_string())?;
    if port == 0 {
        return Err("uses port 0".into());
    }
    Ok(port)
}

fn parse_host(raw: &str) -> Result<ParsedHost, String> {
    if raw.is_empty() {
        return Err("has an empty host".into());
    }
    if raw.chars().any(|c| c.is_control() || c.is_whitespace())
        || raw.contains(['@', '?', '#', '\\'])
    {
        return Err("has an invalid host".into());
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("http://") {
        return Err(
            "uses plaintext http off loopback; remote embedders require https (TLS)".into(),
        );
    }
    if lower.contains("://") || raw.contains('/') {
        return Err("names a scheme or path in host; give a bare host or host:port".into());
    }
    if let Some(rest) = raw.strip_prefix('[') {
        let (inner, after) = rest
            .split_once(']')
            .ok_or_else(|| "has an unclosed IPv6 host bracket".to_string())?;
        let addr: Ipv6Addr = inner
            .parse()
            .map_err(|_| "has an invalid IPv6 address".to_string())?;
        if addr.is_unspecified() {
            return Err("uses an unspecified address".into());
        }
        let explicit_port = match after {
            "" => None,
            port_part => {
                Some(parse_port(port_part.strip_prefix(':').ok_or_else(
                    || "has trailing characters after IPv6 host".to_string(),
                )?)?)
            }
        };
        let server_name = addr.to_string();
        let raw_lower = match explicit_port {
            Some(port) => format!("[{server_name}]:{port}"),
            None => format!("[{server_name}]"),
        };
        return Ok(ParsedHost {
            raw_lower,
            server_name,
            explicit_port,
            ip: Some(IpAddr::V6(addr)),
            is_loopback: addr.is_loopback(),
        });
    }
    let (host_part, explicit_port) = match raw.split_once(':') {
        Some((host, port_part)) => {
            if port_part.contains(':') {
                return Err("IPv6 hosts must be enclosed in brackets".into());
            }
            (host, Some(parse_port(port_part)?))
        }
        None => (raw, None),
    };
    if host_part.is_empty()
        || !host_part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    {
        return Err("has an invalid host name".into());
    }
    let server_name = host_part.to_ascii_lowercase();
    let ip = server_name.parse::<IpAddr>().ok();
    if ip.is_some_and(|addr| addr.is_unspecified()) {
        return Err("uses an unspecified address".into());
    }
    let is_loopback = ip.is_some_and(|addr| addr.is_loopback())
        || server_name == "localhost"
        || server_name.ends_with(".localhost");
    Ok(ParsedHost {
        raw_lower: lower,
        server_name,
        explicit_port,
        ip,
        is_loopback,
    })
}

fn target_id_for(
    provider: &Provider,
    codec: &str,
    server_name: &str,
    port: u16,
    base_path: &str,
) -> Id {
    let account_hex = provider.login.map(|handle| handle.account.to_hex());
    let custody_hex = provider.login.map(|handle| handle.login.to_hex());
    model_routes::target(
        &WORK_VECTOR,
        &Endpoint {
            provider: &provider.name,
            filler: provider.filler.as_str(),
            codec,
            scheme: "https",
            host: server_name,
            port,
            base_path,
            account: account_hex.as_deref(),
            custody: custody_hex.as_deref(),
            server: None,
        },
    )
}

/// Computes the canonical `scope.model_routes` target fingerprint for a remote HTTPS embedding
/// provider and codec (`openai.embed` or `infinity.embed`).
pub fn remote_target(provider: &Provider, codec: &str) -> Result<Id, String> {
    let raw_host = provider
        .host
        .as_deref()
        .ok_or_else(|| format!("provider {} has no host", provider.name))?;
    let parsed = parse_host(raw_host)?;
    if parsed.is_loopback {
        return Err(format!(
            "provider {} is on loopback, not remote",
            provider.name
        ));
    }
    let port = parsed.explicit_port.unwrap_or(443);
    let base_path = provider.base_path.trim_end_matches('/');
    Ok(target_id_for(
        provider,
        codec,
        &parsed.server_name,
        port,
        base_path,
    ))
}

/// What the role names now. `Ok(None)`: nothing. `Err`: something this host does not serve, and why.
fn named(
    gate: &Gate,
    view: &dyn View,
    programs: &Programs,
    host_network: &Network,
) -> Result<Option<(Route, Option<PlacedRequest>)>, String> {
    let in_force = |key| gate.machine_setting_in_force(&key);
    let listed = |roles: Value| {
        let offers = roles.as_map()?.get(ROLE)?.as_list()?.iter();
        let offers = offers.filter_map(Value::as_text).map(str::to_string);
        Some((ROLE.to_string(), offers.collect::<Vec<_>>()))
    };
    let roles: BTreeMap<String, Vec<String>> =
        in_force(keys::ROLES).and_then(listed).into_iter().collect();
    let season = in_force(keys::SEASON);
    let season = season.as_ref().and_then(Value::as_text);
    // Fast path when model routing is not installed or neither roles nor season is in force.
    if roles.is_empty() && season.is_none() {
        return Ok(None);
    }
    let local_only =
        in_force(keys::LOCAL_ONLY).is_some_and(|value| role_binding::kept_here(&value, ROLE));
    // The role is the vault's, the catalogue's rows stand where the Owner put them: at the vault's own place, or for
    // the whole of a world. The first place whose rows serve the role is taken, the vault's own before the others.
    let offer_rows = view.scan(&kinds::OFFER, &[]);
    if offer_rows.is_empty() && roles.is_empty() {
        return Ok(None);
    }
    let worlds: BTreeSet<Place> = offer_rows
        .into_iter()
        .map(|(_, row)| row.place)
        .filter(|place| *place == Place::whole_world(place.world))
        .collect();
    let mut why = None;
    for place in std::iter::once(log_place()).chain(worlds) {
        let offers = nearest_rows(view, &kinds::OFFER, place, |row: &OfferRow| {
            row.name.clone()
        });
        // An offer an agent outside this engine answers at is passed over, as in every walk.
        let offers = offers
            .into_iter()
            .filter(|(_, (_, row))| !row.outside_agent);
        let offers: BTreeMap<String, OfferRow> =
            offers.map(|(name, (_, row))| (name, row)).collect();
        let models = nearest_rows(view, &kinds::MODEL, place, |row: &Model| row.id.clone());
        let seasons = nearest_rows(view, &kinds::SEASON, place, |row: &Season| row.name.clone());
        let from = BindingFrom {
            purposes: &BTreeMap::new(),
            roles: &roles,
            season: season
                .and_then(|name| seasons.get(name))
                .map(|(_, row)| row),
            callers_models: &[],
            prefer_local: false,
            offers: &offers
                .iter()
                .map(|(name, row)| (name.clone(), row.clone().offer()))
                .collect(),
            models: &models.into_iter().map(|(id, (_, row))| (id, row)).collect(),
            localities: &BTreeMap::new(),
        };
        // A role nothing lists offers for names nothing, and so does an empty list.
        let bound = role_binding::bind(&Bind::Role(ROLE.into()), CallKind::Embed, &from);
        let Some(bound) = bound.filter(|b| !(b.able.is_empty() && b.unable.is_empty())) else {
            continue;
        };
        let by_name = |row: &Provider| row.name.clone();
        let providers = nearest_rows(view, &kinds::PROVIDER, place, by_name);
        for offer in bound.able.iter().filter_map(|name| offers.get(name)) {
            let provider = providers.get(&offer.provider).map(|(_, row)| row);
            match route_of(gate, offer, provider, programs, host_network, local_only) {
                Ok(resolved) => return Ok(Some(resolved)),
                Err(e) => why = why.or(Some(format!("the offer {}: {e}", offer.name))),
            }
        }
        why = why.or(Some(
            "no offer it names is one of the catalogue for embeddings".into(),
        ));
    }
    why.map_or(Ok(None), Err)
}

/// The route of an offer this host serves; `Err`: why it does not.
/// - Local loopback (`127.0.0.1:<port>` with no login and a configured local program) binds
///   `ChannelKind::Supervised` -> `Destination::Home`; `model.roles.local_only` stops none.
/// - Remote named HTTPS servers (`OwnServer` or `ThirdParty` locality, non-loopback host, mandatory
///   TLS `over_tls: true`, optional broker-validated kept login) require no local program and bind
///   `ChannelKind::External(target_id)` -> `Destination::External(target_id)`.
fn route_of(
    gate: &Gate,
    offer: &OfferRow,
    provider: Option<&Provider>,
    programs: &Programs,
    host_network: &Network,
    local_only: bool,
) -> Result<(Route, Option<PlacedRequest>), String> {
    let provider = provider.ok_or("its provider is not in the catalogue")?;
    let name = &provider.name;
    let codec = provider
        .codecs
        .get(&CallKind::Embed)
        .filter(|_| provider.filler == Wire::Embed.pack());
    let shape = codec
        .and_then(|codec| EmbedShape::of_codec(codec))
        .filter(|shape| matches!(shape, EmbedShape::OpenAi | EmbedShape::Infinity))
        .ok_or_else(|| {
            format!("its provider {name} speaks neither openai.embed nor infinity.embed")
        })?;
    let codec_name = codec.expect("shape matched codec").clone();
    // The wire refuses every request that holds such a field. The offer is told of here, and no server is started that
    // could be asked nothing.
    for (set, fields) in [
        ("question_fields", &offer.question_fields),
        ("document_fields", &offer.document_fields),
    ] {
        if let Some(field) = shape.fixed_field(fields) {
            return Err(format!(
                "its {set} state {field:?}, a field the request holds itself"
            ));
        }
    }
    let raw_host = provider
        .host
        .as_deref()
        .ok_or_else(|| format!("its provider {name} has no host"))?;
    let parsed = parse_host(raw_host).map_err(|why| format!("its provider {name} {why}"))?;
    let base_path = provider.base_path.trim_end_matches('/').to_string();

    if parsed.is_loopback {
        if provider.login.is_some() {
            return Err(format!(
                "its provider {name} takes a login, and a program of this machine is handed none"
            ));
        }
        let address = match (parsed.ip, parsed.explicit_port) {
            (Some(IpAddr::V4(ip)), Some(port)) if ip == Ipv4Addr::LOCALHOST && port != 0 => {
                SocketAddrV4::new(ip, port)
            }
            _ => return Err(format!("its provider {name} is not at 127.0.0.1:<port>")),
        };
        let program = programs
            .get(name)
            .ok_or_else(|| format!("this host was given no program for its provider {name}"))?;
        if offer.wire_model.starts_with('-') {
            return Err(
                "a program could read its provider's name for the model as an option".into(),
            );
        }
        let filled = |word: &String| {
            word.replace("{host}", &address.ip().to_string())
                .replace("{port}", &address.port().to_string())
                .replace("{model}", &offer.wire_model)
        };
        return Ok((
            Route {
                model: offer.model.clone(),
                wire_model: offer.wire_model.clone(),
                base_path,
                shape,
                prefixes: EmbedPrefixes {
                    question: offer.question_prefix.clone(),
                    document: offer.document_prefix.clone(),
                },
                question_fields: offer.question_fields.clone(),
                document_fields: offer.document_fields.clone(),
                target: RouteTarget::Local {
                    address,
                    program: program.iter().map(filled).collect(),
                },
            },
            None,
        ));
    }

    // Remote named HTTPS embedding server (no local program required).
    if !matches!(
        provider.locality,
        Locality::OwnServer | Locality::ThirdParty
    ) {
        return Err(format!(
            "its provider {name} must have OwnServer or ThirdParty locality for a remote embedder"
        ));
    }
    if local_only {
        return Err(format!(
            "the role {ROLE} is kept on this machine by model.roles.local_only"
        ));
    }
    let port = parsed.explicit_port.unwrap_or(443);
    ServerName::try_from(parsed.server_name.clone()).map_err(|_| {
        format!(
            "its provider {name} host {:?} cannot be verified against a TLS certificate",
            parsed.server_name
        )
    })?;
    let configured = host_network
        .leads_to
        .get(raw_host)
        .or_else(|| host_network.leads_to.get(&parsed.raw_lower))
        .or_else(|| host_network.leads_to.get(&parsed.server_name));
    let address = match configured {
        Some(reached) if !reached.over_tls => {
            return Err(format!(
                "its provider {name} is configured without TLS (over_tls: false); plaintext HTTP off loopback is refused"
            ));
        }
        Some(reached) => reached.address,
        None => match parsed.ip {
            Some(ip) => Address::Fixed(SocketAddr::new(ip, port)),
            None => Address::ResolvedAtPort(port),
        },
    };
    let target_id = target_id_for(provider, &codec_name, &parsed.server_name, port, &base_path);
    let (remote_login, placed_login) = match provider.login {
        None => (None, None),
        Some(handle) => {
            let embed_path = format!("{base_path}{OPENAI_PATH}");
            let purposes = [Wire::Embed.serve(), WORK_VECTOR];
            let hosts: Vec<&str> = if parsed.raw_lower != parsed.server_name {
                vec![parsed.raw_lower.as_str(), parsed.server_name.as_str()]
            } else {
                vec![parsed.server_name.as_str()]
            };
            let (placed, custody_version) = gate
                .place_embedder_login(handle.login, handle.account, &hosts, &embed_path, &purposes)
                .map_err(|refusal| {
                    format!("its login is refused ({}): {}", refusal.word, refusal.why)
                })?;
            (
                Some(RemoteLogin {
                    login: handle.login,
                    account: handle.account,
                    custody_version,
                }),
                Some(placed),
            )
        }
    };
    Ok((
        Route {
            model: offer.model.clone(),
            wire_model: offer.wire_model.clone(),
            base_path,
            shape,
            prefixes: EmbedPrefixes {
                question: offer.question_prefix.clone(),
                document: offer.document_prefix.clone(),
            },
            question_fields: offer.question_fields.clone(),
            document_fields: offer.document_fields.clone(),
            target: RouteTarget::Remote(RemoteTarget {
                provider: provider.name.clone(),
                codec: codec_name,
                server_name: parsed.server_name,
                raw_host: parsed.raw_lower,
                port,
                address,
                target_id,
                login: remote_login,
            }),
        },
        placed_login,
    ))
}

fn record_diagnostic(diagnostics: &Mutex<VecDeque<String>>, line: String) {
    eprintln!("{line}");
    let mut log = diagnostics.lock().unwrap_or_else(PoisonError::into_inner);
    if log.len() >= MAX_DIAGNOSTICS {
        log.pop_front();
    }
    log.push_back(line);
}

/// The one embedder object a host installs at its open when no explicit `Ports::embedder` is given.
/// What serves behind it follows the role ([`HomeEmbedder::follow`]) for both supervised local
/// loopback programs and remote named HTTPS servers; with nothing named, it answers nothing.
pub struct HomeEmbedder {
    programs: Programs,
    network: Network,
    follows: RwLock<Follows>,
    diagnostics: Arc<Mutex<VecDeque<String>>>,
}

/// The role as it was last read, the commit it was read at, and the server of what it named.
struct Follows {
    read_at: Option<u64>,
    named: Result<Option<Route>, String>,
    server: Option<Arc<Server>>,
}

impl HomeEmbedder {
    pub(crate) fn of(programs: Programs, network: Network) -> HomeEmbedder {
        let follows = Follows {
            read_at: None,
            named: Ok(None),
            server: None,
        };
        HomeEmbedder {
            programs,
            network,
            follows: RwLock::new(follows),
            diagnostics: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub(crate) fn diagnostics(&self) -> Vec<String> {
        self.diagnostics
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .cloned()
            .collect()
    }

    fn follows_read(&self) -> RwLockReadGuard<'_, Follows> {
        self.follows.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn follows_write(&self) -> RwLockWriteGuard<'_, Follows> {
        self.follows.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn server(&self) -> Option<Arc<Server>> {
        self.follows_read().server.clone()
    }

    /// Reads the role again when the vault moved on. What it names now is started and bound to the index; what it
    /// named before is let go. The host asks this before each tick.
    pub(crate) fn follow(self: &Arc<Self>, gate: &mut Gate) {
        let seq = gate.seq();
        if self.follows_read().read_at == Some(seq) {
            return;
        }
        self.follows_write().read_at = Some(seq);
        let view = gate.store_snapshot();
        // A copy that has not joined yet holds no vault to bind for.
        let Some(vault) = identity(&view).map(|identity| identity.vault.0) else {
            return;
        };
        let resolved = named(gate, &view, &self.programs, &self.network);
        let (named_route, placed_login) = match resolved {
            Ok(Some((route, placed))) => (Ok(Some(route)), placed),
            Ok(None) => (Ok(None), None),
            Err(why) => (Err(gate.mask_known_values(&why)), None),
        };
        if self.follows_read().named == named_route {
            drop(placed_login);
            return;
        }
        gate.unbind_index_embedder();
        let server = match &named_route {
            Ok(Some(route)) => Some(Server::start(
                route.clone(),
                &self.network,
                placed_login,
                self.diagnostics.clone(),
            )),
            Ok(None) => {
                drop(placed_login);
                None
            }
            Err(why) => {
                drop(placed_login);
                record_diagnostic(
                    &self.diagnostics,
                    format!("host.embedder: the role {ROLE} is not served here: {why}"),
                );
                None
            }
        };
        let before = {
            let mut follows = self.follows_write();
            follows.named = named_route;
            std::mem::replace(&mut follows.server, server.clone())
        };
        if let Some(before) = before {
            before.end();
        }
        if let Some(server) = server {
            let bound = gate.bind_index_embedder(self.clone(), server.link(vault));
            debug_assert!(bound, "this host installed this very embedder at its open");
        }
    }
}

impl Drop for HomeEmbedder {
    fn drop(&mut self) {
        if let Some(server) = self.server() {
            server.end();
        }
    }
}

impl Embedder for HomeEmbedder {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        self.server()?.take_or_ask(text)
    }
    fn space(&self) -> Id {
        self.server()
            .map_or_else(unnamed_space, |server| server.space)
    }
    fn embed_question(&self, question: &str, within_ms: u64) -> Option<Vec<f32>> {
        self.server()?
            .question(question, Duration::from_millis(within_ms))
    }
    fn progress(&self) -> Option<u64> {
        self.server()?.progress()
    }
}

/// The server of one route: its local process or remote HTTPS session, the texts it was handed and the vectors that came in.
struct Server {
    route: Route,
    space: Id,
    http: HttpPort,
    diagnostics: Arc<Mutex<VecDeque<String>>>,
    state: Mutex<State>,
    /// Told when a text comes to wait, when a question waited for nothing, and at the end.
    news: Condvar,
}

/// Live session state for a remote HTTPS embedder: holds its attested session generation and, when
/// configured, the broker-placed credential (which wipes itself on drop).
struct RemoteSession {
    session: Id,
    login: Option<PlacedRequest>,
}

#[derive(Default)]
struct State {
    ended: bool,
    process: Option<Process>,
    remote: Option<RemoteSession>,
    /// The texts that wait for the server, the first first; the ones it is asked for now are still among them.
    waiting: VecDeque<(Id, String)>,
    /// The vectors that came in, each with when, until the tick takes them.
    came: BTreeMap<Id, (Instant, Vec<f32>)>,
    /// The texts the server gives no vector, however short they are cut.
    refused: BTreeSet<Id>,
    /// How many requests of the fill were answered, a refusal among them.
    answers: u64,
    /// The texts that found no room since an answer came or was taken.
    passed_over: usize,
    /// How many texts the next request takes; 0 is 1.
    texts: usize,
    /// A question waited for nothing, and the server has answered nothing since.
    silent: bool,
    /// The last line the host said of it.
    said: String,
}

/// The process of a server, and the watcher that ends its whole group when this host lets go of it or is gone.
struct Process {
    child: Child,
    watcher: Child,
    session: Id,
    /// The sockets it was proved to listen with; none until it is.
    sockets: BTreeSet<u64>,
    /// It was proved, and it gave a word a vector.
    answers: bool,
}

impl Process {
    /// The watcher reads the end of its input and ends the group, at once and by force after a while. Both are
    /// waited for beside the host, the process last: its number is nobody else's before the watcher is done.
    fn end(mut self) {
        drop(self.watcher.stdin.take());
        std::thread::spawn(move || {
            let _ = self.watcher.wait();
            let _ = self.child.wait();
        });
    }
}

/// What the thread of a server does after a step.
enum Next {
    /// The server answered: on at once.
    Answered,
    Now,
    /// The process comes up: it is looked at again soon.
    Soon,
    /// The server is at fault: a pause, longer each time.
    Later,
}

impl Server {
    fn start(
        route: Route,
        host_network: &Network,
        placed_login: Option<PlacedRequest>,
        diagnostics: Arc<Mutex<VecDeque<String>>>,
    ) -> Arc<Server> {
        let (network, remote_state) = match &route.target {
            RouteTarget::Local { address, .. } => {
                drop(placed_login);
                let reached = Reached {
                    address: Address::Fixed((*address).into()),
                    look_up: None,
                    over_tls: false,
                    leaves_in_the_clear_beyond_this_machine: false,
                };
                let network = Network {
                    leads_to: BTreeMap::from([(address.to_string(), reached)]),
                    deadline: FILL,
                    largest_answer: LARGEST_ANSWER,
                    more_trusted_roots: Vec::new(),
                    resolver: Resolver::Fixed(BTreeMap::new()),
                };
                (network, None)
            }
            RouteTarget::Remote(remote) => {
                let reached = Reached {
                    address: remote.address,
                    look_up: None,
                    over_tls: true,
                    leaves_in_the_clear_beyond_this_machine: false,
                };
                let deadline = if host_network.deadline.is_zero() {
                    FILL
                } else {
                    host_network.deadline
                };
                let largest_answer = if host_network.largest_answer == 0 {
                    LARGEST_ANSWER
                } else {
                    host_network.largest_answer
                };
                let network = Network {
                    leads_to: BTreeMap::from([(remote.server_name.clone(), reached)]),
                    deadline,
                    largest_answer,
                    more_trusted_roots: host_network.more_trusted_roots.clone(),
                    resolver: host_network.resolver.clone(),
                };
                let count = STARTED.fetch_add(1, Ordering::Relaxed).to_le_bytes();
                let session = Id::of(SESSION, &[&std::process::id().to_le_bytes(), &count]);
                (
                    network,
                    Some(RemoteSession {
                        session,
                        login: placed_login,
                    }),
                )
            }
        };
        let state = State {
            remote: remote_state,
            ..State::default()
        };
        let server = Arc::new(Server {
            space: route.space(),
            http: HttpPort::new(network),
            diagnostics,
            state: Mutex::new(state),
            news: Condvar::new(),
            route,
        });
        let runs = server.clone();
        std::thread::spawn(move || runs.run());
        server
    }

    /// The link the Gate proves before it hands a text over: a supervised channel for a local
    /// loopback process or an external channel bound to `target_id` for a remote HTTPS server.
    fn link(self: &Arc<Self>, vault: Id) -> Link {
        let expected = self.route.channel_kind();
        let body = pack_model_wire::body(Wire::Embed);
        let transport = Transport::Runtime(self.clone());
        let path = ModelPath {
            call: PortCall::new(EMBEDDER, WORK_VECTOR).filled_by(Wire::Embed.pack()),
            entry: Wire::Embed.serve(),
            pin: body.pin(),
            body: Arc::new(body),
            transport: transport.clone(),
            outside: Vec::new(),
        };
        let server = self.clone();
        let attest = move || {
            Some(Session {
                vault,
                generation: server.session()?,
                kind: expected,
                transport: transport.clone(),
            })
        };
        Link {
            path,
            expected,
            attest: Some(Arc::new(attest)),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One line to whoever runs the host, once until another takes its place. It names no word of a
    /// row and strips any kept login value before emitting.
    fn say(&self, line: String) {
        let mut state = self.state();
        if state.said != line && !state.ended {
            let safe = match state.remote.as_ref().and_then(|r| r.login.as_ref()) {
                Some(placed) => {
                    let stripped = placed.strip_answer(line.as_bytes());
                    String::from_utf8_lossy(&stripped).into_owned()
                }
                None => line.clone(),
            };
            state.said = line;
            drop(state);
            record_diagnostic(
                &self.diagnostics,
                format!(
                    "host.embedder: {} at {}: {safe}",
                    self.route.model,
                    self.route.display_endpoint()
                ),
            );
        }
    }

    /// The session of the local process (while it lives and answers) or of the live remote route.
    fn session(&self) -> Option<Id> {
        let mut state = self.state();
        if state.ended {
            return None;
        }
        match &self.route.target {
            RouteTarget::Local { .. } => {
                let process = state.process.as_mut().filter(|process| process.answers)?;
                matches!(process.child.try_wait(), Ok(None)).then_some(process.session)
            }
            RouteTarget::Remote(_) => state.remote.as_ref().map(|remote| remote.session),
        }
    }

    /// Returns the placed auth header for this request: `None` if the server ended or a required
    /// login is missing (refuse to send); `Some(None)` if no login is configured; `Some(Some(..))`
    /// with the placed header bytes otherwise.
    fn login_header(&self) -> Option<Option<(String, Vec<u8>)>> {
        let state = self.state();
        if state.ended {
            return None;
        }
        if !self.route.requires_login() {
            return Some(None);
        }
        let placed = state.remote.as_ref()?.login.as_ref()?;
        let (name, value) = placed.secret_header();
        Some(Some((name.to_string(), value.to_vec())))
    }

    /// The end of it: the process is ended, any placed login is dropped and wiped, and nothing is asked any more.
    fn end(&self) {
        let mut state = self.state();
        state.ended = true;
        state.waiting.clear();
        if let Some(process) = state.process.take() {
            process.end();
        }
        state.remote.take();
        self.news.notify_all();
    }

    // What the tick and a question ask, on the Gate's thread.

    /// The vector of a text that came in; else the text waits for the server, when there is room.
    fn take_or_ask(&self, text: &str) -> Option<Vec<f32>> {
        let key = text_fingerprint(text);
        let mut state = self.state();
        if let Some((_, vector)) = state.came.remove(&key) {
            state.passed_over = 0;
            return Some(vector);
        }
        if state.refused.contains(&key) || state.waiting.iter().any(|(waits, _)| *waits == key) {
            return None;
        }
        if state.waiting.len() < WINDOW {
            state.waiting.push_back((key, text.to_string()));
            self.news.notify_all();
        } else {
            state.passed_over += 1;
        }
        None
    }

    /// The count of the answers, while there is room for a text or a vector to be taken. A vector that is not found
    /// among as many texts as may wait is of a text that is gone: it holds the tick at no more of them.
    fn progress(&self) -> Option<u64> {
        let state = self.state();
        let to_take = !state.came.is_empty() && state.passed_over < WINDOW;
        (state.waiting.len() < WINDOW || to_take).then_some(state.answers)
    }

    /// The vector of a question, within `within` and [`QUESTION`]. One the model refuses is asked by its first half,
    /// as a row's text is ([`Server::alone`]): the question's own words are cut, never the prefix before them. A server
    /// that let one question wait for nothing gets no other before it has answered something: its thread asks it.
    fn question(&self, question: &str, within: Duration) -> Option<Vec<f32>> {
        if self.state().silent || within < A_MOMENT {
            return None;
        }
        let until = Instant::now() + within.min(QUESTION);
        let mut asked = question;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if let Some(mut vectors) = self.vectors(&[asked], EmbedRole::Question, left) {
                return vectors.pop();
            }
            if until.saturating_duration_since(Instant::now()) < A_MOMENT {
                self.state().silent = true;
                self.news.notify_all();
                return None;
            }
            asked = &question[..question.floor_char_boundary(asked.len() / 2)];
            if asked.len() < SHORTEST {
                return None;
            }
        }
    }

    // What the server's own thread does.

    /// Starts the process, proves it and asks it for what waits, until the end.
    fn run(&self) {
        let mut pause = PAUSE;
        loop {
            let next = if self.session().is_some() {
                self.fill()
            } else {
                self.stand_up()
            };
            let wait = match next {
                Next::Answered => {
                    pause = PAUSE;
                    Duration::ZERO
                }
                Next::Now => Duration::ZERO,
                Next::Soon => COMES_UP,
                Next::Later => {
                    let longer = (pause * 2).min(LONGEST_PAUSE);
                    std::mem::replace(&mut pause, longer)
                }
            };
            if wait.is_zero() {
                if self.state().ended {
                    return;
                }
                continue;
            }
            let waited = self
                .news
                .wait_timeout_while(self.state(), wait, |state| !state.ended);
            if waited.unwrap_or_else(PoisonError::into_inner).0.ended {
                return;
            }
        }
    }

    /// One step toward a process that is proved to answer at the address.
    fn stand_up(&self) -> Next {
        let mut state = self.state();
        let runs = state
            .process
            .as_mut()
            .map(|process| (process.child.id(), process.child.try_wait()));
        let group = match runs {
            Some((group, Ok(None))) => group,
            Some((_, ended)) => {
                state.process.take().into_iter().for_each(Process::end);
                state.refused.clear();
                drop(state);
                let how = ended.ok().flatten().map(|status| status.to_string());
                self.say(format!(
                    "its program ended ({}) and is started again",
                    how.unwrap_or_default()
                ));
                return Next::Later;
            }
            None => {
                drop(state);
                return self.launch().map_or_else(
                    |why| {
                        self.say(format!("its program is not started: {why}"));
                        Next::Later
                    },
                    |()| Next::Soon,
                );
            }
        };
        drop(state);
        let RouteTarget::Local { address, .. } = &self.route.target else {
            return Next::Now;
        };
        let sockets = listening_at(*address);
        if sockets.is_empty() || !held_by(group, &sockets) {
            return Next::Soon;
        }
        if let Some(process) = &mut self.state().process {
            process.sockets = sockets;
        }
        if self.vectors(&[A_WORD], EmbedRole::Document, FILL).is_none() {
            return Next::Soon;
        }
        let mut state = self.state();
        state.silent = false;
        if let Some(process) = &mut state.process {
            process.answers = true;
        }
        drop(state);
        self.say("it answers".into());
        Next::Now
    }

    /// Starts the program at an address nobody listens at, in a process group of its own, with a watcher as every
    /// program of this host has one ([`WATCH`]). It is handed nothing of the host's own: no variable that names it.
    fn launch(&self) -> Result<(), String> {
        let RouteTarget::Local { address, program } = &self.route.target else {
            return Err("remote route launches no local program".into());
        };
        let free = TcpListener::bind(*address);
        drop(free.map_err(|e| format!("another program is at the address ({})", e.kind()))?);
        let mut words = program.iter();
        let mut command = Command::new(words.next().ok_or("it has no name")?);
        command.args(words).process_group(0);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("ONEIRON_") {
                command.env_remove(name);
            }
        }
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let group = child.id().to_string();
        let mut watcher = Command::new("sh");
        watcher.args(["-c", WATCH, "sh", &group]).process_group(0);
        watcher
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let watcher = match watcher.spawn() {
            Ok(watcher) => watcher,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("nothing would end it with this host: {e}"));
            }
        };
        let count = STARTED.fetch_add(1, Ordering::Relaxed).to_le_bytes();
        let process = Process {
            session: Id::of(SESSION, &[&std::process::id().to_le_bytes(), &count]),
            child,
            watcher,
            sockets: BTreeSet::new(),
            answers: false,
        };
        self.say("its program is started; it must listen at this very address to be asked".into());
        let mut state = self.state();
        if state.ended {
            process.end();
        } else {
            state.process = Some(process);
        }
        Ok(())
    }

    /// One request for the texts that wait first; with none, a look at a silent server or a wait for a text.
    fn fill(&self) -> Next {
        let mut state = self.state();
        if state.waiting.is_empty() && !state.silent && !state.ended {
            let waited = self.news.wait_timeout(state, IDLE);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        let silent = state.silent;
        let first = state.waiting.iter().take(state.texts.max(1));
        let texts: Vec<String> = first.map(|(_, text)| text.clone()).collect();
        drop(state);
        let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
        if texts.is_empty() {
            let answers = silent && self.vectors(&[A_WORD], EmbedRole::Document, FILL).is_some();
            if answers {
                self.state().silent = false;
            }
            return if silent && !answers {
                Next::Later
            } else {
                Next::Now
            };
        }
        let began = Instant::now();
        match self.vectors(&texts, EmbedRole::Document, FILL) {
            Some(vectors) => {
                self.answered(vectors, Some(began.elapsed()));
                Next::Answered
            }
            None if texts.len() > 1 => {
                self.state().texts = 1;
                Next::Now
            }
            None => self.alone(texts[0]),
        }
    }

    /// The text that waits first got no vector alone. When a word gets none either, the server is at fault: the text
    /// waits, whole, behind the others. Else the text is, most often too long for the model: what it begins with is
    /// asked in its place, the half of it and again the half, each behind the whole prefix. One that is refused to the
    /// last is given up for as long as this process lives, and its row stays owed.
    fn alone(&self, text: &str) -> Next {
        let mut asked = text;
        while self.vectors(&[A_WORD], EmbedRole::Document, FILL).is_some() {
            if let Some(vectors) = self.vectors(&[asked], EmbedRole::Document, FILL) {
                self.answered(vectors, None);
                return Next::Answered;
            }
            asked = &text[..text.floor_char_boundary(asked.len() / 2)];
            if asked.len() < SHORTEST {
                let mut state = self.state();
                state.answers += 1;
                if let Some((key, _)) = state.waiting.pop_front() {
                    state.refused.insert(key);
                }
                drop(state);
                self.say(
                    "it refuses a row's text however short it is cut: the row has no vector".into(),
                );
                return Next::Answered;
            }
        }
        let mut state = self.state();
        if let Some(first) = state.waiting.pop_front() {
            state.waiting.push_back(first);
        }
        Next::Later
    }

    /// The vectors of the texts that wait first. `took`: how long the request took that asked for them as they are.
    fn answered(&self, vectors: Vec<Vec<f32>>, took: Option<Duration>) {
        let mut state = self.state();
        state.texts = match took {
            Some(took) if took > A_BATCH => vectors.len() / 2,
            Some(took) if took < A_BATCH / 2 => (vectors.len() * 2).clamp(state.texts, TEXTS),
            _ => state.texts,
        };
        let now = Instant::now();
        state
            .came
            .retain(|_, (when, _)| now.duration_since(*when) < UNTAKEN);
        for vector in vectors {
            if let Some((key, _)) = state.waiting.pop_front() {
                state.came.insert(key, (now, vector));
            }
        }
        state.answers += 1;
        state.passed_over = 0;
        state.silent = false;
    }

    /// The vectors of `texts`, in their order: none when no whole answer of finite numbers comes within `within`.
    /// `role` says what the texts are. They are handed over as they are, and the wire puts the offer's prefix for that
    /// role before each and its fields for that role into the body, on every request anew.
    fn vectors(&self, texts: &[&str], role: EmbedRole, within: Duration) -> Option<Vec<Vec<f32>>> {
        let part = |text: &&str| slot::Part::Text {
            text: text.to_string(),
            signature: None,
        };
        let message = slot::Message {
            role: slot::Role::User,
            parts: texts.iter().map(part).collect(),
        };
        let asked = slot::SlotRequest {
            kind: slot::CallKind::Embed,
            model: self.route.wire_model.clone(),
            route: slot::Route {
                provider: self.route.model.clone(),
                codec: String::new(),
                host: None,
                base_path: self.route.base_path.clone(),
                login: None,
            },
            messages: vec![message],
            tools: Vec::new(),
            params: self.route.fields(role),
            provider_options: BTreeMap::new(),
            schema: None,
            deadline: None,
            limits: slot::limits_not_stated(),
            voice: None,
            raw_controls: Vec::new(),
        };
        let shape = self.route.shape;
        let document = shape
            .documents_as(&asked, &self.route.wire_model, role, &self.route.prefixes)
            .ok()?
            .pop()?;
        let header = self.login_header()?;
        let act = Id::of(REQUEST, &[&document.request.body]);
        let mut request = WireRequest {
            act,
            number: 0,
            destination: self.route.destination(),
            method: document.request.method,
            path: format!("{}{}", self.route.base_path, document.request.path),
            query: document.request.query,
            headers: document.request.headers,
            header,
            payload: document.request.body,
            is_look_up: false,
            within_ms: Some(u64::try_from(within.as_millis()).unwrap_or(u64::MAX)),
        };
        let encoded = postcard::to_allocvec(&request).ok().map(Zeroizing::new);
        if let Some((_, ref mut value)) = request.header {
            value.zeroize();
        }
        request.payload.zeroize();
        let encoded = encoded?;
        let answer = self.sent(act, &encoded)?;
        drop(encoded);
        let answer = FarAnswer::read(&answer)?;
        if answer.status != 200 {
            if self.route.is_remote() {
                self.say(format!("remote server answered HTTP {}", answer.status));
            }
            return None;
        }
        let body = serde_json::from_slice(&answer.body).ok()?;
        let vectors = shape.vectors(&body, document.count)?;
        vectors
            .iter()
            .flatten()
            .all(|x| x.is_finite())
            .then_some(vectors)
    }

    /// One request to the server, and its whole answer. For a local process it leaves only while
    /// the sockets listening at the loopback address are the ones the process was proved by; for a
    /// remote HTTPS server it leaves over TLS while the server has not ended.
    fn sent(&self, act: Id, request: &[u8]) -> Option<Vec<u8>> {
        match &self.route.target {
            RouteTarget::Local { address, .. } => {
                let listening = listening_at(*address);
                {
                    let mut state = self.state();
                    let process = state.process.as_mut()?;
                    if listening.is_empty() || process.sockets != listening {
                        process.answers = false;
                        return None;
                    }
                }
                match self.http.send(act, request) {
                    SendOutcome::Sent { answer } => Some(answer),
                    SendOutcome::Failed { .. } | SendOutcome::Unknown => None,
                }
            }
            RouteTarget::Remote(_) => {
                if self.state().ended {
                    return None;
                }
                match self.http.send(act, request) {
                    SendOutcome::Sent { answer } => Some(answer),
                    SendOutcome::Failed { why } => {
                        self.say(format!("request did not leave: {why}"));
                        None
                    }
                    SendOutcome::Unknown => None,
                }
            }
        }
    }
}

impl ModelPort for Server {
    /// One request of the wire (a `WireRequest`) to the process of `generation`, and its answer (a `FarAnswer`).
    fn accept(&self, generation: Id, bytes: &[u8]) -> Option<Vec<u8>> {
        let same = self.session() == Some(generation);
        same.then(|| self.sent(Id::of(REQUEST, &[bytes]), bytes))
            .flatten()
    }
}

/// One live listening IPv4 TCP socket observed from the OS, with its unique kernel socket
/// identity, bound address, and owning process group ID.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ObservedListener {
    socket_id: u64,
    addr: SocketAddrV4,
    pgid: u32,
}

/// Returns the set of unique socket IDs listening at exact address `at` from `observed`.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn matching_listener_ids(at: SocketAddrV4, observed: &[ObservedListener]) -> BTreeSet<u64> {
    observed
        .iter()
        .filter(|listener| listener.addr == at)
        .map(|listener| listener.socket_id)
        .collect()
}

/// Returns `true` iff `sockets` is non-empty and every socket ID in `sockets` is currently held
/// by `group` (with no foreign process group also holding a descriptor to any of those sockets).
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn all_sockets_held_by(group: u32, sockets: &BTreeSet<u64>, observed: &[ObservedListener]) -> bool {
    if sockets.is_empty() {
        return false;
    }
    sockets.iter().all(|&socket_id| {
        let mut owned_by_group = false;
        for listener in observed {
            if listener.socket_id == socket_id {
                if listener.pgid != group {
                    return false;
                }
                owned_by_group = true;
            }
        }
        owned_by_group
    })
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Derives a deterministic, non-zero 64-bit identity for a Darwin kernel TCP socket.
///
/// Prefers the kernel socket handle (`soi_so`) combined with the monotonic `inpcb` generation
/// count (`insi_gencnt`) so inherited FDs share one identity while a listener replacement on the
/// same port (even reusing a kernel slab slot) produces a distinct identity. Falls back
/// deterministically to `(pid, fd)` if both kernel handles are zero.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn darwin_socket_id(soi_so: u64, insi_gencnt: u64, pid: i32, fd: i32) -> u64 {
    let raw = if soi_so != 0 || insi_gencnt != 0 {
        splitmix64(soi_so ^ splitmix64(insi_gencnt))
    } else {
        let pid_bits = u64::from(u32::try_from(pid).unwrap_or(0));
        let fd_bits = u64::from(u32::try_from(fd).unwrap_or(0));
        splitmix64((pid_bits << 32) | fd_bits)
    };
    if raw == 0 { 1 } else { raw }
}

/// Darwin `<sys/proc_info.h>` constants and ABI-exact layouts for `PROC_PIDFDSOCKETINFO`.
#[allow(dead_code)]
mod darwin_proc_info {
    use super::darwin_socket_id;
    use std::mem::offset_of;
    use std::net::{Ipv4Addr, SocketAddrV4};

    pub const PROC_ALL_PIDS: u32 = 1;
    pub const PROC_PIDFDSOCKETINFO: libc::c_int = 3;
    pub const SOCKINFO_TCP: libc::c_int = 2;
    pub const TSI_S_LISTEN: libc::c_int = 1;
    pub const INI_IPV4: u8 = 0x1;
    pub const DARWIN_AF_INET: libc::c_int = 2;
    pub const DARWIN_SOCK_STREAM: libc::c_int = 1;
    pub const SOCK_MAXADDRLEN: usize = 255;

    #[cfg(target_os = "macos")]
    const _: () = {
        assert!(DARWIN_AF_INET == libc::AF_INET);
        assert!(DARWIN_SOCK_STREAM == libc::SOCK_STREAM);
        assert!(SOCK_MAXADDRLEN == libc::SOCK_MAXADDRLEN as usize);
        assert!(size_of::<VinfoStat>() == size_of::<libc::vinfo_stat>());
    };

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct ProcFileInfo {
        pub fi_openflags: u32,
        pub fi_status: u32,
        pub fi_offset: i64,
        pub fi_type: i32,
        pub fi_guardflags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct VinfoStat {
        pub vst_dev: u32,
        pub vst_mode: u16,
        pub vst_nlink: u16,
        pub vst_ino: u64,
        pub vst_uid: u32,
        pub vst_gid: u32,
        pub vst_atime: i64,
        pub vst_atimensec: i64,
        pub vst_mtime: i64,
        pub vst_mtimensec: i64,
        pub vst_ctime: i64,
        pub vst_ctimensec: i64,
        pub vst_birthtime: i64,
        pub vst_birthtimensec: i64,
        pub vst_size: i64,
        pub vst_blocks: i64,
        pub vst_blksize: i32,
        pub vst_flags: u32,
        pub vst_gen: u32,
        pub vst_rdev: u32,
        pub vst_qspare: [i64; 2],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct SockbufInfo {
        pub sbi_cc: u32,
        pub sbi_hiwat: u32,
        pub sbi_mbcnt: u32,
        pub sbi_mbmax: u32,
        pub sbi_lowat: u32,
        pub sbi_flags: i16,
        pub sbi_timeo: i16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct In4In6Addr {
        pub i46a_pad32: [u32; 3],
        pub i46a_addr4: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub union InSockinfoAddr {
        pub ina_46: In4In6Addr,
        pub ina_6: [u8; 16],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct InSockinfoV4 {
        pub in4_tos: u8,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct InSockinfoV6 {
        pub in6_hlim: u8,
        pub in6_cksum: libc::c_int,
        pub in6_ifindex: u16,
        pub in6_hops: i16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct InSockinfo {
        pub insi_fport: libc::c_int,
        pub insi_lport: libc::c_int,
        pub insi_gencnt: u64,
        pub insi_flags: u32,
        pub insi_flow: u32,
        pub insi_vflag: u8,
        pub insi_ip_ttl: u8,
        pub rfu_1: u32,
        pub insi_faddr: InSockinfoAddr,
        pub insi_laddr: InSockinfoAddr,
        pub insi_v4: InSockinfoV4,
        pub insi_v6: InSockinfoV6,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct TcpSockinfo {
        pub tcpsi_ini: InSockinfo,
        pub tcpsi_state: libc::c_int,
        pub tcpsi_timer: [libc::c_int; 4],
        pub tcpsi_mss: libc::c_int,
        pub tcpsi_flags: u32,
        pub rfu_1: u32,
        pub tcpsi_tp: u64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct UnSockinfo {
        pub unsi_conn_so: u64,
        pub unsi_conn_pcb: u64,
        pub unsi_addr: [u8; SOCK_MAXADDRLEN],
        pub unsi_caddr: [u8; SOCK_MAXADDRLEN],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub union SocketProto {
        pub pri_in: InSockinfo,
        pub pri_tcp: TcpSockinfo,
        pub pri_un: UnSockinfo,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct SocketInfo {
        pub soi_stat: VinfoStat,
        pub soi_so: u64,
        pub soi_pcb: u64,
        pub soi_type: libc::c_int,
        pub soi_protocol: libc::c_int,
        pub soi_family: libc::c_int,
        pub soi_options: i16,
        pub soi_linger: i16,
        pub soi_state: i16,
        pub soi_qlen: i16,
        pub soi_incqlen: i16,
        pub soi_qlimit: i16,
        pub soi_timeo: i16,
        pub soi_error: u16,
        pub soi_oobmark: u32,
        pub soi_rcv: SockbufInfo,
        pub soi_snd: SockbufInfo,
        pub soi_kind: libc::c_int,
        pub rfu_1: u32,
        pub soi_proto: SocketProto,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct SocketFdInfo {
        pub pfi: ProcFileInfo,
        pub psi: SocketInfo,
    }

    const _: () = {
        assert!(size_of::<ProcFileInfo>() == 24);
        assert!(size_of::<VinfoStat>() == 136);
        assert!(size_of::<SockbufInfo>() == 24);
        assert!(size_of::<In4In6Addr>() == 16);
        assert!(size_of::<InSockinfo>() == 80);
        assert!(size_of::<TcpSockinfo>() == 120);
        assert!(size_of::<UnSockinfo>() == 528);
        assert!(size_of::<SocketProto>() == 528);
        assert!(size_of::<SocketInfo>() == 768);
        assert!(size_of::<SocketFdInfo>() == 792);

        assert!(offset_of!(SocketFdInfo, psi) == 24);
        assert!(offset_of!(SocketInfo, soi_so) == 136);
        assert!(offset_of!(SocketInfo, soi_type) == 152);
        assert!(offset_of!(SocketInfo, soi_family) == 160);
        assert!(offset_of!(SocketInfo, soi_kind) == 232);
        assert!(offset_of!(SocketInfo, soi_proto) == 240);
        assert!(offset_of!(In4In6Addr, i46a_addr4) == 12);
        assert!(offset_of!(InSockinfo, insi_lport) == 4);
        assert!(offset_of!(InSockinfo, insi_gencnt) == 8);
        assert!(offset_of!(InSockinfo, insi_vflag) == 24);
        assert!(offset_of!(InSockinfo, insi_laddr) == 48);
        assert!(offset_of!(TcpSockinfo, tcpsi_state) == 80);
    };

    /// Extracts `(socket_id, addr)` from a populated Darwin `socket_fdinfo` iff it describes a
    /// listening IPv4 TCP socket (`AF_INET`, `SOCK_STREAM`, `SOCKINFO_TCP`, `TSI_S_LISTEN`,
    /// `INI_IPV4`).
    pub fn listening_ipv4_tcp(
        info: &SocketFdInfo,
        pid: i32,
        fd: i32,
    ) -> Option<(u64, SocketAddrV4)> {
        let psi = &info.psi;
        if psi.soi_family != DARWIN_AF_INET
            || psi.soi_type != DARWIN_SOCK_STREAM
            || psi.soi_kind != SOCKINFO_TCP
        {
            return None;
        }
        #[allow(unsafe_code)]
        // SAFETY: `soi_kind == SOCKINFO_TCP` selects the `pri_tcp` union variant populated by XNU.
        let tcp = unsafe { psi.soi_proto.pri_tcp };
        if tcp.tcpsi_state != TSI_S_LISTEN || (tcp.tcpsi_ini.insi_vflag & INI_IPV4) == 0 {
            return None;
        }
        let raw_port = u16::try_from(tcp.tcpsi_ini.insi_lport).ok()?;
        let port = u16::from_be(raw_port);
        if port == 0 {
            return None;
        }
        #[allow(unsafe_code)]
        // SAFETY: `INI_IPV4` selects the `ina_46` union variant containing the IPv4 `in_addr`.
        let s_addr = unsafe { tcp.tcpsi_ini.insi_laddr.ina_46.i46a_addr4 };
        let ip = Ipv4Addr::from(s_addr.to_ne_bytes());
        let socket_id = darwin_socket_id(psi.soi_so, tcp.tcpsi_ini.insi_gencnt, pid, fd);
        Some((socket_id, SocketAddrV4::new(ip, port)))
    }
}

/// The sockets that listen at exactly `at`, by the system's numbers: the ones a connection to it comes to.
#[cfg(target_os = "linux")]
fn listening_at(at: SocketAddrV4) -> BTreeSet<u64> {
    use std::io::BufRead;
    const LISTENS: &str = "0A";
    let here = format!(
        "{:08X}:{:04X}",
        u32::from_ne_bytes(at.ip().octets()),
        at.port()
    );
    let Ok(file) = std::fs::File::open("/proc/net/tcp") else {
        return BTreeSet::new();
    };
    let mut reader = std::io::BufReader::new(file);
    let mut line = String::with_capacity(256);
    let mut found = BTreeSet::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            // An incomplete table cannot prove the child owns every listening socket.
            Err(_) => return BTreeSet::new(),
            Ok(_) => {}
        }
        let mut cols = line.split_ascii_whitespace();
        if cols.nth(1) != Some(here.as_str()) {
            continue;
        }
        if cols.nth(1) != Some(LISTENS) {
            continue;
        }
        if let Some(inode) = cols.nth(5).and_then(|s| s.parse().ok()) {
            found.insert(inode);
        }
    }
    found
}

/// Whether the processes of the group `group` hold every one of `sockets`.
#[cfg(target_os = "linux")]
fn held_by(group: u32, sockets: &BTreeSet<u64>) -> bool {
    if sockets.is_empty() {
        return false;
    }
    let entries = |folder: String| std::fs::read_dir(folder).into_iter().flatten().flatten();
    let in_group = |process: &std::path::Path| {
        // Behind the program's name, which may hold anything: the state, the parent, the group.
        let stat = std::fs::read_to_string(process.join("stat")).unwrap_or_default();
        let behind = stat.rsplit_once(')').map_or("", |(_, behind)| behind);
        behind.split_ascii_whitespace().nth(2) == Some(group.to_string().as_str())
    };
    let mut left = sockets.clone();
    for process in entries("/proc".into())
        .map(|entry| entry.path())
        .filter(|path| in_group(path))
    {
        for handle in entries(process.join("fd").display().to_string()) {
            let leads_to = std::fs::read_link(handle.path()).unwrap_or_default();
            let leads_to = leads_to.to_string_lossy();
            let socket = leads_to
                .strip_prefix("socket:[")
                .and_then(|rest| rest.strip_suffix(']'));
            if let Some(socket) = socket.and_then(|number| number.parse().ok()) {
                left.remove(&socket);
            }
        }
    }
    left.is_empty()
}

#[cfg(target_os = "macos")]
fn macos_list_all_pids() -> Option<Vec<libc::pid_t>> {
    const MAX_PIDS: usize = 131_072;
    #[allow(unsafe_code)]
    // SAFETY: `proc_listpids(PROC_ALL_PIDS, 0, NULL, 0)` queries the estimated byte size without writing.
    let est =
        unsafe { libc::proc_listpids(darwin_proc_info::PROC_ALL_PIDS, 0, std::ptr::null_mut(), 0) };
    if est < 0 {
        return None;
    }
    let pid_size = size_of::<libc::pid_t>();
    let mut cap = ((est as usize) / pid_size)
        .saturating_add(128)
        .clamp(128, MAX_PIDS);
    loop {
        let mut buf = vec![0 as libc::pid_t; cap];
        let byte_len = libc::c_int::try_from(buf.len().saturating_mul(pid_size)).ok()?;
        #[allow(unsafe_code)]
        // SAFETY: `buf` is a writable `pid_t` buffer of exactly `byte_len` bytes.
        let rc = unsafe {
            libc::proc_listpids(
                darwin_proc_info::PROC_ALL_PIDS,
                0,
                buf.as_mut_ptr().cast::<libc::c_void>(),
                byte_len,
            )
        };
        if rc < 0 {
            return None;
        }
        let count = ((rc as usize) / pid_size).min(buf.len());
        if count >= buf.len() {
            if cap < MAX_PIDS {
                cap = (cap * 2).min(MAX_PIDS);
                continue;
            }
            return None;
        }
        buf.truncate(count);
        buf.retain(|&pid| pid > 0);
        return Some(buf);
    }
}

#[cfg(target_os = "macos")]
enum MacosPgid {
    Found(u32),
    Gone,
    Failed,
}

#[cfg(target_os = "macos")]
fn macos_pid_pgid(pid: libc::pid_t) -> MacosPgid {
    let expected = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    #[allow(unsafe_code)]
    // SAFETY: `proc_bsdinfo` is a plain C struct; `proc_pidinfo` populates it when returning `expected`.
    let (rc, info) = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let rc = libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&raw mut info).cast::<libc::c_void>(),
            expected,
        );
        (rc, info)
    };
    if rc == expected {
        return MacosPgid::Found(info.pbi_pgid);
    }
    #[allow(unsafe_code)]
    // SAFETY: `getpgid` takes a `pid_t` and returns a `pid_t` or `-1` with `errno`.
    let pgid = unsafe { libc::getpgid(pid) };
    if pgid >= 0 {
        return match u32::try_from(pgid) {
            Ok(id) => MacosPgid::Found(id),
            Err(_) => MacosPgid::Failed,
        };
    }
    if std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
        MacosPgid::Gone
    } else {
        MacosPgid::Failed
    }
}

#[cfg(target_os = "macos")]
fn macos_observed_listeners(filter: Option<SocketAddrV4>) -> Option<Vec<ObservedListener>> {
    const MAX_FDS: usize = 65_536;
    let pids = macos_list_all_pids()?;
    let fd_size = size_of::<libc::proc_fdinfo>();
    let sock_size = size_of::<darwin_proc_info::SocketFdInfo>() as libc::c_int;
    #[allow(unsafe_code)]
    // SAFETY: `proc_fdinfo` is a plain C struct of integers; all-zero bytes is valid.
    let zero_fd: libc::proc_fdinfo = unsafe { std::mem::zeroed() };
    let mut fd_buf = vec![zero_fd; 256];
    let mut observed = Vec::new();

    for pid in pids {
        let fd_count = loop {
            let byte_len = libc::c_int::try_from(fd_buf.len().saturating_mul(fd_size)).ok()?;
            #[allow(unsafe_code)]
            // SAFETY: `fd_buf` is a writable `proc_fdinfo` buffer of exactly `byte_len` bytes.
            let rc = unsafe {
                libc::proc_pidinfo(
                    pid as libc::c_int,
                    libc::PROC_PIDLISTFDS,
                    0,
                    fd_buf.as_mut_ptr().cast::<libc::c_void>(),
                    byte_len,
                )
            };
            if rc <= 0 {
                break 0;
            }
            let count = ((rc as usize) / fd_size).min(fd_buf.len());
            if count >= fd_buf.len() {
                if fd_buf.len() < MAX_FDS {
                    let next_len = (fd_buf.len() * 2).min(MAX_FDS);
                    fd_buf.resize(next_len, zero_fd);
                    continue;
                }
                return None;
            }
            break count;
        };
        if fd_count == 0 {
            continue;
        }

        let mut pid_pgid: Option<u32> = None;
        for fd_info in &fd_buf[..fd_count] {
            if fd_info.proc_fdtype != libc::PROX_FDTYPE_SOCKET as u32 {
                continue;
            }
            #[allow(unsafe_code)]
            // SAFETY: `SocketFdInfo` is a `#[repr(C)]` plain-data struct matching Darwin's `struct socket_fdinfo`.
            let (rc, sock_info) = unsafe {
                let mut sock_info: darwin_proc_info::SocketFdInfo = std::mem::zeroed();
                let rc = libc::proc_pidfdinfo(
                    pid as libc::c_int,
                    fd_info.proc_fd as libc::c_int,
                    darwin_proc_info::PROC_PIDFDSOCKETINFO,
                    (&raw mut sock_info).cast::<libc::c_void>(),
                    sock_size,
                );
                (rc, sock_info)
            };
            if rc != sock_size {
                continue;
            }
            let Some((socket_id, addr)) =
                darwin_proc_info::listening_ipv4_tcp(&sock_info, pid, fd_info.proc_fd)
            else {
                continue;
            };
            if filter.is_some_and(|target| addr != target) {
                continue;
            }
            let pgid = match pid_pgid {
                Some(pgid) => pgid,
                None => match macos_pid_pgid(pid) {
                    MacosPgid::Found(pgid) => {
                        pid_pgid = Some(pgid);
                        pgid
                    }
                    MacosPgid::Gone => break,
                    MacosPgid::Failed => return None,
                },
            };
            observed.push(ObservedListener {
                socket_id,
                addr,
                pgid,
            });
        }
    }

    Some(observed)
}

/// The sockets that listen at exactly `at`, by the system's kernel socket identities.
#[cfg(target_os = "macos")]
fn listening_at(at: SocketAddrV4) -> BTreeSet<u64> {
    let Some(observed) = macos_observed_listeners(Some(at)) else {
        return BTreeSet::new();
    };
    matching_listener_ids(at, &observed)
}

/// Whether the processes of the group `group` exclusively hold every one of `sockets`.
#[cfg(target_os = "macos")]
fn held_by(group: u32, sockets: &BTreeSet<u64>) -> bool {
    if sockets.is_empty() {
        return false;
    }
    let Some(observed) = macos_observed_listeners(None) else {
        return false;
    };
    all_sockets_held_by(group, sockets, &observed)
}

/// Systems without a verified socket-ownership probe fail closed so an unrelated local process
/// can never impersonate the house embedder on loopback.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn listening_at(_at: SocketAddrV4) -> BTreeSet<u64> {
    BTreeSet::new()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn held_by(_group: u32, _sockets: &BTreeSet<u64>) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    type Fields = BTreeMap<String, String>;

    fn fields(stated: &[(&str, &str)]) -> Fields {
        let owned = |(name, value): &(&str, &str)| (name.to_string(), value.to_string());
        stated.iter().map(owned).collect()
    }

    fn route(
        question: &str,
        document: &str,
        question_fields: Fields,
        document_fields: Fields,
    ) -> Route {
        Route {
            model: "fam/m".into(),
            wire_model: "m".into(),
            base_path: String::new(),
            shape: EmbedShape::OpenAi,
            prefixes: EmbedPrefixes {
                question: question.into(),
                document: document.into(),
            },
            question_fields,
            document_fields,
            target: RouteTarget::Local {
                address: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 1),
                program: Vec::new(),
            },
        }
    }

    fn space(question: &str, document: &str) -> Id {
        route(question, document, Fields::new(), Fields::new()).space()
    }

    fn few_fields() -> impl Strategy<Value = Fields> {
        proptest::collection::btree_map("a{1,2}", "a{0,1}", 0..3)
    }

    #[test]
    fn a_route_with_no_prefix_has_the_space_its_model_had_before_an_offer_could_state_one() {
        assert_eq!(space("", ""), Id::of(PURPOSE_SPACE, &[b"fam/m", b"m"]));
    }

    #[test]
    fn a_route_with_no_body_field_keeps_the_space_it_had_by_its_prefixes() {
        for (question, document) in [("query: ", "passage: "), ("query: ", ""), ("", "passage: ")] {
            let parts = ["fam/m", "m", question, document].map(str::as_bytes);
            assert_eq!(space(question, document), Id::of(PURPOSE_SPACE, &parts));
        }
    }

    #[test]
    fn a_body_field_of_another_role_name_or_value_is_another_space() {
        let stated = [
            (fields(&[]), fields(&[])),
            (fields(&[("a", "1")]), fields(&[])),
            (fields(&[]), fields(&[("a", "1")])),
            (fields(&[("a", "1")]), fields(&[("a", "1")])),
            (fields(&[("a", "2")]), fields(&[])),
            (fields(&[("a", "11")]), fields(&[])),
            (fields(&[("a1", "1")]), fields(&[])),
            (fields(&[("a", "1"), ("b", "1")]), fields(&[])),
            (fields(&[("a", "1")]), fields(&[("b", "1")])),
        ];
        let count = stated.len();
        let spaces = stated.map(|(question, document)| route("", "", question, document).space());
        assert_eq!(BTreeSet::from(spaces).len(), count);
    }

    #[test]
    fn a_request_holds_the_fields_of_its_own_role_and_one_to_cohere_holds_none() {
        let (asked, kept) = (
            fields(&[("task", "\"query\"")]),
            fields(&[("task", "\"passage\"")]),
        );
        let held = |shape| {
            let route = Route {
                shape,
                ..route("", "", asked.clone(), kept.clone())
            };
            [EmbedRole::Question, EmbedRole::Document].map(|role| route.fields(role))
        };
        for shape in [EmbedShape::OpenAi, EmbedShape::Infinity, EmbedShape::Jina] {
            assert_eq!(held(shape), [asked.clone(), kept.clone()], "{shape:?}");
        }
        assert_eq!(held(EmbedShape::Cohere), [Fields::new(), Fields::new()]);
    }

    proptest! {
        // Few letters, so that one prefix is often the other's, none, or the same words cut at another place.
        #[test]
        fn two_routes_of_one_model_share_a_space_only_when_both_prefixes_are_the_same(
            one in ("[q ]{0,2}", "[q ]{0,2}"),
            other in ("[q ]{0,2}", "[q ]{0,2}"),
        ) {
            prop_assert_eq!(space(&one.0, &one.1) == space(&other.0, &other.1), one == other);
        }

        // One letter, so that what differs between two routes is most often only where a name, a value or a role ends.
        #[test]
        fn two_routes_of_one_model_share_a_space_only_when_prefixes_and_body_fields_are_all_the_same(
            one in ("a{0,1}", few_fields(), few_fields()),
            other in ("a{0,1}", few_fields(), few_fields()),
        ) {
            let space_of = |(prefix, question, document): &(String, Fields, Fields)| {
                route(prefix, "", question.clone(), document.clone()).space()
            };
            prop_assert_eq!(space_of(&one) == space_of(&other), one == other);
        }

        #[test]
        fn socket_ownership_holds_iff_matching_set_is_non_empty_and_exclusively_owned_by_group(
            group in 1u32..5,
            target_port in 18_000u16..18_004,
            entries in proptest::collection::vec(
                (1u64..6, prop_oneof![Just(Ipv4Addr::LOCALHOST), Just(Ipv4Addr::new(127, 0, 0, 2))], 18_000u16..18_004, 1u32..5),
                0..8,
            ),
        ) {
            let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, target_port);
            let observed: Vec<ObservedListener> = entries
                .into_iter()
                .map(|(socket_id, ip, port, pgid)| ObservedListener {
                    socket_id,
                    addr: SocketAddrV4::new(ip, port),
                    pgid,
                })
                .collect();
            let matching = matching_listener_ids(at, &observed);
            let expected = !matching.is_empty()
                && matching.iter().all(|&id| {
                    let holders: Vec<u32> = observed
                        .iter()
                        .filter(|entry| entry.socket_id == id)
                        .map(|entry| entry.pgid)
                        .collect();
                    !holders.is_empty() && holders.iter().all(|&pgid| pgid == group)
                });
            prop_assert_eq!(all_sockets_held_by(group, &matching, &observed), expected);
        }
    }

    #[test]
    fn parse_host_distinguishes_loopback_remote_and_refuses_plaintext_scheme() {
        let local = parse_host("127.0.0.1:8080").expect("loopback");
        assert!(local.is_loopback);
        assert_eq!(local.server_name, "127.0.0.1");
        assert_eq!(local.explicit_port, Some(8080));

        let localhost = parse_host("localhost:8080").expect("localhost");
        assert!(localhost.is_loopback);

        let v6_local = parse_host("[::1]:8080").expect("v6 loopback");
        assert!(v6_local.is_loopback);

        let remote_dns = parse_host("Embed.Example.Test").expect("remote dns");
        assert!(!remote_dns.is_loopback);
        assert_eq!(remote_dns.server_name, "embed.example.test");
        assert_eq!(remote_dns.explicit_port, None);

        let remote_dns_port = parse_host("embed.example.test:8443").expect("remote dns:port");
        assert!(!remote_dns_port.is_loopback);
        assert_eq!(remote_dns_port.server_name, "embed.example.test");
        assert_eq!(remote_dns_port.explicit_port, Some(8443));

        let remote_ip = parse_host("10.0.0.5:8443").expect("remote ip:port");
        assert!(!remote_ip.is_loopback);
        assert_eq!(remote_ip.server_name, "10.0.0.5");
        assert_eq!(remote_ip.explicit_port, Some(8443));

        let remote_v6 = parse_host("[2001:db8::1]:8443").expect("remote v6:port");
        assert!(!remote_v6.is_loopback);
        assert_eq!(remote_v6.server_name, "2001:db8::1");
        assert_eq!(remote_v6.explicit_port, Some(8443));

        for bad in [
            "",
            "http://embed.example.test:8080",
            "https://embed.example.test",
            "user@embed.example.test",
            "embed.example.test/v1",
            "embed.example.test:0",
            "0.0.0.0:8443",
            "[::]:8443",
            "2001:db8::1",
        ] {
            assert!(parse_host(bad).is_err(), "must reject {bad:?}");
        }
    }

    #[test]
    fn route_of_refuses_plaintext_leads_to_and_computes_canonical_remote_target() {
        use core_gate::open::{OpenArgs, Start, StoreAt};
        use core_gate::types::Times;
        use core_rows::scope::Moment;
        use core_secret::Keystore;
        use pack_model_routing::forms::{CacheWindows, PaidBy};

        let gate = OpenArgs::new(
            StoreAt::InMemory,
            Keystore::in_memory(),
            Times {
                recording: Moment(1),
                authority: Moment(1),
            },
        )
        .start(Start::OwnersKey)
        .first_person("Owner")
        .open()
        .expect("open gate");

        let provider = Provider {
            name: "remote".into(),
            filler: Wire::Embed.pack(),
            locality: Locality::OwnServer,
            host: Some("embed.example.test:8443".into()),
            base_path: "/v1/".into(),
            login: None,
            codecs: BTreeMap::from([(CallKind::Embed, "openai.embed".into())]),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: true,
            max_output_tokens: 0,
        };
        let offer = OfferRow {
            name: "remote-one".into(),
            model: "fam/m".into(),
            provider: "remote".into(),
            wire_model: "m".into(),
            kinds: vec![CallKind::Embed],
            paid: PaidBy::Free,
            outside_agent: false,
            question_prefix: String::new(),
            document_prefix: String::new(),
            question_fields: BTreeMap::new(),
            document_fields: BTreeMap::new(),
        };

        // Plaintext leads_to off loopback is refused even with leaves_in_the_clear_beyond_this_machine.
        let mut plaintext_net = Network::reaching_nothing();
        plaintext_net.leads_to.insert(
            "embed.example.test".into(),
            Reached {
                address: Address::Fixed("127.0.0.1:9999".parse().unwrap()),
                look_up: None,
                over_tls: false,
                leaves_in_the_clear_beyond_this_machine: true,
            },
        );
        let err = route_of(
            &gate,
            &offer,
            Some(&provider),
            &Programs::new(),
            &plaintext_net,
            false,
        )
        .err()
        .expect("plaintext off loopback must fail");
        assert!(err.contains("TLS"), "{err}");

        // local_only stops remote embedder.
        assert!(
            route_of(
                &gate,
                &offer,
                Some(&provider),
                &Programs::new(),
                &Network::reaching_nothing(),
                true,
            )
            .is_err()
        );

        // Valid remote HTTPS route resolves with zero local programs and matches remote_target().
        let (resolved, placed) = route_of(
            &gate,
            &offer,
            Some(&provider),
            &Programs::new(),
            &Network::reaching_nothing(),
            false,
        )
        .expect("valid remote HTTPS route");
        assert!(placed.is_none());
        let expected_target = remote_target(&provider, "openai.embed").expect("remote_target");
        assert_eq!(
            resolved.channel_kind(),
            ChannelKind::External(expected_target)
        );
    }

    fn darwin_tcp_socket_fdinfo(
        addr: SocketAddrV4,
        state: libc::c_int,
        soi_so: u64,
        gencnt: u64,
    ) -> darwin_proc_info::SocketFdInfo {
        #[allow(unsafe_code)]
        // SAFETY: `SocketFdInfo` is a `#[repr(C)]` plain-data struct; all-zero bytes is valid.
        let mut info: darwin_proc_info::SocketFdInfo = unsafe { std::mem::zeroed() };
        info.psi.soi_so = soi_so;
        info.psi.soi_family = darwin_proc_info::DARWIN_AF_INET;
        info.psi.soi_type = darwin_proc_info::DARWIN_SOCK_STREAM;
        info.psi.soi_kind = darwin_proc_info::SOCKINFO_TCP;
        #[allow(unsafe_code)]
        // SAFETY: `info` is zero-initialized and `pri_tcp` is selected by `SOCKINFO_TCP`.
        let mut tcp = unsafe { info.psi.soi_proto.pri_tcp };
        tcp.tcpsi_state = state;
        tcp.tcpsi_ini.insi_vflag = darwin_proc_info::INI_IPV4;
        tcp.tcpsi_ini.insi_lport = libc::c_int::from(addr.port().to_be());
        tcp.tcpsi_ini.insi_gencnt = gencnt;
        tcp.tcpsi_ini.insi_laddr = darwin_proc_info::InSockinfoAddr {
            ina_46: darwin_proc_info::In4In6Addr {
                i46a_pad32: [0; 3],
                i46a_addr4: u32::from_ne_bytes(addr.ip().octets()),
            },
        };
        info.psi.soi_proto = darwin_proc_info::SocketProto { pri_tcp: tcp };
        info
    }

    #[test]
    fn embedder_socket_ownership_accepts_group_listener_and_rejects_foreign_or_mixed_listeners() {
        let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 18_443);
        let other_ip = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 2), 18_443);
        let other_port = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 18_444);
        let group = 42_000u32;
        let foreign_group = group + 1;

        let own_info =
            darwin_tcp_socket_fdinfo(at, darwin_proc_info::TSI_S_LISTEN, 0xfeed_0001, 101);
        let (own_id, decoded_addr) =
            darwin_proc_info::listening_ipv4_tcp(&own_info, 1001, 7).expect("listening IPv4 TCP");
        assert_eq!(decoded_addr, at);
        assert_ne!(own_id, 0);

        // Non-listening sockets must be ignored by the Darwin socket decoder.
        let established_info = darwin_tcp_socket_fdinfo(at, 4, 0xfeed_0002, 102);
        assert!(darwin_proc_info::listening_ipv4_tcp(&established_info, 1001, 8).is_none());

        let foreign_info =
            darwin_tcp_socket_fdinfo(at, darwin_proc_info::TSI_S_LISTEN, 0xfeed_0003, 103);
        let (foreign_id, _) =
            darwin_proc_info::listening_ipv4_tcp(&foreign_info, 2002, 4).expect("foreign listener");
        assert_ne!(foreign_id, own_id);

        // Single listener at `at` owned by `group`, alongside unrelated listeners on another IP or port.
        let own_observed = vec![
            ObservedListener {
                socket_id: own_id,
                addr: at,
                pgid: group,
            },
            ObservedListener {
                socket_id: 9_001,
                addr: other_ip,
                pgid: foreign_group,
            },
            ObservedListener {
                socket_id: 9_002,
                addr: other_port,
                pgid: foreign_group,
            },
        ];
        let own_matching = matching_listener_ids(at, &own_observed);
        assert_eq!(own_matching, BTreeSet::from([own_id]));
        assert!(all_sockets_held_by(group, &own_matching, &own_observed));

        // Unrelated process group listening at `at` is rejected.
        let foreign_observed = vec![ObservedListener {
            socket_id: foreign_id,
            addr: at,
            pgid: foreign_group,
        }];
        let foreign_matching = matching_listener_ids(at, &foreign_observed);
        assert_eq!(foreign_matching, BTreeSet::from([foreign_id]));
        assert!(!all_sockets_held_by(
            group,
            &foreign_matching,
            &foreign_observed
        ));

        // SO_REUSEPORT hijack (one listener in `group`, one in `group + 1`) is rejected.
        let mixed_observed = vec![
            ObservedListener {
                socket_id: own_id,
                addr: at,
                pgid: group,
            },
            ObservedListener {
                socket_id: foreign_id,
                addr: at,
                pgid: foreign_group,
            },
        ];
        let mixed_matching = matching_listener_ids(at, &mixed_observed);
        assert_eq!(mixed_matching, BTreeSet::from([own_id, foreign_id]));
        assert!(!all_sockets_held_by(
            group,
            &mixed_matching,
            &mixed_observed
        ));

        // Shared descriptor held by both `group` and a foreign process group is also rejected.
        let shared_fd_observed = vec![
            ObservedListener {
                socket_id: own_id,
                addr: at,
                pgid: group,
            },
            ObservedListener {
                socket_id: own_id,
                addr: at,
                pgid: foreign_group,
            },
        ];
        assert!(!all_sockets_held_by(
            group,
            &BTreeSet::from([own_id]),
            &shared_fd_observed
        ));

        // Empty socket set and vanished sockets fail closed.
        assert!(!all_sockets_held_by(group, &BTreeSet::new(), &own_observed));
        assert!(!all_sockets_held_by(group, &BTreeSet::new(), &[]));
        assert!(!all_sockets_held_by(group, &own_matching, &[]));
        assert!(!held_by(group, &BTreeSet::new()));
    }

    #[test]
    fn embedder_socket_ownership_detects_listener_swap_on_same_loopback_port() {
        let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 19_443);

        let first_info =
            darwin_tcp_socket_fdinfo(at, darwin_proc_info::TSI_S_LISTEN, 0xaaaa_1111, 500);
        let (first_id, first_addr) =
            darwin_proc_info::listening_ipv4_tcp(&first_info, 2001, 5).expect("initial listener");
        assert_eq!(first_addr, at);
        let previous_sockets = matching_listener_ids(
            at,
            &[ObservedListener {
                socket_id: first_id,
                addr: first_addr,
                pgid: 2001,
            }],
        );
        assert!(!previous_sockets.is_empty());

        // Replacement listener on the exact same loopback port with a new socket/PID produces a
        // distinct set so `sent()`'s `process.sockets != listening` check refuses to send.
        let second_info =
            darwin_tcp_socket_fdinfo(at, darwin_proc_info::TSI_S_LISTEN, 0xbbbb_2222, 501);
        let (second_id, second_addr) = darwin_proc_info::listening_ipv4_tcp(&second_info, 2002, 5)
            .expect("replacement listener");
        assert_eq!(second_addr, at);
        let next_sockets = matching_listener_ids(
            at,
            &[ObservedListener {
                socket_id: second_id,
                addr: second_addr,
                pgid: 2002,
            }],
        );
        assert!(!next_sockets.is_empty());
        assert_ne!(previous_sockets, next_sockets);

        // Even if the kernel reuses the same socket slab slot (`soi_so`), a new `inpcb` generation
        // count still produces a distinct identity.
        let slab_reused_info =
            darwin_tcp_socket_fdinfo(at, darwin_proc_info::TSI_S_LISTEN, 0xaaaa_1111, 502);
        let (slab_reused_id, _) = darwin_proc_info::listening_ipv4_tcp(&slab_reused_info, 2003, 5)
            .expect("slab-reused listener");
        assert_ne!(first_id, slab_reused_id);

        // Fallback `(pid, fd)` identity when kernel handles are zero is still distinct and non-zero.
        let fallback_a = darwin_socket_id(0, 0, 2001, 5);
        let fallback_b = darwin_socket_id(0, 0, 2002, 5);
        assert_ne!(fallback_a, 0);
        assert_ne!(fallback_b, 0);
        assert_ne!(fallback_a, fallback_b);

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            let first = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
                .expect("bind ephemeral loopback listener");
            let SocketAddr::V4(live_at) = first.local_addr().expect("listener local_addr") else {
                panic!("expected IPv4 loopback address");
            };
            #[allow(unsafe_code)]
            // SAFETY: `getpgrp()` takes no arguments and returns the calling process group ID.
            let own_group = u32::try_from(unsafe { libc::getpgrp() }).expect("non-negative pgid");
            let wrong_group = if own_group == u32::MAX {
                own_group - 1
            } else {
                own_group + 1
            };

            let first_live = listening_at(live_at);
            assert!(
                !first_live.is_empty(),
                "live listener at {live_at} must be visible"
            );
            assert!(held_by(own_group, &first_live));
            assert!(!held_by(wrong_group, &first_live));
            assert!(!held_by(own_group, &BTreeSet::new()));

            drop(first);
            assert!(
                !held_by(own_group, &first_live),
                "dropped listener must no longer be held"
            );
            if let Ok(second) = TcpListener::bind(live_at) {
                let second_live = listening_at(live_at);
                assert!(!second_live.is_empty());
                assert_ne!(
                    first_live, second_live,
                    "rebound listener on same loopback port must produce a distinct socket set"
                );
                assert!(held_by(own_group, &second_live));
                assert!(!held_by(wrong_group, &second_live));
                drop(second);
            } else {
                assert_ne!(listening_at(live_at), first_live);
            }
        }
    }
}
