//! The scan of the stored LARGE BYTES (need MQ-N5), as `Vault::tables_holding` scans rows: what proves that an
//! erase takes a row's large bytes.

use crate::{Vault, holds};
use std::collections::BTreeSet;

impl Vault {
    /// The large bytes of the closed vault that hold `value`, each named by the tables of the rows that use them and
    /// its hash: empty is "no large bytes hold it". Each file in use is opened by the Store with the machine's
    /// keystore and searched. A file in the folder of large bytes that NO row uses is named as well, whatever it
    /// holds: the Store opens no such file, and an erase that took its last use should have taken it. The folder is
    /// listed before the Store opens, since the Store's open removes such files. The vault stays closed until
    /// [`Vault::reopen`]. It does NOT search the rows (that is [`Vault::tables_holding`]), nor another machine.
    pub fn large_bytes_holding(&mut self, value: &[u8]) -> Vec<String> {
        self.close();
        let on_disk: BTreeSet<String> = match std::fs::read_dir(self.machine.data().join("blobs")) {
            Ok(files) => files.map(|file| file.expect("a file of large bytes").file_name().to_string_lossy().into_owned()).collect(),
            Err(_) => BTreeSet::new(),
        };
        let store = self.machine.closed_store();
        let snapshot = store.snapshot();
        let mut found = Vec::new();
        let mut in_use = BTreeSet::new();
        for (hash, _) in store.blobs_in_use() {
            in_use.insert(hash.to_hex());
            let bytes = store.blob(&hash).expect("the Store reads its large bytes").unwrap_or_default();
            if holds(&bytes, value) {
                let tables: BTreeSet<String> = snapshot.raw_rows().filter(|(key, _)| snapshot.blobs_of_row(key).contains(&hash)).map(|(key, _)| key.table.to_string()).collect();
                found.push(format!("{} ({})", tables.into_iter().collect::<Vec<_>>().join(", "), hash.to_hex()));
            }
        }
        found.extend(on_disk.difference(&in_use).map(|name| format!("no row ({name})")));
        found
    }
}
