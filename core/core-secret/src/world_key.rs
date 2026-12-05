//! The key material of a world's keys: a world key wrapped for one machine, split by an erasable pad.
// PORTED FROM crates/oneiron/src/world_keys/wrap.rs (128 lines) and crates/oneiron-store/src/key_material.rs (92 lines):
// the rule is kept, the code around it is not.
// - A wrap is sealed for ONE machine's receiving key (card T26, `seal_for_machine`) and bound to the
//   world, the key's generation, the owner, the policy revision and the key's commitment: the old
//   header-and-payload checks are one binding here, and a wrap made for any other binding fails its tag.
// - The plain text of a wrap never holds the key whole: it holds `key XOR pad`, and the pad rides a
//   row of its own that can be erased; erasing a world's pads leaves every wrap of it useless (old fix 7).
// - After the open, the key is checked against its commitment: a wrong pad or other key bytes are refused.
// Not ported, one line each: `derive_guarded` (no caller derives a subkey of a world key in NEW); `os_fill`
// (the one draw is `Keystore::random`); `WorldKeyDestruction` and its causes (a row of the Place notion,
// ids only, written by the Gate at an erase); `page_seal_open_error` (LMDB's page seal is the Store's);
// crates/oneiron-records/src/world_keys/state.rs (35 lines: views of a world's recovery, no key material);
// "base reality has no world key" (no world of NEW is keyless by kind; the caller decides which worlds are private).

use crate::envelope::{Envelope, ReceivingKey, Sealing, Secret32};
use crate::inventory::{CapsuleContext, KeyCommitment, OpenContext, Protects};
use crate::policy::PolicyRead;
use crate::{Keystore, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;

/// The purpose a world key's wrap is sealed for.
pub const PURPOSE_WORLD_KEY_WRAP: Purpose = Purpose::new("secret.world_key_wrap");
/// The purpose of a world key's commitment.
pub const PURPOSE_WORLD_KEY_COMMITMENT: Purpose = Purpose::new("secret.world_key_commitment");
/// The purpose of a wrap's binding.
pub const PURPOSE_WORLD_KEY_BINDING: Purpose = Purpose::new("secret.world_key_binding");

/// A world's key: 32 secret bytes, wiped when dropped, never printed and never serialized.
pub struct WorldKey(Secret32);

impl std::fmt::Debug for WorldKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WorldKey({})", self.commitment().short())
    }
}

impl WorldKey {
    /// A new world key from the operating system's randomness.
    pub fn fresh() -> WorldKey {
        WorldKey(Secret32::fresh())
    }
    /// What the key's row names it by: the same for the same bytes, and shows nothing of them.
    pub fn commitment(&self) -> Id {
        Id::of_secret(PURPOSE_WORLD_KEY_COMMITMENT, &[&self.0.0])
    }
    /// What the inventory finds this key under, in a wrap of it for any purpose and any recipient.
    pub fn key_commitment(&self) -> KeyCommitment {
        KeyCommitment::of(&self.0.0)
    }
}

/// The pad a world key is split by. Alone it shows nothing of the key; it rides a row of its own,
/// and erasing that row leaves every wrap of the key useless. Wiped when dropped.
pub struct WorldKeyPad(Secret32);

impl std::fmt::Debug for WorldKeyPad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WorldKeyPad(..)")
    }
}

impl WorldKeyPad {
    pub fn fresh() -> WorldKeyPad {
        WorldKeyPad(Secret32::fresh())
    }
    /// The pad as its own erasable row stores it, and back.
    pub fn from_bytes(bytes: [u8; 32]) -> WorldKeyPad {
        WorldKeyPad(Secret32(bytes))
    }
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0.0
    }
    fn apply(&self, half: &[u8; 32]) -> Secret32 {
        let mut out = Secret32([0u8; 32]);
        for (o, (a, b)) in out.0.iter_mut().zip(half.iter().zip(self.0.0.iter())) {
            *o = a ^ b;
        }
        out
    }
}

/// What one wrap of a world key is made for: it opens for exactly this binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldKeyBinding {
    pub vault: Id,
    pub world: Id,
    pub generation: u32,
    pub owner: Id,
    pub policy_revision: Id,
    /// The key's [`WorldKey::commitment`], as its row names it.
    pub commitment: Id,
}

impl WorldKeyBinding {
    fn bytes(&self) -> [u8; 33] {
        let generation = self.generation.to_le_bytes();
        let ids = [self.vault, self.world, self.owner, self.policy_revision, self.commitment].map(|id| id.to_stored());
        Id::of(PURPOSE_WORLD_KEY_BINDING, &[&ids[0], &ids[1], &generation, &ids[2], &ids[3], &ids[4]]).to_stored()
    }
}

/// Wraps `key` for the machine that holds `to`'s private half, split by `pad`, under `binding`. The
/// wrap is registered in the inventory as a wrap of this key ([`WorldKey::key_commitment`]).
/// Refused with `secret.world_key_unopened` when the binding names another key. The policy is resolved first: where
/// the seal waits ([`Sealing::Waits`]), the key was not hashed against the binding and not split.
pub fn seal_world_key(policy: &PolicyRead, to: &ReceivingKey, binding: &WorldKeyBinding, key: &WorldKey, pad: &WorldKeyPad) -> Result<Sealing, Refusal> {
    seal_world_key_with(policy, CapsuleContext::between_machines(Protects::Payload), to, binding, key, pad, &mut getrandom::SysRng)
}

/// [`seal_world_key`] to the receiving machine's signed key records (the encryption switch, design part 3): `records`
/// is a [`CapsuleContext`] whose `key_records` and `expected_slot` name Machine's state and the receiving machine's
/// slot. Under a list other than X25519 + ML-KEM-1024 the wrap is sealed in the list form to the ACTIVE record of
/// every part (it waits while one is missing); under the pair its registration names the two records. ONLY
/// `key_records` and `expected_slot` are taken from `records`: the class is the door's ("between your machines"),
/// whatever role or declared class the context names, and the wrap is registered as a wrap of this key. It can NOT
/// reach a private key: records are ids and public bytes.
pub fn seal_world_key_to_records(policy: &PolicyRead, records: &CapsuleContext, to: &ReceivingKey, binding: &WorldKeyBinding, key: &WorldKey, pad: &WorldKeyPad) -> Result<Sealing, Refusal> {
    let between = CapsuleContext { key_records: records.key_records, expected_slot: records.expected_slot, ..CapsuleContext::between_machines(Protects::Payload) };
    seal_world_key_with(policy, between, to, binding, key, pad, &mut getrandom::SysRng)
}

/// [`seal_world_key`] with every random byte of the seal from the draw handed in (the host's).
pub fn seal_world_key_from(policy: &PolicyRead, to: &ReceivingKey, binding: &WorldKeyBinding, key: &WorldKey, pad: &WorldKeyPad, draw: &mut crate::Draw<'_>) -> Result<Sealing, Refusal> {
    seal_world_key_with(policy, CapsuleContext::between_machines(Protects::Payload), to, binding, key, pad, &mut crate::envelope::DrawRng(draw))
}

fn seal_world_key_with(policy: &PolicyRead, between: CapsuleContext, to: &ReceivingKey, binding: &WorldKeyBinding, key: &WorldKey, pad: &WorldKeyPad, rng: &mut (impl rand_core::TryCryptoRng + ?Sized)) -> Result<Sealing, Refusal> {
    // The policy first and ONCE, by the first step of every seal: a wrap that waits has hashed no key and split
    // none, and the seal below is handed what was resolved here.
    let under = match crate::envelope::resolved(policy, between.by_role, between.declared, PURPOSE_WORLD_KEY_WRAP)? {
        Ok(under) => under,
        Err(why) => return Ok(Sealing::Waits(why)),
    };
    if binding.commitment != key.commitment() {
        return Err(Refusal::new(words::WORLD_KEY_UNOPENED, "the binding names another key; nothing was sealed"));
    }
    let half = pad.apply(&key.0.0);
    let wraps = CapsuleContext { protects: Protects::Key(key.key_commitment()), ..between };
    crate::envelope::seal_resolved(under, &wraps, to, PURPOSE_WORLD_KEY_WRAP, &binding.bytes(), &half.0, false, rng)
}

impl Keystore {
    /// Opens a wrap of a world key made for this machine under `binding`, and rejoins the key with
    /// its `pad`. Refused with `secret.world_key_unopened` when the wrap is not for this machine or
    /// this binding, or the pad or the bytes give another key than the binding's commitment; with
    /// `secret.capsule_point_not_read` when the policy read for this open does not read the wrap's point.
    pub fn open_world_key(&self, policy: &PolicyRead, binding: &WorldKeyBinding, wrap: &Envelope, pad: &WorldKeyPad) -> Result<WorldKey, Refusal> {
        self.open_world_key_with(self.open_sealed_for_this_machine(policy, PURPOSE_WORLD_KEY_WRAP, &binding.bytes(), wrap), binding, pad)
    }

    /// [`Keystore::open_world_key`] of a wrap in EITHER form, by the key records its parts name
    /// ([`Keystore::open_sealed_to_key_records`]): what [`seal_world_key_to_records`] sealed under a list other than the
    /// pair opens here. Only `key_records` and `slot` are taken from `context`: the class is the door's ("between your
    /// machines"), as at the seal. A refusal of the record or the class keeps its own word; any other is
    /// `secret.world_key_unopened`.
    pub fn open_world_key_by_records(&self, policy: &PolicyRead, context: &OpenContext<'_>, binding: &WorldKeyBinding, wrap: &Envelope, pad: &WorldKeyPad) -> Result<WorldKey, Refusal> {
        let between = OpenContext { by_role: crate::CapsuleClass::BetweenYourMachines, declared: None, ..*context };
        self.open_world_key_with(self.open_sealed_to_key_records(policy, &between, PURPOSE_WORLD_KEY_WRAP, &binding.bytes(), wrap), binding, pad)
    }

    fn open_world_key_with(&self, opened: Result<Vec<u8>, Refusal>, binding: &WorldKeyBinding, pad: &WorldKeyPad) -> Result<WorldKey, Refusal> {
        let refused = |why: &str| Refusal::new(words::WORLD_KEY_UNOPENED, why.to_string());
        let named = [words::CAPSULE_POINT_NOT_READ, words::CAPSULE_CLASS_DIFFERS, words::KEY_RECORD_NOT_THE_RECIPIENTS, words::KEY_RECORD_OPENS_NOTHING];
        let unopened = |refusal: Refusal| if named.contains(&refusal.word) { refusal } else { refused("the wrap does not open for this binding on this machine") };
        let mut half = opened.map_err(unopened)?;
        let read: Option<[u8; 32]> = half.as_slice().try_into().ok();
        crate::envelope::wipe_vec(&mut half);
        let mut half = Secret32(read.ok_or_else(|| refused("the wrap's plain text is not one key"))?);
        let key = WorldKey(pad.apply(&half.0));
        crate::envelope::wipe(&mut half.0);
        if key.commitment() != binding.commitment {
            return Err(refused("the wrap and the pad give other key bytes than the binding names"));
        }
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> Id {
        Id::of(Purpose::new("test.world_key"), &[s.as_bytes()])
    }

    /// SC20: a world key opens only on the machine it was wrapped for, for its exact binding, and
    /// only with its pad; the plain text of a wrap never holds the key whole.
    #[test]
    fn a_world_key_opens_only_for_its_machine_its_binding_and_its_pad() {
        let (mut here, mut there) = (Keystore::in_memory(), Keystore::in_memory());
        let to_here = here.receiving_key().unwrap();
        let _ = there.receiving_key().unwrap();
        let (key, pad) = (WorldKey::fresh(), WorldKeyPad::fresh());
        let binding = WorldKeyBinding { vault: id("vault"), world: id("world"), generation: 1, owner: id("owner"), policy_revision: id("policy 1"), commitment: key.commitment() };
        let policy = PolicyRead::never_changed();
        let wrap = seal_world_key(&policy, &to_here, &binding, &key, &pad).unwrap().sealed().unwrap().into_parts().0;

        let opened = here.open_world_key(&policy, &binding, &wrap, &pad).unwrap();
        assert_eq!(opened.commitment(), key.commitment());
        assert!(!format!("{opened:?} {pad:?} {wrap:?}").contains(&core_base::hex::encode(&key.0.0)));
        let unopened = |r: Result<WorldKey, Refusal>| r.unwrap_err().word == words::WORLD_KEY_UNOPENED;
        assert!(unopened(there.open_world_key(&policy, &binding, &wrap, &pad)), "another machine");
        for other in [
            WorldKeyBinding { generation: 2, ..binding },
            WorldKeyBinding { owner: id("someone else"), ..binding },
            WorldKeyBinding { policy_revision: id("policy 2"), ..binding },
            WorldKeyBinding { world: id("another world"), ..binding },
        ] {
            assert!(unopened(here.open_world_key(&policy, &other, &wrap, &pad)), "{other:?}");
        }
        // The pad's row erased (a pad of other bytes in its place): the wrap is useless.
        assert!(unopened(here.open_world_key(&policy, &binding, &wrap, &WorldKeyPad::fresh())));
        // The wrap's plain text is the key XOR the pad, never the key.
        let half = here.open_sealed_for_this_machine(&policy, PURPOSE_WORLD_KEY_WRAP, &binding.bytes(), &wrap).unwrap();
        assert_ne!(half.as_slice(), &key.0.0[..]);
        // A binding that names another key seals nothing.
        assert!(seal_world_key(&policy, &to_here, &WorldKeyBinding { commitment: WorldKey::fresh().commitment(), ..binding }, &key, &pad).is_err());
    }

    /// The second reading of the mend, MED (`world_key.rs:116`): the policy is resolved FIRST, as at every seal to
    /// a public key. What this test OBSERVES is the order of the answers: under a policy that waits the answer is
    /// the wait, whatever key the binding names, and under one that does not it is the refusal of the other key.
    /// That nothing is hashed or split before the wait is not observable from outside; it is held by the code as
    /// read (one resolve, then the comparison, then the split: `seal_world_key_with`).
    #[test]
    fn a_world_keys_wrap_waits_for_the_policy_before_the_key_is_hashed_or_split() {
        let to = Keystore::in_memory().receiving_key().unwrap();
        let (key, pad) = (WorldKey::fresh(), WorldKeyPad::fresh());
        let of_another_key = WorldKeyBinding { vault: id("vault"), world: id("world"), generation: 1, owner: id("owner"), policy_revision: id("policy 1"), commitment: WorldKey::fresh().commitment() };
        let waits = PolicyRead { standing: crate::PolicyStanding::Pending, ..PolicyRead::never_changed() };
        assert_eq!(seal_world_key(&waits, &to, &of_another_key, &key, &pad), Ok(Sealing::Waits(crate::WaitsFor::Pending)));
        assert_eq!(seal_world_key(&PolicyRead::never_changed(), &to, &of_another_key, &key, &pad).unwrap_err().word, words::WORLD_KEY_UNOPENED);
    }
}
