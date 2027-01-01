//! The issuer's side through a real Gate, in ONE test binary.

#[path = "../../../../packs/pack-provider-standin/tests/gate/calling_pack.rs"]
#[allow(dead_code)]
mod calling_pack;
mod far;
mod metered;
mod payer;
mod surface;
