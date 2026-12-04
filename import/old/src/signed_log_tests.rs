//! The old signed log's frame and signatures, over entries laid out as the old encoder (`entry_value` of
//! crates/oneiron-authority/src/authority/wire_encode.rs) lays them out and signed over its transcript
//! (`transcript_value` of log_entry_op.rs: the domain, then the map of the unsigned entry, the signer's key and the
//! co-signers' keys). Keys are made from fixed made-up seeds.

use ed25519_dalek::{Signer, SigningKey};
use rmpv::Value;

use crate::{ImportRefusal, OLD_LOG_KINDS, OldLogOp, decode_old_log_entry, old_log_entry_hash};

const VAULT: [u8; 32] = [0x7f; 32];

struct Entry {
    vault: Option<[u8; 32]>,
    seq: u64,
    parents: Vec<[u8; 32]>,
    op: Vec<(Value, Value)>,
    signer: SigningKey,
    cosigners: Vec<SigningKey>,
    ts: u64,
}

/// A genesis's payload as the old encoder lays it out (`op_value`, `device_value`), the device being the signer.
fn genesis_op(signer: &SigningKey) -> Vec<(Value, Value)> {
    let map = |entries: Vec<(&str, Value)>| Value::Map(entries.into_iter().map(|(k, v)| (Value::from(k), v)).collect());
    vec![
        (Value::from("kind"), Value::from("genesis")),
        (Value::from("device"), map(vec![
            ("key", key_value(signer)),
            ("transport_key_binding", Value::Binary(vec![0; 32])),
            ("attestation", map(vec![("kind", Value::from("made-up-attestation")), ("evidence", Value::Binary(vec![]))])),
            ("tier", Value::from("software")),
            ("roles", Value::from(0x01_u64)),
        ])),
        (Value::from("genesis_nonce"), Value::Binary(vec![0x42; 32])),
        (Value::from("recovery_secret_step"), map(vec![
            ("commitment", Value::Binary(vec![0x43; 32])),
            ("outcome", Value::from("saved")),
        ])),
    ]
}

/// The bytes of a well-signed genesis (for the identity check's tests).
pub(crate) fn genesis_bytes() -> Vec<u8> {
    entry("genesis").bytes()
}

fn entry(kind: &str) -> Entry {
    let signer = SigningKey::from_bytes(&[7; 32]);
    Entry {
        vault: (kind != "genesis").then_some(VAULT),
        seq: 5,
        parents: if kind == "genesis" { vec![] } else { vec![[0x11; 32], [0x22; 32]] },
        op: if kind == "genesis" { genesis_op(&signer) } else { vec![(Value::from("kind"), Value::from(kind))] },
        signer,
        cosigners: vec![],
        ts: 1_700_000_000,
    }
}

fn key_value(key: &SigningKey) -> Value {
    Value::Map(vec![
        (Value::from("suite"), Value::from("ed25519")),
        (Value::from("public_key"), Value::Binary(key.verifying_key().to_bytes().to_vec())),
    ])
}

impl Entry {
    fn unsigned(&self) -> Vec<(Value, Value)> {
        vec![
            (Value::from("schema_version"), Value::from(1)),
            (Value::from("vault_id"), self.vault.map_or(Value::Nil, |id| Value::Binary(id.to_vec()))),
            (Value::from("seq"), Value::from(self.seq)),
            (Value::from("parent_hashes"), Value::Array(self.parents.iter().map(|h| Value::Binary(h.to_vec())).collect())),
            (Value::from("op"), Value::Map(self.op.clone())),
            (Value::from("ts"), Value::from(self.ts)),
        ]
    }

    fn transcript(&self) -> Vec<u8> {
        let mut out = b"oneiron/authority/v1".to_vec();
        let value = Value::Map(vec![
            (Value::from("entry"), Value::Map(self.unsigned())),
            (Value::from("signer"), key_value(&self.signer)),
            (Value::from("cosign_keys"), Value::Array(self.cosigners.iter().map(key_value).collect())),
        ]);
        rmpv::encode::write_value(&mut out, &value).unwrap();
        out
    }

    /// The signed bytes; `tamper` changes the unsigned fields after signing.
    fn bytes_with(&self, tamper: impl FnOnce(&mut Vec<(Value, Value)>)) -> Vec<u8> {
        let transcript = self.transcript();
        let signature = |key: &SigningKey| {
            Value::Map(vec![
                (Value::from("suite"), Value::from("ed25519")),
                (Value::from("public_key"), Value::Binary(key.verifying_key().to_bytes().to_vec())),
                (Value::from("signature"), Value::Binary(key.sign(&transcript).to_bytes().to_vec())),
            ])
        };
        let mut fields = self.unsigned();
        let ts = fields.pop().unwrap();
        fields.push((Value::from("signer"), signature(&self.signer)));
        fields.push((Value::from("cosigns"), Value::Array(self.cosigners.iter().map(signature).collect())));
        fields.push(ts);
        tamper(&mut fields);
        let mut out = Vec::new();
        rmpv::encode::write_value(&mut out, &Value::Map(fields)).unwrap();
        out
    }

    fn bytes(&self) -> Vec<u8> {
        self.bytes_with(|_| {})
    }
}

fn frame_refused(bytes: &[u8]) -> &'static str {
    match decode_old_log_entry(bytes) {
        Err(ImportRefusal::OldBodyRefused { body: "signed log entry", reason }) => reason,
        other => panic!("not refused by the frame: {other:?}"),
    }
}

#[test]
fn every_kind_but_the_genesis_is_refused_by_its_name_and_never_passed() {
    assert_eq!(OLD_LOG_KINDS.len(), 49);
    for kind in OLD_LOG_KINDS.into_iter().filter(|kind| *kind != "genesis") {
        let answer = decode_old_log_entry(&entry(kind).bytes());
        assert_eq!(answer, Err(ImportRefusal::NotCheckedYet(format!("the old signed log's kind {kind}"))));
    }
    refused_unknown_kind();
}

#[test]
fn a_well_signed_genesis_reads_with_its_device() {
    let read = decode_old_log_entry(&genesis_bytes()).unwrap();
    let signer = SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes();
    assert_eq!(read.signer, signer);
    let OldLogOp::Genesis { device, recovery_saved, .. } = read.op;
    assert_eq!((device.key, device.roles, device.tier, recovery_saved), (signer, 0x01, "software", true));
}

#[test]
fn a_genesis_payload_that_breaks_a_rule_is_refused() {
    let edits: [(&str, fn(&mut Vec<(Value, Value)>)); 7] = [
        ("a zero nonce", |op| op[2].1 = Value::Binary(vec![0; 32])),
        ("an outcome not saved or dismissed", |op| {
            let Value::Map(step) = &mut op[3].1 else { unreachable!() };
            step[1].1 = Value::from("lost");
        }),
        ("roles with neither owner nor admin", |op| set_device(op, 4, Value::from(0x04_u64))),
        ("an undefined role bit", |op| set_device(op, 4, Value::from(0x21_u64))),
        ("an unknown tier", |op| set_device(op, 3, Value::from("made_up_tier"))),
        ("a key of small order", |op| {
            let mut identity = vec![0_u8; 32];
            identity[0] = 1;
            set_device(op, 0, Value::Map(vec![(Value::from("suite"), Value::from("ed25519")), (Value::from("public_key"), Value::Binary(identity))]));
        }),
        ("a key out of order", |op| op.swap(1, 2)),
    ];
    for (what, edit) in edits {
        let mut genesis = entry("genesis");
        edit(&mut genesis.op);
        assert!(matches!(decode_old_log_entry(&genesis.bytes()), Err(ImportRefusal::OldBodyRefused { .. })), "{what}");
    }
}

fn set_device(op: &mut [(Value, Value)], at: usize, value: Value) {
    let Value::Map(device) = &mut op[1].1 else { unreachable!() };
    device[at].1 = value;
}

fn refused_unknown_kind() {
    let mut made_up = entry("enroll_device");
    made_up.op[0].1 = Value::from("made_up_kind");
    assert_eq!(frame_refused(&made_up.bytes()), "op kind is not one of the 49");
}

#[test]
fn the_hash_of_a_genesis_is_the_blake3_of_its_signed_bytes() {
    let bytes = genesis_bytes();
    assert_eq!(old_log_entry_hash(&bytes), *blake3::hash(&bytes).as_bytes());
    assert_eq!(decode_old_log_entry(&bytes).unwrap().hash, old_log_entry_hash(&bytes));
}

#[test]
fn a_changed_entry_or_a_signature_by_another_key_is_refused() {
    let signed = entry("enroll_device");
    let moved = signed.bytes_with(|fields| fields[7].1 = Value::from(1_700_000_001_u64));
    assert_eq!(frame_refused(&moved), "a signature does not verify over the entry");
    let other = SigningKey::from_bytes(&[8; 32]);
    let claimed = signed.bytes_with(|fields| {
        let Value::Map(signer) = &mut fields[5].1 else { unreachable!() };
        signer[1].1 = Value::Binary(other.verifying_key().to_bytes().to_vec());
    });
    assert_eq!(frame_refused(&claimed), "a signature does not verify over the entry");
    let weak = signed.bytes_with(|fields| {
        let Value::Map(signer) = &mut fields[5].1 else { unreachable!() };
        let mut identity = [0_u8; 32];
        identity[0] = 1;
        signer[1].1 = Value::Binary(identity.to_vec());
    });
    assert_eq!(frame_refused(&weak), "a signing key is of small order");
    let mut cosigned = entry("enroll_device");
    cosigned.cosigners = vec![SigningKey::from_bytes(&[9; 32])];
    assert!(matches!(decode_old_log_entry(&cosigned.bytes()), Err(ImportRefusal::NotCheckedYet(_))));
    let forged_cosign = cosigned.bytes_with(|fields| {
        let Value::Array(cosigns) = &mut fields[6].1 else { unreachable!() };
        let Value::Map(cosign) = &mut cosigns[0] else { unreachable!() };
        cosign[2].1 = Value::Binary(vec![0; 64]);
    });
    assert_eq!(frame_refused(&forged_cosign), "a signature does not verify over the entry");
}

#[test]
fn the_frame_holds_its_shape() {
    let mut genesis_with_vault = entry("genesis");
    genesis_with_vault.vault = Some(VAULT);
    frame_refused(&genesis_with_vault.bytes());
    let mut genesis_with_parent = entry("genesis");
    genesis_with_parent.parents = vec![[0x11; 32]];
    frame_refused(&genesis_with_parent.bytes());
    let mut no_vault = entry("enroll_device");
    no_vault.vault = None;
    assert_eq!(frame_refused(&no_vault.bytes()), "an entry after the genesis names its vault");
    let mut unsorted = entry("enroll_device");
    unsorted.parents.reverse();
    assert_eq!(frame_refused(&unsorted.bytes()), "parents are not sorted, each once");
    let mut twice = entry("enroll_device");
    twice.parents = vec![[0x11; 32], [0x11; 32]];
    assert_eq!(frame_refused(&twice.bytes()), "parents are not sorted, each once");
    let many = |kind: &str| {
        let mut many = entry(kind);
        many.parents = (0..33_u8).map(|at| [at; 32]).collect();
        decode_old_log_entry(&many.bytes())
    };
    assert!(matches!(many("enroll_device"), Err(ImportRefusal::OldBodyRefused { .. })));
    assert!(matches!(many("frontier_join"), Err(ImportRefusal::NotCheckedYet(_))), "a frontier join names any number");
    let mut self_cosigned = entry("enroll_device");
    self_cosigned.cosigners = vec![SigningKey::from_bytes(&[7; 32])];
    frame_refused(&self_cosigned.bytes());
    let swapped = entry("enroll_device").bytes_with(|fields| fields.swap(0, 2));
    assert_eq!(frame_refused(&swapped), "entry keys are not the eight pinned keys in their order");
    let version = entry("enroll_device").bytes_with(|fields| fields[0].1 = Value::from(2));
    assert_eq!(frame_refused(&version), "schema_version is not 1");
    let mut trailing = entry("enroll_device").bytes();
    trailing.push(0xC0);
    assert_eq!(frame_refused(&trailing), "trailing bytes after the entry");
}

#[test]
fn bytes_not_in_the_old_encoders_shortest_forms_are_refused() {
    let bytes = entry("enroll_device").bytes();
    let short = [0xA3, b's', b'e', b'q', 0x05];
    let at = bytes.windows(short.len()).position(|w| w == short).unwrap();
    let mut long = bytes[..at + 4].to_vec();
    long.extend_from_slice(&[0xCF, 0, 0, 0, 0, 0, 0, 0, 5]);
    long.extend_from_slice(&bytes[at + 5..]);
    assert_eq!(frame_refused(&long), "entry is not written in the shortest forms of the old encoder");
}

#[test]
fn a_p256_signature_is_refused_by_name() {
    let bytes = entry("enroll_device").bytes_with(|fields| {
        let Value::Map(signer) = &mut fields[5].1 else { unreachable!() };
        signer[0].1 = Value::from("p256");
    });
    assert_eq!(
        decode_old_log_entry(&bytes),
        Err(ImportRefusal::NotCheckedYet("a P-256 signature of the old signed log".to_owned()))
    );
}
