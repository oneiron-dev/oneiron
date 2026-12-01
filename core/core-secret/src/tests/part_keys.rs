//! The encryption switch, version 2, piece 6, the part that lives in Secret: the algorithm id
//! through the one door, the split of today's receiving key, key handles per record.

use super::*;

/// The door: a crate above Secret names `core_secret::AlgorithmId` and finds the catalogue's numbers there.
#[test]
fn the_algorithm_id_through_secrets_door_carries_the_catalogues_numbers() {
    use crate::AlgorithmId as Id;
    let numbers = [(Id::X25519, 0x0301), (Id::ML_KEM_1024, 0x0302), (Id::FRODO_KEM_1344_AES, 0x0303), (Id::HQC_5, 0x0304)];
    let catalogue: Vec<crate::AlgorithmFacts> = crate::rule::catalogue_facts();
    assert_eq!(catalogue.iter().map(|facts| facts.id).collect::<Vec<Id>>(), numbers.map(|(id, _)| id), "every row of the catalogue, and no other");
    for (id, number) in numbers {
        assert_eq!(id, Id(number));
    }
}

/// The split a key record of generation 1 is made from: nothing of the key is lost or added, and
/// each part is as long as the catalogue says a public key of its id is.
#[test]
fn the_two_parts_of_a_receiving_key_put_together_are_its_bytes_and_each_has_its_catalogue_length() {
    let key = Keystore::in_memory().receiving_key().unwrap();
    let [(first, x25519), (second, ml_kem)] = key.parts();
    assert_eq!([first, second], crate::rule::DEFAULT_LIST, "the order of a capsule's parts today: X25519, ML-KEM-1024");
    assert_eq!([&ml_kem[..], &x25519[..]].concat(), key.as_bytes(), "as stored: the ML-KEM-1024 part, then the X25519 part");
    let catalogue = crate::rule::catalogue_facts();
    for (id, bytes) in key.parts() {
        let facts = catalogue.iter().find(|facts| facts.id == id).unwrap();
        assert_eq!(bytes.len(), facts.sizes.public_key, "{}", facts.name);
    }
}
