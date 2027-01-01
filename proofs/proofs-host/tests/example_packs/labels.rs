//! The core delivers changed keys. A label requires the note still to be shown.

use super::{Act, Example, answer};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::RecordBody;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape};
use core_pack_api::{
    ActContext, Answer, BodyForm, Callers, CoreCalls, Declaration, EffectDecl, HeardChanges, HeardHow, PortCall,
    PortDecl, PortOperation, Reach, Undo, VerbDecl, Version,
};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("labels");

pub const HEARD_KIND: Name = Name::new("notes.note");

pub const HEARD: Name = Name::new("labels.heard");

pub const KIND_LABEL: Name = Name::new("labels.label");

pub const KEY_MAKER: Name = Name::new("labels.maker");

pub const PLAIN: Name = Name::new("labels.plain");

pub mod port {
    use core_pack_api::base::register::Name;
    pub const MAKER: Name = Name::new("labels.maker_port");

    pub const MAKE: Name = Name::new("labels.maker_port.make");
    pub const FORM_REQUEST: Name = Name::new("labels.form.make_request");
    pub const FORM_MADE: Name = Name::new("labels.form.made");
}

const UNREADABLE: Name = Name::new("labels.unreadable");
const EFFECT_ROWS: Name = Name::new("labels.rows");
const FORM_HEARD: Name = Name::new("labels.form.heard");
const FORM_COUNT: Name = Name::new("labels.form.count");

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Label {
    pub heard_at: Moment,
    pub position: u32,
    pub text: Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeRequest {
    pub bytes: Vec<u64>,
}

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
    let heard = VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(HEARD, FORM_HEARD, FORM_COUNT, classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS])
    };
    d.verbs = vec![heard.calling(port::MAKER, port::MAKE)];
    // The Grant the pack asks for itself: the power its job runs under, and the read that shows it the notes.
    d.grant_asked.powers = [powers::WORK, powers::READ].into_iter().collect();
    d.keys = vec![KeyDecl::new(
        KEY_MAKER,
        Value::Name(PACK),
        Value::Name(PACK),
        CompareRule::NotComparable,
    )];
    d.ports_offered = vec![
        PortDecl::new(port::MAKER, port::FORM_REQUEST, port::FORM_MADE).with(PortOperation::new(
            port::MAKE,
            Reach::Inside,
            port::FORM_REQUEST,
            port::FORM_MADE,
        )),
    ];
    d.words.error_words = vec![UNREADABLE];
    d
}

pub(super) fn body() -> Example {
    Example(declaration(), call)
}

pub fn label_key(note: &RowKey) -> RowKey {
    RowKey::new(KIND_LABEL, note.key.clone())
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(UNREADABLE, format!("{what} does not read as its form"))
}

fn call(Act { cx, view, input, core, .. }: Act<'_>) -> Result<Answer, Refusal> {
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
    let texts = texts(cx, core, &wanted)?;
    for (position, ((note_key, note), text)) in wanted.iter().zip(texts).enumerate() {
        let label = Label { heard_at: cx.at, position: position as u32, text };
        batch = batch.put(
            Draft::in_form(label_key(note_key), KIND_LABEL, note.place, &label).map_err(|_| unreadable("the label"))?,
        );
    }

    Ok(answer(&(wanted.len() as u64), batch))
}

// One port call per stretch keeps replay order stable.
fn texts(cx: &ActContext, core: &dyn CoreCalls, wanted: &[(RowKey, Row)]) -> Result<Vec<Name>, Refusal> {
    let maker = cx
        .settings
        .get(&KEY_MAKER)
        .and_then(Value::as_name)
        .filter(|maker| *maker != &PACK);
    let Some(maker) = maker.filter(|_| !wanted.is_empty()) else {
        return Ok(vec![PLAIN; wanted.len()]);
    };
    let bytes = wanted
        .iter()
        .map(|(_, note)| note.read::<RecordBody>().map_or(0, |body| body.text.len() as u64))
        .collect();
    let request = postcard::to_allocvec(&MakeRequest { bytes }).expect("plain data");
    // The entry that hears is never held, so a filler that waits is a refusal here: `.answered()` says so.
    let answer = core
        .call_port(&PortCall::new(port::MAKER, port::MAKE).filled_by(maker.clone()), &request, None)
        .answered()?;
    let made: Made = postcard::from_bytes(&answer).map_err(|_| unreadable("the label-maker's answer"))?;
    if made.labels.len() != wanted.len() {
        return Err(unreadable("the label-maker's answer (one label for each note)"));
    }
    Ok(made.labels)
}
