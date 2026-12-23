//! The doors of a list that the second reading of piece 3 found open: each test
//! here holds one of them shut.

use super::*;

/// The door: the way from bytes to an open of a list goes through the reader's
/// class. A list read with no class shows its header and opens nothing, whatever
/// class the open is then handed; read with its class, the same bytes open.
#[test]
fn a_list_read_without_its_class_shows_its_header_and_opens_nothing() {
    let class = CapsuleClass::KeptForYears;
    let keys = keys_of(&parts(&[X, M]), b"inspection");
    let bytes = seal_list(&keys.sealing(), class, &mut rng())
        .expect("seal")
        .to_bytes();

    for inspected in [
        Envelope::parse(&bytes).expect("parse"),
        Envelope::parse_for_inspection(&bytes, &TEST_PARTS).expect("parse"),
    ] {
        let WrapParams::Parts(list) = &inspected.header().wrap_params else {
            panic!("a list");
        };
        assert_eq!((list.class, list.parts.len()), (class, 2));
        for claimed in CapsuleClass::ALL {
            let opened = open_list(&inspected, &keys.opening(), claimed);
            assert_eq!(opened.err(), Some(Error::ReadForInspection), "{claimed:?}");
        }
    }
    let read = Envelope::parse_as_class(&bytes, class, &[]).expect("parse");
    assert_eq!(
        open_list(&read, &keys.opening(), class).expect("open"),
        PAYLOAD
    );
}

/// The door: under the id of a row of the catalogue, only the catalogue's own row
/// seals and opens. A part its maker built with a row's facts and other code is
/// refused by name on both sides, before the other code or any key is used; the
/// same code under an id that no row has is taken.
///
/// The ONLY test that goes red when other code may stand in for a row.
#[test]
fn a_part_under_a_rows_id_that_is_not_the_row_is_refused_on_both_sides() {
    let stepping: &'static Stepping = Box::leak(Box::new(Stepping::new(false)));
    // X25519's four sizes are the stand-in's, so the stand-in passes for the row
    // wherever only the facts are read.
    let claimed = Algorithm::stand_in(*facts_of(X).expect("row"), stepping);
    let class = CapsuleClass::KeptForYears;
    let keys = keys_of(&parts(&[X, M]), b"the row");
    let envelope = seal_list(&keys.sealing(), class, &mut rng()).expect("seal");
    let refusal = Some(Error::PartNotTheRow(X.0));

    let mut to = keys.sealing();
    to[0].part = &claimed;
    assert_eq!(seal_list(&to, class, &mut rng()).err(), refusal);
    let mut with = keys.opening();
    with[0].part = &claimed;
    assert_eq!(open_list(&envelope, &with, class).err(), refusal);
    assert_eq!(stepping.steps(), 0, "the other code ran");

    let own = Algorithm::stand_in(Stepping::facts(0x7f01), stepping);
    let keys = keys_of(&[&own], b"its own id");
    let envelope = seal_list(&keys.sealing(), class, &mut rng()).expect("seal");
    assert_eq!(
        open_list(&envelope, &keys.opening(), class).expect("open"),
        PAYLOAD
    );
}

/// The door: a part its maker built under an id that no row of the catalogue has seals nothing and opens nothing, and
/// its code is never run. (The parts of the other tests are stand-ins, which only a test build lets through.)
#[test]
fn a_callers_own_part_under_an_id_of_no_row_is_refused_on_both_sides() {
    let stepping: &'static Stepping = Box::leak(Box::new(Stepping::new(false)));
    let class = CapsuleClass::KeptForYears;
    let stand_in = Algorithm::stand_in(Stepping::facts(0x7f01), stepping);
    let keys = keys_of(&[&stand_in], b"its own id");
    let envelope = seal_list(&keys.sealing(), class, &mut rng()).expect("seal");
    let own = Algorithm::new(Stepping::facts(0x7f01), stepping);
    let refusal = Some(Error::UnknownAlgorithm(0x7f01));
    stepping.steps();

    let mut to = keys.sealing();
    to[0].part = &own;
    assert_eq!(seal_list(&to, class, &mut rng()).err(), refusal);
    let mut with = keys.opening();
    with[0].part = &own;
    assert_eq!(open_list(&envelope, &with, class).err(), refusal);
    assert_eq!(stepping.steps(), 0, "the caller's code ran");
}
