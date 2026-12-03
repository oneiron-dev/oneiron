//! The tests of core-gate's `commit` that lean on G1 or the walk, under the module path they had there.

pub(crate) use core_gate::commit::*;
#[allow(unused_imports)]
use crate::fold::{FoldOutcome, FoldStep};
#[allow(unused_imports)]
use crate::life::{ActMove, ActState, GATE_LIFE};
#[allow(unused_imports)]
use crate::types::{CommitDone, CommitPlan, Origin, ReadState, Receipt, ReceiptEnd, Times};
#[allow(unused_imports)]
use crate::Gate;
#[allow(unused_imports)]
use core_base::fingerprint::Id;
#[allow(unused_imports)]
use core_base::register::{Name, Refusal, Register};
#[allow(unused_imports)]
use core_rows::store::{BlobHash, Change, Committed, Expectation, Expected, KindDecl, Op, Stamp, View};
#[allow(unused_imports)]
use core_store::{Compacted, ProofOfCommit};
#[allow(unused_imports)]
use core_vault::SignedAct;

#[cfg(test)]
mod place_tests;
