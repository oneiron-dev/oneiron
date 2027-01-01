use super::bench::home;
use crate::g1::{at, call, done, refused, with_packs};
use crate::laboratory::{Pack, declared, decode, done_as, encode, human_writer, pack_of, text_kind, writes};
use core_base::register::Name;
use core_decls::grant::powers;
use core_pack_api::Answer;
use core_rows::document::{DocumentId, OpId, TextChange, Version as DocVersion};
use core_rows::memory::Source;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View, Want};
use serde::{Deserialize, Serialize};

const PAGES: Name = Name::new("pages");
const PAGE: Name = Name::new("pages.page");
const INKS: Name = Name::new("inks");
const NOTE: Name = Name::new("pages.note");

fn editors() -> [Name; 4] { ["inks.edit", "inks.edit_archive", "inks.edit_seal", "inks.edit_delete"].map(Name::new) }
fn writers() -> [Name; 3] { ["inks.keep", "inks.keep_alone", "inks.keep_sealed"].map(Name::new) }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    text: String,
    version: DocVersion,
    waiting: Vec<OpId>,
    skipped: Vec<OpId>,
}

fn page_kind() -> KindDecl {
    let mut page = text_kind(PAGE);
    page.writer_admission = editors().to_vec();
    page
}

fn note_kind() -> KindDecl {
    let mut note = KindDecl::new(NOTE, core_rows::memory::TABLE_RECORD, Shape::Record);
    note.writer_admission = writers().to_vec();
    note
}

fn pack(name: Name) -> Pack {
    let mut d = declared(name.clone(), &[]);
    if name == PAGES {
        d = declared(PAGES, &[Name::new("pages.read")]);
        d.kinds = vec![page_kind(), note_kind()];
        d.verbs.push(writes(&PAGES, &Name::new("pages.put")));
    } else {
        d.verbs.extend(editors().into_iter().chain(writers()).map(|v| writes(&INKS, &v)));
    }
    d.grant_asked.powers.extend([powers::READ, powers::WORK]);
    pack_of(d, |run| {
        let (name, text): (String, String) = run.args();
        let (cx, view, memory) = (run.cx, run.view, run.core.memory());
        let writer = human_writer(cx);
        let head = DocumentId::head(core_memory::entity_id(&PAGE, name.as_bytes()));
        let verb = run.verb.as_str();
        let batch = match verb {
            "pages.put" => {
                let new = run.entity(name.into_bytes(), "a page", Some(text));
                memory.put_entity(view, &page_kind(), &writer, new)?.1
            }
            "pages.read" => {
                let read = memory.read_at(view, head, None).unwrap();
                return Ok(crate::laboratory::says(&Seen {
                    text: read.text, version: read.version, waiting: read.waiting, skipped: read.skipped,
                }));
            }
            "inks.keep" | "inks.keep_alone" | "inks.keep_sealed" => {
                let new = run.record(name.into_bytes(), text);
                let (id, mut batch) = memory.put_record(view, &note_kind(), &writer, new)?;
                let key = core_rows::memory::record_key(id);
                if verb != "inks.keep" {
                    let row = batch.wants.iter_mut().find_map(|w| match w {
                        Want::Put(d) if d.key == key => Some(d),
                        _ => None,
                    }).unwrap();
                    if verb == "inks.keep_alone" {
                        batch = Batch::new().put(row.clone());
                    } else {
                        let mut body: core_rows::memory::RecordBody = decode(&row.body);
                        body.level = core_rows::scope::level::SEALED;
                        *row = Draft::of(key.clone(), row.kind.clone(), row.place, &body);
                    }
                }
                return Ok(Answer { batch, output: encode(&key), ..Answer::default() });
            }
            _ => {
                let read = memory.read_at(view, head, None).unwrap();
                let change = TextChange { from: read.cursor(0), to: read.cursor(0), insert: text };
                let (_, edited) = memory.edit(view, &page_kind(), &writer, head, &read.version,
                    vec![change], Source::UserStated, &[])?;
                let page_key = core_memory::entity_key(head.entity);
                let beside = match verb {
                    "inks.edit" => Batch::new(),
                    "inks.edit_archive" => {
                        let archive = memory.archive(view, &writer, &page_key)?;
                        let mark = archive.wants.into_iter().find(|w| matches!(w, Want::Put(d) if d.key.table == core_memory::shapes::TABLE_ARCHIVED)).unwrap();
                        Batch { wants: vec![mark], ..Batch::new() }
                    }
                    "inks.edit_seal" => {
                        let key = core_memory::shapes::document_key(head.entity, 1_000_000, cx.actor.id);
                        let edit = core_memory::shapes::DocumentEdit { entity: head.entity, offset: 0, remove: 0, insert: String::new(), writer: writer.writer, source: Source::UserStated, follows: None };
                        let sealed = core_memory::lineage::Lineage { sealed: Some(core_memory::lineage::SealCause::SourceErased), ..Default::default() };
                        Batch::new().put(Draft::of(key.clone(), core_memory::shapes::KIND_DOCUMENT_EDIT, cx.place, &edit)).put(Draft::of(core_memory::lineage::lineage_key(&key), core_rows::memory::KIND_LINEAGE, cx.place, &sealed))
                    }
                    "inks.edit_delete" => Batch::new().delete(page_key),
                    _ => unreachable!("{verb}"),

                };
                edited.and(beside)
            }
        };
        Ok(Answer { batch, ..Answer::default() })
    })
}

#[test]
fn j3_an_admitted_editor_lands_no_archive_seal_or_delete_of_another_packs_page_beside_its_edit() {
    let dir = tempfile::tempdir().unwrap();
    let mut gate = with_packs(&dir, &[pack(PAGES), pack(INKS)]);
    let ask = |gate: &mut crate::Gate, verb: &str, name: &str, text: &str, ms| {
        call(gate, &format!("{verb} {ms}"), verb, &(name, text), home(), at(ms))
    };
    let read = |gate: &mut crate::Gate, name, ms| {
        done_as::<Seen>(ask(gate, "pages.read", name, "", ms))
    };
    for (n, verb) in editors().iter().enumerate() {
        let ms = 4_000 + n as u64 * 100;
        let name = verb.as_str();
        done(ask(&mut gate, "pages.put", name, "grey cat", ms));
        let before = read(&mut gate, name, ms + 10);
        let edit = ask(&mut gate, name, name, "inked ", ms + 20);
        let after = read(&mut gate, name, ms + 30);
        if name == "inks.edit" {
            done(edit);
            assert_eq!(after.text, "inked grey cat");
        } else {
            assert_eq!(refused(edit).word, core_gate_read::words::NOT_YOUR_TABLE, "{name}");
            assert_eq!(before, after, "{name}");
        }
        let row = core_memory::entity_key(core_memory::entity_id(&PAGE, name.as_bytes()));
        assert!(!core_memory::is_archived(&gate.store.snapshot(), &row));
    }
    for (n, verb) in writers().iter().enumerate() {
        let kept = ask(&mut gate, verb.as_str(), verb.as_str(), "a note in ink", 4_500 + n as u64 * 10);
        if verb.as_str() == "inks.keep" {
            let key: RowKey = done_as(kept);
            let body: core_rows::memory::RecordBody = decode(&gate.store.snapshot().get(&key).unwrap().body);
            assert_eq!(body.level, core_rows::scope::level::PRIVATE);
        } else {
            assert_eq!(refused(kept).word, core_gate_read::words::NOT_YOUR_TABLE, "{verb}");
        }
    }
}
