//! Find a line by unit and distance. The Gate passes Scope's ancestors and asks
//! [`crate::judge_payer`] for permission even when one line is unambiguously closest.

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
    // Offset the ancestors so even a zero-distance parent ranks below the place.
    let steps = |at: &Place| match at == place {
        true => Some(0),
        false => above.iter().filter(|(_, parent)| parent == at).map(|(distance, _)| u64::from(*distance) + 1).min(),
    };
    let mut nearest = u64::MAX;
    let mut near = Vec::new();
    for line in lines.into_iter().filter(|line| line.unit.name == *unit) {
        let Some(distance) = steps(&line.place) else { continue };
        if distance < nearest {
            nearest = distance;
            near.clear();
        }
        if distance == nearest {
            near.push(line);
        }
    }
    if near.len() > 1 {
        near.sort_unstable_by_key(|line| line.line);
        let both: Vec<String> = near.iter().map(|line| line.line.0.to_string()).collect();
        return Err(Refusal::new(
            words::TWO_LINES_OF_PLACE,
            format!("the lines {} are in {unit} and equally near the place; Line picks neither: the act names the line that pays", both.join(" and ")),
        ));
    }
    Ok(near.pop())
}
