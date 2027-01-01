//! The whole vault taken out in Replica's open form and brought into a new machine's empty copy: the Owner's
//! `replica.export`, and the bring-in of that archive (design step 3, 1.13 "A copy brought back"), proved by the
//! Owner's key.

use crate::Vault;
use core_gate::core_body::part_b::replica::{EXPORT, EXPORT_WITH_SECRETS};
use core_gate::types::{CallId, Clock};
use core_people::Presented;
use core_secret::KeyHandle;
use host_node::outside::{NoPath, SharedPath};
use std::collections::BTreeMap;

impl Vault {
    /// The Owner's archive of the whole vault with the core's own verb (`replica.export`, which asks nobody): its
    /// files as the verb hands them (`manifest.json`, `kinds/<kind>.jsonl`, the log, the catalogue). A secret the
    /// vault keeps is not opened: the manifest's `missing` names it.
    pub fn archive(&mut self) -> BTreeMap<String, Vec<u8>> {
        self.owner(EXPORT, &(), core_vault::log::log_place())
    }

    /// The Owner's archive with his kept values (`replica.export_with_secrets`): the files of [`Vault::archive`], and
    /// beside them Secret's sealed bundle (`secrets.sealed`) and the key that opens it (`secrets.key`).
    pub fn archive_with_kept_values(&mut self) -> BTreeMap<String, Vec<u8>> {
        self.owner(EXPORT_WITH_SECRETS, &(), core_vault::log::log_place())
    }

    /// `text` as this machine's keystore masks it (`Keystore::mask_known_values`): a kept value the keystore knows
    /// is replaced by its handle. What proves that a restored copy keeps a value again. The vault is closed while its
    /// keystore is read, and opened again.
    pub fn masked_by_the_keystore(&mut self, text: &str) -> String {
        self.with_closed_keys(|_, keys| keys.mask_known_values(text))
    }

    /// Restore a fresh, unjoined copy with the same build and clock. It keeps stamps, attachments
    /// and any exported secrets, but no Owner key. Inspect it with [`Vault::stored_rows`].
    pub fn restore_on_a_new_machine(&mut self, archive: BTreeMap<String, Vec<u8>>) -> Vault {
        let times = self.machine.clock.now();
        let call = CallId::of(&[
            b"proofs host restore",
            &[self.number],
            &times.authority.0.to_le_bytes(),
        ]);
        let Some(Presented::Key { key: owner_key, .. }) =
            self.host().gate().present_signing_key(call, times)
        else {
            panic!("this machine keeps the Owner's key")
        };
        let mut restored = self.joining_copy(SharedPath::new(NoPath), self.number + 2);
        let challenge = restored.host().challenge(call);
        // TRIAL[fo-c-proofs-1]: the host cannot sign ANOTHER copy's challenge. Only that proof
        // is made here. The archive itself goes through Host::bring_in_archive.
        let signature = self.with_closed_keys(|_, keys| {
            keys.sign(
                &KeyHandle(owner_key.id()),
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge.message(),
            )
            .expect("the Owner's key is in this machine's keystore")
        });
        restored
            .host()
            .bring_in_archive(
                archive,
                call,
                &Presented::Key {
                    key: owner_key,
                    signature,
                },
            )
            .unwrap_or_else(|refusal| panic!("the Owner's archive comes in: {refusal}"));
        restored.reopen();
        restored
    }
}
