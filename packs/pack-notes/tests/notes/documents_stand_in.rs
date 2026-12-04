//! A stand-in for the pack `document-editing` (pack name `documents`), which is not in the tree yet: a pack whose
//! two verbs carry that pack's published names and argument forms, so that the hook `notes.sealed_head` is run by
//! the real Gate before a real call. Its body keeps the name of every call that REACHED it and writes nothing.
// NAMES[document-editing]: `documents.edit` and `documents.write_whole` with `EditArgs` and `WriteWholeArgs`, copied
// field for field from the THIRD issue of its names. When that pack is in the tree, it takes this file's place as
// a dev-dependency and the same three calls go to its own verbs.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::document::{DocumentId, TextCursor, Version as TextVersion};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

pub const EDIT: Name = Name::new("documents.edit");
pub const WRITE_WHOLE: Name = Name::new("documents.write_whole");
const ROWS: Name = Name::new("documents.rows");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditArgs {
    pub document: DocumentId,
    pub edits: Vec<AnchoredEdit>,
    pub sources: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchoredEdit {
    pub placement: Placement,
    pub anchor: Anchor,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Placement {
    ReplaceQuotedSpan,
    InsertAfterAnchor,
    AppendToSection,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub document: DocumentId,
    pub version: TextVersion,
    pub from: TextCursor,
    pub to: TextCursor,
    pub quote: String,
    pub quote_hash: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteWholeArgs {
    pub entity: EntityId,
    pub base: Option<TextVersion>,
    pub text: String,
    pub proposal: Option<Id>,
    pub reason: Option<String>,
    pub sources: Vec<RowKey>,
}

/// An edit of one line of a document: one insert of a few words, with a source named, so every field is filled.
pub fn an_edit(document: DocumentId, source: RowKey) -> EditArgs {
    let anchor = Anchor { document, version: TextVersion::default(), from: TextCursor { after: None }, to: TextCursor { after: None }, quote: String::new(), quote_hash: [0; 32] };
    EditArgs { document, edits: vec![AnchoredEdit { placement: Placement::InsertAfterAnchor, anchor, text: "one more line".into() }], sources: vec![source] }
}

pub fn a_whole_text(entity: Id) -> WriteWholeArgs {
    WriteWholeArgs { entity: EntityId(entity), base: None, text: "all new".into(), proposal: Some(entity), reason: Some("a rewrite".into()), sources: Vec::new() }
}

/// The calls that reached the stand-in's body, in order.
pub type Reached = Arc<Mutex<Vec<Name>>>;

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("documents"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let write = |verb: Name, input: &'static str| VerbDecl::write(verb, Name::new(input), Name::new("documents.form.done"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.verbs = vec![write(EDIT, "documents.form.edit_args"), write(WRITE_WHOLE, "documents.form.write_whole_args")];
    d
}

pub struct Documents(Declaration, Reached);

pub fn body(reached: Reached) -> Documents {
    Documents(declaration(), reached)
}

impl CompiledBody for Documents {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        self.1.lock().expect("no test panics with the lock held").push(name.clone());
        Ok(Answer::default())
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
