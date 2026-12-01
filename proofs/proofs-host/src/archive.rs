//! The whole vault taken out in Replica's open form and brought into a new machine's empty copy: the Owner's
//! `replica.export`, and the bring-in of that archive (design step 3, 1.13 "A copy brought back"), proved by the
//! Owner's key.

use crate::{Build, Machine, NO_STARTED_PROCESS_RUNS, Vault};
use core_gate::core_body::part_b::replica::EXPORT;
use core_gate::open::{OpenArgs, Start, StoreAt};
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

    /// A NEW machine (folders of its own, the same clock and build) whose empty copy takes in `archive` by the
    /// Gate's bring-in, proved by the Owner's key that this machine keeps over the new copy's challenge, then opened
    /// by the base host: "restored, not joined". What comes back: every row the archive holds, a pack's rows among
    /// them, with the stamp each had here. What does NOT: a secret or an attached file (the bring-in refuses an
    /// archive that carries one), anything written here after the archive, a join with this machine, and the
    /// Owner's calls on the restored copy (its keystore keeps no key of his: read it by the scan,
    /// [`Vault::stored_rows`], [`Vault::rows_of`]). This vault is closed while its keystore signs, and opened again.
    pub fn restore_on_a_new_machine(&mut self, archive: BTreeMap<String, Vec<u8>>) -> Vault {
        let times = self.machine.clock.now();
        let call = CallId::of(&[b"proofs host restore", &[self.number], &times.authority.0.to_le_bytes()]);
        let Some(Presented::Key { key: owner_key, .. }) = self.host().gate().present_signing_key(call, times) else { panic!("this machine keeps the Owner's key") };
        let machine = Machine::beside(&self.machine);
        {
            let _no_started_process_runs = NO_STARTED_PROCESS_RUNS.read().unwrap_or_else(PoisonError::into_inner);
            // TRIAL[fo-c-proofs-1]: the base host has no door for the bring-in (`Gate::bring_in_archive` takes the Gate itself, and `Host::gate` lends it to read): the empty copy is opened by the Gate's own `open` as `Host::open` opens it, and closed before the host opens it (NEED-NOW of fo-c-proofs-1).
            let Build { compiled, bodies, .. } = self.build.clone();
            let keystore = Keystore::open(&machine.keys()).expect("the new machine's keystore");
            let mut empty = OpenArgs::new(StoreAt::Folder(machine.data()), keystore, times).compiled(compiled).bodies(bodies).start(Start::Joining).open().unwrap_or_else(|refusal| panic!("the empty copy opens: {refusal}"));
            let challenge = empty.challenge_for(call, times);
            self.close();
            let keystore = Keystore::open(&self.machine.keys()).expect("this machine's keystore opens again");
            let signature = keystore.sign(&KeyHandle(owner_key.id()), core_people::proof::PURPOSE_CALLER_PROOF, &challenge.message()).expect("the Owner's key is in this machine's keystore");
            drop(keystore);
            empty.bring_in_archive(archive, call, &Presented::Key { key: owner_key, signature }, times).unwrap_or_else(|refusal| panic!("the Owner's archive comes in: {refusal}"));
        }
        self.reopen();
        Vault::on(machine, self.build.clone(), true, SharedPath::new(NoPath), self.device.clone(), self.number + 2)
    }
}
