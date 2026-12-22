//! GR24, GR22: after a refold the store holds exactly the fold's Grant rows. A give that was
//! projected and that a newly arrived take-back now reaches leaves no standing row behind: the
//! refold holds it ended (lead's word b11-3-2), and a row the refolded part does not hold at all
//! is among the deletes.

use super::*;
use crate::role_table::powers;
use core_rows::store::{RowKey, Want};
