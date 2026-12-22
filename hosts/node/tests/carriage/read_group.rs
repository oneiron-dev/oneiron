//! A turn that carries units out writes the commits of the plain reads that wait first (row
//! read-receipts-reach-disk-as-one-group): nothing leaves the machine after a commit a crash could take back. The
//! first machine's folder, copied right after one turn handed the second machine units, opens with every receipt a
//! read was answered with.

use super::{Two, turns};
use crate::read_group_stop::{NO_AGE_IN_A_TEST, copy_folder, receipts_missing_from};
use core_gate::types::ReceiptId;
use host_node::{Carriage, Opening};
use proofs_host::owner_call;
