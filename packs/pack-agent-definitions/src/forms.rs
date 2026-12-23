//! The pack's input and output forms: the arguments inside the core's frame (`core_pack_api::ActInput::args`) and the
//! output bytes of each verb, encoded with postcard (fields in the order written here). The core never reads them;
//! their names in the declaration are [`names`]. `DefinitionSeen` is what `agent-dispatch`, `agent-loop` and
//! `work-planning` read through `agentdef.get`: it stays as it is from the names commit on. What a save and a get say
//! of a version's models beyond their ids stands behind its last byte ([`DefinitionWithEntries`]). What a save, a list
//! and a resolve may say beside these is in [`crate::definition_forms`].
//!
//! Ids. A definition's id is `Id::of(purposes::DEFINITION, &[act])`, `act` the stored bytes of the act that first
//! saved it (or forked it, or took it in). A version is numbered from 1; its id is Memory's entity id of the kind
//! `agentdef.definition` with the origin [`version_origin`] (`<definition id, hex>/v<number>`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::ContentHash;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use serde::de::Error as _;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const SAVE_ARGS: Name = Name::new("agentdef.form.save_args");
    pub const SAVED: Name = Name::new("agentdef.form.saved");
    pub const FORK_ARGS: Name = Name::new("agentdef.form.fork_args");
    pub const SWITCH_ARGS: Name = Name::new("agentdef.form.switch_args");
    pub const SWITCHED: Name = Name::new("agentdef.form.switched");
    pub const ADMIT_ARGS: Name = Name::new("agentdef.form.admit_args");
    pub const ADMITTED: Name = Name::new("agentdef.form.admitted");
    pub const BIND_ARGS: Name = Name::new("agentdef.form.bind_args");
    pub const GET_ARGS: Name = Name::new("agentdef.form.get_args");
    pub const DEFINITION_SEEN: Name = Name::new("agentdef.form.definition_seen");
    pub const LIST_ARGS: Name = Name::new("agentdef.form.list_args");
    pub const LISTED: Name = Name::new("agentdef.form.listed");
    pub const RESOLVE_ASKED: Name = Name::new("agentdef.form.resolve_asked");
    pub const RESOLVED: Name = Name::new("agentdef.form.resolved");
    pub const MADE_FROM_ARGS: Name = Name::new("agentdef.form.made_from_args");
    pub const MADE_SEEN: Name = Name::new("agentdef.form.made_seen");
    pub const SEAT_OF_ARGS: Name = Name::new("agentdef.form.seat_of_args");
    pub const SEAT_OF: Name = Name::new("agentdef.form.seat_of");
    // NAMES[hubs]: the forms of `hubs.taker` as the brief of `hubs` gives them (section 2).
    pub const FETCHED: Name = Name::new("hubs.form.fetched");
    pub const TAKEN: Name = Name::new("hubs.form.taken");
}

/// The fields of one version of a definition: the input of a save and the heart of what `get` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Definition {
    /// Shown to people; searched by words. Not empty.
    pub name: String,
    pub description: String,
    /// The text document of the version.
    pub instructions: String,
    pub skills: Vec<SkillRef>,
    /// The tool connectors it uses, by name.
    pub connectors: Vec<String>,
    /// The models it may use, in its owner's order. Empty: the house's routing.
    pub models: Vec<String>,
    /// The voice it names (a value of `agent-voices`).
    pub voice: Option<String>,
    /// The name of its persona hole (what fills it is `persona`'s); a definition holds no persona (ADEF-I6).
    pub persona_hole: Option<String>,
    /// The seat that runs it; `None` reads `agentdef.default_seat`.
    pub seat: Option<Name>,
    pub bound: Bound,
    /// Values for dials of other packs, by their key (`tasks.refusal`, `room.posture`, ...).
    pub dials: Vec<DialValue>,
}

/// A skill the definition names, with the least version it needs.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SkillRef {
    pub name: String,
    pub min_version: Option<String>,
}

/// The bound: what an agent made from the version may do at most. At an admit it becomes the lines of the
/// resident's Grant, cut to what the giver may pass on; at a spawn, the narrowing the child's run carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Bound {
    /// The verbs (powers) it may use.
    pub verbs: Vec<Name>,
    /// The places it may act at; empty: the place it is made at.
    pub places: Vec<Place>,
    /// Its writes wait as proposals instead of landing (the old plan mode).
    pub propose_only: bool,
}

/// One dial's value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialValue {
    pub key: Name,
    pub value: Value,
}

/// One choice of a version's ordered model list, as `fields.model_entries` holds it: the name a wake asks for, the
/// one model id it runs, and the line that says when to pick it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModelEntry {
    pub name: String,
    pub model: String,
    pub when: String,
}

/// Read from its object alone: a derived reader takes a bare list of three texts for it as well.
impl<'de> Deserialize<'de> for ModelEntry {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_struct("ModelEntry", &["name", "model", "when"], EntryObject)
    }
}

struct EntryObject;

impl<'de> serde::de::Visitor<'de> for EntryObject {
    type Value = ModelEntry;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an object of name, model and when")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<ModelEntry, A::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            name: String,
            model: String,
            when: String,
        }
        let f = Fields::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
        Ok(ModelEntry {
            name: f.name,
            model: f.model,
            when: f.when,
        })
    }
}

/// The name and the guidance beside one id of [`Definition::models`]. The id itself is written in that list alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryLabel {
    pub name: String,
    pub when: String,
}

impl EntryLabel {
    /// What stands beside the id at `at` (from 0) of a list that was saved as ids alone.
    fn legacy(at: usize) -> EntryLabel {
        let when = "Legacy entry; no guidance saved.".into();
        EntryLabel {
            name: format!("legacy-{}", at + 1),
            when,
        }
    }
}

/// The fields as `agentdef.save` reads them and `agentdef.get` answers them: the old [`Definition`] and one
/// [`EntryLabel`] for each of its models, or none at all for a list of ids alone.
///
/// In postcard a list of ids alone is byte for byte the old form, and the labels are one field behind its last byte:
/// an old reader still reads its prefix. In JSON `model_entries` stands beside the old fields and is always answered;
/// `models` is its ids in the same order, so a caller leaves it out or writes exactly that.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DefinitionWithEntries {
    definition: Definition,
    labels: Vec<EntryLabel>,
}

impl DefinitionWithEntries {
    /// The fields with their labels; `None` unless there is one for each model. Labels a reader would give the ids
    /// anyway are not kept, so an old version read, edited and saved again keeps its old bytes.
    pub fn labelled(
        definition: Definition,
        labels: Vec<EntryLabel>,
    ) -> Option<DefinitionWithEntries> {
        if labels.len() != definition.models.len() {
            return None;
        }
        let given = labels
            .iter()
            .enumerate()
            .any(|(at, l)| *l != EntryLabel::legacy(at));
        Some(DefinitionWithEntries {
            definition,
            labels: if given { labels } else { Vec::new() },
        })
    }

    /// One label for each model, or none for a list of ids alone.
    pub fn labels(&self) -> &[EntryLabel] {
        &self.labels
    }

    /// The ordered list a wake chooses from.
    pub fn model_entries(&self) -> Vec<ModelEntry> {
        let entry = |(at, model): (usize, &String)| {
            let label = self
                .labels
                .get(at)
                .cloned()
                .unwrap_or_else(|| EntryLabel::legacy(at));
            ModelEntry {
                name: label.name,
                model: model.clone(),
                when: label.when,
            }
        };
        self.definition
            .models
            .iter()
            .enumerate()
            .map(entry)
            .collect()
    }

    pub fn into_parts(self) -> (Definition, Vec<EntryLabel>) {
        (self.definition, self.labels)
    }

    pub fn renamed(mut self, name: String) -> DefinitionWithEntries {
        self.definition.name = name;
        self
    }
}

impl From<Definition> for DefinitionWithEntries {
    fn from(definition: Definition) -> Self {
        DefinitionWithEntries {
            definition,
            labels: Vec::new(),
        }
    }
}

/// The old fields are read as before. They are not written through this: a changed `models` would leave its labels.
impl std::ops::Deref for DefinitionWithEntries {
    type Target = Definition;
    fn deref(&self) -> &Definition {
        &self.definition
    }
}

impl Serialize for DefinitionWithEntries {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Text<'a> {
            #[serde(flatten)]
            definition: &'a Definition,
            model_entries: Vec<ModelEntry>,
        }
        if to.is_human_readable() {
            let model_entries = self.model_entries();
            Text {
                definition: &self.definition,
                model_entries,
            }
            .serialize(to)
        } else if self.labels.is_empty() {
            self.definition.serialize(to)
        } else {
            (&self.definition, &self.labels).serialize(to)
        }
    }
}

impl<'de> Deserialize<'de> for DefinitionWithEntries {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if !from.is_human_readable() {
            return from.deserialize_tuple(2, OldThenLabels);
        }
        // The old fields again, by name, for the door's schema walker.
        #[derive(Deserialize)]
        struct Fields {
            name: String,
            description: String,
            instructions: String,
            skills: Vec<SkillRef>,
            connectors: Vec<String>,
            models: Option<Vec<String>>,
            model_entries: Option<Vec<ModelEntry>>,
            voice: Option<String>,
            persona_hole: Option<String>,
            seat: Option<Name>,
            bound: Bound,
            dials: Vec<DialValue>,
        }
        let f = Fields::deserialize(from)?;
        let (models, labels) = match (f.models, f.model_entries) {
            (None, None) => {
                return Err(D::Error::custom(
                    "neither model_entries nor models is given",
                ));
            }
            (Some(models), None) => (models, None),
            (given, Some(entries)) => {
                let (models, labels): (Vec<_>, Vec<_>) = entries
                    .into_iter()
                    .map(|e| {
                        (
                            e.model,
                            EntryLabel {
                                name: e.name,
                                when: e.when,
                            },
                        )
                    })
                    .unzip();
                if given.is_some_and(|given| given != models) {
                    let why = "models is not the ids of model_entries in the same order";
                    return Err(D::Error::custom(why));
                }
                (models, Some(labels))
            }
        };
        let definition = Definition {
            name: f.name,
            description: f.description,
            instructions: f.instructions,
            skills: f.skills,
            connectors: f.connectors,
            models,
            voice: f.voice,
            persona_hole: f.persona_hole,
            seat: f.seat,
            bound: f.bound,
            dials: f.dials,
        };
        match labels {
            None => Ok(definition.into()),
            Some(labels) => {
                Self::labelled(definition, labels).ok_or_else(|| D::Error::custom(ONE_EACH))
            }
        }
    }
}

const ONE_EACH: &str = "expected one label for each model";

/// The old form and, unless the bytes end exactly there, the labels whole.
struct OldThenLabels;

impl<'de> serde::de::Visitor<'de> for OldThenLabels {
    type Value = DefinitionWithEntries;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a definition, then one label for each of its models")
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let old: Option<Definition> = seq.next_element()?;
        let definition = old.ok_or_else(|| A::Error::invalid_length(0, &self))?;
        // Postcard's slice reader gives no hint when fewer bytes are left than fields: for this one field, none at
        // all. A single byte there has to read as the whole field.
        if seq.size_hint().is_none() {
            return Ok(definition.into());
        }
        let labels = seq
            .next_element()?
            .ok_or_else(|| A::Error::invalid_length(1, &self))?;
        DefinitionWithEntries::labelled(definition, labels)
            .ok_or_else(|| A::Error::custom(ONE_EACH))
    }
}

/// One version of one definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VersionRef {
    pub definition: Id,
    pub version: u32,
}

/// `agentdef.save`: a new definition (`definition: None`) or a new version of one. `after` is the newest version
/// the caller read; a save after another save is refused `agentdef.not_the_newest`, and one that waited for a yes while
/// another came is joined to it. The verb reads the fields as [`DefinitionWithEntries`], whose old bytes are a
/// [`Definition`]'s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveArgs<F = Definition> {
    pub definition: Option<Id>,
    pub after: Option<u32>,
    pub fields: F,
}

/// What `save`, `fork` and the taker answer: the version made, and whether it widened or tightened the bound.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub made: VersionRef,
    pub version_id: Id,
    /// The bound or the model list grew against the version before.
    pub widened: bool,
    /// The bound shrank against the version before: the living made from it are to be narrowed.
    pub tightened: bool,
    /// Those made from it that this act narrowed, and those still to be narrowed by someone who may.
    pub narrowed: Vec<Id>,
    pub still_to_narrow: Vec<Id>,
    /// The definition's state after the act: off after a take, and after a save that widens its models by anyone but the
    /// Owner or somebody he opened that to.
    pub on: bool,
}

/// `agentdef.fork`: a copy of a version (`None`: the newest) under a new name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkArgs {
    pub from: Id,
    pub version: Option<u32>,
    pub name: String,
}

/// `agentdef.set_off`, `agentdef.set_on`, `agentdef.retire`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchArgs {
    pub definition: Id,
}

/// What a switch answers: the state after it, and the agents made from the definition (`set_off` narrows them).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switched {
    pub definition: Id,
    pub on: bool,
    pub retired: bool,
    pub made: Vec<Id>,
    pub narrowed: Vec<Id>,
    pub still_to_narrow: Vec<Id>,
}

/// `agentdef.admit`: make ONE agent from one saved version of a definition, in the caller's own act at the
/// definition's place. The version is named: the ask of a held admission shows its digest, label and Grant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmitArgs {
    pub definition: Id,
    pub version: u32,
}

/// What `admit` answers: the agent the core admitted (a person of People's), the version it is made from, and that
/// version's digest (the one the ask showed). The `made` row is keyed by the definition's id, then the agent's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Admitted {
    pub agent: Id,
    pub from: VersionRef,
    pub digest: ContentHash,
    /// `agentdef.off` when the definition was set off while the admission was held and the core had applied it: the
    /// agent is in and its `made` row stands. A retired definition admits nobody (`agentdef.retired`). An answer,
    /// never stored.
    pub definition_stopped: Option<Name>,
}

/// `agentdef.bind`: bind a live resident agent to one saved version of a definition at the
/// definition's own place, without admitting another identity or changing its Grants.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindArgs {
    pub agent: Id,
    pub definition: Id,
    pub version: u32,
}

/// `agentdef.get`: one version (`None`: the newest) of one definition at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetArgs {
    pub definition: Id,
    pub version: Option<u32>,
}

/// What `agentdef.get` answers. Field order is the encoding's order; it does not change. The verb answers the fields
/// as [`DefinitionWithEntries`]: a reader of the old form reads the prefix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinitionSeen<F = Definition> {
    pub made: VersionRef,
    pub version_id: Id,
    /// The newest version of the definition.
    pub newest: u32,
    pub on: bool,
    pub retired: bool,
    pub forked_from: Option<VersionRef>,
    pub place: Place,
    /// When the version was saved (the recording clock), and by whom.
    pub saved_at: Moment,
    pub saved_by: Id,
    /// The version's fields as saved: `seat` is `None` when it names none (the seat in force is `agentdef.seat_of`'s).
    pub fields: F,
}

/// `agentdef.list`: the definitions at the call's place, newest version each; `words` searches their names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ListArgs {
    pub words: Option<String>,
    pub with_retired: bool,
}

/// One definition as `list` gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinitionListed {
    pub newest: VersionRef,
    pub name: String,
    pub on: bool,
    pub retired: bool,
}

/// `agentdef.made_from`: who lives from a definition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeFromArgs {
    pub definition: Id,
}

/// Whether a `made` row names a resident (a person of People's) or a child run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MadeAs {
    Resident,
    Run,
}

/// One `agentdef.made` row as `made_from` gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeSeen {
    pub from: VersionRef,
    pub made: Id,
    pub made_as: MadeAs,
    pub by: Id,
    pub at: Moment,
}

/// `agentdef.seat_of`: the agent, by its id (a person of People's, or a run's id).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatOfArgs {
    pub agent: Id,
}

/// What `agentdef.seat_of` answers: the definition and the version the agent was made from, the definition's state,
/// and the seat resolved (the version's seat, or the default seat in force, `agentdef.default_seat`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatOf {
    pub definition: Id,
    pub version: u32,
    pub on: bool,
    pub retired: bool,
    pub seat: Name,
}

// NAMES[hubs]: the input of `hubs.taker` ("fetched bytes of one kind") and its output ("the taker's new version and
// its state"), as the brief of `hubs` gives them; compared byte for byte with the published names in a later run.
/// What `hubs.take` hands the taker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fetched {
    pub kind: Name,
    pub bytes: Vec<u8>,
}

/// What the taker answers: its new version and its state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    pub version: Id,
    pub state: Name,
}

/// The kind of fetched bytes this pack takes.
pub const FETCHED_KIND: Name = Name::new("agentdef.definition");

/// The state a taken definition lands in: off (inert; ADEF-I7).
pub const TAKEN_STATE_OFF: Name = crate::receipt_words::OFF;

/// The origin of a version's entity: who named the thing (the definition, by its id) and by what (its number).
pub fn version_origin(definition: &Id, version: u32) -> Vec<u8> {
    format!("{}/v{version}", definition.to_hex()).into_bytes()
}
