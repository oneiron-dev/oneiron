//! The switch's piece 11 in Vault: an act signed in the format its use's rule writes, and the verdict of its
//! signature against the signer's pinned keys.

use crate::*;
use core_secret::DualSuite;

fn body(ks: &Keystore, h: &KeyHandle) -> ActBody {
    ActBody { vault: None, kind: Name::new("vault.test_kind"), payload: vec![1, 2, 3], signer: ks.public(h).unwrap(), seq: 1, parents: vec![], at: Moment(3), actor: None }
}
