//! Four UTF-8 bytes per token, rounded up. The public planner owns the boundaries.
use pack_context_folding::flight_window::{FlightWindowRefusal, size_flight_window};
use pack_context_folding::turn_pieces::{TurnEntry, entry_piece_summaries, longest_fit, plan_turn_pieces};

fn tokens(text: &str) -> u64 {
    (text.len() as u64).div_ceil(4)
}

fn request(content: &str, pins: &[String], reply: u64) -> u64 {
    tokens(content) + pins.iter().map(|p| tokens(p)).sum::<u64>() + reply
}

#[test]
fn the_longest_whole_prefix_must_fit_with_every_pin_and_no_duplicate() {
    let turns = ["first turn text", "second turn PIN-A here", "third turn", "fourth PIN-B turn"];
    let profile = ["PIN-A", "PIN-B", "PIN-A", "  ", "PIN-C"].map(str::to_owned);
    let cost = |n: usize, pins: &[String]| {
        let body = turns[..n].iter().map(|text| tokens(text)).sum::<u64>();
        request("", pins, body + 10)
    };
    let window = |turns: &[&str], profile: &[String], room, budget| {
        size_flight_window(turns, profile, budget, room, 16, |_| None, &cost, &request, &tokens)
    };
    for (room, n) in [(None, 4), (Some(cost(2, &[])), 2)] {
        let flight = window(&turns, &[], room, 100).unwrap();
        assert_eq!(flight.turns, n);
        assert!(flight.pins.is_empty() && flight.pieces.is_none());
    }
    let prefixes = [(1, &profile[..0]), (2, &profile[..1]), (3, &profile[..1]), (4, &profile[..2])];
    for room in cost(1, &[])..=cost(4, &profile[..2]) {
        let flight = window(&turns, &profile, Some(room), 100).unwrap();
        let (n, pins) = prefixes.into_iter().rev().find(|(n, pins)| cost(*n, pins) <= room).unwrap();
        assert_eq!((flight.turns, flight.pins.as_slice()), (n, pins), "room {room}");
        assert!(flight.pins_fit(turns[0], pins, 100, Some(room), &cost, &request, &tokens));
    }
    assert_eq!(window(&turns[1..], &profile, None, 1), Err(FlightWindowRefusal::PinsDoNotFit));
}

#[test]
fn a_large_first_turn_must_fit_every_piece_or_stay_raw() {
    let text: String = (0..300).map(|i| format!("w{i} ")).collect();
    let cost = |n: usize, _: &[String]| if n == 0 { 0 } else { tokens(&text) + 10 };
    let flight = |room| {
        size_flight_window(&[&text, "next"], &[], 40, Some(300), 16, |_| Some(room), &cost, &request, &tokens)
    };
    let first = flight(120).unwrap();
    assert_eq!(first.turns, 1);
    assert!(first.pieces.is_some());
    assert_eq!(flight(5), Err(FlightWindowRefusal::TurnPastInputRoom));
}

#[test]
fn piece_summaries_round_trip_only_with_complete_unambiguous_ranges() {
    let text: String = (0..400).map(|i| format!("word{i} ")).collect();
    let plan = |budget, room| plan_turn_pieces(&text, &[], budget, 400, 16, |_| Some(room), &request, tokens);
    assert!(plan(10, 150).is_none());
    assert!(plan(60, 10).is_none());
    let plan = plan(60, 150).unwrap();
    assert!(plan.ranges.len() > 1 && plan.fits(&text, &[], 60, &request));
    let mut next = 0;
    for (range, piece) in plan.ranges.iter().zip(plan.piece_texts(&text)) {
        assert_eq!(range.start, next);
        assert!(piece.ends_with(&text[range.clone()]) && piece.ends_with(' '));
        assert!(request(&piece, &[], plan.piece_budget) <= 150);
        next = range.end;
    }
    assert_eq!(next, text.len());
    let entry = |accepted: &[String], live| plan.entry(&text, accepted, &[], 60, live, &request, tokens);
    let summaries: Vec<_> = (0..plan.ranges.len()).map(|i| format!("summary {i}")).collect();
    let TurnEntry::Pieces { content, pieces } = entry(&summaries, true) else { panic!("missing pieces") };
    let read = entry_piece_summaries(&content, text.len(), &pieces).unwrap();
    assert!(read.iter().copied().eq(summaries.iter().map(String::as_str)));
    let between = content.split_once(summaries[0].as_str()).unwrap().1;
    let marker = between.split_once(summaries[1].as_str()).unwrap().0;
    let mut forged = summaries.clone();
    forged[0] = marker.into();
    let TurnEntry::Pieces { content, pieces } = entry(&forged, true) else { panic!("missing pieces") };
    assert!(entry_piece_summaries(&content, text.len(), &pieces).is_none());
    for fallback in [entry(&summaries[..1], true), entry(&summaries, false)] {
        let TurnEntry::Head { content, end } = fallback else { panic!("expected a marked head") };
        assert_eq!(end as usize, plan.head_end);
        assert!(content.starts_with(&text[..plan.head_end]) && content.contains("[cut: this turn's text is"));
    }
}

#[test]
fn the_largest_available_reply_must_also_clear_the_floor() {
    let text = "ééééé ééééé";
    for limit in 0..=text.len() {
        let end = longest_fit(text, 0, limit, |end| end <= limit);
        assert_eq!(end.is_some(), limit >= 2);
        if let Some(end) = end {
            assert!(end <= limit && text.is_char_boundary(end));
        }
    }
    for available in 1..=100 {
        for (floor, budget) in [(16, 100), (16, 30), (40, 100)] {
            let room = |ceiling| (ceiling <= available).then_some(150);
            let plan = plan_turn_pieces(text, &[], budget, 1_000, floor, room, &request, tokens);
            let expected = (floor..=budget).rev().find(|&n| n <= available);
            assert_eq!(plan.map(|p| p.piece_budget), expected);
        }
    }
}
