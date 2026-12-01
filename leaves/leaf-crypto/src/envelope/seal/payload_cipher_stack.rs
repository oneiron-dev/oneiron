//! The payload cipher's stack wipe. Both payload ciphers keep copies of the payload
//! key in frames of their own (AES-256's key schedule starts with both raw halves of
//! the key), on a seal, an open and a refused open, where no holder of this crate
//! reaches. The cipher runs below an out-of-line boundary and the stack it ran on is
//! wiped on a guard. The probe is laid over the whole public calls.

use zeroize::Zeroizing;

use super::{
    OpenKey, OpenPolicy, PAYLOAD_CIPHER_STACK_WIPE, SealKey, SealParams, aead_key, aead_open,
    aead_seal, seal_with_aad, seal_with_aad_into,
};
use crate::TAG_LEN;
use crate::envelope::{Purpose, WrapType};
use crate::error::Error;
use crate::keys::{Argon2Cost, Kek};
use crate::stack_probe;
use crate::suite::SuiteId;

/// A generator of one fixed stream, so every seal of the test draws the same salt
/// and nonce and so derives the same payload key.
struct Counting(u8);

impl rand_core::TryRng for Counting {
    type Error = core::convert::Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut bytes = [0u8; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut bytes = [0u8; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        for byte in dst {
            self.0 = self.0.wrapping_mul(5).wrapping_add(17);
            *byte = self.0;
        }
        Ok(())
    }
}

impl rand_core::TryCryptoRng for Counting {}

/// The promise: a whole seal, a whole open and a refused open, each also in its
/// `_into` form, leave no copy of the payload key below their caller, with either
/// payload cipher, in the build this test is compiled in. The bare cipher (no wipe)
/// stays within the wipe's bytes and does leave a copy: the probe sees one when
/// there is one.
#[test]
fn a_whole_seal_and_a_whole_open_leave_no_payload_key_on_the_stack() {
    let kek = Kek::from_bytes_ref(&core::array::from_fn(|i| (i * 13 + 1) as u8));
    let plaintext = [0x5au8; 300];
    let span = PAYLOAD_CIPHER_STACK_WIPE + 192 * 1024;
    let (mut left, mut seen_bare) = (Vec::new(), false);
    let suites = [
        ("XChaCha20-Poly1305", SuiteId::XCHACHA20POLY1305_V1),
        ("AES-256-GCM", SuiteId::AES256GCM_V1),
    ];
    for (name, suite) in suites {
        let params = SealParams {
            suite,
            purpose: Purpose::EscrowRecipient,
            epoch: 2,
            key_id: b"key-1",
            recipient: b"escrow-e",
            vault_id: b"vault-1",
        };
        let policy = OpenPolicy {
            purpose: params.purpose,
            vault_id: params.vault_id,
            recipient: params.recipient,
            key_id: params.key_id,
            wraps: &[WrapType::SymmetricKek],
            aead_suites: &[suite],
            kem_suites: &[],
            min_epoch: 0,
            argon2_max: Argon2Cost {
                m_kib: 19 * 1024,
                t: 1,
                p: 1,
            },
        };
        let sealed = || {
            let key = SealKey::SymmetricKek(&kek);
            seal_with_aad(&params, key, &plaintext, &[], &mut Counting(0)).expect("seal")
        };
        let (envelope, mut tampered) = (sealed(), sealed());
        *tampered.ciphertext.last_mut().expect("a tag") ^= 1;
        let (header, aad) = (&envelope.header, &envelope.header_bytes);
        let mut payload_key = Zeroizing::new([0u8; 32]);
        aead_key(kek.expose(), header.kdf.salt(), aad, &mut payload_key).expect("key");

        let bare_seal = stack_probe::run(span, &mut || {
            drop(aead_seal(suite, &payload_key, &header.nonce, aad, &plaintext).expect("seal"));
        });
        let bare_open = stack_probe::run(span, &mut || {
            let sealed = &envelope.ciphertext;
            drop(aead_open(suite, &payload_key, &header.nonce, aad, sealed).expect("open"));
        });
        for (step, bare) in [("seal", &bare_seal), ("open", &bare_open)] {
            eprintln!(
                "payload cipher, {name}: the bare {step} reached {} bytes below its caller and left the key {:?} bytes down; the wipe covers {PAYLOAD_CIPHER_STACK_WIPE}",
                bare.depth(),
                bare.depth_of(&*payload_key)
            );
            assert!(bare.depth() <= PAYLOAD_CIPHER_STACK_WIPE, "{name} {step}");
            seen_bare |= bare.depth_of(&*payload_key).is_some();
        }

        let open_key = || OpenKey::SymmetricKek(&kek);
        let (mut opened, mut refused) = ([0u8; 300], [0u8; 300]);
        let mut steps: [(&str, Box<dyn FnMut() + '_>); 6] = [
            ("seal", Box::new(|| drop(sealed()))),
            (
                "seal into",
                Box::new(|| {
                    let (key, output) = (SealKey::SymmetricKek(&kek), vec![0u8; 300 + TAG_LEN]);
                    let rng = &mut Counting(0);
                    drop(
                        seal_with_aad_into(&params, key, &plaintext, &[], rng, output).expect("s"),
                    );
                }),
            ),
            (
                "open",
                Box::new(|| drop(envelope.open(open_key(), &policy).expect("open"))),
            ),
            (
                "open into",
                Box::new(|| {
                    let open = envelope.open_with_aad_into(open_key(), &policy, &[], &mut opened);
                    open.expect("open");
                }),
            ),
            (
                "refused open",
                Box::new(|| {
                    let open = tampered.open(open_key(), &policy);
                    assert!(open.is_err_and(|refusal| refusal == Error::OpenFailed));
                }),
            ),
            (
                "refused open into",
                Box::new(|| {
                    let open = tampered.open_with_aad_into(open_key(), &policy, &[], &mut refused);
                    assert_eq!(open, Err(Error::OpenFailed));
                }),
            ),
        ];
        for (step, run) in &mut steps {
            let after = stack_probe::run(span, &mut **run);
            eprintln!(
                "payload cipher, {name}: after a whole {step} the key lies {:?} bytes down",
                after.depth_of(&*payload_key)
            );
            if let Some(depth) = after.depth_of(&*payload_key) {
                left.push(format!("{name}, {step}: {depth} bytes down"));
            }
        }
    }
    assert!(seen_bare, "the probe must see what the bare cipher leaves");
    assert!(
        left.is_empty(),
        "the payload key is left on the stack: {left:?}"
    );
}
