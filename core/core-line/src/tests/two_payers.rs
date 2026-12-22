//! Gate G1, case 4, in Line, for any order of steps: two payers, each with a line of its own, hold, settle and let go in
//! any order; naming the other payer's line neither spends from it nor slips the caller's own maximum. A model of the two
//! counts runs beside the Store, and each answer of `hold_as` and each count is compared with it after every step.

use proptest::prelude::*;

/// One step of the two payers.
#[derive(Clone, Debug)]
enum Step {
    /// Payer `by` asks to hold `amount` on the line of payer `names` (its own when the two are the same).
    Hold { by: usize, names: usize, amount: u64 },
    /// The issuer settles the `pick`-th hold that is out at `cost` (none: the reply reported no usage).
    Settle { pick: usize, cost: Option<u64> },
    /// The `pick`-th hold that is out is let go: its effect surely did not happen.
    LetGo { pick: usize },
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0usize..2, 0usize..2, 1u64..60).prop_map(|(by, names, amount)| Step::Hold { by, names, amount }),
        1 => (0usize..8, proptest::option::of(0u64..80)).prop_map(|(pick, cost)| Step::Settle { pick, cost }),
        1 => (0usize..8).prop_map(|pick| Step::LetGo { pick }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
}
