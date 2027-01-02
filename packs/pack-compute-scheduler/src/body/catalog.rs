//! What the Owner enrols: accounts, policies, buckets of credit and the rules by which they are drawn. Each is an act
//! of the Owner in person. A row is written over the version the Owner saw, or where none stood.

use super::book::Chain;
use super::{Cut, Entry, not_found, refuse, row_of, stale, written};
use crate::PACK;
use crate::forms::seen::{
    AccountBindArgs, BucketEnrollArgs, DrawRulePutArgs, PolicyPutArgs, PolicyRevokeArgs,
    ProviderDrainArgs,
};
use crate::forms::stored::{self, ANY_SKU, Kept};
use crate::forms::{
    AccountRow, BillUnit, BillUnitClass, BoxUsageRow, CreditBucketRow, DomainRow, DomainStatus,
    DrawRuleRow, FundingPolicyRow, FundingTier, MeterSource, OfAccount, PayerBinding, Revision,
    UnknownRow, VolumePhase, VolumeUsageRow, kit::whole,
};
use crate::names::{unit, verb, words};
use crate::offer::{credit_ends, is_cash};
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

/// Each of these holds, or the first that does not is what is wrong.
macro_rules! must {
    ($($holds:expr => $why:literal;)+) => {
        $(if !$holds {
            return Err(bad($why));
        })+
    };
}

/// The row is the one the caller saw, or none stands where he saw none.
fn as_seen(row: Option<&Row>, expected: Option<Id>, what: &str) -> Result<(), Refusal> {
    let same = row.map(Row::version) == expected;
    same.then_some(()).ok_or_else(|| stale(what))
}

/// Whether the unit is one that credit of this sort, or cash, is counted in. A name alone proves no class.
pub(super) fn unit_fits(tier: &FundingTier, of: &BillUnit) -> bool {
    let cash = is_cash(tier);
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
        must! {
            whole::text(&a.label, LABEL_MAX).is_some() =>
                "the label is empty, too long or holds a control character";
            a.provider != PACK => "the scheduler is no provider";
            a.termination_optin.iter().all(|tag| *tag < TERMINATIONS) =>
                "an end the Owner allows is named by its place in the form";
        }
        let key = stored::account(&a.provider, &a.account);
        let before = self.find::<AccountRow>(&key, Cut::Inside);
        if before.is_none() && self.view.get(&key).is_some() {
            let why = "the account is enrolled at another place";
            return Err(refuse(words::BUSY, why));
        }
        as_seen(row_of(&before), a.expected, "the account")?;
        let old = before.as_ref().map_or(0, |(_, old)| old.epoch);
        let row = made!(AccountRow: a => provider provider_pin account workspace project label billing_domain
            storage_domain quota_domain provider_binding_commit trust data_classes egress regions max_open exclusive
            termination_optin enabled_for_create; epoch: old.saturating_add(1));
        let mut batch = row.over(self.cx.place, row_of(&before));
        for domain in crate::permit::domains_of(&row) {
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
                let why = "what the account shares is enrolled at another place";
                return Err(refuse(words::BUSY, why));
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
        Ok(opened.again(&row))
    }

    pub(super) fn put_policy(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: PolicyPutArgs = self.args()?;
        must! {
            a.end_all_floor <= a.stop_new_floor =>
                "the floor that ends every lease lies above the one that stops new ones";
            a.cash_allowed || a.cash_cap == 0 => "a policy without cash names no cap for it";
            a.max_age_ms > 0 && a.max_span_ms > 0 && a.guard_interval_ms > 0 && a.max_idle_ms > 0 =>
                "an age, a span, a guard's interval or an idle time of 0 allows nothing";
        }
        let row = made!(FundingPolicyRow: a => epoch enabled cash_allowed cash_cap per_act_max stop_new_floor
            end_all_floor max_age_ms max_lag_ms margin_ms max_span_ms guard_interval_ms teardown_ms_max skew_ms
            max_idle_ms max_warm_idle volume_cap_bytes stale_volume_ms; id: a.policy);
        // An epoch is written once: what an offer was made under never changes beneath it.
        let of_it = (self.view).scan(&FundingPolicyRow::KIND, &a.policy.to_stored());
        let epochs = of_it
            .iter()
            .filter_map(|(_, row)| FundingPolicyRow::of(row));
        if epochs.map(|old| old.epoch).max() >= Some(a.epoch) {
            return Err(stale("the policy"));
        }
        let batch = row.over(self.cx.place, None);
        Ok(written(a.policy, words::RECORDED, batch))
    }

    pub(super) fn revoke_policy(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: PolicyRevokeArgs = self.args()?;
        let found = self.find::<FundingPolicyRow>(&a.policy_rev.row, Cut::Inside);
        let found = found.filter(|(_, policy)| policy.id == a.policy);
        let (row, old) = found.ok_or_else(|| not_found("policy"))?;
        as_seen(Some(&row), Some(a.policy_rev.version), "the policy")?;
        let off = FundingPolicyRow {
            enabled: false,
            ..old
        };
        Ok(written(a.policy, words::RECORDED, off.again(&row)))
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
        must! {
            account.at() == (&a.provider, &a.account) && account.billing_domain == a.billing_domain =>
                "the bucket is of another account than the one it names";
            policy.enabled => "the policy is revoked";
        }
        let key = stored::bucket(&a.bucket, &a.period);
        let before = self.find::<CreditBucketRow>(&key, Cut::Inside);
        as_seen(row_of(&before), a.expected, "the bucket")?;
        let old = before.as_ref().map_or(0, |(_, old)| old.epoch);
        let row = made!(CreditBucketRow: a => bucket period provider account billing_domain pay
            granted opens_at closes_at chain drain_order owner_pref meter settle sku_policy
            owner_attests policy account_rev;
            tier: a.funding.clone(), place: self.cx.place, attested_at: self.cx.at,
            epoch: old.saturating_add(1));
        check_bucket(&row, &account, &policy)?;
        self.check_beside(&row)?;
        let batch = row.over(self.cx.place, row_of(&before));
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
                let why = "one balance is drawn through one line, and a line pays for one balance";
                return Err(refuse(words::LINE_MISMATCH, why));
            }
            let at_once = other.opens_at < new.closes_at && new.opens_at < other.closes_at;
            if other.chain == new.chain
                && (!one_balance || (at_once && other.drain_order == new.drain_order))
            {
                let why = "a chain is one balance, and each tranche has its own place in it";
                return Err(bad(why));
            }
        }
        Ok(())
    }

    pub(super) fn put_draw_rule(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: DrawRulePutArgs = self.args()?;
        must! { a.revoked || a.expires > self.cx.at => "the rule is over before it stands"; }
        let here = self.all::<CreditBucketRow>(&[], Cut::Around(&self.cx.place));
        for named in &a.buckets {
            let of_it = here.iter().filter(|(_, one)| names(one, named));
            let mut of_it = of_it.map(|(_, one)| is_cash(&one.tier)).peekable();
            if of_it.peek().is_none() {
                return Err(not_found("bucket"));
            }
            if of_it.any(|cash| cash) {
                let why = "a draw rule names credit, never cash";
                return Err(refuse(words::CASH_POSSIBLE, why));
            }
        }
        let key = stored::draw_rule(&self.cx.place, &a.subject);
        let before = self.find::<DrawRuleRow>(&key, Cut::Inside);
        as_seen(row_of(&before), a.expected, "the draw rule")?;
        let row = made!(DrawRuleRow: a => subject buckets per_act_max classes regions allow_owned
            expires revoked;
            id: a.rule, place: self.cx.place);
        let batch = row.over(self.cx.place, row_of(&before));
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
            batch = batch.and(off.again(&row));
        }
        let about = stored::about_provider(&a.provider);
        let word = match self.stands_of(&a.provider, Cut::Inside) {
            true => words::BUSY,
            false => words::DONE,
        };
        Ok(written(about, word, batch))
    }

    /// Anything of the provider may stand, or be unpaid: its pack is needed to end it.
    pub(super) fn stands_of(&self, provider: &Name, cut: Cut<'_>) -> bool {
        let boxes = self.all::<BoxUsageRow>(&[], cut);
        let volumes = self.all::<VolumeUsageRow>(&[], cut);
        let unknown = self.all::<UnknownRow>(&[], cut);
        let boxes = boxes.iter().filter(|(_, one)| one.closed.is_none());
        let volumes = volumes
            .iter()
            .filter(|(_, one)| one.phase != VolumePhase::Gone);
        let all = boxes.map(|(_, one)| &one.provider);
        let all = all.chain(volumes.map(|(_, one)| &one.provider));
        let mut all = all.chain(unknown.iter().map(|(_, one)| &one.provider));
        all.any(|one| one == provider)
    }
}

/// Whether a rule that names this id names the bucket: by its own id or by its chain's.
fn names(bucket: &CreditBucketRow, id: &Id) -> bool {
    bucket.bucket == *id || bucket.chain == *id
}

/// Whether these ids name every tranche of the chain.
pub(super) fn names_all(chain: &Chain<'_>, ids: &[Id]) -> bool {
    let named = |bucket| ids.iter().any(|id| names(bucket, id));
    chain.tranches.iter().all(|(bucket, _)| named(bucket))
}

/// What holds of one bucket by itself.
fn check_bucket(
    row: &CreditBucketRow,
    account: &AccountRow,
    policy: &FundingPolicyRow,
) -> Result<(), Refusal> {
    let (cash, local) = (is_cash(&row.tier), row.tier == FundingTier::FreeLocal);
    let attests = &row.owner_attests;
    let (sort, top_up) = match &row.tier {
        FundingTier::PromoGrant { sku_policy, .. } => (Some(sku_policy), false),
        FundingTier::PrepaidCredit {
            auto_top_up_must_be_off: off,
        } => (None, !off),
        _ => (None, false),
    };
    must! {
        row.opens_at < row.closes_at => "the bucket closes before it opens";
        row.drain_order >= 1 => "the order of drawing counts from 1";
        credit_ends(&row.tier).is_none_or(|end| row.closes_at <= end) =>
            "the bucket is open after its credit ended";
        local == row.pay.is_none() =>
            "an owned machine is paid from no line, and everything else from one";
    }
    let counted = |pay: &PayerBinding| unit_fits(&row.tier, &pay.unit);
    if !row.pay.as_ref().is_none_or(counted) {
        let why = "the line's unit is not one this credit is counted in";
        return Err(refuse(words::LINE_MISMATCH, why));
    }
    // With nobody to read a meter, the count is right only while nobody else draws.
    let attested = row.meter == MeterSource::Attested;
    must! {
        sort.is_none_or(|sort| *sort == row.sku_policy) =>
            "the grant and the bucket name two sorts of use";
        !top_up => "prepaid credit that tops itself up is cash";
        !cash || policy.cash_allowed => "the policy allows no cash";
        !cash || row.sku_policy == ANY_SKU => "cash is bound to no sort of use";
        !attested || account.exclusive =>
            "a balance the Owner attests is of an account only this vault uses";
        !attested || cash || (attests.auto_top_up_off && attests.no_card_on_file) =>
            "the Owner attests that no card is on file and that nothing tops the credit up";
    }
    Ok(())
}
