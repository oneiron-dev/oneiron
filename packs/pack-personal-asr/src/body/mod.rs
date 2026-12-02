//! The compiled body of the asr pack. Every entry is handed one context, a view the Gate narrowed and its input,
//! and answers output bytes and a batch. Every verb a person calls acts on the rows of the person the act is for
//! (`cx.for_whom`) alone, inside the act's place: no row of another person is read, written or answered.

pub(crate) mod adapters;
pub(crate) mod clips;
mod slot;
mod tuning;

use crate::declaration::declaration;
use crate::rows::{self, AdapterRow, AdapterState};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Draft, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds its own declaration, so the defaults of its keys are read from the one source the
/// core carries the pack by.
#[derive(Clone, Debug)]
pub struct AsrBody {
    declaration: Declaration,
    pin: Pin,
}

impl AsrBody {
    pub fn new() -> AsrBody {
        let declaration = declaration();
        let pin = declaration.pin();
        AsrBody { declaration, pin }
    }

    /// The verb's arguments, read from the core's frame and decoded as its form.
    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name).expect("an entry the body runs is declared");
        let frame = read_input(verb, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {name} do not read as its form")))
    }

    /// The value in force of one of the pack's keys for this act, or its default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key).expect("a key the body reads is declared");
        cx.settings.get(key).cloned().unwrap_or_else(|| decl.default.clone())
    }

    fn text(&self, cx: &ActContext, key: &Name) -> String {
        self.setting(cx, key).as_text().unwrap_or_default().to_string()
    }

    fn flag(&self, cx: &ActContext, key: &Name) -> bool {
        self.setting(cx, key).as_bool().unwrap_or(false)
    }

    /// The value of one person's key, read by the pack's own job (`CoreCalls::setting_of_person`); the default
    /// when the core tells none.
    fn person_setting(&self, core: &dyn CoreCalls, key: &Name, person: Id) -> Value {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key).expect("a key the body reads is declared");
        core.setting_of_person(key, person).unwrap_or_else(|_| decl.default.clone())
    }
}

impl Default for AsrBody {
    fn default() -> Self {
        AsrBody::new()
    }
}

/// An answer of `value`'s bytes and `batch`.
fn answer<T: Serialize>(value: &T, batch: core_pack_api::rows::store::Batch) -> Answer {
    Answer { output: postcard::to_allocvec(value).expect("plain data"), batch, ..Answer::default() }
}

/// The person the act is for. A verb about one's own speech needs a person.
fn person(cx: &ActContext) -> Result<Id, Refusal> {
    match cx.for_whom.kind {
        HolderKind::Person => Ok(cx.for_whom.id),
        _ => Err(Refusal::new(words::NOT_A_PERSON, "this verb acts on one person's own speech and the act is for no person")),
    }
}

/// A draft of a row of the pack's own, in its stored form by name, at `place`.
fn draft<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Draft {
    Draft::in_form(key, kind, place, value).expect("a row body encodes")
}

/// The place a row of `key` stands at, or `otherwise` where none stands: a row written again stays where it is, and
/// a row a job derives from another (a label from a clip, an adapter from a run) is written at its source's place.
fn place_of(view: &dyn View, key: &RowKey, otherwise: Place) -> Place {
    view.get(key).map_or(otherwise, |row| row.place)
}

/// The rows of `person` in `kind`'s table under `part`, inside `place`, each read in its stored form. A row that
/// does not read is passed over.
fn rows_of<T: Serialize + DeserializeOwned>(view: &dyn View, kind: &Name, person: Id, part: &str, cx: &ActContext) -> Vec<(RowKey, Row, T)> {
    view.scan(kind, &rows::prefix(person, part))
        .into_iter()
        .filter(|(_, row)| row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| {
            let body = row.read_in_form::<T>().ok()?;
            Some((RowKey::new(kind.clone(), key), row, body))
        })
        .collect()
}

/// The rows of `person` in `kind`'s table under `part` that the view holds AT ANY PLACE, each in its stored form. Read
/// only for a rule of the person's that holds at every place they act from (one run open, one version in force):
/// nothing of them is answered, and a write to one outside the act's place is the Gate's to refuse.
fn rows_anywhere<T: Serialize + DeserializeOwned>(view: &dyn View, kind: &Name, person: Id, part: &str) -> Vec<T> {
    view.scan(kind, &rows::prefix(person, part)).into_iter().filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect()
}

/// One row of `person` by its key, inside the act's place; out of reach reads as not there.
fn row_of<T: Serialize + DeserializeOwned>(view: &dyn View, key: &RowKey, cx: &ActContext) -> Option<T> {
    view.get(key).filter(|row| row.place.is_inside(&cx.place)).and_then(|row| row.read_in_form::<T>().ok())
}

/// The person's adapters, in version order (their keys are their runs').
fn adapters_of(view: &dyn View, person: Id, cx: &ActContext) -> Vec<AdapterRow> {
    let mut adapters: Vec<AdapterRow> = rows_of::<AdapterRow>(view, &kinds::ADAPTER, person, "adapter", cx).into_iter().map(|(_, _, a)| a).collect();
    adapters.sort_by_key(|a| a.version);
    adapters
}

fn in_force(adapters: &[AdapterRow]) -> Option<&AdapterRow> {
    adapters.iter().find(|a| a.state == AdapterState::InForce)
}

/// The hotwords: the names of the entities this act's view shows, each with the stored key of its row. The view
/// is the person's (a verb they call, or the fill of their own transcription): a name from a row they are not
/// shown is not in it.
fn hotwords(view: &dyn View) -> Vec<(String, Vec<u8>)> {
    let mut seen: Vec<(String, Vec<u8>)> = view
        .scan(&TABLE_ENTITY, &[])
        .into_iter()
        .filter_map(|(key, row)| row.read::<EntityBody>().map(|e| (e.label, key)))
        .filter(|(label, _)| !label.trim().is_empty())
        .collect();
    seen.sort();
    seen.dedup_by(|a, b| a.0 == b.0);
    seen
}

/// The hotword score that follows the model in force: the `tuned` entry with an adapter, else `stock`.
fn hotword_score(value: &Value, tuned: bool) -> Option<u32> {
    let entry = value.as_map()?.get(if tuned { "tuned" } else { "stock" })?;
    u32::try_from(entry.as_int()?).ok()
}

impl CompiledBody for AsrBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if n == &verbs::CLIP_KEEP => self.clip_keep(cx, input, core),
            n if n == &verbs::CLIP_DROP => self.clip_drop(cx, view, input),
            n if n == &verbs::CLIP_CORRECT => self.clip_correct(cx, view, input),
            n if n == &verbs::CLIPS_LIST => self.clips_list(cx, view, input),
            n if n == &verbs::VOCABULARY_READ => self.vocabulary_read(cx, view, input),
            n if n == &verbs::ADAPTERS_LIST => self.adapters_list(cx, view, input),
            n if n == &verbs::ADAPTER_PROMOTE => self.adapter_promote(cx, view, input),
            n if n == &verbs::ADAPTER_BACK => self.adapter_back(cx, view, input),
            n if n == &verbs::TUNE => self.tune(cx, view, input, core),
            n if n == &verbs::RUN_READ => self.run_read(cx, view, input),
            n if n == &verbs::TUNE_DUE => self.tune_due(cx, view, input, core),
            n if n == &verbs::RUN_SETTLE => self.run_settle(cx, view, input, core),
            n if n == &verbs::LABEL_OWED => self.label_owed(cx, view, input, core),
            n if n == &verbs::SLOT_SERVE => self.slot_serve(cx, view, input, core),
            n if n == &verbs::SLOT_DESCRIBE => self.slot_describe(cx, input, core),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is no entry of this pack"))),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{hook} is no hook of this pack")))
    }
}
