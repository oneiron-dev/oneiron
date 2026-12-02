//! The witness of a use: a run's load of a version (a `skills.load` record the caller is shown) was a use. A load
//! alone is not a use and a use is not a cause: only a witnessed use puts a version among what a judged run rode.

use super::judge::refuse_the_doer_of;
use super::{AttributionBody, done, read_of_neighbour, row_in_form, writer};
use crate::forms::{LoadSeen, RetractArgs, TaskRef, TaskResultRow, TaskSeenHead, UseRow, WitnessArgs, Witnessed};
use crate::{kinds, others, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{RecordBody, TABLE_RECORD};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls};

/// Ceiling in code on the bytes of a load's field (the JSON of five short fields; rule 5).
const MAX_LOAD_FIELD_BYTES: usize = 16 * 1024;

impl AttributionBody {
    pub(super) fn witness(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args: WitnessArgs = self.args(&verbs::WITNESS, cx, input)?;
        let row = view
            .get(&args.load)
            .filter(|row| args.load.table == TABLE_RECORD && row.kind == others::SKILLS_LOAD && row.place.is_inside(&cx.place))
            .ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "no load of a skill with that key at this place"))?;
        let load = load_of(&row.read::<RecordBody>().ok_or_else(|| unreadable_load("the record does not read"))?)?;
        refuse_the_doers_of_run(cx, view, core, load.run)?;
        let key = use_key(&args.load);
        let used = UseRow { run: load.run, skill: load.skill, hash: load.hash, how: args.how };
        let draft = Draft::in_form(key.clone(), kinds::USE, row.place, &used).map_err(|_| Refusal::new(words::ROW_UNREADABLE, "a row of the pack does not encode"))?;
        let batch = core.memory().put_table_row(view, self.kind(&kinds::USE), &writer(cx, core), draft, std::slice::from_ref(&args.load))?;
        done(&Witnessed { use_row: key }, batch)
    }

    pub(super) fn retract(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args: RetractArgs = self.args(&verbs::WITNESS_RETRACT, cx, input)?;
        let row = view
            .get(&args.use_row)
            .filter(|row| args.use_row.table == kinds::USE && row.place.is_inside(&cx.place))
            .ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "no witnessed use with that key at this place"))?;
        let used: UseRow = row_in_form(&row)?;
        refuse_the_doers_of_run(cx, view, core, used.run)?;
        done(&Witnessed { use_row: args.use_row.clone() }, Batch::new().delete(args.use_row))
    }
}

/// The doer of the run a load names, and the one who ended it, report no use of it (FIX 3611, 3103, 1877: the doer
/// does not report on itself), read as `attribution.judge` reads them: the run's task (the run itself, or the task
/// of the result that names it as its try) with `tasks.get` as the caller, and the writer of every result of it
/// the act is shown. A run whose task the caller cannot read: `attribution.doer_unknown`.
fn refuse_the_doers_of_run(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, run: Id) -> Result<(), Refusal> {
    let results: Vec<TaskResultRow> = view
        .scan(&others::TASKS_RESULT, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<TaskResultRow>().ok())
        .filter(|result| result.task == run || result.attempt == Some(run))
        .collect();
    let task = results.iter().find(|result| result.attempt == Some(run)).map_or(run, |result| result.task);
    let frame = ActInput { args: super::output(&TaskRef { task }), ..ActInput::default() };
    let seen: TaskSeenHead = read_of_neighbour(core, &others::TASKS_GET, frame)
        .ok_or_else(|| Refusal::new(words::DOER_UNKNOWN, "the task of the run cannot be read with tasks.get by this caller"))?;
    let doers: Vec<Id> = seen.holder.into_iter().chain(seen.assignee).chain(results.iter().map(|result| result.by)).collect();
    refuse_the_doer_of(cx, &doers)
}

/// The key of the one use a load witnesses: made from the load's key.
fn use_key(load: &RowKey) -> RowKey {
    RowKey::by_id(kinds::USE, Id::of(Purpose::new("attribution.use.id"), &[&load.key]))
}

/// The load a `skills.load` record holds: its one field `load`, the JSON of `LoadSeen` in lower-case hex.
fn load_of(record: &RecordBody) -> Result<LoadSeen, Refusal> {
    let field = record.fields.get("load").ok_or_else(|| unreadable_load("the record has no field `load`"))?;
    if field.len() > MAX_LOAD_FIELD_BYTES * 2 {
        return Err(unreadable_load("the field `load` is past its ceiling in code"));
    }
    let bytes = unhex(field).ok_or_else(|| unreadable_load("the field `load` is no lower-case hex"))?;
    serde_json::from_slice(&bytes).map_err(|_| unreadable_load("the field `load` does not read as a load"))
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    text.as_bytes().chunks(2).map(|pair| Some(digit(pair[0])? << 4 | digit(pair[1])?)).collect()
}

fn unreadable_load(why: &str) -> Refusal {
    Refusal::new(words::ROW_UNREADABLE, format!("a load of a skill does not read: {why}"))
}

#[cfg(test)]
mod tests {
    use super::unhex;
    use proptest::prelude::*;

    proptest! {
        /// The field `load` is lower-case hex: any bytes written so read back, and a byte that is no lower-case hex
        /// digit, or an odd length, reads as nothing.
        #[test]
        fn lower_case_hex_reads_back_and_anything_else_reads_as_nothing(bytes in proptest::collection::vec(any::<u8>(), 0..64), cut in 0usize..64) {
            let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            prop_assert_eq!(unhex(&hex), Some(bytes.clone()));
            prop_assert_eq!(unhex(&hex.to_uppercase()).is_some(), !hex.chars().any(|c| c.is_ascii_alphabetic()));
            if !hex.is_empty() {
                prop_assert_eq!(unhex(&hex[..hex.len() - 1]), None);
                let at = cut % hex.len();
                let mut broken = hex.clone().into_bytes();
                broken[at] = b'g';
                prop_assert_eq!(unhex(std::str::from_utf8(&broken).unwrap()), None);
            }
        }
    }
}
