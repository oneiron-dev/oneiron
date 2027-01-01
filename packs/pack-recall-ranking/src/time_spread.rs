//! The spread of ranked rows over time: the rows stand in stretches of time, and the stretches give
//! their rows in turn, each its best first, so that an answer comes from across the time and not from
//! where the most rows are. It moves no row inside its stretch and no score.

use crate::forms::TimeWindow;
use core_pack_api::rows::scope::{Moment, Window};
use std::collections::HashMap;

/// The two clocks of a row: the time a claim says it holds or the moment a record says it occurred, and when the vault
/// learned the row.
pub type Clocks = (Option<Window>, Moment);

/// The order to serve `rows` in, which stand best first, so that each of at most `most` stretches of
/// time gives one row in its turn; and how many stretches hold a row.
///
/// A window is cut into `most` equal parts, and rows whose time lies outside it stand after all
/// others. With none, the stretches are made where the rows are: around the best row, then each
/// around the time farthest from those before it, and a row is of the stretch nearest to it. So a
/// time no row speaks of takes no turn, and a crowded one takes no more than one.
pub fn spread_over_time(
    rows: &[Clocks],
    window: Option<TimeWindow>,
    most: u32,
) -> (Vec<usize>, u32) {
    let within = window.map_or(Window::ALWAYS, |window| Window {
        from: window.from_ms.map(Moment),
        until: window.until_ms.map(Moment),
    });
    let times: Vec<Option<u64>> = rows.iter().map(|row| time_in(row, &within)).collect();
    let stretches = match window {
        Some(_) => equal_parts(&within, &times, most),
        None => around_the_farthest(&times, most),
    };
    // A stretch has its turn where its best row stands among the best of the others.
    let mut given: HashMap<u64, (usize, usize)> = HashMap::new();
    let mut turn_of = |stretch: u64| {
        let place = given.len();
        let (place, rows) = given.entry(stretch).or_insert((place, 0));
        *rows += 1;
        (*rows, *place)
    };
    let turns: Vec<(usize, usize)> = stretches
        .into_iter()
        .map(|stretch| stretch.map_or((usize::MAX, 0), &mut turn_of))
        .collect();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|row| turns[*row]);
    (order, u32::try_from(given.len()).unwrap_or(most))
}

/// The time of a row inside a window: when what it says occurred, as a served row says it, where that
/// meets the window; else when the vault learned it. `None`: neither lies in the window.
fn time_in((occurred, learned): &Clocks, within: &Window) -> Option<u64> {
    let held = occurred.filter(|held| held.meets(within));
    let occurred = held.map(|held| held.from.or(held.until).max(within.from));
    let time = occurred.unwrap_or(Some(*learned).filter(|at| within.contains(*at)));
    time.map(|at| at.0)
}

/// The equal part of the window each time lies in. An end the window leaves open is the first or the
/// last of the times.
fn equal_parts(within: &Window, times: &[Option<u64>], most: u32) -> Vec<Option<u64>> {
    let inside = || times.iter().flatten().copied();
    let from = within.from.map_or(inside().min(), |from| Some(from.0));
    let until = within.until.map(|until| until.0.saturating_sub(1));
    let (from, last) = (from.unwrap_or(0), until.or(inside().max()).unwrap_or(0));
    let length = u128::from(last.saturating_sub(from)) + 1;
    let part = |at: u64| {
        let gone = u128::from(at.min(last).saturating_sub(from));
        (gone * u128::from(most) / length) as u64
    };
    times.iter().map(|at| at.map(part)).collect()
}

/// The stretch of each time, by the order they are made in: around the first of the times, then
/// around the one farthest from every stretch so far (of some as far, the first), until there are
/// `most` or none is away from all.
fn around_the_farthest(times: &[Option<u64>], most: u32) -> Vec<Option<u64>> {
    // How far the nearest stretch is from each time, and which it is.
    let mut nearest: Vec<Option<(u64, u64)>> = Vec::new();
    nearest.extend(times.iter().map(|at| at.map(|_| (u64::MAX, 0))));
    for stretch in 0..u64::from(most) {
        let farthest = nearest.iter().flatten().map(|(away, _)| *away).max();
        let Some(farthest) = farthest.filter(|away| *away > 0) else {
            break;
        };
        let is_it = |near: &Option<(u64, u64)>| near.is_some_and(|(away, _)| away == farthest);
        let centre = nearest.iter().position(is_it).and_then(|row| times[row]);
        for (at, near) in times.iter().zip(&mut nearest) {
            let (Some(at), Some(centre), Some(near)) = (at, centre, near.as_mut()) else {
                continue;
            };
            let away = at.abs_diff(centre);
            if away < near.0 {
                *near = (away, stretch);
            }
        }
    }
    let stretch_of = |near: Option<(u64, u64)>| near.map(|(_, stretch)| stretch);
    nearest.into_iter().map(stretch_of).collect()
}
