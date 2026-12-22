//! The guards before a secret leaves are Secret's Settings (the owner's ruling of 1 Dec 2026):
//! each refusal names the Setting that would let it through, and the value in force the Gate
//! hands in decides. No ask and no wait is added.

use super::*;
use crate::custody::{CarriedCustody, CustodySection};
use core_base::register::Refusal;

#[derive(Default)]
struct Written(u32);

impl CustodySection for Written {
    fn take_kept_value(&mut self, _: Handle, _: &CarriedCustody, _: Option<&[u8]>) -> Result<(), Refusal> {
        self.0 += 1;
        Ok(())
    }
}
