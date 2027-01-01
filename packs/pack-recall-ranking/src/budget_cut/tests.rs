use crate::budget_cut::*;
use proptest::prelude::*;

proptest! {
    #[test]
    fn priority_selects_winners_without_reordering_the_reply(
        critical in prop::collection::vec(any::<bool>(), 0..64), limit in 0usize..80
    ) {
        let mut rows = (0..critical.len()).collect::<Vec<_>>();
        let mut slots = 0..limit;
        let mut priority = rows.clone();
        priority.sort_by_key(|&row| !critical[row]);
        let omitted: Vec<_> = priority.iter().skip(limit).copied().filter(|&i| critical[i]).collect();
        priority.truncate(limit);
        priority.sort_unstable();
        let cut = select_critical_first(&mut rows, |&i| critical[i], |_| slots.next().is_some());
        prop_assert_eq!(rows, priority);
        prop_assert_eq!(cut, omitted);
    }

    #[test]
    fn dyadic_shares_admit_the_largest_integer_allowance(
        base in 0usize..=1024, offered in 0usize..=1024, quota in 0usize..=256
    ) {
        // These fractions and products are exact in f32 throughout this range.
        let share = quota as f32 / 256.;
        let allowed = (base * quota).checked_div(256 - quota).unwrap_or(offered);
        prop_assert_eq!(non_base_claim_cap(base, offered, share), offered.min(allowed));
        prop_assert_eq!(non_base_claims_fit(base, offered, share), offered <= allowed);
    }
}
