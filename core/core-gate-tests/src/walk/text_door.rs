//! Need G37's Gate half and G45 (run J3, the text door) through the entries of a rooted vault: a pack's body reads,
//! edits, forks and imports the text document of an entity of its own kind through the act's door to Memory
//! (`core_gate_read::memory_door::ActMemory`), and the commit takes a text operation only as Memory's move made it.
//! The pack `pages` keeps pages (an entity kind that declares a text document); the pack `inks` has a verb that
//! tries to edit a page of `pages`. Nothing here writes a row by hand but the forgeries the commit must refuse: the
//! Owner erases through `memory.erase` and his own confirm, as a person does.

use super::bench::*;
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::document::{DocumentId, OpId, TextChange, Version as DocVersion};
use core_rows::memory::{EntityId, NewEntity, Source, WriteContext, Writer, WriterClass};
use core_rows::store::{Batch, DocumentForm, Draft, KindDecl, RowKey, Shape, View, Want};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const PAGES: Name = Name::new("pages");
const PAGE: Name = Name::new("pages.page");
const INKS: Name = Name::new("inks");
const HEAD_MOVE: Name = Name::new("pages.head_move");
const REMARK: Name = Name::new("pages.remark");
const NOTE: Name = Name::new("pages.note");
const SHEET: Name = Name::new("pages.sheet");
const INK_PAGE: Name = Name::new("inks.page");
const INK_NOTE: Name = Name::new("inks.note");
const INK_MOVE: Name = Name::new("inks.head_move");

/// What every verb of the two packs is handed; each reads its part.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Ask {
    name: String,
    text: String,
    /// The line: the head (`None`) or the fork its operation opened.
    fork: Option<OpId>,
    /// The version to read or to write at (`None`: as the line stands).
    at: Option<DocVersion>,
    offset: u32,
    remove: u32,
    /// For an import: the fork brought into the head.
    from_fork: Option<OpId>,
    /// For a withdraw: the claim's key.
    key: Option<RowKey>,
}

/// What a read answers: the text, its version, and what waits or was skipped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    text: String,
    version: DocVersion,
    waiting: Vec<OpId>,
    skipped: Vec<OpId>,
}

/// A page: an entity kind with a text document, its words in the word index, whose document the pack `inks` may
/// edit by its verb `inks.edit` and the verbs that try a forgery beside an edit (need DOCED-KIND).
fn page_kind() -> KindDecl {
    let indexed = core_rows::store::Indexed { words: true, vector: false, graph: false };
    KindDecl { indexed, writer_admission: ["inks.edit", "inks.edit_archive", "inks.edit_seal", "inks.edit_delete", "inks.put_over_edit", "inks.edit_two"].map(Name::new).to_vec(), ..KindDecl::new(PAGE, core_rows::memory::TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }) }
}

fn declaration(pack: Name) -> Declaration {
    let mut d = Declaration::new(pack.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let of = |item: &str| Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack");
    if pack == PAGES {
        d.kinds = vec![page_kind(), KindDecl::new(HEAD_MOVE, HEAD_MOVE, Shape::Table), remark_kind(), note_kind(), sheet_kind()];
    }
    if pack == INKS {
        d.kinds = vec![ink_page_kind(), ink_note_kind(), KindDecl::new(INK_MOVE, INK_MOVE, Shape::Table)];
    }
    let (form, keep) = (of("form"), of("keep"));
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }];
    let write = |item: &str| VerbDecl::write(of(item), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: of(item) }, std::slice::from_ref(&keep));
    d.verbs = ["put", "edit", "fork", "import", "forge_beside", "forge_alone", "accept", "accept_half", "cite_none", "remark", "unsay", "edit_two", "keep", "edit_archive", "edit_seal", "edit_delete", "keep_alone", "keep_sealed", "fork_edit", "sheet_put", "sheet_set", "sheet_forge", "put_over", "put_over_edit", "put_over_archive", "note_over", "note_over_keep", "note_over_archive", "keep_count", "keep_beside_own", "sheet_read_page", "cite_forged"].into_iter().map(write).collect();
    d.verbs.push(VerbDecl::read(of("read"), form.clone(), form.clone()));
    d.verbs.push(VerbDecl::read(of("mark"), form.clone(), form.clone()));
    d.verbs.push(VerbDecl::read(of("sheet_read"), form.clone(), form));
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.insert(powers::WORK);
    d
}

/// A record kind of `pages` that the pack `inks` may put by its verb `inks.keep` and the verbs that try a forgery of
/// its record (need DOCED-KIND).
fn note_kind() -> KindDecl {
    KindDecl { writer_admission: ["inks.keep", "inks.keep_alone", "inks.keep_sealed", "inks.note_over_keep", "inks.keep_count", "inks.keep_beside_own"].map(Name::new).to_vec(), ..KindDecl::new(NOTE, core_rows::memory::TABLE_RECORD, Shape::Record) }
}

/// A sheet of `pages`: an entity with a text document laid out as a map (need G48). No other pack is admitted.
fn sheet_kind() -> KindDecl {
    KindDecl::new(SHEET, core_rows::memory::TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }).laid_out_as(core_rows::layout::DocumentLayout::Map)
}

/// The pack `inks`'s own page: an entity kind with a text document, which no other pack is admitted to write.
fn ink_page_kind() -> KindDecl {
    KindDecl::new(INK_PAGE, core_rows::memory::TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) })
}

/// The pack `inks`'s own note: a record kind in the record table that every pack's records share.
fn ink_note_kind() -> KindDecl {
    KindDecl::new(INK_NOTE, core_rows::memory::TABLE_RECORD, Shape::Record)
}

fn sheet(name: &str) -> EntityId {
    core_memory::entity_id(&SHEET, name.as_bytes())
}

/// A claim kind of the pack whose words the word index holds.
fn remark_kind() -> KindDecl {
    KindDecl { indexed: core_rows::store::Indexed { words: true, vector: false, graph: false }, ..KindDecl::new(REMARK, core_rows::memory::TABLE_CLAIM, Shape::Claim) }
}

fn page(name: &str) -> EntityId {
    core_memory::entity_id(&PAGE, name.as_bytes())
}

fn writer(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at }
}

fn not_given() -> Refusal {
    Refusal::new(Name::new("pages.not_given"), "the door gave no document")
}

struct PagesBody(Name);

impl PagesBody {
    /// An edit of the line `ask.fork` at `ask.at` (as it stands where none): `ask.remove` characters from `ask.offset`
    /// replaced by `ask.text`.
    fn edit(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, ask: &Ask) -> Result<(DocVersion, Batch), Refusal> {
        let memory = core.memory();
        let document = DocumentId { entity: page(&ask.name), fork: ask.fork };
        let read = memory.read_at(view, document, ask.at.as_ref()).ok_or_else(not_given)?;
        let change = TextChange { from: read.cursor(ask.offset as usize), to: read.cursor((ask.offset + ask.remove) as usize), insert: ask.text.clone() };
        memory.edit(view, &page_kind(), &writer(cx), document, &read.version, vec![change], Source::UserStated, &[])
    }
}

impl CompiledBody for PagesBody {
    fn pin(&self) -> Pin {
        declaration(self.0.clone()).pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("pages.bad_input"), "no ask");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let ask: Ask = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let memory = core.memory();
        let head = DocumentId::head(page(&ask.name));
        let answer = |output: Vec<u8>, batch: Batch| Ok(Answer { output, batch, ..Answer::default() });
        match name.as_str().rsplit('.').next().unwrap_or_default() {
            "put" => {
                let new = NewEntity { origin: ask.name.clone().into_bytes(), place: cx.place, label: "a page".into(), fields: Default::default(), level: core_rows::scope::level::PRIVATE, document: Some(ask.text.clone()), source: Source::UserStated, written_from: Vec::new() };
                let (_, batch) = memory.put_entity(view, &page_kind(), &writer(cx), new)?;
                answer(Vec::new(), batch)
            }
            "edit" => {
                let (version, batch) = self.edit(cx, view, core, &ask)?;
                answer(encode(&version), batch)
            }
            "fork" => {
                let at = match &ask.at {
                    Some(at) => at.clone(),
                    None => memory.read_at(view, head, None).ok_or_else(not_given)?.version,
                };
                let (fork, batch) = memory.fork_at(view, &page_kind(), &writer(cx), head, &at)?;
                answer(encode(&fork.fork), batch)
            }
            "import" => {
                let from = DocumentId { entity: head.entity, fork: ask.from_fork };
                let at = match &ask.at {
                    Some(at) => at.clone(),
                    None => memory.read_at(view, from, None).ok_or_else(not_given)?.version,
                };
                let (version, batch) = memory.import(view, &page_kind(), &writer(cx), head, from, &at)?;
                answer(encode(&version), batch)
            }
            // Need G45: an accept by merge in ONE batch: the import, and the pack's row of the head's move, written
            // from the revision the import just wrote and holding both versions. `accept_half` answers the row
            // without the import.
            "accept" | "accept_half" => {
                let from = DocumentId { entity: head.entity, fork: ask.from_fork };
                let at = memory.read_at(view, from, None).ok_or_else(not_given)?.version;
                let (version, moved) = memory.import(view, &page_kind(), &writer(cx), head, from, &at)?;
                let cited = core_rows::memory::document_op_key(head.entity, *version.heads.first().ok_or_else(bad)?);
                let row = Draft::of(RowKey::new(HEAD_MOVE, ask.name.clone().into_bytes()), HEAD_MOVE, cx.place, &(at, version.clone()));
                let kind = KindDecl::new(HEAD_MOVE, HEAD_MOVE, Shape::Table);
                let row = memory.put_table_row_in_batch(view, &kind, &writer(cx), row, &[cited], &moved)?;
                let batch = if name.as_str().ends_with("half") { row } else { moved.and(row) };
                answer(encode(&version), batch)
            }
            // A row written from a revision no batch writes and no reader is shown.
            "cite_none" => {
                let cited = core_rows::memory::document_op_key(head.entity, OpId::of(&[b"no such revision"]));
                let row = Draft::of(RowKey::new(HEAD_MOVE, ask.name.clone().into_bytes()), HEAD_MOVE, cx.place, &"a move of nothing");
                let row = memory.put_table_row_in_batch(view, &KindDecl::new(HEAD_MOVE, HEAD_MOVE, Shape::Table), &writer(cx), row, &[cited], &Batch::new())?;
                answer(Vec::new(), row)
            }
            // A remark about the page (a claim of a kind indexed by words), and its withdraw through Memory's door.
            "remark" => {
                let origin = format!("remark {}", ask.offset).into_bytes();
                let new = core_rows::memory::NewClaim { subject: head.entity, predicate: REMARK, value: ask.text.clone(), holds: core_rows::scope::Window::ALWAYS, place: cx.place, source: Source::UserStated, stake: core_rows::memory::Stake::Ordinary, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin };
                let (id, batch) = memory.state_claim(view, &remark_kind(), &writer(cx), new)?;
                answer(encode(&core_rows::memory::claim_key(head.entity, id)), batch)
            }
            // Need G45 (one commit naming a version of many documents): an edit of the page `ask.name` and one of the
            // page `ask.text`, joined in one batch.
            "edit_two" => {
                let (_, first) = self.edit(cx, view, core, &Ask { text: "one ".into(), ..ask.clone() })?;
                let (_, second) = self.edit(cx, view, core, &Ask { name: ask.text.clone(), text: "two ".into(), ..ask.clone() })?;
                answer(Vec::new(), first.and(second))
            }
            "keep" => {
                let new = core_rows::memory::NewRecord { place: cx.place, text: ask.text.clone(), fields: Default::default(), source: Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: ask.name.clone().into_bytes() };
                let (id, batch) = memory.put_record(view, &note_kind(), &writer(cx), new)?;
                answer(encode(&core_rows::memory::record_key(id)), batch)
            }
            // Need DOCED-FORK-TEXT: a fork of the head opened with its first change (`ask.text` at `ask.offset`) in ONE batch.
            "fork_edit" => {
                let read = memory.read_at(view, head, None).ok_or_else(not_given)?;
                let change = TextChange { from: read.cursor(ask.offset as usize), to: read.cursor(ask.offset as usize), insert: ask.text.clone() };
                let (fork, _, batch) = memory.fork_at_and_edit(view, &page_kind(), &writer(cx), head, &read.version, vec![change], Source::UserStated, &[])?;
                answer(encode(&fork.fork), batch)
            }
            // Need G48: a sheet, its title cell set through Memory's layout move, read back; and the move's batch with a
            // layout operation drafted by hand beside it (Memory's own row again, under another operation's key).
            "sheet_put" => {
                let new = NewEntity { origin: ask.name.clone().into_bytes(), place: cx.place, label: "a sheet".into(), fields: Default::default(), level: core_rows::scope::level::PRIVATE, document: Some(String::new()), source: Source::UserStated, written_from: Vec::new() };
                answer(Vec::new(), memory.put_entity(view, &sheet_kind(), &writer(cx), new)?.1)
            }
            "sheet_set" | "sheet_forge" => {
                let document = DocumentId::head(sheet(&ask.name));
                let read = memory.read_layout(view, &sheet_kind(), document, None, None)?;
                let title = core_rows::layout::LayoutChange::Set { map: core_rows::layout::ContainerId::root(document.entity), name: "title".into(), value: Some(core_rows::layout::CellValue::Value(ask.text.clone())) };
                let (_, batch) = memory.edit_layout(view, &sheet_kind(), &writer(cx), document, &read.version, vec![title], Source::UserStated, &[])?;
                if name.as_str().ends_with("forge") {
                    let made = batch.wants.iter().find_map(|w| match w {
                        Want::Put(d) if core_memory::layout_ops::layout_op_of_key(&d.key).is_some() => Some(d.clone()),
                        _ => None,
                    }).ok_or_else(bad)?;
                    let key = core_memory::layout_ops::layout_op_key(document.entity, OpId::of(&[b"forged"]));
                    return answer(Vec::new(), batch.put(Draft { key, ..made }));
                }
                answer(Vec::new(), batch)
            }
            // The layout of a PAGE read under the sheet's kind (whose layout is a map): the door reads a layout only
            // under the kind the entity is stored as.
            "sheet_read_page" => answer(Vec::new(), memory.read_layout(view, &sheet_kind(), head, None, None).map(|_| Batch::new())?),
            // A text operation of the page `ask.name` (of `pages`) put again by hand in `inks`'s own batch, handed as
            // the source of a row of `inks`'s plain table: the door takes an operation from a handed batch only of a
            // document the act may write.
            "cite_forged" => {
                let op = view.scan(&core_memory::shapes::TABLE_DOCUMENT, &head.entity.0.to_stored()).into_iter().map(|(key, row)| (RowKey::new(core_memory::shapes::TABLE_DOCUMENT, key), row)).find(|(key, _)| core_memory::text_ops::op_of_key(key).is_some()).ok_or_else(not_given)?;
                let forged = Batch::new().put(Draft { key: op.0.clone(), kind: op.1.kind, place: op.1.place, body: op.1.body, readers: None });
                let row = Draft::of(RowKey::new(INK_MOVE, ask.name.clone().into_bytes()), INK_MOVE, cx.place, &"a move cited from a forged revision");
                let kind = KindDecl::new(INK_MOVE, INK_MOVE, Shape::Table);
                let row = memory.put_table_row_in_batch(view, &kind, &writer(cx), row, &[op.0], &forged)?;
                answer(Vec::new(), forged.and(row))
            }
            "sheet_read" => {
                let document = DocumentId::head(sheet(&ask.name));
                let read = memory.read_layout(view, &sheet_kind(), document, None, None)?;
                let root = read.containers.get(&core_rows::layout::ContainerId::root(document.entity)).cloned().unwrap_or_default();
                let cells: std::collections::BTreeMap<String, String> = root.cells.into_iter().filter_map(|(name, value)| match value {
                    core_rows::layout::CellValue::Value(text) => Some((name, text)),
                    _ => None,
                }).collect();
                answer(encode(&cells), Batch::new())
            }
            // The mark of the row at `ask.key` as the body's view hands it.
            "mark" => {
                let mark = ask.key.as_ref().and_then(|key| view.get(&core_memory::mark_key_of(key))).and_then(|row| row.read::<core_memory::Mark>());
                answer(encode(&mark), Batch::new())
            }
            "unsay" => answer(Vec::new(), memory.withdraw_claim(view, &writer(cx), ask.key.as_ref().ok_or_else(bad)?)?),
            // Need DOCED-KIND's forgeries: an admitted edit of the page, and beside it a step the page's kind does NOT
            // admit: its archive mark (as Memory's archive drafts it, without the index upkeep the edit's move wrote),
            // a seal (an old-door edit drafted by hand whose lineage is sealed: the page is then withheld whole), or a
            // delete of the page's row.
            "edit_archive" | "edit_seal" | "edit_delete" => {
                let (_, edited) = self.edit(cx, view, core, &ask)?;
                let page_key = core_memory::entity_key(head.entity);
                let beside = match name.as_str().rsplit('.').next().unwrap_or_default() {
                    "edit_archive" => {
                        let archive = memory.archive(view, &writer(cx), &page_key)?;
                        let mark = archive.wants.into_iter().find(|w| matches!(w, Want::Put(d) if d.key.table == core_memory::shapes::TABLE_ARCHIVED)).ok_or_else(bad)?;
                        Batch { wants: vec![mark], ..Batch::new() }
                    }
                    "edit_seal" => {
                        let key = core_memory::shapes::document_key(head.entity, 1_000_000, cx.actor.id);
                        let edit = core_memory::shapes::DocumentEdit { entity: head.entity, offset: 0, remove: 0, insert: String::new(), writer: writer(cx).writer, source: Source::UserStated, follows: None };
                        let sealed = core_memory::lineage::Lineage { sealed: Some(core_memory::lineage::SealCause::SourceErased), ..Default::default() };
                        Batch::new().put(Draft::of(key.clone(), core_memory::shapes::KIND_DOCUMENT_EDIT, cx.place, &edit)).put(Draft::of(core_memory::lineage::lineage_key(&key), core_rows::memory::KIND_LINEAGE, cx.place, &sealed))
                    }
                    _ => Batch { wants: vec![Want::Delete(page_key)], ..Batch::new() },
                };
                answer(Vec::new(), edited.and(beside))
            }
            // Need DOCED-KIND's record forgeries: put_record's record row answered without the rest of its move's batch,
            // and its move's batch with the record drafted again at the sealed level.
            "keep_alone" | "keep_sealed" => {
                let new = core_rows::memory::NewRecord { place: cx.place, text: ask.text.clone(), fields: Default::default(), source: Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: ask.name.clone().into_bytes() };
                let (id, batch) = memory.put_record(view, &note_kind(), &writer(cx), new)?;
                let key = core_rows::memory::record_key(id);
                let row = batch.wants.iter().find_map(|w| match w {
                    Want::Put(d) if d.key == key => Some(d.clone()),
                    _ => None,
                }).ok_or_else(bad)?;
                let forged = if name.as_str().ends_with("alone") {
                    Batch::new().put(row)
                } else {
                    let mut body: core_rows::memory::RecordBody = postcard::from_bytes(&row.body).map_err(|_| bad())?;
                    body.level = core_rows::scope::level::SEALED;
                    let sealed = Draft::of(key.clone(), row.kind.clone(), row.place, &body);
                    Batch { wants: batch.wants.iter().map(|w| if matches!(w, Want::Put(d) if d.key == key) { Want::Put(sealed.clone()) } else { w.clone() }).collect(), ..batch }
                };
                answer(encode(&key), forged)
            }
            // Need DOCED-KIND at the root (the third run's HIGH): a row of the pack's OWN kind, as Memory's move drafts
            // it, put again by hand at the key where another pack's row stands: a page of `inks` over the page
            // `ask.name` of `pages`, alone, beside an admitted edit of that page, or beside the page's archive mark; a
            // note of `inks` over the note of `pages` at `ask.key`, alone, beside an admitted note, or beside that
            // note's archive mark.
            "put_over" | "put_over_edit" | "put_over_archive" | "note_over" | "note_over_keep" | "note_over_archive" => {
                let verb = name.as_str().rsplit('.').next().unwrap_or_default();
                let (target, own, made) = if verb.starts_with("put_over") {
                    let new = NewEntity { origin: b"origin 7".to_vec(), place: cx.place, label: "a page".into(), fields: Default::default(), level: core_rows::scope::level::PRIVATE, document: Some("inked words".into()), source: Source::UserStated, written_from: Vec::new() };
                    let (id, made) = memory.put_entity(view, &ink_page_kind(), &writer(cx), new)?;
                    (core_memory::entity_key(head.entity), core_memory::entity_key(id), made)
                } else {
                    let new = core_rows::memory::NewRecord { place: cx.place, text: "a note of ink".into(), fields: Default::default(), source: Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"origin 8".to_vec() };
                    let (id, made) = memory.put_record(view, &ink_note_kind(), &writer(cx), new)?;
                    (ask.key.clone().ok_or_else(bad)?, core_rows::memory::record_key(id), made)
                };
                let drafted = made.wants.iter().find_map(|w| match w {
                    Want::Put(d) if d.key == own => Some(d.clone()),
                    _ => None,
                }).ok_or_else(bad)?;
                let over = Batch::new().put(Draft { key: target.clone(), ..drafted });
                let beside = match verb {
                    "put_over_edit" => self.edit(cx, view, core, &Ask { text: "inked ".into(), ..ask.clone() })?.1,
                    "note_over_keep" => {
                        let new = core_rows::memory::NewRecord { place: cx.place, text: "a note in ink".into(), fields: Default::default(), source: Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"kept beside".to_vec() };
                        memory.put_record(view, &note_kind(), &writer(cx), new)?.1
                    }
                    "put_over_archive" | "note_over_archive" => {
                        let archive = memory.archive(view, &writer(cx), &target)?;
                        Batch { wants: archive.wants.into_iter().filter(|w| matches!(w, Want::Put(d) if d.key.table == core_memory::shapes::TABLE_ARCHIVED)).collect(), ..Batch::new() }
                    }
                    _ => Batch::new(),
                };
                answer(Vec::new(), beside.and(over))
            }
            // The count MED (reading 2): an admitted note of `pages` and a note of `inks`'s own kind in one batch (both
            // in the record table every pack shares), and beside them a count of that table drafted by hand
            // (`keep_count`); `keep_beside_own` answers the two notes alone.
            "keep_count" | "keep_beside_own" => {
                let note = |origin: &str| core_rows::memory::NewRecord { place: cx.place, text: "a note".into(), fields: Default::default(), source: Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() };
                let (_, admitted) = memory.put_record(view, &note_kind(), &writer(cx), note(&format!("{} admitted", ask.name)))?;
                let (_, own) = memory.put_record(view, &ink_note_kind(), &writer(cx), note(&format!("{} own", ask.name)))?;
                let batch = admitted.and(own);
                if name.as_str().ends_with("count") {
                    use core_memory::index as ix;
                    let count = ix::WordCount { table: core_rows::memory::TABLE_RECORD, place: cx.place, level: core_rows::scope::level::PRIVATE, sources: Vec::new(), documents: 99, length: 99 };
                    let key = RowKey::new(ix::TABLE_COUNT, ix::partition_key(&core_rows::memory::TABLE_RECORD, &cx.place, count.level));
                    return answer(Vec::new(), batch.put(Draft::of(key, ix::TABLE_COUNT, cx.place, &count)));
                }
                answer(Vec::new(), batch)
            }
            // Memory's own edit, and beside it a text operation drafted by hand: the made one's row with other words,
            // under another key.
            "forge_beside" => {
                let (_, batch) = self.edit(cx, view, core, &ask)?;
                let made = made_op(&batch).ok_or_else(bad)?;
                let mut row: core_memory::text_ops::OpRow = postcard::from_bytes(&made.body).map_err(|_| bad())?;
                row.op.insert = "forged words".into();
                let key = core_memory::text_ops::op_key(head.entity, OpId::of(&[b"forged"]));
                answer(Vec::new(), batch.put(Draft::of(key, made.kind.clone(), made.place, &row)))
            }
            // Memory's own text operation, answered without the rest of its move's batch.
            "forge_alone" => {
                let (_, batch) = self.edit(cx, view, core, &ask)?;
                answer(Vec::new(), Batch::new().put(made_op(&batch).ok_or_else(bad)?))
            }
            _ => {
                let seen = memory.read_at(view, DocumentId { entity: head.entity, fork: ask.fork }, ask.at.as_ref());
                answer(encode(&seen.map(|read| Seen { text: read.text, version: read.version, waiting: read.waiting, skipped: read.skipped })), Batch::new())
            }
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The text operation a move put in `batch`.
fn made_op(batch: &Batch) -> Option<Draft> {
    batch.wants.iter().find_map(|want| match want {
        Want::Put(draft) if core_memory::text_ops::op_of_key(&draft.key).is_some() => Some(draft.clone()),
        _ => None,
    })
}

/// The Owner's vault with `pages` and `inks` installed and in force.
fn opened_with_pages(f: &Folders, start: crate::open::Start, t: u64) -> crate::Gate {
    opened(open_with(f, start, at(t), |a| {
        a.compiled = vec![declaration(PAGES), declaration(INKS)];
        a.bodies = vec![Arc::new(PagesBody(PAGES)), Arc::new(PagesBody(INKS))];
    }))
}

fn with_pages(f: &Folders) -> crate::Gate {
    install_pages(opened_with_pages(f, crate::open::Start::OwnersKey, 1_000))
}

/// Installs `pages` and `inks` by the Owner's `pack.install` and brings them into force by the tick.
fn install_pages(mut gate: crate::Gate) -> crate::Gate {
    let me = owner(&gate);
    for (n, pack) in [PAGES, INKS].into_iter().enumerate() {
        done(call_raw(&mut gate, me, &format!("install {pack}"), "pack.install", declaration(pack).encode(), vault_place(), at(3_300 + n as u64)));
    }
    tick_quiet(&mut gate, 3_400, 8);
    gate
}

fn ask(gate: &mut crate::Gate, name: &str, verb: &str, ask: &Ask, ms: u64) -> crate::types::CallAnswer {
    let me = owner(gate);
    call(gate, me, name, verb, ask, home(), at(ms))
}

fn named(name: &str) -> Ask {
    Ask { name: name.into(), ..Ask::default() }
}

fn read(gate: &mut crate::Gate, name: &str, verb: &str, a: &Ask, ms: u64) -> Option<Seen> {
    done_as(ask(gate, name, verb, a, ms))
}

/// The key of the page's edit of the old door (its first save).
fn old_door_edit(gate: &crate::Gate, entity: EntityId) -> RowKey {
    let rows = gate.store.snapshot().scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored());
    rows.into_iter().map(|(key, _)| RowKey::new(core_memory::shapes::TABLE_DOCUMENT, key)).find(|key| core_memory::document_key_parts(key).is_some()).expect("the page's first save is an edit of the old door")
}

/// The door through the Gate: a pack edits its page, forks it, edits the fork and the head, and imports the fork;
/// the head holds both lines' words, a pinned version reads as it did, and all of it reads the same after a close
/// and a reopen. A text operation is a row the commit took as Memory's move made it.
#[test]
fn j3_a_pack_edits_forks_and_imports_a_page_through_the_gate_and_it_reads_the_same_after_a_reopen() {
    let f = Folders::new();
    let (first, head) = {
        let mut gate = with_pages(&f);
        done(ask(&mut gate, "put", "pages.put", &Ask { text: "grey cat".into(), ..named("p") }, 4_000));
        let first = read(&mut gate, "read the first save", "pages.read", &named("p"), 4_010).expect("the page reads");
        assert_eq!((first.text.as_str(), first.waiting.len(), first.skipped.len()), ("grey cat", 0, 0));
        let _: DocVersion = done_as(ask(&mut gate, "edit", "pages.edit", &Ask { text: " sat".into(), offset: 8, ..named("p") }, 4_100));
        let fork: Option<OpId> = done_as(ask(&mut gate, "fork", "pages.fork", &named("p"), 4_200));
        let _: DocVersion = done_as(ask(&mut gate, "edit the fork", "pages.edit", &Ask { text: "big ".into(), fork, offset: 0, ..named("p") }, 4_300));
        let _: DocVersion = done_as(ask(&mut gate, "edit the head", "pages.edit", &Ask { text: " down".into(), offset: 12, ..named("p") }, 4_400));
        let on_fork = read(&mut gate, "read the fork", "pages.read", &Ask { fork, ..named("p") }, 4_450).expect("the fork reads");
        assert_eq!(on_fork.text, "big grey cat sat", "the fork holds its own edit and not the head's later one");
        let _: DocVersion = done_as(ask(&mut gate, "import", "pages.import", &Ask { from_fork: fork, ..named("p") }, 4_500));
        let head = read(&mut gate, "read the head", "pages.read", &named("p"), 4_600).expect("the head reads");
        assert_eq!(head.text, "big grey cat sat down", "the import joins the fork's edit and the head's");
        let pinned = read(&mut gate, "read the first version", "pages.read", &Ask { at: Some(first.version.clone()), ..named("p") }, 4_700).expect("a pin reads");
        assert_eq!(pinned.text, "grey cat", "a pinned version reads as it did");
        (first, head)
    };
    let mut again = opened_with_pages(&f, crate::open::Start::NoRootYet, 5_000);
    assert_eq!(read(&mut again, "read the head after a reopen", "pages.read", &named("p"), 5_100), Some(head));
    let pinned = read(&mut again, "read the pin after a reopen", "pages.read", &Ask { at: Some(first.version.clone()), ..named("p") }, 5_200);
    assert_eq!(pinned.map(|seen| seen.text), Some("grey cat".to_string()));
}

/// Need DOCED-KIND: another pack writes a page of `pages` only by the power the page's kind admits: `inks.edit`
/// edits it (the door and the commit take it), `inks.fork` and `inks.import` are refused as a kind not theirs; and
/// a version of another entity is refused as one not shown.
#[test]
fn j3_another_pack_edits_a_page_only_by_the_power_its_kind_admits_and_imports_no_line_of_another_entity() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    done(ask(&mut gate, "put p", "pages.put", &Ask { text: "grey cat".into(), ..named("p") }, 4_000));
    done(ask(&mut gate, "put q", "pages.put", &Ask { text: "blue dog".into(), ..named("q") }, 4_010));
    let before = read(&mut gate, "read p", "pages.read", &named("p"), 4_020).expect("p reads");
    for verb in ["inks.fork", "inks.import"] {
        let (refusal, _) = refused(ask(&mut gate, verb, verb, &Ask { text: "ink".into(), ..named("p") }, 4_100));
        assert_eq!(refusal.word, core_memory::words::WRONG_SHAPE, "{verb}: {refusal}");
    }
    // A version of q's document handed for an import into p: q's version is of another entity, never p's line.
    let q_version = read(&mut gate, "read q", "pages.read", &named("q"), 4_200).expect("q reads").version;
    let (refusal, _) = refused(ask(&mut gate, "import q's version", "pages.import", &Ask { at: Some(q_version), ..named("p") }, 4_300));
    assert_eq!(refusal.word, core_memory::words::NOT_SHOWN, "{refusal}");
    assert_eq!(read(&mut gate, "read p again", "pages.read", &named("p"), 4_400), Some(before), "no refused move changed the page");
    // No other move of another pack's kind: a put of a page is refused.
    let (refusal, _) = refused(ask(&mut gate, "inks.put", "inks.put", &Ask { text: "a page of ink".into(), ..named("r") }, 4_450));
    assert_eq!(refusal.word, core_memory::words::WRONG_SHAPE, "{refusal}");
    // A record of the kind that admits `inks.keep` lands, by Memory's move.
    let note: RowKey = done_as(ask(&mut gate, "inks.keep", "inks.keep", &Ask { text: "a note in ink".into(), ..named("n") }, 4_460));
    assert_eq!(gate.store.snapshot().get(&note).map(|row| row.kind), Some(NOTE));
    let _: DocVersion = done_as(ask(&mut gate, "inks.edit", "inks.edit", &Ask { text: "inked ".into(), ..named("p") }, 4_500));
    assert_eq!(read(&mut gate, "read p inked", "pages.read", &named("p"), 4_600).map(|seen| seen.text), Some("inked grey cat".to_string()), "the admitted editor's change landed");
}

/// Need DOCED-KIND at the root (the second reading's HIGH and its MED): an editor the page's kind admits writes the
/// page only by the moves the kind admits, as Memory made them. Beside an admitted edit, the page's archive mark, a
/// seal of the page (an old-door edit drafted by hand under a sealed lineage) and a delete of the page's row are each
/// refused `gate.not_your_table`, and each page reads as before. Before the mend the seal landed and the mark landed;
/// the delete was refused by the bare-delete rule already, and stays so.
/// A record of the kind that admits `inks.keep` lands only as `put_record` made it: its row alone, or drafted again
/// at the sealed level beside the rest of the move, is refused.
#[test]
fn j3_an_admitted_editor_lands_no_archive_seal_or_delete_of_another_packs_page_beside_its_edit() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    let forged = ["inks.edit_seal", "inks.edit_delete", "inks.edit_archive"];
    let pages: Vec<String> = (0..forged.len()).map(|n| format!("p{n}")).collect();
    let mut before = Vec::new();
    for (n, name) in pages.iter().enumerate() {
        done(ask(&mut gate, &format!("put {name}"), "pages.put", &Ask { text: "grey cat".into(), ..named(name) }, 4_000 + n as u64 * 10));
        before.push(read(&mut gate, &format!("read {name}"), "pages.read", &named(name), 4_005 + n as u64 * 10).expect("the page reads"));
    }
    let word = |answer: crate::types::CallAnswer| match answer {
        crate::types::CallAnswer::Refused { refusal, .. } => refusal.word.to_string(),
        _ => "landed".to_string(),
    };
    // Each forgery on its own page, so that one which lands does not hide what the next one meets.
    let page_words: Vec<String> = forged.iter().zip(&pages).enumerate().map(|(n, (verb, name))| word(ask(&mut gate, verb, verb, &Ask { text: "inked ".into(), ..named(name) }, 4_100 + n as u64 * 10))).collect();
    // The note kind admits `inks.keep`: Memory's whole move lands; its record alone, or sealed by hand, does not.
    let kept = ["inks.keep_alone", "inks.keep_sealed"];
    let note_words: Vec<String> = kept.iter().enumerate().map(|(n, verb)| word(ask(&mut gate, verb, verb, &Ask { text: "a note in ink".into(), ..named(&format!("forged {n}")) }, 4_300 + n as u64 * 10))).collect();
    let not_yours = |n: usize| vec![core_gate_read::words::NOT_YOUR_TABLE.to_string(); n];
    assert_eq!((page_words, note_words), (not_yours(3), not_yours(2)), "the page's seal, delete and archive; the note alone and sealed");
    for (n, name) in pages.iter().enumerate() {
        assert!(!core_memory::is_archived(&gate.store.snapshot(), &core_memory::entity_key(page(name))), "no archive mark landed");
        assert_eq!(read(&mut gate, &format!("read {name} again"), "pages.read", &named(name), 4_400 + n as u64 * 10).as_ref(), Some(&before[n]), "{name} reads as before: nothing landed");
    }
    let note: RowKey = done_as(ask(&mut gate, "inks.keep", "inks.keep", &Ask { text: "a note in ink".into(), ..named("n") }, 4_500));
    let body: core_rows::memory::RecordBody = gate.store.snapshot().get(&note).and_then(|row| postcard::from_bytes(&row.body).ok()).expect("the note landed");
    assert_eq!(body.level, core_rows::scope::level::PRIVATE, "the note stands at the level Memory's move gave it");
}

/// Need DOCED-KIND at the root (the third run; both readings' HIGH): a row of a pack's OWN kind put by hand at the key
/// where another pack's row stands writes that other pack's row: `inks` puts a page of its own kind over a page of
/// `pages` alone, beside an admitted edit of that page and beside the page's archive mark, and a note of its own kind
/// over a note of `pages` alone, beside an admitted note and beside that note's archive mark. Each is refused
/// `gate.not_your_table`; each page and each note reads back as it was, and none is archived. On the base each landed:
/// the commit read the row's kind from the put alone and took the row as the pack's own.
#[test]
fn j3_a_packs_own_kind_put_over_another_packs_row_is_refused_alone_and_beside_an_admitted_move() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    let over_pages = ["inks.put_over", "inks.put_over_edit", "inks.put_over_archive"];
    let over_notes = ["inks.note_over", "inks.note_over_keep", "inks.note_over_archive"];
    let mut pages = Vec::new();
    let mut notes = Vec::new();
    for n in 0..3 {
        let name = format!("p{n}");
        done(ask(&mut gate, &format!("put {name}"), "pages.put", &Ask { text: "grey cat".into(), ..named(&name) }, 4_000 + n * 10));
        let seen = read(&mut gate, &format!("read {name}"), "pages.read", &named(&name), 4_005 + n * 10).expect("the page reads");
        let note: RowKey = done_as(ask(&mut gate, &format!("keep n{n}"), "pages.keep", &Ask { text: "a note of pages".into(), ..named(&format!("n{n}")) }, 4_100 + n * 10));
        let row = gate.store.snapshot().get(&note).map(|row| (row.kind, row.body)).expect("the note stands");
        pages.push((name, seen));
        notes.push((note, row));
    }
    let word = |answer: crate::types::CallAnswer| match answer {
        crate::types::CallAnswer::Refused { refusal, .. } => refusal.word.to_string(),
        _ => "landed".to_string(),
    };
    let page_words: Vec<String> = over_pages.iter().zip(&pages).enumerate().map(|(n, (verb, (name, _)))| word(ask(&mut gate, verb, verb, &named(name), 4_200 + n as u64 * 10))).collect();
    let note_words: Vec<String> = over_notes.iter().zip(&notes).enumerate().map(|(n, (verb, (key, _)))| word(ask(&mut gate, verb, verb, &Ask { key: Some(key.clone()), ..named(&format!("n{n}")) }, 4_300 + n as u64 * 10))).collect();
    let not_yours = vec![core_gate_read::words::NOT_YOUR_TABLE.to_string(); 3];
    assert_eq!((page_words, note_words), (not_yours.clone(), not_yours), "a page and a note of inks over pages' rows: alone, beside an admitted move, beside the archive mark");
    for (n, (name, seen)) in pages.iter().enumerate() {
        let key = core_memory::entity_key(page(name));
        assert_eq!(gate.store.snapshot().get(&key).map(|row| row.kind), Some(PAGE), "{name} stands as a page of pages");
        assert!(!core_memory::is_archived(&gate.store.snapshot(), &key), "{name} is not archived");
        assert_eq!(read(&mut gate, &format!("read {name} again"), "pages.read", &named(name), 4_400 + n as u64 * 10).as_ref(), Some(seen), "{name} reads as before");
    }
    for (key, row) in &notes {
        assert_eq!(gate.store.snapshot().get(key).map(|row| (row.kind, row.body)).as_ref(), Some(row), "the note stands as pages wrote it");
        assert!(!core_memory::is_archived(&gate.store.snapshot(), key), "the note is not archived");
    }
}

/// The third run's own reading (a squat): an entity of `inks`'s own kind put by hand at the key where `pages` will make
/// a page (nothing stands there yet, so it lands) does not block `pages`: its own `put_entity` keys the page from its
/// kind and the origin, so its move replaces the squat, and the page then reads as `pages` wrote it. Without the keyed
/// move the root rule refused `pages` at its own key.
#[test]
fn j3_an_entity_put_by_hand_at_a_key_another_pack_will_make_does_not_block_that_packs_own_move() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    done(ask(&mut gate, "squat a page", "inks.put_over", &named("later"), 4_000));
    assert_eq!(gate.store.snapshot().get(&core_memory::entity_key(page("later"))).map(|row| row.kind), Some(INK_PAGE), "the squat landed");
    done(ask(&mut gate, "put the page", "pages.put", &Ask { text: "grey cat".into(), ..named("later") }, 4_100));
    assert_eq!(gate.store.snapshot().get(&core_memory::entity_key(page("later"))).map(|row| row.kind), Some(PAGE));
    assert_eq!(read(&mut gate, "read the page", "pages.read", &named("later"), 4_200).map(|seen| seen.text), Some("grey cat".to_string()));
}

/// The count MED of reading 2 (the third run): Memory writes no row of the shared word counts since the index's fourth
/// pass, so no move holds a count step and a pack's body writes none: a count of the record table drafted by hand
/// beside an admitted note of `pages` and a note of `inks`'s own kind is refused, and no count row stands. The two
/// notes alone land. On the base the count landed: the batch named a row of its own in that table.
#[test]
fn j3_a_count_step_by_hand_beside_an_admitted_record_and_an_own_record_is_refused() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    let (refusal, _) = refused(ask(&mut gate, "keep with a count", "inks.keep_count", &named("c"), 4_000));
    assert_eq!(refusal.word, core_gate_read::words::NOT_YOUR_TABLE, "{refusal:?}");
    assert!(gate.store.snapshot().scan(&core_memory::index::TABLE_COUNT, b"").is_empty(), "no count row stands");
    done(ask(&mut gate, "keep beside an own note", "inks.keep_beside_own", &named("d"), 4_100));
    let records = gate.store.snapshot().scan(&core_rows::memory::TABLE_RECORD, b"");
    let kinds: Vec<Name> = records.into_iter().map(|(_, row)| row.kind).collect();
    assert!(kinds.contains(&NOTE) && kinds.contains(&INK_NOTE), "both notes landed: {kinds:?}");
}

/// Need DOCED-FORK-TEXT's door half and need G48's door (run J3): a fork opened with its first change in ONE batch
/// reads with that change while the head does not; a sheet's cell set through Memory's layout move reads back; another
/// pack's layout edit is refused at the door (no admission names a layout), and a layout operation drafted by hand
/// beside Memory's own is refused at the commit, the sheet unchanged.
#[test]
fn j3_a_fork_opens_with_its_first_change_and_a_sheets_layout_changes_only_by_memorys_move() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    done(ask(&mut gate, "put", "pages.put", &Ask { text: "grey cat".into(), ..named("p") }, 4_000));
    let fork: Option<OpId> = done_as(ask(&mut gate, "fork with a change", "pages.fork_edit", &Ask { text: "big ".into(), ..named("p") }, 4_100));
    assert!(fork.is_some(), "a fork was opened");
    let on_fork = read(&mut gate, "read the fork", "pages.read", &Ask { fork, ..named("p") }, 4_150).expect("the fork reads");
    assert_eq!(on_fork.text, "big grey cat", "the fork holds its first change");
    assert_eq!(read(&mut gate, "read the head", "pages.read", &named("p"), 4_160).map(|seen| seen.text), Some("grey cat".to_string()), "the head does not");
    done(ask(&mut gate, "put a sheet", "pages.sheet_put", &named("s"), 4_200));
    done(ask(&mut gate, "set the title", "pages.sheet_set", &Ask { text: "Q4".into(), ..named("s") }, 4_300));
    let cells = |gate: &mut crate::Gate, call: &str, ms: u64| -> std::collections::BTreeMap<String, String> { done_as(ask(gate, call, "pages.sheet_read", &named("s"), ms)) };
    assert_eq!(cells(&mut gate, "read the sheet", 4_400).get("title").map(String::as_str), Some("Q4"));
    let (refusal, _) = refused(ask(&mut gate, "inks.sheet_set", "inks.sheet_set", &Ask { text: "ink".into(), ..named("s") }, 4_500));
    assert_eq!(refusal.word, core_memory::words::WRONG_SHAPE, "{refusal}");
    let (refusal, _) = refused(ask(&mut gate, "pages.sheet_forge", "pages.sheet_forge", &Ask { text: "forged".into(), ..named("s") }, 4_600));
    assert_eq!(refusal.word, core_gate_read::words::NOT_MEMORYS_MOVE, "{refusal}");
    assert_eq!(cells(&mut gate, "read the sheet again", 4_700).get("title").map(String::as_str), Some("Q4"), "nothing of the forged batch landed");
}

/// A text operation enters only as Memory's move made it in this act: a hand-drafted one beside a real edit, and a
/// real one answered without the rest of its move's batch, are refused at the commit and the page is unchanged.
#[test]
fn j3_a_text_operation_drafted_by_hand_or_taken_out_of_its_move_is_refused_at_the_commit() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    done(ask(&mut gate, "put", "pages.put", &Ask { text: "grey cat".into(), ..named("p") }, 4_000));
    let before = read(&mut gate, "read", "pages.read", &named("p"), 4_010).expect("the page reads");
    for verb in ["pages.forge_beside", "pages.forge_alone"] {
        let (refusal, _) = refused(ask(&mut gate, verb, verb, &Ask { text: " sat".into(), offset: 8, ..named("p") }, 4_100));
        assert_eq!(refusal.word, core_gate_read::words::NOT_MEMORYS_MOVE, "{verb}: {refusal}");
    }
    assert_eq!(read(&mut gate, "read again", "pages.read", &named("p"), 4_200), Some(before), "no forged word landed");
}

/// The text line's pass 5 (HIGH) through the Gate: the Owner erases the old-door edit a page's text operations hang
/// on, and the erase's first commit purges that row. A pack's read still places every operation (none waits), holds
/// none of the erased words, and an old version that held the erased edit is missing, so neither a fork nor an
/// import at it brings the erased words back.
#[test]
fn j3_after_an_erase_purges_an_old_door_edit_a_packs_read_waits_on_nothing_and_no_old_version_brings_its_words_back() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    done(ask(&mut gate, "put", "pages.put", &Ask { text: "secret words".into(), ..named("p") }, 4_000));
    let old = read(&mut gate, "read the first save", "pages.read", &named("p"), 4_010).expect("the page reads").version;
    // Each operation is placed at the start, so none hangs on an erased character; each is caused by the version
    // that names the old door's edit.
    let _: DocVersion = done_as(ask(&mut gate, "edit 1", "pages.edit", &Ask { text: "kept ".into(), ..named("p") }, 4_100));
    let _: DocVersion = done_as(ask(&mut gate, "edit 2", "pages.edit", &Ask { text: "too ".into(), ..named("p") }, 4_200));
    let edit = old_door_edit(&gate, page("p"));
    let me = owner(&gate);
    let (held_id, _) = held(call(&mut gate, me, "erase the first save", "memory.erase", &edit, home(), at(4_300)));
    confirm_own(&mut gate, me, "his own confirm", &held_id, at(4_400));
    assert!(gate.store.snapshot().get(&edit).is_none(), "the erase's first commit purged the edit");
    let after = read(&mut gate, "read after the erase", "pages.read", &named("p"), 4_500).expect("the page still reads");
    assert!(after.waiting.is_empty(), "an operation waits on the purged edit: {after:?}");
    // The mark the pack's view hands for the purged edit says the key is kept out, and nothing of the erase's case.
    let mark: Option<core_memory::Mark> = done_as(ask(&mut gate, "the purged edit's mark", "pages.mark", &Ask { key: Some(edit.clone()), ..named("p") }, 4_510));
    assert!(matches!(&mark, Some(core_memory::Mark::Erased { case, detail: None, .. }) if *case == edit), "{mark:?}");
    assert_eq!((after.text.as_str(), after.skipped.len()), ("too kept ", 0), "{after:?}");
    // The core's own read of a document at a version says the same: nothing waits, nothing was skipped.
    let head_now = crate::core_body::part_a::memory::DocumentAt { document: DocumentId::head(page("p")), at: None };
    let seen: Option<crate::core_body::part_a::memory::DocumentSeen> = done_as(call(&mut gate, me, "the core's read", "memory.read_document_at", &head_now, home(), at(4_550)));
    assert_eq!(seen.map(|seen| (seen.text, seen.waiting.len(), seen.skipped.len())), Some(("too kept ".to_string(), 0, 0)));
    // A pin that held the erased edit reads none of its words (core-memory reads it as another text, not as missing:
    // the text line's pass 4, LOW), and a fork or an import at it brings none of them back.
    let pinned = read(&mut gate, "read the erased version", "pages.read", &Ask { at: Some(old.clone()), ..named("p") }, 4_600);
    assert!(pinned.as_ref().is_none_or(|seen| !seen.text.contains("secret")), "{pinned:?}");
    if let crate::types::CallAnswer::Done { output, .. } = ask(&mut gate, "fork at the erased version", "pages.fork", &Ask { at: Some(old.clone()), ..named("p") }, 4_700) {
        let fork: Option<OpId> = decode(&output);
        let on_fork = read(&mut gate, "read that fork", "pages.read", &Ask { fork, ..named("p") }, 4_750);
        assert!(on_fork.as_ref().is_none_or(|seen| !seen.text.contains("secret")), "{on_fork:?}");
    }
    let _ = ask(&mut gate, "import the erased version", "pages.import", &Ask { at: Some(old), ..named("p") }, 4_800);
    let head = read(&mut gate, "read the head at last", "pages.read", &named("p"), 4_900).expect("the page reads");
    assert!(!head.text.contains("secret"), "{head:?}");
    // No erased word stays in the word index.
    let found = |gate: &mut crate::Gate, word: &str, ms: u64| -> usize {
        let query = crate::core_body::part_a::memory::SearchQuery { words: Some(word.into()), vector: None, tables: vec![core_rows::memory::TABLE_ENTITY], limit: 0 };
        done_as::<Vec<crate::core_body::part_a::memory::SearchHit>>(call(gate, me, &format!("search {word}"), "memory.search", &query, home(), at(ms))).len()
    };
    assert_eq!(found(&mut gate, "secret", 5_000), 0, "an erased word is found by search");
}

/// Need G45: an accept by merge is ONE commit: the import's operation (the head's move), and the pack's row of that
/// move, whose lineage cites the revision the import just wrote in the same batch. Half an accept (the row without
/// the import) lands nothing, and a row that cites a revision no one wrote is refused as one not shown. The pack's
/// key of the import's operation is Memory's.
#[test]
fn j3_an_accept_lands_the_import_and_the_row_citing_its_revision_in_one_commit_and_half_an_accept_lands_nothing() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    for (n, name) in ["p", "q"].into_iter().enumerate() {
        let ms = 4_000 + 1_000 * n as u64;
        done(ask(&mut gate, &format!("put {name}"), "pages.put", &Ask { text: "grey cat".into(), ..named(name) }, ms));
        let fork: Option<OpId> = done_as(ask(&mut gate, &format!("fork {name}"), "pages.fork", &named(name), ms + 100));
        let _: DocVersion = done_as(ask(&mut gate, &format!("edit the fork of {name}"), "pages.edit", &Ask { text: "big ".into(), fork, ..named(name) }, ms + 200));
        let verb = if name == "p" { "pages.accept" } else { "pages.accept_half" };
        let answered = ask(&mut gate, verb, verb, &Ask { from_fork: fork, ..named(name) }, ms + 300);
        let row = RowKey::new(HEAD_MOVE, name.as_bytes().to_vec());
        let text = |gate: &mut crate::Gate| read(gate, &format!("read the head of {name}"), "pages.read", &named(name), ms + 400).expect("the head reads").text;
        if name == "p" {
            let (output, receipt) = done(answered);
            let version: DocVersion = decode(&output);
            let cited = core_rows::memory::document_op_key(page(name), version.heads[0]);
            assert_eq!(Some(cited.clone()), core_memory::text_ops::op_of_key(&cited).map(|(e, op)| core_memory::text_ops::op_key(e, op)), "the pack's key of an operation is Memory's");
            assert!(receipt.changed.contains(&cited) && receipt.changed.contains(&row), "the head's move and its row land in one commit: {:?}", receipt.changed);
            let lineage = core_memory::lineage_of(&gate.store.snapshot(), &row).expect("the row names its source");
            assert!(lineage.sources.contains_key(&cited), "the row cites the revision the import wrote");
            assert_eq!(text(&mut gate), "big grey cat");
        } else {
            let (refusal, _) = refused(answered);
            assert_eq!(refusal.word, core_memory::words::SOURCE_NOT_SHOWN, "{refusal}");
            assert!(gate.store.snapshot().get(&row).is_none(), "half an accept left its row");
            assert_eq!(text(&mut gate), "grey cat", "half an accept moved the head");
        }
    }
    let (refusal, _) = refused(ask(&mut gate, "cite no revision", "pages.cite_none", &named("p"), 7_000));
    assert_eq!(refusal.word, core_memory::words::SOURCE_NOT_SHOWN, "{refusal}");
    // The erase of the page reaches the row that cites its revision.
    let me = owner(&gate);
    let (held_id, _) = held(call(&mut gate, me, "erase p", "memory.erase", &RowKey::by_id(core_rows::memory::TABLE_ENTITY, page("p").0), home(), at(7_100)));
    confirm_own(&mut gate, me, "his own confirm", &held_id, at(7_200));
    tick_quiet(&mut gate, 7_300, 8);
    assert!(gate.store.snapshot().get(&RowKey::new(HEAD_MOVE, b"p".to_vec())).is_none(), "the row citing an erased revision stands");
}

/// The door of a pack's withdraw of a claim of a kind indexed by words: Memory's whole batch lands and the claim is
/// closed, with another claim that shares its words standing beside it.
#[test]
fn j3_a_pack_withdraws_a_claim_of_a_kind_indexed_by_words_with_memorys_own_batch() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    done(ask(&mut gate, "put", "pages.put", &Ask { text: "grey cat".into(), ..named("p") }, 4_000));
    // Two remarks that share their words: the withdraw of one writes each shared word's entry again.
    let key: RowKey = done_as(ask(&mut gate, "remark", "pages.remark", &Ask { text: "the cat naps by the stove all winter".into(), offset: 1, ..named("p") }, 4_100));
    let _: RowKey = done_as(ask(&mut gate, "remark again", "pages.remark", &Ask { text: "the cat naps by the stove all spring".into(), offset: 2, ..named("p") }, 4_150));
    done(ask(&mut gate, "unsay", "pages.unsay", &Ask { key: Some(key.clone()), ..named("p") }, 4_200));
    let claim = gate.store.snapshot().get(&key).and_then(|row| row.read::<core_rows::memory::ClaimBody>()).expect("the claim stays as history");
    assert!(!claim.believed_at(core_rows::scope::Moment(4_300)), "the withdrawn claim is no longer believed");
}

/// Need CASE-INDEX-STRIKE (the Gate's half; pack persona's reading): Memory's withdraw of a claim indexed by words may
/// delete an entry and put it again at the same key in ONE move. The commit takes the move's own steps as the move's,
/// and still finds a step a body added at a key the move wrote. Before the mend the move's own delete was "beside" it.
#[test]
fn j3_a_moves_own_delete_and_put_at_one_key_are_not_beside_it_and_a_step_by_hand_there_is() {
    let place = home();
    let claim = Draft::of(RowKey::new(core_rows::memory::TABLE_CLAIM, b"a claim".to_vec()), REMARK, place, &"closed");
    let posting = RowKey::new(Name::new("memory.index.words.posting"), b"a word".to_vec());
    let again = Draft::of(posting.clone(), Name::new("memory.index_entry"), place, &"the entry again");
    let made = Batch::new().put(claim).delete(posting.clone()).put(again);
    let memory = core_gate_read::view::MadeByMemory { moves: vec![made.clone()], ..Default::default() };
    assert_eq!(memory.touched_beside(&made), None, "the move's own steps at one key");
    let by_hand = made.put(Draft::of(posting, Name::new("memory.index_entry"), place, &"an entry by hand"));
    assert!(memory.touched_beside(&by_hand).is_some(), "a step by hand at a key the move wrote");
}

/// Need DOCED-KIND: a step of a move the door admitted for another pack's row is taken only where the batch holds that
/// move in its order: the move's own delete of an index entry moved after its put at that key (which would take out
/// the entry the move wrote) is no admitted step, nor is a step of a move the batch does not hold whole.
#[test]
fn j3_an_admitted_moves_steps_are_taken_only_in_the_moves_own_order() {
    let place = home();
    let op = Draft::of(core_memory::text_ops::op_key(page("p"), OpId::of(&[b"an edit"])), core_memory::text_ops::KIND_DOCUMENT_OP, place, &"an operation");
    let posting = RowKey::new(Name::new("memory.index.words.posting"), b"a word".to_vec());
    let again = Draft::of(posting.clone(), Name::new("memory.index_entry"), place, &"the entry again");
    let made = Batch::new().put(op.clone()).delete(posting.clone()).put(again.clone());
    let memory = core_gate_read::view::MadeByMemory { admitted: vec![made.clone()], ..Default::default() };
    assert!(memory.admitted_step(&Want::Put(again.clone()), &made), "the move as it made it");
    let reordered = Batch::new().put(op.clone()).put(again.clone()).delete(posting);
    assert!(!memory.admitted_step(&Want::Put(again), &reordered), "its delete moved after its put");
    assert!(!memory.admitted_step(&Want::Put(op.clone()), &Batch::new().put(op)), "the move not held whole");
}

/// The third run's LOWs at the door (reading 2): a layout is read only under the kind its entity is stored as (a page
/// read under the sheet's kind: Memory's read refuses it), and a text operation of another pack's page that a body
/// puts again by hand in its own batch is no source the door takes for a row of its own (refused at the door, before
/// the commit's rule); an admitted act of TWO moves (`inks.edit_two`, an edit of each of two pages of `pages`) lands
/// both edits in one commit.
#[test]
fn j3_the_door_reads_a_layout_only_under_the_stored_kind_and_takes_a_cited_operation_only_of_a_writable_document() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    done(ask(&mut gate, "put p", "pages.put", &Ask { text: "grey cat".into(), ..named("p") }, 4_000));
    done(ask(&mut gate, "put q", "pages.put", &Ask { text: "grey dog".into(), ..named("q") }, 4_010));
    let _: DocVersion = done_as(ask(&mut gate, "edit p", "pages.edit", &Ask { text: "big ".into(), ..named("p") }, 4_020));
    let (refusal, _) = refused(ask(&mut gate, "a page under the sheet's kind", "pages.sheet_read_page", &named("p"), 4_100));
    assert_eq!(refusal.word, core_memory::words::LAYOUT_MISMATCH, "{refusal:?}");
    let (refusal, _) = refused(ask(&mut gate, "cite a forged revision", "inks.cite_forged", &named("p"), 4_200));
    assert_eq!(refusal.word, core_memory::words::SOURCE_NOT_SHOWN, "{refusal:?}");
    assert!(gate.store.snapshot().scan(&INK_MOVE, b"").is_empty(), "no row cited the forged revision");
    let (_, receipt) = done(ask(&mut gate, "inks edits both", "inks.edit_two", &Ask { text: "q".into(), ..named("p") }, 4_300));
    assert_eq!(receipt.changed.iter().filter(|key| core_memory::text_ops::op_of_key(key).is_some()).count(), 2, "both admitted moves land in the one commit");
    assert_eq!(read(&mut gate, "read p", "pages.read", &named("p"), 4_400).map(|seen| seen.text), Some("one big grey cat".to_string()));
    assert_eq!(read(&mut gate, "read q", "pages.read", &named("q"), 4_500).map(|seen| seen.text), Some("two grey dog".to_string()));
}

/// Need G45: one act edits two pages and both edits land in ONE commit, each page indexed with its new words.
#[test]
fn j3_one_act_edits_two_pages_and_both_land_in_one_commit() {
    let f = Folders::new();
    let mut gate = with_pages(&f);
    done(ask(&mut gate, "put p", "pages.put", &Ask { text: "grey cat".into(), ..named("p") }, 4_000));
    done(ask(&mut gate, "put q", "pages.put", &Ask { text: "grey dog".into(), ..named("q") }, 4_010));
    let (_, receipt) = done(ask(&mut gate, "edit both", "pages.edit_two", &Ask { text: "q".into(), ..named("p") }, 4_100));
    let ops = receipt.changed.iter().filter(|key| core_memory::text_ops::op_of_key(key).is_some()).count();
    assert_eq!(ops, 2, "both operations land in the one commit: {:?}", receipt.changed);
    assert_eq!(read(&mut gate, "read p", "pages.read", &named("p"), 4_200).map(|seen| seen.text), Some("one grey cat".to_string()));
    assert_eq!(read(&mut gate, "read q", "pages.read", &named("q"), 4_300).map(|seen| seen.text), Some("two grey dog".to_string()));
    let me = owner(&gate);
    for (n, (word, name)) in [("cat", "p"), ("one", "p"), ("two", "q")].into_iter().enumerate() {
        let query = crate::core_body::part_a::memory::SearchQuery { words: Some(word.into()), vector: None, tables: vec![core_rows::memory::TABLE_ENTITY], limit: 0 };
        let hits: Vec<crate::core_body::part_a::memory::SearchHit> = done_as(call(&mut gate, me, &format!("search {word}"), "memory.search", &query, home(), at(4_400 + n as u64)));
        assert_eq!(hits.iter().map(|hit| hit.key.clone()).collect::<Vec<_>>(), vec![RowKey::by_id(core_rows::memory::TABLE_ENTITY, page(name).0)], "{word}");
    }
}

/// Need DOCED-KIND, the stored form: a kind that admits no other writer keeps the bytes it had before the field
/// (`writer_admission` is left out), and one that admits a writer reads back as declared.
#[test]
fn j3_a_kinds_writer_admission_is_left_out_when_empty_and_reads_back_when_declared() {
    let plain = KindDecl::new(PAGE, core_rows::memory::TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    let bytes = core_rows::form::encode(&plain).expect("a kind encodes");
    assert!(!bytes.windows(b"writer_admission".len()).any(|w| w == b"writer_admission"), "an empty admission is stored");
    let admitting = page_kind();
    let read: KindDecl = core_rows::form::decode(&core_rows::form::encode(&admitting).expect("a kind encodes")).expect("it reads back");
    assert_eq!(read, admitting);
    assert!(read.admits_writer(&INKS, &Name::new("inks.edit")) && !read.admits_writer(&INKS, &Name::new("inks.fork")) && !read.admits_writer(&PAGES, &Name::new("inks.edit")));
}
