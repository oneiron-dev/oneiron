//! The compiled body of the critic pack. A body does not write: it answers a batch the Gate applies
//! whole. Every row it writes is a row of one of its five tables with a reader rule, written with
//! the rows it was made from (`put_table_row`), so the readers of the reviewed row read it and an
//! erase of the reviewed row reaches it. (The kinds are tables until CRIT-DERIVED-SOURCE is open
//! through the Gate: NOTES.md says which rows will be put with `put_table_row_in_batch`.)

mod read;
mod review;
mod verdict;

use crate::declaration::declaration;
use crate::forms::ReviewBody;
use crate::rules::Bounds;
use crate::{keys, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InputRead,
    Pin, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The purposes of the ids this body makes, each from the act that made the row (`cx.act`).
const REVIEW_PURPOSE: Purpose = Purpose::new("critic.review.id");
const FINDING_PURPOSE: Purpose = Purpose::new("critic.finding.id");
const TRIAGE_PURPOSE: Purpose = Purpose::new("critic.triage.id");
const OUTCOME_PURPOSE: Purpose = Purpose::new("critic.outcome.id");
const SUBJECT_PURPOSE: Purpose = Purpose::new("critic.subject.id");

/// The compiled body. It holds its own declaration and pin.
#[derive(Clone, Debug)]
pub struct CriticBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for CriticBody {
    fn default() -> Self {
        CriticBody::new()
    }
}

impl CriticBody {
    pub fn new() -> CriticBody {
        let declaration = declaration();
        let pin = declaration.pin();
        CriticBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("every kind the body writes is declared")
    }

    /// The input's frame and its arguments in the verb's form.
    fn input<T: DeserializeOwned>(
        &self,
        name: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<(InputRead, T), Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| no_entry(name))?;
        let frame = read_input(verb, &cx.place, input)?;
        let args = postcard::from_bytes(&frame.args).map_err(|_| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the arguments of {name} do not read as its form"),
            )
        })?;
        Ok((frame, args))
    }
}

impl CompiledBody for CriticBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        use core_pack_api::decls::grant::HolderKind;
        use core_pack_api::rows::memory::WriterClass;
        if name != &verbs::OUTCOME_OWNER_VERDICT {
            return Ok(PowerRequirement::ordinary());
        }
        let (_, _): (_, crate::forms::OwnerVerdictArgs) = self.input(name, cx, input)?;
        let person = cx.actor.kind == HolderKind::Person
            && pick
                .writer()
                .is_some_and(|w| matches!(w.class, WriterClass::Human | WriterClass::Agent));
        if !person {
            return Err(Refusal::new(
                words::NOT_A_PERSON,
                format!(
                    "{} is a person's own act: a pack or a machine gives no verdict",
                    verbs::OUTCOME_OWNER_VERDICT
                ),
            ));
        }
        if pick.called_by_a_body() {
            return Err(Refusal::new(
                words::NOT_THE_OWNER,
                format!(
                    "{} requires a direct call with verdict authority",
                    verbs::OUTCOME_OWNER_VERDICT
                ),
            ));
        }
        Ok(PowerRequirement::act_power())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &verbs::REVIEW_RUN {
            self.review_run(cx, view, input, core)
        } else if name == &verbs::FINDING_ADD {
            self.finding_add(cx, view, input, core)
        } else if name == &verbs::TRIAGE_MAKE {
            self.triage_make(cx, view, input, core)
        } else if name == &verbs::OUTCOME_RECORD {
            self.outcome_record(cx, view, input, core)
        } else if name == &verbs::OUTCOME_OWNER_VERDICT {
            self.owner_verdict(cx, view, input, core)
        } else if name == &verbs::OUTCOME_HEARD {
            self.outcome_heard(cx, view, input, core)
        } else if name == &verbs::GET {
            self.get(cx, view, input)
        } else if name == &verbs::LIST {
            self.list(cx, view, input)
        } else {
            Err(no_entry(name))
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_entry(hook))
    }
}

fn no_entry(name: &Name) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("{name} is no entry of the critic pack"),
    )
}

/// The bounds in force for this act, each from its key; a key that is not set bounds nothing.
fn bounds(cx: &ActContext) -> Bounds {
    let most = |key: &Name| match cx.settings.get(key) {
        None | Some(Value::Absent) => usize::MAX,
        Some(value) => {
            let most = value.as_int().and_then(|most| usize::try_from(most).ok());
            most.unwrap_or(0)
        }
    };
    Bounds {
        ref_bytes: most(&keys::REF_BYTES_MAX),
        id_bytes: most(&keys::ID_BYTES_MAX),
        flaw_kind_bytes: most(&keys::FLAW_KIND_BYTES_MAX),
        lens_bytes: most(&keys::LENS_BYTES_MAX),
        edit_bytes: most(&keys::EDIT_BYTES_MAX),
    }
}

fn setting_int(cx: &ActContext, key: &Name, default: i64) -> i64 {
    match cx.settings.get(key) {
        Some(Value::Int(value)) => *value,
        _ => default,
    }
}

fn needs_anchor(cx: &ActContext) -> bool {
    matches!(
        cx.settings.get(&keys::OUTCOME_NEEDS_ANCHOR),
        Some(Value::Bool(true))
    )
}

/// Who writes: the act's PROVED writer, as Memory's door reads it (a human, an agent, or outside the vault's
/// people for a pack's own act); a body chooses no class. A Memory made for no act (a stand-in) names none: the
/// proved actor is then written as an agent, which claims no person.
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let writer = core.memory().writer().unwrap_or(Writer {
        id: cx.actor.id,
        class: WriterClass::Agent,
    });
    WriteContext { writer, at: cx.at }
}

/// An id made by this act for one of its rows.
fn made_by_act(purpose: Purpose, cx: &ActContext) -> Id {
    Id::of(purpose, &[&cx.act.to_stored()])
}

/// The key of a review: its id.
pub fn review_key(review: &Id) -> RowKey {
    RowKey::by_id(crate::kinds::REVIEW, *review)
}

/// The key of a row of one review (a finding, a triage, an outcome): the review's id, `/`, its own id.
pub fn part_key(table: Name, review: &Id, own: &Id) -> RowKey {
    RowKey::new(
        table,
        [
            review.to_stored().as_slice(),
            b"/",
            own.to_stored().as_slice(),
        ]
        .concat(),
    )
}

/// The rows a triage is written from: the reviewed row, then every finding it read (rows of the pack's own table,
/// each written from the reviewed row and its served rows). Memory gives the triage only to the readers of all of
/// them and of their own sources, so a reader barred from one served row of one finding is not given that
/// finding's id, verdict and severity in the triage; and an erase of one finding takes the triage (the core's page 14).
pub(crate) fn triage_sources(subject: &RowKey, review: &Id, findings: &[Id]) -> Vec<RowKey> {
    std::iter::once(subject.clone())
        .chain(
            findings
                .iter()
                .map(|finding| part_key(crate::kinds::FINDING, review, finding)),
        )
        .collect()
}

/// How many findings were written for a review: its rows of `critic.finding_id`, one for each finding, written once
/// and so kept apart by their keys when two machines exchange (a count in one field of the review's row merges by
/// the later stamp: two findings written on two machines left 1).
pub(crate) fn findings_written(view: &dyn View, review: &Id) -> u32 {
    view.scan(&crate::kinds::FINDING_ID, &review_prefix(review))
        .len() as u32
}

fn review_prefix(review: &Id) -> Vec<u8> {
    [review.to_stored().as_slice(), b"/"].concat()
}

/// The key of one review under its reviewed row in `critic.review_of`: the row's fingerprint, `/`, the review's id.
fn review_of_key(subject: &RowKey, review: &Id) -> RowKey {
    RowKey::new(
        crate::kinds::REVIEW_OF,
        [
            subject_prefix(subject).as_slice(),
            review.to_stored().as_slice(),
        ]
        .concat(),
    )
}

fn subject_prefix(subject: &RowKey) -> Vec<u8> {
    review_prefix(&Id::of(SUBJECT_PURPOSE, &[&output(subject)]))
}

/// The reviews of one reviewed row, read by that row's prefix: no review of another row is read.
fn reviews_of(view: &dyn View, subject: &RowKey) -> Vec<Id> {
    view.scan(&crate::kinds::REVIEW_OF, &subject_prefix(subject))
        .into_iter()
        .filter_map(|(key, _)| own_id(&key))
        .collect()
}

/// The own id of a part's key (after the review's id and `/`).
fn own_id(key: &[u8]) -> Option<Id> {
    key.get(34..).and_then(Id::from_stored)
}

/// A row in its stored form, or the pack's refusal for a row that does not read.
fn row_in_form<T: Serialize + DeserializeOwned>(row: &Row) -> Result<T, Refusal> {
    row.read_in_form::<T>().map_err(|_| {
        Refusal::new(
            words::ROW_UNREADABLE,
            format!("a row of {} does not read in its form", row.kind),
        )
    })
}

fn draft<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind, place, value)
        .map_err(|_| Refusal::new(words::ROW_UNREADABLE, "a row of the pack does not encode"))
}

/// A record or an entity of Memory's that this act's view gives at its place: a key a caller names (an anchor, a
/// served row) is taken only so; a key of any other table, or out of reach, is none.
fn memory_row_at_hand(view: &dyn View, cx: &ActContext, key: &RowKey) -> bool {
    [TABLE_RECORD, TABLE_ENTITY].contains(&key.table)
        && view
            .get(key)
            .is_some_and(|row| row.place.is_inside(&cx.place))
}

/// A review at the act's place: a review out of reach answers as one that is not there.
fn review_at(view: &dyn View, cx: &ActContext, review: &Id) -> Result<(Row, ReviewBody), Refusal> {
    let row = view
        .get(&review_key(review))
        .filter(|row| row.place.is_inside(&cx.place))
        .ok_or_else(|| {
            Refusal::new(
                words::NO_SUCH_REVIEW,
                "no review with that id at this place",
            )
        })?;
    let body = row_in_form(&row)?;
    Ok((row, body))
}

/// Rows of one review in one table, each with its own id, as the view gives them.
fn parts_of<T: Serialize + DeserializeOwned>(
    view: &dyn View,
    table: &Name,
    review: &Id,
) -> Result<Vec<(Id, T)>, Refusal> {
    view.scan(table, &review_prefix(review))
        .into_iter()
        .map(|(key, row)| {
            let id = own_id(&key).ok_or_else(|| {
                Refusal::new(
                    words::ROW_UNREADABLE,
                    format!("a key of {table} does not read"),
                )
            })?;
            Ok((id, row_in_form(&row)?))
        })
        .collect()
}

fn output<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms encode: plain data")
}
