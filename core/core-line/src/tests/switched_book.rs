//! A line's one book while its writer is switched: a frozen book holds nothing new and takes what
//! is out past the cap, a part of a cut opens nothing, and an open book is handed to nobody.
use super::*;

fn event(line: LineId, name: &str, cut: Id) -> CutRow {
    CutRow {
        event: EventId::at("house.book", name),
        line,
        source: "house.book".into(),
        name: name.into(),
        digest: id(name),
        effect: id(name),
        from: Moment(1),
        until: None,
        expires: Some(Moment(9)),
        cut,
        receipt: id("receipt"),
    }
}

impl World {
    fn book(
        &mut self,
        on: MachineId,
        make: impl FnOnce(&Snapshot, &ThisMachine) -> Result<Batch, Refusal>,
    ) -> Result<(), Refusal> {
        let batch = self.with(on, make)?;
        self.apply(batch, on)
    }
}

#[test]
fn the_tables_of_a_switch_have_no_faults() {
    let faults = BOOK_LIFE.faults(INVARIANTS);
    assert!(faults.is_empty(), "{faults:?}");
    let faults = IMPORT_LIFE.faults(INVARIANTS);
    assert!(faults.is_empty(), "{faults:?}");
    assert!(
        !BOOK_LIFE.allows(BookStage::NoBook, BookMove::Open),
        "no line opens unfrozen"
    );
    assert!(!BOOK_LIFE.allows(BookStage::Open, BookMove::Import));
    assert!(!BOOK_LIFE.allows(BookStage::HandedBack, BookMove::Open));
    let kinds = cut_kinds();
    assert_eq!(kinds.len(), 2);
    assert!(
        kinds
            .iter()
            .all(|k| k.travels() && k.over_live == OverLive::Live)
    );
}

#[test]
fn a_part_of_a_cut_opens_nothing_and_each_event_comes_in_once() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    w.set_cap(&line, 10);
    w.hold_act(&line, 4)
        .expect("a line no switch is about holds as before");
    let early = w.book(a, |v, h| import_exposure(v, h, &line, 30, id("early")));
    assert_eq!(word(early), words::BOOK_NOT_FROZEN);

    w.book(a, |v, h| freeze_book(v, h, &line)).expect("frozen");
    assert_eq!(word(w.hold_act(&line, 1)), words::BOOK_NOT_OPEN);
    let cut = id("cut");
    w.book(a, |v, h| begin_cut(v, h, &line, cut, 2))
        .expect("two events are owed");

    // What is out comes in past the cap, in one commit with its evidence.
    let first = event(line, "op-1", cut);
    let landed = |first: &CutRow, w: &mut World| {
        let first = first.clone();
        w.book(a, |v, h| {
            let held = import_exposure(v, h, &line, 30, first.event.0)?;
            Ok(held.and(land(v, h, &[first])?))
        })
    };
    landed(&first, &mut w).expect("the first event lands");
    assert_eq!(w.count(&line), LineCount { held: 34, spent: 0 });
    let row = read_event(&w.view(), &first.event)
        .expect("reads")
        .expect("kept");
    assert_eq!((row.expires, row.receipt), (Some(Moment(9)), id("receipt")));

    let part = w.book(a, |v, h| open_book(v, h, &line, cut, 2));
    assert_eq!(word(part), words::CUT_OWED, "a part of a cut opens nothing");
    let again = w.with(a, |v, h| land(v, h, std::slice::from_ref(&first)));
    assert!(
        again.expect("the same event").wants.is_empty(),
        "it writes nothing"
    );
    let changed = CutRow {
        digest: id("other bytes"),
        ..first.clone()
    };
    let changed = w.with(a, |v, h| land(v, h, &[changed]));
    assert_eq!(word(changed), words::EVENT_CHANGED);

    let second = event(line, "op-2", cut);
    w.book(a, |v, h| land(v, h, &[first.clone(), second]))
        .expect("the rest lands");
    let third = w.with(a, |v, h| land(v, h, &[event(line, "op-3", cut)]));
    assert_eq!(
        word(third),
        words::CUT_OWED,
        "an event the cut does not owe"
    );
    let other = w.book(a, |v, h| open_book(v, h, &line, id("another cut"), 2));
    assert_eq!(word(other), words::CUT_OWED);
    w.book(a, |v, h| open_book(v, h, &line, cut, 2))
        .expect("the whole cut opens it");

    // The debt stands in the count: today's cap refuses until there is room.
    assert_eq!(word(w.hold_act(&line, 1)), words::OVER_CAP);
    w.set_cap(&line, 40);
    w.hold_act(&line, 6).expect("held within the cap");

    // Each turn has an epoch of its own.
    w.book(a, |v, h| freeze_book(v, h, &line))
        .expect("frozen again");
    w.book(a, |v, h| begin_cut(v, h, &line, cut, 0))
        .expect("nothing is owed");
    let spent = w.book(a, |v, h| open_book(v, h, &line, cut, 2));
    assert_eq!(word(spent), words::EPOCH_SPENT);
    w.book(a, |v, h| hand_back_book(v, h, &line, cut, 3))
        .expect("left to another writer");
    assert_eq!(word(w.hold_act(&line, 1)), words::BOOK_NOT_OPEN);
    let reopened = w.book(a, |v, h| open_book(v, h, &line, cut, 4));
    assert_eq!(word(reopened), words::BOOK_NOT_FROZEN);
}

#[test]
fn an_open_book_is_handed_to_nobody_and_a_line_handed_on_starts_shut() {
    let mut w = World::new();
    let (a, b) = (w.a, w.b);
    let line = w.open(credit(), Some(a));
    let cut = id("cut");
    w.book(a, |v, h| freeze_book(v, h, &line)).expect("frozen");
    w.book(a, |v, h| begin_cut(v, h, &line, cut, 0))
        .expect("an empty cut");
    w.book(a, |v, h| open_book(v, h, &line, cut, 1))
        .expect("open");
    let held = w.hold_act(&line, 5).expect("held");
    for basis in [HandOnBasis::EndOfGeneration, HandOnBasis::EveryHoldSettled] {
        let moved = w.with(a, |v, h| move_issuer(v, h, &line, b, basis));
        assert_eq!(word(moved), words::BOOK_OPEN);
    }
    w.book(a, |v, h| freeze_book(v, h, &line))
        .expect("frozen again");
    let moved = w.with(a, |v, h| {
        move_issuer(v, h, &line, b, HandOnBasis::EveryHoldSettled)
    });
    assert_eq!(
        word(moved),
        words::HOLDS_OUT,
        "what is unresolved is drained first"
    );
    w.book(a, |v, h| settle(v, h, &held.hold, Some(5)))
        .expect("a frozen book still settles");
    w.book(a, |v, h| {
        move_issuer(v, h, &line, b, HandOnBasis::EveryHoldSettled)
    })
    .expect("moved");

    // The next issuer is no writer of the book by that alone.
    let act = w.act();
    assert_eq!(
        word(w.hold(b, &line, 1, HeldFor::Act(act))),
        words::BOOK_NOT_OPEN
    );
    w.book(b, |v, h| begin_cut(v, h, &line, cut, 0))
        .expect("its own cut");
    w.book(b, |v, h| open_book(v, h, &line, cut, 2))
        .expect("opened by the next issuer");
    w.hold(b, &line, 1, HeldFor::Act(act))
        .expect("held in the next generation");
    assert_eq!(w.count(&line), LineCount { held: 1, spent: 5 });
}
