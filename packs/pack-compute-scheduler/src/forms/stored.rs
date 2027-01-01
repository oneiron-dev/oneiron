//! Where each row stands. A key is made here and nowhere else, so that a host that reads a row finds the one this
//! pack wrote.

use super::rent::ComputeOffer;
use super::{
    AccountRow, AttemptKey, BoxUsageRow, BucketSnapshotRow, CashYesRow, CreditBucketRow, DenialAt,
    DomainRow, DrawRuleRow, ExecRow, FundingPolicyRow, LeaseRow, LeaseStateRow, MeterFailRow,
    NoticeRow, PermitRow, Revision, RouteRow, UnknownRow, VolumeUsageRow, encode,
};
use crate::names::kind;
use crate::purposes::SCOPE;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, KEY_PART, Row, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The `sku_policy` of a bucket that any class may draw on.
pub const ANY_SKU: Name = crate::names::PACK_COMPUTE;

/// What the vault's tag at every provider is made from: one value for all accounts of one world, and no secret.
pub fn vault_scope(place: &Place) -> Id {
    Id::of(SCOPE, &[&place.world.to_stored()])
}

/// What stands for a provider in an answer that names an id.
pub fn about_provider(provider: &Name) -> Id {
    Id::of(SCOPE, &[b"provider", provider.as_str().as_bytes()])
}

/// A stored row of this pack: its kind, its key, and its bytes in the store's own form.
pub trait Kept: Serialize + DeserializeOwned {
    const KIND: Name;
    fn row_key(&self) -> RowKey;

    /// The row as it stands, when it is of this kind and reads whole.
    fn of(row: &Row) -> Option<Self> {
        let form = (row.kind == Self::KIND).then(|| row.read_in_form());
        form?.ok()
    }

    /// The row written at `place`. Plain data always has a form.
    fn draft(&self, place: Place) -> Draft {
        Draft::in_form(self.row_key(), Self::KIND, place, self).expect("a row is plain data")
    }

    /// The row at the version that was read.
    fn rev(&self, row: &Row) -> Revision {
        let (row, version) = (self.row_key(), row.version());
        Revision { row, version }
    }

    /// Writes the row over the one read, or where none stood.
    fn over(&self, place: Place, before: Option<&Row>) -> Batch {
        let is = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let batch = Batch::new().expect(self.row_key(), is);
        batch.put(self.draft(place))
    }

    /// Writes the row over the one read, where that one stands.
    fn again(&self, row: &Row) -> Batch {
        self.over(row.place, Some(row))
    }
}

/// Ids in a row, each of one length, then the free part when there is one: no two lists give one key.
fn ids(kind: Name, parts: &[&Id], rest: &[u8]) -> RowKey {
    let mut bytes: Vec<u8> = parts.iter().flat_map(|id| id.to_stored()).collect();
    if !rest.is_empty() {
        bytes.push(KEY_PART);
        bytes.extend_from_slice(rest);
    }
    RowKey::new(kind, bytes)
}

/// What stands for a provider's name in a key beside ids.
fn named(kind: Name, name: &Name, rest: &[u8]) -> RowKey {
    RowKey::new(kind, [name.as_str().as_bytes(), &[KEY_PART], rest].concat())
}

pub fn account(provider: &Name, account: &Id) -> RowKey {
    named(kind::ACCOUNT, provider, &account.to_stored())
}

pub fn policy(policy: &Id, epoch: u64) -> RowKey {
    ids(kind::POLICY, &[policy], &epoch.to_be_bytes())
}

pub fn bucket(bucket: &Id, period: &Id) -> RowKey {
    ids(kind::BUCKET, &[bucket, period], &[])
}

pub fn draw_rule(place: &Place, subject: &Id) -> RowKey {
    ids(kind::DRAW_RULE, &[subject], &encode(place))
}

/// In the order of their sequence, so that the last of a domain is the latest.
pub fn snapshot(billing_domain: &Id, sequence: u64) -> RowKey {
    ids(kind::SNAPSHOT, &[billing_domain], &sequence.to_be_bytes())
}

pub fn meter_fail(provider: &Name, account: &Id) -> RowKey {
    named(kind::METER_FAIL, provider, &account.to_stored())
}

pub fn domain(domain: &Id) -> RowKey {
    RowKey::by_id(kind::DOMAIN, *domain)
}

pub fn permit(key: &AttemptKey) -> RowKey {
    attempt(kind::PERMIT, key)
}

pub fn route(key: &AttemptKey) -> RowKey {
    attempt(kind::ROUTE, key)
}

pub fn cash_yes(key: &AttemptKey, round: u32) -> RowKey {
    let of = attempt(kind::CASH_YES, key);
    RowKey::new(of.table, [&of.key[..], &round.to_be_bytes()].concat())
}

/// The order, then the attempt, then the place: every attempt of one order stands together, the latest last.
fn attempt(kind: Name, key: &AttemptKey) -> RowKey {
    let rest = [&key.attempt.to_be_bytes()[..], &encode(&key.place)].concat();
    ids(kind, &[&key.order], &rest)
}

pub fn lease(lease: &Id) -> RowKey {
    RowKey::by_id(kind::LEASE, *lease)
}

/// Under the lease: its erase finds what goes with it by this beginning.
pub fn lease_state(lease: &Id) -> RowKey {
    ids(kind::LEASE_STATE, &[lease], b"state")
}

pub fn exec(lease: &Id, exec_id: &Id) -> RowKey {
    ids(kind::EXEC, &[lease], &exec_id.to_stored())
}

pub fn box_usage(create_key: &Id) -> RowKey {
    RowKey::by_id(kind::BOX_USAGE, *create_key)
}

pub fn volume_usage(storage_domain: &Id, id: &str, incarnation: &str) -> RowKey {
    thing(kind::VOLUME_USAGE, storage_domain, id, incarnation)
}

pub fn unknown(storage_domain: &Id, id: &str, incarnation: &str) -> RowKey {
    thing(kind::UNKNOWN, storage_domain, id, incarnation)
}

fn thing(kind: Name, domain: &Id, id: &str, incarnation: &str) -> RowKey {
    ids(kind, &[domain], &encode(&(id, incarnation)))
}

pub fn notice(about: &Id, word: &Name) -> RowKey {
    ids(kind::NOTICE, &[about], word.as_str().as_bytes())
}

/// What is of one account of one provider.
pub trait OfAccount {
    fn at(&self) -> (&Name, &Id);
}

macro_rules! of_account {
    ($($form:ty)+) => {$(
        impl OfAccount for $form {
            fn at(&self) -> (&Name, &Id) { (&self.provider, &self.account) }
        }
    )+};
}

of_account! {
    AccountRow CreditBucketRow BucketSnapshotRow MeterFailRow BoxUsageRow VolumeUsageRow UnknownRow
    ComputeOffer DenialAt
}

macro_rules! kept {
    ($($row:ty, $kind:expr, |$it:ident| $key:expr;)+) => {$(
        impl Kept for $row {
            const KIND: Name = $kind;
            fn row_key(&self) -> RowKey { let $it = self; $key }
        }
    )+};
}

kept! {
    AccountRow, kind::ACCOUNT, |r| account(&r.provider, &r.account);
    FundingPolicyRow, kind::POLICY, |r| policy(&r.id, r.epoch);
    CreditBucketRow, kind::BUCKET, |r| bucket(&r.bucket, &r.period);
    DrawRuleRow, kind::DRAW_RULE, |r| draw_rule(&r.place, &r.subject);
    BucketSnapshotRow, kind::SNAPSHOT, |r| snapshot(&r.billing_domain, r.sequence);
    MeterFailRow, kind::METER_FAIL, |r| meter_fail(&r.provider, &r.account);
    DomainRow, kind::DOMAIN, |r| domain(&r.domain);
    PermitRow, kind::PERMIT, |r| permit(&r.key);
    RouteRow, kind::ROUTE, |r| route(&r.key);
    CashYesRow, kind::CASH_YES, |r| cash_yes(&r.key, r.round);
    LeaseRow, kind::LEASE, |r| lease(&r.lease);
    LeaseStateRow, kind::LEASE_STATE, |r| lease_state(&r.lease);
    ExecRow, kind::EXEC, |r| exec(&r.lease, &r.exec_id);
    BoxUsageRow, kind::BOX_USAGE, |r| box_usage(&r.create_key);
    VolumeUsageRow, kind::VOLUME_USAGE, |r| {
        volume_usage(&r.storage_domain, &r.resource.id, &r.resource.incarnation)
    };
    UnknownRow, kind::UNKNOWN, |r| {
        unknown(&r.storage_domain, &r.resource.id, &r.resource.incarnation)
    };
    NoticeRow, kind::NOTICE, |r| notice(&r.about, &r.word);
}
