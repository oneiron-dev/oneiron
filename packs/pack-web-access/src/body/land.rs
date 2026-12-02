//! Keeping pages: `web.keep` (one page) and `web.crawl` (a walk of one site). PORTED FROM old
//! `crates/oneiron/src/memory/web_fetch.rs` (the same text is the same version and a second keep writes nothing and
//! resets no review; the source is imported; no summary lands in place of the page) and old
//! `crates/oneiron-web-fetch/src/web_fetch.rs` with `web_fetch/ladder.rs` (`crawl`, `CrawlWalk`: the walk).

use super::WebBody;
use super::ladder::{NotRead, ReadPage, Rules, read_page};
use crate::address::{origin, parse_web_address};
use crate::forms::{Kept, PageFailed, Walked};
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, WriteContext, Writer, WriterClass, read_entity};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, CoreCalls};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The Entity of the page one writer asked for at this place: its origin is the fingerprint of the writer, the place
/// and the address asked (who named the thing and by what), never the text. Old `memory/web_fetch.rs` `web_id`: a
/// writer's page is its own, so no writer overwrites another's or takes over their review.
fn page_origin(cx: &ActContext, asked: &str) -> Vec<u8> {
    let place = postcard::to_allocvec(&cx.place).expect("a place is plain data");
    Id::of(purposes::PAGE, &[cx.actor.id.to_stored().as_slice(), &place, asked.as_bytes()]).to_stored().to_vec()
}

/// One read page landed: nothing when the kept version holds the same text; else a new version of its Entity.
fn land(body: &WebBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: &str, read: &ReadPage) -> Result<(Kept, Batch), Refusal> {
    let origin = page_origin(cx, asked);
    let id = EntityId::of(&[kinds::PAGE.as_str().as_bytes(), &origin]);
    let six = read.six_fields(cx.at);
    // The same text is the same version: nothing is written, and no review is reset.
    let kept_hash = read_entity(view, &id).filter(|(row, _)| row.place.is_inside(&cx.place)).and_then(|(_, entity)| entity.fields.get("hash").cloned());
    if kept_hash.as_deref() == Some(six.hash.as_str()) {
        return Ok((Kept { page: id.0, hash: six.hash, word: words::SAME_VERSION }, Batch::new()));
    }
    let fields = BTreeMap::from([
        ("asked".to_string(), asked.to_string()),
        ("address".to_string(), six.address.clone()),
        ("title".to_string(), six.title.clone()),
        ("at".to_string(), six.at.0.to_string()),
        ("hash".to_string(), six.hash.clone()),
        ("renderer".to_string(), six.renderer.as_str().to_string()),
    ]);
    let label = if six.title.is_empty() { six.address.clone() } else { six.title.clone() };
    let new = NewEntity { origin, place: cx.place, label, fields, level: level::PRIVATE, document: Some(six.text), source: Source::Imported, written_from: Vec::new() };
    let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Outside }, at: cx.at };
    let kind = body.0.kinds.iter().find(|k| k.name == kinds::PAGE).expect("the pack declares its page");
    let (EntityId(page), batch) = core.memory().put_entity(view, kind, &writer, new)?;
    Ok((Kept { page, hash: six.hash, word: words::KEPT }, batch))
}

/// `web.keep`: one page fetched and landed at the call's place.
pub fn keep(body: &WebBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, rules: &Rules, address: &str) -> Result<(Kept, Batch), NotRead> {
    let asked = parse_web_address(address).map_err(|(word, detail)| Refusal::new(word, detail))?.to_string();
    let read = read_page(core, rules, &asked, false, None)?;
    Ok(land(body, cx, view, core, &asked, &read)?)
}

/// The most pages one walk may try: a ceiling in code, set high, on a count the caller chooses (the chief's word of
/// 2 Dec on bounds); a walk that asks for more is refused and the refusal names it. The old walk had none past
/// "not zero".
pub const MAX_WALK_TRIES: u32 = 10_000;

/// Memory's word for a row that was erased and is never made again (core `core-memory`, `body_moves.rs`): a word
/// "a body can tell from every other refusal and pass over".
const ROW_ERASED: &str = "memory.row_erased";

/// `web.crawl`: a breadth-first walk under the caller's number of tries. A try is counted per page attempted, not
/// per success; an address already reached is skipped and costs no try. The seed is read with no pin; its landing
/// pins the walk (scheme, host and port) unless the walk may leave it. A failed seed ends the walk with its word; a
/// later page's failure is listed and the walk goes on. A page whose renderer's act is held makes the walk wait on
/// it. Every page read lands in this one commit. Beside the queue a set of the queued addresses (old `CrawlWalk`
/// `queued`); a page that lands on a final address already landed is not landed twice (old `completed_finals`).
#[allow(clippy::too_many_arguments)]
pub fn walk(body: &WebBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, rules: &Rules, seed: &str, tries: u32, other_sites: bool) -> Result<(Walked, Batch), NotRead> {
    // The old `CrawlPageBudget::new`: a walk of no try is refused; there is no default number of tries.
    if tries == 0 {
        return Err(Refusal::new(words::INPUT_UNREADABLE, "a walk names at least one try").into());
    }
    let seed = parse_web_address(seed).map_err(|(word, detail)| Refusal::new(word, detail))?.to_string();
    if tries > MAX_WALK_TRIES {
        return Err(Refusal::new(words::INPUT_UNREADABLE, format!("a walk tries at most {MAX_WALK_TRIES} pages (MAX_WALK_TRIES); {tries} were asked")).into());
    }
    let mut queued = BTreeSet::from([seed.clone()]);
    let mut frontier = VecDeque::from([seed]);
    let (mut visited, mut completed) = (BTreeSet::new(), BTreeSet::new());
    let mut left = tries;
    let mut pinned: Option<String> = None;
    let (mut landed, mut failed, mut batch) = (Vec::new(), Vec::new(), Batch::new());
    let mut first = true;
    while let Some(current) = frontier.pop_front() {
        queued.remove(&current);
        if visited.contains(&current) {
            continue;
        }
        if left == 0 {
            queued.insert(current.clone());
            frontier.push_front(current);
            break;
        }
        left -= 1;
        visited.insert(current.clone());
        match read_page(core, rules, &current, true, pinned.as_deref()) {
            Ok(read) => {
                // Where the page is reached: where the renderer landed, else its own address (the old traversal identity).
                let landing = read.page.final_address.clone().unwrap_or_else(|| read.page.address.clone());
                if first && !other_sites {
                    pinned = parse_web_address(&landing).ok().map(|u| origin(&u));
                }
                visited.insert(landing.clone());
                // A later alias that landed on a page this walk already landed: the try is spent, the copy is no page.
                if !completed.insert(landing) {
                    first = false;
                    continue;
                }
                for link in &read.page.links {
                    let inside = other_sites || parse_web_address(link).ok().map(|u| origin(&u)) == pinned;
                    if inside && !visited.contains(link) && queued.insert(link.clone()) {
                        frontier.push_back(link.clone());
                    }
                }
                match land(body, cx, view, core, &current, &read) {
                    Ok((kept, more)) => {
                        landed.push(kept);
                        batch = batch.and(more);
                    }
                    // Memory's word for a page the Owner erased: passed over, named as failed, and the walk goes on.
                    Err(refusal) if refusal.word.as_str() == ROW_ERASED => failed.push(PageFailed { address: crate::address::redact(&current), word: refusal.word }),
                    Err(refusal) => return Err(refusal.into()),
                }
            }
            Err(NotRead::Waits(held)) => return Err(NotRead::Waits(held)),
            Err(NotRead::Refused(refusal)) if first => return Err(refusal.into()),
            Err(NotRead::Refused(refusal)) => failed.push(PageFailed { address: crate::address::redact(&current), word: refusal.word.clone() }),
        }
        first = false;
    }
    let not_tried = frontier.iter().filter(|a| !visited.contains(*a)).count() as u32;
    Ok((Walked { landed, failed, not_tried }, batch))
}
