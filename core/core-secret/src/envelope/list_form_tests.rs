//! Machine resolves active records by slot and opening records by recipient and reference.

use super::*;
use crate::inventory::{ActiveKeyRecords, HandedKeyRecord, KeyRecordsToOpen, NamedRecord, OpenContext, Registration, key_record_reference};
use crate::policy::{Policy, PolicyStanding, Span};
use crate::{AlgorithmId, Keystore};

const SEALED: Purpose = Purpose::new("test.list_form.sealed");
const RECEIVES: &str = "test.list_form.receives_sealed";
pub(super) const BETWEEN: CapsuleClass = CapsuleClass::BetweenYourMachines;
const PAIR_LIST: [AlgorithmId; 2] = [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024];
const TRIPLE: [AlgorithmId; 3] = [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024, AlgorithmId::HQC_5];
pub(super) const EVERY_ROW: [AlgorithmId; 4] = [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024, AlgorithmId::FRODO_KEM_1344_AES, AlgorithmId::HQC_5];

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

impl Records {
    fn opening(&self, recipient: Id) -> OpenContext<'_> {
        OpenContext {
            by_role: BETWEEN,
            declared: None,
            key_records: self,
            slot: (recipient, RECEIVES),
        }
    }
}

pub(super) struct Machine {
    pub(super) keystore: Keystore,
    pub(super) receiving: ReceivingKey,
    id: Id,
    records: Records,
}

impl Machine {
    pub(super) fn sealing(&self) -> CapsuleContext<'_> {
        CapsuleContext {
            key_records: Some(&self.records),
            expected_slot: Some((self.id, RECEIVES)),
            ..CapsuleContext::between_machines(Protects::Payload)
        }
    }

    pub(super) fn opening(&self) -> OpenContext<'_> {
        self.records.opening(self.id)
    }

    pub(super) fn recipients(&self) -> Vec<leaf_crypto::PartRecipient<'_>> {
        self.records.0.iter().map(|record| leaf_crypto::PartRecipient {
            part: leaf_crypto::algorithm(record.algorithm).unwrap(),
            public_key: &record.public,
            key_record: key_record_reference(&record.id),
        }).collect()
    }
}

fn draw(bytes: &mut [u8]) -> Result<(), leaf_crypto::Error> {
    bytes.copy_from_slice(&crate::Keystore::random(bytes.len()));
    Ok(())
}

/// A machine with an active record of every algorithm of `list`: generation 1 of the receiving key's two parts,
/// and a key of its own for every other algorithm.
pub(super) fn machine(name: &str, list: &[AlgorithmId]) -> Machine {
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

pub(super) fn settled(policy: &Policy) -> PolicyRead {
    PolicyRead { value: policy.to_value(), standing: PolicyStanding::Settled, restored_copy: false, heads: Vec::new() }
}

/// Revision 2: every class writes `written`, and reads the pair at revision 1 and `written` at revision 2.
pub(super) fn revision_2(written: &[AlgorithmId]) -> Policy {
    let mut policy = Policy::default_of_the_build().next_revision();
    for class in &mut policy.classes {
        class.written = written.to_vec();
        class.read = vec![Span { list: PAIR_LIST.to_vec(), from: 1, to: 1 }, Span { list: written.to_vec(), from: 2, to: 2 }];
    }
    policy
}

fn seal_to(policy: &PolicyRead, to: &Machine, plain: &[u8]) -> Result<Sealing, Refusal> {
    seal_for(policy, &to.sealing(), &to.receiving, SEALED, b"bound", plain)
}

fn sealed(policy: &PolicyRead, to: &Machine, plain: &[u8]) -> (Envelope, Registration) {
    seal_to(policy, to, plain).and_then(Sealing::sealed).expect("sealed").into_parts()
}

fn open_on(policy: &PolicyRead, at: &Machine, records: &Records, capsule: &Envelope) -> Result<Vec<u8>, Refusal> {
    let context = OpenContext { key_records: records, ..at.opening() };
    at.keystore.open_sealed_to_key_records(policy, &context, SEALED, b"bound", capsule)
}

fn word(answer: Result<Vec<u8>, Refusal>) -> core_base::register::Name {
    answer.expect_err("refused").word
}

fn seal_list<'a>(
    recipients: &'a [leaf_crypto::PartRecipient<'a>],
    cipher: leaf_crypto::SuiteId,
) -> Envelope {
    seal_parts(
        &header(FOR_A_MACHINE, cipher, 2),
        &|| leaf_crypto::SealKey::Parts { class: BETWEEN, recipients },
        SEALED,
        b"bound",
        b"plain",
        leaf_crypto::MAX_PLAINTEXT_LEN,
        &mut getrandom::SysRng,
    )
    .unwrap()
}

/// The class byte follows the exchange id in a list-form capsule.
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
        let claims_the_other = there.opening();
        assert_eq!(here.keystore.open_sealed_to_key_records(&policy, &claims_the_other, SEALED, b"bound", &capsule).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    }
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
    let pair_as_list = seal_list(&there.recipients()[..2], policy::REVISION_1_PAYLOAD_CIPHER);
    assert!(Envelope::from_bytes(pair_as_list.as_bytes().to_vec()).is_none() && Envelope::from_borrowed(pair_as_list.as_bytes()).is_none());
    let reads_the_pair_at_2 = settled(&Policy::default_of_the_build().next_revision());
    assert_eq!(word(open_on(&reads_the_pair_at_2, &there, &there.records, &pair_as_list)), words::NOT_SEALED_FOR_THIS_MACHINE, "an envelope made past the reader opens nothing either");
}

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

#[test]
fn a_list_form_capsule_whose_header_the_leafs_open_refuses_asks_for_no_private_half() {
    let there = machine("the opening machine", &TRIPLE);
    let recipients = there.recipients();
    let asked = std::cell::Cell::new(0);
    let context = there.opening();
    let parts_of = |list: &leaf_crypto::CapsuleList| {
        asked.set(asked.get() + 1);
        let judged = records_to_open(list, &context).ok()?;
        judged.into_iter().map(|(part, public)| Some(PartToOpen { secret: there.keystore.part_secret(part.facts.id, &public)?, part, public })).collect()
    };
    let other = seal_list(&recipients, leaf_crypto::SuiteId::AES256GCM_V1);
    assert_eq!((open_list_form(BETWEEN, &parts_of, SEALED, b"bound", other.as_bytes()), asked.get()), (None, 0), "no private half was asked");
    let ours = seal_list(&recipients, policy::REVISION_1_PAYLOAD_CIPHER);
    assert_eq!((open_list_form(BETWEEN, &parts_of, SEALED, b"bound", ours.as_bytes()).as_deref(), asked.get()), (Some(&b"plain"[..]), 1));
}

#[test]
fn world_key_and_custody_use_machine_records_even_when_the_caller_names_another_class() {
    use crate::custody::{
        PURPOSE_TRAVELLING_VALUE, deposit_travelled, deposit_travelled_by_records,
        seal_value_for_custody, seal_value_for_custody_to_records,
    };
    use crate::world_key::{
        WorldKey, WorldKeyBinding, WorldKeyPad, seal_world_key, seal_world_key_to_records,
    };
    use CapsuleClass::KeptForYears;

    let (key, pad) = (WorldKey::fresh(), WorldKeyPad::fresh());
    let binding = WorldKeyBinding {
        vault: Id::of(SEALED, &[b"vault"]),
        world: Id::of(SEALED, &[b"world"]),
        generation: 1,
        owner: Id::of(SEALED, &[b"owner"]),
        policy_revision: Id::of(SEALED, &[b"revision 2"]),
        commitment: key.commitment(),
    };
    let value = crate::SecretValue::from_text("stand-in-token-0001");
    for declared in [None, Some(KeptForYears)] {
        let mut there = machine("the opening machine", &TRIPLE);
        let mut moved = revision_2(&TRIPLE);
        if declared.is_some() {
            moved.classes[0].written = PAIR_LIST.to_vec();
            moved.classes[0].read = vec![Span { list: PAIR_LIST.to_vec(), from: 1, to: 2 }];
        }
        let policy = settled(&moved);
        let to = &there.receiving;
        let by_role = declared.unwrap_or(BETWEEN);
        let records = CapsuleContext { by_role, declared, ..there.sealing() };
        let open = there.records.opening(there.id);
        let context = OpenContext { by_role, declared, ..there.records.opening(there.id) };
        let waits = Ok(Sealing::Waits(WaitsFor::NotBuilt));
        assert_eq!(seal_world_key(&policy, to, &binding, &key, &pad), waits);
        assert_eq!(seal_value_for_custody(&policy, to, &value, b"request"), waits);

        let sealed = seal_world_key_to_records(&policy, &records, to, &binding, &key, &pad);
        let (wrap, registration) = sealed.and_then(Sealing::sealed).unwrap().into_parts();
        assert_eq!(registration.kind, crate::StoredKind::KeyWrap);
        assert_eq!((wrap.stamped_class(), registration.list.len()), (Some(Some(BETWEEN)), 3));
        let ks = &there.keystore;
        assert_eq!(ks.open_world_key(&policy, &binding, &wrap, &pad).unwrap_err().word, words::WORLD_KEY_UNOPENED);
        let check_wrap = |cx: &OpenContext| {
            let opened = ks.open_world_key_by_records(&policy, cx, &binding, &wrap, &pad).unwrap();
            assert_eq!(opened.commitment(), key.commitment());
        };
        check_wrap(&context);
        if declared.is_some() {
            check_wrap(&open);
        }

        let sealed = seal_value_for_custody_to_records(&policy, &records, to, &value, b"request");
        let (sealed, registration) = sealed.and_then(Sealing::sealed).unwrap().into_parts();
        assert_eq!((sealed.stamped_class(), registration.list.len()), (Some(Some(BETWEEN)), 3));
        let read = ks.open_sealed_to_key_records(&policy, &open, PURPOSE_TRAVELLING_VALUE, b"request", &sealed);
        assert_eq!(read.unwrap(), b"stand-in-token-0001");
        let old = deposit_travelled(&mut there.keystore, &policy, &sealed, b"request", None);
        assert_eq!(old.unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
        deposit_travelled_by_records(&mut there.keystore, &policy, &context, &sealed, b"request", None).unwrap();
    }
}
