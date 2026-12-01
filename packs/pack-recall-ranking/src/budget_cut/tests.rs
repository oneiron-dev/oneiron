//! The cut against the old selection, run as it was (scans and all), on random rows; and the cases the
//! old fix comments guard, by name.

use std::collections::VecDeque;

use proptest::prelude::*;

use super::*;

/// The old `ShareSelection` of crates/oneiron/src/pipeline/budget/selection.rs, kept as it was apart from
/// the row type: the reference the new selection must equal.
struct OldSelection<'r> {
    rows: &'r [CutRow],
    roles: Vec<ShareRole>,
    caps: Option<BudgetCounts>,
    limit: usize,
    section_limits: Vec<usize>,
    section_used: Vec<usize>,
    sections: Vec<usize>,
    fraction: f32,
    offered: Vec<bool>,
    picked: Vec<bool>,
    used: BudgetCounts,
    total: usize,
    base: usize,
    non_base: usize,
    held: VecDeque<usize>,
}

impl<'r> OldSelection<'r> {
    fn new(rows: &'r [CutRow], sections: Vec<usize>, limits: Vec<usize>, caps: Option<BudgetCounts>, limit: usize, share: Option<f32>) -> Self {
        let roles = rows.iter().map(|row| share_role(row, share.is_some())).collect();
        Self {
            rows,
            roles,
            caps,
            limit,
            section_used: vec![0; limits.len()],
            section_limits: limits,
            sections,
            fraction: share.unwrap_or(1.0),
            offered: vec![false; rows.len()],
            picked: vec![false; rows.len()],
            used: BudgetCounts::default(),
            total: 0,
            base: 0,
            non_base: 0,
            held: VecDeque::new(),
        }
    }

    fn fits(&self, kind: BudgetKind, section: usize) -> bool {
        section != 0 || self.caps.is_none_or(|caps| self.used.get(kind) < caps.get(kind))
    }

    fn non_base_fits(&self, base: usize) -> bool {
        non_base_claims_fit(base, self.non_base + 1, self.fraction)
    }

    fn pick(&mut self, index: usize, kind: BudgetKind) {
        self.picked[index] = true;
        self.total += 1;
        let section = self.sections[index];
        self.section_used[section] += 1;
        if section == 0 {
            self.used.add(kind, 1);
        }
    }

    fn offer(&mut self, index: usize) {
        let (kind, role) = (self.rows[index].kind, self.roles[index]);
        if self.total >= self.limit || self.offered[index] {
            return;
        }
        self.offered[index] = true;
        let section = self.sections[index];
        if self.section_used[section] >= self.section_limits[section] || !self.fits(kind, section) {
            return;
        }
        if role == ShareRole::NonBaseClaim && !self.non_base_fits(self.base) {
            self.held.push_back(index);
            return;
        }
        self.pick(index, kind);
        match role {
            ShareRole::Free => {}
            ShareRole::NonBaseClaim => self.non_base += 1,
            ShareRole::BaseClaim => {
                self.base += 1;
                while self.total < self.limit && self.non_base_fits(self.base) {
                    let pick_pos = self.held.iter().position(|&held| {
                        let section = self.sections[held];
                        self.section_used[section] < self.section_limits[section]
                            && self.fits(BudgetKind::Claim, section)
                    });
                    let Some(next) = pick_pos.and_then(|pos| self.held.remove(pos)) else {
                        break;
                    };
                    self.pick(next, BudgetKind::Claim);
                    self.non_base += 1;
                }
            }
        }
    }

    fn support_needed(&self, available: usize, needing: usize, support_counts: &[usize], future: &VecDeque<usize>, held_cover: &[usize]) -> Option<Vec<usize>> {
        let held_count = held_cover.len();
        let need = (0..=available)
            .find(|&count| non_base_claims_fit(self.base + count, self.non_base + 1 + held_count, self.fraction))?;
        if self.total + need + 1 + held_count > self.limit {
            return None;
        }
        let mut room: Vec<usize> = self.section_limits.iter().zip(&self.section_used).map(|(&l, &u)| l.saturating_sub(u)).collect();
        room[needing] = room[needing].saturating_sub(1);
        for &held in held_cover {
            room[self.sections[held]] = room[self.sections[held]].saturating_sub(1);
        }
        let mut fit = Vec::new();
        for &index in future {
            if room[self.sections[index]] > 0 {
                room[self.sections[index]] -= 1;
                fit.push(index);
            }
        }
        let needing_sec0 = usize::from(needing == 0);
        let held_sec0 = held_cover.iter().filter(|&&held| self.sections[held] == 0).count();
        let (claims_sec0, takes) = if fit.len() >= need {
            let count = needing_sec0 + fit.iter().take(need).filter(|&&i| self.sections[i] == 0).count();
            (count + held_sec0, vec![0; support_counts.len()])
        } else {
            let mut drain = need - fit.len();
            let mut takes = vec![0; support_counts.len()];
            for (section, &support) in support_counts.iter().enumerate().rev() {
                let take = drain.min(support).min(room[section]);
                takes[section] = take;
                drain -= take;
            }
            if drain > 0 {
                return None;
            }
            let future_sec0 = fit.iter().filter(|&&i| self.sections[i] == 0).count();
            (needing_sec0 + takes[0] + future_sec0 + held_sec0, takes)
        };
        self.caps
            .is_none_or(|caps| self.used.get(BudgetKind::Claim) + claims_sec0 <= caps.get(BudgetKind::Claim))
            .then_some(takes)
    }

    fn offer_critical_first(&mut self) {
        let mut support: Vec<VecDeque<usize>> = self.section_limits.iter().map(|_| VecDeque::new()).collect();
        let mut future = VecDeque::new();
        for index in 0..self.rows.len() {
            match (self.roles[index] == ShareRole::BaseClaim, self.rows[index].critical) {
                (true, true) => future.push_back(index),
                (true, false) => support[self.sections[index]].push_back(index),
                _ => {}
            }
        }
        for index in 0..self.rows.len() {
            if !self.rows[index].critical {
                continue;
            }
            let role = self.roles[index];
            if role == ShareRole::BaseClaim
                && let Some(pos) = future.iter().position(|&held| held == index)
            {
                let _ = future.remove(pos);
            }
            if role == ShareRole::NonBaseClaim && !self.non_base_fits(self.base) {
                let needing = self.sections[index];
                if self.section_used[needing] < self.section_limits[needing] {
                    let total: usize = support.iter().map(VecDeque::len).sum();
                    let counts: Vec<usize> = support.iter().map(VecDeque::len).collect();
                    let held_cover: Vec<usize> = self
                        .held
                        .iter()
                        .copied()
                        .filter(|&held| {
                            self.rows[held].critical
                                && self.section_used[self.sections[held]] < self.section_limits[self.sections[held]]
                                && self.fits(BudgetKind::Claim, self.sections[held])
                        })
                        .collect();
                    if let Some(takes) = self.support_needed(total + future.len(), needing, &counts, &future, &held_cover) {
                        for (section, &take) in takes.iter().enumerate().rev() {
                            for _ in 0..take {
                                let Some(base) = support[section].pop_front() else { break };
                                self.offer(base);
                            }
                        }
                    }
                }
            }
            self.offer(index);
        }
        for index in 0..self.rows.len() {
            self.offer(index);
        }
    }
}

/// The old redistribution, one row a round.
fn old_redistribute(mut caps: BudgetCounts, available: BudgetCounts) -> BudgetCounts {
    let mut surplus = 0_usize;
    let mut hungry = Vec::new();
    for kind in KINDS_BY_PRECEDENCE {
        let (cap, count) = (caps.get(kind), available.get(kind));
        if count <= cap {
            surplus += cap - count;
        } else if cap > 0 {
            hungry.push((kind, count - cap));
        }
    }
    while surplus > 0 && !hungry.is_empty() {
        let mut still = Vec::new();
        for (kind, need) in hungry {
            if surplus == 0 {
                still.push((kind, need));
                continue;
            }
            caps.add(kind, 1);
            surplus -= 1;
            if need > 1 {
                still.push((kind, need - 1));
            }
        }
        hungry = still;
    }
    caps
}

fn old_cut_to_budget(rows: &[CutRow], budget: BudgetCounts, share: Option<f32>) -> Kept {
    if rows.is_empty() {
        return Kept { keep: Vec::new(), share_held_back: false };
    }
    let mut caps = old_redistribute(budget, available_by_kind(rows, share, |_| true));
    if rows.iter().any(|row| row.matched) {
        caps = caps.max_per_kind(old_redistribute(budget, available_by_kind(rows, share, |row| row.matched)));
    }
    let mut old = OldSelection::new(rows, vec![0; rows.len()], vec![usize::MAX], Some(caps), usize::MAX, share);
    old.offer_critical_first();
    Kept { share_held_back: !old.held.is_empty(), keep: old.picked }
}

fn row(kind: BudgetKind, non_base_world: bool, critical: bool) -> CutRow {
    CutRow { kind, non_base_world, critical, matched: false }
}

fn claims(budget: usize) -> BudgetCounts {
    BudgetCounts { claims: budget, ..BudgetCounts::default() }
}

fn arb_row() -> impl Strategy<Value = CutRow> {
    (0_u8..7, any::<bool>(), prop::bool::weighted(0.5), any::<bool>()).prop_map(|(kind, non_base_world, critical, matched)| CutRow {
        kind: match kind {
            0..=3 => BudgetKind::Claim,
            4 => BudgetKind::Turn,
            5 => BudgetKind::Summary,
            _ => BudgetKind::Other,
        },
        non_base_world,
        critical,
        matched,
    })
}

fn arb_budget() -> impl Strategy<Value = BudgetCounts> {
    (0_usize..8, 0_usize..4, 0_usize..4, 0_usize..3, 0_usize..3)
        .prop_map(|(claims, turns, summaries, facets, other)| BudgetCounts { claims, turns, summaries, facets, other })
}

fn arb_share() -> impl Strategy<Value = Option<f32>> {
    prop_oneof![Just(None), Just(Some(0.0)), Just(Some(0.25)), Just(Some(0.34)), Just(Some(0.5)), Just(Some(1.0))]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    #[test]
    fn budget_cut_keeps_the_rows_the_old_selection_kept(
        rows in prop::collection::vec(arb_row(), 0..28),
        budget in arb_budget(),
        share in arb_share(),
    ) {
        prop_assert_eq!(cut_to_budget(&rows, budget, share), old_cut_to_budget(&rows, budget, share));
    }

    #[test]
    fn share_cut_keeps_the_rows_the_old_selection_kept(
        rows in prop::collection::vec(arb_row(), 0..28),
        limit in 0_usize..12,
        share in arb_share(),
    ) {
        let fraction = share.unwrap_or(0.5);
        let mut old = OldSelection::new(&rows, vec![0; rows.len()], vec![limit], None, limit, Some(fraction));
        old.offer_critical_first();
        prop_assert_eq!(cut_under_share(&rows, limit, fraction), old.picked);
    }

    #[test]
    fn reply_cut_keeps_the_rows_the_old_selection_kept(
        results in prop::collection::vec(arb_row(), 0..18),
        neighbours in prop::collection::vec(arb_row(), 0..12),
        budget in arb_budget(),
        limits in (0_usize..8, 0_usize..5),
        share in arb_share(),
    ) {
        let rows: Vec<CutRow> = results.iter().chain(&neighbours).copied().collect();
        let sections = (0..rows.len()).map(|i| usize::from(i >= results.len())).collect();
        let mut old = OldSelection::new(&rows, sections, vec![limits.0, limits.1], Some(budget), limits.0 + limits.1, share);
        old.offer_critical_first();
        let new = select_reply_rows(&results, &neighbours, budget, limits, share);
        let mut keep = new.keep_results.clone();
        keep.extend(&new.keep_neighbours);
        prop_assert_eq!(&keep, &old.picked);
        let cut_critical = rows.iter().zip(&old.picked).any(|(row, &kept)| row.critical && !kept);
        prop_assert_eq!(new.cut_critical, cut_critical);
    }

    #[test]
    fn redistribution_in_closed_form_equals_one_row_a_round(caps in arb_budget(), available in arb_budget(), scale in 1_usize..40) {
        let caps = BudgetCounts { claims: caps.claims * scale, turns: caps.turns * scale, ..caps };
        prop_assert_eq!(redistribute_budget(caps, available), old_redistribute(caps, available));
    }
}

#[test]
fn fix_9760_a_critical_non_base_claim_takes_its_base_support_before_ordinary_rows() {
    // Share 0.5; the critical non-base claim comes last. Without its support taken first, the two ordinary
    // turns and the non-critical non-base claim would fill the limit of 3.
    let rows = [
        row(BudgetKind::Turn, false, false),
        row(BudgetKind::Turn, false, false),
        row(BudgetKind::Claim, false, false),
        row(BudgetKind::Claim, true, true),
    ];
    let kept = cut_under_share(&rows, 3, 0.5);
    assert_eq!(kept, vec![true, false, true, true]);
}

#[test]
fn fix_11124_a_held_critical_result_takes_a_neighbour_base_as_its_support() {
    // The result section has room for the critical non-base claim alone; its support comes from the
    // neighbours, the later section, which the drain prefers.
    let results = [row(BudgetKind::Claim, true, true), row(BudgetKind::Claim, false, false)];
    let neighbours = [row(BudgetKind::Claim, false, false)];
    let kept = select_reply_rows(&results, &neighbours, claims(5), (1, 1), Some(0.5));
    assert_eq!(kept.keep_results, vec![true, false]);
    assert_eq!(kept.keep_neighbours, vec![true]);
    assert!(!kept.cut_critical);
}

#[test]
fn review_4451_one_future_base_is_never_promised_to_two_waiting_rows() {
    // Two critical non-base claims wait on the one critical base still to come; at share 0.5 that base
    // covers one of them. The second must not be let in on the same base's promise.
    let rows = [
        row(BudgetKind::Claim, true, true),
        row(BudgetKind::Claim, true, true),
        row(BudgetKind::Claim, false, true),
    ];
    let kept = cut_under_share(&rows, 10, 0.5);
    let non_base_kept = rows.iter().zip(&kept).filter(|(row, kept)| **kept && row.non_base_world).count();
    let base_kept = rows.iter().zip(&kept).filter(|(row, kept)| **kept && !row.non_base_world).count();
    assert!(non_base_claims_fit(base_kept, non_base_kept, 0.5));
    assert_eq!(kept, vec![true, false, true]);
}

#[test]
fn matched_rows_keep_the_room_their_kind_needs_beside_unmatched_rows() {
    // Budget: one claim, one turn, one facet; no facet at hand. Counted over every row, the five turns only
    // a time anchor found share the facet's unused room with the claims; counted over the matched rows, the
    // three matched claims take it all (old RECALL-NOW-ANCHOR-UNGATED-FILLS-SLOTS).
    let mut matched_claim = row(BudgetKind::Claim, false, false);
    matched_claim.matched = true;
    let anchor_turn = row(BudgetKind::Turn, false, false);
    let mut rows = vec![matched_claim; 3];
    rows.extend([anchor_turn; 5]);
    let budget = BudgetCounts { claims: 1, turns: 1, facets: 1, ..BudgetCounts::default() };
    let every = redistribute_budget(budget, available_by_kind(&rows, None, |_| true));
    assert_eq!(every.claims, 2);
    let kept = cut_to_budget(&rows, budget, None);
    assert_eq!(kept.keep, vec![true, true, true, true, false, false, false, false]);
    assert!(!kept.share_held_back);
}

#[test]
fn critical_rows_are_put_first_through_a_cut_that_dropped_them() {
    let mut rows = vec![(1, false), (2, true), (3, false), (4, true)];
    let result: Result<(), ()> = keep_critical_through(&mut rows, |row| row.1, |rows| {
        rows.retain(|row| row.0 != 4);
        rows.reverse();
        Ok(())
    });
    assert_eq!(result, Ok(()));
    assert_eq!(rows, vec![(2, true), (4, true), (3, false), (1, false)]);
    truncate_critical_first(&mut rows, 3, |row| row.1);
    assert_eq!(rows, vec![(2, true), (4, true), (3, false)]);
}
