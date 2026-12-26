//! The compiled body: the entry that hears (`lookup`), the verbs a person or a sender calls (`verbs`), and the
//! helpers they share.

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

    /// The arguments of a verb's frame, decoded as its form.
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
            n if n == &v::NEED => self.need(cx, view, self.args(name, cx, input)?, core),
            n if n == &v::SETTLE => self.settle(cx, view, self.args(name, cx, input)?, core),
            n if n == &v::UNSETTLE => self.unsettle(cx, view, self.args(name, cx, input)?, core),
            n if n == &v::RECHECK => self.recheck(cx, view, core),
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

/// An answer of output bytes and a batch.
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

/// The key of an entity of Memory.
pub(crate) fn entity_key(entity: &EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, entity.0)
}

/// A link as this act's view gives it, with its row. Only a missing full key permits a
/// fallback to the old layout. In either layout the stored span must match exactly,
/// including its end.
fn link_of(view: &dyn View, mention: &MentionAt) -> Option<(Row, Link)> {
    link_entry(view, mention).1
}

/// Whether this act's view shows an entity. Every door asks it before it answers one: an entity that is erased, or
/// is not the caller's to read, is answered by no door of the pack.
fn shows(view: &dyn View, core: &dyn CoreCalls, entity: &EntityId) -> bool {
    core.memory().read_row(view, &entity_key(entity)).is_some()
}

/// Use the same key for the read, its sources and any replacement. Updating an existing legacy
/// link in place keeps it from appearing twice in scans. New spans always use the full key.
fn link_entry(view: &dyn View, mention: &MentionAt) -> (RowKey, Option<(Row, Link)>) {
    let decode = |row: Row| {
        let link = row.read_in_form::<Link>().ok()?;
        (link.mention == *mention).then_some((row, link))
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

/// The links this act's view gives inside `place` that `keep` keeps, in key order (a row of this pack's own table
/// is cut to the act's place here). The table is read in pages, each from the key after the last one read, so no
/// number of links refuses an act; only the kept links are held.
fn links_where(view: &dyn View, place: &Place, keep: impl Fn(&Link) -> bool) -> Vec<(Row, Link)> {
    links_where_up_to(view, place, usize::MAX, keep)
}

/// Ask for at most the number still needed, since every row in the next page might match.
fn links_where_up_to(
    view: &dyn View,
    place: &Place,
    limit: usize,
    keep: impl Fn(&Link) -> bool,
) -> Vec<(Row, Link)> {
    let (mut kept, mut from) = (Vec::new(), Vec::new());
    while kept.len() < limit {
        let size = ROWS_CEILING.min(limit - kept.len());
        let page = view.scan_range(&kinds::LINK, &from, None, size);
        let Some((last, _)) = page.last() else { break };
        // The smallest key after the last one read.
        from = [last.as_slice(), &[0]].concat();
        let full = page.len() == size;
        kept.extend(
            page.into_iter()
                .filter(|(_, row)| row.kind == kinds::LINK && row.place.is_inside(place))
                .filter_map(|(_, row)| {
                    let link = row.read_in_form::<Link>().ok().filter(&keep)?;
                    Some((row, link))
                }),
        );
        if !full {
            break;
        }
    }
    kept
}

/// The entity each provisional row inside `place` was CONFIRMED as, by the stored links that still say so: a link a
/// person's answer settled as one entity, which names the row's id as what it was before. The row goes with the
/// turn that first said the name; the answer stands in the links of the turns that still say it, and a row made anew
/// carries it (one read of the links; the caller keeps it for its act). The caller asks `shows` of the entity.
fn confirmed(view: &dyn View, place: &Place) -> BTreeMap<Id, EntityId> {
    links_where(view, place, |link| link.state == LinkState::Settled && matches!(link.binding, Binding::Known(_)))
        .into_iter()
        .filter_map(|(_, link)| match (link.before?.binding, link.binding) {
            (Binding::Provisional(id), Binding::Known(entity)) => Some((id, entity)),
            _ => None,
        })
        .collect()
}
