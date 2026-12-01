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

/// The door: the three ids of an envelope are judged before anything is drawn and
/// before any part's step runs. An id over the format's bound, and an empty one,
/// is refused by its field's name with a generator that fails at its first byte
/// (so nothing was drawn), and no part's step has run.
#[test]
fn the_ids_of_an_envelope_are_judged_before_any_draw_and_any_step() {
    let stepping: &'static Stepping = Box::leak(Box::new(Stepping::new(false)));
    let part = Algorithm::stand_in(Stepping::facts(0x7f01), stepping);
    let keys = keys_of(&[&part], b"ids");
    let class = CapsuleClass::BetweenYourMachines;
    let long = [0x61u8; 65];
    for id in [&long[..], &[]] {
        for (at, field) in ["key_id", "recipient", "vault_id"].into_iter().enumerate() {
            let mut params: SealParams<'_> = seal_params();
            match at {
                0 => params.key_id = id,
                1 => params.recipient = id,
                _ => params.vault_id = id,
            }
            let key = SealKey::Parts {
                class,
                recipients: &keys.sealing(),
            };
            let sealed = seal(&params, key, PAYLOAD, &mut Failing(fixed(b"ids"), 0));
            let refusal = Error::FieldLength {
                field,
                len: id.len(),
                min: 1,
                max: 64,
            };
            assert_eq!(sealed.err(), Some(refusal), "{field}");
            assert_eq!(stepping.steps(), 0, "{field}: a part's step ran");
        }
    }
}

/// The door: under the id of a row of the catalogue, only the catalogue's own row
/// seals and opens. A part its maker built with a row's facts and other code is
/// refused by name on both sides, before the other code or any key is used; the
/// same code under an id that no row has is taken.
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
