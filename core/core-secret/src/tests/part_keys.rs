//! The encryption switch, version 2, piece 6, the part that lives in Secret: the algorithm id
//! through the one door, the split of today's receiving key, key handles per record.

use super::keystore_file::keystore_file_contents;
use super::*;
use crate::keystore::{MACHINE_KEY_FILE, PURPOSE_KEYSTORE_FILE, SEALED_FILE};
use leaf_crypto::{Algorithm, PartKeyPair, PartSecret, PartSizes};

/// What the test's part answers where it does nothing: a refusal of the leaf's that is none of the catalogue's.
const REFUSES: leaf_crypto::Error = leaf_crypto::Error::Primitive("test-part");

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

/// The join with a signed key record: a field that holds the id through Secret's form is stored
/// and digested exactly as a field of the plain newtype of two bytes, and reads back.
#[test]
fn an_algorithm_id_in_a_stored_form_is_written_as_the_plain_newtype_and_reads_back() {
    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct AlgorithmId(u16);
    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct Plain {
        algorithm: AlgorithmId,
        generation: u64,
    }
    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    #[serde(rename = "Plain")]
    struct ThroughTheDoor {
        #[serde(with = "crate::algorithm_id_form")]
        algorithm: crate::AlgorithmId,
        generation: u64,
    }
    for number in [0x0301u16, 0x0302, 0x0304, 0, u16::MAX] {
        let (plain, through) = (Plain { algorithm: AlgorithmId(number), generation: 2 }, ThroughTheDoor { algorithm: crate::AlgorithmId(number), generation: 2 });
        let stored = postcard::to_allocvec(&through).unwrap();
        assert_eq!(stored, postcard::to_allocvec(&plain).unwrap(), "{number:#06x}");
        assert_eq!(postcard::from_bytes::<ThroughTheDoor>(&stored).unwrap(), through);
        assert_eq!(Id::of_record(PURPOSE_KEYSTORE_FILE, &through).unwrap(), Id::of_record(PURPOSE_KEYSTORE_FILE, &plain).unwrap(), "the digest a record's id is made from");
    }
}

// ---- key handles per record ------------------------------------------------------------------

/// A keystore folder as a build before part keys left it, written here by hand in that build's form (contents
/// version 3: one signing key, no file key, no wrapping key, no index key, no known value, the receiving seed, no
/// deposit, and nothing after). Every key in it is drawn for this run, so the repository holds no key and nothing
/// a key opens. Given with it: the handle of its signing key and the id of its receiving key.
fn old_keystore() -> (tempfile::TempDir, KeyHandle, Id) {
    use crate::envelope::Secret32;
    let folder = tempfile::tempdir().unwrap();
    let (machine_key, signing, receiving) = (Secret32::fresh(), Secret32::fresh(), Secret32::fresh());
    let signing_key = KeyHandle(crate::public_of(&signing.0).id());
    let receiving_key = crate::ReceivingKey::of(&leaf_crypto::HybridSecretKey::from_seed(&receiving.0, b"core-secret.receiving_key").unwrap()).id();
    let mut contents = zeroize::Zeroizing::new(Vec::with_capacity(128));
    contents.push(3);
    contents.extend_from_slice(&1u32.to_le_bytes());
    contents.extend_from_slice(&signing_key.0.to_stored());
    contents.extend_from_slice(&signing.0);
    contents.extend_from_slice(&[0; 4 + 4 + 1 + 4]);
    contents.push(1);
    contents.extend_from_slice(&receiving.0);
    contents.extend_from_slice(&[0; 4]);
    std::fs::write(folder.path().join(MACHINE_KEY_FILE), machine_key.0).unwrap();
    std::fs::write(folder.path().join(SEALED_FILE), crate::envelope::seal_with(&machine_key.0, PURPOSE_KEYSTORE_FILE, &[3], &contents).as_bytes()).unwrap();
    (folder, signing_key, receiving_key)
}

/// The plain contents of the keystore file in wiped storage. They hold private keys: a test compares them with
/// `assert!`, which prints neither side, and never with `assert_eq!`.
fn contents_of(folder: &std::path::Path) -> zeroize::Zeroizing<Vec<u8>> {
    zeroize::Zeroizing::new(keystore_file_contents(folder))
}

fn old_keystore_folder() -> tempfile::TempDir {
    old_keystore().0
}

/// A provider of this test's own under the id and the sizes of the catalogue's X25519 row (a keystore keeps and
/// reads back only the catalogue's ids and sizes). Its private key is 32 drawn bytes and its public key is their
/// digest, so two draws give two keys.
struct TestPart {
    makes_keys: bool,
}
const TEST_PART: AlgorithmId = AlgorithmId::X25519;
static CARRIED: TestPart = TestPart { makes_keys: true };
static MAKES_NO_KEY: TestPart = TestPart { makes_keys: false };

fn test_part_sizes() -> PartSizes {
    leaf_crypto::facts_of(TEST_PART).unwrap().sizes
}

/// The public half the test's part gives for a private half.
fn test_part_public(private: &[u8]) -> Vec<u8> {
    Id::of(PURPOSE_KEYSTORE_FILE, &[private]).as_bytes().to_vec()
}

impl leaf_crypto::PartProvider for TestPart {
    fn sizes(&self) -> PartSizes {
        test_part_sizes()
    }
    fn generate_key(&self, draw: &mut leaf_crypto::Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
        if !self.makes_keys {
            return Err(REFUSES);
        }
        let mut private = zeroize::Zeroizing::new(vec![0u8; test_part_sizes().secret_key]);
        draw(&mut private)?;
        Ok(PartKeyPair { public_key: test_part_public(&private), secret_key: PartSecret::from_slice(&private) })
    }
    fn encapsulate(&self, _: &[u8], _: &mut leaf_crypto::Draw<'_>) -> leaf_crypto::Result<leaf_crypto::PartEncapsulation> {
        Err(REFUSES)
    }
    fn decapsulate(&self, _: &[u8], _: &[u8]) -> leaf_crypto::Result<PartSecret> {
        Err(REFUSES)
    }
    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

/// The test's part as a value, with the public key size its row states (32 is the catalogue's).
fn test_part(provider: &'static TestPart, public_key: usize) -> Algorithm<'static> {
    let row = leaf_crypto::facts_of(TEST_PART).unwrap();
    let facts = AlgorithmFacts { id: TEST_PART, name: "test-part", kind: row.kind, family: row.family, sizes: PartSizes { public_key, ..row.sizes }, combiner_key: row.combiner_key };
    Algorithm::new(facts, provider)
}

/// The operating system's source, as a host hands it in.
fn system_draw() -> impl FnMut(&mut [u8]) -> leaf_crypto::Result<()> {
    |bytes| {
        bytes.copy_from_slice(&Keystore::random(bytes.len()));
        Ok(())
    }
}

/// A draw a test can hand in twice: block `n` of its stream is a digest of `seed` and `n`.
fn repeatable_draw(seed: u8) -> impl FnMut(&mut [u8]) -> leaf_crypto::Result<()> {
    let mut block = 0u64;
    move |bytes| {
        for chunk in bytes.chunks_mut(32) {
            block += 1;
            chunk.copy_from_slice(&Id::of(PURPOSE_KEYSTORE_FILE, &[&[seed], &block.to_be_bytes()]).as_bytes()[..chunk.len()]);
        }
        Ok(())
    }
}

/// The door of the handed-in draw: a part key of every row is made from the bytes its caller hands in and from
/// no other source. The same draw gives the same key in two keystores, and another draw gives another key.
#[test]
fn a_part_key_is_made_from_the_draw_handed_in_and_from_no_other_source() {
    for facts in crate::rule::catalogue_facts() {
        let [first, same, other] = [7u8, 7, 8].map(|seed| Keystore::in_memory().make_part_key(facts.id, &mut repeatable_draw(seed)).unwrap());
        assert!(first == same && first != other, "{}", facts.name);
    }
}

/// The promise to every vault that exists: its keystore file opens, generation 1 of its two parts
/// is the receiving seed it already holds, and this build writes the file's contents as they were.
#[test]
fn a_keystore_file_made_before_part_keys_opens_and_no_stored_byte_of_it_changes() {
    let (folder, signing_key, receiving_key) = old_keystore();
    let sealed_before = std::fs::read(folder.path().join(SEALED_FILE)).unwrap();
    let contents_before = contents_of(folder.path());
    let mut ks = Keystore::open(folder.path()).unwrap();
    assert!(ks.holds(&signing_key), "the signing key it held");
    let receiving = ks.receiving_key().unwrap();
    assert_eq!(receiving.id(), receiving_key, "the receiving key it held");

    let [x25519, ml_kem] = receiving.parts().map(|(algorithm, public)| ks.part_key(algorithm, &public).expect("generation 1 is the receiving seed"));
    assert_ne!(x25519, ml_kem, "one handle per part");
    let [(_, x25519_public), (_, ml_kem_public)] = receiving.parts();
    assert_eq!(ks.part_key(AlgorithmId::ML_KEM_1024, &x25519_public), None, "a part's bytes under the other part's id");
    assert_eq!(ks.part_key(AlgorithmId::ML_KEM_1024, &ml_kem_public[1..]), None, "not the whole public half");
    let other = Keystore::in_memory().receiving_key().unwrap();
    assert!(other.parts().iter().all(|(algorithm, public)| ks.part_key(*algorithm, public).is_none()), "another machine's parts");
    assert!(!ks.holds(&x25519) && ks.sign(&x25519, PURPOSE_KEYSTORE_FILE, b"message").is_none(), "a part key never signs");

    assert_eq!(std::fs::read(folder.path().join(SEALED_FILE)).unwrap(), sealed_before, "reading the handles wrote nothing");
    ks.save().unwrap();
    assert!(*contents_of(folder.path()) == *contents_before, "written again by this build: the same contents");
}

/// The door of the question "is this key held": it is asked by an id and a length of the catalogue. An id of no
/// row and bytes of another length are not held, whatever the keystore holds, and the key itself is.
#[test]
fn a_part_key_is_asked_for_only_by_an_id_and_a_length_of_the_catalogue() {
    let mut ks = Keystore::in_memory();
    let [(x25519, x25519_public), (ml_kem, ml_kem_public)] = ks.receiving_key().unwrap().parts();
    let (made, made_public) = ks.make_part_key_of(&test_part(&CARRIED, 32), &mut system_draw()).unwrap();
    assert!(ks.part_key(x25519, &x25519_public).is_some() && ks.part_key(ml_kem, &ml_kem_public).is_some());
    assert_eq!(ks.part_key(TEST_PART, &made_public), Some(made));
    for (id, public) in [(AlgorithmId(0x03fe), &x25519_public[..]), (AlgorithmId(0), &made_public[..]), (x25519, &[&x25519_public[..], &[0]].concat()[..]), (TEST_PART, &made_public[..31]), (ml_kem, &[]), (ml_kem, &x25519_public[..])] {
        assert_eq!(ks.part_key(id, public), None, "{:#06x} with {} bytes", id.0, public.len());
    }
}

/// The door of a refusal: an id outside the catalogue, a provider that makes no key and a
/// provider that gives a key of other sizes each leave the keystore as it was.
#[test]
fn a_part_no_provider_makes_a_key_for_is_refused_in_the_catalogues_words_and_nothing_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let contents_before = contents_of(folder.path());
    assert_eq!(ks.make_part_key(AlgorithmId(0x03ff), &mut system_draw()).unwrap_err().word, words::ALGORITHM_UNKNOWN);
    let makes_no_key = ks.make_part_key_of(&test_part(&MAKES_NO_KEY, 32), &mut system_draw()).unwrap_err();
    assert_eq!(makes_no_key.word, words::PART_KEY_NOT_MADE);
    assert!(makes_no_key.why.contains("test-part"), "{}", makes_no_key.why);
    assert_eq!(ks.make_part_key_of(&test_part(&CARRIED, 33), &mut system_draw()).unwrap_err().word, words::PART_KEY_NOT_MADE);
    assert!(*contents_of(folder.path()) == *contents_before);
    drop(ks);
    assert!(Keystore::open(folder.path()).is_ok());
}

/// The promise behind "saved before the handle is given": a key the keystore could not write to
/// its file is dropped again, so no later save keeps a private half whose public half nobody got.
#[test]
fn a_part_key_that_could_not_be_saved_is_not_kept() {
    let folder = old_keystore_folder();
    let contents_before = contents_of(folder.path());
    let mut ks = Keystore::open(folder.path()).unwrap();
    // The place of the next file is taken by a folder: the write fails for every user.
    let in_the_way = folder.path().join(crate::keystore::SEALED_NEXT_FILE);
    std::fs::create_dir(&in_the_way).unwrap();
    assert_eq!(ks.make_part_key_of(&test_part(&CARRIED, 32), &mut system_draw()).unwrap_err().word, words::KEYSTORE_IO);
    std::fs::remove_dir(&in_the_way).unwrap();
    ks.save().unwrap();
    assert!(*contents_of(folder.path()) == *contents_before, "the next save writes no part key");
}

/// The door of a save that fails after the next file is written (the second reading of the key handles): the file
/// that could not take the keystore file's place is removed, the key is dropped, and the keystore is as saved as
/// it was, which the Gate's pairing asks before it commits.
#[test]
fn a_save_of_a_part_key_that_cannot_replace_the_file_leaves_no_next_file_and_the_saved_state_as_it_was() {
    let folder = old_keystore_folder();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let (sealed, next) = (folder.path().join(SEALED_FILE), folder.path().join(crate::keystore::SEALED_NEXT_FILE));
    let kept = std::fs::read(&sealed).unwrap();
    // A folder stands where the keystore file stood: the next file is written and cannot take its place.
    std::fs::remove_file(&sealed).unwrap();
    std::fs::create_dir(&sealed).unwrap();
    assert_eq!(ks.make_part_key_of(&test_part(&CARRIED, 32), &mut system_draw()).unwrap_err().word, words::KEYSTORE_IO);
    assert!(!next.exists(), "the file that could not take its place is removed");
    assert!(ks.is_saved(), "the key is dropped and nothing of this keystore is unsaved, as before");
    std::fs::remove_dir(&sealed).unwrap();
    std::fs::write(&sealed, &kept).unwrap();
    ks.save().unwrap();
    assert!(std::fs::read(&sealed).unwrap().len() == kept.len(), "a later save writes no part key");
}

/// The door of a provider that gives a key the keystore already holds: it is refused before anything is put in
/// its place, so the held key stays, also when the save that would have followed could not have been written.
#[test]
fn a_part_key_the_keystore_already_holds_is_not_made_again_and_the_held_one_stays() {
    let folder = old_keystore_folder();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let part = test_part(&CARRIED, 32);
    let (held, public) = ks.make_part_key_of(&part, &mut repeatable_draw(1)).unwrap();
    let sealed_before = std::fs::read(folder.path().join(SEALED_FILE)).unwrap();
    // The place of the next file is taken by a folder: a save would fail for every user.
    let in_the_way = folder.path().join(crate::keystore::SEALED_NEXT_FILE);
    std::fs::create_dir(&in_the_way).unwrap();
    let again = ks.make_part_key_of(&part, &mut repeatable_draw(1)).unwrap_err();
    assert_eq!(again.word, words::PART_KEY_NOT_MADE);
    assert!(again.why.contains("already holds"), "{}", again.why);
    std::fs::remove_dir(&in_the_way).unwrap();
    assert_eq!(ks.part_key(TEST_PART, &public), Some(held), "the held key is still held");
    assert!(ks.is_saved() && std::fs::read(folder.path().join(SEALED_FILE)).unwrap() == sealed_before, "and its file is as it was");
    ks.save().unwrap();
    drop(ks);
    assert_eq!(Keystore::open(folder.path()).unwrap().part_key(TEST_PART, &public), Some(held), "after a later save and a new open");
}

/// The promise of a later generation: a key of its own, saved before its handle is given, found
/// again by its public half after the keystore is opened again, with the old contents untouched.
#[test]
fn a_part_key_is_a_key_of_its_own_that_the_keystore_file_keeps_and_its_public_half_finds() {
    let (folder, _, receiving_key) = old_keystore();
    let contents_before = contents_of(folder.path());
    let mut ks = Keystore::open(folder.path()).unwrap();
    let part = test_part(&CARRIED, 32);
    let (first, first_public) = ks.make_part_key_of(&part, &mut system_draw()).unwrap();
    let (second, second_public) = ks.make_part_key_of(&part, &mut system_draw()).unwrap();
    assert!(first != second && first_public != second_public, "each key is drawn for itself");
    assert!(ks.is_saved(), "saved before the handle is given");
    assert_eq!(ks.part_key(TEST_PART, &first_public), Some(first));
    assert_eq!(ks.part_key(AlgorithmId::ML_KEM_1024, &first_public), None, "the same bytes under another algorithm");
    assert!(!ks.holds(&first) && ks.sign(&first, PURPOSE_KEYSTORE_FILE, b"message").is_none(), "a part key never signs");

    // What the old file held stands unchanged in front of the two part keys.
    let contents = contents_of(folder.path());
    assert!(contents[..contents_before.len()] == contents_before[..], "what the old file held stands in front");
    assert_eq!(contents.len(), contents_before.len() + 4 + 2 * (2 + 4 + 32 + 4 + 32));
    // The private half is in the file only under the machine key's seal, and in no print.
    let private = &contents[contents.len() - 32..];
    assert!([&first_public, &second_public].contains(&&test_part_public(private)));
    assert!(!contains(&std::fs::read(folder.path().join(SEALED_FILE)).unwrap(), private));
    assert!(!contains(format!("{ks:?}").as_bytes(), private));

    drop(ks);
    let mut ks = Keystore::open(folder.path()).unwrap();
    assert_eq!((ks.part_key(TEST_PART, &first_public), ks.part_key(TEST_PART, &second_public)), (Some(first), Some(second)), "after the keystore is opened again");
    let receiving = ks.receiving_key().unwrap();
    assert_eq!(receiving.id(), receiving_key);
    assert!(receiving.parts().iter().all(|(algorithm, public)| ks.part_key(*algorithm, public).is_some()), "generation 1 beside them");
    assert!(*contents_of(folder.path()) == *contents, "opened and asked again: the same contents");
}

/// A whole entry of the keystore's tail as it is written: the algorithm, the public half, the private half.
fn tail_entry(algorithm: u16, public: &[u8], private: &[u8]) -> Vec<u8> {
    [&algorithm.to_be_bytes()[..], &(public.len() as u32).to_le_bytes(), public, &(private.len() as u32).to_le_bytes(), private].concat()
}

/// An old keystore folder whose file holds the old contents and then `tail`, sealed under its machine key.
fn old_keystore_folder_with_tail(tail: &[u8]) -> tempfile::TempDir {
    let folder = old_keystore_folder();
    let machine_key = zeroize::Zeroizing::new(<[u8; 32]>::try_from(std::fs::read(folder.path().join(MACHINE_KEY_FILE)).unwrap()).unwrap());
    let contents = zeroize::Zeroizing::new([&contents_of(folder.path())[..], tail].concat());
    let sealed = crate::envelope::seal_with(&machine_key, PURPOSE_KEYSTORE_FILE, &[crate::keystore::CONTENTS_VERSION], &contents);
    std::fs::write(folder.path().join(SEALED_FILE), sealed.as_bytes()).unwrap();
    folder
}

/// One form per state: the contents of a keystore with no part key end where they always ended,
/// so a list of none and a part key written twice do not read.
#[test]
fn a_keystore_file_with_an_empty_or_a_repeated_list_of_part_keys_does_not_open() {
    assert!(Keystore::open(old_keystore_folder_with_tail(&[]).path()).is_ok());
    let entry = tail_entry(TEST_PART.0, &[7; 32], &[9; 32]);
    for (count, entries) in [(0u32, 0), (2, 2), (2, 1)] {
        let tail = [&count.to_le_bytes()[..], &entry.repeat(entries)].concat();
        let refusal = Keystore::open(old_keystore_folder_with_tail(&tail).path()).unwrap_err();
        assert_eq!(refusal.word, words::KEYSTORE_PART_KEYS_NOT_READ, "{count} stated, {entries} written");
    }
    assert!(Keystore::open(old_keystore_folder_with_tail(&[&1u32.to_le_bytes()[..], &entry].concat()).path()).is_ok(), "one whole entry reads");
}

/// The door of the keystore's reader (the second reading of the key handles): a file that opens under the machine
/// key is still read strictly. A part of an algorithm outside the catalogue, a half that is not of its row's
/// length, entries out of the order they are written in, and a count far above the entries are each refused, and
/// the same entries in their order open.
#[test]
fn a_keystore_file_whose_part_key_is_of_no_row_or_of_another_length_or_out_of_order_does_not_open() {
    let with = |count: u32, entries: &[&[u8]]| Keystore::open(old_keystore_folder_with_tail(&[&count.to_le_bytes()[..], &entries.concat()].concat()).path());
    let (one, other) = (tail_entry(TEST_PART.0, &[7; 32], &[9; 32]), tail_entry(TEST_PART.0, &[8; 32], &[9; 32]));
    let (first, second) = if handle_of_test_part(&[7; 32]) < handle_of_test_part(&[8; 32]) { (&one, &other) } else { (&other, &one) };
    assert!(with(2, &[first, second]).is_ok(), "two whole entries in rising order of their handles");
    let refused: [(&str, u32, Vec<u8>); 6] = [
        ("an algorithm of no row", 1, tail_entry(0x03fe, &[7; 32], &[9; 32])),
        ("one byte for each half", 1, tail_entry(TEST_PART.0, &[7], &[9])),
        ("a public half one byte short", 1, tail_entry(TEST_PART.0, &[7; 31], &[9; 32])),
        ("a private half one byte over", 1, tail_entry(TEST_PART.0, &[7; 32], &[9; 33])),
        ("the two entries in falling order", 2, [&second[..], &first[..]].concat()),
        ("a count far above the entries", u32::MAX, one.clone()),
    ];
    // Each is refused with the word that says it is the part keys this build does not read (a build before the
    // strict reader took the first and the fifth): the file is left as it is, for the build that wrote it.
    for (what, count, entries) in refused {
        let folder = old_keystore_folder_with_tail(&[&count.to_le_bytes()[..], &entries[..]].concat());
        let before = std::fs::read(folder.path().join(SEALED_FILE)).unwrap();
        let refusal = Keystore::open(folder.path()).unwrap_err();
        assert_eq!(refusal.word, words::KEYSTORE_PART_KEYS_NOT_READ, "{what}");
        assert!(refusal.why.contains("left as it is"), "{what}: {}", refusal.why);
        assert_eq!(std::fs::read(folder.path().join(SEALED_FILE)).unwrap(), before, "{what}: no stored byte changed");
    }
}

/// The reading of the inventory's hand-in, MED: a tail that declares one entry and holds two whole ones is refused
/// by the walk over the borrowed bytes, before any key is copied: the reader of the part keys gives nothing for it.
#[test]
fn a_keystore_tail_that_holds_more_than_it_declares_is_refused_before_a_key_is_copied() {
    let (one, other) = (tail_entry(TEST_PART.0, &[7; 32], &[9; 32]), tail_entry(TEST_PART.0, &[8; 32], &[9; 32]));
    let read = |tail: Vec<u8>| crate::keystore::part_keys::decode(&mut crate::codec::Reader::new(&tail)).map(|keys| keys.len());
    assert_eq!(read([&1u32.to_le_bytes()[..], &one].concat()), Some(1));
    assert_eq!(read([&1u32.to_le_bytes()[..], &one, &other].concat()), None, "one entry declared, two held");
    assert_eq!(read([&1u32.to_le_bytes()[..], &one, &[0u8][..]].concat()), None, "one byte past the entries");
}

/// The reading of the inventory's hand-in, MED: where a draw is handed in, every random byte comes from it. A seal
/// to a public key made twice from the same draw is the same capsule byte for byte (its seal id and the leaf's
/// seal draw from it), and it opens. The save that the making of a part key reaches draws from the handed-in draw
/// too: two keystores of the same file make the same key from the same draw and are then the same file.
#[test]
fn a_seal_and_the_save_of_a_part_key_draw_every_random_byte_from_the_draw_handed_in() {
    let mut ks = Keystore::in_memory();
    let (to, policy) = (ks.receiving_key().unwrap(), crate::PolicyRead::never_changed());
    let context = crate::CapsuleContext::between_machines(crate::Protects::Payload);
    let sealed = |seed: u8| crate::envelope::seal_for_from(&policy, &context, &to, T, b"thing", b"plain", &mut repeatable_draw(seed)).unwrap().sealed().unwrap().into_parts().0;
    assert_eq!(sealed(1).as_bytes(), sealed(1).as_bytes(), "the same draw, the same capsule");
    assert_ne!(sealed(1).as_bytes(), sealed(2).as_bytes());
    assert_eq!(ks.open_sealed_for_this_machine(&policy, T, b"thing", &sealed(1)).unwrap(), b"plain");

    let (one, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    drop(Keystore::open(one.path()).unwrap());
    for file in [MACHINE_KEY_FILE, SEALED_FILE] {
        std::fs::copy(one.path().join(file), other.path().join(file)).unwrap();
    }
    let file_after_a_part_key = |folder: &std::path::Path| {
        Keystore::open(folder).unwrap().make_part_key(TEST_PART, &mut repeatable_draw(7)).unwrap();
        std::fs::read(folder.join(SEALED_FILE)).unwrap()
    };
    assert_eq!(file_after_a_part_key(one.path()), file_after_a_part_key(other.path()), "the save drew from the draw handed in");
}

/// The handle of a key of the test's part with this public half, as the keystore works it out.
fn handle_of_test_part(public: &[u8]) -> KeyHandle {
    KeyHandle(Id::of(crate::PURPOSE_PART_KEY, &[&TEST_PART.0.to_be_bytes(), public]))
}

/// The promise with the catalogue's own providers, which the test's made-up part could not show: a part key of
/// each of the four rows is made, saved before its handle is given, and found again by its public bytes after
/// the keystore is closed and opened. Generation 1 of today's two parts is the split of the receiving key, found
/// beside them and equal to none of them.
#[test]
fn a_part_key_of_every_row_of_the_catalogue_is_made_saved_and_found_again_after_the_keystore_is_opened_again() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let receiving = ks.receiving_key().unwrap();
    let mut made = Vec::new();
    for facts in crate::rule::catalogue_facts() {
        let (handle, public) = ks.make_part_key(facts.id, &mut system_draw()).unwrap_or_else(|refusal| panic!("{}: {}", facts.name, refusal.why));
        assert_eq!(public.len(), facts.sizes.public_key, "{}", facts.name);
        assert!(ks.is_saved(), "{}: saved before the handle is given", facts.name);
        assert_eq!(ks.part_key(facts.id, &public), Some(handle), "{}", facts.name);
        made.push((facts.id, handle, public));
    }
    assert_eq!(made.iter().map(|(id, ..)| *id).collect::<Vec<AlgorithmId>>(), [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024, AlgorithmId::FRODO_KEM_1344_AES, AlgorithmId::HQC_5]);
    let sealed = std::fs::read(folder.path().join(SEALED_FILE)).unwrap();
    assert!(made.iter().all(|(_, _, public)| !contains(&sealed, &public[..32])), "the file holds a part key only under the machine key's seal");

    drop(ks);
    let mut ks = Keystore::open(folder.path()).unwrap();
    for (id, handle, public) in &made {
        assert_eq!(ks.part_key(*id, public), Some(*handle), "{:#06x} after the keystore is opened again", id.0);
        assert!(made.iter().all(|(other, ..)| other == id || ks.part_key(*other, public).is_none()), "{:#06x}: its bytes under another algorithm", id.0);
        assert!(!ks.holds(handle) && ks.sign(handle, PURPOSE_KEYSTORE_FILE, b"message").is_none(), "a part key never signs");
    }
    // Generation 1: the receiving key this keystore held before, split into its two parts.
    let again = ks.receiving_key().unwrap();
    assert_eq!(again, receiving, "the receiving key is the one seed, as before the part keys");
    let [(first, x25519), (second, ml_kem)] = again.parts();
    assert_eq!([first, second], crate::rule::DEFAULT_LIST);
    let generation_1 = [ks.part_key(first, &x25519).expect("the X25519 part of the seed"), ks.part_key(second, &ml_kem).expect("the ML-KEM-1024 part of the seed")];
    assert!(made.iter().all(|(_, handle, _)| !generation_1.contains(handle)), "a made key is a key of its own, never the seed's");
    assert!(made.iter().all(|(id, _, public)| *id != first || public != &x25519) && made.iter().all(|(id, _, public)| *id != second || public != &ml_kem));
}
