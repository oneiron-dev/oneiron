//! The compiled body: the entry that hears (`lookup`), the verbs a person or a sender calls (`verbs`), and the
//! helpers they share.

mod lookup;
mod verbs;


use crate::forms::{Link, MentionAt, link_key};
use crate::rungs::RoleWords;
use crate::{PACK, kinds, verbs as v, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The most links one act reads (a ceiling in code: it keeps the process alive; past it the act is refused).
pub const ROWS_CEILING: usize = 100_000;
/// The most turns one `resolve.read` may name.
pub const TURNS_CEILING: usize = 4_096;
/// The most entities the core's search is asked for, for one mention.
pub const SEARCH_CEILING: usize = 256;

pub struct ResolveBody {
    declaration: Declaration,
    role_words: RoleWords,
}

impl ResolveBody {
    pub fn new() -> ResolveBody {
        let role_words = RoleWords::read(std::str::from_utf8(crate::declaration::ROLE_WORDS).unwrap_or(""));
        ResolveBody { declaration: crate::declaration(), role_words }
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

/// A link as this act's view gives it, with its row.
fn link_of(view: &dyn View, mention: &MentionAt) -> Option<(Row, Link)> {
    let row = view.get(&link_key(mention))?;
    let link = row.read_in_form::<Link>().ok()?;
    (link.mention == *mention).then_some((row, link))
}

/// Every link this act's view gives inside its place, in key order (a row of this pack's own table is cut to the
/// act's place here). Past the ceiling the act is refused: a scan cut silently would leave a link unwritten.
fn links_inside(view: &dyn View, cx: &ActContext) -> Result<Vec<(Row, Link)>, Refusal> {
    let rows = view.scan_range(&kinds::LINK, &[], None, ROWS_CEILING + 1);
    if rows.len() > ROWS_CEILING {
        return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("more than {ROWS_CEILING} links are shown; this code reads at most that many in one act")));
    }
    Ok(rows.into_iter().filter(|(_, row)| row.kind == kinds::LINK && row.place.is_inside(&cx.place)).filter_map(|(_, row)| row.read_in_form::<Link>().ok().map(|link| (row, link))).collect())
}
