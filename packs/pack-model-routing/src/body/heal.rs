//! The heal counts: a caller's loop reports each reply of a model that it healed, and a read gives the count of one
//! model at the caller's place. Counts and a moment, never a word of a reply. The steer of the order of offers by
//! the count is not built: it waits for a ruling on how much a heal weighs.

use super::catalogue::key_at;
use super::{Act, bounded_name, encode, read, unreadable};
use crate::forms::{HealCount, HealReport, Model, Named};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey};

fn count_key(model: &str, place: &Place) -> RowKey {
    key_at(&kinds::HEAL, model, place)
}

/// A heal verb names a model by the id of a `model.model` row in force for its act (at the act's place or above
/// it). A model that no such row names, there or not shown here, is one word: the caller learns nothing more.
fn in_force(act: &Act<'_>, model: &str) -> Result<(), Refusal> {
    bounded_name(model, "the model's id")?;
    let named = |row: &core_pack_api::rows::store::Row| act.in_force(row) && row.read_in_form::<Model>().is_ok_and(|row| row.id == model);
    if act.view.scan(&kinds::MODEL, &[]).iter().any(|(_, row)| named(row)) {
        return Ok(());
    }
    Err(Refusal::new(words::NO_SUCH_ROW, "no model of this id is in force at this place"))
}

/// `model.heal.report`: adds one healed reply and its repairs to the model's count at the act's own place. The
/// count's row is read and put in one commit, which expects the row as it was read: a report that ran beside
/// another on this machine is refused and may be sent again, and neither is lost.
pub(super) fn report(act: &Act<'_>) -> Result<Answer, Refusal> {
    let HealReport { model, repairs } = read(&act.input.args, "the heal report")?;
    if repairs == 0 {
        return Err(Refusal::new(words::NO_REPAIR, "a heal report names at least one repair"));
    }
    in_force(act, &model)?;
    let key = count_key(&model, &act.cx.place);
    let held = act.view.get(&key);
    // The one writer of the row must never be shut out of it: a row that no longer reads as its form counts from
    // zero again.
    let before = held.as_ref().and_then(|row| row.read_in_form::<HealCount>().ok()).unwrap_or_default();
    let last_at = before.last_at.into_iter().chain([act.cx.at]).max();
    let count = HealCount { model, replies: before.replies.saturating_add(1), repairs: before.repairs.saturating_add(u64::from(repairs)), last_at };
    let expected = held.map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let draft = Draft::in_form(key.clone(), kinds::HEAL, act.cx.place, &count).map_err(|_| unreadable("the heal count"))?;
    Ok(Answer { output: encode(&count), batch: Batch::new().expect(key, expected).put(draft), ..Answer::default() })
}

/// `model.heal.count`: the count of one model at the caller's place; zero and no moment where none was reported.
pub(super) fn count(act: &Act<'_>) -> Result<Answer, Refusal> {
    let Named { name } = read(&act.input.args, "the model's id")?;
    in_force(act, &name)?;
    let held = act.view.get(&count_key(&name, &act.cx.place)).and_then(|row| row.read_in_form::<HealCount>().ok());
    let count = held.unwrap_or(HealCount { model: name, ..HealCount::default() });
    Ok(Answer { output: encode(&count), ..Answer::default() })
}

/// The heal counts that go with the remove of the model's row `removed` (id `model`, at the act's place): the
/// model's counts at that place and inside it that no other row of the model stays in force for.
pub(super) fn counts_going_with(act: &Act<'_>, model: &str, removed: &RowKey) -> Vec<RowKey> {
    let others: Vec<Place> = act.view.scan(&kinds::MODEL, &[]).into_iter().filter(|(key, row)| key != &removed.key && row.read_in_form::<Model>().is_ok_and(|row| row.id == model)).map(|(_, row)| row.place).collect();
    let goes = |place: &Place| place.is_inside(&act.cx.place) && !others.iter().any(|other| place.is_inside(other));
    let prefix = [model.as_bytes(), &[0]].concat();
    let counts = act.view.scan(&kinds::HEAL, &prefix).into_iter().filter(|(_, row)| goes(&row.place) && row.read_in_form::<HealCount>().is_ok_and(|count| count.model == model));
    counts.map(|(key, _)| RowKey::new(kinds::HEAL, key)).collect()
}
