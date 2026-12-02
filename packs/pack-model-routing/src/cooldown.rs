// PORTED FROM crates/oneiron-server/src/models/cooldown/offer_core.rs (with cooldown.rs, cooldown/account_park.rs, ladder/step_quota.rs, ladder/stream_health.rs, soniox/quota.rs) @ fc850abbb26
//! When an offer rests and when it is tried again: values in, values out. The rows are written by the attempt verbs.
//!
//! PORT of old `crates/oneiron-server/src/models/cooldown.rs`, `cooldown/offer_core.rs`, `cooldown/account_park.rs`,
//! `ladder/step_quota.rs`, `ladder/stream_health.rs` and `soniox/quota.rs`. Kept: the rest doubles per strike up to
//! the longest; a spent window rests until its reset, however far; spent credit rests until an Owner clears it; one
//! probe after a health rest; stable after N answers over M seconds; a spent prepaid account parks all its offers;
//! a failure does not widen a limit. Replaced: the wait slices and the state of the process (the state is the row).

use crate::forms::{Cooldown, CooldownWhy, Failure, FailureClass, SpentKind, bounds};
use core_pack_api::rows::scope::Moment;

/// Milliseconds in a second: a `Moment` is milliseconds, the keys are seconds.
const MS: u64 = 1_000;

fn ms(secs: u64) -> u64 {
    secs.saturating_mul(MS)
}

/// The values of `model.cooldown.first_secs`, `.growth` and `.longest_secs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitBounds {
    pub first_secs: u64,
    pub growth: u64,
    pub longest_secs: u64,
}

/// The values of the five `model.health.*` keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HealthBounds {
    pub rest_first_secs: u64,
    pub rest_longest_secs: u64,
    pub stable_answers: u32,
    pub stable_secs: u64,
    pub probe_hold_longest_secs: u64,
}

/// Whether an offer may be tried at a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Try {
    /// It does not rest.
    Free,
    /// Its health rest ended: this ONE request is its probe (the row is put with the probe marked out).
    Probe,
    /// It rests, or its one probe is out.
    Resting { until: Moment, why: CooldownWhy },
}

/// Whether the offer of this row may be tried at `now` (old `health_rest`, `limit_rest`, `Health::probe_out`).
pub fn may_try(row: Option<&Cooldown>, now: Moment, health: &HealthBounds) -> Try {
    let Some(row) = row else { return Try::Free };
    if row.until > now {
        return Try::Resting { until: row.until, why: row.why };
    }
    if row.why != CooldownWhy::Unhealthy {
        return Try::Free;
    }
    // On probation it takes one request at a time; a probe held past the longest hold is free again (old
    // `PROBE_HOLD_MAX_SECS`: a job no poll came back for).
    match probe_out(row, now, health) {
        Some(since) => Try::Resting { until: Moment(since.0.saturating_add(ms(health.probe_hold_longest_secs))), why: CooldownWhy::Unhealthy },
        None => Try::Probe,
    }
}

/// The moment the probe out at `now` went, while it holds the offer's one probation slot.
fn probe_out(row: &Cooldown, now: Moment, health: &HealthBounds) -> Option<Moment> {
    row.probe_since.filter(|since| now.0.saturating_sub(since.0) < ms(health.probe_hold_longest_secs))
}

/// The row with its one probe marked out at `now`: what a walk puts when [`may_try`] answered [`Try::Probe`] (old
/// `try_probe`). Added beside the spine's names: the old slot was memory, here it is the row.
pub fn with_probe_out(row: &Cooldown, now: Moment) -> Cooldown {
    Cooldown { probe_since: Some(now), ..row.clone() }
}

/// The row of `offer` after an attempt at it failed with `failure`; `None` when the class starts no rest and the row stays as it is
/// (old `rest_end`, `failed_down_at`). `jitter_seed` spreads two offers refused together (the old code hashed the
/// offer's key and the time: the caller hands a number made the same way).
///
/// A limit (rate limited, quota spent) rests by [`limit_rest`]; a provider down (a server error, a timeout, nothing
/// sent for a transport fault, an empty answer, a cut stream: old `is_provider_unavailable`) rests for its health; every
/// other class leaves the row. A row already running longer stays (old `rest`: "A rest already running longer stays").
pub fn after_failure(offer: &str, earlier: Option<&Cooldown>, failure: &Failure, now: Moment, limits: &LimitBounds, health: &HealthBounds, jitter_seed: u64) -> Option<Cooldown> {
    use FailureClass::*;
    let row = match failure.class {
        RateLimited => limit_rest(offer, earlier, failure, None, now, limits, jitter_seed),
        // A spent quota that names no kind resets by itself: a window.
        QuotaSpent => limit_rest(offer, earlier, failure, Some(failure.spent.unwrap_or(SpentKind::Window)), now, limits, jitter_seed),
        ServerError | Timeout | NotSent | Empty | CutAfterSend => health_rest(offer, earlier, now, health, jitter_seed),
        RouteRefused | Auth | SeatSignedOut | InvalidRequest | ContextExceeded | ContentFiltered | Unsupported => return None,
    };
    match earlier {
        Some(running) if running.until >= row.until => None,
        _ => Some(row),
    }
}

/// A limit refusal's rest (old `rest`, `rest_end`). Spent credit parks until an Owner clears it; a spent window rests
/// until the first reset still ahead, however far; a rate limit until that reset or for the wait it asks, never past
/// the longest; with neither, the first rest, then a backoff that grows by `growth` with each refusal in a row, with
/// jitter, never past the longest. A refusal within the longest after the last rest ended is one more in a row.
fn limit_rest(offer: &str, earlier: Option<&Cooldown>, failure: &Failure, spent: Option<SpentKind>, now: Moment, limits: &LimitBounds, jitter_seed: u64) -> Cooldown {
    let strikes = earlier
        .filter(|running| running.why != CooldownWhy::Unhealthy && running.until.0.saturating_add(ms(limits.longest_secs)) >= now.0)
        .map_or(0, |running| running.strikes.saturating_add(1));
    let why = match spent {
        None => CooldownWhy::RateWindow,
        Some(SpentKind::Window) => CooldownWhy::SpentWindow,
        Some(SpentKind::Credit) => CooldownWhy::SpentCredit,
    };
    let row = |until: u64| Cooldown { offer: offer.to_owned(), until: Moment(until), why, strikes, answers: 0, first_answer_at: None, probe_since: None };
    if spent == Some(SpentKind::Credit) {
        return row(u64::MAX);
    }
    let window = spent == Some(SpentKind::Window);
    let longest = now.0.saturating_add(ms(limits.longest_secs));
    // The old ladder read at most `RESETS` reset times of one refusal.
    if let Some(reset) = failure.resets_at.iter().take(bounds::RESETS).map(|secs| ms(*secs)).find(|reset| *reset > now.0) {
        // A spent window is parked until its reset, however far.
        return row(if window { reset } else { reset.min(longest) });
    }
    if let Some(secs) = failure.retry_after_secs.filter(|secs| *secs > 0) {
        // A spent window said as Retry-After rests until it resets, however far, as one said as a reset time does
        // (FIX 7795); a rate limit's keeps the longest rest.
        let until = now.0.saturating_add(ms(secs));
        return row(if window { until } else { until.min(longest) });
    }
    if strikes == 0 {
        return row(now.0.saturating_add(ms(limits.first_secs)).min(longest));
    }
    let backoff = limits.first_secs.max(1).saturating_mul(limits.growth.max(1).saturating_pow(strikes.min(32))).min(limits.longest_secs.max(1));
    let jitter = jitter_seed % (backoff / 4 + 1);
    row(now.0.saturating_add(ms(backoff.saturating_add(jitter))).min(longest))
}

/// A provider-down rest (old `failed_down_at`): a backoff from the first health rest that doubles with each failure in
/// a row up to the longest, with jitter. A failure while it recovers is one more in a row, and its answers since count
/// no more. The attempt that failed was the probe, if one was out: its end frees the slot.
fn health_rest(offer: &str, earlier: Option<&Cooldown>, now: Moment, health: &HealthBounds, jitter_seed: u64) -> Cooldown {
    let strikes = earlier.filter(|held| held.why == CooldownWhy::Unhealthy).map_or(0, |held| held.strikes).saturating_add(1);
    let backoff = health.rest_first_secs.saturating_mul(1u64 << (strikes - 1).min(16)).min(health.rest_longest_secs);
    let jitter = jitter_seed % (backoff / 4 + 1);
    let until = Moment(now.0.saturating_add(ms(backoff.saturating_add(jitter))));
    Cooldown { offer: offer.to_owned(), until, why: CooldownWhy::Unhealthy, strikes, answers: 0, first_answer_at: None, probe_since: None }
}

/// What a served attempt does to the row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AfterAnswer {
    /// No row, or a row that stays as it is.
    Keep,
    /// The row changes (an answer on probation is counted).
    Put(Cooldown),
    /// The offer is stable again: a recovery is recorded that ends its health rests. No row is deleted.
    Recovered,
}

/// The row after an attempt was served (old `succeeded_at`). An offer that was down counts the answer toward its
/// recovery; its `stable_answers`-th in a row, at least `stable_secs` after the first, is a stable recovery: the
/// attempt records it. An answer does nothing to a limit's rest. The probe's end frees the probation slot.
pub fn after_answer(earlier: Option<&Cooldown>, now: Moment, health: &HealthBounds) -> AfterAnswer {
    let Some(held) = earlier.filter(|held| held.why == CooldownWhy::Unhealthy) else { return AfterAnswer::Keep };
    let answers = held.answers.saturating_add(1);
    let first = held.first_answer_at.unwrap_or(now);
    if answers < health.stable_answers || now.0.saturating_sub(first.0) < ms(health.stable_secs) {
        return AfterAnswer::Put(Cooldown { answers, first_answer_at: Some(first), probe_since: None, ..held.clone() });
    }
    AfterAnswer::Recovered
}

/// The row after an attempt was cancelled before its end (old `ProbePermit::drop`, a media stream cancelled: FIX
/// 1743): the probation slot it held is free again and nothing is credited. Added beside the spine's names.
pub fn after_cancelled(earlier: Option<&Cooldown>) -> AfterAnswer {
    match earlier {
        Some(held) if held.probe_since.is_some() => AfterAnswer::Put(Cooldown { probe_since: None, ..held.clone() }),
        _ => AfterAnswer::Keep,
    }
}

/// One writer a row, a reader takes the longest: the row that rests longest among the rows of one offer; of two
/// that end together, the one that counted more answers since (the recovery goes on from the furthest row).
pub fn longest<'a>(rows: impl IntoIterator<Item = &'a Cooldown>) -> Option<&'a Cooldown> {
    rows.into_iter().max_by_key(|row| (row.until, row.answers))
}

/// True when this rest parks every offer of its prepaid provider (old `account_park.rs`, `parks_account`): spent
/// prepaid credit is the account's, not one model's (FIX 564). A spent window stays the offer's: a provider may meter a
/// window per model.
pub fn parks_account(row: &Cooldown) -> bool {
    row.why == CooldownWhy::SpentCredit
}

/// The earliest moment one of these resting offers is back: what `model.all_cooling` tells the caller. `None` when
/// every one waits for an Owner (old `parked_refusal`: spent credit names no reset; a window, a rate limit and a
/// health rest name when the offer is back, FIX 11226).
pub fn earliest_back(rests: impl IntoIterator<Item = (Moment, CooldownWhy)>) -> Option<Moment> {
    rests.into_iter().filter(|(_, why)| *why != CooldownWhy::SpentCredit).map(|(until, _)| until).min()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: LimitBounds = LimitBounds { first_secs: 60, growth: 2, longest_secs: 3_600 };
    const HEALTH: HealthBounds = HealthBounds { rest_first_secs: 5, rest_longest_secs: 60, stable_answers: 3, stable_secs: 30, probe_hold_longest_secs: 1_800 };
    const NOW: Moment = Moment(1_700_000_000_000);

    fn at(secs: u64) -> Moment {
        Moment(NOW.0 + secs * MS)
    }

    fn failure(class: FailureClass, retry_after_secs: Option<u64>, resets_at: Vec<u64>, spent: Option<SpentKind>) -> Failure {
        Failure { class, retry_after_secs, resets_at, spent, detail: String::new() }
    }

    fn fail(earlier: Option<&Cooldown>, failure: &Failure, now: Moment, seed: u64) -> Option<Cooldown> {
        after_failure("offer-a", earlier, failure, now, &LIMITS, &HEALTH, seed)
    }

    #[test]
    fn a_failure_of_the_request_itself_starts_no_rest() {
        for class in [FailureClass::InvalidRequest, FailureClass::ContextExceeded, FailureClass::ContentFiltered, FailureClass::Unsupported, FailureClass::Auth, FailureClass::SeatSignedOut, FailureClass::RouteRefused] {
            assert_eq!(fail(None, &Failure::of(class), NOW, 0), None, "{class:?}");
        }
    }

    #[test]
    fn a_rate_limit_rests_for_the_first_rest_then_grows_per_strike_up_to_the_longest_with_jitter() {
        let first = fail(None, &Failure::of(FailureClass::RateLimited), NOW, 7).unwrap();
        assert_eq!((first.until, first.why, first.strikes), (at(60), CooldownWhy::RateWindow, 0));
        // Property: each refusal in a row within the longest after the last rest is one more strike; its rest is the
        // first rest times growth^strikes, capped at the longest, plus a jitter of at most a quarter of it.
        let mut row = first;
        for strike in 1..40u32 {
            for seed in [0, 1, 17, u64::MAX] {
                let next = fail(Some(&row), &Failure::of(FailureClass::RateLimited), row.until, seed).unwrap();
                let backoff = 60u64.saturating_mul(2u64.saturating_pow(strike.min(32))).min(3_600);
                let rest = (next.until.0 - row.until.0) / MS;
                assert_eq!(next.strikes, strike);
                assert!(rest >= backoff.min(3_600) && rest <= (backoff + backoff / 4).min(3_600), "strike {strike}: {rest}");
            }
            row = fail(Some(&row), &Failure::of(FailureClass::RateLimited), row.until, 0).unwrap();
        }
    }

    #[test]
    fn a_refusal_after_the_longest_past_the_last_rest_counts_from_zero_again() {
        let first = fail(None, &Failure::of(FailureClass::RateLimited), NOW, 0).unwrap();
        let later = Moment(first.until.0 + ms(LIMITS.longest_secs) + 1);
        assert_eq!(fail(Some(&first), &Failure::of(FailureClass::RateLimited), later, 0).unwrap().strikes, 0);
    }

    #[test]
    fn a_rate_limit_rests_until_the_first_reset_still_ahead_never_past_the_longest() {
        let now_secs = NOW.0 / MS;
        let near = fail(None, &failure(FailureClass::RateLimited, Some(5), vec![now_secs - 10, now_secs + 90], None), NOW, 0).unwrap();
        assert_eq!(near.until, at(90));
        let far = fail(None, &failure(FailureClass::RateLimited, None, vec![now_secs + 86_400], None), NOW, 0).unwrap();
        assert_eq!(far.until, at(3_600));
        let asked = fail(None, &failure(FailureClass::RateLimited, Some(86_400), vec![], None), NOW, 0).unwrap();
        assert_eq!(asked.until, at(3_600));
    }

    #[test]
    fn a_spent_window_rests_until_its_reset_however_far() {
        let now_secs = NOW.0 / MS;
        let row = fail(None, &failure(FailureClass::QuotaSpent, None, vec![now_secs + 7 * 86_400], Some(SpentKind::Window)), NOW, 0).unwrap();
        assert_eq!((row.until, row.why), (at(7 * 86_400), CooldownWhy::SpentWindow));
        assert!(!parks_account(&row));
    }

    #[test]
    fn fix_7795_a_spent_window_said_as_retry_after_rests_however_far() {
        let row = fail(None, &failure(FailureClass::QuotaSpent, Some(5 * 86_400), vec![], Some(SpentKind::Window)), NOW, 0).unwrap();
        assert_eq!(row.until, at(5 * 86_400));
    }

    #[test]
    fn only_the_first_reset_times_up_to_the_bound_are_read() {
        let now_secs = NOW.0 / MS;
        let mut resets = vec![now_secs - 1; bounds::RESETS];
        resets.push(now_secs + 30);
        let row = fail(None, &failure(FailureClass::RateLimited, None, resets, None), NOW, 0).unwrap();
        assert_eq!(row.until, at(60), "a reset past the bound is not read: the first rest holds");
    }

    #[test]
    fn fix_564_spent_credit_parks_the_account_until_an_owner_clears_it() {
        let row = fail(None, &failure(FailureClass::QuotaSpent, Some(30), vec![NOW.0 / MS + 30], Some(SpentKind::Credit)), NOW, 0).unwrap();
        assert_eq!((row.until, row.why), (Moment(u64::MAX), CooldownWhy::SpentCredit));
        assert!(parks_account(&row));
        assert_eq!(may_try(Some(&row), at(10 * 365 * 86_400), &HEALTH), Try::Resting { until: Moment(u64::MAX), why: CooldownWhy::SpentCredit });
        assert_eq!(earliest_back([(row.until, row.why)]), None);
    }

    #[test]
    fn a_rest_already_running_longer_stays() {
        let now_secs = NOW.0 / MS;
        let long = fail(None, &failure(FailureClass::QuotaSpent, None, vec![now_secs + 86_400], Some(SpentKind::Window)), NOW, 0).unwrap();
        assert_eq!(fail(Some(&long), &Failure::of(FailureClass::RateLimited), at(1), 0), None);
        assert_eq!(fail(Some(&long), &Failure::of(FailureClass::ServerError), at(1), 0), None);
    }

    #[test]
    fn a_provider_down_rests_for_its_health_doubling_from_the_first_up_to_the_longest() {
        let mut row: Option<Cooldown> = None;
        let mut now = NOW;
        for strike in 1..=20u32 {
            for seed in [0, 3, u64::MAX] {
                let next = fail(row.as_ref(), &Failure::of(FailureClass::ServerError), now, seed).unwrap();
                let backoff = (5u64 << (strike - 1).min(16)).min(60);
                let rest = (next.until.0 - now.0) / MS;
                assert_eq!((next.why, next.strikes), (CooldownWhy::Unhealthy, strike));
                assert!(rest >= backoff && rest <= backoff + backoff / 4, "strike {strike}: {rest}");
            }
            let next = fail(row.as_ref(), &Failure::of(FailureClass::Timeout), now, 0).unwrap();
            now = next.until;
            row = Some(next);
        }
        for class in [FailureClass::NotSent, FailureClass::Empty, FailureClass::CutAfterSend] {
            assert_eq!(fail(None, &Failure::of(class), NOW, 0).unwrap().why, CooldownWhy::Unhealthy, "{class:?}");
        }
    }

    #[test]
    fn fix_11226_the_first_health_rest_is_the_keys_value() {
        let health = HealthBounds { rest_first_secs: 11, ..HEALTH };
        let row = after_failure("offer-a", None, &Failure::of(FailureClass::ServerError), NOW, &LIMITS, &health, 0).unwrap();
        assert_eq!(row.until, at(11));
        // A health rest names when the offer is back: a parked attempt's retry owner waits for it.
        assert_eq!(earliest_back([(row.until, row.why)]), Some(at(11)));
    }

    #[test]
    fn after_a_health_rest_one_probe_goes_and_a_second_caller_waits_for_it() {
        let row = fail(None, &Failure::of(FailureClass::ServerError), NOW, 0).unwrap();
        assert_eq!(may_try(Some(&row), at(1), &HEALTH), Try::Resting { until: at(5), why: CooldownWhy::Unhealthy });
        assert_eq!(may_try(Some(&row), at(5), &HEALTH), Try::Probe);
        let probing = with_probe_out(&row, at(5));
        assert_eq!(may_try(Some(&probing), at(6), &HEALTH), Try::Resting { until: at(5 + 1_800), why: CooldownWhy::Unhealthy });
        // A probe held past the longest hold is free again: a job no poll came back for.
        assert_eq!(may_try(Some(&probing), at(5 + 1_800), &HEALTH), Try::Probe);
    }

    #[test]
    fn a_limit_rest_that_ended_lets_every_caller_through() {
        let row = fail(None, &Failure::of(FailureClass::RateLimited), NOW, 0).unwrap();
        assert_eq!(may_try(Some(&row), row.until, &HEALTH), Try::Free);
        assert_eq!(may_try(None, NOW, &HEALTH), Try::Free);
    }

    #[test]
    fn stable_after_the_answers_in_a_row_over_the_seconds_and_a_failure_on_probation_is_one_more_strike() {
        let row = fail(None, &Failure::of(FailureClass::ServerError), NOW, 0).unwrap();
        let probing = with_probe_out(&row, at(5));
        let AfterAnswer::Put(one) = after_answer(Some(&probing), at(6), &HEALTH) else { panic!("counted") };
        assert_eq!((one.answers, one.first_answer_at, one.probe_since), (1, Some(at(6)), None));
        let AfterAnswer::Put(two) = after_answer(Some(&one), at(7), &HEALTH) else { panic!("counted") };
        // Three answers, but within the stable seconds: not yet stable.
        let AfterAnswer::Put(three) = after_answer(Some(&two), at(8), &HEALTH) else { panic!("too soon") };
        assert_eq!(after_answer(Some(&three), at(36), &HEALTH), AfterAnswer::Recovered);
        // A failure while it recovers: one more strike, and its answers since count no more.
        let again = fail(Some(&three), &Failure::of(FailureClass::Timeout), at(9), 0).unwrap();
        assert_eq!((again.strikes, again.answers, again.first_answer_at), (2, 0, None));
    }

    #[test]
    fn an_answer_does_nothing_to_a_limits_rest() {
        let row = fail(None, &Failure::of(FailureClass::RateLimited), NOW, 0).unwrap();
        assert_eq!(after_answer(Some(&row), at(61), &HEALTH), AfterAnswer::Keep);
        assert_eq!(after_answer(None, NOW, &HEALTH), AfterAnswer::Keep);
    }

    #[test]
    fn fix_1743_a_cancelled_stream_frees_the_probe_and_credits_nothing() {
        let row = fail(None, &Failure::of(FailureClass::ServerError), NOW, 0).unwrap();
        let probing = with_probe_out(&row, at(5));
        assert_eq!(after_cancelled(Some(&probing)), AfterAnswer::Put(row.clone()));
        assert_eq!(after_cancelled(Some(&row)), AfterAnswer::Keep);
    }

    #[test]
    fn fix_9510_a_parked_attempt_is_told_when_its_offer_is_back() {
        let now_secs = NOW.0 / MS;
        let window = fail(None, &failure(FailureClass::QuotaSpent, None, vec![now_secs + 600], Some(SpentKind::Window)), NOW, 0).unwrap();
        assert_eq!(may_try(Some(&window), at(1), &HEALTH), Try::Resting { until: at(600), why: CooldownWhy::SpentWindow });
        let rate = fail(None, &Failure::of(FailureClass::RateLimited), NOW, 0).unwrap();
        let credit = fail(None, &failure(FailureClass::QuotaSpent, None, vec![], Some(SpentKind::Credit)), NOW, 0).unwrap();
        assert_eq!(earliest_back([&window, &rate, &credit].map(|row| (row.until, row.why))), Some(at(60)));
    }

    #[test]
    fn a_reader_takes_the_longest_row_of_an_offer() {
        let short = fail(None, &Failure::of(FailureClass::ServerError), NOW, 0).unwrap();
        let long = fail(None, &Failure::of(FailureClass::RateLimited), NOW, 0).unwrap();
        assert_eq!(longest([&short, &long]), Some(&long));
        assert_eq!(longest([]), None);
    }
}
