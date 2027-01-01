//! The board calls a shelf filler that can only read notes in its own view.

use crate::fixtures::{TEST, build};
pub use crate::fixtures::{home, note, run, step};
use crate::support::{answer, installed, probe};
use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers;
use core_pack_api::definition::Edit;
use core_pack_api::rows::memory::{
    EntityId, Filter, KIND_ARCHIVE_MARK, KIND_LINEAGE, RecordBody, Source, TABLE_ENTITY,
    TABLE_RECORD,
};
use core_pack_api::rows::scope::{Place, Window};
use core_pack_api::rows::store::{DocumentForm, KindDecl, RowKey, Shape};
use core_pack_api::{BodyForm, CompiledBody, Declaration, VerbDecl, Version};
use pack_context_board::forms::{
    BuildArgs, BuildCall, Cell, CellValue, Count, Derivation, Frame, FrameAnswer, FrameLine,
    FrameRef, FrameSection, LayoutCall, LayoutEdits, Part, PinArgs, Pinned, SectionAnswer,
    SectionRequest, Select, TypedRow, ViewAsked, ViewEdits, names as form,
};
use pack_context_board::port;
use proofs_host::Vault;

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

pub fn third_world() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a third world"]))
}

/// Section keys are the names of the packs that fill them.
pub const SHELF: Name = Name::new("shelf");
pub const LEDGE: Name = Name::new("ledge");

fn under(pack: &Name, last: &str) -> Name {
    Name::parse(&format!("{pack}.{last}")).expect("a name under the pack's own")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fills {
    Notes,
    VerbOfAnotherPack,
    /// One oversized cell can be previewed.
    OneLongText,
    /// Two previews overflow the row ceiling, leaving counts only.
    TwoLongTexts,
    OneNoteTimes(usize),
    Refuses,
}

pub fn shelf(pack: Name, fills: Fills, kind: Name) -> (Declaration, impl CompiledBody) {
    let entry = under(&pack, "board_section");
    let open = under(&pack, "open");
    let form = under(&pack, "form.open");
    let mut d = Declaration::new(pack.clone(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let fill = VerbDecl::read(entry.clone(), form::SECTION_REQUEST, form::SECTION_ANSWER)
        .filling(port::SECTION, port::FILL);
    d.verbs = vec![fill, VerbDecl::read(open.clone(), form.clone(), form)];
    d.ports_filled = vec![port::SECTION];
    d.grant_asked.powers = [entry, powers::READ].into_iter().collect();
    let refuses = under(&pack, "refuses");
    d.words.error_words = vec![refuses.clone()];
    let body = probe(&d, move |call| {
        if fills == Fills::Refuses {
            return Err(Refusal::new(refuses.clone(), "the stand-in filler refuses"));
        }
        let request: SectionRequest = call.args();
        let query = request
            .message
            .as_deref()
            .and_then(|s| s.split_whitespace().last())
            .map(|word| word.trim_end_matches('?'))
            .filter(|word| !word.is_empty());
        let filter = Filter {
            kinds: vec![kind.clone()],
            inside: Some(call.cx.place),
            written: Window::ALWAYS,
        };
        let records = call
            .core
            .memory()
            .read_rows(call.view, &TABLE_RECORD, &filter, 0);
        let mut notes: Vec<_> = records
            .into_iter()
            .filter_map(|seen| {
                let text = seen.row.read::<RecordBody>().unwrap().text;
                let include =
                    request.part == Part::State || query.is_some_and(|q| text.contains(q));
                include.then_some((seen.key, text))
            })
            .collect();
        let attention = if let Fills::OneNoteTimes(times) = fills {
            notes = notes.into_iter().take(1).cycle().take(times).collect();
            notes.iter().map(|(key, _)| key.clone()).collect()
        } else {
            vec![]
        };
        let verb = match fills {
            Fills::VerbOfAnotherPack => Name::new("notes.note.archive"),
            _ => open.clone(),
        };
        let total = notes.len() as u64;
        let rows = notes
            .into_iter()
            .take(request.rows_max as usize)
            .map(|(key, mut text)| {
                if matches!(fills, Fills::OneLongText | Fills::TwoLongTexts) {
                    text.push(' ');
                    text.push_str(&"x".repeat(20_000));
                }
                let value = CellValue::Text(text);
                let mut cells = vec![Cell {
                    label: "text".into(),
                    value,
                }];
                if fills == Fills::TwoLongTexts {
                    cells.push(Cell {
                        label: "more".into(),
                        value: cells[0].value.clone(),
                    });
                }
                TypedRow {
                    key,
                    cells,
                    verbs: vec![verb.clone()],
                    pinned: false,
                }
            })
            .collect();
        let section = SectionAnswer {
            rows,
            total,
            counts: vec![Count {
                label: "open".into(),
                count: total,
                rows: attention,
            }],
        };
        Ok(answer(&section))
    });
    (d, body)
}

pub fn vault(fillers: &[(Name, Fills)]) -> Vault {
    let mut build = build(pack_context_board::body());
    for (pack, fills) in fillers {
        let (declaration, body) = shelf(pack.clone(), *fills, proofs_test_client::kinds::NOTE);
        build = build.with_pack(declaration, body);
    }
    installed(build)
}

pub fn vault_with_pages() -> Vault {
    let text = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    let mut page = KindDecl::new(Name::new("pages.page"), TABLE_ENTITY, text);
    page.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let mut d = Declaration::new(Name::new("pages"), Version::new(0, 1, 0));
    d.kinds = vec![page];
    installed(build(pack_context_board::body()).with_declaration(d))
}

pub fn page(vault: &mut Vault, label: &str) -> RowKey {
    let page = crate::memory::entity(Name::new("pages.page"), "", label);
    vault.owner_at(PUT_ENTITY, &page, home())
}

pub fn writes(
    vault: &mut Vault,
    page: &RowKey,
    offset: usize,
    words: &str,
    written_from: &[RowKey],
) {
    let edit = EditDocumentInput {
        entity: EntityId(Id::from_stored(&page.key).expect("an entity's key is its id")),
        offset,
        remove: 0,
        insert: words.into(),
        source: Source::UserStated,
        written_from: written_from.to_vec(),
    };
    let _: RowKey = vault.owner_at(EDIT_DOCUMENT, &edit, home());
}

pub fn pin(vault: &mut Vault, row: &RowKey, reason: &str, place: Place) {
    let pin = PinArgs {
        row: row.clone(),
        reason: reason.into(),
    };
    let _: Pinned = vault.owner(pack_context_board::verbs::PIN_PUT, &pin, place);
}

pub fn handle(row: &RowKey) -> String {
    let purpose = Purpose::new("board.row.handle");
    Id::of(purpose, &[row.table.as_str().as_bytes(), &row.key]).short()
}

pub fn kept(frame: &Frame) -> FrameRef {
    FrameRef {
        run: run(),
        frame: frame.frame.expect("a kept frame"),
    }
}

#[track_caller]
pub fn section<'a>(frame: &'a Frame, key: &str) -> &'a FrameSection {
    frame
        .sections
        .iter()
        .find(|s| s.key == key)
        .unwrap_or_else(|| panic!("missing {key} in {frame:?}"))
}

#[track_caller]
pub fn only_pin<'a>(frame: &'a Frame, row: &RowKey) -> &'a FrameLine {
    let pins = section(frame, "pins");
    assert_eq!((pins.total, pins.lines.len()), (1, 1));
    assert_eq!(pins.lines[0].row.as_ref(), Some(row));
    &pins.lines[0]
}

pub fn drop_frame(vault: &mut Vault, frame: &FrameRef) {
    use pack_context_board::verbs::FRAME_DROP;
    let answer = vault.owner_answer(FRAME_DROP, frame, home());
    vault.done_or_confirmed(answer, &FRAME_DROP);
}

pub fn lines(frame: &Frame) -> Vec<String> {
    frame
        .sections
        .iter()
        .flat_map(|section| section.lines.iter().map(|line| line.text.clone()))
        .collect()
}

pub fn rows_in(vault: &mut Vault, table: &Name) -> usize {
    vault
        .rows_and_reopen()
        .iter()
        .filter(|(key, _)| &key.table == table)
        .count()
}

pub fn turn_step(name: &str, turn: &RowKey, filler: Option<Name>) -> BuildArgs {
    BuildArgs {
        turn: Some(turn.clone()),
        ..step(name, Part::State, filler)
    }
}

pub fn turn_edits(edits: Vec<Edit>) -> LayoutCall {
    LayoutCall {
        plain: LayoutEdits { edits: Vec::new() },
        view: Some(ViewEdits {
            select: Select::Turn,
            edits,
        }),
    }
}

pub fn explained(plain: BuildArgs) -> BuildCall {
    BuildCall {
        plain,
        view: Some(ViewAsked {
            explain: true,
            ..ViewAsked::default()
        }),
    }
}

#[track_caller]
pub fn derivation(answer: &FrameAnswer) -> &Derivation {
    answer
        .view
        .as_ref()
        .and_then(|view| view.derivation.as_ref())
        .expect("asked why")
}
