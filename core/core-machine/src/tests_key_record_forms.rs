//! The bytes of a key record's signed payload and of the part's stored slot, held equal to what
//! they were before Machine took the algorithm id from Secret (`core_secret::AlgorithmId` with its
//! stored form `core_secret::algorithm_id_form`). The fixture was made with the plain newtype
//! `AlgorithmId(pub u16)` that stood in until then.

use super::*;
use core_base::fingerprint::Purpose;

fn fixture() -> (KeyStated, KeyRecords) {
    let made_up = |what: &[u8]| Id::of(Purpose::new("test.machine"), &[what]);
    let stated = KeyStated {
        vault: VaultId(made_up(b"vault")),
        recipient: Recipient { role: RecipientRole::Escrow, id: made_up(b"the escrow holder") },
        purpose: Name::new("test.kept_for_years"),
        algorithm: AlgorithmId::ML_KEM_1024,
        material: KeyMaterial::Bytes(b"a key".to_vec()),
        generation: 1,
    };
    let mut records = KeyRecords::default();
    let facts = records.slots.entry(Slot::of(&stated)).or_default();
    facts.published.insert(stated.id(), (stated.clone(), BTreeSet::from([ActId(made_up(b"an act"))])));
    (stated, records)
}

const SIGNED: &str = "21017e1ef1a60349418c6a04472a474fac143c770a7d297219e139346af761274207032101603767886b7e7f4414e6342efe2fbb5c7e81338aea9f9ba0c259e1936dde8eda13746573742e6b6570745f666f725f79656172738206000561206b657901";
const ID: &str = "013f385439586cb4241cb94bd29f464ca2c158b87014232f8bf2b390bce8d3c8e0";
const STORED: &str = "01032101603767886b7e7f4414e6342efe2fbb5c7e81338aea9f9ba0c259e1936dde8eda13746573742e6b6570745f666f725f796561727382060121013f385439586cb4241cb94bd29f464ca2c158b87014232f8bf2b390bce8d3c8e021017e1ef1a60349418c6a04472a474fac143c770a7d297219e139346af761274207032101603767886b7e7f4414e6342efe2fbb5c7e81338aea9f9ba0c259e1936dde8eda13746573742e6b6570745f666f725f79656172738206000561206b657901012101f60d4901d115a2463911861161bd579cff2bfbb97a145a4060bc99386e707d100000";

#[test]
fn the_signed_and_the_stored_bytes_of_a_key_record_are_what_they_were_with_the_plain_algorithm_id() {
    let (stated, records) = fixture();
    assert_eq!(core_base::hex::encode(&key_record_draft(&stated).payload), SIGNED, "the payload an act signs");
    assert_eq!(stated.id().0.to_hex(), ID, "the record's id, whose first 16 bytes a capsule's part carries");
    let stored = postcard::to_allocvec(&records).unwrap();
    assert_eq!(core_base::hex::encode(&stored), STORED, "the part's slot: the algorithm id in the map's key and in the stated record");
    assert_eq!(postcard::from_bytes::<KeyRecords>(&stored).unwrap(), records, "and the stored bytes read back");
}
