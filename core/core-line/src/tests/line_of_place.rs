use super::*;
use core_rows::store::Draft;

fn lookup(w: &World, above: &[(u32, Place)]) -> Result<Option<LineId>, Refusal> {
    line_of_place(&w.view(), &project("here"), above, &usd().name).map(|found| found.map(|l| l.line))
}

#[test]
fn the_nearest_line_of_the_unit_is_found_and_two_equally_near_are_refused_by_name() {
    let mut w = World::new();
    let mut above = [(1, project("parent")), (2, project("left")), (2, project("right"))];
    w.open_at(id("payer"), credit(), project("here"), None);
    w.open_at(id("payer"), usd(), project("elsewhere"), None);
    assert_eq!(lookup(&w, &above), Ok(None));

    let left = w.open_at(id("other"), usd(), project("left"), None);
    let right = w.open_at(id("payer"), usd(), project("right"), None);
    let refused = lookup(&w, &above).unwrap_err();
    assert_eq!(refused.word, words::TWO_LINES_OF_PLACE);
    for line in [left, right] {
        assert!(refused.why.contains(&line.0.to_string()), "{}", refused.why);
    }
    above.reverse();
    assert_eq!(lookup(&w, &above), Err(refused));
    for (near, far, line) in [("left", "right", left), ("right", "left", right)] {
        let ranked = [(2, project(far)), (1, project(near))];
        assert_eq!(lookup(&w, &ranked), Ok(Some(line)));
    }
    let parent = w.open_at(id("payer"), usd(), project("parent"), None);
    assert_eq!(lookup(&w, &above), Ok(Some(parent)));
    above.reverse();
    assert_eq!(lookup(&w, &above), Ok(Some(parent)));
}

#[test]
fn a_place_with_its_own_line_uses_that_line_not_an_ancestors() {
    let mut w = World::new();
    w.open_at(id("payer"), usd(), project("parent"), None);
    let at = w.open_at(id("payer"), usd(), project("here"), None);
    assert_eq!(lookup(&w, &[(0, project("parent"))]), Ok(Some(at)));
}

#[test]
fn one_line_row_that_does_not_read_refuses_the_lookup_of_every_place_and_a_named_line_still_reads() {
    let mut w = World::new();
    let at = w.open_at(id("payer"), usd(), project("here"), None);
    assert_eq!(lookup(&w, &[]), Ok(Some(at)));
    let key = line_key(&LineId::of(&[b"unreadable"]));
    let garbage = Draft::new(key, KIND_LINE, project("elsewhere"), b"not a line".to_vec());
    w.apply(Batch::new().put(garbage), w.a).unwrap();
    assert_eq!(word(lookup(&w, &[])), words::ROW_UNREADABLE);
    assert_eq!(read_line(&w.view(), &at).unwrap().line, at);
}
