//! The heal counts: a caller's loop reports each reply of a model that it healed, and a read gives the count of one
//! model at the caller's place. Counts and a moment, never a word of a reply. The steer of the order of offers by
//! the count is not built: it waits for a ruling on how much a heal weighs, and a steer must not read a sum another
//! machine also counts (each machine keeps its own: the kind stays on one machine).

use super::catalogue::key_at;
use super::{Act, bounded_name, encode, read};
use crate::forms::{HealCount, HealReport, Model, Named};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};

fn count_key(model: &str, place: &Place) -> RowKey {
    key_at(&kinds::HEAL, model, place)
}

/// The one sentence for a model no row in force names, there or not shown here: the caller learns nothing more.
const NOT_IN_FORCE: &str = "no model of this id is in force at this place";

/// A heal verb names a model by the id of a `model.model` row in force for its act (at the act's place or above
/// it): those rows, each with the version read. A model that no such row names, there or not shown here, is one word
/// and one sentence.
fn in_force(act: &Act<'_>, model: &str) -> Result<Vec<(RowKey, Id)>, Refusal> {
    bounded_name(model, "the model's id")?;
    let named = |row: &Row| act.in_force(row) && row.read_in_form::<Model>().is_ok_and(|row| row.id == model);
    let rows: Vec<_> = act.view.scan(&kinds::MODEL, &[]).into_iter().filter(|(_, row)| named(row)).map(|(key, row)| (RowKey::new(kinds::MODEL, key), row.version())).collect();
    if rows.is_empty() {
        return Err(Refusal::new(words::NO_SUCH_ROW, NOT_IN_FORCE));
    }
    Ok(rows)
}

/// The count a report adds to: none held is zero. A row that does not read as its form is refused and left as it
/// is, never counted again from zero; the remove of the model's row takes it (`counts_going_with` takes a count by
/// its key, read or not), so no caller is shut out for ever.
fn count_held(held: Option<&Row>) -> Result<HealCount, Refusal> {
    let Some(row) = held else { return Ok(HealCount::default()) };
    row.read_in_form::<HealCount>().map_err(|_| Refusal::new(words::UNREADABLE, "the heal count of this model here does not read as its form: the remove of the model's row at this place takes it"))
}

/// `model.heal.report`: adds one healed reply and its repairs to the model's count at the act's own place. The
/// count's row is read and put in one commit, which expects the row as it was read AND every model row it was in
/// force by, at the version read: a report that ran beside another on this machine is refused and may be sent
/// again, and a report that commits after the remove of its model's row is refused, so it leaves no count behind.
pub(super) fn report(act: &Act<'_>) -> Result<Answer, Refusal> {
    let HealReport { model, repairs } = read(&act.input.args, "the heal report")?;
    if repairs == 0 {
        return Err(Refusal::new(words::NO_REPAIR, "a heal report names at least one repair"));
    }
    let models = in_force(act, &model)?;
    let key = count_key(&model, &act.cx.place);
    let held = act.view.get(&key);
    let before = count_held(held.as_ref())?;
    let last_at = before.last_at.into_iter().chain([act.cx.at]).max();
    let count = HealCount { model, replies: before.replies.saturating_add(1), repairs: before.repairs.saturating_add(u64::from(repairs)), last_at };
    let expected = held.map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let draft = Draft::in_form(key.clone(), kinds::HEAL, act.cx.place, &count).map_err(|_| super::unreadable("the heal count"))?;
    let batch = models.into_iter().fold(Batch::new().expect(key, expected), |batch, (row, version)| batch.expect(row, Expected::Version(version)));
    Ok(Answer { output: encode(&count), batch: batch.put(draft), ..Answer::default() })
}

/// `model.heal.count`: the count of one model at the caller's place; zero and no moment where none was reported.
pub(super) fn count(act: &Act<'_>) -> Result<Answer, Refusal> {
    let Named { name } = read(&act.input.args, "the model's id")?;
    in_force(act, &name)?;
    let count = HealCount { model: name.clone(), ..count_held(act.view.get(&count_key(&name, &act.cx.place)).as_ref())? };
    Ok(Answer { output: encode(&count), ..Answer::default() })
}

/// Adds to the remove of the model's row `removed` (id `model`, at the act's place) the heal counts that go with it:
/// the model's counts at that place and inside it that no other row of the model stays in force for, each taken by
/// its key (a row that does not read is taken too; one that reads names this model) and expected at the version read. The count at the act's own place, when it
/// goes and none was read, is expected absent: a report at that place that commits beside the remove refuses the
/// later of the two. Answers the batch and the number of counts it removes.
pub(super) fn counts_going_with(act: &Act<'_>, model: &str, removed: &RowKey, batch: Batch) -> (Batch, u32) {
    let others: Vec<Place> = act.view.scan(&kinds::MODEL, &[]).into_iter().filter(|(key, row)| key != &removed.key && row.read_in_form::<Model>().is_ok_and(|row| row.id == model)).map(|(_, row)| row.place).collect();
    let goes = |place: &Place| place.is_inside(&act.cx.place) && !others.iter().any(|other| place.is_inside(other));
    let prefix = [model.as_bytes(), &[0]].concat();
    let counts: Vec<(RowKey, Id)> = act.view.scan(&kinds::HEAL, &prefix).into_iter().filter(|(_, row)| goes(&row.place) && row.read_in_form::<HealCount>().map_or(true, |count| count.model == model)).map(|(key, row)| (RowKey::new(kinds::HEAL, key), row.version())).collect();
    let own = count_key(model, &act.cx.place);
    let batch = if goes(&act.cx.place) && !counts.iter().any(|(key, _)| key == &own) { batch.expect(own, Expected::Absent) } else { batch };
    let taken = counts.len() as u32;
    (counts.into_iter().fold(batch, |batch, (key, version)| batch.expect(key.clone(), Expected::Version(version)).delete(key)), taken)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::rows::store::Stamp;

    // A count row that does not read as its form is refused with `model.unreadable`, and the report starts no count
    // from zero over it; a row that reads gives its count, and none held is zero.
    #[test]
    fn a_heal_count_row_that_does_not_read_is_refused_as_unreadable_and_is_not_counted_again_from_zero() {
        let id = |text: &str| Id::of(Purpose::new("model-routing.heal-tests"), &[text.as_bytes()]);
        let stamp = Stamp { who: id("who"), when: Moment(1), basis: id("act"), machine: id("machine") };
        let place = Place::whole_world(id("home"));
        let broken = Row::new(kinds::HEAL, place, stamp.clone(), vec![0xff; 3]);
        let refusal = count_held(Some(&broken)).expect_err("a row that does not read is refused");
        assert_eq!(refusal.word, words::UNREADABLE, "{refusal}");
        assert!(refusal.why.contains("remove"), "the refusal names the way out: {refusal}");
        let held = HealCount { model: "family/a".into(), replies: 4, repairs: 9, last_at: Some(Moment(1)) };
        let draft = Draft::in_form(count_key("family/a", &place), kinds::HEAL, place, &held).expect("plain data");
        let row = Row::new(kinds::HEAL, place, stamp, draft.body);
        assert_eq!(count_held(Some(&row)).expect("a row that reads"), held);
        assert_eq!(count_held(None).expect("none held"), HealCount::default());
    }
}
