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

#[test]
fn the_tables_of_a_switch_have_no_faults() {
    let faults = BOOK_LIFE.faults(INVARIANTS);
    assert!(faults.is_empty(), "{faults:?}");
    let faults = IMPORT_LIFE.faults(INVARIANTS);
    assert!(faults.is_empty(), "{faults:?}");
    assert!(!BOOK_LIFE.allows(BookStage::NoBook, BookMove::Open));
    assert!(!BOOK_LIFE.allows(BookStage::Open, BookMove::Import));
    assert!(!BOOK_LIFE.allows(BookStage::HandedBack, BookMove::Open));
    let kinds = cut_kinds();
    assert_eq!(kinds.len(), 2);
    assert!(kinds.iter().all(|k| k.travels() && k.over_live == OverLive::Live));
}

#[test]
fn a_part_of_a_cut_opens_nothing_and_each_event_comes_in_once() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    w.set_cap(&line, 10);
    w.hold_act(&line, 4)
        .expect("a line no switch is about holds as before");
    let early = w.commit(a, |v, h| import_exposure(v, h, &line, 30, id("early")));
    assert_eq!(word(early), words::BOOK_NOT_FROZEN);

    w.commit(a, |v, h| freeze_book(v, h, &line)).unwrap();
    assert_eq!(word(w.hold_act(&line, 1)), words::BOOK_NOT_OPEN);
    let cut = id("cut");
    w.commit(a, |v, h| begin_cut(v, h, &line, cut, 2)).unwrap();

    let first = event(line, "op-1", cut);
    w.commit(a, |v, h| {
        let held = import_exposure(v, h, &line, 30, first.event.0)?;
        Ok(held.and(land(v, h, std::slice::from_ref(&first))?))
    }).unwrap();
    assert_eq!(w.count(&line), LineCount { held: 34, spent: 0 });
    let row = read_event(&w.view(), &first.event).unwrap().unwrap();
    assert_eq!((row.expires, row.receipt), (Some(Moment(9)), id("receipt")));
    let part = w.commit(a, |v, h| open_book(v, h, &line, cut, 2));
    assert_eq!(word(part), words::CUT_OWED, "a part of a cut opens nothing");
    let again = w.with(a, |v, h| land(v, h, std::slice::from_ref(&first)));
    assert!(again.unwrap().wants.is_empty());
    let changed = CutRow { digest: id("other bytes"), ..first.clone() };
    let changed = w.with(a, |v, h| land(v, h, &[changed]));
    assert_eq!(word(changed), words::EVENT_CHANGED);

    let second = event(line, "op-2", cut);
    w.commit(a, |v, h| land(v, h, &[first, second])).unwrap();
    let third = w.with(a, |v, h| land(v, h, &[event(line, "op-3", cut)]));
    assert_eq!(
        word(third),
        words::CUT_OWED,
        "an event the cut does not owe"
    );
    let other = w.commit(a, |v, h| open_book(v, h, &line, id("another cut"), 2));
    assert_eq!(word(other), words::CUT_OWED);
    w.commit(a, |v, h| open_book(v, h, &line, cut, 2))
        .expect("the whole cut opens it");

    assert_eq!(word(w.hold_act(&line, 1)), words::OVER_CAP);
    w.set_cap(&line, 40);
    w.hold_act(&line, 6).expect("held within the cap");

    w.commit(a, |v, h| freeze_book(v, h, &line))
        .expect("frozen again");
    w.commit(a, |v, h| begin_cut(v, h, &line, cut, 0))
        .expect("nothing is owed");
    let spent = w.commit(a, |v, h| open_book(v, h, &line, cut, 2));
    assert_eq!(word(spent), words::EPOCH_SPENT);
    w.commit(a, |v, h| hand_back_book(v, h, &line, cut, 3))
        .expect("left to another writer");
    assert_eq!(word(w.hold_act(&line, 1)), words::BOOK_NOT_OPEN);
    let reopened = w.commit(a, |v, h| open_book(v, h, &line, cut, 4));
    assert_eq!(word(reopened), words::BOOK_NOT_FROZEN);
}

#[test]
fn an_acts_own_hold_comes_in_at_its_take() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    let act = id("the act");
    let hold = HeldFor::Act(act).hold_id();
    let import = |w: &World, amount: u64, take: u32| {
        w.with(a, |v, h| import_hold(v, h, &line, amount, (act, take)))
    };
    let is = |w: &World| {
        let row = read_hold_row(&w.view(), &hold).expect("the act's hold");
        (row.take, row.stage, row.amount, w.count(&line))
    };
    let held = |held: u64| LineCount { held, spent: 0 };
    assert_eq!(word(import(&w, 7, 1)), words::BOOK_NOT_FROZEN);
    w.commit(a, |v, h| freeze_book(v, h, &line)).unwrap();

    let first = import(&w, 7, 1).expect("a take this line never had");
    w.apply(first, a).unwrap();
    assert_eq!(is(&w), (1, HoldStage::Held, 7, held(7)));
    assert!(import(&w, 7, 1).expect("the same take").wants.is_empty());
    for (amount, take) in [(8, 1), (7, 0), (7, 2)] {
        let other = import(&w, amount, take);
        assert_eq!(word(other), words::ACT_HAS_A_HOLD, "{amount} at {take}");
    }

    let why = NotHappened::SurelyNotSent;
    w.commit(a, |v, h| give_back(v, h, &hold, why)).unwrap();
    assert_eq!(word(import(&w, 7, 1)), words::ACT_HAS_A_HOLD);
    let later = import(&w, 9, 2).expect("the act held again after that");
    w.apply(later, a).unwrap();
    assert_eq!(is(&w), (2, HoldStage::Held, 9, held(9)));
    w.commit(a, |v, h| settle(v, h, &hold, Some(4)))
        .expect("spent like any other hold");
    assert_eq!(word(import(&w, 9, 3)), words::ACT_HAS_A_HOLD);
}

#[test]
fn an_open_book_is_handed_to_nobody() {
    let mut w = World::new();
    let (a, b) = (w.a, w.b);
    let line = w.open(credit(), Some(a));
    let cut = id("cut");
    w.commit(a, |v, h| freeze_book(v, h, &line)).unwrap();
    w.commit(a, |v, h| begin_cut(v, h, &line, cut, 0)).unwrap();
    w.commit(a, |v, h| open_book(v, h, &line, cut, 1)).unwrap();
    for basis in [HandOnBasis::EndOfGeneration, HandOnBasis::EveryHoldSettled] {
        assert_eq!(
            word(w.with(a, |v, h| move_issuer(v, h, &line, b, basis))),
            words::BOOK_OPEN
        );
    }
}
