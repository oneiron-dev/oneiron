// PORTED FROM crates/oneiron-records/src/booking/deposit.rs and crates/oneiron/src/booking/deposit.rs @ fc850abbb26
//! A deposit's terms on an event type, their rules, and what a visitor's cancel gives back.

use serde::{Deserialize, Serialize};

use crate::event_type::MAX_BOOKING_WINDOW_SECS;

/// Today's notice before the start under which a visitor's cancel gets the whole deposit back.
pub const DEFAULT_DEPOSIT_FULL_REFUND_NOTICE_SECS: u64 = 24 * 3_600;

/// The largest deposit, in the currency's smallest unit.
pub const MAX_DEPOSIT_AMOUNT_MINOR: u64 = 99_999_999;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepositTerms {
    pub amount_minor: u64,
    /// Three lowercase ISO 4217 letters.
    pub currency: String,
    #[serde(default)]
    pub refund: DepositRefundRule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepositRefundRule {
    #[serde(default = "default_full_refund_notice_secs")]
    pub full_refund_notice_secs: u64,
    #[serde(default)]
    pub late_cancel_refund_percent: u8,
}

const fn default_full_refund_notice_secs() -> u64 {
    DEFAULT_DEPOSIT_FULL_REFUND_NOTICE_SECS
}

impl Default for DepositRefundRule {
    fn default() -> Self {
        Self { full_refund_notice_secs: DEFAULT_DEPOSIT_FULL_REFUND_NOTICE_SECS, late_cancel_refund_percent: 0 }
    }
}

impl DepositTerms {
    /// The first rule the terms break, in the old order.
    #[must_use]
    pub fn defect(&self) -> Option<&'static str> {
        if self.amount_minor == 0 || self.amount_minor > MAX_DEPOSIT_AMOUNT_MINOR {
            return Some("booking deposit amount_minor must be 1 to 99999999 in the currency's smallest unit");
        }
        if self.currency.len() != 3 || !self.currency.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return Some("booking deposit currency must be three lowercase ISO 4217 letters");
        }
        if self.refund.full_refund_notice_secs > MAX_BOOKING_WINDOW_SECS {
            return Some("booking deposit full_refund_notice_secs must be at most 366 days");
        }
        if self.refund.late_cancel_refund_percent > 100 {
            return Some("booking deposit late_cancel_refund_percent must be 0 to 100");
        }
        None
    }

    /// What a visitor's cancel at `cancelled_at` gives back of a booking starting at `start_utc`: all of it when
    /// cancelled before the start by at least the notice, else the late share (never above the amount).
    #[must_use]
    pub fn visitor_cancel_refund_minor(&self, start_utc: u64, cancelled_at: u64) -> u64 {
        let notice = self.refund.full_refund_notice_secs;
        if cancelled_at < start_utc && start_utc - cancelled_at >= notice {
            return self.amount_minor;
        }
        let percent = u128::from(self.refund.late_cancel_refund_percent.min(100));
        u64::try_from(u128::from(self.amount_minor) * percent / 100).unwrap_or(self.amount_minor)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn terms(amount_minor: u64, percent: u8) -> DepositTerms {
        DepositTerms {
            amount_minor,
            currency: "eur".to_owned(),
            refund: DepositRefundRule { full_refund_notice_secs: 3_600, late_cancel_refund_percent: percent },
        }
    }

    #[test]
    fn the_terms_rules_refuse_in_the_old_order() {
        assert!(terms(0, 0).defect().unwrap().contains("amount_minor"));
        assert!(terms(MAX_DEPOSIT_AMOUNT_MINOR + 1, 0).defect().unwrap().contains("amount_minor"));
        let mut upper = terms(500, 0);
        upper.currency = "EUR".to_owned();
        assert!(upper.defect().unwrap().contains("currency"));
        let mut far = terms(500, 0);
        far.refund.full_refund_notice_secs = MAX_BOOKING_WINDOW_SECS + 1;
        assert!(far.defect().unwrap().contains("366 days"));
        assert!(terms(500, 101).defect().unwrap().contains("percent"));
        assert_eq!(terms(500, 100).defect(), None);
    }

    #[test]
    fn a_cancel_at_the_notice_gets_all_and_one_second_later_the_late_share() {
        let terms = terms(1_000, 25);
        assert_eq!(
            terms.visitor_cancel_refund_minor(10_000, 10_000 - 3_600),
            1_000
        );
        assert_eq!(
            terms.visitor_cancel_refund_minor(10_000, 10_000 - 3_599),
            250
        );
        assert_eq!(terms.visitor_cancel_refund_minor(10_000, 20_000), 250);
    }

    proptest! {
        /// BOOK-I4, for one row: what a visitor's cancel gives back never passes what came in.
        #[test]
        fn a_visitor_cancel_never_gives_back_more_than_the_deposit(
            amount in 1u64..=MAX_DEPOSIT_AMOUNT_MINOR, percent in 0u8..=255, start in 0u64..1_000_000, at in 0u64..1_000_000,
        ) {
            let mut terms = terms(amount, 0);
            terms.refund.late_cancel_refund_percent = percent;
            prop_assert!(terms.visitor_cancel_refund_minor(start, at) <= amount);
        }
    }
}
