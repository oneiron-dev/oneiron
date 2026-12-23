//! Pages on two machines of one Owner. A page may be born with a text: that text is an edit of the old form, whose key
//! is the page, a number and its writer, and has no id of its own.

use super::{Device, Lab, OWNER, Pack, Rooting, declared, done, held, pack_of, writes};
use core_base::register::Name;
use core_checkin::Reply;
use core_decls::grant::powers;
use core_gate::core_body::part_a::memory::ERASE;
use core_gate::{CallAnswer, Gate, Receipt, ReceiptEnd};
use core_pack_api::Answer;
use core_rows::document::DocumentId;
use core_rows::layout::{CellValue, ContainerId, DocumentLayout, LayoutChange};
use core_rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_rows::scope::{Place, level};
use core_rows::store::{DocumentForm, KindDecl, RowKey, Shape};
use serde::Serialize;

const PAGES: Name = Name::new("pages");
const PAGE: Name = Name::new("pages.page");
/// Puts the page of a name, with a text where one is given: the name and the text.
pub const PUT_PAGE: Name = Name::new("pages.put");
/// Sets the title in a page's layout: the page's name and the title.
pub const TITLE_PAGE: Name = Name::new("pages.title");

/// A page: an entity with a text, whose words the index holds, laid out as a map.
fn page_kind() -> KindDecl {
    let shape = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    let mut kind = KindDecl::new(PAGE, TABLE_ENTITY, shape).laid_out_as(DocumentLayout::Map);
    kind.indexed.words = true;
    kind
}

/// The page of this name.
pub fn page(name: &str) -> EntityId {
    core_memory::entity_id(&PAGE, name.as_bytes())
}

/// The pack that keeps pages.
pub fn pages() -> Pack {
    let mut d = declared(PAGES, &[]);
    d.kinds = vec![page_kind()];
    d.verbs = vec![writes(&PAGES, &PUT_PAGE), writes(&PAGES, &TITLE_PAGE)];
    d.grant_asked.powers.extend([powers::WORK, powers::READ]);
    pack_of(d, |run| {
        let (name, text): (String, Option<String>) = run.args();
        let (memory, kind, view) = (run.core.memory(), page_kind(), run.view);
        let head = DocumentId::head(page(&name));
        let by = WriteContext {
            writer: Writer {
                id: run.cx.actor.id,
                class: WriterClass::Human,
            },
            at: run.cx.at,
        };
        let batch = if *run.verb == PUT_PAGE {
            let new = NewEntity {
                origin: name.into_bytes(),
                place: run.cx.place,
                label: "a page".into(),
                fields: Default::default(),
                level: level::PRIVATE,
                document: text,
                source: Source::UserStated,
                written_from: Vec::new(),
            };
            memory.put_entity(view, &kind, &by, new)?.1
        } else {
            let at = memory.read_layout(view, &kind, head, None, None)?.version;
            let title = vec![LayoutChange::Set {
                map: ContainerId::root(head.entity),
                name: "title".into(),
                value: text.map(CellValue::Value),
            }];
            let said = Source::UserStated;
            memory
                .edit_layout(view, &kind, &by, head, &at, title, said, &[])?
                .1
        };
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    })
}

/// The Owner's vault and a second machine of his with a full copy, both with the pack of pages.
pub struct Desks {
    pub lab: Lab,
    pub there: Gate,
}

/// One of the two machines of [`Desks`]: the vault's own, or the second.
#[derive(Clone, Copy, Debug)]
pub enum Desk {
    Here,
    There,
}

impl Desks {
    pub fn with_pages() -> Desks {
        let mut lab = Lab::open(Rooting::Rooted, vec![pages()]);
        let there = lab.pair_in_full_with_packs(&[pages()]);
        let mut desks = Desks { lab, there };
        desks.meet();
        desks
    }

    /// Both machines hold the same after it.
    pub fn meet(&mut self) {
        self.lab.exchange(&mut self.there);
    }

    pub fn call_at<T: Serialize>(
        &mut self,
        desk: Desk,
        who: Option<&Device>,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        match desk {
            Desk::Here => self.lab.call_at(who, verb, args, place),
            Desk::There => {
                let there = &mut self.there;
                self.lab.call_on_peer_at(there, who, verb, args, place)
            }
        }
    }

    /// The answers of the two machines to one call of `who`.
    pub fn both<T: Serialize>(
        &mut self,
        who: Option<&Device>,
        verb: Name,
        args: &T,
        place: Place,
    ) -> [(Vec<u8>, Receipt); 2] {
        [Desk::Here, Desk::There]
            .map(|desk| done(self.call_at(desk, who, verb.clone(), args, place)))
    }

    /// The Owner puts the page of this name on one of the two.
    pub fn put(&mut self, desk: Desk, name: &str, text: Option<&str>, place: Place) {
        done(self.call_at(desk, OWNER, PUT_PAGE, &(name, text), place));
    }

    /// The Owner erases a row here and says yes to it; the second machine takes the erase as the two meet, for this one
    /// has no path to it.
    pub fn erase(&mut self, row: &RowKey, place: Place) {
        let (ask, receipt) = held(self.lab.call_at(OWNER, ERASE, row, place));
        done(self.lab.answer(OWNER, ask, Reply::ApproveOnce));
        let receipts = self.lab.tick().receipts;
        let applied = |r: &Receipt| r.call == receipt.call && r.end == ReceiptEnd::Applied;
        assert!(receipts.iter().any(applied), "{receipts:?}");
        self.meet();
    }
}
