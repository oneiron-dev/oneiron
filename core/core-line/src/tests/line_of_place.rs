//! Line's lookup of the line of a place in a unit: the nearest line at or above the place, the same in every order of
//! the rows, never another unit's, never one of two equally near; and another payer's line is found only for that
//! payer to be asked (gate G1's case 4 for a line the act did not name).

use super::*;
use crate::place::nearest_line;
use core_rows::scope::Axis;
use core_rows::store::Draft;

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

/// The nearest line of the unit is found, whatever the order of the rows; of two equally near none is picked, and both are named.
#[test]
fn the_nearest_line_of_the_unit_is_found_and_two_equally_near_are_refused_by_name() {
    let (place, above) = chain();
    let of = |rows: &[LineRow]| nearest_line(rows.to_vec(), &place, &above, &usd().name);
    let (near, left, right) = (row(0, 1, usd(), 0), row(1, 2, usd(), 1), row(2, 3, usd(), 0));
    let (other_unit, elsewhere) = (row(3, 0, credit(), 0), row(4, 4, usd(), 0));
    for rows in [[&left, &near, &other_unit], [&other_unit, &near, &left]] {
        assert_eq!(of(&rows.map(Clone::clone)).unwrap().unwrap().line, near.line);
    }
    let refused = of(&[left.clone(), right.clone()]).unwrap_err();
    assert_eq!(refused.word, words::TWO_LINES_OF_PLACE);
    assert!([left, right].iter().all(|l| refused.why.contains(&l.line.0.to_string())), "{}", refused.why);
    assert_eq!(of(&[other_unit, elsewhere]), Ok(None), "another unit's, and one that is not above the place");
}

// Guards against charging work at a place to an ancestor place's line.
#[test]
fn a_place_with_its_own_line_uses_that_line_not_an_ancestors() {
    let mut w = World::new();
    w.open_at(id("payer"), usd(), project("parent"));
    let at = w.open_at(id("payer"), usd(), project("here"));
    assert_eq!(w.line_of(&usd()), Ok(Some(at)), "the line at the place itself is nearest");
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
