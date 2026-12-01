//! The encryption switch, version 2, piece 6, the part that lives in Secret: the algorithm id
//! through the one door, the split of today's receiving key, key handles per record.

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
