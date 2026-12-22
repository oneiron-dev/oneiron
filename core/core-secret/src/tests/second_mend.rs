//! The second mend of Secret (the second reading of the mend after the renewal piece): the lines on the deposit and
//! on a wrapping key's handle, each with the test that shows it.

use super::*;
use crate::custody::{deposit_from};

const FIRST: &str = "stand-in-value-0001";

/// MED (`deposit.rs:129`): a deposit whose keystore file cannot be sealed gives no handle, so nothing of it may
/// stay staged for a later save: the wrapping key, the pending deposit and the entry of the index of known values
/// are rolled back. Shown with a draw that ends at every point of the deposit, the file's seal among them.
#[test]
fn a_deposit_whose_file_seal_cannot_be_made_leaves_nothing_staged_for_a_later_save() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    ks.save().unwrap();
    let mut refused_after_the_key = 0;
    for gives in (0usize..4096).step_by(8) {
        let mut left = gives;
        let mut ends = |bytes: &mut [u8]| {
            left = left.checked_sub(bytes.len()).ok_or(leaf_crypto::Error::Rng)?;
            Ok(bytes.fill(gives as u8 | 1))
        };
        if deposit_from(&mut ks, SecretValue::from_text(FIRST), None, &mut ends).is_ok() {
            assert!(refused_after_the_key > 0, "the draw ended at least once after the wrapping key was made");
            assert_eq!((ks.pending_deposits().len(), ks.is_saved()), (1, true));
            return;
        }
        refused_after_the_key += usize::from(gives >= 64);
        assert_eq!((ks.pending_deposits().len(), ks.is_saved()), (0, true), "the draw gave {gives} bytes");
        assert_eq!(ks.mask_known_values(FIRST), FIRST, "the draw gave {gives} bytes");
    }
    panic!("no draw was long enough for a deposit");
}
