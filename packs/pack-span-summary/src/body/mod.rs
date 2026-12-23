//! The body: the entries by name, and what they share (strict arguments, the summary's entity and its fields).

mod compose_work;
mod reads;
mod records;
mod request;

use crate::forms::{Cover, CoverList, Span, State};
use crate::{PACK, kinds, verbs, words};
use crate::declaration::declaration;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{EntityBody, EntityId, MemoryCalls, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// The purpose of a summary's origin: the span as declared and the purpose named, never their words.
const ORIGIN: Purpose = Purpose::new("summary.origin");

/// The most bytes a purpose or a keep line may have: a ceiling in code that keeps the process alive, no policy.
pub const TEXT_ARG_CEILING: usize = 64 * 1024;

/// The fields of a summary's entity.
const F_PURPOSE: &str = "purpose";
const F_KEEP: &str = "keep";
const F_STATE: &str = "state";
/// The span as declared, in its encoded form (hex): the summary's origin is made from it and the purpose.
const F_SPAN: &str = "span";
/// Set by a PERSON's edit: a later composing does not replace the text (ruling SUM-4).
const F_EDITED: &str = "edited";

/// The compiled body of the summary pack.
pub struct SummaryBody {
    decl: Declaration,
    pin: Pin,
}

impl SummaryBody {
    pub fn new() -> SummaryBody {
        let decl = declaration();
        SummaryBody { pin: decl.pin(), decl }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.decl.kinds.iter().find(|k| &k.name == name).expect("a kind this pack declares")
    }
}

impl Default for SummaryBody {
    fn default() -> Self {
        SummaryBody::new()
    }
}

impl CompiledBody for SummaryBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
        vec![(crate::declaration::WRITER_FILE, crate::declaration::WRITER_TEXT.as_bytes())]
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let at = At { body: self, cx, view, core };
        let no_entry = || Refusal::new(words::NO_SUCH_ENTRY, format!("{PACK} has no entry {name}"));
        // The frame is read as the verb's declaration says: one that names a place or an audience is refused.
        let verb = self.decl.verbs.iter().find(|v| &v.name == name).ok_or_else(no_entry)?;
        let input = &core_pack_api::read_input(verb, &cx.place, input)?.args;
        match name.as_str() {
            n if n == verbs::REQUEST.as_str() => at.request(args(input)?),
            n if n == verbs::KEEP.as_str() => at.keep(args(input)?),
            n if n == verbs::EDIT.as_str() => at.edit(args(input)?),
            n if n == verbs::WITHDRAW.as_str() => at.withdraw(args(input)?),
            n if n == verbs::READ.as_str() => at.read(args(input)?),
            n if n == verbs::STATUS.as_str() => at.status(args(input)?),
            n if n == verbs::COVERS.as_str() => at.covers(args(input)?),
            _ => Err(no_entry()),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// One act: the body, its context, its view and its calls of the core.
struct At<'a> {
    body: &'a SummaryBody,
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
}

/// A summary as the act's view gives it.
struct Standing {
    id: EntityId,
    row: Row,
    entity: EntityBody,
}

impl Standing {
    fn field(&self, name: &str) -> String {
        self.entity.fields.get(name).cloned().unwrap_or_default()
    }
    fn span(&self) -> Option<Span> {
        self.entity.fields.get(F_SPAN).and_then(|hex| from_hex(hex)).and_then(|bytes| postcard::from_bytes(&bytes).ok())
    }
    fn state(&self) -> Option<State> {
        self.entity.fields.get(F_STATE).and_then(|hex| from_hex(hex)).and_then(|bytes| postcard::from_bytes(&bytes).ok())
    }
}

impl<'a> At<'a> {
    fn memory(&self) -> &dyn MemoryCalls {
        self.core.memory()
    }

    fn span_kind(&self) -> &KindDecl {
        self.body.kind(&kinds::SPAN)
    }

    /// The summary's origin: a fingerprint of the span as declared and the purpose named.
    fn origin(span: &Span, purpose: &str) -> Vec<u8> {
        let span = postcard::to_allocvec(span).expect("a span is plain data");
        [b"span/".as_slice(), &Id::of(ORIGIN, &[&span, purpose.as_bytes()]).to_stored()].concat()
    }

    /// The new entity of the summary of this span and purpose with these fields, document and sources.
    fn new_entity(&self, span: &Span, purpose: &str, fields: BTreeMap<String, String>, document: Option<String>, source: Source, written_from: Vec<RowKey>) -> NewEntity {
        NewEntity { origin: Self::origin(span, purpose), place: self.cx.place, label: purpose.to_string(), fields, level: level::PRIVATE, document, source, written_from }
    }

    /// The proposal beside a person's edit of `summary`: one entity for each summary (its origin is the summary's
    /// id), so the newest composing replaces the last.
    fn new_proposal(&self, summary: EntityId, document: Option<String>, written_from: Vec<RowKey>) -> NewEntity {
        // Not the label's word: Memory refuses an origin that holds a row's content (`memory.id_from_content`).
        let origin = [b"beside/".as_slice(), &summary.0.to_stored()].concat();
        NewEntity { origin, place: self.cx.place, label: "proposal".to_string(), fields: BTreeMap::new(), level: level::PRIVATE, document, source: Source::Generated, written_from }
    }

    /// The id of the summary of this span and purpose. Memory alone makes an entity's id from its kind and origin;
    /// its move is asked for the id and its batch is not used. A summary this reader is not shown answers none.
    fn summary_id(&self, span: &Span, purpose: &str) -> Option<EntityId> {
        let probe = self.new_entity(span, purpose, BTreeMap::new(), None, self.stated(), Vec::new());
        self.memory().put_entity(self.view, self.span_kind(), &self.actor(), probe).ok().map(|(id, _)| id)
    }

    /// The summary at `id`, when Memory's read gives it to this act (a withdrawn summary is withheld: it stands for
    /// no verb) at the call's place and it is one of this pack's.
    fn standing(&self, id: EntityId) -> Option<Standing> {
        let row = self.memory().read_row(self.view, &RowKey::by_id(TABLE_ENTITY, id.0))?;
        let entity = row.read::<EntityBody>()?;
        (entity.kind == kinds::SPAN && row.place.is_inside(&self.cx.place)).then_some(Standing { id, row, entity })
    }

    /// The summary of this span and purpose as [`At::standing`] gives it; refused when one landed (its cover list
    /// is there, or Memory refuses to name its entity) and Memory's read withholds it from this act (withdrawn, or
    /// a source this reader is not shown): the Gate would refuse a put over it AFTER the writer was paid.
    fn standing_of(&self, span: &Span, purpose: &str) -> Result<Option<Standing>, Refusal> {
        let id = self.summary_id(span, purpose);
        let standing = id.and_then(|id| self.standing(id));
        if standing.is_none() && id.is_some_and(|id| self.cover_list(id).is_some()) {
            return Err(Refusal::new(words::WITHHELD, "the summary of this span is withheld from this reader (withdrawn, or a source is not shown): nothing is composed over it; a withdrawn summary comes back with Memory's restore"));
        }
        Ok(standing)
    }

    /// True when a cover of the landed summary `id` was edited or is gone since the landing. Worked out at the
    /// read: nothing is stored.
    fn stale(&self, id: EntityId) -> bool {
        self.cover_list(id).unwrap_or_default().iter().any(|c| self.memory().read_row(self.view, &c.key).is_none_or(|row| row.version() != c.version))
    }

    fn standing_or_refuse(&self, id: Id) -> Result<Standing, Refusal> {
        self.standing(EntityId(id)).ok_or_else(|| Refusal::new(words::NO_SUCH_SUMMARY, "no summary with that id stands at this place for this reader"))
    }

    /// The covers a landed summary was written from, as this act's view gives its cover list.
    fn cover_list(&self, id: EntityId) -> Option<Vec<Cover>> {
        self.view.get(&cover_list_key(id)).and_then(|row| row.read_in_form::<CoverList>().ok()).map(|list| list.covers)
    }

    /// The act's actor writing a keep line or an edit, stamped as what it is. A person of the vault is a human or an
    /// AGENT: the holder's kind does not tell them apart, the Gate's proved writer does (`MemoryCalls::writer`).
    /// A pack (an agent such as `dreamer`) writes as an agent, a machine as itself. (A Memory made for no act, a
    /// test's stand-in, proves nobody: a person is then read as a human.)
    fn actor(&self) -> WriteContext {
        let class = match self.cx.actor.kind {
            HolderKind::Person => self.memory().writer().map_or(WriterClass::Human, |proved| proved.class),
            HolderKind::Pack => WriterClass::Agent,
            HolderKind::Machine => WriterClass::Machine,
        };
        WriteContext { writer: Writer { id: self.cx.actor.id, class }, at: self.cx.at }
    }

    /// The source of what the act's actor states itself: by its class as [`At::actor`] gives it.
    fn stated(&self) -> Source {
        match self.actor().writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Machine => Source::ToolOutput,
            _ => Source::Generated,
        }
    }

    /// Calls a verb at the call's place with these arguments.
    fn call<T: Serialize>(&self, verb: &Name, args: &T) -> InnerCall {
        self.call_naming(verb, args, Vec::new())
    }

    /// Calls a verb at the call's place with these arguments, naming the rows its run binds (`ActInput::binds`): a
    /// yes that holds this act first covers an act below it bound to a named row, with no second ask.
    fn call_naming<T: Serialize>(&self, verb: &Name, args: &T, binds: Vec<RowKey>) -> InnerCall {
        let input = ActInput { args: postcard::to_allocvec(args).expect("plain data"), binds, ..ActInput::default() };
        self.core.call_verb(verb, &input.encode())
    }

    /// The document of an entity as Memory's read gives it to this act.
    fn document(&self, id: EntityId) -> Option<String> {
        self.memory().read_document(self.view, id)
    }
}

/// The key of a summary's cover list: its stored id, then `/covers`.
pub fn cover_list_key(id: EntityId) -> RowKey {
    RowKey::new(kinds::COVER_LIST, [id.0.to_stored().as_slice(), b"/covers"].concat())
}

/// The entity's fields with the state of its last request set.
fn with_state(mut fields: BTreeMap<String, String>, state: &State) -> BTreeMap<String, String> {
    fields.insert(F_STATE.into(), to_hex(&postcard::to_allocvec(state).expect("plain data")));
    fields
}

/// The cover list's draft, written naming every cover as its source.
fn cover_list_draft(id: EntityId, place: core_pack_api::rows::scope::Place, covers: &[Cover]) -> Result<Draft, Refusal> {
    Draft::in_form(cover_list_key(id), kinds::COVER_LIST, place, &CoverList { covers: covers.to_vec() })
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the cover list does not encode"))
}

/// The frame's arguments, read EXACTLY as the verb's form: bytes past the form are refused, so a request that
/// carries a text beside its span and purpose is refused.
fn args<T: DeserializeOwned>(args: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes::<T>(args) {
        Ok((value, rest)) if rest.is_empty() => Ok(value),
        _ => Err(Refusal::new(words::INPUT_UNREADABLE, "the arguments do not read exactly as the verb's form")),
    }
}

/// An open descriptor or a keep line: no control characters, at most the ceiling; a purpose is not empty.
fn checked_text(text: &str, may_be_empty: bool, what: &str) -> Result<(), Refusal> {
    if text.len() > TEXT_ARG_CEILING {
        return Err(Refusal::new(words::OVER_CEILING, format!("{what} is longer than the ceiling of {TEXT_ARG_CEILING} bytes")));
    }
    if (!may_be_empty && text.trim().is_empty()) || text.chars().any(char::is_control) {
        return Err(Refusal::new(words::INPUT_UNREADABLE, format!("{what} is empty or holds a control character")));
    }
    Ok(())
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(hex: &str) -> Option<Vec<u8>> {
    if hex.len() % 2 != 0 {
        return None;
    }
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn hex_reads_back_what_it_wrote(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
            prop_assert_eq!(from_hex(&to_hex(&bytes)), Some(bytes));
        }
    }
}
