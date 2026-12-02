//! The whole vault taken out in Replica's open form and brought into a new machine's empty copy: the Owner's
//! `replica.export`, and the bring-in of that archive (design step 3, 1.13 "A copy brought back"), proved by the
//! Owner's key.

use crate::{Machine, NO_STARTED_PROCESS_RUNS, Vault};
use core_gate::core_body::part_b::replica::EXPORT;
use core_gate::types::{CallId, Clock};
use core_people::Presented;
use core_secret::{KeyHandle, Keystore};
use host_node::outside::{NoPath, SharedPath};
use std::collections::BTreeMap;
use std::sync::PoisonError;

impl Vault {
    /// The Owner's archive of the whole vault with the core's own verb (`replica.export`, which asks nobody): its
    /// files as the verb hands them (`manifest.json`, `kinds/<kind>.jsonl`, the log, the catalogue). A secret the
    /// vault keeps is not opened: the manifest's `missing` names it.
    pub fn archive(&mut self) -> BTreeMap<String, Vec<u8>> {
        self.owner(EXPORT, &(), core_vault::log::log_place())
    }

    /// A NEW machine (folders of its own, the same clock and build) whose empty copy, opened by the base host, takes
    /// in `archive` by the host's door of the bring-in (`Host::bring_in_archive`), proved by the Owner's key that
    /// this machine keeps over the new copy's challenge: "restored, not joined". What comes back: every row the archive holds, a pack's rows among
    /// them, with the stamp each had here. What does NOT: a secret or an attached file (the bring-in refuses an
    /// archive that carries one), anything written here after the archive, a join with this machine, and the
    /// Owner's calls on the restored copy (its keystore keeps no key of his: read it by the scan,
    /// [`Vault::stored_rows`], [`Vault::rows_of`]). This vault is closed while its keystore signs, and opened again.
    pub fn restore_on_a_new_machine(&mut self, archive: BTreeMap<String, Vec<u8>>) -> Vault {
        let times = self.machine.clock.now();
        let call = CallId::of(&[b"proofs host restore", &[self.number], &times.authority.0.to_le_bytes()]);
        let Some(Presented::Key { key: owner_key, .. }) = self.host().gate().present_signing_key(call, times) else { panic!("this machine keeps the Owner's key") };
        // The new machine's empty copy, opened by the base host to join later, and its challenge for the call.
        let mut restored = Vault::on(Machine::beside(&self.machine), self.build.clone(), true, SharedPath::new(NoPath), self.device.clone(), self.number + 2);
        let challenge = restored.host().challenge(call);
        // TRIAL[fo-c-proofs-1]: the bring-in itself goes through the host's door (`Host::bring_in_archive`). What still signs by hand is the proof: no door of the Owner's machine signs ANOTHER copy's challenge (`Gate::present_signing_key` and `Host::call_with_this_machines_key` sign this machine's own), so this vault is closed and its keystore signs the new copy's challenge with the Owner's key.
        self.close();
        let signature = {
            let _no_started_process_runs = NO_STARTED_PROCESS_RUNS.read().unwrap_or_else(PoisonError::into_inner);
            let keystore = Keystore::open(&self.machine.keys()).expect("this machine's keystore opens again");
            keystore.sign(&KeyHandle(owner_key.id()), core_people::proof::PURPOSE_CALLER_PROOF, &challenge.message()).expect("the Owner's key is in this machine's keystore")
        };
        self.reopen();
        restored.host().bring_in_archive(archive, call, &Presented::Key { key: owner_key, signature }).unwrap_or_else(|refusal| panic!("the Owner's archive comes in: {refusal}"));
        // Opened again by the base host, as a machine opens the vault it was handed.
        restored.reopen();
        restored
    }
}
