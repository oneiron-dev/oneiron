//! The cipher has its own out-of-line stack wipe. Probe both bare ciphers,
//! then the six public paths that return normally or refuse a payload.

use zeroize::Zeroizing;

use super::tests::symmetric;
use super::{
    OpenKey, PAYLOAD_CIPHER_STACK_WIPE, SealKey, aead_key, aead_open, aead_seal, seal_with_aad,
    seal_with_aad_into,
};
use crate::{Error, SuiteId, TAG_LEN, replay::TestRng, stack_probe};

// Reuse the same salt and nonce across probes of one payload key.
fn rng() -> impl rand_core::TryCryptoRng {
    let mut state = 0u8;
    TestRng(move |dst: &mut [u8]| {
        for byte in dst {
            state = state.wrapping_mul(5).wrapping_add(17);
            *byte = state;
        }
        Ok(())
    })
}

#[test]
fn a_whole_seal_and_a_whole_open_leave_no_payload_key_on_the_stack() {
    let plaintext = [0x5au8; 300];
    let span = PAYLOAD_CIPHER_STACK_WIPE + 192 * 1024;
    for suite in [SuiteId::XCHACHA20POLY1305_V1, SuiteId::AES256GCM_V1] {
        let (kek, params, policy) = symmetric(&suite);
        let to = || SealKey::SymmetricKek(&kek);
        let with = || OpenKey::SymmetricKek(&kek);
        let sealed = || seal_with_aad(&params, to(), &plaintext, &[], &mut rng()).expect("seal");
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
        assert!(
            bare_seal.depth() <= PAYLOAD_CIPHER_STACK_WIPE,
            "{suite:?} seal"
        );
        assert!(
            bare_open.depth() <= PAYLOAD_CIPHER_STACK_WIPE,
            "{suite:?} open"
        );

        let check = |step, run: &mut dyn FnMut()| {
            let after = stack_probe::run(span, run);
            assert!(
                after.depth() >= PAYLOAD_CIPHER_STACK_WIPE,
                "{suite:?} {step}"
            );
            assert_eq!(
                after.depth_of(&*payload_key),
                None,
                "{suite:?} {step} left a payload key"
            );
        };
        check("seal", &mut || drop(sealed()));
        check("seal into", &mut || {
            let output = vec![0; plaintext.len() + TAG_LEN];
            seal_with_aad_into(&params, to(), &plaintext, &[], &mut rng(), output).expect("seal");
        });
        check("open", &mut || {
            drop(envelope.open(with(), &policy).expect("open"))
        });
        let mut output = [0; 300];
        check("open into", &mut || {
            envelope
                .open_with_aad_into(with(), &policy, &[], &mut output)
                .expect("open");
        });
        assert_eq!(output, plaintext);
        check("refused open", &mut || {
            assert_eq!(
                tampered.open(with(), &policy).err(),
                Some(Error::OpenFailed)
            );
        });
        check("refused open into", &mut || {
            let open = tampered.open_with_aad_into(with(), &policy, &[], &mut output);
            assert_eq!(open, Err(Error::OpenFailed));
        });
        assert_eq!(output, [0; 300], "refused open wipes existing plaintext");
    }
}
