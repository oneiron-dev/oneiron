// PORTED FROM crates/oneiron/src/team/market.rs @ fc850abbb26
//! A market inside one hold, as far as values go: the equal shares of a pool beside its bounty, a charge to one
//! member's share, the referee's verdicts, the halving round and the close. Ported from the old team folder's
//! `market.rs` (`open_market`: the granted part, the share and the bounty that keeps the remainder; `spend_share`:
//! the share is the limit; `referee_scores`, `halving_round`, `close_market`). The pack keeps no ledger: each rule
//! is a fold over the members and submissions the body reads from its rows, and answers values; nothing is posted.
//!
//! NOT ported here: the islands and the peek price (the old third mode); the refusals of a reference's size are
//! the body's (`plan.ref_bytes_max`).

/// The shares of a market's pool: what each member may be charged, and the bounty that is granted to no share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shares {
    pub each: u64,
    pub bounty: u64,
}

/// A member's share cannot pay a charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShareSpent {
    pub left: u64,
    pub asked: u64,
}

/// The pool cut into equal shares beside the bounty: the granted part is the pool less the bounty share, rounded
/// down; each of `members` gets an equal share of it, rounded down; the bounty is everything no share was
/// granted (so the remainders stay with it). `None`: no member, or a bounty share outside `0..=999` per mille
/// (the old rule: a bounty share lies in [0, 1)).
pub fn shares_of(pool: u64, bounty_share_per_mille: i64, members: usize) -> Option<Shares> {
    let members = u64::try_from(members).ok().filter(|members| *members > 0)?;
    let kept = u128::try_from(bounty_share_per_mille).ok().filter(|share| *share < 1_000)?;
    // floor(pool * (1 - share)) in whole numbers: the pool less the bounty's part rounded UP.
    let granted = u64::try_from(u128::from(pool) * (1_000 - kept) / 1_000).ok()?;
    let each = granted / members;
    Some(Shares { each, bounty: pool - each * members })
}

/// What is left of a share after a charge of `units`: the share and what the member earned, less what it spent,
/// is the limit; a charge past it is refused and changes nothing.
pub fn charge_share(share: u64, earned: u64, spent: u64, units: u64) -> Result<u64, ShareSpent> {
    let left = share.saturating_add(earned).saturating_sub(spent);
    if units > left { Err(ShareSpent { left, asked: units }) } else { Ok(left - units) }
}

/// How a market pays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarketMode {
    /// The first submission the referee passed takes the bounty.
    Bounty,
    /// The best refereed submission takes the bounty.
    Best,
    /// As `Best`, and rounds halve the field and keep `wildcard_slots` (at least one) of the lower half.
    HalvingWildcard { wildcard_slots: u32 },
}

/// One member of a market as the body reads it from the team's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub member: String,
    /// Still in the market (not retired by a halving).
    pub active: bool,
    /// Kept through a halving as protected exploration.
    pub protected: bool,
    /// The member's share of the pool, what it earned and what it spent, in the line's unit.
    pub share: u64,
    pub earned: u64,
    pub spent: u64,
}

/// One submission, in the order it was handed in, with the referee's verdict once there is one.
#[derive(Clone, Debug, PartialEq)]
pub struct Submission {
    pub member: String,
    pub submission: String,
    pub at: u64,
    pub score: Option<f64>,
    /// Whether it passed the signed rule; `None` until refereed.
    pub passed: Option<bool>,
}

/// One verdict of the referee: the submission, its score and whether it passed.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub submission: String,
    pub score: f64,
    pub passed: bool,
}

/// Why a market's step is refused; the old file's words. Nothing changes for a refused step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarketRefusal {
    /// "the market is closed"
    Closed,
    /// "this agent is not in the market"
    NotInTheMarket,
    /// "this agent left the market"
    LeftTheMarket,
    /// "a spend never exceeds the agent's share" (the word `plan.market_share_spent`)
    ShareSpent(ShareSpent),
    /// "only the referee signed before the work scores a market"
    NotTheSignedReferee,
    /// "a referee score is finite": the verdict's place in the list
    ScoreNotFinite(usize),
    /// "no such submission": the verdict's place in the list
    NoSuchSubmission(usize),
    /// "only a halving market runs rounds"
    NotAHalvingMarket,
}

/// What is left of `member`'s share after a spend of `units` (old `spend_share`): refused on a closed market, for
/// a member not in it or retired, and past the share. The old order of the checks is kept.
pub fn spend_share(closed: bool, member: Option<&Member>, units: u64) -> Result<u64, MarketRefusal> {
    let member = open_member(closed, member)?;
    charge_share(member.share, member.earned, member.spent, units).map_err(MarketRefusal::ShareSpent)
}

fn open_member(closed: bool, member: Option<&Member>) -> Result<&Member, MarketRefusal> {
    if closed {
        return Err(MarketRefusal::Closed);
    }
    match member {
        Some(member) if member.active => Ok(member),
        Some(_) => Err(MarketRefusal::LeftTheMarket),
        None => Err(MarketRefusal::NotInTheMarket),
    }
}

/// The submissions with the referee's verdicts set (old `referee_scores`): refused on a closed market, when the
/// digest is not the one signed before the work, for a score that is not finite and for a verdict on no
/// submission. All or nothing; the verdicts are taken in order, so a later verdict on one submission replaces an
/// earlier one; a reference handed in twice is scored at its first submission, as the old `find` did.
pub fn referee_scores(closed: bool, signed_digest: &str, digest: &str, submissions: &[Submission], verdicts: &[Verdict]) -> Result<Vec<Submission>, MarketRefusal> {
    if closed {
        return Err(MarketRefusal::Closed);
    }
    if signed_digest != digest {
        return Err(MarketRefusal::NotTheSignedReferee);
    }
    let mut first_of: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for (place, submission) in submissions.iter().enumerate() {
        first_of.entry(submission.submission.as_str()).or_insert(place);
    }
    let mut scored = submissions.to_vec();
    for (place, verdict) in verdicts.iter().enumerate() {
        if !verdict.score.is_finite() {
            return Err(MarketRefusal::ScoreNotFinite(place));
        }
        let at = *first_of.get(verdict.submission.as_str()).ok_or(MarketRefusal::NoSuchSubmission(place))?;
        scored[at].score = Some(verdict.score);
        scored[at].passed = Some(verdict.passed);
    }
    Ok(scored)
}

/// Each member's best refereed score.
pub fn best_scores(submissions: &[Submission]) -> std::collections::BTreeMap<&str, f64> {
    let mut best = std::collections::BTreeMap::new();
    for submission in submissions {
        if let Some(score) = submission.score {
            let slot = best.entry(submission.member.as_str()).or_insert(f64::NEG_INFINITY);
            *slot = f64::max(*slot, score);
        }
    }
    best
}

/// What one halving round does: the members kept (by name), and each retired member with the unspent part of its
/// share, which returns to the bounty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Halving {
    pub kept: Vec<String>,
    pub retired: Vec<(String, u64)>,
}

/// One round of a halving market (old `halving_round`): the active members ranked by best refereed score (none
/// counts as the lowest; ties by name) keep the top half, rounded up; of the rest, `wildcard_slots` (at least one)
/// are kept for exploration: protected members first, then those with no score, then the next best. The retired
/// members' unspent shares return to the bounty. Refused outside a halving market, then on a closed one.
pub fn halving_round(mode: MarketMode, closed: bool, members: &[Member], submissions: &[Submission]) -> Result<Halving, MarketRefusal> {
    let MarketMode::HalvingWildcard { wildcard_slots } = mode else {
        return Err(MarketRefusal::NotAHalvingMarket);
    };
    if closed {
        return Err(MarketRefusal::Closed);
    }
    let best = best_scores(submissions);
    let mut active: Vec<(&Member, Option<f64>)> = members.iter().filter(|m| m.active).map(|m| (m, best.get(m.member.as_str()).copied())).collect();
    active.sort_by(|a, b| b.1.unwrap_or(f64::NEG_INFINITY).total_cmp(&a.1.unwrap_or(f64::NEG_INFINITY)).then_with(|| a.0.member.cmp(&b.0.member)));
    let keep_top = active.len().div_ceil(2);
    let mut rest = active.split_off(keep_top);
    // Protected exploration first, then the untried, then the next best (a stable sort keeps the rank inside each).
    rest.sort_by_key(|(m, score)| (!m.protected, score.is_some()));
    let wild = rest.len().min(usize::try_from(wildcard_slots).unwrap_or(usize::MAX).max(1));
    let retired = rest.split_off(wild);
    let mut kept: Vec<String> = active.iter().chain(&rest).map(|(m, _)| m.member.clone()).collect();
    kept.sort();
    let retired = retired.iter().map(|(m, _)| (m.member.clone(), m.share.saturating_add(m.earned).saturating_sub(m.spent))).collect();
    Ok(Halving { kept, retired })
}

/// How a market closed: the winner and its submission, and the bounty. With a winner the bounty is paid to it;
/// with none it stays unpaid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketClose {
    pub winner: Option<String>,
    pub winning_submission: Option<String>,
    pub bounty: u64,
}

/// The close of a market (old `close_market`): a bounty market pays the first submission the signed rule passed
/// (the earliest time; the earlier handed in at an equal time); the other modes pay the best refereed submission
/// (a tie of scores goes to the earlier time; at an equal time too, to the later handed in, as the old `max_by`
/// did). No passing or no scored submission: no winner. Refused on a closed market.
pub fn close_market(mode: MarketMode, closed: bool, submissions: &[Submission], bounty: u64) -> Result<MarketClose, MarketRefusal> {
    if closed {
        return Err(MarketRefusal::Closed);
    }
    let winner = match mode {
        MarketMode::Bounty => submissions.iter().enumerate().filter(|(_, s)| s.passed == Some(true)).min_by(|(ia, a), (ib, b)| a.at.cmp(&b.at).then_with(|| ia.cmp(ib))).map(|(_, s)| s),
        MarketMode::Best | MarketMode::HalvingWildcard { .. } => submissions
            .iter()
            .filter(|s| s.score.is_some())
            .max_by(|a, b| a.score.unwrap_or(f64::NEG_INFINITY).total_cmp(&b.score.unwrap_or(f64::NEG_INFINITY)).then_with(|| b.at.cmp(&a.at))),
    };
    Ok(MarketClose { winner: winner.map(|w| w.member.clone()), winning_submission: winner.map(|w| w.submission.clone()), bounty })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_bounty_keeps_its_share_and_every_remainder_and_a_share_outside_its_range_opens_no_market() {
        assert_eq!(shares_of(1_000, 200, 2), Some(Shares { each: 400, bounty: 200 }));
        assert_eq!(shares_of(1_000, 200, 3), Some(Shares { each: 266, bounty: 202 }), "800 in three shares of 266: two more stay with the bounty");
        assert_eq!(shares_of(7, 0, 2), Some(Shares { each: 3, bounty: 1 }));
        assert_eq!((shares_of(1_000, 1_000, 2), shares_of(1_000, -1, 2), shares_of(1_000, 200, 0)), (None, None, None));
    }

    #[test]
    fn a_charge_up_to_what_is_left_goes_and_one_past_it_is_refused() {
        assert_eq!(charge_share(400, 0, 100, 300), Ok(0));
        assert_eq!(charge_share(400, 0, 100, 301), Err(ShareSpent { left: 300, asked: 301 }));
        assert_eq!(charge_share(400, 200, 500, 100), Ok(0), "what a member earned is spendable");
        assert_eq!(charge_share(400, 0, 900, 1), Err(ShareSpent { left: 0, asked: 1 }), "an overspent share has nothing left, never a negative");
    }

    proptest! {
        /// The shares and the bounty add up to the pool, and no share is larger than an equal part of the pool.
        #[test]
        fn shares_and_bounty_add_up_to_the_pool(pool in 0u64..u64::MAX / 2, share in 0i64..1_000, members in 1usize..500) {
            let cut = shares_of(pool, share, members).expect("in range");
            prop_assert_eq!(u128::from(cut.each) * members as u128 + u128::from(cut.bounty), u128::from(pool));
            prop_assert!(cut.each <= pool / members as u64);
        }

        /// A halving round parts the active members into kept and retired, keeps the top half rounded up and at
        /// least one wildcard while any is left, and never keeps a retired member.
        #[test]
        fn a_halving_round_parts_the_active_members(scores in proptest::collection::vec((proptest::option::of(-5i32..5), any::<bool>(), any::<bool>()), 0..40), slots in 0u32..4) {
            let members: Vec<Member> = scores.iter().enumerate().map(|(i, (_, active, protected))| member(&format!("m{i:02}"), *active, *protected, 10, 0, 3)).collect();
            let submissions: Vec<Submission> = scores.iter().enumerate().filter_map(|(i, (score, ..))| score.map(|s| submitted(&format!("m{i:02}"), &format!("s{i}"), 1, Some(f64::from(s)), None))).collect();
            let round = halving_round(MarketMode::HalvingWildcard { wildcard_slots: slots }, false, &members, &submissions).expect("a halving market");
            let active: Vec<&str> = members.iter().filter(|m| m.active).map(|m| m.member.as_str()).collect();
            let top = active.len().div_ceil(2);
            prop_assert_eq!(round.kept.len(), top + (active.len() - top).min(slots.max(1) as usize));
            prop_assert_eq!(round.kept.len() + round.retired.len(), active.len());
            prop_assert!(round.retired.iter().all(|(name, units)| !round.kept.contains(name) && *units == 7));
        }

        /// The best mode's winner holds the highest score handed in.
        #[test]
        fn the_best_mode_pays_the_highest_score(scores in proptest::collection::vec((proptest::option::of(-100i32..100), 0u64..5), 0..30)) {
            let submissions: Vec<Submission> = scores.iter().enumerate().map(|(i, (score, at))| submitted(&format!("m{i}"), &format!("s{i}"), *at, score.map(f64::from), None)).collect();
            let close = close_market(MarketMode::Best, false, &submissions, 9).expect("open");
            let best = submissions.iter().filter_map(|s| s.score).fold(None, |top: Option<f64>, s| Some(top.map_or(s, |t| t.max(s))));
            let won = close.winning_submission.as_ref().and_then(|w| submissions.iter().find(|s| &s.submission == w)).and_then(|s| s.score);
            prop_assert_eq!(won, best);
            prop_assert_eq!(close.bounty, 9);
        }
    }

    fn member(name: &str, active: bool, protected: bool, share: u64, earned: u64, spent: u64) -> Member {
        Member { member: name.to_owned(), active, protected, share, earned, spent }
    }

    fn submitted(member: &str, submission: &str, at: u64, score: Option<f64>, passed: Option<bool>) -> Submission {
        Submission { member: member.to_owned(), submission: submission.to_owned(), at, score, passed }
    }

    #[test]
    fn a_spend_is_refused_on_a_closed_market_then_for_a_stranger_then_for_a_retired_member_then_past_the_share() {
        let open = member("a", true, false, 100, 20, 30);
        let retired = member("b", false, false, 100, 0, 0);
        assert_eq!(spend_share(true, None, 1), Err(MarketRefusal::Closed), "a closed market is named before the member");
        assert_eq!(spend_share(false, None, 1), Err(MarketRefusal::NotInTheMarket));
        assert_eq!(spend_share(false, Some(&retired), 0), Err(MarketRefusal::LeftTheMarket));
        assert_eq!(spend_share(false, Some(&open), 91), Err(MarketRefusal::ShareSpent(ShareSpent { left: 90, asked: 91 })));
        assert_eq!(spend_share(false, Some(&open), 90), Ok(0));
    }

    #[test]
    fn only_the_signed_referee_scores_and_a_bad_verdict_scores_nothing() {
        let subs = vec![submitted("a", "s1", 5, None, None), submitted("b", "s2", 6, None, None), submitted("a", "s1", 7, None, None)];
        let verdict = |s: &str, score: f64, passed: bool| Verdict { submission: s.to_owned(), score, passed };
        assert_eq!(referee_scores(true, "d", "d", &subs, &[]), Err(MarketRefusal::Closed));
        assert_eq!(referee_scores(false, "d", "other", &subs, &[verdict("s1", 1.0, true)]), Err(MarketRefusal::NotTheSignedReferee));
        assert_eq!(referee_scores(false, "d", "d", &subs, &[verdict("s1", 1.0, true), verdict("s2", f64::NAN, true)]), Err(MarketRefusal::ScoreNotFinite(1)));
        assert_eq!(referee_scores(false, "d", "d", &subs, &[verdict("s1", 1.0, true), verdict("s9", 1.0, true)]), Err(MarketRefusal::NoSuchSubmission(1)));
        let scored = referee_scores(false, "d", "d", &subs, &[verdict("s1", 1.0, false), verdict("s2", 2.0, true), verdict("s1", 3.0, true)]).expect("signed");
        assert_eq!((scored[0].score, scored[0].passed), (Some(3.0), Some(true)), "a later verdict on one submission replaces the earlier");
        assert_eq!((scored[1].score, scored[2].score), (Some(2.0), None), "a reference handed in twice is scored at its first submission");
    }

    #[test]
    fn a_halving_keeps_the_top_half_then_protected_then_untried_then_the_next_best_and_returns_the_rest() {
        let members = vec![
            member("a", true, false, 10, 0, 0),
            member("b", true, false, 10, 5, 2),
            member("c", true, false, 10, 0, 0),
            member("d", true, true, 10, 0, 4),
            member("e", true, false, 10, 0, 0),
            member("f", false, false, 10, 0, 0),
        ];
        let subs = vec![submitted("a", "s1", 1, Some(9.0), None), submitted("b", "s2", 1, Some(1.0), None), submitted("c", "s3", 1, Some(5.0), None), submitted("d", "s4", 1, Some(0.5), None), submitted("a", "s5", 2, Some(2.0), None)];
        assert_eq!(halving_round(MarketMode::Best, true, &members, &subs), Err(MarketRefusal::NotAHalvingMarket), "the mode is named before the close");
        assert_eq!(halving_round(MarketMode::HalvingWildcard { wildcard_slots: 1 }, true, &members, &subs), Err(MarketRefusal::Closed));
        // Five active: the top three are a (9), c (5), b (1); of d (0.5, protected) and e (no score) the wildcard is d.
        let one = halving_round(MarketMode::HalvingWildcard { wildcard_slots: 0 }, false, &members, &subs).expect("open");
        assert_eq!(one, Halving { kept: vec!["a".into(), "b".into(), "c".into(), "d".into()], retired: vec![("e".into(), 10)] }, "no slot named still keeps one wildcard");
        let unprotected: Vec<Member> = members.iter().map(|m| Member { protected: false, ..m.clone() }).collect();
        let untried = halving_round(MarketMode::HalvingWildcard { wildcard_slots: 1 }, false, &unprotected, &subs).expect("open");
        assert_eq!(untried.retired, vec![("d".into(), 6)], "the untried member goes before the next best; the unspent share returns");
        let ties = vec![member("x", true, false, 1, 0, 0), member("w", true, false, 1, 0, 0), member("z", true, false, 1, 0, 0)];
        let even = halving_round(MarketMode::HalvingWildcard { wildcard_slots: 0 }, false, &ties[..], &[]).expect("open");
        assert_eq!(even.kept, vec!["w", "x", "z"], "with no score the order is the name; two of three by the top half, one by the wildcard");
    }

    #[test]
    fn a_bounty_pays_the_first_passed_and_the_other_modes_the_best_score_with_the_old_ties() {
        let subs = vec![submitted("a", "s1", 5, Some(9.0), Some(false)), submitted("b", "s2", 4, Some(1.0), Some(true)), submitted("c", "s3", 4, Some(2.0), Some(true))];
        let close = |mode, subs: &[Submission]| close_market(mode, false, subs, 50).expect("open");
        assert_eq!(close(MarketMode::Bounty, &subs), MarketClose { winner: Some("b".into()), winning_submission: Some("s2".into()), bounty: 50 }, "at an equal time the earlier handed in");
        assert_eq!(close(MarketMode::Best, &subs).winner.as_deref(), Some("a"));
        assert_eq!(close(MarketMode::Bounty, &subs[..1]).winner, None, "no passing submission: the bounty stays unpaid");
        let tied = vec![submitted("a", "s1", 5, Some(3.0), None), submitted("b", "s2", 4, Some(3.0), None), submitted("c", "s3", 4, Some(3.0), None), submitted("d", "s4", 1, None, None)];
        assert_eq!(close(MarketMode::HalvingWildcard { wildcard_slots: 1 }, &tied).winner.as_deref(), Some("c"), "a tie goes to the earlier time, and at an equal time to the later handed in");
        assert_eq!(close(MarketMode::Best, &tied[3..]).winner, None, "no scored submission: no winner");
        assert_eq!(close_market(MarketMode::Best, true, &tied, 50), Err(MarketRefusal::Closed));
    }
}
