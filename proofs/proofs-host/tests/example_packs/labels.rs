//! The example of a pack that HEARS A CHANGE (need G2), modelled on the tagging pack: `labels` hears the notes
//! pack's kind and keeps one label row for each note it was told of.
//!
//! What it shows: the kinds in `hears`; the ONE job that hears and the verb of the same name that only the core
//! calls; the stretch it is handed (`HeardChanges`: a key, a kind and what happened, never the row); reading the
//! row through the view of its own act; and answering, which acknowledges the stretch in the commit of the batch.
//! It also shows both needs together: the entry that hears asks a filler for the label's text, when the Setting
//! `labels.maker` names one (`label_maker`). The filler is named by a Setting of this pack's own; the default is
//! this pack itself, which then makes a plain label and calls nobody.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::RecordBody;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HeardChanges, HeardHow, HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("labels");

/// The kind it hears: the notes pack's, by the name that pack publishes. A pack's crate names no other pack's
/// crate, so the name is spelt here a second time.
pub const HEARD_KIND: Name = Name::new("notes.note");

/// The entry that hears: the job, and the verb of the same name that only the core calls.
pub const HEARD: Name = Name::new("labels.heard");

/// One row per note it was told of, keyed by the note's own key and placed where the note is. An id, a name and a
/// moment: no word of the note.
pub const KIND_LABEL: Name = Name::new("labels.label");

/// The Setting that names the pack which makes a label's text; this pack's own name: a plain label, nobody asked.
pub const KEY_MAKER: Name = Name::new("labels.maker");

/// The label this pack makes itself.
pub const PLAIN: Name = Name::new("labels.plain");

/// The port a label-maker fills, and its one operation.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const MAKER: Name = Name::new("labels.maker_port");
    /// Request [`super::MakeRequest`], answer [`super::Made`].
    pub const MAKE: Name = Name::new("labels.maker_port.make");
    pub const FORM_REQUEST: Name = Name::new("labels.form.make_request");
    pub const FORM_MADE: Name = Name::new("labels.form.made");
}

const UNREADABLE: Name = Name::new("labels.unreadable");
const EFFECT_ROWS: Name = Name::new("labels.rows");
const FORM_HEARD: Name = Name::new("labels.form.heard");
const FORM_COUNT: Name = Name::new("labels.form.count");

/// A label: its text, and when and where in its stretch the note was heard (the order the notes were told in).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Label {
    pub heard_at: Moment,
    pub position: u32,
    pub text: Name,
}

/// The port's forms: how long each note's text is, one number for each note of the stretch that wants a label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeRequest {
    pub bytes: Vec<u64>,
}

/// The port's forms: one label for each number of the request, in its order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub labels: Vec<Name>,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_LABEL, KIND_LABEL, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    // The three lines of a pack that hears: the kinds, the one job, and its verb as an entry only the core calls.
    d.hears = vec![HEARD_KIND];
    d.jobs = vec![JobDecl::hearing(HEARD).under_power(powers::WORK)];
    let heard = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(HEARD, FORM_HEARD, FORM_COUNT, classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]) };
    d.verbs = vec![heard.calling(port::MAKER, port::MAKE)];
    // The Grant the pack asks for itself: the power its job runs under, and the read that shows it the notes.
    d.grant_asked.powers = [powers::WORK, powers::READ].into_iter().collect();
    d.keys = vec![KeyDecl::new(KEY_MAKER, Value::Name(PACK), Value::Name(PACK), CompareRule::NotComparable)];
    d.ports_offered = vec![PortDecl::new(port::MAKER, port::FORM_REQUEST, port::FORM_MADE).with(PortOperation::new(port::MAKE, Reach::Inside, port::FORM_REQUEST, port::FORM_MADE))];
    d.words.error_words = vec![UNREADABLE];
    d
}

pub fn body() -> LabelsBody {
    LabelsBody(declaration())
}

pub struct LabelsBody(Declaration);

/// The label row of a note: the same key in this pack's own table.
pub fn label_key(note: &RowKey) -> RowKey {
    RowKey::new(KIND_LABEL, note.key.clone())
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(UNREADABLE, format!("{what} does not read as its form"))
}

impl CompiledBody for LabelsBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        // Only the core makes this input: a caller's bytes never reach the entry.
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        // The notes of this stretch that want a label: told as written (or changed), still shown, not labelled yet.
        let mut wanted: Vec<(RowKey, Row)> = Vec::new();
        for change in &heard.changes {
            match (change.how, view.get(&change.key)) {
                (HeardHow::Written | HeardHow::Changed, Some(note)) => {
                    if view.get(&label_key(&change.key)).is_none() {
                        wanted.push((change.key.clone(), note));
                    }
                }
                // Archived, erased, or gone from this pack's sight since: the label goes. The label is read first:
                // this entry runs at the vault's level, and such an act deletes a row its view gave it.
                _ => {
                    if view.get(&label_key(&change.key)).is_some() {
                        batch = batch.delete(label_key(&change.key));
                    }
                }
            }
        }
        let texts = self.texts(cx, core, &wanted)?;
        for (position, ((note_key, note), text)) in wanted.iter().zip(texts).enumerate() {
            let label = Label { heard_at: cx.at, position: position as u32, text };
            batch = batch.put(Draft::in_form(label_key(note_key), KIND_LABEL, note.place, &label).map_err(|_| unreadable("the label"))?);
        }
        // Answering acknowledges: these changes are not told again. A refusal would move nothing.
        Ok(Answer { output: postcard::to_allocvec(&(wanted.len() as u64)).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

impl LabelsBody {
    /// One label's text for each wanted note: this pack's plain label, or what the pack named by the Setting
    /// answers. One call of the operation carries the whole stretch. (An act MAY call one operation several times,
    /// each with its own request; the calls are told apart by their order, so an act that runs again must make
    /// them in the same order.)
    fn texts(&self, cx: &ActContext, core: &dyn CoreCalls, wanted: &[(RowKey, Row)]) -> Result<Vec<Name>, Refusal> {
        let maker = cx.settings.get(&KEY_MAKER).and_then(Value::as_name).filter(|maker| *maker != &PACK);
        let Some(maker) = maker.filter(|_| !wanted.is_empty()) else { return Ok(vec![PLAIN; wanted.len()]) };
        let bytes = wanted.iter().map(|(_, note)| note.read::<RecordBody>().map_or(0, |body| body.text.len() as u64)).collect();
        let request = postcard::to_allocvec(&MakeRequest { bytes }).expect("plain data");
        // The entry that hears is never held, so a filler that waits is a refusal here: `.answered()` says so.
        let answer = core.call_port(&PortCall::new(port::MAKER, port::MAKE).filled_by(maker.clone()), &request, None).answered()?;
        let made: Made = postcard::from_bytes(&answer).map_err(|_| unreadable("the label-maker's answer"))?;
        if made.labels.len() != wanted.len() {
            return Err(unreadable("the label-maker's answer (one label for each note)"));
        }
        Ok(made.labels)
    }
}
