use crate::set_up::DAY;
use core_pack_api::rows::scope::{Moment, Window};
use pack_recall_ranking::forms::TimeWindow;
use pack_recall_ranking::time_spread::{Clocks, spread_over_time};
use proptest::prelude::*;
use std::collections::{BTreeSet, VecDeque};

fn turn_by_turn(spans: &[Option<usize>]) -> Vec<usize> {
    let mut seen = BTreeSet::new();
    let mut active = VecDeque::new();
    for span in spans.iter().flatten().copied().filter(|&s| seen.insert(s)) {
        let rows = (0..spans.len()).filter(|&i| spans[i] == Some(span));
        active.push_back(rows.collect::<VecDeque<_>>());
    }
    let mut order = Vec::new();
    while let Some(mut rows) = active.pop_front() {
        order.push(rows.pop_front().unwrap());
        if !rows.is_empty() {
            active.push_back(rows);
        }
    }
    order.extend((0..spans.len()).filter(|&i| spans[i].is_none()));
    order
}

proptest! {
    #[test]
    fn each_stretch_of_time_gives_its_best_row_in_its_turn(
        rows in proptest::collection::vec((0_usize..8, 0..DAY / 2, any::<bool>()), 1..60),
        gaps in proptest::collection::vec(1_u64..30, 8),
        most in 1_u32..70,
    ) {
        let clocks = |day_of: &dyn Fn(usize) -> u64| -> Vec<Clocks> {
            let clocks = rows.iter().map(|&(session, after, says_when)| {
                let at = Moment(day_of(session) * DAY + after);
                let until = Some(Moment(at.0 + 1));
                match says_when {
                    true => (Some(Window { from: Some(at), until }), Moment(0)),
                    false => (None, at),
                }
            });
            clocks.collect()
        };
        let sessions: BTreeSet<usize> = rows.iter().map(|row| row.0).collect();
        let apart = clocks(&|session| gaps[..=session].iter().sum());
        let stretches: Vec<Option<usize>> = rows.iter().map(|row| Some(row.0)).collect();
        let asked = sessions.len() as u32;
        let spread = spread_over_time(&apart, None, asked);
        prop_assert_eq!(spread, (turn_by_turn(&stretches), asked));

        let days = clocks(&|session| session as u64);
        let (from_ms, until_ms) = (Some(DAY), Some(7 * DAY));
        let window = TimeWindow { from_ms, until_ms, ..TimeWindow::default() };
        let inside = |session: &usize| (1..7).contains(session);
        let stretches: Vec<Option<usize>> =
            rows.iter().map(|row| Some(row.0).filter(inside)).collect();
        let held = sessions.iter().filter(|session| inside(session)).count() as u32;
        let spread = spread_over_time(&days, Some(window), 6);
        prop_assert_eq!(spread, (turn_by_turn(&stretches), held));

        let (mut order, made) = spread_over_time(&apart, None, most);
        // Sessions are at least a day apart and last less than half a day.
        let times: BTreeSet<_> = rows.iter().map(|&(day, offset, _)| (day, offset)).collect();
        prop_assert_eq!(made as usize, times.len().min(most as usize));
        order.sort_unstable();
        prop_assert!(order.into_iter().eq(0..rows.len()));
    }
}
