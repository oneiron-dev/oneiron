//! What every pack owes beside its gate: an erase reaches everything with the body switched off (sentence 8 of the
//! gate is proved here in that way). Installed and used with no step by hand, the close and reopen, and the second
//! reader are in `gate`.


fn holding(vault: &mut proofs_host::Vault, words: &[u8]) -> Vec<String> {
    let mut tables = vault.tables_holding(words);
    vault.reopen();
    tables.sort();
    tables.dedup();
    tables
}
