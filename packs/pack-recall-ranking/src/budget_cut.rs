// PORTED FROM crates/oneiron/src/pipeline/budget.rs @ fc850abbb26
// with crates/oneiron/src/pipeline/budget/selection.rs and the two-pass cut of
// crates/oneiron/src/context_pack/builder/selection.rs (lines 13 to 37).
//! The cut of a reply's rows: per-kind budgets whose unused room goes to hungry kinds, a world share
//! (non-base claims take at most a fraction of the claims kept, design page ARCH-0004) and a limit, every
//! critical row offered first with the base support it needs (old FIX 9760, FIX 11124). Rows are described,
//! not held: every function answers which of the caller's rows it keeps, in the caller's order.

use std::collections::VecDeque;

/// The kinds a reply's budget counts apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetKind {
    Claim,
    Turn,
    Summary,
    Facet,
    Other,
}

/// The kinds in the order surplus room is handed out.
const KINDS_BY_PRECEDENCE: [BudgetKind; 5] = [
    BudgetKind::Claim,
    BudgetKind::Turn,
    BudgetKind::Summary,
    BudgetKind::Facet,
    BudgetKind::Other,
];

/// A count for each kind: a budget, or the rows of each kind at hand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BudgetCounts {
    pub claims: usize,
    pub turns: usize,
    pub summaries: usize,
    pub facets: usize,
    pub other: usize,
}

impl BudgetCounts {
    pub fn get(self, kind: BudgetKind) -> usize {
        match kind {
            BudgetKind::Claim => self.claims,
            BudgetKind::Turn => self.turns,
            BudgetKind::Summary => self.summaries,
            BudgetKind::Facet => self.facets,
            BudgetKind::Other => self.other,
        }
    }

    pub fn add(&mut self, kind: BudgetKind, amount: usize) {
        let slot = match kind {
            BudgetKind::Claim => &mut self.claims,
            BudgetKind::Turn => &mut self.turns,
            BudgetKind::Summary => &mut self.summaries,
            BudgetKind::Facet => &mut self.facets,
            BudgetKind::Other => &mut self.other,
        };
        *slot = slot.saturating_add(amount);
    }

    /// Each kind's larger count.
    pub fn max_per_kind(self, other: Self) -> Self {
        Self {
            claims: self.claims.max(other.claims),
            turns: self.turns.max(other.turns),
            summaries: self.summaries.max(other.summaries),
            facets: self.facets.max(other.facets),
            other: self.other.max(other.other),
        }
    }
}

/// One of the caller's rows, as the cut sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CutRow {
    pub kind: BudgetKind,
    /// A claim of a world other than the base world, or a claim whose stored body did not decode: under a
    /// world share it never takes a base claim's room. Read only for a claim and only under a share.
    pub non_base_world: bool,
    /// A critical row: offered before every other row.
    pub critical: bool,
    /// A row the question matched itself (a direct match of an index read), not one only a time anchor or
    /// a graph's mass found.
    pub matched: bool,
}

/// A row's part in a pack's world share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShareRole {
    /// Not a claim, or no share: it takes no share.
    Free,
    BaseClaim,
    NonBaseClaim,
}

fn share_role(row: &CutRow, share_on: bool) -> ShareRole {
    match (share_on, row.kind, row.non_base_world) {
        (true, BudgetKind::Claim, false) => ShareRole::BaseClaim,
        (true, BudgetKind::Claim, true) => ShareRole::NonBaseClaim,
        _ => ShareRole::Free,
    }
}

/// Whether `non_base` non-base claims may stand beside `base` base claims: non-base worlds take at most
/// `floor(fraction × claims kept)` (ARCH-0004). None always may.
pub fn non_base_claims_fit(base: usize, non_base: usize, fraction: f32) -> bool {
    non_base == 0 || non_base as f32 <= (base.saturating_add(non_base) as f32 * fraction).floor()
}

/// The most of `non_base` non-base claims that may stand beside `base` base claims.
pub fn non_base_claim_cap(base: usize, non_base: usize, fraction: f32) -> usize {
    (0..=non_base)
        .rev()
        .find(|&count| non_base_claims_fit(base, count, fraction))
        .unwrap_or(0)
}

/// Hands the room kinds leave unused to the kinds that have more rows than their cap, one row at a time
/// in the order claim, turn, summary, facet, other. A kind whose cap is zero gets nothing.
pub fn redistribute_budget(mut caps: BudgetCounts, available: BudgetCounts) -> BudgetCounts {
    let mut surplus = 0_usize;
    let mut hungry: Vec<(BudgetKind, usize)> = Vec::new();
    for kind in KINDS_BY_PRECEDENCE {
        let (cap, count) = (caps.get(kind), available.get(kind));
        if count <= cap {
            surplus = surplus.saturating_add(cap - count);
        } else if cap > 0 {
            hungry.push((kind, count - cap));
        }
    }
    // The old loop handed one row a round to each hungry kind; the same rows in closed form, so the
    // surplus a caller sets costs no round of its own.
    while surplus > 0 && !hungry.is_empty() {
        let smallest = hungry.iter().map(|&(_, need)| need).min().unwrap_or(0);
        let full_rounds = smallest.min(surplus / hungry.len());
        if full_rounds > 0 {
            for (kind, need) in &mut hungry {
                caps.add(*kind, full_rounds);
                *need -= full_rounds;
            }
            surplus -= full_rounds * hungry.len();
        } else {
            for (kind, need) in &mut hungry {
                if surplus == 0 {
                    break;
                }
                caps.add(*kind, 1);
                *need -= 1;
                surplus -= 1;
            }
        }
        hungry.retain(|&(_, need)| need > 0);
    }
    caps
}

/// Each kind's rows among those `counts` keeps. Claims the world share can never keep leave their room to
/// other kinds.
pub fn available_by_kind(
    rows: &[CutRow],
    share: Option<f32>,
    counts: impl Fn(&CutRow) -> bool,
) -> BudgetCounts {
    let fraction = share.unwrap_or(1.0);
    let mut available = BudgetCounts::default();
    let (mut base_claims, mut non_base_claims) = (0_usize, 0_usize);
    for row in rows.iter().filter(|row| counts(row)) {
        match share_role(row, share.is_some()) {
            ShareRole::Free => available.add(row.kind, 1),
            ShareRole::BaseClaim => base_claims += 1,
            ShareRole::NonBaseClaim => non_base_claims += 1,
        }
    }
    available.add(
        BudgetKind::Claim,
        base_claims + non_base_claim_cap(base_claims, non_base_claims, fraction),
    );
    available
}

/// Which rows a cut keeps, in the caller's order, and whether the world share kept a claim out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub keep: Vec<bool>,
    pub share_held_back: bool,
}

/// The cut of a run's scored rows (in score order) under the per-kind `budget` and an optional world share
/// fraction. A kind's cap is the larger of two shares of the room other kinds leave unused: one counted
/// over every row, one over the matched rows alone, so a row only a time anchor or a graph found fills the
/// room it filled before but never takes the room a matched row of another kind needs (old
/// RECALL-NOW-ANCHOR-UNGATED-FILLS-SLOTS). The critical rows take each cap first. A kind's zero cap is not
/// the share's: `share_held_back` is only the share's.
pub fn cut_to_budget(rows: &[CutRow], budget: BudgetCounts, share: Option<f32>) -> Kept {
    if rows.is_empty() {
        return Kept {
            keep: Vec::new(),
            share_held_back: false,
        };
    }
    let mut caps = redistribute_budget(budget, available_by_kind(rows, share, |_| true));
    if rows.iter().any(|row| row.matched) {
        let matched = available_by_kind(rows, share, |row| row.matched);
        caps = caps.max_per_kind(redistribute_budget(budget, matched));
    }
    let mut selection = ShareSelection::new(rows, None, Some(caps), [usize::MAX, 0], share);
    selection.offer_critical_first();
    selection.kept()
}

/// Cuts a run's scored rows to `limit` under its world share, after any reorder that followed the budget,
/// the critical claims first.
pub fn cut_under_share(rows: &[CutRow], limit: usize, fraction: f32) -> Vec<bool> {
    let mut selection = ShareSelection::new(rows, None, None, [limit, 0], Some(fraction));
    selection.offer_critical_first();
    selection.kept().keep
}

/// Which results and which neighbours a reply keeps, and whether a cut left out a critical row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyKept {
    pub keep_results: Vec<bool>,
    pub keep_neighbours: Vec<bool>,
    pub cut_critical: bool,
}

/// Cuts a reply's rows after their assembly (old FIX 9759, FIX 9760, FIX 11124): `results` to the per-kind
/// `budget` and `result_limit`, `neighbours` to `neighbour_limit`, critical rows first in each, the world
/// share held over both together, so a critical non-base result held for lack of base support can take a
/// kept neighbour base as its support. The caps bind the results alone.
pub fn select_reply_rows(
    results: &[CutRow],
    neighbours: &[CutRow],
    budget: BudgetCounts,
    (result_limit, neighbour_limit): (usize, usize),
    share: Option<f32>,
) -> ReplyKept {
    let rows: Vec<CutRow> = results.iter().chain(neighbours).copied().collect();
    let mut selection = ShareSelection::new(
        &rows,
        Some(results.len()),
        Some(budget),
        [result_limit, neighbour_limit],
        share,
    );
    selection.offer_critical_first();
    let mut keep = selection.kept().keep;
    let cut_critical = rows.iter().zip(&keep).any(|(row, &kept)| row.critical && !kept);
    let keep_neighbours = keep.split_off(results.len());
    ReplyKept {
        keep_results: keep,
        keep_neighbours,
        cut_critical,
    }
}

/// The share-aware selection law (ARCH-0004), one offered row at a time: a row enters under per-kind caps
/// (section 0 only), its section's limit and the total limit; a non-base claim enters only while the share
/// holds, and one held back enters as soon as later base claims make room. Each row is offered once.
///
/// The old selection scanned the rows it held back, and the critical bases still to come, once for every
/// critical row. Whether a held row can still be taken depends on its section alone and only ever turns
/// false, so here the held rows wait in one queue per section and are counted, and the need for base
/// support is found by halving: the same rows are kept with no scan per row.
struct ShareSelection<'r> {
    rows: &'r [CutRow],
    /// The first row of section 1; the rows before it are section 0.
    second_section_from: usize,
    caps: Option<BudgetCounts>,
    limit: usize,
    section_limits: [usize; 2],
    section_used: [usize; 2],
    share_on: bool,
    fraction: f32,
    offered: Vec<bool>,
    picked: Vec<bool>,
    used: BudgetCounts,
    total: usize,
    base: usize,
    non_base: usize,
    /// Held non-base claims by section, each with the number of its holding.
    held: [VecDeque<(usize, usize)>; 2],
    held_count: usize,
    /// The critical rows among `held`, by section.
    held_critical: [usize; 2],
}

impl<'r> ShareSelection<'r> {
    fn new(
        rows: &'r [CutRow],
        second_section_from: Option<usize>,
        caps: Option<BudgetCounts>,
        section_limits: [usize; 2],
        share: Option<f32>,
    ) -> Self {
        Self {
            rows,
            second_section_from: second_section_from.unwrap_or(rows.len()),
            caps,
            limit: section_limits[0].saturating_add(section_limits[1]),
            section_limits,
            section_used: [0, 0],
            share_on: share.is_some(),
            fraction: share.unwrap_or(1.0),
            offered: vec![false; rows.len()],
            picked: vec![false; rows.len()],
            used: BudgetCounts::default(),
            total: 0,
            base: 0,
            non_base: 0,
            held: [VecDeque::new(), VecDeque::new()],
            held_count: 0,
            held_critical: [0, 0],
        }
    }

    fn section(&self, index: usize) -> usize {
        usize::from(index >= self.second_section_from)
    }

    fn role(&self, index: usize) -> ShareRole {
        share_role(&self.rows[index], self.share_on)
    }

    fn fits(&self, kind: BudgetKind, section: usize) -> bool {
        section != 0 || self.caps.is_none_or(|caps| self.used.get(kind) < caps.get(kind))
    }

    fn section_has_room(&self, section: usize) -> bool {
        self.section_used[section] < self.section_limits[section]
    }

    /// Whether a held claim of `section` could be taken now; once false, false for good.
    fn held_takeable(&self, section: usize) -> bool {
        self.section_has_room(section) && self.fits(BudgetKind::Claim, section)
    }

    fn non_base_fits(&self, base: usize) -> bool {
        non_base_claims_fit(base, self.non_base + 1, self.fraction)
    }

    fn pick(&mut self, index: usize, kind: BudgetKind) {
        self.picked[index] = true;
        self.total += 1;
        let section = self.section(index);
        self.section_used[section] += 1;
        if section == 0 {
            self.used.add(kind, 1);
        }
    }

    fn offer(&mut self, index: usize) {
        if self.total >= self.limit || self.offered[index] {
            return;
        }
        self.offered[index] = true;
        let (kind, role, section) = (self.rows[index].kind, self.role(index), self.section(index));
        if !self.section_has_room(section) || !self.fits(kind, section) {
            return;
        }
        if role == ShareRole::NonBaseClaim && !self.non_base_fits(self.base) {
            self.held[section].push_back((self.held_count, index));
            self.held_count += 1;
            self.held_critical[section] += usize::from(self.rows[index].critical);
            return;
        }
        self.pick(index, kind);
        match role {
            ShareRole::Free => {}
            ShareRole::NonBaseClaim => self.non_base += 1,
            ShareRole::BaseClaim => {
                self.base += 1;
                while self.total < self.limit && self.non_base_fits(self.base) {
                    // The first held row, in the order they were held, whose section can still take it.
                    let next = (0..2)
                        .filter(|&section| self.held_takeable(section))
                        .filter_map(|section| self.held[section].front().map(|&(n, _)| (n, section)))
                        .min();
                    let Some((_, section)) = next else {
                        break;
                    };
                    let Some((_, held)) = self.held[section].pop_front() else {
                        break;
                    };
                    self.held_critical[section] -= usize::from(self.rows[held].critical);
                    self.pick(held, BudgetKind::Claim);
                    self.non_base += 1;
                }
            }
        }
    }

    /// The fewest of the base claims at hand that let one more non-base claim of `needing_section` in,
    /// when they and it fit the limit and the claim cap; `None` when no number does. Future critical bases
    /// with room left in their section cover the need first; the rest drains from ordinary support, later
    /// sections first, each only from the room left after the waiting row's own slot, the held critical
    /// rows' slots and every covering base's slot (old round-2 and round-3 findings of #4451: one future
    /// base is never promised to two waiting rows). Returns the drain for each section.
    fn support_needed(
        &self,
        needing_section: usize,
        support: [usize; 2],
        future_critical: &[VecDeque<usize>; 2],
        held_cover: [usize; 2],
    ) -> Option<[usize; 2]> {
        let held = held_cover[0] + held_cover[1];
        let available = support[0] + support[1] + future_critical[0].len() + future_critical[1].len();
        let fit_with = |count: usize| {
            non_base_claims_fit(self.base + count, self.non_base + 1 + held, self.fraction)
        };
        let need = least_true(available, fit_with)?;
        if self.total + need + 1 + held > self.limit {
            return None;
        }
        let mut room = [0_usize; 2];
        let mut fit = [0_usize; 2];
        for section in 0..2 {
            room[section] = self.section_limits[section].saturating_sub(self.section_used[section]);
            if section == needing_section {
                room[section] = room[section].saturating_sub(1);
            }
            room[section] = room[section].saturating_sub(held_cover[section]);
            fit[section] = future_critical[section].len().min(room[section]);
            room[section] -= fit[section];
        }
        let needing_first = usize::from(needing_section == 0);
        let (claims_first, takes) = if fit[0] + fit[1] >= need {
            let first = first_section_among_earliest(need, &future_critical[0], fit[0], &future_critical[1], fit[1]);
            (needing_first + first + held_cover[0], [0, 0])
        } else {
            let mut drain = need - fit[0] - fit[1];
            let mut takes = [0_usize; 2];
            for section in [1, 0] {
                let take = drain.min(support[section]).min(room[section]);
                takes[section] = take;
                drain -= take;
            }
            if drain > 0 {
                return None;
            }
            (needing_first + takes[0] + fit[0] + held_cover[0], takes)
        };
        let claim_room = self.caps.is_none_or(|caps| {
            self.used.get(BudgetKind::Claim) + claims_first <= caps.get(BudgetKind::Claim)
        });
        claim_room.then_some(takes)
    }

    /// Offers every critical row first, in order, then the rest in theirs. Before a critical non-base claim
    /// the share would hold, the fewest next ordinary base claims that let it in beside the critical bases
    /// still to come are offered, when they and it fit, so its slot and its support are taken before any
    /// ordinary row (old FIX 9760); the drain prefers the later section (old FIX 11124).
    fn offer_critical_first(&mut self) {
        let mut support = [VecDeque::new(), VecDeque::new()];
        let mut future_critical = [VecDeque::new(), VecDeque::new()];
        for (index, row) in self.rows.iter().enumerate() {
            if self.role(index) == ShareRole::BaseClaim {
                let queue = if row.critical { &mut future_critical } else { &mut support };
                queue[self.section(index)].push_back(index);
            }
        }
        for index in 0..self.rows.len() {
            if !self.rows[index].critical {
                continue;
            }
            let (role, section) = (self.role(index), self.section(index));
            if role == ShareRole::BaseClaim {
                // The critical rows are visited in order, so this row heads its section's queue.
                let _ = future_critical[section].pop_front();
            }
            if role == ShareRole::NonBaseClaim
                && !self.non_base_fits(self.base)
                && self.section_has_room(section)
            {
                let held_cover = [0, 1].map(|held_section| {
                    if self.held_takeable(held_section) { self.held_critical[held_section] } else { 0 }
                });
                let counts = [support[0].len(), support[1].len()];
                if let Some(takes) = self.support_needed(section, counts, &future_critical, held_cover) {
                    for support_section in [1, 0] {
                        for _ in 0..takes[support_section] {
                            let Some(base) = support[support_section].pop_front() else {
                                break;
                            };
                            self.offer(base);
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

    fn kept(self) -> Kept {
        Kept {
            share_held_back: self.held.iter().any(|queue| !queue.is_empty()),
            keep: self.picked,
        }
    }
}

/// The least `count` in `0..=most` for which `holds` is true, when `holds` turns true once and stays true
/// (as the share's fit does when bases are added); `None` when it never holds.
fn least_true(most: usize, holds: impl Fn(usize) -> bool) -> Option<usize> {
    if !holds(most) {
        return None;
    }
    let (mut low, mut high) = (0_usize, most);
    while low < high {
        let middle = low + (high - low) / 2;
        if holds(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    Some(low)
}

/// Of the `wanted` earliest rows among the first `first_len` of `first` and the first `second_len` of
/// `second` (both in row order, no row in both), how many are of `first`. Found by halving.
fn first_section_among_earliest(
    wanted: usize,
    first: &VecDeque<usize>,
    first_len: usize,
    second: &VecDeque<usize>,
    second_len: usize,
) -> usize {
    // `k` rows of `first` are among the earliest exactly when its k-th row comes before the row of
    // `second` that would otherwise take that place.
    let takes_first = |k: usize| k == 0 || wanted - k >= second_len || first[k - 1] < second[wanted - k];
    let (mut low, mut high) = (wanted.saturating_sub(second_len), first_len.min(wanted));
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        if takes_first(middle) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

/// A record or entity opts into the first pass by an explicit field, not a word in its text.
pub(crate) fn critical_field(field: &str, value: &str) -> bool {
    let value = value.trim();
    match field {
        "critical" | "pinned" | "high_importance" => {
            value == "1" || value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("yes")
        }
        "importance" => {
            value.eq_ignore_ascii_case("high") || value.eq_ignore_ascii_case("critical")
        }
        _ => false,
    }
}

/// Memory stores a claim's predicate and value, not its write-time Stake. A predicate
/// can name a critical fact (e.g. `critical.allergy`) or state the flag itself.
pub(crate) fn critical_claim(predicate: &str, value: &str) -> bool {
    let value = value.trim();
    if value == "0" || value.eq_ignore_ascii_case("false") || value.eq_ignore_ascii_case("no") {
        return false;
    }
    predicate.split('.').any(|part| {
        matches!(part, "critical" | "pinned" | "high_importance") || critical_field(part, value)
    })
}

/// Keeps the rows `admit` admits, offering every critical row first and then the rest, each in order; the
/// kept rows keep their order. Answers the critical rows it cut.
pub fn select_critical_first<T>(
    rows: &mut Vec<T>,
    is_critical: impl Fn(&T) -> bool,
    mut admit: impl FnMut(&T) -> bool,
) -> Vec<T> {
    let mut picked = vec![false; rows.len()];
    for critical_pass in [true, false] {
        for (row, picked) in rows.iter().zip(picked.iter_mut()) {
            if is_critical(row) == critical_pass && admit(row) {
                *picked = true;
            }
        }
    }
    let mut cut_critical = Vec::new();
    let mut kept = Vec::with_capacity(rows.len());
    for (row, picked) in std::mem::take(rows).into_iter().zip(picked) {
        if picked {
            kept.push(row);
        } else if is_critical(&row) {
            cut_critical.push(row);
        }
    }
    *rows = kept;
    cut_critical
}

/// Cuts `rows` to `limit`, critical rows first; the kept rows keep their order.
pub fn truncate_critical_first<T>(rows: &mut Vec<T>, limit: usize, is_critical: impl Fn(&T) -> bool) {
    let mut taken = 0_usize;
    let _ = select_critical_first(rows, is_critical, |_| {
        let fits = taken < limit;
        taken += usize::from(fits);
        fits
    });
}

/// Runs `cut`, a reorder that may also drop rows, then puts every critical row first, those it kept and
/// those it dropped alike, in their order before it, so a limit's cut after it takes them by that rank; the
/// other rows it kept follow in its order (old FIX 9760).
pub fn keep_critical_through<T: Clone, E>(
    rows: &mut Vec<T>,
    is_critical: impl Fn(&T) -> bool,
    cut: impl FnOnce(&mut Vec<T>) -> Result<(), E>,
) -> Result<(), E> {
    let held: Vec<T> = rows.iter().filter(|row| is_critical(row)).cloned().collect();
    cut(rows)?;
    rows.retain(|row| !is_critical(row));
    rows.splice(0..0, held);
    Ok(())
}

#[cfg(test)]
mod tests;
