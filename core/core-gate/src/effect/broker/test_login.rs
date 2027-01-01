use super::*;
use crate::call::tests::at;
use crate::tick::{CoreCommit, land};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected};
use core_secret::SecretValue;
use core_secret::broker::{Destination, Placement};
use core_secret::custody::{KIND_CUSTODY_RECORD, PutAsk, PutBy, take_back};
use core_secret::renewal::RenewalClient;

pub fn binding(host: &str, account: Id, purpose: Name) -> Binding {
    Binding {
        account,
        destination: Destination {
            host: host.into(),
            subdomains: false,
        },
        purpose,
    }
}

pub fn put(
    gate: &mut Gate,
    place: Place,
    binding: Binding,
    secret: &str,
    placement: Placement,
    ms: u64,
) -> CustodyRecord {
    let ask = PutAsk {
        place,
        bindings: vec![binding],
        placement,
        paid: false,
        by: PutBy::Owner(gate.first_person().unwrap().0),
        now: Moment(ms),
    };
    core_secret::custody::put(&mut gate.keystore, SecretValue::from_text(secret), ask)
        .unwrap()
        .record
}

// Exercise positional custody records as well as the current named form in named::tests.
fn write(gate: &mut Gate, row: &CustodyRecord, batch: Batch, ms: u64) {
    let key = RowKey::by_id(TABLE_CUSTODY, row.id.0);
    let batch = batch.put(Draft::of(key, KIND_CUSTODY_RECORD, row.place, row));
    let commit =
        CoreCommit::new(gate, Name::new("gate.test.login"), &ms.to_be_bytes()).batch(batch);
    land(gate, commit, at(ms)).unwrap();
}

pub fn keep(gate: &mut Gate, place: Place, bind: Binding, value: &str, ms: u64) -> CustodyRecord {
    let row = put(gate, place, bind, value, Placement::BearerHeader, ms);
    let key = RowKey::by_id(TABLE_CUSTODY, row.id.0);
    write(
        gate,
        &row,
        Batch::new().expect(key, Expected::Absent),
        ms + 1,
    );
    row
}

pub fn revoke(gate: &mut Gate, row: &CustodyRecord, ms: u64) {
    let closed = take_back(row, &[], gate.first_person().unwrap().0).unwrap();
    write(gate, &closed.record, Batch::new(), ms);
}

pub fn renewing() -> Placement {
    Placement::BearerRenewedByClient {
        issuer: Destination {
            host: "issuer.example".into(),
            subdomains: false,
        },
        path: "/token".into(),
        client: RenewalClient::Public {
            id: "stand-in-client".into(),
        },
    }
}
