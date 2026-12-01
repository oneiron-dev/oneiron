//! One page through the ladder of renderers. PORTED FROM old `crates/oneiron-web-fetch/src/web_fetch.rs`
//! (`fetch_page`), `web_fetch/ladder.rs` and `web_fetch/rungs.rs` (`NativeReadabilityRenderer::get`, `read_page`).
//!
//! Kept: the renderers are tried one after another in the order of `web.render.order`, never two at once; the next
//! runs only on a typed failure, a renderer that is not installed, or text under `web.fetch.min_text_bytes`; the
//! first success stops; a failure that ends the ladder (the floor, another site, an unsafe hop) stops it with its
//! word. The plain read follows each redirect itself, one request through `web.exit.page` a hop.

use crate::address::{HopRules, HopRefused, is_followed_redirect, origin, parse_web_address, redact, validated};
use crate::forms::{Page, RenderAnswer, RenderFailure, RenderRequest, Rendered};
use crate::render::{Unread, decode, extract, within_ceiling};
use crate::{RENDERER_PLAIN, ports, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{CoreCalls, FarAnswer, PortAnswer, PortCall, RequestFrame};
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

/// One renderer's failure: what it was, the word it ends in, and a line that names no login.
struct Failed {
    failure: RenderFailure,
    word: Name,
    detail: String,
}

impl Failed {
    fn ends_ladder(&self) -> bool {
        matches!(self.failure, RenderFailure::DestinationRefused | RenderFailure::OtherSite)
    }
    fn refusal(&self) -> Refusal {
        Refusal::new(self.word.clone(), self.detail.clone())
    }
}

fn failed(failure: RenderFailure, word: Name, detail: impl Into<String>) -> Failed {
    Failed { failure, word, detail: detail.into() }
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
        Failed { failure, word: refused.word(), detail }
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
pub fn read_page(core: &dyn CoreCalls, rules: &Rules, address: &str, walking: bool, pinned_origin: Option<&str>) -> Result<ReadPage, Refusal> {
    let target = parse_web_address(address).map_err(|(word, detail)| Refusal::new(word, detail))?;
    let hop_rules = HopRules { floor: &rules.floor, pinned_origin, hops: rules.hops };
    // The floor and the pin are judged before any renderer is asked.
    hop_rules.admit(&target).map_err(|refused| Failed::from(refused).refusal())?;
    let mut trace = Vec::new();
    for entry in &rules.order {
        if walking && entry == "outside" {
            continue;
        }
        let tried = if entry == RENDERER_PLAIN.as_str() { plain_read(core, rules, &hop_rules, &target) } else { filled_read(core, rules, entry, &target, walking, pinned_origin) };
        match tried {
            // The old minimum is of the trimmed text.
            Some(Ok(page)) if page.text.trim().len() >= rules.min_text_bytes => {
                let renderer = Name::parse(entry).unwrap_or(RENDERER_PLAIN);
                return Ok(ReadPage { page, renderer });
            }
            Some(Ok(page)) => trace.push(format!("{entry}: {} bytes of text, under web.fetch.min_text_bytes", page.text.len())),
            Some(Err(failure)) if failure.ends_ladder() => return Err(failure.refusal()),
            Some(Err(failure)) => trace.push(format!("{entry}: {}", failure.detail)),
            None => trace.push(format!("{entry}: not installed")),
        }
    }
    Err(Refusal::new(words::NO_RENDERER_SUCCEEDED, format!("no renderer read {}: {}", redact(target.as_str()), trace.join("; "))))
}

/// The request of one hop: a GET, the host (with its port when it is not the scheme's own), path and query; no
/// login, no header that could carry one.
pub fn hop_request(target: &Url) -> RequestFrame {
    let host = match (target.host_str(), target.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_string(),
        (None, _) => String::new(),
    };
    let query = target.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    RequestFrame { host, method: "GET".into(), path: target.path().into(), query, ..RequestFrame::default() }
}

/// The plain read: one request a hop through `web.exit.page`; each redirect checked here before it leaves.
fn plain_read(core: &dyn CoreCalls, rules: &Rules, hop_rules: &HopRules<'_>, first: &Url) -> Option<Result<Rendered, Failed>> {
    let mut target = first.clone();
    let mut chain = BTreeSet::from([target.to_string()]);
    Some(loop {
        let sent = core.call_port(&PortCall::new(ports::EXIT, ports::EXIT_PAGE), &hop_request(&target).encode(), None);
        let far = match sent {
            PortAnswer::Answered(bytes) => match FarAnswer::read(&bytes) {
                Some(far) => far,
                None => break Err(failed(RenderFailure::InvalidResponse, words::ANSWER_UNREADABLE, "the host's answer does not read as a far answer")),
            },
            PortAnswer::Refused(refusal) => break Err(failed(RenderFailure::Transport, refusal.word.clone(), refusal.to_string())),
            _ => break Err(failed(RenderFailure::Transport, words::STATUS_REFUSED, "the host's transport gave no answer inside the act")),
        };
        if is_followed_redirect(far.status) {
            // The far answer carries no header, so a redirect's `Location` is not at hand: the old rule for a
            // redirect with no `Location` holds (not followed). Need WEB-N1.
            match hop_rules.next_hop(&target, None, &mut chain) {
                Ok(next) => {
                    target = next;
                    continue;
                }
                Err(refused) => break Err(refused.into()),
            }
        }
        break read_answer(&far, rules, &target);
    })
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
    // The far answer carries no `Content-Type` (need WEB-N1): UTF-8 is read, and bytes that are not are no page.
    let html = decode(&far.body, None)?;
    Ok(extract(&html, target)?)
}

/// A renderer of another pack, named by its entry of `web.render.order`. `None`: no such pack fills the port here.
fn filled_read(core: &dyn CoreCalls, rules: &Rules, entry: &str, target: &Url, walking: bool, pinned_origin: Option<&str>) -> Option<Result<Rendered, Failed>> {
    let pack = Name::parse(entry).ok()?;
    let request = RenderRequest { address: target.to_string(), pinned_origin: pinned_origin.map(str::to_string), max_bytes: rules.max_bytes };
    let bytes = match core.call_port(&PortCall::new(ports::RENDER, ports::RENDER_RENDER).filled_by(pack), &crate::body::encode(&request), None) {
        PortAnswer::Answered(bytes) => bytes,
        // Not installed, off, or no filler: the renderer is missing, and the ladder goes on.
        PortAnswer::Refused(_) | PortAnswer::Held(_) | PortAnswer::DoneNotAtHand(_) | PortAnswer::Journalled(_) => return None,
    };
    Some(match postcard::from_bytes::<RenderAnswer>(&bytes) {
        Ok(RenderAnswer::Rendered(page)) => checked_rendered(page, rules, walking, pinned_origin),
        Ok(RenderAnswer::Failed { failure, word }) => Err(failed(failure, word, format!("{entry} failed"))),
        Err(_) => Err(failed(RenderFailure::InvalidResponse, words::ANSWER_UNREADABLE, format!("{entry}'s answer does not read as a rendered page"))),
    })
}

/// A filler's page, checked as the old ladder checked a rung's: its own address and the address it landed on are
/// web addresses; on a walk's page the landing is witnessed, and inside the pin after the seed; its text is under
/// the ceiling; its links are joined to where it landed, else to its own address.
fn checked_rendered(mut page: Rendered, rules: &Rules, walking: bool, pinned_origin: Option<&str>) -> Result<Rendered, Failed> {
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
    if let (Some(pinned), Some(landed)) = (pinned_origin, &landed)
        && origin(landed) != pinned
    {
        return Err(failed(RenderFailure::OtherSite, words::OTHER_SITE, "a renderer landed outside the walk's origin"));
    }
    if page.text.len() as u64 > rules.max_bytes {
        return Err(Unread::TooLarge(rules.max_bytes).into());
    }
    page.links = crate::address::link_list(&page.links, landed.as_ref().unwrap_or(&address));
    page.final_address = landed.map(|u| u.to_string());
    Ok(page)
}
