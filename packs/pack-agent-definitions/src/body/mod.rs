//! The compiled body of the agent-definitions pack. Every entry is called by the Gate after it judged the power; it
//! answers output bytes and a `Batch`. Rows of its own tables are cut to the call's place for a read; a write is
//! called at the definition's own place and lands there (the chief's rule 4: an act stays where it was judged).
//!
//! What a definition says is one document (`document`), read together with the versions it is made from (`projection`);
//! a version saved before its definition had one is read as it was written (`legacy`).

mod admit;
mod bind;
mod document;
mod legacy;
mod projection;
mod read;
mod resolve;
mod view_pin;
mod write;

pub use admit::{admitted_agent_id, agent_name};
#[cfg(test)]
pub(crate) use bind::{LinkDecision, decide_link};
pub(crate) use document::BLOCKS;
pub use document::document_key;

use crate::declaration::declaration;
use crate::definition_forms::{ListInput, ResolveInput, SaveInput};
use crate::forms::{
    Bound, DialValue, EntryLabel, ForkArgs, MadeAs, MadeSeen, SkillRef, VersionRef, version_origin,
};
use crate::{kinds, powers, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::definition::Cut;
use core_pack_api::rows::form;
use core_pack_api::rows::memory::{
    EntityId, MemoryCalls, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass, entity_id,
};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, ContentHash, CoreCalls, Declaration, HookOutcome,
    HookPoint, MadeOn, Pin, read_input,
};
use document::{Exact, VersionRow, labels_id};
use read::Reads;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The row of `agentdef.state`, one per definition: ids, numbers and states only (no word of the definition). The first
/// save and each switch write it. A later save does not, so one made on a machine that has not seen a switch does not
/// undo it: what a save says of the state stands in its own row ([`document::VersionRow::stopped`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateRow {
    pub definition: Id,
    /// The newest version when the row was written. The rows of the saves tell of the later ones.
    pub newest: u32,
    pub on: bool,
    pub retired: bool,
    pub forked_from: Option<VersionRef>,
    /// The cut `forked_from` was read at; `None` beside one: that version was saved before its definition had a
    /// document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_at: Option<Cut>,
    /// The saves that had stopped the definition when it was last switched on, by their ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen_stops: Vec<Id>,
}

/// The row of `agentdef.form`, beside a version's entity and gone with its erase: who saved the version and when, and
/// what of it is not in the entity. That is the cut of the definition's document. Of a version saved before its
/// definition had one it is the references, and the rest is the entity's: the name its label, the description, voice,
/// persona hole and the labels of its models its fields, the instructions its document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormRow {
    pub made: VersionRef,
    pub saved_by: Id,
    pub saved_at: Moment,
    pub references: References,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Cut>,
}

/// The fields of a version that are references, not content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct References {
    pub skills: Vec<SkillRef>,
    pub connectors: Vec<String>,
    pub models: Vec<String>,
    pub seat: Option<Name>,
    pub bound: Bound,
    pub dials: Vec<DialValue>,
}

/// The row of `agentdef.made`: what [`MadeSeen`] shows, and exactly what the agent was made from. Its label may stand
/// for more by now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeRow {
    pub from: VersionRef,
    pub made: Id,
    pub made_as: MadeAs,
    pub by: Id,
    pub at: Moment,
    /// Every version it is made of, from the root to `from`. Empty in a row from before versions had cuts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chain: Vec<Exact>,
    /// The digest of what they said together, as an admission shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<ContentHash>,
}

impl MadeRow {
    fn seen(self) -> MadeSeen {
        MadeSeen {
            from: self.from,
            made: self.made,
            made_as: self.made_as,
            by: self.by,
            at: self.at,
        }
    }

    /// [`Self::chain`], of a row from before versions had cuts too: the one version that stood under its label then.
    fn versions(&self) -> Vec<Exact> {
        if !self.chain.is_empty() {
            return self.chain.clone();
        }
        vec![Exact {
            version: self.from,
            cut: None,
        }]
    }
}

/// The fields of an entity that hold a version's small content: of its own, where it was saved before its definition had
/// a document.
pub mod entity_fields {
    pub const DESCRIPTION: &str = "description";
    pub const VOICE: &str = "voice";
    pub const PERSONA_HOLE: &str = "persona_hole";
    /// Before the number (from 1) of a model in the version's list, then `.name` and `.when`: the label of that model.
    /// Every model of a version has both, or none has either (a list of ids alone). Of a version of a document they are
    /// the fields of [`crate::kinds::MODEL_LABELS`].
    pub const MODEL_ENTRIES: &str = "model_entries.";
}

fn label_field(at: usize, part: &str) -> String {
    format!("{}{at}.{part}", entity_fields::MODEL_ENTRIES)
}

/// `labels`, one for each model of a list, as the fields of an entity.
fn label_fields(labels: &[EntryLabel]) -> BTreeMap<String, String> {
    let fields = labels.iter().zip(1..).flat_map(|(label, at)| {
        let (name, when) = (label.name.clone(), label.when.clone());
        [
            (label_field(at, "name"), name),
            (label_field(at, "when"), when),
        ]
    });
    fields.collect()
}

/// The labels in the fields of an entity: one for each of `models` models, or none for a list of ids alone. A list of
/// which some have one does not read, so no part of it is answered as the whole.
fn labels_in(fields: &BTreeMap<String, String>, models: usize) -> Result<Vec<EntryLabel>, Refusal> {
    let said = |at, part| fields.get(&label_field(at, part)).cloned();
    let incomplete = || {
        Refusal::new(
            words::STORED_UNREADABLE,
            "a version names some of its models and not all",
        )
    };
    let mut labels = Vec::new();
    for at in 1..=models {
        match (said(at, "name"), said(at, "when")) {
            (None, None) => {}
            (Some(name), Some(when)) => labels.push(EntryLabel { name, when }),
            _ => return Err(incomplete()),
        }
    }
    if labels.is_empty() || labels.len() == models {
        Ok(labels)
    } else {
        Err(incomplete())
    }
}

/// The key of a definition's state row.
pub fn state_key(definition: &Id) -> RowKey {
    RowKey::by_id(kinds::STATE, *definition)
}

/// The id of a version's entity.
pub fn version_id(made: &VersionRef) -> EntityId {
    let origin = version_origin(&made.definition, made.version);
    entity_id(&kinds::DEFINITION, &origin)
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
        let kind = self.declaration.kinds.iter().find(|k| &k.name == name);
        kind.expect("the body names only kinds its declaration declares")
    }

    fn args_of<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb);
        let decl = decl.ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        match postcard::take_from_bytes(&frame.args) {
            // A save's fields end in an optional part and `take_fetched` takes the exact 9-field `Fetched` form.
            Ok((args, rest))
                if rest.is_empty() || (verb != &verbs::SAVE && verb != &verbs::TAKE_FETCHED) =>
            {
                Ok(args)
            }
            _ => {
                let why = format!("the arguments of {verb} do not read as its input form");
                Err(Refusal::new(words::INPUT_UNREADABLE, why))
            }
        }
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

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        if name != &verbs::SAVE {
            return Ok(PowerRequirement::ordinary());
        }
        let save: SaveInput = self.args_of(name, cx, input)?;
        let (definition, after, next_fields, partial_patch) = match save {
            SaveInput::Fields(crate::forms::SaveArgs {
                definition,
                after,
                fields,
            }) => (definition, after, Some(fields), None),
            SaveInput::Entries {
                definition,
                after,
                fields,
                ..
            }
            | SaveInput::Blocks {
                definition,
                after,
                fields,
                ..
            } => (definition, after, Some(fields), None),
            SaveInput::Partial {
                definition,
                after,
                template,
                ..
            } => (definition, after, None, Some(template)),
            SaveInput::Context {
                definition, after, ..
            } => (Some(definition), after, None, None),
            SaveInput::Promote { .. } => return Ok(PowerRequirement::ordinary()),
        };
        let Some(definition) = definition else {
            return Ok(PowerRequirement::ordinary());
        };
        let Some(memory) = pick.memory() else {
            return Ok(PowerRequirement::ordinary());
        };
        let reads = Reads { cx, view, memory };
        let Ok(stands) = reads.to_write(&definition) else {
            return Ok(PowerRequirement::ordinary());
        };
        let key = state_key(&definition);
        let bound = view
            .get(&key)
            .filter(|r| r.place == cx.place)
            .map(|r| vec![(key, r.version())])
            .unwrap_or_default();
        if !stands.on() || stands.state.retired {
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        let newest = stands.newest();
        if !after.is_some_and(|a| a == newest || (1..newest).contains(&a)) {
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        let prior = if reads.newest_shown(&stands).is_some() {
            let Ok(leaf) = reads.latest(&stands) else {
                return Ok(PowerRequirement::ordinary_bound(bound));
            };
            let before_v = leaf.exact.version.version;
            let Ok(chain) = reads.chain(leaf, projection::Fit::Rest) else {
                return Ok(PowerRequirement::ordinary_bound(bound));
            };
            let Ok(content) = resolve::content_of(&chain, projection::Fit::Rest) else {
                return Ok(PowerRequirement::ordinary_bound(bound));
            };
            Some((before_v, content))
        } else {
            None
        };
        let erased = prior.as_ref().map(|(v, _)| *v) != Some(newest);
        let models_widened = if erased {
            true
        } else if let Some(fields) = next_fields {
            crate::rules::compare(prior.as_ref().map(|(_, c)| &c.fields), &fields).models_widened
        } else if let Some(change) = partial_patch {
            let exact = match change.base {
                Some(base) => match reads.stands(&base.definition) {
                    Ok(s) => s.exact(base.version),
                    Err(_) => return Ok(PowerRequirement::ordinary_bound(bound)),
                },
                None => match reads.own_version() {
                    Ok(e) => e,
                    Err(_) => return Ok(PowerRequirement::ordinary_bound(bound)),
                },
            };
            let Ok(named) = reads.version(&exact) else {
                return Ok(PowerRequirement::ordinary_bound(bound));
            };
            let leaf = if change.pin {
                named
            } else {
                match reads
                    .stands(&exact.version.definition)
                    .and_then(|s| reads.latest(&s))
                {
                    Ok(l) => l,
                    Err(_) => return Ok(PowerRequirement::ordinary_bound(bound)),
                }
            };
            let Ok(chain) = reads.chain(leaf, projection::Fit::Whole) else {
                return Ok(PowerRequirement::ordinary_bound(bound));
            };
            if !reads.all_on(&chain).unwrap_or(false) {
                return Ok(PowerRequirement::ordinary_bound(bound));
            }
            let Ok(under) = resolve::content_of(&chain, projection::Fit::Whole) else {
                return Ok(PowerRequirement::ordinary_bound(bound));
            };
            let Ok(next) = under.changed(&change) else {
                return Ok(PowerRequirement::ordinary_bound(bound));
            };
            crate::rules::compare(prior.as_ref().map(|(_, c)| &c.fields), &next.fields)
                .models_widened
        } else {
            false
        };
        if !models_widened {
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        Ok(PowerRequirement::optional_act_power_bound(bound))
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let reads = Reads {
            cx,
            view,
            memory: core.memory(),
        };
        if name == &verbs::SAVE {
            self.save(reads, core, self.args_of::<SaveInput>(name, cx, input)?)
        } else if name == &verbs::FORK {
            self.fork(reads, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::SET_OFF || name == &verbs::SET_ON || name == &verbs::RETIRE {
            self.switch(name, reads, self.args_of(name, cx, input)?)
        } else if name == &verbs::ADMIT {
            self.admit(reads, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::BIND {
            self.bind(reads, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::GET {
            self.get(reads, self.args_of(name, cx, input)?)
        } else if name == &verbs::LIST {
            self.list(reads, self.args_of::<ListInput>(name, cx, input)?)
        } else if name == &verbs::RESOLVE {
            self.resolve(reads, core, self.args_of::<ResolveInput>(name, cx, input)?)
        } else if name == &verbs::MADE_FROM {
            self.made_from(reads, self.args_of(name, cx, input)?)
        } else if name == &verbs::SEAT_OF {
            self.seat_of(reads, self.args_of(name, cx, input)?)
        } else if name == &verbs::TAKE_FETCHED {
            self.take_fetched(reads, core, self.args_of(name, cx, input)?)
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

    /// A save or a fork is asked for by whoever has no power to make it: nobody is asked about one that does not read.
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        fn reads<T: DeserializeOwned>(input: &[u8]) -> bool {
            let frame = postcard::from_bytes::<ActInput>(input);
            frame.is_ok_and(|frame| whole::<T>(&frame.args).is_some())
        }
        if verb == &verbs::SAVE {
            reads::<SaveInput>(input)
        } else if verb == &verbs::FORK {
            reads::<ForkArgs>(input)
        } else {
            true
        }
    }

    /// A save of a further version, a partial one and a fork are made on versions that stand; a first save and the
    /// promotion of a run are not.
    fn made_on(&self, verb: &Name, args: &[u8]) -> Option<MadeOn> {
        let rows = if verb == &verbs::SAVE {
            let on = whole::<SaveInput>(args)?.made_on()?;
            let rows = |made: VersionRef| [state_key(&made.definition), version_key(&made)];
            on.into_iter().flat_map(rows).collect()
        } else if verb == &verbs::FORK {
            let fork: ForkArgs = whole(args)?;
            let definition = fork.from;
            let named = fork.version.map(|version| VersionRef {
                definition,
                version,
            });
            let named = named.map(|made| version_key(&made));
            [state_key(&definition)].into_iter().chain(named).collect()
        } else {
            return None;
        };
        Some(MadeOn {
            read: powers::READ,
            rows,
        })
    }

    /// The document of a definition, and what each save of it calls its models.
    fn words_of(&self, view: &dyn View, kept: Id) -> Vec<RowKey> {
        let saves = view.scan(&kinds::VERSION, &kept.to_stored());
        let labels = saves.iter().filter_map(|(_, row)| {
            let save = stored::<VersionRow>(row).and_then(|save| save.id()).ok()?;
            Some(RowKey::by_id(TABLE_ENTITY, labels_id(&save).0))
        });
        labels.chain([document_key(&kept)]).collect()
    }
}

/// The arguments of a call, where they read as this form to their last byte.
fn whole<T: DeserializeOwned>(args: &[u8]) -> Option<T> {
    let (read, rest) = postcard::take_from_bytes(args).ok()?;
    rest.is_empty().then_some(read)
}

/// The writer of an act's rows: the proved actor with its class, as Memory reads it for this act (a human, an
/// agent, or outside the vault's people). A Memory made for no act names none: then the act's actor, as outside.
fn writer(cx: &ActContext, memory: &dyn MemoryCalls) -> WriteContext {
    let outside = Writer {
        id: cx.actor.id,
        class: WriterClass::Outside,
    };
    WriteContext {
        writer: memory.writer().unwrap_or(outside),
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

fn stored<T: Serialize + DeserializeOwned>(row: &Row) -> Result<T, Refusal> {
    row.read_in_form().map_err(|_| {
        let why = format!("a stored row of {} does not read as its form", row.kind);
        Refusal::new(words::STORED_UNREADABLE, why)
    })
}

/// A row of the pack's own, in its stored form.
fn drafted<T: Serialize>(
    key: RowKey,
    kind: Name,
    place: Place,
    value: &T,
) -> Result<Draft, Refusal> {
    Ok(Draft::new(key, kind, place, encoded_in_form(value)?))
}

/// The stored form of a value: what the pack's rows and the cells of a document hold.
fn encoded_in_form<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, Refusal> {
    form::encode(value).map_err(|_| {
        let why = "a value of the pack does not encode in its stored form";
        Refusal::new(words::STORED_UNREADABLE, why)
    })
}

fn encoded<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms encode: every field is plain data")
}

/// The answer `output`, with the rows the act writes.
fn answering<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: encoded(output),
        batch,
        ..Answer::default()
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    let why = format!("the agent-definitions pack has no entry {name}");
    Refusal::new(words::NO_SUCH_ENTRY, why)
}

fn no_such_definition(definition: &Id) -> Refusal {
    let why = format!("no definition {} at the call's place", definition.short());
    Refusal::new(words::NO_SUCH_DEFINITION, why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_alone_have_no_labels() {
        assert_eq!(labels_in(&BTreeMap::new(), 2), Ok(vec![]));
    }

    #[test]
    fn complete_labels_read_back_in_model_order() {
        let labels = vec![
            EntryLabel {
                name: "quick".into(),
                when: "short tasks".into(),
            },
            EntryLabel {
                name: "deep".into(),
                when: "long tasks".into(),
            },
        ];
        assert_eq!(labels_in(&label_fields(&labels), 2), Ok(labels));
    }

    #[test]
    fn a_lone_name_or_when_on_one_or_all_models_is_unreadable() {
        for part in ["name", "when"] {
            let mut fields = BTreeMap::new();
            for at in [2, 1] {
                fields.insert(label_field(at, part), "present".into());
                let refusal = labels_in(&fields, 2).expect_err("incomplete labels");
                assert_eq!(refusal.word, words::STORED_UNREADABLE);
            }
        }
    }
}
