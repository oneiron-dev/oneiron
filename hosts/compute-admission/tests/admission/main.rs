//! The issuer's side through a real Gate, in ONE test binary.

mod bench;
#[path = "../../../../packs/pack-provider-standin/tests/gate/calling_pack.rs"]
#[allow(dead_code)]
mod calling_pack;
mod cash;
mod credit;
mod ends;
mod far;
mod lines;
mod metered;
#[path = "../../../../packs/pack-compute-scheduler/tests/compute/pay.rs"]
#[allow(dead_code)]
mod pay;
mod payer;
#[path = "../../../../packs/pack-compute-scheduler/tests/compute/far.rs"]
#[allow(dead_code)]
mod standin;
mod surface;
