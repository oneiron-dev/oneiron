//! A plain read's commit waits for the disk (row read-receipts-reach-disk-as-one-group): on the journal, the receipts
//! of plain reads reach the disk in the one sync of the next record that must be durable, and a read that is recorded
//! (`VerbDecl::logged_in`) syncs before its answer. The bench of `bench`, on a journal in a folder whose syncs are
//! counted.

use super::*;
use core_store::StoreFiles;

const LEDGER: Name = Name::new("ledger");
const LOOK: Name = Name::new("ledger.look");
const READ_LOG: Name = Name::new("ledger.read_log");
const FORM: Name = Name::new("ledger.form");

/// A pack with one read that is recorded.
fn ledger() -> Declaration {
    let mut d = Declaration::new(LEDGER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(READ_LOG, READ_LOG, Shape::Table)];
    d.verbs = vec![VerbDecl::read(LOOK, FORM, FORM).logged_in(READ_LOG)];
    d
}
