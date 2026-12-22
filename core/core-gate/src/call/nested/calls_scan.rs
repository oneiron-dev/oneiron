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
