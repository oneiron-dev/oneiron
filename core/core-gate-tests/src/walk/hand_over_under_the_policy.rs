//! Card T26's hand-over of the home through `call`, under the encryption policy (the switch's design, version 2,
//! parts 8 and 9; the second reading of the switch's join, MED 5): a REAL act of a vault reaches the seal to a
//! public key, the park and the inventory. Two machines of one vault, set up through the Gate's entries alone.

use super::bench::*;
use crate::core_body::part_a::setting::SlotValue;
use crate::core_body::part_b::replica::HandOverOnCompareArgs;
use crate::{CallAnswer, Gate};
use core_machine::{MachineId};
use core_secret::AlgorithmId;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::SettingPlace;

const X25519: AlgorithmId = AlgorithmId(0x0301);
/// The class "between your machines" in a policy's `classes`.
const BETWEEN: usize = 1;

pub(super) fn owner_states(a: &mut Gate, name: &str, policy: &Policy, t: u64) {
    let me = owner(a);
    let set = SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: policy.to_value() };
    done(call(a, me, name, "setting.set", &set, vault_place(), at(t)));
}

/// The compare of card T26 through the Gate's entries: the home's point, the copy's signature, the home's.
pub(super) fn compared(a: &Gate, b: &Gate, m: MachineId, t: u64) -> HandOverOnCompareArgs {
    let point = a.home_point(at(t));
    let by_copy = b.compare_with_home(&point).unwrap_or_else(|r| panic!("the copy lacks no row of the home's point: {r}"));
    let compare = a.countersign_compare(&point, &by_copy).unwrap_or_else(|r| panic!("the home signs the compare too: {r}"));
    HandOverOnCompareArgs { to: m, compare }
}

pub(super) fn hand_over(a: &mut Gate, name: &str, args: &HandOverOnCompareArgs, t: u64) -> CallAnswer {
    let me = owner(a);
    call(a, me, name, "replica.hand_over_home", args, vault_place(), at(t))
}
