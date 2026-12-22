//! The four claim verbs in a vault, on a person's entity of Memory (gate sentences 7 and 8). The core's contact
//! (G87) is not built, so the person is an entity of the smallest kind a test can declare, put by the Owner with
//! Memory's own verb.

use crate::vault::{Compliance, home};
use core_pack_api::base::register::{Name};
use core_pack_api::rows::memory::{ClaimId};
use core_pack_api::{CompiledBody};
use pack_compliance::forms::{Claimed};
use proofs_host::{decode, done};
use serde::Serialize;

fn claimed<T: Serialize>(c: &mut Compliance, verb: Name, args: &T) -> ClaimId {
    decode::<Claimed>(&done(c.call(None, verb.clone(), args, home()), &verb).0).claim
}
