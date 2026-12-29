use core_rows::store::View as _;

pub(super) fn classify_with_gate(
    gate: &crate::Gate,
    snap: &core_store::Snapshot,
    bytes: &[u8],
) -> core_pack_api::BlobTaint {
    let allowed = core_secret::scan::allowed_pattern_in_force(
        crate::tables::value_at_vault(
            snap,
            &gate.tables.keys,
            &core_secret::scan::KEY_SCAN_ALLOWS_PATTERN,
        )
        .as_ref(),
    );
    let custody: Vec<core_secret::CustodyRecord> = snap
        .scan(&core_secret::custody::TABLE_CUSTODY, b"")
        .into_iter()
        .filter_map(|(_, row)| crate::core_body::part_b::secret::custody_record_of(&row))
        .collect();
    match gate
        .keystore
        .classify_blob_taint(bytes, &custody, allowed.as_ref())
    {
        core_secret::BlobTaint::Clean => core_pack_api::BlobTaint::Clean,
        core_secret::BlobTaint::TaintedLive => core_pack_api::BlobTaint::TaintedLive,
        core_secret::BlobTaint::TaintedStale => core_pack_api::BlobTaint::TaintedStale,
    }
}

macro_rules! slot_first_secret_pattern {
    () => {
        // Need MR-SAID-DROP: Secret's scan as the Gate runs it on a put (`first_secret_pattern_of_put`), with the pattern
        // the vault's Setting allows; the Gate scans the act's puts again at its end.
        fn first_secret_pattern(&self, content: &[u8]) -> Result<Option<Name>, Refusal> {
            if let Some(refusal) = self.stopped.borrow().clone() {
                return Err(refusal);
            }
            let gate = self.gate.try_borrow().map_err(|_| {
                Refusal::new(
                    super::words::NESTED_TOO_DEEP,
                    "the Gate is already lent to a call of this body",
                )
            })?;
            let allowed = core_secret::scan::allowed_pattern_in_force(
                crate::tables::value_at_vault(
                    &gate.store.snapshot(),
                    &gate.tables.keys,
                    &core_secret::scan::KEY_SCAN_ALLOWS_PATTERN,
                )
                .as_ref(),
            );
            Ok(core_secret::scan::first_pattern_in_stored(
                content,
                allowed.as_ref(),
            ))
        }
    };
}
pub(super) use slot_first_secret_pattern;

macro_rules! slot_bytes_taint {
    () => {
        fn bytes_taint(&self, content: &[u8]) -> Result<core_pack_api::BlobTaint, Refusal> {
            if let Some(refusal) = self.stopped.borrow().clone() {
                return Err(refusal);
            }
            let gate = self.gate.try_borrow().map_err(|_| {
                Refusal::new(
                    super::words::NESTED_TOO_DEEP,
                    "the Gate is already lent to a call of this body",
                )
            })?;
            let snap = gate.store.snapshot();
            Ok(calls_scan::classify_with_gate(&gate, &snap, content))
        }
    };
}
pub(super) use slot_bytes_taint;

macro_rules! slot_blob_taint {
    () => {
        // Classifies the entire stored blob bound to `(row, hash)` inside the Gate using the same
        // visibility and binding checks as `read_blob`, without mutating `self.read_bytes`.
        fn blob_taint(
            &self,
            _view: &dyn View,
            row: &RowKey,
            hash: &BlobHash,
        ) -> Result<core_pack_api::BlobTaint, Refusal> {
            if let Some(refusal) = self.stopped.borrow().clone() {
                return Err(refusal);
            }
            let none = || {
                Refusal::new(
                    super::words::NO_SUCH_LARGE_BYTES,
                    format!(
                        "no row of {} that this act may read uses those large bytes",
                        row.table
                    ),
                )
            };
            if !(self.header.gives)(row) {
                return Err(none());
            }
            let gate = self.gate.try_borrow().map_err(|_| {
                Refusal::new(
                    super::words::NESTED_TOO_DEEP,
                    "the Gate is already lent to a call of this body",
                )
            })?;
            let snap = gate.store.snapshot();
            if !snap.blobs_of_row(row).contains(hash) {
                return Err(none());
            }
            let bytes = gate.store.blob_at(&snap, hash)?.ok_or_else(none)?;
            Ok(calls_scan::classify_with_gate(&gate, &snap, &bytes))
        }
    };
}
pub(super) use slot_blob_taint;
