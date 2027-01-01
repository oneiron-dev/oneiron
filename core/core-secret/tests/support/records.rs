//! A single public custody fixture. Each binary gives its ids a distinct purpose.
use super::{
    Binding, CustodyRecord, Destination, Keystore, Placement, PutAsk, PutBy, SecretValue, T, put,
};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::{Moment, Place};

pub(super) fn id(name: &str) -> Id {
    Id::of(T, &[name.as_bytes()])
}

pub(super) fn world_place() -> Place {
    Place::whole_world(id("world"))
}

pub(super) fn destination(host: &str) -> Destination {
    Destination {
        host: host.into(),
        subdomains: false,
    }
}

pub(super) fn binding() -> Binding {
    Binding {
        account: id("account"),
        destination: destination("api.example.com"),
        purpose: Name::new("mail.message.send"),
    }
}

pub(super) fn put_ask() -> PutAsk {
    PutAsk {
        place: world_place(),
        bindings: vec![binding()],
        placement: Placement::BearerHeader,
        paid: false,
        by: PutBy::Owner(id("owner")),
        now: Moment(10),
    }
}

pub(super) fn kept_as(
    ks: &mut Keystore,
    value: impl AsRef<[u8]>,
    placement: Placement,
) -> CustodyRecord {
    let ask = PutAsk {
        placement,
        ..put_ask()
    };
    put(ks, SecretValue::new(value.as_ref().to_vec()), ask)
        .unwrap()
        .record
}
