//! The encryption switch, version 2, piece 6, the part that lives in Secret: the algorithm id
//! through the one door, the split of today's receiving key, key handles per record.

use super::keystore_file::keystore_file_contents;
use super::*;
use crate::keystore::{MACHINE_KEY_FILE, PURPOSE_KEYSTORE_FILE, SEALED_FILE};
use leaf_crypto::{Algorithm, PartKeyPair, PartSecret, PartSizes};

/// What the test's part answers where it does nothing: a refusal of the leaf's that is none of the catalogue's.
const REFUSES: leaf_crypto::Error = leaf_crypto::Error::Primitive("test-part");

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
            chunk.copy_from_slice(
                &Id::of(PURPOSE_KEYSTORE_FILE, &[&[seed], &block.to_be_bytes()]).as_bytes()
                    [..chunk.len()],
            );
        }
        Ok(())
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
    let again = ks
        .make_part_key_of(&part, &mut repeatable_draw(1))
        .unwrap_err();
    assert_eq!(again.word, words::PART_KEY_NOT_MADE);
    assert!(again.why.contains("already holds"), "{}", again.why);
    std::fs::remove_dir(&in_the_way).unwrap();
    assert_eq!(
        ks.part_key(TEST_PART, &public),
        Some(held),
        "the held key is still held"
    );
    assert!(
        ks.is_saved() && std::fs::read(folder.path().join(SEALED_FILE)).unwrap() == sealed_before,
        "and its file is as it was"
    );
    ks.save().unwrap();
    drop(ks);
    assert_eq!(
        Keystore::open(folder.path())
            .unwrap()
            .part_key(TEST_PART, &public),
        Some(held),
        "after a later save and a new open"
    );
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

/// The handle of a key of the test's part with this public half, as the keystore works it out.
fn handle_of_test_part(public: &[u8]) -> KeyHandle {
    KeyHandle(Id::of(crate::PURPOSE_PART_KEY, &[&TEST_PART.0.to_be_bytes(), public]))
}
