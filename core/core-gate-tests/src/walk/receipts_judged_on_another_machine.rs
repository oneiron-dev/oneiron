//! A receipt read on ANOTHER machine is judged by trusted pins (the owner's ruling ENC-SWITCH-SIGNATURES; the
//! outside reading of the signatures' second run, its first line): the signature travels with the receipt's head,
//! and the reader takes the signer's keys from its own fold, never from the signature row.

use crate::commit::{ReceiptJudged, every_receipt, receipt_verdict};
use crate::Gate;
use core_machine::MachineId;

/// What `reader` learns of the receipts that `signer` made and signed.
fn judged(reader: &Gate, signer: MachineId) -> Vec<ReceiptJudged> {
    let view = reader.store.snapshot();
    let signed = every_receipt(&view).into_iter().filter(|receipt| receipt.machine == signer.0).map(|receipt| receipt_verdict(&view, &reader.folded, &receipt));
    signed.filter(|judged| *judged != ReceiptJudged::NotSigned).collect()
}
