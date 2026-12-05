//! A small test pack in the place of a pack that OWNS entities with a text document (as `notes` does): one kind,
//! one verb that puts a page with its first text. The documents pack edits what such a pack owns.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{DocumentForm, KindDecl, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("pages");
pub const PAGE: Name = Name::new("pages.page");
pub const WRITE: Name = Name::new("pages.write");
const ROWS: Name = Name::new("pages.rows");
const FORM: Name = Name::new("pages.form.any");
const UNREADABLE: Name = Name::new("pages.unreadable");

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PageArgs {
    pub name: String,
    pub text: String,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(PAGE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) })];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = vec![VerbDecl::write(WRITE, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS])];
    d.words.error_words = vec![UNREADABLE];
    d
}

#[derive(Clone, Debug)]
pub struct PagesBody(Declaration);

pub fn body() -> PagesBody {
    PagesBody(declaration())
}

impl CompiledBody for PagesBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the arguments do not read as the verb's form");
        let page: PageArgs = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())?;
        let new = NewEntity { origin: format!("page/{}", page.name).into_bytes(), place: cx.place, label: page.name, fields: Default::default(), level: level::PRIVATE, document: Some(page.text), source: Source::UserStated, written_from: Vec::new() };
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
        let (EntityId(id), batch) = core.memory().put_entity(view, &self.0.kinds[0], &writer, new)?;
        Ok(Answer { output: postcard::to_allocvec::<Id>(&id).expect("plain data"), batch, ..Answer::default() })
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
