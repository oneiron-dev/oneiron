use pack_context_folding::log_coverage::*;
use proptest::prelude::*;
use std::collections::BTreeMap;

#[test]
fn overlapping_missing_and_stale_turns_do_not_replace_raw_history() {
    use PlannedTurn::*;
    let mut turns = vec![1, 2, 3, 4, 5, 6, 7, 8, 9];
    assert!(cut_before(&mut turns, &8));
    assert_eq!(turns, [1, 2, 3, 4, 5, 6, 7]);
    let summaries = [
        ("first", vec![1, 2]),
        ("overlap", vec![2, 3]),
        ("unlisted", vec![3, 9]),
        ("stale", vec![3]),
        ("last", vec![5]),
    ];
    let coverage = cover_turns(&turns, summaries, |&summary| match summary {
        "first" | "last" => Ok(Some(summary.to_owned())),
        "stale" => Ok(None),
        invalid => Err(invalid),
    })
    .unwrap();
    assert_eq!(
        coverage.standing,
        [("first", "first".to_owned()), ("last", "last".to_owned())]
    );
    assert_eq!(coverage.covering, BTreeMap::from([(1, 0), (2, 0), (5, 1)]));
    let (prefix, suffix) = split_plan(&turns, &coverage, |&turn| turn != 4);
    let covered = |turn, summary| Covered { turn, summary };
    assert_eq!(
        prefix,
        [covered(1, 0), covered(2, 0), Raw(3), covered(5, 1)]
    );
    assert_eq!(suffix, [6, 7]);
    assert!(!cut_before(&mut turns, &9));
    assert!(turns.is_empty());
}

#[test]
fn pins_require_one_author_and_the_exact_transcript() {
    let lines = [('u', "a"), ('u', "b")];
    assert_eq!(pin_turn(&lines, Some("a\nb")), Some(('u', "a\nb".into())));
    assert_eq!(pin_turn(&[('u', "a"), ('x', "b")], Some("a\nb")), None);
    assert_eq!(pin_turn(&[('u', "")], Some("")), None);
    assert_eq!(pin_turn::<char>(&[], Some("a")), None);
    for text in [Some("other"), Some("a"), None] {
        assert_eq!(pin_turn(&lines, text), None);
    }
}

proptest! {
    #[test]
    fn a_window_stops_reading_at_the_first_bad_turn(start in 0u64..128, count in 0u64..16) {
        let turn = |n| TurnFacts {
            open: false,
            session: Some(1),
            number: Some(n),
            pinned: Some(("user".into(), format!("t{n}"))),
        };
        let end = start + count;
        let expected: Vec<_> = (start..end).map(|number| WindowTurn {
            number, content: format!("user: t{number}"),
        }).collect();
        let bad = [
            TurnFacts { open: true, ..turn(end) },
            TurnFacts { number: None, ..turn(end) },
            TurnFacts { session: None, ..turn(end) },
            TurnFacts { pinned: None, ..turn(end) },
        ];
        let discontinuous = [turn(end + 1), TurnFacts { session: Some(2), ..turn(end) }];
        let expected = (count > 0).then_some((1, expected));
        for broken in bad.into_iter().chain(discontinuous.into_iter().filter(|_| count > 0)) {
            let input = (start..end).map(turn).chain([broken])
                .map(Ok).chain([Err("read past boundary")]);
            let actual = window_run(input).unwrap();
            prop_assert_eq!(&actual, &expected);
        }
    }

    #[test]
    fn coverage_is_oldest_first_and_leaves_only_unclaimed_turns_raw(
        len in 0u64..24,
        spans in prop::collection::vec((0u64..28, 0u64..8, any::<bool>()), 0..16),
    ) {
        let listed: Vec<_> = (0..len).collect();
        let spans: Vec<_> = spans.into_iter().map(|(from, width, valid)| {
            (valid, (from..=from + width).collect::<Vec<_>>())
        }).collect();
        let candidates = spans.iter().enumerate().map(|(i, (_, turns))| (i, turns.clone()));
        let (standing, covering) = cover_spans(&listed, candidates, |&i| {
            Ok::<_, ()>(spans[i].0.then_some(i))
        }).unwrap();
        let mut raw = listed;
        let mut winners = vec![];
        for (i, (valid, turns)) in spans.iter().enumerate() {
            if *valid && turns.iter().all(|turn| raw.contains(turn)) {
                for turn in turns {
                    prop_assert_eq!(covering.get(turn), Some(&winners.len()));
                }
                winners.push((i, i));
                raw.retain(|turn| !turns.contains(turn));
            }
        }
        prop_assert_eq!(standing, winners);
        prop_assert_eq!(raw.len() + covering.len(), len as usize);
    }

    #[test]
    fn hot_and_cold_positions_partition_the_log(len in 0usize..128, hot in 0u64..160) {
        let bounds = hot_policy_bounds(len, hot);
        prop_assert_eq!(bounds.hot_steps, hot);
        prop_assert_eq!(bounds.hot_from + hot.min(len as u64), len as u64);
        prop_assert_eq!(bounds.max_cold_end, bounds.hot_from.checked_sub(1));
    }
}
