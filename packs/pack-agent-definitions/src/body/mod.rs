//! The compiled body of the agent-definitions pack. Every entry is called by the Gate after it judged the power; it
//! answers output bytes and a `Batch`, and checks no permission. Rows of its own tables are cut to the call's place.

mod read;
mod write;

use crate::declaration::declaration;
use crate::forms::{Definition, VersionRef, version_origin};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The row of `agentdef.state`, one per definition: ids, numbers and states only (no word of the definition).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateRow {
    pub definition: Id,
    pub newest: u32,
    pub on: bool,
    pub retired: bool,
    pub forked_from: Option<VersionRef>,
}

/// The row of `agentdef.form`: one version's fields, with who saved it and when. Goes with the version's erase.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormRow {
    pub made: VersionRef,
    pub saved_by: Id,
    pub saved_at: Moment,
    pub fields: Definition,
}

/// The key of a definition's state row.
pub fn state_key(definition: &Id) -> RowKey {
    RowKey::by_id(kinds::TABLE_STATE, *definition)
}

/// The id of a version's entity.
pub fn version_id(made: &VersionRef) -> EntityId {
    EntityId::of(&[kinds::DEFINITION.as_str().as_bytes(), &version_origin(&made.definition, made.version)])
}

/// The key of a version's entity row.
pub fn version_key(made: &VersionRef) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, version_id(made).0)
}

/// The key of a version's form row: the entity's stored id, then `/form` (a row that goes with its erase).
pub fn form_key(made: &VersionRef) -> RowKey {
    let mut key = version_id(made).0.to_stored().to_vec();
    key.extend_from_slice(b"/form");
    RowKey::new(kinds::TABLE_FORM, key)
}

/// The compiled body. It holds its own declaration, so its kinds and the defaults of its keys come from the one
/// source the core carries the pack by.
#[derive(Clone, Debug)]
pub struct AgentDefinitionsBody {
    declaration: Declaration,
    pin: Pin,
}

impl AgentDefinitionsBody {
    pub fn new() -> AgentDefinitionsBody {
        let declaration = declaration();
        let pin = declaration.pin();
        AgentDefinitionsBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the body names only kinds its declaration declares")
    }

    fn args_of<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
    }
}

impl Default for AgentDefinitionsBody {
    fn default() -> Self {
        AgentDefinitionsBody::new()
    }
}

impl CompiledBody for AgentDefinitionsBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &verbs::SAVE {
            self.save(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::FORK {
            self.fork(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::SET_OFF || name == &verbs::SET_ON || name == &verbs::RETIRE {
            self.switch(name, cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::ADMIT {
            let _: crate::forms::AdmitArgs = self.args_of(name, cx, input)?;
            Err(not_built("an admit is People's invitation of an agent with its Grants; the invitation's, the accept's and the give's input forms are not reachable from a pack (CORE-CHANGE-REQUESTS.md, ADEF-NEW-2)"))
        } else if name == &verbs::GET {
            self.get(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::LIST {
            self.list(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::MADE_FROM {
            self.made_from(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::TAKE_FETCHED {
            self.take_fetched(cx, view, memory, self.args_of(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// The writer of an act's rows.
fn writer(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at }
}

/// A row of the pack's own table, as the call may see it: read through the view and cut to the call's place. A row
/// out of reach reads as one that is not there.
fn own_row(view: &dyn View, place: &Place, key: &RowKey) -> Option<Row> {
    view.get(key).filter(|row| row.place.is_inside(place))
}

fn stored<T: Serialize + DeserializeOwned>(row: &Row) -> Result<T, Refusal> {
    row.read_in_form().map_err(|_| Refusal::new(words::STORED_UNREADABLE, format!("a stored row of {} does not read as its form", row.kind)))
}

fn encoded<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms encode: every field is plain data")
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the agent-definitions pack has no entry {name}"))
}

fn no_such_definition(definition: &Id) -> Refusal {
    Refusal::new(words::NO_SUCH_DEFINITION, format!("no definition {} at the call's place", definition.short()))
}

fn not_built(why: &str) -> Refusal {
    Refusal::new(words::NOT_BUILT, why.to_string())
}
