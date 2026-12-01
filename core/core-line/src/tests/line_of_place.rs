//! Line's lookup of the line of a place in a unit: the nearest line at or above the place, the same in every order of
//! the rows, never another unit's, never one of two equally near; and another payer's line is found only for that
//! payer to be asked (gate G1's case 4 for a line the act did not name).

use super::*;
use crate::place::nearest_line;
use core_rows::scope::Axis;
use core_rows::store::Draft;
use proptest::prelude::*;

fn project(name: &str) -> Place {
    Place { project: Axis::One(id(name)), ..Place::whole_world(id("world")) }
}
/// The act's place, and its parents with their distances: two of them equally far.
fn chain() -> (Place, Vec<(u32, Place)>) {
    (project("here"), vec![(0, project("here")), (1, project("parent")), (2, project("left")), (2, project("right"))])
}
/// Every place a line of these tests sits at: the chain's, and one that is not above the act's place.
fn places() -> Vec<Place> {
    ["here", "parent", "left", "right", "elsewhere"].map(project).to_vec()
}
/// How near each of [`places`] is to the act's place; `None`: not above it.
const STEPS: [Option<u64>; 5] = [Some(0), Some(2), Some(3), Some(3), None];

fn row(n: usize, place: usize, unit: Unit, payer: usize) -> LineRow {
    let line = LineId::of(&[format!("line-{n}").as_bytes()]);
    LineRow { line, payer: id(&format!("payer-{payer}")), unit, place: places()[place], issuer: machine("a"), generation: 1 }
}

impl World {
    fn open_at(&mut self, payer: Id, unit: Unit, place: Place) -> LineId {
        let act = self.act();
        let spec = LineSpec { payer, unit, place, issuer: None };
        let (line, batch) = self.with(self.a, |view, here| open_line(view, here, &spec, act)).expect("the line opens");
        self.apply(batch, self.a).expect("the line lands");
        line
    }
    fn line_of(&self, unit: &Unit) -> Result<Option<LineId>, Refusal> {
        let (place, above) = chain();
        line_of_place(&self.view(), &place, &above, &unit.name).map(|found| found.map(|l| l.line))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// The promise of the lookup: whatever the order of the rows and of the parents, the answer is the same; a line
    /// found is in the quote's unit, sits at the place or above it, and no other line of that unit is as near; a
    /// refusal names every line that is as near as the nearest; nothing is found only when no line of the unit is
    /// at the place or above it.
    #[test]
    fn the_line_of_a_place_is_the_same_in_every_order_of_the_rows_and_is_the_one_nearest_line_of_the_unit(
        (drawn, shuffled) in proptest::collection::vec((0usize..5, any::<bool>(), 0usize..2), 0..7)
            .prop_flat_map(|drawn| (Just(drawn.clone()), Just((0..drawn.len()).collect::<Vec<usize>>()).prop_shuffle())),
        parents in Just(chain().1).prop_shuffle(),
    ) {
        let (place, above) = chain();
        let lines: Vec<LineRow> =
            drawn.iter().enumerate().map(|(n, (place, cash, payer))| row(n, *place, if *cash { usd() } else { credit() }, *payer)).collect();
        let near = |l: &LineRow| STEPS[places().iter().position(|p| *p == l.place).expect("a place of the test")];
        let of_unit: Vec<&LineRow> = lines.iter().filter(|l| l.unit == usd() && near(l).is_some()).collect();
        let nearest = of_unit.iter().filter_map(|l| near(l)).min();
        let as_near: Vec<&&LineRow> = of_unit.iter().filter(|l| near(l) == nearest).collect();

        let answer = nearest_line(lines.clone(), &place, &above, &usd().name);
        let other_order = nearest_line(shuffled.iter().map(|i| lines[*i].clone()).collect(), &place, &parents, &usd().name);
        prop_assert_eq!(&answer, &other_order, "the order of the rows or of the parents changed the answer");
        match answer {
            Ok(Some(found)) => {
                prop_assert_eq!(&found.unit, &usd(), "a line of another unit was found");
                prop_assert_eq!(as_near.len(), 1, "one of two lines equally near was picked");
                prop_assert_eq!(found.line, as_near[0].line, "a line farther than the nearest was found");
            }
            Ok(None) => prop_assert!(of_unit.is_empty(), "a line of the unit is at the place or above it, and none was found"),
            Err(r) => {
                prop_assert_eq!(r.word, words::TWO_LINES_OF_PLACE);
                prop_assert!(as_near.len() > 1, "refused with one nearest line");
                for line in as_near {
                    prop_assert!(r.why.contains(&line.line.0.to_string()), "the refusal does not name {:?}", line.line);
                }
            }
        }
    }

    /// Gate G1's case 4 for a line the act did not name: a line found at the place that another payer pays is found
    /// only for that payer to be asked. Without that payer's permission nothing is held or counted on any line, the
    /// caller's own line above included; with it, the hold never passes the maximum the caller's Grants carry there.
    #[test]
    fn another_payers_line_found_at_the_place_asks_that_payer_and_never_slips_the_callers_maximum(
        amount in 1u64..60,
        maximum in proptest::option::of(1u64..60),
        permitted in any::<bool>(),
        // Where the two lines sit, as places of [`places`]: the other payer's line always the nearer of the two.
        (near, far) in prop_oneof![Just((0usize, 1usize)), Just((0, 2)), Just((0, 3)), Just((1, 2)), Just((1, 3))],
    ) {
        let mut w = World::new();
        let (me, other) = (id("me"), id("someone else"));
        let mine = w.open_at(me, usd(), places()[far]);
        let theirs = w.open_at(other, usd(), places()[near]);
        // The hold is asked for on the line the lookup returned, wherever the two sit.
        let found = w.line_of(&usd());
        prop_assert_eq!(&found, &Ok(Some(theirs)), "the nearest line is the other payer's");
        let theirs = found.expect("found").expect("a line");
        let maxima: BTreeMap<Id, u64> = maximum.map(|m| (theirs.0, m)).into_iter().collect();
        let permission = if permitted { PayerPermission::from([(theirs, other)]) } else { PayerPermission::new() };
        let caller = Caller { person: me, permission: &permission, maxima: &maxima };
        let act = w.act();
        let request = w.request(&theirs, amount, HeldFor::Act(act));
        let cap = w.cap(&theirs);
        let answer = w.with(w.a, |view, here| hold_as(view, here, &caller, &request, cap));
        let over = maximum.is_some_and(|m| amount > m);
        match answer {
            Ok(CallerHoldAnswer::AskPayer(asked)) => prop_assert!(!permitted && asked.payer == other, "asked {:?}", asked.payer),
            Ok(CallerHoldAnswer::Answer(HoldAnswer::Held { hold, .. })) => {
                prop_assert!(permitted && !over, "held without the payer's word, or over the caller's maximum");
                prop_assert_eq!((hold.line, hold.payer), (theirs, other));
            }
            Ok(other) => prop_assert!(false, "a first hold answered {:?}", other),
            Err(r) => prop_assert!(permitted && over && r.word == words::OVER_GRANT_MAXIMUM, "refused with {:?}", r),
        }
        // Nothing was applied: finding and asking wrote no row and moved no count.
        prop_assert_eq!((w.count(&mine), w.count(&theirs)), (LineCount::default(), LineCount::default()));
    }
}

/// The door, on a Store: no line gives none; a line above the place is found; a line at the place is nearer; another
/// unit's line there changes nothing; a second line of the unit at the place refuses with both named.
#[test]
fn the_nearest_line_of_the_unit_is_read_from_the_store_and_two_at_one_place_are_refused_by_name() {
    let mut w = World::new();
    assert_eq!(w.line_of(&usd()), Ok(None), "no line is open");
    w.open_at(id("payer"), usd(), project("elsewhere"));
    assert_eq!(w.line_of(&usd()), Ok(None), "a line that is not above the place is not its line");
    let above = w.open_at(id("payer"), usd(), project("parent"));
    assert_eq!(w.line_of(&usd()), Ok(Some(above)), "with none at the place, the nearest place above has the line");
    w.open_at(id("payer"), credit(), project("here"));
    assert_eq!(w.line_of(&usd()), Ok(Some(above)), "another unit's line at the place is not found");
    let at = w.open_at(id("payer"), usd(), project("here"));
    assert_eq!(w.line_of(&usd()), Ok(Some(at)), "the line at the place itself is the nearest");
    let second = w.open_at(id("someone else"), usd(), project("here"));
    let refused = w.line_of(&usd()).expect_err("two lines of one unit at one place");
    assert_eq!(refused.word, words::TWO_LINES_OF_PLACE);
    assert!(refused.why.contains(&at.0.to_string()) && refused.why.contains(&second.0.to_string()), "{}", refused.why);
}

/// The reach of the lookup's refusal for a row that does not read: the lookup reads every line row of the machine,
/// so one line row that cannot be read, of whatever unit and wherever it sits, refuses the lookup for every place
/// (its unit and place cannot be told, so it may be the nearest). A line that is named is read by its own row alone
/// and still reads.
#[test]
fn one_line_row_that_does_not_read_refuses_the_lookup_of_every_place_and_a_named_line_still_reads() {
    let mut w = World::new();
    let at = w.open_at(id("payer"), usd(), project("here"));
    assert_eq!(w.line_of(&usd()), Ok(Some(at)));
    let a = w.a;
    let garbage = Draft::new(line_key(&LineId::of(&[b"a line row that does not read"])), KIND_LINE, project("elsewhere"), b"not a line".to_vec());
    w.apply(Batch::new().put(garbage), a).expect("lands");
    assert_eq!(word(w.line_of(&usd())), words::ROW_UNREADABLE, "one row that does not read, at a place that is not above the act's");
    assert_eq!(read_line(&w.view(), &at).expect("the named line still reads").line, at);
}
