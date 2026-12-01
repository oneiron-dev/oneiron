//! Line's lookup: the line of a place in a unit (a verb that pays "from the line of its place", a job declared paid).
//!
//! The Gate hands in the act's place and the parents of that place as values (the ancestors of Scope's chain of
//! parents: each ancestor's place with its distance). The line of the place is the one line in the quote's unit that
//! sits at the place itself or, when none sits there, at the nearest place above it. Two lines of that unit equally
//! near are refused with both named: Line picks neither. Who pays the line found is not judged here:
//! [`crate::judge_payer`] judges it as it judges a line the input names, so another payer's line is found only for
//! that payer to be asked.

use crate::rows::{LineRow, TABLE_LINE, unreadable};
use crate::words;
use core_base::register::{Name, Refusal};
use core_rows::scope::Place;
use core_rows::store::View;

/// The line of `place` in the unit named `unit`, from the lines on this machine. `above`: the parents of the place,
/// each with its distance. `None`: no line of that unit sits at the place or above it. A line row that cannot be read
/// refuses, because it may be the nearest.
pub fn line_of_place(view: &dyn View, place: &Place, above: &[(u32, Place)], unit: &Name) -> Result<Option<LineRow>, Refusal> {
    let lines: Result<Vec<LineRow>, Refusal> =
        view.scan(&TABLE_LINE, &[]).into_iter().map(|(_, row)| row.read().ok_or_else(|| unreadable("a line"))).collect();
    nearest_line(lines?, place, above, unit)
}

/// The judgement of [`line_of_place`], on values alone: the same for every order of `lines` and of `above`.
pub(crate) fn nearest_line(lines: Vec<LineRow>, place: &Place, above: &[(u32, Place)], unit: &Name) -> Result<Option<LineRow>, Refusal> {
    // How near a place is: the place itself, then each parent by its shortest distance.
    let steps = |at: &Place| match at == place {
        true => Some(0),
        false => above.iter().filter(|(_, parent)| parent == at).map(|(distance, _)| u64::from(*distance) + 1).min(),
    };
    let mut near: Vec<(u64, LineRow)> =
        lines.into_iter().filter(|line| line.unit.name == *unit).filter_map(|line| steps(&line.place).map(|s| (s, line))).collect();
    near.sort_by_key(|(steps, line)| (*steps, line.line));
    let nearest = near.first().map(|(steps, _)| *steps);
    near.retain(|(steps, _)| Some(*steps) == nearest);
    if near.len() > 1 {
        let both: Vec<String> = near.iter().map(|(_, line)| line.line.0.to_string()).collect();
        return Err(Refusal::new(
            words::TWO_LINES_OF_PLACE,
            format!("the lines {} are in {unit} and equally near the place; Line picks neither: the act names the line that pays", both.join(" and ")),
        ));
    }
    Ok(near.pop().map(|(_, line)| line))
}
