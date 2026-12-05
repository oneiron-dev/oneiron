//! The list form of a capsule in the core (the encryption switch, version 2: design parts 3 "The record a capsule
//! carries", 4 "The combiner for any number of parts" and 10 "Sealing and opening as a small graph"). Each test
//! proves a promise of the seal or a door of the open, between two machines: the one that seals reads its policy
//! and the recipient's key records; the one that opens has its own keystore, its own policy read and its own
//! records. The records are a stand-in that answers as Machine's folded records do (the active record of each
//! algorithm of a slot; by reference, the one record of the recipient and whether it opens now).

use super::*;
use crate::inventory::{ActiveKeyRecords, HandedKeyRecord, KeyRecordsToOpen, NamedRecord, OpenContext, Registration, key_record_reference};
use crate::policy::{Policy, PolicyStanding, Span};
use crate::{AlgorithmId, Keystore};

const SEALED: Purpose = Purpose::new("test.list_form.sealed");
const RECEIVES: &str = "test.list_form.receives_sealed";
const BETWEEN: CapsuleClass = CapsuleClass::BetweenYourMachines;
const PAIR_LIST: [AlgorithmId; 2] = [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024];
const TRIPLE: [AlgorithmId; 3] = [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024, AlgorithmId::HQC_5];
const EVERY_ROW: [AlgorithmId; 4] = [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024, AlgorithmId::FRODO_KEM_1344_AES, AlgorithmId::HQC_5];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Active,
    Staged,
    Retired,
}

#[derive(Clone, Debug)]
struct Record {
    id: Id,
    recipient: Id,
    purpose: &'static str,
    algorithm: AlgorithmId,
    public: Vec<u8>,
    state: State,
}

impl Record {
    fn handed(&self) -> HandedKeyRecord<'_> {
        HandedKeyRecord { id: self.id, recipient: self.recipient, purpose: self.purpose, algorithm: self.algorithm, public: &self.public }
    }
}

/// The stand-in for Machine's folded key records.
struct Records(Vec<Record>);

impl ActiveKeyRecords for Records {
    fn active_set(&self, recipient: Id, purpose: &str) -> Vec<HandedKeyRecord<'_>> {
        self.0.iter().filter(|r| r.recipient == recipient && r.purpose == purpose && r.state == State::Active).map(Record::handed).collect()
    }
}

impl KeyRecordsToOpen for Records {
    fn record_named(&self, recipient: Id, reference: [u8; 16]) -> NamedRecord<'_> {
        let mut named = self.0.iter().filter(|r| r.recipient == recipient && key_record_reference(&r.id) == reference);
        match (named.next(), named.next()) {
            (Some(record), None) if record.state == State::Active => NamedRecord::Opens(record.handed()),
            (Some(_), None) => NamedRecord::OpensNothing,
            _ => NamedRecord::NotTheRecipients,
        }
    }
}

/// One machine: its keystore, its receiving key, its id in the notion that holds records, and its records.
struct Machine {
    keystore: Keystore,
    receiving: ReceivingKey,
    id: Id,
    records: Records,
}

fn draw(bytes: &mut [u8]) -> Result<(), leaf_crypto::Error> {
    bytes.copy_from_slice(&crate::Keystore::random(bytes.len()));
    Ok(())
}

/// A machine with an active record of every algorithm of `list`: generation 1 of the receiving key's two parts,
/// and a key of its own for every other algorithm.
fn machine(name: &str, list: &[AlgorithmId]) -> Machine {
    let mut keystore = Keystore::in_memory();
    let receiving = keystore.receiving_key().unwrap();
    let id = Id::of(SEALED, &[name.as_bytes()]);
    let records = list
        .iter()
        .map(|algorithm| {
            let public = match receiving.parts().into_iter().find(|(of, _)| of == algorithm) {
                Some((_, public)) => public,
                None => keystore.make_part_key(*algorithm, &mut draw).unwrap().1,
            };
            Record { id: Id::of(SEALED, &[name.as_bytes(), &algorithm.0.to_be_bytes(), &public]), recipient: id, purpose: RECEIVES, algorithm: *algorithm, public, state: State::Active }
        })
        .collect();
    Machine { keystore, receiving, id, records: Records(records) }
}

fn settled(policy: &Policy) -> PolicyRead {
    PolicyRead { value: policy.to_value(), standing: PolicyStanding::Settled, restored_copy: false, heads: Vec::new() }
}

/// Revision 2: every class writes `written`, and reads the pair at revision 1 and `written` at revision 2.
fn revision_2(written: &[AlgorithmId]) -> Policy {
    let mut policy = Policy::default_of_the_build().next_revision();
    for class in &mut policy.classes {
        class.written = written.to_vec();
        class.read = vec![Span { list: PAIR_LIST.to_vec(), from: 1, to: 1 }, Span { list: written.to_vec(), from: 2, to: 2 }];
    }
    policy
}

fn seal_to(policy: &PolicyRead, to: &Machine, plain: &[u8]) -> Result<Sealing, Refusal> {
    let context = CapsuleContext { key_records: Some(&to.records), expected_slot: Some((to.id, RECEIVES)), ..CapsuleContext::between_machines(Protects::Payload) };
    seal_for(policy, &context, &to.receiving, SEALED, b"bound", plain)
}

fn sealed(policy: &PolicyRead, to: &Machine, plain: &[u8]) -> (Envelope, Registration) {
    seal_to(policy, to, plain).and_then(Sealing::sealed).expect("sealed").into_parts()
}

fn open_on(policy: &PolicyRead, at: &Machine, records: &Records, capsule: &Envelope) -> Result<Vec<u8>, Refusal> {
    let context = OpenContext { by_role: BETWEEN, declared: None, key_records: records, slot: (at.id, RECEIVES) };
    at.keystore.open_sealed_to_key_records(policy, &context, SEALED, b"bound", capsule)
}

fn word(answer: Result<Vec<u8>, Refusal>) -> core_base::register::Name {
    answer.expect_err("refused").word
}

/// Where the class byte of the first part's list stands in stored bytes: after the list form's exchange id.
fn class_at(bytes: &[u8], count: u8) -> usize {
    let exchange = leaf_crypto::CapsuleList::EXCHANGE.0.to_be_bytes();
    (1 + SEAL_ID_LEN + 4..bytes.len()).find(|&at| bytes[at..].starts_with(&[exchange[0], exchange[1], BETWEEN as u8, count])).expect("a list in the bytes") + 2
}

/// The bytes the part at `index` of the first part's list takes, in stored bytes: (start, end).
fn part_span(bytes: &[u8], count: u8, index: usize) -> (usize, usize) {
    let mut at = class_at(bytes, count) + 6;
    for i in 0.. {
        let len = u32::from_be_bytes(bytes[at + 18..at + 22].try_into().unwrap()) as usize;
        if i == index {
            return (at, at + 22 + len);
        }
        at += 22 + len;
    }
    unreachable!()
}

/// Piece 1 and the first proof: X25519 + ML-KEM-1024 + a third part, and every row of the catalogue together, are
/// sealed on one machine in the list form through the leaf's combiner, with the class byte and the reference to
/// each of the recipient's active key records, and open on the other machine. The capsule is registered with its
/// list, its revision and its records, and the registration reads back against it. The pair's door does not open it.
/// A seal that cannot name an active record for every part waits and seals nothing.
#[test]
fn a_capsule_of_three_or_four_parts_is_sealed_in_the_list_form_on_one_machine_and_opens_on_the_other() {
    for list in [&TRIPLE[..], &EVERY_ROW[..]] {
        let (here, there) = (machine("the sealing machine", list), machine("the opening machine", list));
        let policy = settled(&revision_2(list));
        let (capsule, registration) = sealed(&policy, &there, b"the plain");
        assert_eq!(capsule.stamped_class(), Some(Some(BETWEEN)), "the class byte is in the capsule");
        let carried = capsule.capsule_lists().expect("every part is a list");
        let references: Vec<[u8; 16]> = there.records.0.iter().map(|record| key_record_reference(&record.id)).collect();
        assert_eq!(carried[0].parts.iter().map(|part| (part.algorithm, part.key_record)).collect::<Vec<_>>(), list.iter().copied().zip(references).collect::<Vec<_>>(), "each part names the record of its algorithm");
        assert_eq!((registration.list.clone(), registration.epoch), (list.iter().map(|id| id.0).collect(), 2));
        assert_eq!(registration.key_records, there.records.0.iter().map(|record| record.id).collect::<Vec<_>>());
        assert_eq!(crate::in_inventory(&capsule, Some(&registration)).map(|_| ()), Ok(()));
        assert_eq!(open_on(&policy, &there, &there.records, &capsule).as_deref(), Ok(&b"the plain"[..]), "{list:?}");
        // The sealing machine holds no private half of the other's records; the pair's door takes no list.
        assert_eq!(word(open_on(&policy, &here, &there.records, &capsule)), words::KEY_RECORD_NOT_THE_RECIPIENTS);
        assert_eq!(there.keystore.open_sealed_for_this_machine(&policy, SEALED, b"bound", &capsule).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
        let claims_the_other = OpenContext { by_role: BETWEEN, declared: None, key_records: &there.records, slot: (there.id, RECEIVES) };
        assert_eq!(here.keystore.open_sealed_to_key_records(&policy, &claims_the_other, SEALED, b"bound", &capsule).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    }
    // A list-form seal names an active record for every part: with no state of records handed, or with a part
    // whose record is only staged, it waits and seals nothing; a record that contradicts the key is refused.
    let mut there = machine("the opening machine", &TRIPLE);
    let policy = settled(&revision_2(&TRIPLE));
    let none = CapsuleContext::between_machines(Protects::Payload);
    assert_eq!(seal_for(&policy, &none, &there.receiving, SEALED, b"bound", b"plain"), Ok(Sealing::Waits(WaitsFor::NotBuilt)));
    there.records.0[2].state = State::Staged;
    assert_eq!(seal_to(&policy, &there, b"plain"), Ok(Sealing::Waits(WaitsFor::NotBuilt)));
    there.records.0[2].state = State::Active;
    there.records.0[0].public = vec![0x5a; 32];
    assert_eq!(seal_to(&policy, &there, b"plain").unwrap_err().word, words::KEY_RECORDS_NOT_ONE_ACTIVE_SET);
}

/// The second proof: revision 1 seals the pair `0x0101` and nothing else, and a capsule it sealed opens after
/// revision 2 moves the list to three parts, as long as the policy reads its point; once a revision lets that
/// point leave, it is refused by name and not consumed. A seal to a record set that also holds a third active
/// record writes the pair under revision 1 and the list under revision 2.
#[test]
fn a_capsule_sealed_under_revision_1_opens_after_revision_2_moves_the_list() {
    let there = machine("the opening machine", &TRIPLE);
    let (old, registration) = sealed(&PolicyRead::never_changed(), &there, b"sealed under revision 1");
    assert_eq!((old.stamped_class(), registration.list.clone(), registration.epoch), (Some(None), PAIR_LIST.iter().map(|id| id.0).collect(), 1), "revision 1 writes 0x0101");
    assert_eq!(registration.key_records.len(), 2, "the pair is sealed to its two records; the third active record is not sealed to");
    let moved = revision_2(&TRIPLE);
    assert_eq!(open_on(&settled(&moved), &there, &there.records, &old).as_deref(), Ok(&b"sealed under revision 1"[..]));
    assert_eq!(there.keystore.open_sealed_for_this_machine(&settled(&moved), SEALED, b"bound", &old).as_deref(), Ok(&b"sealed under revision 1"[..]));
    let (new, _) = sealed(&settled(&moved), &there, b"sealed under revision 2");
    assert_eq!(new.stamped_class(), Some(Some(BETWEEN)));
    // Revision 3 reads the three parts alone: the pair's point left.
    let mut left = moved.next_revision();
    for class in &mut left.classes {
        class.read.retain(|span| span.list == TRIPLE);
    }
    assert_eq!(word(open_on(&settled(&left), &there, &there.records, &old)), words::CAPSULE_POINT_NOT_READ);
    assert_eq!(open_on(&settled(&left), &there, &there.records, &new).as_deref(), Ok(&b"sealed under revision 2"[..]));
    assert_eq!(open_on(&settled(&moved), &there, &there.records, &old).as_deref(), Ok(&b"sealed under revision 1"[..]), "not consumed");
}

/// The third proof: a capsule changed toward a weaker form is refused, never opened as that form. A part dropped
/// is another list: the policy does not read it, and where it did, the header the key schedule took differs. The
/// class byte flipped is refused by name; a byte no class has, and a list reordered, are refused by the reader.
/// The pair written in the list form is refused by the reader, since the policy names the pair as `0x0101`.
#[test]
fn a_downgraded_capsule_is_refused_and_never_opened_as_a_weaker_form() {
    let there = machine("the opening machine", &TRIPLE);
    let policy = settled(&revision_2(&TRIPLE));
    let (capsule, _) = sealed(&policy, &there, b"plain");
    let bytes = capsule.as_bytes();
    let open = |policy: &PolicyRead, bytes: Vec<u8>| Envelope::from_bytes(bytes).map(|changed| open_on(policy, &there, &there.records, &changed));

    let class = class_at(bytes, 3);
    let mut flipped = bytes.to_vec();
    flipped[class] = CapsuleClass::KeptForYears as u8;
    assert_eq!(open(&policy, flipped).map(word), Some(words::CAPSULE_CLASS_DIFFERS));
    let mut no_class = bytes.to_vec();
    no_class[class] = 9;
    assert!(open(&policy, no_class).is_none(), "no class has this byte");

    let ((x_from, x_to), (m_from, m_to)) = (part_span(bytes, 3, 0), part_span(bytes, 3, 1));
    let reordered = [&bytes[..x_from], &bytes[m_from..m_to], &bytes[x_from..x_to], &bytes[m_to..]].concat();
    assert!(open(&policy, reordered).is_none(), "a reordered list is refused, never sorted");

    let dropped_len = (m_to - m_from) as u32;
    let mut dropped = [&bytes[..m_from], &bytes[m_to..]].concat();
    dropped[class + 1] = 2;
    let extent = u32::from_be_bytes(dropped[class + 2..class + 6].try_into().unwrap()) - dropped_len;
    dropped[class + 2..class + 6].copy_from_slice(&extent.to_be_bytes());
    let frame = u32::from_le_bytes(dropped[1 + SEAL_ID_LEN..1 + SEAL_ID_LEN + 4].try_into().unwrap()) - dropped_len;
    dropped[1 + SEAL_ID_LEN..1 + SEAL_ID_LEN + 4].copy_from_slice(&frame.to_le_bytes());
    assert_eq!(open(&policy, dropped.clone()).map(word), Some(words::CAPSULE_POINT_NOT_READ), "ML-KEM-1024 dropped: a list the policy does not read");
    let without = [AlgorithmId::X25519, AlgorithmId::HQC_5];
    let mut reads_it = revision_2(&TRIPLE);
    reads_it.classes[BETWEEN as usize - 1].read.push(Span { list: without.to_vec(), from: 2, to: 2 });
    assert_eq!(open(&settled(&reads_it), dropped).map(word), Some(words::NOT_SEALED_FOR_THIS_MACHINE), "read or not, it does not open");

    // The pair in the list form, sealed by hand to the same two records.
    let rows: Vec<_> = PAIR_LIST.iter().map(|id| leaf_crypto::algorithm(*id).unwrap()).collect();
    let recipients: Vec<leaf_crypto::PartRecipient<'_>> = rows.iter().zip(&there.records.0).map(|(part, record)| leaf_crypto::PartRecipient { part, public_key: &record.public, key_record: key_record_reference(&record.id) }).collect();
    let pair_as_list = seal_parts(&header(FOR_A_MACHINE, policy::REVISION_1_PAYLOAD_CIPHER, 2), &|| leaf_crypto::SealKey::Parts { class: BETWEEN, recipients: &recipients }, SEALED, b"bound", b"plain", leaf_crypto::MAX_PLAINTEXT_LEN, &mut getrandom::SysRng).unwrap();
    assert!(Envelope::from_bytes(pair_as_list.as_bytes().to_vec()).is_none() && Envelope::from_borrowed(pair_as_list.as_bytes()).is_none());
    let reads_the_pair_at_2 = settled(&Policy::default_of_the_build().next_revision());
    assert_eq!(word(open_on(&reads_the_pair_at_2, &there, &there.records, &pair_as_list)), words::NOT_SEALED_FOR_THIS_MACHINE, "an envelope made past the reader opens nothing either");
}

/// Piece 2: a part whose reference names no record of this recipient, a record of another algorithm or purpose, a
/// staged record and a retired one are each refused by its own name, BEFORE any private key is asked: a keystore
/// that holds no key at all gets the same refusals.
#[test]
fn a_part_whose_record_is_not_the_recipients_or_opens_nothing_is_refused_by_name() {
    let there = machine("the opening machine", &TRIPLE);
    let policy = settled(&revision_2(&TRIPLE));
    let (capsule, _) = sealed(&policy, &there, b"plain");
    let with = |change: &dyn Fn(&mut Record)| {
        let mut records = there.records.0.clone();
        change(&mut records[2]);
        Records(records)
    };
    let cases: [(&dyn Fn(&mut Record), core_base::register::Name); 5] = [
        (&|record| record.id = Id::of(SEALED, &[b"no record of this recipient has this reference"]), words::KEY_RECORD_NOT_THE_RECIPIENTS),
        (&|record| record.algorithm = AlgorithmId::FRODO_KEM_1344_AES, words::KEY_RECORD_NOT_THE_RECIPIENTS),
        (&|record| record.purpose = "test.list_form.signs", words::KEY_RECORD_NOT_THE_RECIPIENTS),
        (&|record| record.state = State::Staged, words::KEY_RECORD_OPENS_NOTHING),
        (&|record| record.state = State::Retired, words::KEY_RECORD_OPENS_NOTHING),
    ];
    let holds_nothing = Machine { keystore: Keystore::in_memory(), ..machine("the opening machine", &[]) };
    let holds_nothing = Machine { id: there.id, ..holds_nothing };
    for (change, refused) in cases {
        let records = with(change);
        assert_eq!(word(open_on(&policy, &there, &records, &capsule)), refused);
        assert_eq!(word(open_on(&policy, &holds_nothing, &records, &capsule)), refused, "before any key");
    }
    // Two records of the recipient with one reference name none.
    let mut twice = there.records.0.clone();
    twice.push(Record { algorithm: AlgorithmId::FRODO_KEM_1344_AES, ..twice[2].clone() });
    assert_eq!(word(open_on(&policy, &there, &Records(twice), &capsule)), words::KEY_RECORD_NOT_THE_RECIPIENTS);
    assert_eq!(open_on(&policy, &there, &there.records, &capsule).as_deref(), Ok(&b"plain"[..]), "the records as they are open it");
}

/// The fourth proof: the leaf's uniform failure work (F4 of the combiner's review) is not broken by the core's
/// path. A capsule with any ONE part's encapsulation changed (the last byte of the classical part, of ML-KEM-1024,
/// of the third part) is refused with one word and one text, whichever part it was, and it is the refusal of an
/// envelope that does not open at all: the core asks the leaf once with every part's key, and says nothing of
/// which part failed.
#[test]
fn a_capsule_with_any_one_part_changed_is_refused_alike_whichever_part() {
    let there = machine("the opening machine", &TRIPLE);
    let policy = settled(&revision_2(&TRIPLE));
    let (capsule, _) = sealed(&policy, &there, b"plain");
    let bytes = capsule.as_bytes();
    let mut refusals = Vec::new();
    for index in 0..3 {
        let (_, end) = part_span(bytes, 3, index);
        let mut changed = bytes.to_vec();
        changed[end - 1] ^= 0x01;
        let refused = open_on(&policy, &there, &there.records, &Envelope::from_bytes(changed).expect("still a list")).unwrap_err();
        refusals.push((refused.word, refused.why.to_string()));
    }
    // The same envelope bound to another thing: every part's step succeeds and the payload cipher refuses it.
    let context = OpenContext { by_role: BETWEEN, declared: None, key_records: &there.records, slot: (there.id, RECEIVES) };
    let elsewhere = there.keystore.open_sealed_to_key_records(&policy, &context, SEALED, b"another thing", &capsule).unwrap_err();
    refusals.push((elsewhere.word, elsewhere.why.to_string()));
    assert!(refusals.iter().all(|refusal| *refusal == refusals[0]), "{refusals:?}");
    assert_eq!(refusals[0].0, words::NOT_SEALED_FOR_THIS_MACHINE);
}

/// Piece 2, hostile bytes: every byte of a list-form capsule's framing and header (the format, the seal id, the
/// frame's length, the leaf's header fields, the class, count and extent, and every part's id, reference and
/// length; the first part's encapsulation too), set to 0, to 255 and flipped, is read by the reader of stored
/// bytes, of borrowed bytes and of a stored form, and by the open, with no panic: every length and count is bounded
/// before use (the leaf's parser), and the core reads no length of its own past the frame's.
#[test]
fn a_list_form_capsule_with_any_header_byte_changed_reads_and_opens_without_a_panic() {
    let there = machine("the opening machine", &TRIPLE);
    let policy = settled(&revision_2(&TRIPLE));
    let bytes = sealed(&policy, &there, b"plain").0.into_bytes();
    let (_, first_end) = part_span(&bytes, 3, 0);
    let framing = |index| {
        let (from, _) = part_span(&bytes, 3, index);
        from..from + 22
    };
    for at in (0..first_end).chain(framing(1)).chain(framing(2)) {
        for value in [0u8, 0xff, bytes[at] ^ 0x5a] {
            let mut changed = bytes.clone();
            changed[at] = value;
            let read = Envelope::from_bytes(changed.clone());
            assert_eq!(read, Envelope::from_borrowed(&changed));
            assert_eq!(postcard::from_bytes::<Envelope>(&postcard::to_allocvec(&changed).unwrap()).ok(), read);
            if let Some(envelope) = read
                && envelope.as_bytes() != bytes
            {
                assert!(open_on(&policy, &there, &there.records, &envelope).is_err(), "byte {at} set to {value}");
            }
        }
    }
}

/// Piece 2, the order of the open (found in this run's own reading): the private halves of a capsule in the list form
/// are asked only after every header passed what the leaf's open holds it to. A capsule sealed to the right records
/// under a payload cipher this build does not open (the policy reads it) is refused, and the supplier of the private
/// halves was never asked; the same capsule under today's cipher asks it once per part of the envelope. The
/// keystore's door judges the records before the open with `records_to_open`, which is handed no keystore and no
/// supplier, so by its type it cannot ask for a private half; this test proves the order inside the open.
#[test]
fn a_list_form_capsule_whose_header_the_leafs_open_refuses_asks_for_no_private_half() {
    let there = machine("the opening machine", &TRIPLE);
    let rows: Vec<_> = TRIPLE.iter().map(|id| leaf_crypto::algorithm(*id).unwrap()).collect();
    let recipients: Vec<leaf_crypto::PartRecipient<'_>> = rows.iter().zip(&there.records.0).map(|(part, record)| leaf_crypto::PartRecipient { part, public_key: &record.public, key_record: key_record_reference(&record.id) }).collect();
    let sealed_in = |cipher| seal_parts(&header(FOR_A_MACHINE, cipher, 2), &|| leaf_crypto::SealKey::Parts { class: BETWEEN, recipients: &recipients }, SEALED, b"bound", b"plain", leaf_crypto::MAX_PLAINTEXT_LEN, &mut getrandom::SysRng).unwrap();
    let asked = std::cell::Cell::new(0);
    let context = OpenContext { by_role: BETWEEN, declared: None, key_records: &there.records, slot: (there.id, RECEIVES) };
    let parts_of = |list: &leaf_crypto::CapsuleList| {
        asked.set(asked.get() + 1);
        let judged = records_to_open(list, &context).ok()?;
        judged.into_iter().map(|(part, public)| Some(PartToOpen { secret: there.keystore.part_secret(part.facts.id, &public)?, part, public })).collect()
    };
    let other = sealed_in(leaf_crypto::SuiteId::AES256GCM_V1);
    assert_eq!((open_list_form(BETWEEN, &parts_of, SEALED, b"bound", other.as_bytes()), asked.get()), (None, 0), "no private half was asked");
    let ours = sealed_in(policy::REVISION_1_PAYLOAD_CIPHER);
    assert_eq!((open_list_form(BETWEEN, &parts_of, SEALED, b"bound", ours.as_bytes()).as_deref(), asked.get()), (Some(&b"plain"[..]), 1));
}

/// The lead's answer of 00:44 (the doors without key records): the world key's wrap and a custody deposit each have
/// an added door that takes Machine's records. Under a three-part list the old doors wait and seal nothing (never
/// the pair); the new doors seal in the list form on one machine, and the wrap and the value open on the other by
/// the records their parts name, where the old opens refuse them. (A plain machine seal under the list is
/// `seal_for` with the records: the first proof.)
#[test]
fn the_world_key_and_a_custody_deposit_seal_to_key_records_under_a_three_part_list_and_open_on_the_other_machine() {
    use crate::world_key::{WorldKey, WorldKeyBinding, WorldKeyPad};
    let mut there = machine("the opening machine", &TRIPLE);
    let policy = settled(&revision_2(&TRIPLE));
    let records = CapsuleContext { key_records: Some(&there.records), expected_slot: Some((there.id, RECEIVES)), ..CapsuleContext::between_machines(Protects::Payload) };
    let (key, pad) = (WorldKey::fresh(), WorldKeyPad::fresh());
    let binding = WorldKeyBinding { vault: Id::of(SEALED, &[b"vault"]), world: Id::of(SEALED, &[b"world"]), generation: 1, owner: Id::of(SEALED, &[b"owner"]), policy_revision: Id::of(SEALED, &[b"revision 2"]), commitment: key.commitment() };
    assert_eq!(crate::world_key::seal_world_key(&policy, &there.receiving, &binding, &key, &pad), Ok(Sealing::Waits(WaitsFor::NotBuilt)), "the old door waits");
    let (wrap, registration) = crate::world_key::seal_world_key_to_records(&policy, &records, &there.receiving, &binding, &key, &pad).and_then(Sealing::sealed).expect("sealed").into_parts();
    assert_eq!((wrap.stamped_class(), registration.list.len(), registration.kind), (Some(Some(BETWEEN)), 3, crate::StoredKind::KeyWrap));
    let open = OpenContext { by_role: BETWEEN, declared: None, key_records: &there.records, slot: (there.id, RECEIVES) };
    assert_eq!(there.keystore.open_world_key_by_records(&policy, &open, &binding, &wrap, &pad).map(|opened| opened.commitment()), Ok(key.commitment()));
    assert_eq!(there.keystore.open_world_key(&policy, &binding, &wrap, &pad).unwrap_err().word, words::WORLD_KEY_UNOPENED, "the old open takes no list");

    let value = crate::SecretValue::from_text("stand-in-token-0001");
    assert_eq!(crate::custody::seal_value_for_custody(&policy, &there.receiving, &value, b"request"), Ok(Sealing::Waits(WaitsFor::NotBuilt)), "the old door waits");
    let (sealed_value, _) = crate::custody::seal_value_for_custody_to_records(&policy, &records, &there.receiving, &value, b"request").and_then(Sealing::sealed).expect("sealed").into_parts();
    assert_eq!(sealed_value.stamped_class(), Some(Some(BETWEEN)));
    let open = OpenContext { by_role: BETWEEN, declared: None, key_records: &there.records, slot: (there.id, RECEIVES) };
    let mut keystore = std::mem::replace(&mut there.keystore, Keystore::in_memory());
    assert_eq!(crate::custody::deposit_travelled(&mut keystore, &policy, &sealed_value, b"request", None).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE, "the old open takes no list");
    assert!(crate::custody::deposit_travelled_by_records(&mut keystore, &policy, &open, &sealed_value, b"request", None).is_ok(), "deposited on the other machine");
}

/// The second reading of the first run (MED world_key.rs:118 and custody/deposit.rs:99): the two added doors take
/// Machine's records and the receiving slot from the caller's context and NOTHING else. A context built with another
/// class ("kept for years", whose list here is the pair) still seals the world key's wrap and the travelling value
/// under the class the door fixes, "between your machines" (three parts, its class stamped), and each opens by records
/// under that class, through the doors' opens even when their context too names the other class.
#[test]
fn the_world_key_and_a_custody_value_seal_between_machines_whatever_class_the_records_context_names() {
    use crate::world_key::{WorldKey, WorldKeyBinding, WorldKeyPad};
    let mut there = machine("the opening machine", &TRIPLE);
    let mut moved = revision_2(&TRIPLE);
    moved.classes[0].written = PAIR_LIST.to_vec();
    moved.classes[0].read = vec![Span { list: PAIR_LIST.to_vec(), from: 1, to: 2 }];
    let policy = settled(&moved);
    let between = CapsuleContext { key_records: Some(&there.records), expected_slot: Some((there.id, RECEIVES)), ..CapsuleContext::between_machines(Protects::Payload) };
    let elsewhere = CapsuleContext { by_role: CapsuleClass::KeptForYears, declared: Some(CapsuleClass::KeptForYears), ..between };
    let open = OpenContext { by_role: BETWEEN, declared: None, key_records: &there.records, slot: (there.id, RECEIVES) };
    let (key, pad) = (WorldKey::fresh(), WorldKeyPad::fresh());
    let binding = WorldKeyBinding { vault: Id::of(SEALED, &[b"vault"]), world: Id::of(SEALED, &[b"world"]), generation: 1, owner: Id::of(SEALED, &[b"owner"]), policy_revision: Id::of(SEALED, &[b"revision 2"]), commitment: key.commitment() };
    let (wrap, registration) = crate::world_key::seal_world_key_to_records(&policy, &elsewhere, &there.receiving, &binding, &key, &pad).and_then(Sealing::sealed).expect("sealed").into_parts();
    assert_eq!((wrap.stamped_class(), registration.list.len()), (Some(Some(BETWEEN)), 3), "the class is the door's, not the context's");
    assert_eq!(there.keystore.open_world_key_by_records(&policy, &open, &binding, &wrap, &pad).map(|opened| opened.commitment()), Ok(key.commitment()));
    let value = crate::SecretValue::from_text("stand-in-token-0001");
    let (sealed_value, registration) = crate::custody::seal_value_for_custody_to_records(&policy, &elsewhere, &there.receiving, &value, b"request").and_then(Sealing::sealed).expect("sealed").into_parts();
    assert_eq!((sealed_value.stamped_class(), registration.list.len()), (Some(Some(BETWEEN)), 3), "the class is the door's, not the context's");
    assert_eq!(there.keystore.open_sealed_to_key_records(&policy, &open, crate::custody::PURPOSE_TRAVELLING_VALUE, b"request", &sealed_value).as_deref(), Ok(&b"stand-in-token-0001"[..]));
    let open_elsewhere = OpenContext { by_role: CapsuleClass::KeptForYears, declared: Some(CapsuleClass::KeptForYears), ..open };
    assert_eq!(there.keystore.open_world_key_by_records(&policy, &open_elsewhere, &binding, &wrap, &pad).map(|opened| opened.commitment()), Ok(key.commitment()), "the open's class is the door's too");
    assert!(crate::custody::deposit_travelled_by_records(&mut there.keystore, &policy, &open_elsewhere, &sealed_value, b"request", None).is_ok(), "the open's class is the door's too");
}
