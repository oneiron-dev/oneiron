//! One foreign page owner for the Gate, bundle, layout and JSON door tests.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::document::DocumentId;
use core_pack_api::layout::{DocumentCut, DocumentLayout};
use core_pack_api::rows::memory::{
    NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{DocumentForm, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use proofs_host::{Build, Vault};
use serde::{Deserialize, Serialize};

pub const PAGE: Name = Name::new("pages.page");
pub const CLOSED: Name = Name::new("pages.closed_page");
pub const TREE: Name = Name::new("pages.tree");
pub const CLOSED_TREE: Name = Name::new("pages.closed_tree");
pub const SHEET: Name = Name::new("pages.sheet");
pub const DECK: Name = Name::new("pages.deck");
const WRITE: Name = Name::new("pages.write");
pub const KEEP: Name = Name::new("pages.keep");
const ROWS: Name = Name::new("pages.rows");
const FORM: Name = Name::new("pages.form.any");
const UNREADABLE: Name = Name::new("pages.unreadable");

pub fn home() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("documents.real_vault_test"),
        &[b"home world"],
    ))
}

pub fn origin(name: &str) -> Vec<u8> {
    format!("page/{name}").into_bytes()
}

#[derive(Serialize, Deserialize)]
struct Page {
    kind: Name,
    name: String,
    text: String,
    sources: Vec<RowKey>,
}

pub fn write(
    v: &mut Vault,
    kind: Name,
    name: &str,
    text: &str,
    sources: Vec<RowKey>,
) -> DocumentId {
    let page = Page {
        kind,
        name: name.into(),
        text: text.into(),
        sources,
    };
    DocumentId::head(v.owner(WRITE, &page, home()))
}

pub fn build() -> Build {
    let mut d = Declaration::new(Name::new("pages"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let page = |name| {
        KindDecl::new(
            name,
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        )
    };
    let layout = |name, shape| page(name).laid_out_as(shape).keeping_frozen_versions();
    let open = |kind| KindDecl {
        writer_admission: vec![Name::new("documents")],
        ..kind
    };
    d.kinds = vec![
        open(page(PAGE)),
        page(CLOSED),
        open(layout(TREE, DocumentLayout::Tree)),
        layout(CLOSED_TREE, DocumentLayout::Tree),
        open(layout(SHEET, DocumentLayout::Map)),
        open(layout(DECK, DocumentLayout::MovableList)),
    ];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    d.verbs = [WRITE, KEEP]
        .map(|name| {
            VerbDecl::write(
                name,
                FORM,
                FORM,
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[ROWS],
            )
        })
        .into();
    d.words.error_words = vec![UNREADABLE];
    Build::default().with_pack(d.clone(), Pages(d))
}

pub fn install(build: Build) -> Vault {
    let packs = build.compiled.clone();
    let mut v = Vault::open(build);
    for decl in &packs {
        v.install(decl);
    }
    v
}

struct Pages(Declaration);

impl CompiledBody for Pages {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let unreadable =
            |_| Refusal::new(UNREADABLE, "the arguments do not read as the verb's form");
        let frame: ActInput = postcard::from_bytes(input).map_err(unreadable)?;
        let writer = Writer {
            id: cx.actor.id,
            class: WriterClass::Human,
        };
        let writer = WriteContext { writer, at: cx.at };
        let kind = |name| self.0.kinds.iter().find(|k| k.name == name).unwrap();
        let (output, batch) = if *name == KEEP {
            let (doc, cut): (DocumentId, DocumentCut) =
                postcard::from_bytes(&frame.args).map_err(unreadable)?;
            let (kept, batch) = core
                .memory()
                .freeze_cut(view, kind(TREE), &writer, doc, &cut)?;
            (postcard::to_allocvec(&kept), batch)
        } else {
            let page: Page = postcard::from_bytes(&frame.args).map_err(unreadable)?;
            let new = NewEntity {
                origin: origin(&page.name),
                place: cx.place,
                label: page.name,
                fields: Default::default(),
                level: level::PRIVATE,
                document: Some(page.text),
                source: Source::UserStated,
                written_from: page.sources,
            };
            let (id, batch) = core
                .memory()
                .put_entity(view, kind(page.kind), &writer, new)?;
            (postcard::to_allocvec(&id), batch)
        };
        Ok(Answer {
            output: output.unwrap(),
            batch,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}
