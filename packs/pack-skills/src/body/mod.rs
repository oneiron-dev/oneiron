//! The compiled body of the skills pack: it runs a verb by name, after the Gate judged the call. A read answers
//! what the act's view gives, cut to the call's place; a write answers ids, states and counts and a batch.

mod read;
mod training;
mod tree;
mod write;

pub use write::content_hash;
#[cfg(test)]
pub(crate) use write::scan_born;

use crate::forms::{Needs, Origin, Role, SkillSeen, SkillState, StateRow};
use crate::needs::CapabilitySurface;
use crate::skill_file::CallTarget;
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityBody, MemoryCalls, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The body, with the declaration it was compiled with (its pin is the declaration's).
pub struct SkillsBody(Declaration);

impl SkillsBody {
    pub fn new() -> SkillsBody {
        SkillsBody(crate::declaration())
    }
}

impl Default for SkillsBody {
    fn default() -> SkillsBody {
        SkillsBody::new()
    }
}

/// The field of a version's Entity that holds what the pack knows of it beside its name and its text.
pub(crate) const FIELD: &str = "skill";

/// The one field of a load's Record: the JSON of [`crate::forms::LoadSeen`] in hex.
pub(crate) const FIELD_LOAD: &str = "load";

/// The field's value: the JSON of [`Meta`] in hex. The core's search indexes an Entity's fields by their words;
/// in hex the pack's own bookkeeping (a state's name, the fit's analysis) is one token no task's words meet, so a
/// skill is found by its name and its text alone.
pub(crate) fn field_of(meta: &Meta) -> String {
    hex(&serde_json::to_vec(meta).expect("plain data"))
}

fn meta_of(field: &str) -> Option<Meta> {
    serde_json::from_slice(&unhex(field)?).ok()
}

/// What a version's Entity keeps in its one field, as JSON: read by name, so a later field takes a default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Meta {
    pub version: String,
    pub description: String,
    pub hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_key: Option<RowKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_revision: Option<Id>,
    /// The head when saved, independent of what an eventual admit replaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<Id>,
    /// The stored id of the version it was forked from, in hex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub role: Role,
    pub needs: Needs,
    pub origin: Origin,
    /// The name's tier as a person marked it: `Some(true)` protected (identity, alignment), `Some(false)` standard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protected: Option<bool>,
    /// A callable's target and the JSON shapes of its arguments and its answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<(CallTarget, String, String)>,
    /// The fit step's analysis at its birth, cut to `skills.fit.analysis_bytes` where it is set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fit: String,
    /// The stored id of a fork's second parent, in hex like `parent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also: Option<String>,
}

/// One version as this act's view gives it: its row, what it says, where it stands.
pub(crate) struct Version {
    pub id: Id,
    pub row: Row,
    pub name: String,
    pub meta: Meta,
    pub state_row: Row,
    /// Where it stands, as the rows of its name settle it ([`settle`]): `state.state` is what every verb reads.
    pub state: StateRow,
    /// The state its own row holds.
    pub stored: SkillState,
    /// The tier of its NAME at its place: a person's mark on any version of the name there ([`fold_tier`]).
    /// `meta.protected` is only the copy this version took at its birth.
    pub tier: Option<bool>,
}

impl Version {
    /// The version it was forked from.
    pub fn parent(&self) -> Option<Id> {
        self.meta.parent.as_deref().and_then(unhex).and_then(|bytes| Id::from_stored(&bytes))
    }
    pub fn also(&self) -> Option<Id> {
        self.meta.also.as_deref().and_then(unhex).and_then(|bytes| Id::from_stored(&bytes))
    }
    pub fn seen(&self) -> SkillSeen {
        SkillSeen {
            skill: self.id,
            name: self.name.clone(),
            version: self.meta.version.clone(),
            description: self.meta.description.clone(),
            hash: self.meta.hash.clone(),
            parent: self.parent(),
            role: self.meta.role,
            needs: self.meta.needs.clone(),
            origin: self.meta.origin.clone(),
            protected: self.tier == Some(true),
            state: self.state.state,
            writer: self.row.stamp.who,
            written: self.row.stamp.when,
        }
    }
    pub fn surface(&self) -> CapabilitySurface {
        surface_of(&self.meta.needs)
    }
}

pub(crate) fn surface_of(needs: &Needs) -> CapabilitySurface {
    let set = |list: &[String]| list.iter().cloned().collect();
    CapabilitySurface { bins: set(&needs.bins), env: set(&needs.env), mcp: set(&needs.mcp), allowed_tools: set(&needs.allowed_tools) }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (text.len() % 2 == 0).then(|| (0..text.len()).step_by(2).map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok()).collect::<Option<Vec<u8>>>())?
}

pub(crate) fn skill_key(id: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, id)
}

/// The key of a row that goes with its version: the version's stored id, then a part that begins with `/`.
fn under(kind: Name, id: Id, part: &[&[u8]]) -> RowKey {
    RowKey::new(kind, [id.to_stored().as_slice()].iter().chain(part).flat_map(|bytes| bytes.iter().copied()).collect::<Vec<u8>>())
}

pub(crate) fn state_key(id: Id) -> RowKey {
    under(kinds::STATE, id, &[b"/state"])
}

pub(crate) fn load_key(id: Id, run: Id) -> RowKey {
    under(kinds::LOAD_ROW, id, &[b"/load/", &run.to_stored()])
}

pub(crate) fn trial_output_key(skill: Id, campaign: Id, case_occurrence: Id) -> RowKey {
    under(
        crate::KIND_TRIAL_OUTPUT,
        skill,
        &[
            b"/trial/",
            &campaign.to_stored(),
            b"/",
            &case_occurrence.to_stored(),
        ],
    )
}

/// The key of a version's file: its place among the version's files in path order. A path is a name its author
/// chose, and a key outlives its row (a receipt and an erase mark keep it): no word of content sits in a key.
pub(crate) fn file_key(id: Id, number: u32) -> RowKey {
    under(kinds::FILE, id, &[b"/file/", &number.to_be_bytes()])
}

/// Rows in the call's scope and at its enclosing scopes are visible, subject to the act's view.
/// Sibling projects and other worlds are not. Life changes use only the first direction.
pub(crate) fn visible_at(row_place: &Place, call_place: &Place) -> bool {
    row_place.is_inside(call_place) || call_place.is_inside(row_place)
}

/// The files of a version, as `view` gives them inside `place`, in key order: each with its number.
pub(crate) fn files_at(view: &dyn View, place: &Place, id: Id) -> Vec<(u32, crate::forms::FileRow)> {
    files_matching(view, id, |row| row.place.is_inside(place))
}

pub(crate) fn files_visible_at(
    view: &dyn View,
    place: &Place,
    id: Id,
) -> Vec<(u32, crate::forms::FileRow)> {
    if *place == Place::whole_world(place.world) {
        return files_at(view, place, id);
    }
    files_matching(view, id, |row| visible_at(&row.place, place))
}

fn files_matching(
    view: &dyn View,
    id: Id,
    matches: impl Fn(&Row) -> bool,
) -> Vec<(u32, crate::forms::FileRow)> {
    view.scan(
        &kinds::FILE,
        &[id.to_stored().as_slice(), b"/file/"].concat(),
    )
    .into_iter()
    .filter(|(_, row)| matches(row))
    .filter_map(|(key, row)| {
        Some((
            u32::from_be_bytes(key.get(key.len().checked_sub(4)?..)?.try_into().ok()?),
            row.read_in_form().ok()?,
        ))
    })
    .collect()
}

pub(crate) fn refuse<T>(word: Name, why: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal::new(word, why.into()))
}

pub(crate) fn no_such_skill() -> Refusal {
    Refusal::new(words::NO_SUCH_SKILL, "no version of a skill with that id is shown at this place")
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("{what} does not read as its form")))
}

/// What the body reads through: the act's context, its narrowed view and the core's calls.
pub(crate) struct Act<'a> {
    pub decl: &'a Declaration,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

impl Act<'_> {
    pub fn memory(&self) -> &dyn MemoryCalls {
        self.core.memory()
    }

    pub fn kind(&self, name: &Name) -> &core_pack_api::rows::store::KindDecl {
        self.decl.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    /// The value in force of a key; one that does not read counts as the key's strictest, one not handed in as
    /// its default.
    fn setting(&self, key: &Name) -> Option<Value> {
        let decl = self.decl.keys.iter().find(|decl| &decl.name == key)?;
        Some(match self.cx.settings.get(key) {
            Some(Value::Absent) if decl.absent.is_some() => Value::Absent,
            Some(value) if core_pack_api::decls::setting::ValueType::of(value) == decl.value_type => value.clone(),
            Some(_) => decl.strictest.clone(),
            None => decl.default.clone(),
        })
    }

    pub fn flag(&self, key: &Name) -> bool {
        self.setting(key).and_then(|value| value.as_bool()).unwrap_or(false)
    }

    pub fn int(&self, key: &Name) -> usize {
        self.setting(key).and_then(|value| value.as_int()).map_or(0, |n| usize::try_from(n.max(0)).unwrap_or(usize::MAX))
    }

    /// A bound of the pack's: its number, or any size while it is not set.
    pub fn bound(&self, key: &Name) -> usize {
        match self.setting(key) {
            Some(Value::Absent) => usize::MAX,
            _ => self.int(key),
        }
    }

    pub fn name(&self, key: &Name) -> Option<Name> {
        self.setting(key).and_then(|value| value.as_name().cloned())
    }

    pub fn visible_row(&self, key: &RowKey) -> Option<Row> {
        self.view
            .get(key)
            .filter(|row| visible_at(&row.place, &self.cx.place))
    }

    /// A version by its id, as this act's view gives it and inside the call's place.
    pub fn version(&self, id: Id) -> Option<Version> {
        version_at(self.view, &self.cx.place, id)
    }

    /// A version by its id as its own rows hold it, with no look at the other versions of its name: for a check
    /// that it is shown, and for what a version says of itself (its parent, its origin).
    pub fn stored_visible(&self, id: Id) -> Option<Version> {
        stored_version_visible_at(self.view, &self.cx.place, id)
    }

    pub fn version_visible(&self, id: Id) -> Option<Version> {
        version_visible_at(self, id)
    }

    pub fn versions_visible(&self) -> Vec<Version> {
        versions_visible_at(self.view, &self.cx.place)
    }

    /// The proved writer of this act and its moment, for every row the act writes.
    pub fn writer(&self) -> WriteContext {
        WriteContext { writer: self.memory().writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Outside }), at: self.cx.at }
    }

    /// True when a PERSON AT THE DOOR called this verb: the core's stamp names a person and no other pack's body
    /// made the call. A mark, an admit, the restore of a stale version and the needs a save states are a person's
    /// own decisions: a call another pack's body makes inside a person's act for another verb (a nested call or a
    /// fill, with an input that body chose) is a call of no person for them.
    pub fn by_a_person(&self) -> bool {
        self.in_a_persons_act() && !self.core.called_by_a_body()
    }

    /// True when the proved writer of this act is a person, also for a call another pack's body made inside that
    /// person's act: such a save comes into use when the fit finds nothing, as a take from a hub does.
    pub fn in_a_persons_act(&self) -> bool {
        self.memory().writer().is_some_and(|writer| writer.class == WriterClass::Human)
    }

    /// Every version this act's view gives inside the call's place, in key order.
    pub fn versions(&self) -> Vec<Version> {
        versions_at(self.view, &self.cx.place)
    }
}

/// A version by its id, as `view` gives it and inside `place`. A version out of reach, one that is not there and
/// a row of another kind answer the same: `None`.
pub(crate) fn version_at(view: &dyn View, place: &Place, id: Id) -> Option<Version> {
    // A version that is not shown answers before the scan. Where it stands and the tier of its name are read over
    // every version of its name at the place.
    stored_version_at(view, place, id)?;
    versions_at(view, place).into_iter().find(|settled| settled.id == id)
}

fn stored_version_at(view: &dyn View, place: &Place, id: Id) -> Option<Version> {
    read_version(view, id, |at| at.is_inside(place))
}

fn version_visible_at(act: &Act, id: Id) -> Option<Version> {
    act.stored_visible(id)?;
    act.versions_visible().into_iter().find(|v| v.id == id)
}

fn stored_version_visible_at(view: &dyn View, place: &Place, id: Id) -> Option<Version> {
    read_version(view, id, |at| visible_at(at, place))
}

fn read_version(view: &dyn View, id: Id, includes: impl Fn(&Place) -> bool) -> Option<Version> {
    let row = view
        .get(&skill_key(id))
        .filter(|row| row.kind == kinds::SKILL && includes(&row.place))?;
    let body = row.read::<EntityBody>()?;
    let meta = meta_of(body.fields.get(FIELD)?)?;
    let state_row = view
        .get(&state_key(id))
        .filter(|state| includes(&state.place))?;
    let state = state_row.read_in_form::<StateRow>().ok()?;
    Some(Version { id, row, name: body.label, tier: meta.protected, meta, state_row, stored: state.state, state })
}

/// Every version `view` gives inside `place`, in key order: one state row stands for each version, and its key
/// begins with the version's stored id.
pub(crate) fn versions_at(view: &dyn View, place: &Place) -> Vec<Version> {
    settled_versions(view, |id| stored_version_at(view, place, id))
}

pub(crate) fn versions_visible_at(view: &dyn View, place: &Place) -> Vec<Version> {
    settled_versions(view, |id| stored_version_visible_at(view, place, id))
}

fn settled_versions(view: &dyn View, read: impl Fn(Id) -> Option<Version>) -> Vec<Version> {
    let mut versions: Vec<Version> = view
        .scan(&kinds::STATE, &[])
        .into_iter()
        .filter_map(|(key, _)| read(Id::from_stored(key.get(..STORED_ID_BYTES)?)?))
        .collect();
    settle(&mut versions);
    fold_tier(&mut versions);
    versions
}

/// A name's tier is a person's mark on ANY version of the name at the place, and no later version clears it: every
/// version of the name reads the same tier, whenever it was born (a candidate born before the mark is protected).
fn fold_tier(versions: &mut [Version]) {
    let mut marks: std::collections::BTreeMap<String, Vec<(Place, bool)>> = std::collections::BTreeMap::new();
    for version in versions.iter() {
        if let Some(mark) = version.meta.protected {
            marks.entry(version.name.clone()).or_default().push((version.row.place, mark));
        }
    }
    for version in versions.iter_mut() {
        version.tier = marks.get(&version.name).and_then(|at| at.iter().filter(|(place, _)| place == &version.row.place).map(|(_, mark)| *mark).max());
    }
}

/// A name has ONE version in use at a place. When the rows hold more (two machines each brought another version
/// into use before they met), none of the newcomers is in use: each reads as a candidate, and the version they
/// all replaced, the one both machines saw, reads as in use again. The same rows give the same answer on every
/// machine; the next admit or save by a person writes it down ([`write`]'s step back of the rivals).
// CHOICE[skills-9]: when two machines each admitted another candidate, the version both saw stays in use and both
// newcomers are candidates.
fn settle(versions: &mut [Version]) {
    let tied = |a: &Version, b: &Version| a.name == b.name && a.row.place == b.row.place;
    let in_use: Vec<usize> = (0..versions.len()).filter(|at| versions[*at].stored == SkillState::InUse).collect();
    let mut settled: Vec<(usize, SkillState)> = Vec::new();
    for &at in &in_use {
        let rivals: Vec<usize> = in_use.iter().copied().filter(|other| tied(&versions[at], &versions[*other])).collect();
        if rivals.len() < 2 {
            continue;
        }
        settled.push((at, SkillState::Candidate));
        let earlier = versions[at].state.earlier;
        if earlier.is_some() && rivals.iter().all(|rival| versions[*rival].state.earlier == earlier) {
            let both_saw = (0..versions.len()).find(|seen| Some(versions[*seen].id) == earlier && versions[*seen].stored == SkillState::Replaced && tied(&versions[at], &versions[*seen]));
            settled.extend(both_saw.map(|seen| (seen, SkillState::InUse)));
        }
    }
    for (at, state) in settled {
        versions[at].state.state = state;
    }
}

/// The version of `name` in use at exactly `place`: a name has one head at a place.
pub(crate) fn in_use<'a>(versions: &'a [Version], name: &str, place: &Place) -> Option<&'a Version> {
    versions.iter().find(|version| version.name == name && &version.row.place == place && version.state.state == SkillState::InUse)
}

/// The length of an id's stored form, the start of every key under a version.
const STORED_ID_BYTES: usize = 33;

impl CompiledBody for SkillsBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let Some(verb) = self.0.verbs.iter().find(|verb| &verb.name == name) else {
            return refuse(words::NO_SUCH_ENTRY, format!("the skills pack has no entry {name}"));
        };
        let args = read_input(verb, &cx.place, input)?.args;
        let act = Act { decl: &self.0, cx, view, core };
        if name == &verbs::GET {
            read::get(&act, decode(&args, "the arguments of skills.get")?)
        } else if name == &verbs::LIST {
            read::list(&act, decode(&args, "the arguments of skills.list")?)
        } else if name == &verbs::FIND {
            read::find(&act, decode(&args, "the arguments of skills.find")?)
        } else if name == &verbs::LOADS {
            read::loads(&act, decode(&args, "the arguments of skills.loads")?)
        } else if name == &verbs::BOARD_SECTION {
            read::board_section(&act, decode(&args, "the request of board.section.fill")?)
        } else if name == &verbs::TARGET_MAKE {
            training::make(&act, decode(&args, "the request of experiment.target.make")?)
        } else if name == &verbs::TARGET_RUN {
            training::run(&act, decode(&args, "the request of experiment.target.run")?)
        } else if name == &verbs::TARGET_COMPARE {
            training::compare(&act, decode(&args, "the request of experiment.target.compare")?)
        } else if name == &verbs::CALL {
            read::call(&act, decode(&args, "the arguments of skills.call")?)
        } else if name == &verbs::LOAD {
            write::load(&act, decode(&args, "the arguments of skills.load")?)
        } else if name == &verbs::SAVE {
            write::save(&act, decode(&args, "the arguments of skills.save")?)
        } else if name == &verbs::FROM_TALK {
            write::from_talk(&act, decode(&args, "the arguments of skills.from_talk")?)
        } else if name == &verbs::RECORD_OUTPUT {
            write::record_output(
                &act,
                decode(&args, "the arguments of skills.record_output")?,
            )
        } else if name == &verbs::FORK {
            write::fork(&act, decode(&args, "the arguments of skills.fork")?)
        } else if name == &verbs::TAKE_FETCHED {
            let fetched = postcard::take_from_bytes::<crate::forms::Fetched>(&args)
                .ok()
                .filter(|(_, rest)| rest.is_empty())
                .map(|(value, _)| value)
                .ok_or_else(|| {
                    Refusal::new(
                        words::INPUT_UNREADABLE,
                        "the request of hubs.taker.take does not read as its form",
                    )
                })?;
            write::take_fetched(&act, fetched)
        } else {
            write::life_move(&act, name, decode(&args, "the version named")?)
        }
    }

    /// Before `skills.admit` by an agent or the system: a candidate that names more needs than the version in use
    /// asks a person, while `skills.admit.ask_on_more_needs` is on. A hook gives no power.
    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook != &crate::HOOK_ASK_ON_MORE_NEEDS {
            return Ok(vec![HookOutcome::Continue]);
        }
        Ok(vec![write::ask_on_more_needs(&self.0, cx, view, point)])
    }
}
