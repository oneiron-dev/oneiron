//! A row sealed to one machine's key, and opened with that key (MILESTONES.md piece 13, the core half: the policy
//! stated, one seal and one open on a vault born now, no rewrap).
//!
//! The whole stored row (its kind, place, stamp and body, in its stored form, `Row::to_stored`) is sealed for the
//! machine that holds a receiving key, under the read of the vault's crypto policy made for this seal: the ONE seal to
//! a public key ([`crate::seal_for_machine`]), under [`PURPOSE_SEALED_ROW`] and bound to the row's key. So the capsule
//! opens only on the machine whose receiving key it was sealed to, only as the row it was sealed for, and its bytes
//! alone give nothing of the row. The caller stores the capsule's registration with it, as every seal's.

use crate::envelope::{Envelope, ReceivingKey, Sealing, seal_for_machine};
use crate::{Keystore, PolicyRead, words};
use core_base::fingerprint::Purpose;
use core_base::register::Refusal;
use core_rows::store::{Row, RowKey};

/// The purpose a row is sealed under for one machine. The binding is the row's key in its stored form.
pub const PURPOSE_SEALED_ROW: Purpose = Purpose::new("secret.sealed_row");

/// What a sealed row is bound to: its key, in the stored form.
fn binding(key: &RowKey) -> Vec<u8> {
    core_rows::form::encode(key).expect("a row's key is plain data: a name and bytes")
}

/// Seals the stored row `row`, whose key is `key`, for the machine that holds `to`'s private half, under the policy
/// read `policy`: the capsule with its registration, or the wait for the policy ([`Sealing`]) where nothing is sealed.
pub fn seal_row_for_machine(policy: &PolicyRead, to: &ReceivingKey, key: &RowKey, row: &Row) -> Result<Sealing, Refusal> {
    seal_for_machine(policy, to, PURPOSE_SEALED_ROW, &binding(key), &row.to_stored())
}

impl Keystore {
    /// Opens what [`seal_row_for_machine`] sealed to this machine's receiving key for the row whose key is `key`: the
    /// row as it was sealed. Refused `secret.not_sealed_for_this_machine` when the capsule was sealed to another
    /// machine's key or for another row, or was changed; `secret.capsule_point_not_read` when the policy handed does
    /// not read its point ([`Keystore::open_sealed_for_this_machine`]); `secret.row_unreadable` when what opens is
    /// not a row in its stored form.
    pub fn open_sealed_row(&self, policy: &PolicyRead, key: &RowKey, sealed: &Envelope) -> Result<Row, Refusal> {
        let stored = zeroize::Zeroizing::new(self.open_sealed_for_this_machine(policy, PURPOSE_SEALED_ROW, &binding(key), sealed)?);
        Row::from_stored(&stored).map_err(|why| Refusal::new(words::ROW_UNREADABLE, format!("the sealed row opened, and its bytes are no stored row: {why}")))
    }
}
