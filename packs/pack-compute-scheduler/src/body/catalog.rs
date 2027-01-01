//! What the Owner enrols: accounts, policies, buckets of credit and the rules by which they are drawn. Each is an act
//! of the Owner in person. A row is written over the version the Owner saw, or where none stood.

use super::{Cut, Entry, not_found, refuse, stale, written};
use crate::PACK;
use crate::forms::seen::{
    AccountBindArgs, BucketEnrollArgs, DrawRulePutArgs, PolicyPutArgs, PolicyRevokeArgs,
    ProviderDrainArgs,
};
use crate::forms::stored::{self, ANY_SKU, Kept};
use crate::forms::{
    AccountRow, BillUnit, BillUnitClass, BoxUsageRow, CreditBucketRow, DomainRow, DomainStatus,
    DrawRuleRow, FundingPolicyRow, FundingTier, MeterSource, Revision, UnknownRow, VolumePhase,
    VolumeUsageRow, kit::whole,
};
use crate::names::{unit, verb, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Row};

/// The longest label an account is shown by.
pub(super) const LABEL_MAX: usize = 64;
/// How many ends of a lease there are: an opt-in names one of them by its place.
const TERMINATIONS: u8 = 3;

fn bad(why: &str) -> Refusal {
    refuse(words::BAD_FORM, why)
}

fn must(holds: bool, why: &str) -> Result<(), Refusal> {
    holds.then_some(()).ok_or_else(|| bad(why))
}

/// The row is the one the caller saw, or none stands where he saw none.
fn as_seen(row: Option<&Row>, expected: Option<Id>, what: &str) -> Result<(), Refusal> {
    (row.map(Row::version) == expected)
        .then_some(())
        .ok_or_else(|| stale(what))
}

/// Whether the unit is one that credit of this sort, or cash, is counted in. A name alone proves no class.
pub(super) fn unit_fits(tier: &FundingTier, of: &BillUnit) -> bool {
    let cash = matches!(tier, FundingTier::OnDemandCash { .. });
    match of.class {
        BillUnitClass::Cash => cash && of.name == unit::USD_CENT,
        BillUnitClass::Credit => !cash && [unit::USD_MICRO, unit::JPY_MICRO].contains(&of.name),
        BillUnitClass::ComputeSeconds => !cash && of.name == unit::SECOND,
    }
}

impl Entry<'_> {
    pub(super) fn bind_account(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: AccountBindArgs = self.args()?;
        must(
            whole::text(&a.label, LABEL_MAX).is_some(),
            "the label is empty, too long or holds a control character",
        )?;
        must(a.provider != PACK, "the scheduler is no provider")?;
        must(
            a.termination_optin.iter().all(|tag| *tag < TERMINATIONS),
            "an end the Owner allows is named by its place in the form",
        )?;
        let key = stored::account(&a.provider, &a.account);
        let before = self.find::<AccountRow>(&key, Cut::Inside);
        if before.is_none() && self.view.get(&key).is_some() {
            return Err(refuse(
                words::BUSY,
                "the account is enrolled at another place",
            ));
        }
        as_seen(
            before.as_ref().map(|(row, _)| row),
            a.expected,
            "the account",
        )?;
        let row = AccountRow {
            provider: a.provider,
            provider_pin: a.provider_pin,
            account: a.account,
            workspace: a.workspace,
            project: a.project,
            label: a.label,
            billing_domain: a.billing_domain,
            storage_domain: a.storage_domain,
            quota_domain: a.quota_domain,
            provider_binding_commit: a.provider_binding_commit,
            trust: a.trust,
            data_classes: a.data_classes,
            egress: a.egress,
            regions: a.regions,
            max_open: a.max_open,
            exclusive: a.exclusive,
            termination_optin: a.termination_optin,
            enabled_for_create: a.enabled_for_create,
            epoch: before
                .as_ref()
                .map_or(1, |(_, old)| old.epoch.saturating_add(1)),
        };
        let mut batch = row.over(self.cx.place, before.as_ref().map(|(row, _)| row));
        let mut domains = vec![row.billing_domain, row.storage_domain, row.quota_domain];
        domains.sort();
        domains.dedup();
        for domain in domains {
            batch = batch.and(self.open_domain(domain)?);
        }
        // Its meter is read from now on, by a firing that arms the next one.
        let said = written(row.account, words::RECORDED, batch);
        Ok(said.arming(verb::METER_ACCOUNT, row.row_key(), self.cx.at))
    }

    /// A shared balance, quota or cap that stood closed opens again with the account the Owner binds: nothing else
    /// takes a quarantine back.
    fn open_domain(&self, domain: Id) -> Result<Batch, Refusal> {
        let before = self.find::<DomainRow>(&stored::domain(&domain), Cut::Inside);
        let Some((row, old)) = before else {
            if self.view.get(&stored::domain(&domain)).is_some() {
                return Err(refuse(
                    words::BUSY,
                    "what the account shares is enrolled at another place",
                ));
            }
            let new = DomainRow {
                domain,
                epoch: 1,
                latest_inventory: domain,
                locked_by: None,
                status: DomainStatus::Open,
            };
            return Ok(new.over(self.cx.place, None));
        };
        if old.status == DomainStatus::Open {
            return Ok(Batch::new());
        }
        let opened = DomainRow {
            epoch: old.epoch.saturating_add(1),
            status: DomainStatus::Open,
            ..old
        };
        Ok(opened.over(row.place, Some(&row)))
    }

    pub(super) fn put_policy(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: PolicyPutArgs = self.args()?;
        must(
            a.end_all_floor <= a.stop_new_floor,
            "the floor that ends every lease lies above the one that stops new ones",
        )?;
        must(
            a.cash_allowed || a.cash_cap == 0,
            "a policy without cash names no cap for it",
        )?;
        must(
            a.max_age_ms > 0 && a.max_span_ms > 0 && a.guard_interval_ms > 0 && a.max_idle_ms > 0,
            "an age, a span, a guard's interval or an idle time of 0 allows nothing",
        )?;
        let row = FundingPolicyRow {
            id: a.policy,
            epoch: a.epoch,
            enabled: a.enabled,
            cash_allowed: a.cash_allowed,
            cash_cap: a.cash_cap,
            per_act_max: a.per_act_max,
            stop_new_floor: a.stop_new_floor,
            end_all_floor: a.end_all_floor,
            max_age_ms: a.max_age_ms,
            max_lag_ms: a.max_lag_ms,
            margin_ms: a.margin_ms,
            max_span_ms: a.max_span_ms,
            guard_interval_ms: a.guard_interval_ms,
            teardown_ms_max: a.teardown_ms_max,
            skew_ms: a.skew_ms,
            max_idle_ms: a.max_idle_ms,
            max_warm_idle: a.max_warm_idle,
            volume_cap_bytes: a.volume_cap_bytes,
            stale_volume_ms: a.stale_volume_ms,
        };
        // An epoch is written once: what an offer was made under never changes beneath it.
        let of_it = self
            .view
            .scan(&FundingPolicyRow::KIND, &a.policy.to_stored());
        let epochs = of_it
            .iter()
            .filter_map(|(_, row)| FundingPolicyRow::of(row));
        if epochs.map(|old| old.epoch).max() >= Some(a.epoch) {
            return Err(stale("the policy"));
        }
        Ok(written(
            a.policy,
            words::RECORDED,
            row.over(self.cx.place, None),
        ))
    }

    pub(super) fn revoke_policy(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: PolicyRevokeArgs = self.args()?;
        let (row, old) = self
            .find::<FundingPolicyRow>(&a.policy_rev.row, Cut::Inside)
            .filter(|(_, policy)| policy.id == a.policy)
            .ok_or_else(|| not_found("policy"))?;
        as_seen(Some(&row), Some(a.policy_rev.version), "the policy")?;
        let off = FundingPolicyRow {
            enabled: false,
            ..old
        };
        Ok(written(
            a.policy,
            words::RECORDED,
            off.over(row.place, Some(&row)),
        ))
    }

    /// The row a revision names, as it was seen.
    fn seen_so<T: Kept>(&self, seen: &Revision, what: &str) -> Result<T, Refusal> {
        let found = self.find::<T>(&seen.row, Cut::Around(&self.cx.place));
        let (row, form) = found.ok_or_else(|| not_found(what))?;
        as_seen(Some(&row), Some(seen.version), what)?;
        Ok(form)
    }

    pub(super) fn enroll_bucket(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: BucketEnrollArgs = self.args()?;
        let account: AccountRow = self.seen_so(&a.account_rev, "account")?;
        let policy: FundingPolicyRow = self.seen_so(&a.policy, "policy")?;
        let of_it = account.provider == a.provider
            && account.account == a.account
            && account.billing_domain == a.billing_domain;
        must(
            of_it,
            "the bucket is of another account than the one it names",
        )?;
        must(policy.enabled, "the policy is revoked")?;
        let key = stored::bucket(&a.bucket, &a.period);
        let before = self.find::<CreditBucketRow>(&key, Cut::Inside);
        as_seen(
            before.as_ref().map(|(row, _)| row),
            a.expected,
            "the bucket",
        )?;
        let row = CreditBucketRow {
            bucket: a.bucket,
            period: a.period,
            place: self.cx.place,
            provider: a.provider,
            account: a.account,
            billing_domain: a.billing_domain,
            tier: a.funding,
            pay: a.pay,
            granted: a.granted,
            attested_at: self.cx.at,
            opens_at: a.opens_at,
            closes_at: a.closes_at,
            chain: a.chain,
            drain_order: a.drain_order,
            owner_pref: a.owner_pref,
            meter: a.meter,
            settle: a.settle,
            sku_policy: a.sku_policy,
            owner_attests: a.owner_attests,
            policy: a.policy,
            account_rev: a.account_rev,
            epoch: before
                .as_ref()
                .map_or(1, |(_, old)| old.epoch.saturating_add(1)),
        };
        check_bucket(&row, &account, &policy)?;
        self.check_beside(&row)?;
        let batch = row.over(self.cx.place, before.as_ref().map(|(row, _)| row));
        Ok(written(row.bucket, words::RECORDED, batch))
    }

    /// The tranches of one balance are drawn through one line, and a line pays for one balance alone: else two books
    /// would each count the same credit as their own.
    fn check_beside(&self, new: &CreditBucketRow) -> Result<(), Refusal> {
        let Some(pay) = &new.pay else {
            return Ok(());
        };
        let key = new.row_key();
        let others = self.view.scan(&CreditBucketRow::KIND, &[]).into_iter();
        let others = others
            .filter_map(|(at, row)| (at != key.key).then(|| CreditBucketRow::of(&row)).flatten());
        for other in others {
            let Some(theirs) = &other.pay else { continue };
            // Amounts of two units have no sum: a balance that credit and cash are both drawn on counts neither.
            let one_balance = other.billing_domain == new.billing_domain;
            if one_balance != (theirs.line == pay.line) || (one_balance && theirs != pay) {
                return Err(refuse(
                    words::LINE_MISMATCH,
                    "one balance is drawn through one line, and a line pays for one balance",
                ));
            }
            let at_once = other.opens_at < new.closes_at && new.opens_at < other.closes_at;
            if other.chain == new.chain
                && (!one_balance || (at_once && other.drain_order == new.drain_order))
            {
                return Err(bad(
                    "a chain is one balance, and each tranche has its own place in it",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn put_draw_rule(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: DrawRulePutArgs = self.args()?;
        must(
            a.revoked || a.expires > self.cx.at,
            "the rule is over before it stands",
        )?;
        let here = self.all::<CreditBucketRow>(&[], Cut::Around(&self.cx.place));
        for named in &a.buckets {
            let mut of_it = here
                .iter()
                .map(|(_, b)| b)
                .filter(|b| names(b, named))
                .peekable();
            if of_it.peek().is_none() {
                return Err(not_found("bucket"));
            }
            if of_it.any(|b| matches!(b.tier, FundingTier::OnDemandCash { .. })) {
                return Err(refuse(
                    words::CASH_POSSIBLE,
                    "a draw rule names credit, never cash",
                ));
            }
        }
        let before =
            self.find::<DrawRuleRow>(&stored::draw_rule(&self.cx.place, &a.subject), Cut::Inside);
        as_seen(
            before.as_ref().map(|(row, _)| row),
            a.expected,
            "the draw rule",
        )?;
        let row = DrawRuleRow {
            id: a.rule,
            place: self.cx.place,
            subject: a.subject,
            buckets: a.buckets,
            per_act_max: a.per_act_max,
            classes: a.classes,
            regions: a.regions,
            allow_owned: a.allow_owned,
            expires: a.expires,
            revoked: a.revoked,
        };
        let batch = row.over(self.cx.place, before.as_ref().map(|(row, _)| row));
        Ok(written(a.rule, words::RECORDED, batch))
    }

    /// No account of the provider takes a new create. What stands there ends in its time; the answer says whether
    /// anything does.
    pub(super) fn drain_provider(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: ProviderDrainArgs = self.args()?;
        let accounts = self.all::<AccountRow>(a.provider.as_str().as_bytes(), Cut::Inside);
        let mut batch = Batch::new();
        for (row, old) in accounts {
            if old.provider != a.provider || !old.enabled_for_create {
                continue;
            }
            let off = AccountRow {
                enabled_for_create: false,
                epoch: old.epoch.saturating_add(1),
                ..old
            };
            batch = batch.and(off.over(row.place, Some(&row)));
        }
        let about = stored::about_provider(&a.provider);
        let word = if self.stands_of(&a.provider) {
            words::BUSY
        } else {
            words::DONE
        };
        Ok(written(about, word, batch))
    }

    /// Anything of the provider may stand, or be unpaid: its pack is needed to end it.
    pub(super) fn stands_of(&self, provider: &Name) -> bool {
        let boxes = self.all::<BoxUsageRow>(&[], Cut::Inside);
        let volumes = self.all::<VolumeUsageRow>(&[], Cut::Inside);
        let unknown = self.all::<UnknownRow>(&[], Cut::Inside);
        boxes
            .iter()
            .any(|(_, b)| b.provider == *provider && b.closed.is_none())
            || (volumes.iter())
                .any(|(_, v)| v.provider == *provider && v.phase != VolumePhase::Gone)
            || unknown.iter().any(|(_, u)| u.provider == *provider)
    }
}

/// Whether a rule that names this id names the bucket: by its own id or by its chain's.
pub(crate) fn names(bucket: &CreditBucketRow, id: &Id) -> bool {
    bucket.bucket == *id || bucket.chain == *id
}

/// What holds of one bucket by itself.
fn check_bucket(
    row: &CreditBucketRow,
    account: &AccountRow,
    policy: &FundingPolicyRow,
) -> Result<(), Refusal> {
    must(
        row.opens_at < row.closes_at,
        "the bucket closes before it opens",
    )?;
    must(row.drain_order >= 1, "the order of drawing counts from 1")?;
    let ends = match &row.tier {
        FundingTier::GrantPool { period_end } | FundingTier::FreeMonthly { period_end, .. } => {
            Some(*period_end)
        }
        FundingTier::PromoGrant { expires_at, .. } => Some(*expires_at),
        _ => None,
    };
    must(
        ends.is_none_or(|end| row.closes_at <= end),
        "the bucket is open after its credit ended",
    )?;
    match (&row.tier, &row.pay) {
        (FundingTier::FreeLocal, None) => {}
        (FundingTier::FreeLocal, Some(_)) | (_, None) => {
            return Err(bad(
                "an owned machine is paid from no line, and everything else from one",
            ));
        }
        (tier, Some(pay)) if !unit_fits(tier, &pay.unit) => {
            return Err(refuse(
                words::LINE_MISMATCH,
                "the line's unit is not one this credit is counted in",
            ));
        }
        _ => {}
    }
    if let FundingTier::PromoGrant { sku_policy, .. } = &row.tier {
        must(
            *sku_policy == row.sku_policy,
            "the grant and the bucket name two sorts of use",
        )?;
    }
    if let FundingTier::PrepaidCredit {
        auto_top_up_must_be_off,
    } = row.tier
    {
        must(
            auto_top_up_must_be_off,
            "prepaid credit that tops itself up is cash",
        )?;
    }
    if let FundingTier::OnDemandCash { .. } = row.tier {
        must(policy.cash_allowed, "the policy allows no cash")?;
        must(row.sku_policy == ANY_SKU, "cash is bound to no sort of use")?;
    }
    // With nobody to read a meter, the count is right only while nobody else draws.
    if row.meter == MeterSource::Attested {
        must(
            account.exclusive,
            "a balance the Owner attests is of an account only this vault uses",
        )?;
    }
    Ok(())
}
