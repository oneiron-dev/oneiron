//! The compiled body: the entry that hears (`lookup`), the verbs a person or a sender calls (`verbs`), and the
//! helpers they share.

mod bind_name;
mod lookup;
mod verbs;

use crate::forms::{Binding, Link, LinkState, MentionAt, link_key};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use std::collections::BTreeMap;
use crate::rungs::RoleWords;
use crate::{PACK, kinds, verbs as v, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The most rows one range read of this code asks for (a ceiling in code: it keeps the process alive). The links are
/// read in pages of this size, each from the key after the last; no act is refused for their number.
pub const ROWS_CEILING: usize = 100_000;
/// The most turns one `resolve.read` may name.
pub const TURNS_CEILING: usize = 4_096;
/// The most entities the core's search is asked for, for one mention.
pub const SEARCH_CEILING: usize = 256;

pub struct ResolveBody {
    declaration: Declaration,
    role_words: RoleWords,
    lookup_page_size: usize,
}

impl ResolveBody {
    pub fn new() -> ResolveBody {
        Self::with_lookup_page_size(ROWS_CEILING)
    }

    /// A compiled body whose entity-by-name scan reads `page_size` entities per page (at least 1).
    /// Production uses [`ROWS_CEILING`] via [`ResolveBody::new`]; tests use a small page size to
    /// exercise multi-page boundaries directly.
    pub fn with_lookup_page_size(page_size: usize) -> ResolveBody {
        let raw = std::str::from_utf8(crate::declaration::ROLE_WORDS).unwrap_or("");
        let role_words = RoleWords::read(raw);
        ResolveBody {
            declaration: crate::declaration(),
            role_words,
            lookup_page_size: page_size.max(1),
        }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| no_such_entry(name))?;
        let frame = read_input(verb, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {name} do not read as its form")))
    }
}

impl Default for ResolveBody {
    fn default() -> Self {
        ResolveBody::new()
    }
}

impl CompiledBody for ResolveBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if n == &v::HEAR => self.hear(cx, view, input, core),
            n if n == &v::READ => self.read(cx, view, self.args(name, cx, input)?, core),
            n if n == &v::BIND_NAME => self.bind_name(cx, view, self.args(name, cx, input)?, core),
            n if n == &v::NEED => self.need(cx, view, self.args(name, cx, input)?, core),
            n if n == &v::SETTLE => self.settle(cx, view, self.args(name, cx, input)?, core),
            n if n == &v::UNSETTLE => self.unsettle(cx, view, self.args(name, cx, input)?, core),
            n if n == &v::RECHECK => self.recheck(cx, view),
            _ => Err(no_such_entry(name)),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is no entry of the pack {PACK}"))
}

fn done<T: Serialize>(output: &T, batch: core_pack_api::rows::store::Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

/// The same, with the word the done act's receipt ends in: the binding now in force.
fn done_as<T: Serialize>(output: &T, batch: core_pack_api::rows::store::Batch, binding: &crate::forms::Binding) -> Result<Answer, Refusal> {
    let word = match binding {
        crate::forms::Binding::Known(_) => words::KNOWN,
        crate::forms::Binding::Candidates(_) => words::CANDIDATES,
        crate::forms::Binding::Provisional(_) => words::NEW,
    };
    Ok(done(output, batch)?.ending_in(word))
}

/// What Memory's write is told of the writer: the act's PROVED writer, as the Gate gives it (a person, an agent, or
/// outside for this pack's own job). Where the seam answers none (a stand-in), the write claims no person.
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Agent }), at: cx.at }
}

pub(crate) fn entity_key(entity: &EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, entity.0)
}

fn link_at(view: &dyn View, place: &Place, mention: &MentionAt) -> Option<(Place, Link)> {
    link_entry(view, mention).1.filter(|(at, _)| at.is_inside(place))
}

/// Whether this act's view shows an entity. Every door asks it before it answers one: an entity that is erased, or
/// is not the caller's to read, is answered by no door of the pack.
fn shows(view: &dyn View, core: &dyn CoreCalls, entity: &EntityId) -> bool {
    core.memory().read_row(view, &entity_key(entity)).is_some()
}

/// Use the same key for the read, its sources and any replacement. Updating an existing legacy
/// link in place keeps it from appearing twice in scans. Only a missing full key permits
/// a legacy lookup, and either layout must match both ends of the stored span.
fn link_entry(view: &dyn View, mention: &MentionAt) -> (RowKey, Option<(Place, Link)>) {
    let decode = |row: Row| {
        let link = row.read_in_form::<Link>().ok()?;
        (link.mention == *mention).then_some((row.place, link))
    };
    let key = link_key(mention);
    if let Some(row) = view.get(&key) {
        return (key, decode(row));
    }
    let legacy = crate::forms::legacy_link_key(mention);
    match view.get(&legacy).and_then(decode) {
        Some(found) => (legacy, Some(found)),
        None => (key, None),
    }
}

/// In key order, asking for at most the number of matches still needed.
/// A short page ends the scan even if it returned no in-scope links.
fn links_where(
    view: &dyn View,
    place: &Place,
    mut remaining: usize,
    keep: impl Fn(&Link) -> bool,
) -> impl Iterator<Item = (Place, Link)> {
    let mut from = Some(Vec::new());
    let mut page = Vec::<(Vec<u8>, Row)>::new().into_iter();
    std::iter::from_fn(move || {
        while remaining > 0 {
            for (_, row) in page.by_ref() {
                if row.kind != kinds::LINK || !row.place.is_inside(place) {
                    continue;
                }
                if let Some(link) = row.read_in_form::<Link>().ok().filter(&keep) {
                    remaining -= 1;
                    return Some((row.place, link));
                }
            }
            let size = ROWS_CEILING.min(remaining);
            let rows = view.scan_range(&kinds::LINK, &from.take()?, None, size);
            if rows.len() == size {
                let mut after = rows.last()?.0.clone();
                after.push(0);
                from = Some(after);
            }
            page = rows.into_iter();
        }
        None
    })
}

/// Recreated provisional rows inherit the person's answer while a settled link still records it.
fn confirmed(view: &dyn View, place: &Place) -> BTreeMap<Id, EntityId> {
    links_where(view, place, usize::MAX, |link| link.state == LinkState::Settled)
        .filter_map(|(_, link)| match (link.before?.binding, link.binding) {
            (Binding::Provisional(id), Binding::Known(entity)) => Some((id, entity)),
            _ => None,
        })
        .collect()
}
