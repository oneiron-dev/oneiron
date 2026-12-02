//! A pack of the tests' own: pages, each an entity with a text document that can be written again. It stands for
//! any pack whose rows a lens shows and a reference points into; it has one write verb.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::memory::{EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{DocumentForm, KindDecl, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("pages");
pub const PAGE: Name = Name::new("pages.page");
pub const WRITE: Name = Name::new("pages.page.write");
const EFFECT: Name = Name::new("pages.rows");
const UNREADABLE: Name = Name::new("pages.unreadable");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub name: String,
    pub text: String,
    /// The sensitivity level the page is written at.
    pub level: u8,
}

fn page_kind() -> KindDecl {
    let mut page = KindDecl::new(PAGE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    page.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    page
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![page_kind()];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    d.verbs = vec![VerbDecl::write(WRITE, Name::new("pages.form.page"), Name::new("pages.form.id"), classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT])];
    d.words.error_words = vec![UNREADABLE];
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![WRITE] }];
    d
}

pub struct PagesBody;

impl CompiledBody for PagesBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the arguments do not read as a page");
        let page: Page = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())?;
        let new = NewEntity { origin: format!("page/{}", page.name).into_bytes(), place: cx.place, label: page.name, fields: Default::default(), level: page.level, document: Some(page.text), source: Source::UserStated, written_from: Vec::new() };
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
        let (EntityId(id), batch) = core.memory().put_entity(view, &page_kind(), &writer, new)?;
        Ok(Answer { output: postcard::to_allocvec::<Id>(&id).expect("an id encodes"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
