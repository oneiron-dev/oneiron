use super::*;

const CLASS: CapsuleClass = CapsuleClass::KeptForYears;

#[test]
fn a_list_read_without_its_class_shows_its_header_and_opens_nothing() {
    let keys = keys_of(parts(&[X, M]), b"inspection");
    let (to, with) = keys.endpoints();
    let bytes = seal_list(&to, CLASS, &mut rng()).expect("seal").to_bytes();

    for inspected in [
        Envelope::parse(&bytes).expect("parse"),
        Envelope::parse_for_inspection(&bytes, &TEST_PARTS).expect("parse"),
    ] {
        let WrapParams::Parts(list) = &inspected.header().wrap_params else {
            panic!("a list");
        };
        assert_eq!((list.class, list.parts.len()), (CLASS, 2));
        for claimed in CapsuleClass::ALL {
            let opened = open_list(&inspected, &with, claimed);
            assert_eq!(opened.err(), Some(Error::ReadForInspection), "{claimed:?}");
        }
    }
    let read = Envelope::parse_as_class(&bytes, CLASS, &[]).expect("parse");
    assert_eq!(
        open_list(&read, &with, CLASS).expect("open").as_slice(),
        PAYLOAD
    );
}

fn assert_refused(keys: &Keys<'_>, other: &Algorithm<'_>, calls: &AtomicUsize, refusal: Error) {
    let (mut to, mut with) = keys.endpoints();
    let envelope = seal_list(&to, CLASS, &mut rng()).expect("seal");
    calls.store(0, Ordering::SeqCst);
    to[0].part = other;
    with[0].part = other;
    assert_eq!(
        seal_list(&to, CLASS, &mut rng()).err(),
        Some(refusal.clone())
    );
    assert_eq!(open_list(&envelope, &with, CLASS).err(), Some(refusal));
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "the substitute provider ran"
    );
}

#[test]
fn a_part_under_a_rows_id_that_is_not_the_row_is_refused_on_both_sides() {
    let calls = AtomicUsize::new(0);
    let provider = Fixture::Counted {
        calls: &calls,
        fails: false,
    };
    // Even matching all four X25519 sizes cannot stand in for the catalogue row.
    let claimed = Algorithm::stand_in(*facts_of(X).expect("row"), &provider);
    let keys = keys_of(parts(&[X, M]), b"the row");
    assert_refused(&keys, &claimed, &calls, Error::PartNotTheRow(X.0));

    let own = Algorithm::stand_in(counted(0x7f01), &provider);
    let keys = keys_of([&own], b"its own id");
    let (to, with) = keys.endpoints();
    let envelope = seal_list(&to, CLASS, &mut rng()).expect("seal");
    assert_eq!(
        open_list(&envelope, &with, CLASS).expect("open").as_slice(),
        PAYLOAD
    );
}

#[test]
fn a_callers_own_part_under_an_id_of_no_row_is_refused_on_both_sides() {
    let calls = AtomicUsize::new(0);
    let provider = Fixture::Counted {
        calls: &calls,
        fails: false,
    };
    let facts = counted(0x7f01);
    let stand_in = Algorithm::stand_in(facts, &provider);
    let keys = keys_of([&stand_in], b"its own id");
    let own = Algorithm::new(facts, &provider);
    assert_refused(&keys, &own, &calls, Error::UnknownAlgorithm(0x7f01));
}
