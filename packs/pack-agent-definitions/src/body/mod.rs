//! The compiled body of the agent-definitions pack. Every entry is called by the Gate after it judged the power; it
//! answers output bytes and a `Batch`. Rows of its own tables are cut to the call's place for a read; a write is
//! called at the definition's own place and lands there (the chief's rule 4: an act stays where it was judged).

mod read;
mod write;

use crate::declaration::declaration;
use crate::forms::{Bound, DialValue, SkillRef, VersionRef, version_origin};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    EntityId, MemoryCalls, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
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

/// The row of `agentdef.form`: one version's references, with who saved it and when. No word of content: the name
/// is the entity's label, the description, voice and persona hole its fields, the instructions its document. Goes
/// with the version's erase.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormRow {
    pub made: VersionRef,
    pub saved_by: Id,
    pub saved_at: Moment,
    pub references: References,
}

/// The fields of a version that are references, not content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct References {
    pub skills: Vec<SkillRef>,
    pub connectors: Vec<String>,
    pub models: Vec<String>,
    pub seat: Option<Name>,
    pub bound: Bound,
    pub dials: Vec<DialValue>,
}

/// The entity's fields that hold a version's small content.
pub mod entity_fields {
    pub const DESCRIPTION: &str = "description";
    pub const VOICE: &str = "voice";
    pub const PERSONA_HOLE: &str = "persona_hole";
}

/// The key of a definition's state row.
pub fn state_key(definition: &Id) -> RowKey {
    RowKey::by_id(kinds::STATE, *definition)
}

/// The id of a version's entity.
pub fn version_id(made: &VersionRef) -> EntityId {
    EntityId::of(&[
        kinds::DEFINITION.as_str().as_bytes(),
        &version_origin(&made.definition, made.version),
    ])
}

/// The key of a version's entity row.
pub fn version_key(made: &VersionRef) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, version_id(made).0)
}

/// The key of a version's form row: the entity's stored id, then `/form` (a row that goes with its erase).
pub fn form_key(made: &VersionRef) -> RowKey {
    let mut key = version_id(made).0.to_stored().to_vec();
    key.extend_from_slice(b"/form");
    RowKey::new(kinds::FORM, key)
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
        self.declaration
            .kinds
            .iter()
            .find(|k| &k.name == name)
            .expect("the body names only kinds its declaration declares")
    }

    fn args_of<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the arguments of {verb} do not read as its input form"),
            )
        })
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

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &verbs::SAVE {
            self.save(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::FORK {
            self.fork(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::SET_OFF || name == &verbs::SET_ON || name == &verbs::RETIRE {
            self.switch(name, cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::ADMIT {
            let _: crate::forms::AdmitArgs = self.args_of(name, cx, input)?;
            Err(not_built(
                "an admit is People's invitation of an agent with its Grants; a body's nested people.invite, people.accept and grant.give are not available (the core's need G6-15)",
            ))
        } else if name == &verbs::GET {
            self.get(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::LIST {
            self.list(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::MADE_FROM {
            self.made_from(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::SEAT_OF {
            self.seat_of(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::TAKE_FETCHED {
            self.take_fetched(cx, view, memory, self.args_of(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// The writer of an act's rows: the proved actor with its class, as Memory reads it for this act (a human, an
/// agent, or outside the vault's people). A Memory made for no act names none: then the act's actor, as outside.
fn writer(cx: &ActContext, memory: &dyn MemoryCalls) -> WriteContext {
    WriteContext {
        writer: memory.writer().unwrap_or(Writer {
            id: cx.actor.id,
            class: WriterClass::Outside,
        }),
        at: cx.at,
    }
}

/// The source of what an act states, from its writer's class: a person's own statement, a model's output, or what
/// arrived from outside.
fn source_of(writer: &WriteContext) -> Source {
    match writer.writer.class {
        WriterClass::Human => Source::UserStated,
        WriterClass::Agent => Source::Generated,
        _ => Source::Imported,
    }
}

/// The state row of a definition for a write, and what the batch expects of it. A write is called at the
/// definition's own place: from any other place, a wider one too, it is refused with the place to call at, so no
/// write moves a row (the chief's rule 4).
fn state_to_write(
    view: &dyn View,
    cx: &ActContext,
    definition: &Id,
) -> Result<(StateRow, Expected), Refusal> {
    let row = own_row(view, &cx.place, &state_key(definition))
        .ok_or_else(|| no_such_definition(definition))?;
    if row.place != cx.place {
        return Err(Refusal::new(
            words::NOT_AT_ITS_PLACE,
            format!(
                "the definition {} lives at {:?}: call there",
                definition.short(),
                row.place
            ),
        ));
    }
    Ok((stored(&row)?, Expected::Version(row.version())))
}

/// A row of the pack's own table, as the call may see it: read through the view and cut to the call's place. A row
/// out of reach reads as one that is not there.
fn own_row(view: &dyn View, place: &Place, key: &RowKey) -> Option<Row> {
    view.get(key).filter(|row| row.place.is_inside(place))
}

fn stored<T: Serialize + DeserializeOwned>(row: &Row) -> Result<T, Refusal> {
    row.read_in_form().map_err(|_| {
        Refusal::new(
            words::STORED_UNREADABLE,
            format!("a stored row of {} does not read as its form", row.kind),
        )
    })
}

fn encoded<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms encode: every field is plain data")
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("the agent-definitions pack has no entry {name}"),
    )
}

fn no_such_definition(definition: &Id) -> Refusal {
    Refusal::new(
        words::NO_SUCH_DEFINITION,
        format!("no definition {} at the call's place", definition.short()),
    )
}

fn not_built(why: &str) -> Refusal {
    Refusal::new(words::NOT_BUILT, why.to_string())
}
