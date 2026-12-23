//! One page through the ladder of renderers. PORTED FROM old `crates/oneiron-web-fetch/src/web_fetch.rs`
//! (`fetch_page`), `web_fetch/ladder.rs` and `web_fetch/rungs.rs` (`NativeReadabilityRenderer::get`, `read_page`).
//!
//! Kept: the renderers are tried one after another in the order of `web.render.order`, never two at once; the next
//! runs only on a typed failure, a renderer that is not installed, a page with no text at all, or text under
//! `web.fetch.min_text_bytes` where that is set; the first success stops; a failure that ends the ladder (the floor,
//! another site, an unsafe hop) stops it with its word. With no least text set no page is refused for being short: one
//! with no text at all is the answer when no later renderer gives more.
//! The plain read follows each redirect itself, one request through `web.exit.page` a hop; the Gate and the
//! host judge each by the same floor, on the host it names and on every address that host leads to. A refusal of the
//! host ends the ladder too (old `ladder_end`, FIX 6101): only a transport failure lets the next renderer try. A
//! filler whose act is held is waited on, and one that is done with no answer at hand ends the ladder: neither is a
//! failed renderer.

use crate::address::{HopRules, HopRefused, is_followed_redirect, parse_web_address, redact, validated};
use crate::forms::{Page, RenderAnswer, RenderFailure, RenderRequest, Rendered};
use crate::render::{Unread, decode, extract, within_ceiling};
use crate::{RENDERER_PLAIN, ports, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{Answer, CoreCalls, FarAnswer, HeldAct, PortAnswer, PortCall, RequestFrame};
use std::collections::BTreeSet;
use url::Url;

/// The Settings one page is read under.
pub struct Rules {
    pub floor: Vec<String>,
    pub order: Vec<String>,
    pub max_bytes: u64,
    pub hops: usize,
    pub min_text_bytes: usize,
}

/// A page as the ladder read it, and the renderer that read it.
pub struct ReadPage {
    pub page: Rendered,
    pub renderer: Name,
}

impl ReadPage {
    /// The six fields; the hash is the fingerprint of the text.
    pub fn six_fields(&self, at: Moment) -> Page {
        Page { text: self.page.text.clone(), title: self.page.title.clone(), address: self.page.address.clone(), at, hash: text_hash(&self.page.text), renderer: self.renderer.clone() }
    }
}

/// The hash of a page's text: a fingerprint under `web.text`, in its hexadecimal form.
pub fn text_hash(text: &str) -> String {
    Id::of(purposes::TEXT, &[text.as_bytes()]).to_hex()
}

/// Why a page was not read: a refusal with its word, or a filler's held act the act waits on.
pub enum NotRead {
    Refused(Refusal),
    Waits(HeldAct),
}

impl From<Refusal> for NotRead {
    fn from(refusal: Refusal) -> NotRead {
        NotRead::Refused(refusal)
    }
}

impl NotRead {
    /// The act's answer: it waits on the held act (the body runs again after the yes), or it is refused.
    pub fn answer(self) -> Result<Answer, Refusal> {
        match self {
            NotRead::Waits(held) => Ok(Answer::waiting_on(held)),
            NotRead::Refused(refusal) => Err(refusal),
        }
    }
}

/// The host's words of a read outside that are a transport failure (the request left or tried to and no page came
/// back): the next renderer may try. Every other refusal of the host is of the destination or the request, and ends
/// the ladder.
const TRANSPORT_WORDS: &[&str] = &["gate.send_failed", "gate.read_outcome_unknown"];

/// The host's word for a machine that fills no `web.exit`: the plain read is not installed here, like a renderer.
const NO_EXIT_HERE: &str = "gate.not_available_here";

/// The Gate's and the host's word for a hop the floor holds: the host its address names, or an address that host leads
/// to, which this pack never sees. The floor is this pack's, and so is the word the page ends in.
const IN_THE_FLOOR: &str = "gate.destination_refused";

/// The core's words for "no filler of the port here": the call names none, the pack named fills no such operation,
/// the pack is not installed, switched off or removed (core `call/nested.rs`, `filler_entry`, `route_open_now`).
const NO_FILLER_WORDS: &[&str] = &["gate.port_names_no_filler", "gate.not_a_filler", "pack.route_halted"];

/// One renderer's failure: what it was, the word it ends in, a line that names no login, and whether no next
/// renderer may be asked for the same address.
struct Failed {
    failure: RenderFailure,
    word: Name,
    detail: String,
    ends: bool,
}

impl Failed {
    fn ends_ladder(&self) -> bool {
        self.ends || matches!(self.failure, RenderFailure::DestinationRefused | RenderFailure::OtherSite)
    }
    fn refusal(&self) -> Refusal {
        Refusal::new(self.word.clone(), self.detail.clone())
    }
}

fn failed(failure: RenderFailure, word: Name, detail: impl Into<String>) -> Failed {
    Failed { failure, word, detail: detail.into(), ends: false }
}

/// The ladder ends with the core's own refusal (a host's refusal of the destination, a done act with no answer at
/// hand, an answer of another reach).
fn ended(refusal: Refusal) -> Failed {
    Failed { failure: RenderFailure::DestinationRefused, word: refusal.word.clone(), detail: refusal.to_string(), ends: true }
}

/// One renderer's try: a page, a failure, a held act to wait on, or no such renderer here.
enum Tried {
    Page(Rendered),
    Failed(Failed),
    Waits(HeldAct),
    Missing,
}

impl From<HopRefused> for Failed {
    fn from(refused: HopRefused) -> Failed {
        let failure = match &refused {
            HopRefused::Floor(_) => RenderFailure::DestinationRefused,
            HopRefused::OtherSite(_) => RenderFailure::OtherSite,
            HopRefused::Unsafe(_) => RenderFailure::OtherSite,
            HopRefused::NoLocation | HopRefused::TooMany(_) => RenderFailure::Transport,
        };
        let detail = format!("{refused:?}");
        Failed { failure, word: refused.word(), detail, ends: false }
    }
}

impl From<Unread> for Failed {
    fn from(unread: Unread) -> Failed {
        match unread {
            Unread::TooLarge(max) => failed(RenderFailure::InvalidResponse, words::TOO_LARGE, format!("the page is larger than {max} bytes (web.fetch.max_bytes)")),
            Unread::NotText(why) => failed(RenderFailure::InvalidResponse, words::NOT_TEXT, why),
            Unread::Extraction(why) => failed(RenderFailure::Extraction, words::NOT_TEXT, why),
        }
    }
}

/// One page through the ladder. `walking`: a page of a walk, its seed included (a renderer must witness where it
/// landed, and the entry `outside`, whose redirects run on a far service, is not used); `pinned_origin`: a walk's
/// page after its seed (every hop stays inside it); `None`: a single page or a walk's seed.
pub fn read_page(core: &dyn CoreCalls, rules: &Rules, address: &str, walking: bool, pinned_origin: Option<&str>) -> Result<ReadPage, NotRead> {
    let target = parse_web_address(address).map_err(|(word, detail)| Refusal::new(word, detail))?;
    let hop_rules = HopRules { floor: &rules.floor, pinned_origin, hops: rules.hops };
    // The floor and the pin are judged before any renderer is asked.
    hop_rules.admit(&target).map_err(|refused| Failed::from(refused).refusal())?;
    let mut trace = Vec::new();
    let mut empty = None;
    for entry in &rules.order {
        if walking && entry == "outside" {
            continue;
        }
        let tried = if entry == RENDERER_PLAIN.as_str() { plain_read(core, rules, &hop_rules, &target) } else { filled_read(core, rules, &hop_rules, entry, &target, walking) };
        let renderer = Name::parse(entry).unwrap_or(RENDERER_PLAIN);
        match tried {
            // An empty page is nothing to stop at while a later renderer may draw it.
            Tried::Page(page) if rules.min_text_bytes == 0 && page.text.trim().is_empty() => {
                trace.push(format!("{entry}: no text"));
                empty.get_or_insert(ReadPage { page, renderer });
            }
            // The old minimum is of the trimmed text.
            Tried::Page(page) if page.text.trim().len() >= rules.min_text_bytes => {
                return Ok(ReadPage { page, renderer });
            }
            Tried::Page(page) => trace.push(format!("{entry}: {} bytes of text, under web.fetch.min_text_bytes", page.text.len())),
            Tried::Failed(failure) if failure.ends_ladder() => return Err(failure.refusal().into()),
            Tried::Failed(failure) => trace.push(format!("{entry}: {}", failure.detail)),
            Tried::Waits(held) => return Err(NotRead::Waits(held)),
            Tried::Missing => trace.push(format!("{entry}: not installed")),
        }
    }
    empty.ok_or_else(|| {
        Refusal::new(
            words::NO_RENDERER_SUCCEEDED,
            format!(
                "no renderer read {}: {}",
                redact(target.as_str()),
                trace.join("; ")
            ),
        )
        .into()
    })
}

/// The request of one hop: a GET, the host (with its port when it is not the scheme's own), path and query; no
/// login, no header that could carry one.
pub fn hop_request(target: &Url) -> RequestFrame {
    let host = match (target.host_str(), target.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_string(),
        (None, _) => String::new(),
    };
    // Use pairs only when the host's key=value encoding reproduces the exact query. Otherwise
    // keep it on the request path, where the Gate still checks it for a kept login. In particular
    // a flag and an empty value are different, and neither escapes nor '+' should be rewritten.
    let unreserved = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
    };
    let pair = |field: &str| {
        let (key, value) = field.split_once('=')?;
        (unreserved(key) && unreserved(value)).then(|| (key.to_owned(), value.to_owned()))
    };
    let mut path = target.path().to_owned();
    let query = match target.query() {
        None => Vec::new(),
        Some(raw) => raw
            .split('&')
            .map(pair)
            .collect::<Option<Vec<_>>>()
            .unwrap_or_else(|| {
                path.push('?');
                path.push_str(raw);
                Vec::new()
            }),
    };
    RequestFrame {
        host,
        method: "GET".into(),
        path,
        query,
        ..RequestFrame::default()
    }
}

/// The call of one hop: over TLS, and in the clear for an address that says `http` alone.
fn hop_call(target: &Url) -> PortCall {
    let call = PortCall::new(ports::EXIT, ports::EXIT_PAGE);
    if target.scheme() == "http" { call.in_the_clear() } else { call }
}

/// The plain read: one request a hop through `web.exit.page`; each redirect checked here before it leaves.
fn plain_read(core: &dyn CoreCalls, rules: &Rules, hop_rules: &HopRules<'_>, first: &Url) -> Tried {
    let mut target = first.clone();
    let mut chain = BTreeSet::from([target.to_string()]);
    let read = loop {
        let sent = core.call_port(&hop_call(&target), &hop_request(&target).encode(), None);
        let far = match sent {
            PortAnswer::Answered(bytes) => match FarAnswer::read(&bytes) {
                Some(far) => far,
                None => break Err(failed(RenderFailure::InvalidResponse, words::ANSWER_UNREADABLE, "the host's answer does not read as a far answer")),
            },
            // No exit on this machine: no request was made and no destination judged; the plain read is missing.
            PortAnswer::Refused(refusal) if refusal.word.as_str() == NO_EXIT_HERE => return Tried::Missing,
            PortAnswer::Refused(refusal) if refusal.word.as_str() == IN_THE_FLOOR => break Err(HopRefused::Floor(redact(target.as_str())).into()),
            // A transport failure lets the next renderer try; any other refusal of the host ends the ladder.
            PortAnswer::Refused(refusal) if TRANSPORT_WORDS.contains(&refusal.word.as_str()) => break Err(failed(RenderFailure::Transport, refusal.word.clone(), refusal.to_string())),
            PortAnswer::Refused(refusal) => break Err(ended(refusal)),
            other => break Err(ended(other.answered().err().unwrap_or_else(|| Refusal::new(words::ANSWER_UNREADABLE, "the host's answer")))),
        };
        if is_followed_redirect(far.status) {
            // Each hop is a request of its own, judged again here before it leaves (old `next_hop`, FIX 4734).
            match hop_rules.next_hop(&target, header(&far, "location").map(str::as_bytes), &mut chain) {
                Ok(next) => {
                    target = next;
                    continue;
                }
                Err(refused) => break Err(refused.into()),
            }
        }
        break read_answer(&far, rules, &target);
    };
    match read {
        Ok(page) => Tried::Page(page),
        Err(failure) => Tried::Failed(failure),
    }
}

/// A header of a far answer by its name, whatever its case.
fn header<'a>(far: &'a FarAnswer, name: &str) -> Option<&'a str> {
    far.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

/// The page a far answer that is no followed redirect carries: refused unless 2xx, then its bytes under the
/// ceiling, decoded and extracted.
fn read_answer(far: &FarAnswer, rules: &Rules, target: &Url) -> Result<Rendered, Failed> {
    match far.status {
        200..=299 => {}
        404 => return Err(failed(RenderFailure::Transport, words::NOT_FOUND, format!("{} answered 404", redact(target.as_str())))),
        429 => return Err(failed(RenderFailure::Transport, words::RATE_LIMITED, format!("{} answered 429", redact(target.as_str())))),
        status => return Err(failed(RenderFailure::Transport, words::STATUS_REFUSED, format!("{} answered {status}", redact(target.as_str())))),
    }
    within_ceiling(&far.body, rules.max_bytes)?;
    let html = decode(&far.body, header(far, "content-type"))?;
    Ok(extract(&html, target)?)
}

/// A renderer of another pack, named by its entry of `web.render.order`. `None`: no such pack fills the port here.
fn filled_read(core: &dyn CoreCalls, rules: &Rules, hop_rules: &HopRules<'_>, entry: &str, target: &Url, walking: bool) -> Tried {
    let Ok(pack) = Name::parse(entry) else { return Tried::Missing };
    let request = RenderRequest { address: target.to_string(), pinned_origin: hop_rules.pinned_origin.map(str::to_string), max_bytes: rules.max_bytes };
    let bytes = match core.call_port(&PortCall::new(ports::RENDER, ports::RENDER_RENDER).filled_by(pack), &crate::body::encode(&request), None) {
        PortAnswer::Answered(bytes) => bytes,
        // Only the core's words for no filler here (none named, not a filler, a pack not installed, switched off or
        // removed) let the ladder go on; a refusal the filler's body answered ends it with that word, as the old
        // ladder ended on a hosted refusal from any rung (old `ladder.rs`, `ladder_end`, FIX 6101, FIX 7657).
        PortAnswer::Refused(refusal) if NO_FILLER_WORDS.contains(&refusal.word.as_str()) => return Tried::Missing,
        PortAnswer::Refused(refusal) => return Tried::Failed(ended(refusal)),
        // The filler's act waits on an ask: the act waits on it, and no next renderer is handed the address.
        PortAnswer::Held(held) => return Tried::Waits(held),
        // Done once with no answer at hand, or an answer of another reach: never "try the next".
        other => return Tried::Failed(ended(other.answered().err().unwrap_or_else(|| Refusal::new(words::ANSWER_UNREADABLE, "the filler's answer")))),
    };
    let read = match postcard::from_bytes::<RenderAnswer>(&bytes) {
        Ok(RenderAnswer::Rendered(page)) => checked_rendered(page, rules, hop_rules, walking),
        Ok(RenderAnswer::Failed { failure, word }) => Err(failed(failure, word, format!("{entry} failed"))),
        Err(_) => Err(failed(RenderFailure::InvalidResponse, words::ANSWER_UNREADABLE, format!("{entry}'s answer does not read as a rendered page"))),
    };
    match read {
        Ok(page) => Tried::Page(page),
        Err(failure) => Tried::Failed(failure),
    }
}

/// A filler's page, checked as the old ladder checked a rung's: its own address and the address it landed on are
/// web addresses; on a walk's page the landing is witnessed, and inside the pin after the seed; its text is under
/// the ceiling; its links are joined to where it landed, else to its own address. Its landing is judged by the same
/// hop rules as a plain read's (the floor, the pin).
fn checked_rendered(mut page: Rendered, rules: &Rules, hop_rules: &HopRules<'_>, walking: bool) -> Result<Rendered, Failed> {
    let address = validated(&page.address).ok_or_else(|| failed(RenderFailure::InvalidResponse, words::NOT_A_WEB_ADDRESS, "a renderer named an own address that is no web address"))?;
    page.address = address.to_string();
    let landed = match page.final_address.as_deref().map(validated) {
        Some(None) => return Err(failed(RenderFailure::InvalidResponse, words::NOT_A_WEB_ADDRESS, "a renderer named a landing that is no web address")),
        Some(Some(landed)) => Some(landed),
        None => None,
    };
    if walking && landed.is_none() {
        return Err(failed(RenderFailure::InvalidResponse, words::ANSWER_UNREADABLE, "a renderer did not witness where it landed"));
    }
    if let Some(landed) = &landed {
        hop_rules.admit(landed)?;
    }
    if page.text.len() as u64 > rules.max_bytes {
        return Err(Unread::TooLarge(rules.max_bytes).into());
    }
    page.links = crate::address::link_list(&page.links, landed.as_ref().unwrap_or(&address));
    page.final_address = landed.map(|u| u.to_string());
    Ok(page)
}
