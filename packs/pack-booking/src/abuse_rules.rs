// PORTED FROM crates/oneiron/src/booking/anti_abuse/rules.rs, anti_abuse/evaluation.rs and crates/oneiron-records/src/booking/anti_abuse/rules.rs @ fc850abbb26
//! The owner's abuse rows (the Setting `booking.abuse.rules`): their ten forms, the rules of each form, the seed
//! rows, and the evaluation of one request against the rows in scope.
//!
//! Where a row is kept, who amended it, the per-minute counters and the held submission are the core's and the
//! host's (`// CHOICE[BOOK-2]`, `// CHOICE[BOOK-6]`); this module reads rows and facts and answers a verdict.

use std::num::{NonZeroU8, NonZeroU16, NonZeroU32, NonZeroU64};

use serde::{Deserialize, Serialize};

use crate::refusal::BookingRefusal;

/// The wait a request over a per-minute rate is told to keep.
pub const RATE_WINDOW_SECS: u64 = 60;
/// The most rows one evaluation reads: a ceiling in code, far above use.
pub const RULE_ROWS_CEILING: usize = 4_096;

/// Where a row applies: a page, and one of its event types or all of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleScope {
    pub page_ref: String,
    pub event_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbuseRule {
    RequiredIntake { min_chars: NonZeroU16 },
    MinimumNotice { normal_secs: NonZeroU64, high_value_secs: NonZeroU64 },
    HoneypotAndSubmitFloor { min_submit_millis: NonZeroU64 },
    SlotListRate { per_minute_per_ip: NonZeroU32, cache_ttl_secs: NonZeroU64 },
    BookRate { per_minute_per_ip: NonZeroU32, max_active_future_per_email: u8 },
    HoldRate { max_active_per_session: u8, per_minute_per_ip: NonZeroU32 },
    EmailPromptToCorrect {
        check_syntax: bool,
        check_mx: bool,
        check_disposable_domain: bool,
        #[serde(default = "email_prompt_at_failed_checks_default")]
        prompt_at_failed_checks: NonZeroU8,
        #[serde(default = "email_quarantine_at_failed_checks_default")]
        quarantine_at_failed_checks: NonZeroU8,
    },
    QuarantineBorderline,
    EmailOtpReserve { enabled: bool },
    TentativeConfirmLinkReserve { enabled: bool, expires_after_secs: NonZeroU64 },
}

#[must_use]
pub const fn email_prompt_at_failed_checks_default() -> NonZeroU8 {
    NonZeroU8::MIN
}

#[must_use]
pub const fn email_quarantine_at_failed_checks_default() -> NonZeroU8 {
    NonZeroU8::new(2).expect("two is not zero")
}

/// One of the owner's rows: a rule at a scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopedRule {
    pub scope: RuleScope,
    pub rule: AbuseRule,
}

/// The owner's numbers the ten seed rows are made from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbuseOwnerNumbers {
    pub min_intake_chars: NonZeroU16,
    pub normal_notice_secs: NonZeroU64,
    pub high_value_notice_secs: NonZeroU64,
    pub min_submit_millis: NonZeroU64,
    pub slot_list_per_minute_per_ip: NonZeroU32,
    pub slot_list_cache_ttl_secs: NonZeroU64,
    pub book_per_minute_per_ip: NonZeroU32,
    pub max_active_future_per_email: u8,
    pub max_active_holds_per_session: u8,
    pub hold_per_minute_per_ip: NonZeroU32,
    pub tentative_confirm_ttl_secs: NonZeroU64,
}

fn refused(detail: &str) -> BookingRefusal {
    BookingRefusal::InvalidConstraint(detail.to_owned())
}

/// The rules of a stored row's form.
///
/// # Errors
/// `InvalidConstraint` naming the rule broken.
pub fn validate_stored_rule(rule: &AbuseRule) -> Result<(), BookingRefusal> {
    match rule {
        AbuseRule::MinimumNotice { normal_secs, high_value_secs } if normal_secs > high_value_secs => {
            Err(refused("normal minimum notice may not exceed the high-value notice"))
        }
        AbuseRule::EmailPromptToCorrect { prompt_at_failed_checks, quarantine_at_failed_checks, .. }
            if prompt_at_failed_checks > quarantine_at_failed_checks =>
        {
            Err(refused("the email prompt count may not exceed the email quarantine count"))
        }
        // The cache life and the per-address cap are the owner's to pick (FIX 9629); a cap of zero would admit no
        // booking at all, so it must admit one.
        AbuseRule::BookRate { max_active_future_per_email: 0, .. } => {
            Err(refused("the per-email active future booking cap must admit at least one"))
        }
        AbuseRule::HoldRate { max_active_per_session: 0, .. } => {
            Err(refused("the per-session active hold cap must admit at least one"))
        }
        _ => Ok(()),
    }
}

/// The rules of a row being written: a stored row's, and the per-session hold cap is one (a new hold of a session
/// replaces its earlier one).
///
/// # Errors
/// `InvalidConstraint` naming the rule broken.
pub fn validate_new_rule(rule: &AbuseRule) -> Result<(), BookingRefusal> {
    validate_stored_rule(rule)?;
    if let AbuseRule::HoldRate { max_active_per_session, .. } = rule
        && *max_active_per_session != 1
    {
        return Err(refused("the per-session active hold cap is one: a new hold for a session replaces the prior one"));
    }
    Ok(())
}

/// The form's name, as the old row ids carried it.
#[must_use]
pub const fn rule_form_tag(rule: &AbuseRule) -> &'static str {
    match rule {
        AbuseRule::RequiredIntake { .. } => "required-intake",
        AbuseRule::MinimumNotice { .. } => "minimum-notice",
        AbuseRule::HoneypotAndSubmitFloor { .. } => "honeypot-submit-floor",
        AbuseRule::SlotListRate { .. } => "slot-list-rate",
        AbuseRule::BookRate { .. } => "book-rate",
        AbuseRule::HoldRate { .. } => "hold-rate",
        AbuseRule::EmailPromptToCorrect { .. } => "email-prompt-to-correct",
        AbuseRule::QuarantineBorderline => "quarantine-borderline",
        AbuseRule::EmailOtpReserve { .. } => "email-otp-reserve",
        AbuseRule::TentativeConfirmLinkReserve { .. } => "tentative-confirm-link-reserve",
    }
}

/// The ten seed rows of a scope, in the old order, from the owner's numbers.
///
/// # Errors
/// `InvalidConstraint` when the numbers break a form's rule.
pub fn seed_rule_rows(scope: &RuleScope, numbers: &AbuseOwnerNumbers) -> Result<Vec<ScopedRule>, BookingRefusal> {
    let rules = [
        AbuseRule::RequiredIntake { min_chars: numbers.min_intake_chars },
        AbuseRule::MinimumNotice { normal_secs: numbers.normal_notice_secs, high_value_secs: numbers.high_value_notice_secs },
        AbuseRule::HoneypotAndSubmitFloor { min_submit_millis: numbers.min_submit_millis },
        AbuseRule::SlotListRate {
            per_minute_per_ip: numbers.slot_list_per_minute_per_ip,
            cache_ttl_secs: numbers.slot_list_cache_ttl_secs,
        },
        AbuseRule::BookRate {
            per_minute_per_ip: numbers.book_per_minute_per_ip,
            max_active_future_per_email: numbers.max_active_future_per_email,
        },
        AbuseRule::HoldRate {
            max_active_per_session: numbers.max_active_holds_per_session,
            per_minute_per_ip: numbers.hold_per_minute_per_ip,
        },
        AbuseRule::EmailPromptToCorrect {
            check_syntax: true,
            check_mx: true,
            check_disposable_domain: true,
            prompt_at_failed_checks: email_prompt_at_failed_checks_default(),
            quarantine_at_failed_checks: email_quarantine_at_failed_checks_default(),
        },
        AbuseRule::QuarantineBorderline,
        AbuseRule::EmailOtpReserve { enabled: false },
        AbuseRule::TentativeConfirmLinkReserve { enabled: false, expires_after_secs: numbers.tentative_confirm_ttl_secs },
    ];
    rules
        .into_iter()
        .map(|rule| {
            validate_new_rule(&rule)?;
            Ok(ScopedRule { scope: scope.clone(), rule })
        })
        .collect()
}

/// The rows in scope of a page and event type: page-wide rows, and rows of that event type.
pub fn rules_in_scope<'r>(
    rows: &'r [ScopedRule],
    page_ref: &'r str,
    event_type: Option<&'r str>,
) -> impl Iterator<Item = &'r ScopedRule> {
    rows.iter().take(RULE_ROWS_CEILING).filter(move |row| {
        row.scope.page_ref == page_ref && (row.scope.event_type.is_none() || row.scope.event_type.as_deref() == event_type)
    })
}

/// The owner's notice for an event type (FIX 9630): a row of that event type wins over a page-wide one; the first
/// of each kind in row order.
#[must_use]
pub fn effective_minimum_notice_secs(rows: &[ScopedRule], page_ref: &str, event_type: &str) -> Option<u64> {
    let mut page_wide = None;
    for row in rules_in_scope(rows, page_ref, Some(event_type)) {
        if let AbuseRule::MinimumNotice { normal_secs, .. } = &row.rule {
            if row.scope.event_type.is_some() {
                return Some(normal_secs.get());
            }
            page_wide = Some(normal_secs.get());
        }
    }
    page_wide
}

/// The strictest slot-list rate and cache life in scope.
#[must_use]
pub fn slot_list_rate_knobs(rows: &[ScopedRule], page_ref: &str, event_type: Option<&str>) -> Option<(NonZeroU32, NonZeroU64)> {
    rules_in_scope(rows, page_ref, event_type).fold(None, |merged, row| match (&row.rule, merged) {
        (AbuseRule::SlotListRate { per_minute_per_ip, cache_ttl_secs }, None) => Some((*per_minute_per_ip, *cache_ttl_secs)),
        (AbuseRule::SlotListRate { per_minute_per_ip, cache_ttl_secs }, Some((rate, ttl))) => {
            Some((rate.min(*per_minute_per_ip), ttl.min(*cache_ttl_secs)))
        }
        (_, merged) => merged,
    })
}

/// The strictest booking rate and per-address cap in scope.
#[must_use]
pub fn book_rate_knobs(rows: &[ScopedRule], page_ref: &str, event_type: Option<&str>) -> Option<(NonZeroU32, u8)> {
    rules_in_scope(rows, page_ref, event_type).fold(None, |merged, row| match (&row.rule, merged) {
        (AbuseRule::BookRate { per_minute_per_ip, max_active_future_per_email }, None) => {
            Some((*per_minute_per_ip, *max_active_future_per_email))
        }
        (AbuseRule::BookRate { per_minute_per_ip, max_active_future_per_email }, Some((rate, cap))) => {
            Some((rate.min(*per_minute_per_ip), cap.min(*max_active_future_per_email)))
        }
        (_, merged) => merged,
    })
}

/// The strictest per-session hold cap and hold rate in scope.
#[must_use]
pub fn hold_rate_knobs(rows: &[ScopedRule], page_ref: &str, event_type: Option<&str>) -> Option<(u8, NonZeroU32)> {
    rules_in_scope(rows, page_ref, event_type).fold(None, |merged, row| match (&row.rule, merged) {
        (AbuseRule::HoldRate { max_active_per_session, per_minute_per_ip }, None) => {
            Some((*max_active_per_session, *per_minute_per_ip))
        }
        (AbuseRule::HoldRate { max_active_per_session, per_minute_per_ip }, Some((cap, rate))) => {
            Some((cap.min(*max_active_per_session), rate.min(*per_minute_per_ip)))
        }
        (_, merged) => merged,
    })
}

/// What a check of the visitor's mail address found; an MX reading of `None` is no signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmailEvidence {
    pub syntax_valid: bool,
    pub mx_present: Option<bool>,
    pub disposable_domain: bool,
}

/// The facts of one request the rows are judged against. Counts are read by the spine; moments are the act's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestFacts {
    pub page_ref: String,
    pub event_type: Option<String>,
    pub email_given: bool,
    pub started_at_millis: u64,
    pub submitted_at_millis: u64,
    pub honeypot_nonempty: bool,
    pub intake_chars: usize,
    pub active_future_bookings_for_email: u8,
    pub active_holds_for_session: u8,
    pub email: Option<EmailEvidence>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AbuseVerdict {
    Allow,
    /// Answered as a success and nothing is booked: a bot learns nothing.
    SilentReject,
    RateLimited { retry_after_secs: u64 },
    PromptCorrection { field: &'static str, message: String },
    /// A borderline submission: the host is asked (the Gate's held act, G91).
    Quarantine { reason: String },
}

/// Which request is judged: each reads only the forms it has evidence for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvaluatedRequest {
    /// Every form.
    All,
    /// A confirm: the submit signals, intake, the address checks, quarantine and the per-address cap.
    Book,
    /// A move by token: no form, so only the booking rate (spent by the host's counter).
    Amend,
    /// A hold: only the host's counters.
    Hold,
    /// A list of slots: only the host's counters.
    SlotList,
}

const fn form_applies(rule: &AbuseRule, request: EvaluatedRequest) -> bool {
    match request {
        EvaluatedRequest::All => true,
        EvaluatedRequest::Book => matches!(
            rule,
            AbuseRule::HoneypotAndSubmitFloor { .. }
                | AbuseRule::RequiredIntake { .. }
                | AbuseRule::EmailPromptToCorrect { .. }
                | AbuseRule::QuarantineBorderline
                | AbuseRule::BookRate { .. }
        ),
        EvaluatedRequest::Amend => matches!(rule, AbuseRule::BookRate { .. }),
        EvaluatedRequest::Hold | EvaluatedRequest::SlotList => false,
    }
}

/// Judges one request against the rows in scope, in the old order: honeypot and submit floor, intake, the address
/// checks, the per-session hold cap, the per-address booking cap.
#[must_use]
pub fn evaluate_request(rows: &[ScopedRule], facts: &RequestFacts, request: EvaluatedRequest) -> AbuseVerdict {
    let event_type = facts.event_type.as_deref();
    let scoped: Vec<&ScopedRule> =
        rules_in_scope(rows, &facts.page_ref, event_type).filter(|row| form_applies(&row.rule, request)).collect();
    // Honeypot and submit floor are one family, armed only by a row in scope; with none, a filled honeypot is noise.
    let floor = scoped
        .iter()
        .filter_map(|row| match &row.rule {
            AbuseRule::HoneypotAndSubmitFloor { min_submit_millis } => Some(min_submit_millis.get()),
            _ => None,
        })
        .max();
    if floor.is_some() && facts.honeypot_nonempty {
        return AbuseVerdict::SilentReject;
    }
    if let Some(floor_millis) = floor
        && facts.submitted_at_millis.saturating_sub(facts.started_at_millis) < floor_millis
    {
        return AbuseVerdict::SilentReject;
    }
    let min_intake = scoped
        .iter()
        .filter_map(|row| match &row.rule {
            AbuseRule::RequiredIntake { min_chars } => Some(min_chars.get()),
            _ => None,
        })
        .max();
    if let Some(min_chars) = min_intake
        && facts.intake_chars < usize::from(min_chars)
    {
        return AbuseVerdict::PromptCorrection {
            field: "intake",
            message: format!("please tell the host a little more — at least {min_chars} characters"),
        };
    }
    if let Some(verdict) = judge_email(&scoped, facts) {
        return verdict;
    }
    if request == EvaluatedRequest::All
        && let Some((max_active_per_session, _)) = hold_rate_knobs(rows, &facts.page_ref, event_type)
        && facts.active_holds_for_session >= max_active_per_session
    {
        return AbuseVerdict::RateLimited { retry_after_secs: RATE_WINDOW_SECS };
    }
    if matches!(request, EvaluatedRequest::All | EvaluatedRequest::Book)
        && facts.email_given
        && let Some((_, max_active_future_per_email)) = book_rate_knobs(rows, &facts.page_ref, event_type)
        && facts.active_future_bookings_for_email >= max_active_future_per_email
    {
        return AbuseVerdict::PromptCorrection {
            field: "email",
            message: "this address already holds the maximum active upcoming bookings — cancel one or let it pass first"
                .to_owned(),
        };
    }
    AbuseVerdict::Allow
}

/// The address checks: prompts, never a hard block. A check runs when any row in scope enables it; each count is
/// the lowest any row names (the strictest wins); with no address row every check is off.
fn judge_email(scoped: &[&ScopedRule], facts: &RequestFacts) -> Option<AbuseVerdict> {
    let (mut check_syntax, mut check_mx, mut check_disposable) = (false, false, false);
    let (mut prompt_at, mut quarantine_at) = (u8::MAX, u8::MAX);
    let mut quarantine_enabled = false;
    for row in scoped {
        match &row.rule {
            AbuseRule::EmailPromptToCorrect {
                check_syntax: syntax,
                check_mx: mx,
                check_disposable_domain: disposable,
                prompt_at_failed_checks,
                quarantine_at_failed_checks,
            } => {
                check_syntax |= syntax;
                check_mx |= mx;
                check_disposable |= disposable;
                prompt_at = prompt_at.min(prompt_at_failed_checks.get());
                quarantine_at = quarantine_at.min(quarantine_at_failed_checks.get());
            }
            AbuseRule::QuarantineBorderline => quarantine_enabled = true,
            _ => {}
        }
    }
    let evidence = facts.email?;
    let negatives = u8::from(check_syntax && !evidence.syntax_valid)
        + u8::from(check_mx && evidence.mx_present == Some(false))
        + u8::from(check_disposable && evidence.disposable_domain);
    let quarantine_count_met = negatives >= quarantine_at;
    if quarantine_count_met && quarantine_enabled {
        return Some(AbuseVerdict::Quarantine {
            reason: "booking contact evidence failed several independent checks".to_owned(),
        });
    }
    // With no quarantine row, a met quarantine count prompts instead.
    if !(quarantine_count_met || negatives >= prompt_at) {
        return None;
    }
    let message = if negatives >= 2 {
        "that email address needs a second look — please correct it"
    } else if check_syntax && !evidence.syntax_valid {
        "that email address does not look complete — please check it"
    } else if check_mx && evidence.mx_present == Some(false) {
        "that email domain does not accept mail — please check for typos"
    } else {
        "please use a permanent email address so the host can reach you"
    };
    Some(AbuseVerdict::PromptCorrection { field: "email", message: message.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(event_type: Option<&str>) -> RuleScope {
        RuleScope { page_ref: "page-1".to_owned(), event_type: event_type.map(str::to_owned) }
    }

    fn non_zero(value: u64) -> NonZeroU64 {
        NonZeroU64::new(value).unwrap()
    }

    fn numbers() -> AbuseOwnerNumbers {
        AbuseOwnerNumbers {
            min_intake_chars: NonZeroU16::new(10).unwrap(),
            normal_notice_secs: non_zero(3_600),
            high_value_notice_secs: non_zero(7_200),
            min_submit_millis: non_zero(1_500),
            slot_list_per_minute_per_ip: NonZeroU32::new(30).unwrap(),
            slot_list_cache_ttl_secs: non_zero(60),
            book_per_minute_per_ip: NonZeroU32::new(5).unwrap(),
            max_active_future_per_email: 2,
            max_active_holds_per_session: 1,
            hold_per_minute_per_ip: NonZeroU32::new(10).unwrap(),
            tentative_confirm_ttl_secs: non_zero(900),
        }
    }

    fn facts() -> RequestFacts {
        RequestFacts {
            page_ref: "page-1".to_owned(),
            event_type: Some("intro".to_owned()),
            email_given: true,
            started_at_millis: 0,
            submitted_at_millis: 10_000,
            honeypot_nonempty: false,
            intake_chars: 40,
            active_future_bookings_for_email: 0,
            active_holds_for_session: 0,
            email: Some(EmailEvidence { syntax_valid: true, mx_present: Some(true), disposable_domain: false }),
        }
    }

    fn seeded() -> Vec<ScopedRule> {
        seed_rule_rows(&scope(None), &numbers()).unwrap()
    }

    #[test]
    fn the_ten_forms_are_seeded_in_order_and_each_forms_rule_refuses() {
        let tags: Vec<&str> = seeded().iter().map(|row| rule_form_tag(&row.rule)).collect();
        assert_eq!(tags.len(), 10);
        assert_eq!(tags[0], "required-intake");
        assert_eq!(tags[9], "tentative-confirm-link-reserve");
        let mut loose = numbers();
        loose.normal_notice_secs = non_zero(9_000);
        assert!(seed_rule_rows(&scope(None), &loose).is_err());
        let mut no_booking = numbers();
        no_booking.max_active_future_per_email = 0;
        assert!(seed_rule_rows(&scope(None), &no_booking).is_err());
        let mut two_holds = numbers();
        two_holds.max_active_holds_per_session = 2;
        assert!(seed_rule_rows(&scope(None), &two_holds).is_err());
        // A stored row of two holds stands; only a new one is refused.
        assert!(validate_stored_rule(&AbuseRule::HoldRate { max_active_per_session: 2, per_minute_per_ip: NonZeroU32::MIN }).is_ok());
        assert!(validate_stored_rule(&AbuseRule::EmailPromptToCorrect {
            check_syntax: true,
            check_mx: true,
            check_disposable_domain: true,
            prompt_at_failed_checks: NonZeroU8::new(3).unwrap(),
            quarantine_at_failed_checks: NonZeroU8::new(2).unwrap(),
        })
        .is_err());
    }

    #[test]
    fn an_event_types_notice_row_wins_over_the_page_wide_one() {
        let mut rows = seeded();
        assert_eq!(effective_minimum_notice_secs(&rows, "page-1", "intro"), Some(3_600));
        rows.push(ScopedRule {
            scope: scope(Some("intro")),
            rule: AbuseRule::MinimumNotice { normal_secs: non_zero(60), high_value_secs: non_zero(60) },
        });
        assert_eq!(effective_minimum_notice_secs(&rows, "page-1", "intro"), Some(60));
        assert_eq!(effective_minimum_notice_secs(&rows, "page-1", "other"), Some(3_600));
        assert_eq!(effective_minimum_notice_secs(&rows, "page-2", "intro"), None);
    }

    #[test]
    fn knobs_take_the_strictest_row_in_scope() {
        let mut rows = seeded();
        rows.push(ScopedRule {
            scope: scope(Some("intro")),
            rule: AbuseRule::BookRate { per_minute_per_ip: NonZeroU32::new(9).unwrap(), max_active_future_per_email: 1 },
        });
        assert_eq!(book_rate_knobs(&rows, "page-1", Some("intro")), Some((NonZeroU32::new(5).unwrap(), 1)));
        assert_eq!(book_rate_knobs(&rows, "page-1", Some("other")), Some((NonZeroU32::new(5).unwrap(), 2)));
        assert_eq!(slot_list_rate_knobs(&rows, "page-1", None), Some((NonZeroU32::new(30).unwrap(), non_zero(60))));
        assert_eq!(hold_rate_knobs(&[], "page-1", None), None);
    }

    #[test]
    fn a_honeypot_or_a_fast_submit_is_a_silent_reject_only_when_a_row_arms_it() {
        let mut bot = facts();
        bot.honeypot_nonempty = true;
        assert_eq!(evaluate_request(&seeded(), &bot, EvaluatedRequest::Book), AbuseVerdict::SilentReject);
        assert_eq!(evaluate_request(&[], &bot, EvaluatedRequest::Book), AbuseVerdict::Allow);
        let mut fast = facts();
        fast.submitted_at_millis = 1_499;
        assert_eq!(evaluate_request(&seeded(), &fast, EvaluatedRequest::Book), AbuseVerdict::SilentReject);
    }

    #[test]
    fn short_intake_and_failed_address_checks_prompt_and_two_failures_with_quarantine_ask_the_host() {
        let mut short = facts();
        short.intake_chars = 9;
        assert!(matches!(evaluate_request(&seeded(), &short, EvaluatedRequest::Book), AbuseVerdict::PromptCorrection { field: "intake", .. }));
        let mut one_failure = facts();
        one_failure.email = Some(EmailEvidence { syntax_valid: true, mx_present: Some(false), disposable_domain: false });
        let AbuseVerdict::PromptCorrection { field, message } = evaluate_request(&seeded(), &one_failure, EvaluatedRequest::Book) else {
            panic!("a prompt was expected");
        };
        assert_eq!((field, message.contains("does not accept mail")), ("email", true));
        let mut two_failures = facts();
        two_failures.email = Some(EmailEvidence { syntax_valid: false, mx_present: Some(false), disposable_domain: false });
        assert!(matches!(evaluate_request(&seeded(), &two_failures, EvaluatedRequest::Book), AbuseVerdict::Quarantine { .. }));
        // With no quarantine row a met quarantine count prompts instead.
        let no_quarantine: Vec<ScopedRule> = seeded().into_iter().filter(|row| row.rule != AbuseRule::QuarantineBorderline).collect();
        assert!(matches!(evaluate_request(&no_quarantine, &two_failures, EvaluatedRequest::Book), AbuseVerdict::PromptCorrection { field: "email", .. }));
        // An unknown MX reading is no signal.
        let mut unknown = facts();
        unknown.email = Some(EmailEvidence { syntax_valid: true, mx_present: None, disposable_domain: false });
        assert_eq!(evaluate_request(&seeded(), &unknown, EvaluatedRequest::Book), AbuseVerdict::Allow);
    }

    #[test]
    fn the_hold_cap_binds_the_whole_evaluation_and_the_address_cap_a_confirm() {
        let mut squatter = facts();
        squatter.active_holds_for_session = 1;
        assert_eq!(evaluate_request(&seeded(), &squatter, EvaluatedRequest::All), AbuseVerdict::RateLimited { retry_after_secs: 60 });
        assert_eq!(evaluate_request(&seeded(), &squatter, EvaluatedRequest::Book), AbuseVerdict::Allow);
        let mut busy_address = facts();
        busy_address.active_future_bookings_for_email = 2;
        assert!(matches!(evaluate_request(&seeded(), &busy_address, EvaluatedRequest::Book), AbuseVerdict::PromptCorrection { field: "email", .. }));
        busy_address.email_given = false;
        assert_eq!(evaluate_request(&seeded(), &busy_address, EvaluatedRequest::Book), AbuseVerdict::Allow);
    }

    #[test]
    fn a_move_by_token_and_a_hold_read_no_form_evidence() {
        let mut bot = facts();
        bot.honeypot_nonempty = true;
        bot.intake_chars = 0;
        assert_eq!(evaluate_request(&seeded(), &bot, EvaluatedRequest::Amend), AbuseVerdict::Allow);
        assert_eq!(evaluate_request(&seeded(), &bot, EvaluatedRequest::Hold), AbuseVerdict::Allow);
        assert_eq!(evaluate_request(&seeded(), &bot, EvaluatedRequest::SlotList), AbuseVerdict::Allow);
    }
}
