//! The old signed log's frame and signatures, over entries laid out as the old encoder (`entry_value` of
//! crates/oneiron-authority/src/authority/wire_encode.rs) lays them out and signed over its transcript
//! (`transcript_value` of log_entry_op.rs: the domain, then the map of the unsigned entry, the signer's key and the
//! co-signers' keys). Keys are made from fixed made-up seeds.

use ed25519_dalek::{Signer, SigningKey};
use rmpv::Value;

use crate::{CHECKED_LOG_KINDS, ImportRefusal, OLD_LOG_KINDS, OldKey, OldLogOp, decode_old_log_entry, old_log_entry_hash};

/// A made-up signer of the old signed log: its key as the old encoder writes it, and its signature over a transcript.
trait OldSigner {
    fn key_value(&self) -> Value;
    fn signature_value(&self, transcript: &[u8]) -> Value;
}

impl OldSigner for SigningKey {
    fn key_value(&self) -> Value {
        key_value(self)
    }

    fn signature_value(&self, transcript: &[u8]) -> Value {
        Value::Map(vec![
            (Value::from("suite"), Value::from("ed25519")),
            (Value::from("public_key"), Value::Binary(self.verifying_key().to_bytes().to_vec())),
            (Value::from("signature"), Value::Binary(self.sign(transcript).to_bytes().to_vec())),
        ])
    }
}

/// A P-256 signer from a fixed made-up seed: its key compressed, its signature 64 raw bytes with s in the low half.
struct P256Signer(p256::ecdsa::SigningKey);

impl P256Signer {
    fn from_seed(seed: u8) -> Self {
        Self(p256::ecdsa::SigningKey::from_slice(&[seed; 32]).unwrap())
    }

    fn compressed(&self) -> [u8; 33] {
        self.0.verifying_key().to_encoded_point(true).as_bytes().try_into().unwrap()
    }

    fn sign(&self, transcript: &[u8]) -> p256::ecdsa::Signature {
        let signature: p256::ecdsa::Signature = p256::ecdsa::signature::Signer::sign(&self.0, transcript);
        signature.normalize_s().unwrap_or(signature)
    }
}

impl OldSigner for P256Signer {
    fn key_value(&self) -> Value {
        map(vec![("suite", Value::from("p256")), ("public_key", Value::Binary(self.compressed().to_vec()))])
    }

    fn signature_value(&self, transcript: &[u8]) -> Value {
        map(vec![
            ("suite", Value::from("p256")),
            ("public_key", Value::Binary(self.compressed().to_vec())),
            ("signature", Value::Binary(self.sign(transcript).to_bytes().to_vec())),
        ])
    }
}

const VAULT: [u8; 32] = [0x7f; 32];

struct Entry {
    vault: Option<[u8; 32]>,
    seq: u64,
    parents: Vec<[u8; 32]>,
    op: Vec<(Value, Value)>,
    signer: Box<dyn OldSigner>,
    cosigners: Vec<Box<dyn OldSigner>>,
    ts: u64,
}

fn map(entries: Vec<(&str, Value)>) -> Value {
    Value::Map(entries.into_iter().map(|(k, v)| (Value::from(k), v)).collect())
}

/// A device as the old encoder lays it out (`device_value`).
fn device_value(key: &SigningKey, roles: u64) -> Value {
    map(vec![
        ("key", key_value(key)),
        ("transport_key_binding", Value::Binary(vec![0; 32])),
        ("attestation", map(vec![("kind", Value::from("made-up-attestation")), ("evidence", Value::Binary(vec![]))])),
        ("tier", Value::from("software")),
        ("roles", Value::from(roles)),
    ])
}

/// A genesis's payload as the old encoder lays it out (`op_value`), the device being the signer.
fn genesis_op(signer: &SigningKey) -> Vec<(Value, Value)> {
    vec![
        (Value::from("kind"), Value::from("genesis")),
        (Value::from("device"), device_value(signer, 0x01)),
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

/// The bytes of a well-signed slip revocation (for the identity check's tests).
pub(crate) fn slip_revoke_bytes() -> Vec<u8> {
    let mut entry = entry("slip_revoke");
    entry.op.push((Value::from("slip_id"), Value::Binary(vec![0x31; 32])));
    entry.bytes()
}

fn entry(kind: &str) -> Entry {
    let signer = SigningKey::from_bytes(&[7; 32]);
    Entry {
        vault: (kind != "genesis").then_some(VAULT),
        seq: 5,
        parents: if kind == "genesis" { vec![] } else { vec![[0x11; 32], [0x22; 32]] },
        op: if kind == "genesis" { genesis_op(&signer) } else { vec![(Value::from("kind"), Value::from(kind))] },
        signer: Box::new(signer),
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
            (Value::from("signer"), self.signer.key_value()),
            (Value::from("cosign_keys"), Value::Array(self.cosigners.iter().map(|key| key.key_value()).collect())),
        ]);
        rmpv::encode::write_value(&mut out, &value).unwrap();
        out
    }

    /// The signed bytes; `tamper` changes the unsigned fields after signing.
    fn bytes_with(&self, tamper: impl FnOnce(&mut Vec<(Value, Value)>)) -> Vec<u8> {
        let transcript = self.transcript();
        let mut fields = self.unsigned();
        let ts = fields.pop().unwrap();
        fields.push((Value::from("signer"), self.signer.signature_value(&transcript)));
        let cosigns = self.cosigners.iter().map(|key| key.signature_value(&transcript)).collect();
        fields.push((Value::from("cosigns"), Value::Array(cosigns)));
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
fn every_kind_not_checked_yet_is_refused_by_its_name_and_never_passed() {
    assert_eq!(OLD_LOG_KINDS.len(), 49);
    for kind in OLD_LOG_KINDS.into_iter().filter(|kind| !CHECKED_LOG_KINDS.contains(kind)) {
        let answer = decode_old_log_entry(&entry(kind).bytes());
        assert_eq!(answer, Err(ImportRefusal::NotCheckedYet(format!("the old signed log's kind {kind}"))));
    }
    refused_unknown_kind();
}

#[test]
fn a_well_signed_genesis_reads_with_its_device() {
    let read = decode_old_log_entry(&genesis_bytes()).unwrap();
    let signer = OldKey::Ed25519(SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes());
    assert_eq!(read.signer, signer);
    let OldLogOp::Genesis { device, recovery_saved, .. } = read.op else { panic!("not a genesis") };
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
    assert_eq!(frame_refused(&weak), "a key is not a strong Ed25519 point");
    let mut cosigned = entry("machine_profile");
    cosigned.cosigners = vec![Box::new(SigningKey::from_bytes(&[9; 32]))];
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
    self_cosigned.cosigners = vec![Box::new(SigningKey::from_bytes(&[7; 32]))];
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

/// `signed`'s bytes with the signer's map changed after signing.
fn with_signer_changed(signed: &Entry, change: impl FnOnce(&mut Vec<(Value, Value)>)) -> Vec<u8> {
    signed.bytes_with(|fields| {
        let Value::Map(signer) = &mut fields[5].1 else { unreachable!() };
        change(signer);
    })
}

#[test]
fn a_p256_signature_is_checked_as_the_old_crypto_checks_it() {
    let p256 = P256Signer::from_seed(0x21);
    let mut signed = entry("revoke_device");
    signed.op.push((Value::from("revoked_key"), key_value(&SigningKey::from_bytes(&[9; 32]))));
    signed.signer = Box::new(P256Signer::from_seed(0x21));
    assert_eq!(decode_old_log_entry(&signed.bytes()).map(|read| read.signer), Ok(OldKey::P256(p256.compressed())));
    // Moved after signing, or claimed by another P-256 key: refused.
    let moved = signed.bytes_with(|fields| fields[7].1 = Value::from(1_700_000_001_u64));
    assert_eq!(frame_refused(&moved), "a signature does not verify over the entry");
    let other = P256Signer::from_seed(0x22).compressed().to_vec();
    let claimed = with_signer_changed(&signed, |signer| signer[1].1 = Value::Binary(other));
    assert_eq!(frame_refused(&claimed), "a signature does not verify over the entry");
    // The same signature with s in the high half (the low one written twice): refused.
    let high = with_signer_changed(&signed, |signer| {
        let Value::Binary(bytes) = &signer[2].1 else { unreachable!() };
        let (r, s) = p256::ecdsa::Signature::from_slice(bytes).unwrap().split_scalars();
        signer[2].1 = Value::Binary(p256::ecdsa::Signature::from_scalars(r, -s).unwrap().to_bytes().to_vec());
    });
    assert_eq!(frame_refused(&high), "a P-256 signature's s is not in its low half");
    // The key uncompressed: refused, as the old key's canonical form is compressed.
    let uncompressed = p256.0.verifying_key().to_encoded_point(false).as_bytes().to_vec();
    let long_key = with_signer_changed(&signed, |signer| signer[1].1 = Value::Binary(uncompressed));
    assert_eq!(frame_refused(&long_key), "a P-256 key is 33 bytes, compressed");
    // A passkey's assertion in its envelope (another length than 64): refused by name, never passed.
    let assertion = with_signer_changed(&signed, |signer| signer[2].1 = Value::Binary(vec![0x5a; 200]));
    assert_eq!(
        decode_old_log_entry(&assertion),
        Err(ImportRefusal::NotCheckedYet("a passkey assertion of the old signed log".to_owned()))
    );
    // A P-256 co-signer comes after every Ed25519 co-signer, as the old keys were ordered.
    let mut cosigned = entry("revoke_device");
    cosigned.op.push((Value::from("revoked_key"), key_value(&SigningKey::from_bytes(&[9; 32]))));
    cosigned.cosigners = vec![Box::new(SigningKey::from_bytes(&[8; 32])), Box::new(P256Signer::from_seed(0x21))];
    assert!(decode_old_log_entry(&cosigned.bytes()).is_ok());
    cosigned.cosigners.reverse();
    assert_eq!(frame_refused(&cosigned.bytes()), "co-signers are not ordered by key, each once, none the signer");
}

/// An entry of `kind` whose op is `entries` after the kind.
fn with_op(kind: &str, entries: Vec<(&str, Value)>) -> Result<OldLogOp, ImportRefusal> {
    let mut entry = entry(kind);
    entry.op.extend(entries.into_iter().map(|(k, v)| (Value::from(k), v)));
    decode_old_log_entry(&entry.bytes()).map(|read| read.op)
}

#[test]
fn each_checked_kind_reads_and_holds_its_rules() {
    let slip = || Value::Binary(vec![0x31; 32]);
    let id = "7a7a7a7a7a7a7a7a7a7a7a7a7a7a7a7a";
    let other = SigningKey::from_bytes(&[9; 32]);
    assert!(matches!(with_op("slip_revoke", vec![("slip_id", slip())]), Ok(OldLogOp::SlipRevoke { .. })));
    assert!(matches!(with_op("slip_consume", vec![("slip_id", slip())]), Ok(OldLogOp::SlipConsume { .. })));
    assert!(matches!(with_op("slip_consume", vec![("slip_id", Value::Binary(vec![0; 32]))]), Err(ImportRefusal::OldBodyRefused { .. })));
    assert!(with_op("slip_grant_revoke", vec![("grant_ref", Value::from(id)), ("membership_receipt", Value::Nil)]).is_ok());
    assert!(with_op("slip_grant_revoke", vec![("grant_ref", Value::from(id)), ("membership_receipt", Value::from(id))]).is_ok());
    for (grant, receipt) in [(id.to_uppercase(), Value::Nil), (id.to_owned(), Value::from(id.to_uppercase())), ("0".repeat(32), Value::Nil)] {
        let read = with_op("slip_grant_revoke", vec![("grant_ref", Value::from(grant.as_str())), ("membership_receipt", receipt)]);
        assert!(matches!(read, Err(ImportRefusal::OldBodyRefused { .. })), "{grant}");
    }
    assert!(with_op("removal_archive_consume", vec![("slip_id", slip()), ("member", Value::from(id))]).is_ok());
    assert!(with_op("removal_archive_consume", vec![("slip_id", slip()), ("member", Value::from(id.to_uppercase()))]).is_err());
    assert!(matches!(with_op("enroll_device", vec![("device", device_value(&other, 0x04))]), Ok(OldLogOp::EnrollDevice { .. })));
    assert!(with_op("enroll_device", vec![("device", device_value(&other, 0))]).is_err());
    assert!(matches!(with_op("revoke_device", vec![("revoked_key", key_value(&other))]), Ok(OldLogOp::RevokeDevice { .. })));
    let p256 = P256Signer::from_seed(0x21);
    assert_eq!(
        with_op("revoke_device", vec![("revoked_key", p256.key_value())]),
        Ok(OldLogOp::RevokeDevice { key: OldKey::P256(p256.compressed()) })
    );
    let off_curve = map(vec![("suite", Value::from("p256")), ("public_key", Value::Binary([&[2][..], &[0xff; 32]].concat()))]);
    assert!(with_op("revoke_device", vec![("revoked_key", off_curve)]).is_err());
    let signer = SigningKey::from_bytes(&[7; 32]);
    assert!(with_op("rotate_key", vec![("old_key", key_value(&signer)), ("new_device", device_value(&other, 0x01))]).is_ok());
    assert!(with_op("rotate_key", vec![("old_key", key_value(&other)), ("new_device", device_value(&other, 0x01))]).is_err());
    assert!(matches!(with_op("re_root", vec![("new_device", device_value(&other, 0x02))]), Ok(OldLogOp::ReRoot { .. })));
    assert!(with_op("re_root", vec![("new_device", device_value(&other, 0x04))]).is_err(), "a root holds the owner or the admin role");
    assert!(with_op("slip_revoke", vec![("slip_id", slip()), ("made_up", Value::Nil)]).is_err());
    let binding = |kind: &str, class: &str, epoch: u64, actor: &str| {
        with_op(kind, vec![
            ("authority_key", key_value(&other)),
            ("actor_ref", Value::from(actor)),
            ("actor_class", Value::from(class)),
            ("epoch", Value::from(epoch)),
        ])
    };
    assert!(matches!(binding("bind_actor", "agent", 3, id), Ok(OldLogOp::BindActor { class: "agent", epoch: 3, .. })));
    assert!(matches!(binding("rebind_actor", "human", 4, id), Ok(OldLogOp::RebindActor { .. })));
    for (class, epoch, actor) in [("Human", 3, id.to_owned()), ("agent", 0, id.to_owned()), ("agent", 3, id.to_uppercase())] {
        assert!(binding("bind_actor", class, epoch, &actor).is_err(), "{class} {epoch} {actor}");
    }
    let revoke = |epoch: u64| with_op("revoke_actor", vec![("authority_key", key_value(&other)), ("epoch", Value::from(epoch))]);
    assert!(matches!(revoke(5), Ok(OldLogOp::RevokeActor { epoch: 5, .. })));
    assert!(revoke(0).is_err());
}

/// An owner's own act from this install, as the old encoder lays it out (`owner_act_value`), its keys in order.
fn owner_act_entries(act: &str, target: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("owner", Value::from("7b7b7b7b7b7b7b7b7b7b7b7b7b7b7b7b")),
        ("by", Value::from("owner")),
        ("agent", Value::Nil),
        ("grant", Value::Nil),
        ("surface", Value::from("this_install")),
        ("surface_machine", Value::Nil),
        ("act", Value::from(act)),
        ("target", Value::from(target)),
        ("seen", Value::Binary(vec![0; 32])),
        ("answer", Value::Nil),
    ]
}

#[test]
fn a_device_succession_carries_the_owners_own_act_on_the_clients_derived_id() {
    let (client, device_key) = (3_u64, [0x44_u8; 32]);
    // The target as the old engine derives it (`device_succession_target`, `EntityId::derive`), written out here.
    let mut hasher = blake3::Hasher::new_derive_key("oneiron/device-succession-target/v1");
    for part in [&client.to_le_bytes()[..], &device_key[..]] {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    let mut target = hasher.finalize().as_bytes()[..16].to_vec();
    target[6] = (target[6] & 0x0F) | 0x80;
    target[8] = (target[8] & 0x3F) | 0x80;
    let target: String = target.iter().map(|byte| format!("{byte:02x}")).collect();
    let succession = |act: Vec<(&'static str, Value)>, client: u64| {
        with_op("device_succession", vec![
            ("act", map(act)),
            ("machine", Value::from("7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d")),
            ("client", Value::from(client)),
            ("device_key", Value::Binary(device_key.to_vec())),
            ("successor", Value::from("7e7e7e7e7e7e7e7e7e7e7e7e7e7e7e7e")),
        ])
    };
    let read = succession(owner_act_entries("device_succession", &target), client).unwrap();
    let OldLogOp::DeviceSuccession { act, client: 3, .. } = read else { panic!("{read:?}") };
    assert_eq!((act.act, act.agent, act.surface, act.answer), ("device_succession", None, "this_install", None));

    // Each break of the old rules is refused: another target, another act kind, an agent's act, an answered ask, client
    // zero, an act kind the old engine did not name, a linked device with no machine, a key out of order.
    let mut breaks = vec![
        (owner_act_entries("device_succession", "7c7c7c7c7c7c7c7c7c7c7c7c7c7c7c7c"), client),
        (owner_act_entries("origin_cut", &target), client),
        (owner_act_entries("device_succession", &target), 0),
        (owner_act_entries("made_up_act", &target), client),
    ];
    let mut by_agent = owner_act_entries("device_succession", &target);
    by_agent[1].1 = Value::from("agent");
    by_agent[2].1 = Value::from("7a7a7a7a7a7a7a7a7a7a7a7a7a7a7a7a");
    by_agent[3].1 = Value::from("797979797979797979797979797979ff");
    breaks.push((by_agent, client));
    let mut answered = owner_act_entries("device_succession", &target);
    answered[9].1 = Value::from("7a7a7a7a7a7a7a7a7a7a7a7a7a7a7a7a");
    breaks.push((answered, client));
    let mut linked = owner_act_entries("device_succession", &target);
    linked[4].1 = Value::from("linked_device");
    breaks.push((linked, client));
    let mut swapped = owner_act_entries("device_succession", &target);
    swapped.swap(7, 8);
    breaks.push((swapped, client));
    for (at, (act, client)) in breaks.into_iter().enumerate() {
        assert!(matches!(succession(act, client), Err(ImportRefusal::OldBodyRefused { .. })), "break {at}");
    }
}

/// `EntityId::derive` of the old engine, written out: BLAKE3 derive-key under `domain`, each part with its length.
fn derived_hex(domain: &str, parts: &[&[u8]]) -> String {
    let mut hasher = blake3::Hasher::new_derive_key(domain);
    for part in parts {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    let mut id = hasher.finalize().as_bytes()[..16].to_vec();
    id[6] = (id[6] & 0x0F) | 0x80;
    id[8] = (id[8] & 0x3F) | 0x80;
    id.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn an_origin_cut_and_a_home_node_pick_carry_the_owners_own_act_on_their_target() {
    let repo = [0x55_u8; 32];
    let cut_target = derived_hex("oneiron/origin-cut-target/v1", &[&repo]);
    let cut = |act: &str, target: &str, epoch: u64| {
        with_op("origin_cut", vec![
            ("act", map(owner_act_entries(act, target))),
            ("machine", Value::from("7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d")),
            ("repo", Value::Binary(repo.to_vec())),
            ("epoch", Value::from(epoch)),
            ("writer", Value::from("7e7e7e7e7e7e7e7e7e7e7e7e7e7e7e7e")),
        ])
    };
    assert!(matches!(cut("origin_cut", &cut_target, 2), Ok(OldLogOp::OriginCut { epoch: 2, .. })));
    assert!(matches!(cut("origin_cut", &cut_target, 0), Err(ImportRefusal::OldBodyRefused { .. })));
    assert!(matches!(cut("origin_cut", "7c7c7c7c7c7c7c7c7c7c7c7c7c7c7c7c", 2), Err(ImportRefusal::OldBodyRefused { .. })));
    assert!(matches!(cut("home_node_pick", &cut_target, 2), Err(ImportRefusal::OldBodyRefused { .. })));

    // A home node pick's target is the entry's vault id read as an entity id: its first 16 bytes.
    let vault_target: String = VAULT[..16].iter().map(|byte| format!("{byte:02x}")).collect();
    let pick = |target: &str, node: Value| {
        with_op("home_node_pick", vec![
            ("act", map(owner_act_entries("home_node_pick", target))),
            ("machine", Value::from("7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d")),
            ("node_id", node),
        ])
    };
    assert!(matches!(pick(&vault_target, Value::from(4)), Ok(OldLogOp::HomeNodePick { node_id: Some(4), .. })));
    assert!(matches!(pick(&vault_target, Value::Nil), Ok(OldLogOp::HomeNodePick { node_id: None, .. })));
    assert!(matches!(pick(&vault_target, Value::from(0)), Err(ImportRefusal::OldBodyRefused { .. })));
    assert!(matches!(pick(&cut_target, Value::from(4)), Err(ImportRefusal::OldBodyRefused { .. })));
}

#[test]
fn a_full_copy_mark_is_signed_by_one_ed25519_key_alone() {
    let mark = |held: Value| {
        let mut entry = entry("full_copy_mark");
        entry.op.extend([(Value::from("machine"), Value::from("7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d")), (Value::from("held"), held)]);
        entry
    };
    assert!(matches!(decode_old_log_entry(&mark(Value::from(true)).bytes()).map(|read| read.op), Ok(OldLogOp::FullCopyMark { held: true, .. })));
    assert!(decode_old_log_entry(&mark(Value::from(1)).bytes()).is_err());
    let mut cosigned = mark(Value::from(false));
    cosigned.cosigners = vec![Box::new(SigningKey::from_bytes(&[9; 32]))];
    assert_eq!(frame_refused(&cosigned.bytes()), "a full copy mark is signed by one Ed25519 key alone");
    let mut by_p256 = mark(Value::from(false));
    by_p256.signer = Box::new(P256Signer::from_seed(0x21));
    assert_eq!(frame_refused(&by_p256.bytes()), "a full copy mark is signed by one Ed25519 key alone");
}

#[test]
fn an_export_act_names_the_reserved_export_target_and_revision_zero() {
    // `owner_act_target("vault.export")` of the old engine, written out.
    let target: String = blake3::derive_key("oneiron owner act target v1", b"vault.export")[..16].iter().map(|b| format!("{b:02x}")).collect();
    let export = |act: Vec<(&'static str, Value)>, format: &str, digest: Value| {
        with_op("export_act", vec![
            ("act", map(act)),
            ("machine", Value::from("7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d")),
            ("export", Value::from("7e7e7e7e7e7e7e7e7e7e7e7e7e7e7e7e")),
            ("format", Value::from(format)),
            ("bytes", Value::from(4096)),
            ("digest", digest),
        ])
    };
    let read = export(owner_act_entries("export", &target), "oneiron-vault-archive", Value::Binary(vec![0x66; 32]));
    assert!(matches!(read, Ok(OldLogOp::ExportAct { bytes: Some(4096), digest: Some(_), .. })), "{read:?}");
    // An agent under a Grant may carry an export; an agent may not answer an ask.
    let mut by_agent = owner_act_entries("export", &target);
    by_agent[1].1 = Value::from("agent");
    by_agent[2].1 = Value::from("7a7a7a7a7a7a7a7a7a7a7a7a7a7a7a7a");
    by_agent[3].1 = Value::from("797979797979797979797979797979ff");
    assert!(export(by_agent.clone(), "okf", Value::Nil).is_ok());
    by_agent[9].1 = Value::from("7a7a7a7a7a7a7a7a7a7a7a7a7a7a7a7a");
    assert!(export(by_agent, "okf", Value::Nil).is_err());
    let mut seen = owner_act_entries("export", &target);
    seen[8].1 = Value::Binary(vec![1; 32]);
    for (at, refused) in [
        export(seen, "okf", Value::Nil),
        export(owner_act_entries("export", "7c7c7c7c7c7c7c7c7c7c7c7c7c7c7c7c"), "okf", Value::Nil),
        export(owner_act_entries("export_act", &target), "okf", Value::Nil),
        export(owner_act_entries("export", &target), "", Value::Nil),
        export(owner_act_entries("export", &target), &"f".repeat(65), Value::Nil),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(matches!(refused, Err(ImportRefusal::OldBodyRefused { .. })), "case {at}: {refused:?}");
    }
}
