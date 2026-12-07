//! A row of the vault sealed at the Owner's door to another machine's receiving key, and opened on that machine with
//! its own key (row policy-seal; MILESTONES.md piece 13: the policy stated, one seal and one open on a vault born now,
//! no rewrap). The seal and the open are Secret's (`core_secret::seal_row_for_machine`, `Keystore::open_sealed_row`,
//! row seal-core), each under the read of the crypto policy this machine holds at that moment. The Gate hands them to
//! its host because the receiving key a machine states is in the folded vault and the key that opens is in the
//! Gate's keystore alone. Nothing is written: the capsule and its registration are answered, and a later row that
//! keeps a capsule stores both in one batch.

use crate::Gate;
use crate::types::Times;
use core_base::register::Refusal;
use core_machine::MachineId;
use core_rows::store::{Row, RowKey, View};
use core_secret::{Envelope, Registration};

impl Gate {
    /// The row stored here under `key`, sealed to the receiving key `machine` states in the vault, under the crypto
    /// policy in force now: the capsule and its registration. Refused with Machine's word when the machine states no
    /// receiving key here, `memory.no_such_row` when no row is stored under `key`, and Secret's when the policy
    /// cannot be sealed under now. VA-4: a vault that is deleted, gone or erased seals nothing.
    pub fn seal_row_for(&self, machine: &MachineId, key: &RowKey, times: Times) -> Result<(Envelope, Registration), Refusal> {
        self.serves()?;
        let read = self.read_state(times);
        let to = self.folded.machine.receiving_key_or_refusal(machine)?;
        let row = read.snapshot.get(key).ok_or_else(|| Refusal::new(core_memory::words::NO_SUCH_ROW, format!("no row of the table {} under that key is stored on this machine", key.table.as_str())))?;
        Ok(core_secret::seal_row_for_machine(&read.crypto_policy(), to, key, &row)?.sealed()?.into_parts())
    }

    /// Whether the vault as this machine holds it has this machine's receiving key stated
    /// (`Gate::state_this_machines_keys`), so that a row can be sealed for it.
    pub fn states_its_receiving_key(&self) -> bool {
        self.folded.machine.receiving_key(&MachineId(self.machine)).is_some()
    }

    /// What [`Gate::seal_row_for`] sealed to this machine's receiving key for the row `key`, opened with this
    /// machine's key under the crypto policy it reads now: the row as it was sealed. Secret's refusals.
    /// VA-4: a vault that is deleted, gone or erased opens nothing.
    pub fn open_sealed_row(&self, key: &RowKey, sealed: &Envelope, times: Times) -> Result<Row, Refusal> {
        self.serves()?;
        self.keystore.open_sealed_row(&self.read_state(times).crypto_policy(), key, sealed)
    }
}
