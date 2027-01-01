//! The compiled body of the notes pack. Every entry is called by the Gate with one context, a view of one moment
//! and the input's frame, and answers with output bytes and a batch. The power was judged before the body runs:
//! the body checks none. What a reader may see is the view's to decide; the body cuts to the call's place, and
//! keeps a locked note (one put for its writer alone) from every reader but its writer.

mod carry_fields;
mod collab;
pub(crate) mod fills;
pub(crate) mod hooks;
mod jobs;
mod kinds;
pub(crate) mod note;
pub(crate) mod pad;
mod project_kind;
pub(crate) mod reads;
mod relay;
mod writes;

use crate::declaration::declaration;
use crate::note_kinds::KindDefaults;
use crate::{jobs as job, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Axis;
use core_pack_api::rows::store::{Batch, KindDecl, RowIndex, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, MadeOn, Pin,
    read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::cell::RefCell;
use std::collections::HashMap;

/// The compiled body. It holds its own declaration, so its kinds and its verbs are read from the one source the
/// core carries the pack by.
#[derive(Clone, Debug)]
pub struct NotesBody {
    declaration: Declaration,
    pin: Pin,
}

/// What every entry is handed.
pub(crate) struct Act<'a> {
    pub body: &'a NotesBody,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
    /// Per-act memoization of `kind_in_force(kind, place)` keyed by `(kind, world, project)`:
    /// avoids repeating 4-12 storage `view.get` + `setting_at_row` lookups on every note of a list, find or job sweep.
    pub(crate) kind_cache: RefCell<HashMap<(String, Id, Axis), Option<KindDefaults>>>,
}

impl Act<'_> {
    /// The proved writer of this act, as Memory's content trust reads it; a Memory made for no act: the actor, as outside.
    pub fn writer(&self) -> Writer {
        self.core.memory().writer().unwrap_or(Writer {
            id: self.cx.actor.id,
            class: WriterClass::Outside,
        })
    }

    pub fn write_context(&self) -> WriteContext {
        WriteContext { writer: self.writer(), at: self.cx.at }
    }

    pub fn kind(&self, name: &Name) -> &KindDecl {
        self.body.declaration.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    /// A whole-number Setting from the values in force the Gate handed in; `None` where it is unset or no number.
    pub fn setting_int(&self, key: &Name) -> Option<i64> {
        self.cx.settings.get(key).and_then(|value| value.as_int())
    }

    /// A count from a Setting: the key's value in force, or its default; never under 0.
    pub fn setting_count(&self, key: &Name) -> usize {
        let default = self.body.declaration.keys.iter().find(|k| &k.name == key).and_then(|k| k.default.as_int());
        usize::try_from(self.setting_int(key).or(default).unwrap_or(0).max(0)).unwrap_or(usize::MAX)
    }
}

impl NotesBody {
    pub fn new() -> NotesBody {
        let declaration = declaration();
        let pin = declaration.pin();
        NotesBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    fn args_of<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
    }
}

impl Default for NotesBody {
    fn default() -> NotesBody {
        NotesBody::new()
    }
}

impl CompiledBody for NotesBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let act = Act {
            body: self,
            cx,
            view,
            core,
            kind_cache: RefCell::new(HashMap::new()),
        };
        macro_rules! with_args {
            ($entry:path) => {
                $entry(&act, self.args_of(name, cx, input)?)
            };
        }
        match name {
            n if n == &verbs::RELAY_STOP => relay::stop(&act, input),
            n if n == &verbs::CREATE => with_args!(writes::create),
            n if n == &verbs::EDIT => with_args!(writes::edit),
            n if n == &verbs::SEAL => with_args!(writes::seal),
            n if n == &verbs::APPROVE => with_args!(writes::approve),
            n if n == &verbs::ARCHIVE => with_args!(writes::archive),
            n if n == &verbs::RESTORE => with_args!(writes::restore),
            n if n == &verbs::CITE => with_args!(writes::cite),
            n if n == &verbs::UNCITE => with_args!(writes::uncite),
            n if n == &verbs::REVIEW_RECORD => with_args!(writes::review_record),
            n if n == &verbs::BRIEF_VIEW || n == &verbs::CITATIONS => {
                with_args!(reads::brief_view)
            }
            n if n == &verbs::ARCHIVED_VIEW => with_args!(reads::archived_view),
            n if n == &verbs::DIARY_READ => with_args!(reads::diary_read),
            n if n == &verbs::LOCKED_ACCESS_RECORD => with_args!(reads::locked_access_record),
            n if n == &verbs::DIARY_READS => with_args!(reads::diary_reads),
            n if n == &verbs::DIARY_CLEAR_READS => with_args!(writes::diary_clear_reads),
            n if n == &verbs::REVIEW_NEXT => with_args!(reads::review_next),
            n if n == &verbs::LIST => with_args!(reads::list),
            n if n == &verbs::FIND => with_args!(reads::find),
            n if n == &verbs::KIND_REGISTER => with_args!(kinds::register),
            n if n == &verbs::KIND_ARCHIVE => with_args!(kinds::archive),
            n if n == &verbs::KIND_LIST || n == &verbs::KINDS => kinds::list(&act),
            n if n == &verbs::PAD_OPEN => with_args!(pad::open),
            n if n == &verbs::PAD_LINE => with_args!(pad::line),
            n if n == &verbs::PAD_MARK => with_args!(pad::mark),
            n if n == &verbs::PAD_RECALL => with_args!(pad::recall),
            n if n == &verbs::BOARD_SECTION => with_args!(pad::board_section),
            n if n == &verbs::ARTIFACT_VERSIONS => with_args!(fills::versions),
            n if n == &verbs::ARTIFACT_UNITS => with_args!(fills::units),
            n if n == &verbs::ARTIFACT_CARRY => with_args!(fills::carry),
            n if n == &verbs::ARTIFACT_FILE => with_args!(fills::file),
            n if n == &verbs::ARTIFACT_PIN => with_args!(fills::pin),
            n if n == &verbs::EDIT_REQUEST => with_args!(collab::edit_request),
            n if n == &verbs::EDIT_REQUEST_READ => with_args!(collab::edit_request_read),
            n if n == &verbs::EDIT_REQUEST_LIST => with_args!(collab::edit_request_list),
            n if n == &verbs::EDIT_REQUEST_ANSWER => with_args!(collab::edit_request_answer),
            n if n == &verbs::EDIT_REQUEST_APPLY => with_args!(collab::edit_request_apply),
            n if n == &verbs::SUGGEST => with_args!(collab::suggest),
            n if n == &verbs::SUGGESTION_LIST => with_args!(collab::suggestion_list),
            n if n == &verbs::SUGGESTION_ACCEPT => with_args!(collab::suggestion_accept),
            n if n == &verbs::SUGGESTION_REJECT => with_args!(collab::suggestion_reject),
            n if n == &verbs::SUGGESTION_WITHDRAW => with_args!(collab::suggestion_withdraw),
            n if n == &verbs::HEAD_READ => with_args!(collab::head_read),
            n if n == &verbs::ATTACHMENT_VIEW => with_args!(collab::attachment_view),
            n if n == &verbs::TOMBSTONE_PROPOSED => jobs::proposed(&act),
            n if n == &job::AGE => jobs::age(&act, input),
            n if n == &job::TOMBSTONE_REVIEW => jobs::tombstone_review(&act, input),
            _ => Err(no_such_entry(name)),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook != &crate::HOOK_SEALED_HEAD {
            return Err(no_such_entry(hook));
        }
        Ok(vec![hooks::sealed_head(view, point)])
    }

    fn made_on(&self, verb: &Name, args: &[u8]) -> Option<MadeOn> {
        if verb != &verbs::APPROVE {
            return None;
        }
        let (named, rest) = postcard::take_from_bytes::<crate::forms::NoteNamed>(args).ok()?;
        if !rest.is_empty() {
            return None;
        }
        Some(MadeOn {
            read: verbs::LIST,
            rows: vec![note::note_key(named.note)],
        })
    }

    fn row_indexes(&self) -> Vec<RowIndex> {
        vec![jobs::AGED_BY_PRIVACY, reads::READ_RECORD_BY_NOTE]
    }
}

pub(crate) fn read<T: Serialize>(output: &T) -> Result<Answer, Refusal> {
    wrote(output, Batch::new())
}

/// A write's answer: ids, counts and states, never words; and the batch.
pub(crate) fn wrote<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("an output form encodes: every field is plain data"), batch, ..Answer::default() })
}

pub(crate) fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the notes pack has no verb, job or hook {name}"))
}

pub(crate) fn no_such_note() -> Refusal {
    Refusal::new(words::NO_SUCH_NOTE, "no note with that id is shown at this place")
}

pub(crate) fn by_rule(why: &str) -> Refusal {
    Refusal::new(words::REFUSED_BY_RULE, why)
}
