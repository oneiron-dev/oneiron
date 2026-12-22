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
