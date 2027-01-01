//! The board calls a shelf filler that can only read notes in its own view.

use crate::fixtures::{TEST, build};
pub use crate::fixtures::{home, note, run, step};
use crate::support::{answer, installed, probe};
use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::memory::{
    EntityId, Filter, KIND_ARCHIVE_MARK, KIND_LINEAGE, RecordBody, Source, TABLE_ENTITY,
    TABLE_RECORD,
};
use core_pack_api::rows::scope::{Place, Window};
use core_pack_api::rows::store::{DocumentForm, KindDecl, RowKey, Shape};
use core_pack_api::{BodyForm, CompiledBody, Declaration, VerbDecl, Version};
use pack_context_board::forms::{
    Cell, CellValue, Count, Frame, FrameRef, FrameSection, Part, SectionAnswer, SectionRequest,
    TypedRow, names as form,
};
use pack_context_board::forms::{PinArgs, Pinned};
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
    /// The notes its view gives at the call's place, each with its text, as the port's rules ask.
    Notes,
    /// The same rows, each offering a verb of ANOTHER pack: the board leaves the section out.
    VerbOfAnotherPack,
    /// One oversized cell can be previewed.
    OneLongText,
    /// Two previews overflow the row ceiling, leaving counts only.
    TwoLongTexts,
    /// The first of the notes so many times over, each time a row and a row that needs attention.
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

/// A stand-in pack that has pages, each an entity with a document of text, and no body: the Owner writes them with the
/// core's own verbs of Memory.
fn pages() -> Declaration {
    let text = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    let mut page = KindDecl::new(Name::new("pages.page"), TABLE_ENTITY, text);
    page.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let mut d = Declaration::new(Name::new("pages"), Version::new(0, 1, 0));
    d.kinds = vec![page];
    d
}

pub fn vault_with_pages() -> Vault {
    installed(build(pack_context_board::body()).with_declaration(pages()))
}

/// The Owner puts a page with no words yet at home, named by the act that puts it; its row.
pub fn page(vault: &mut Vault, label: &str) -> RowKey {
    let page = crate::memory::entity(Name::new("pages.page"), "", label);
    vault.owner_at(PUT_ENTITY, &page, home())
}

/// The Owner writes `words` into a page after its first `offset` characters, from the rows `written_from`.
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

/// The tables, each with its kind, whose stored rows hold `value` in a body or a key; the vault is opened again.
pub fn holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let tables = vault.tables_holding(value);
    vault.reopen();
    tables
}
