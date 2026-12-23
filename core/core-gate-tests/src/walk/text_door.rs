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
                let new = core_rows::memory::NewRecord {
                    place: cx.place,
                    text: ask.text.clone(),
                    fields: Default::default(),
                    source: Source::UserStated,
                    level: core_rows::scope::level::PRIVATE,
                    written_from: Vec::new(),
                    origin: ask.name.clone().into_bytes(),
                    occurred: None,
                };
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
                let new = core_rows::memory::NewRecord {
                    place: cx.place,
                    text: ask.text.clone(),
                    fields: Default::default(),
                    source: Source::UserStated,
                    level: core_rows::scope::level::PRIVATE,
                    written_from: Vec::new(),
                    origin: ask.name.clone().into_bytes(),
                    occurred: None,
                };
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
                    let new = core_rows::memory::NewRecord {
                        place: cx.place,
                        text: "a note of ink".into(),
                        fields: Default::default(),
                        source: Source::UserStated,
                        level: core_rows::scope::level::PRIVATE,
                        written_from: Vec::new(),
                        origin: b"origin 8".to_vec(),
                        occurred: None,
                    };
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
                        let new = core_rows::memory::NewRecord {
                            place: cx.place,
                            text: "a note in ink".into(),
                            fields: Default::default(),
                            source: Source::UserStated,
                            level: core_rows::scope::level::PRIVATE,
                            written_from: Vec::new(),
                            origin: b"kept beside".to_vec(),
                            occurred: None,
                        };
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
                let note = |origin: &str| core_rows::memory::NewRecord {
                    place: cx.place,
                    text: "a note".into(),
                    fields: Default::default(),
                    source: Source::UserStated,
                    level: core_rows::scope::level::PRIVATE,
                    written_from: Vec::new(),
                    origin: origin.as_bytes().to_vec(),
                    occurred: None,
                };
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
