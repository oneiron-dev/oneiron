//! Public listing and read-only scans must keep secret bytes in custody.
use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::Moment;
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::{
    LendAsk, LendBasis, LendTarget, PutAsk, PutBy, RevealAsk, RevealBasis, lend, prepare_erase,
    put, reveal, rotate, take_back,
};
use core_secret::renewal::RenewalClient;
use core_secret::{
    CustodyRecord, Handle, Keystore, ListedSecret, PlacementKind, SecretId, SecretValue, ValueState,
};

#[path = "support/records.rs"]
mod records;
use records::{binding, destination, id, kept_as, put_ask, world_place};

#[path = "custody/scan.rs"]
mod scan;

const T: Purpose = Purpose::new("test.custody");

#[test]
fn listed_secret_projects_every_placement_kind_and_never_carries_value_or_key_bytes() {
    use PlacementKind as Kind;
    let mut ks = Keystore::in_memory();
    let other = SecretId::of(&[b"confidential-client-secret"]);
    let issuer = || destination("issuer.example.test");
    let client = RenewalClient::Confidential {
        id: "confidential-client-id-marker".into(),
        secret: Handle(other),
    };
    let renewed = Placement::BearerRenewed {
        issuer: issuer(),
        path: "/oauth/secret-token-path".into(),
    };
    let managed = Placement::BearerRenewedByClient {
        issuer: issuer(),
        path: "/oauth/client-token-path".into(),
        client,
    };
    let cases = [
        (Placement::BearerHeader, Kind::BearerHeader),
        (
            Placement::Header("x-custom-secret-header".into()),
            Kind::Header,
        ),
        (renewed, Kind::BearerRenewed),
        (managed, Kind::BearerRenewedByClient),
        (
            Placement::ClientSecret { issuer: issuer() },
            Kind::ClientSecret,
        ),
    ];
    for (i, (placement, kind)) in cases.into_iter().enumerate() {
        let paid = i % 2 == 1;
        let ask = PutAsk {
            placement,
            paid,
            now: Moment(10 + i as u64),
            ..put_ask()
        };
        let [before, after] = std::array::from_fn(|_| Keystore::random(32));
        let kept = put(&mut ks, SecretValue::new(before.clone()), ask).unwrap();
        let next = SecretValue::new(after.clone());
        let (record, _) = rotate(
            &mut ks,
            &kept.record,
            next,
            id("owner"),
            Moment(20 + i as u64),
        )
        .unwrap();
        let reveal_ask = RevealAsk {
            to: id("owner"),
            why: "audit".into(),
            basis: Some(RevealBasis::OwnerYes(id("yes"))),
        };
        let mut current = reveal(&record, reveal_ask).unwrap().record;
        if !paid {
            let ask = LendAsk {
                holder: id("sandbox-holder"),
                target: LendTarget::Sandbox(id("sandbox")),
                until: Moment(10_000),
                now: Moment(20),
                basis: Some(LendBasis::FurtherGrant(id("grant"))),
                hold: None,
            };
            current = lend(&current, ask).unwrap().record;
        }

        let listed = ListedSecret::from(&current);
        assert_eq!(listed.secret, current.id);
        assert_eq!(listed.handle, kept.handle.text());
        assert_eq!(listed.state, ValueState::Kept);
        assert_eq!(listed.place, world_place());
        assert_eq!(listed.bindings, [binding()]);
        assert_eq!(listed.placement, kind);
        assert_eq!(listed.paid, paid);
        assert_eq!(listed.version, 2);
        assert_eq!(listed.open_lends, u32::from(!paid));
        assert_eq!(listed.reveals, 1);

        let encoded = postcard::to_allocvec(&listed).unwrap();
        let debug = format!("{listed:?}");
        let absent = |bytes: &[u8]| {
            for output in [encoded.as_slice(), debug.as_bytes()] {
                assert!(!output.windows(bytes.len()).any(|window| window == bytes));
            }
        };
        let hidden_id = |id: Id| {
            absent(&id.to_stored());
            absent(id.to_hex().as_bytes());
        };
        for field in [
            "x-custom-secret-header",
            "/oauth/secret-token-path",
            "/oauth/client-token-path",
            "confidential-client-id-marker",
        ] {
            absent(field.as_bytes());
        }
        hidden_id(other.0);
        absent(&before[..8]);
        absent(&after[..8]);
        for version in &current.versions {
            hidden_id(version.wrap.0);
            if let Some(envelope) = &version.sealed {
                absent(&envelope.as_bytes()[..8]);
            }
        }
        for lend in &current.open_lends {
            hidden_id(lend.0);
        }
    }

    let mut record = kept_as(
        &mut ks,
        "state-check-value-0123456789abcd",
        Placement::BearerHeader,
    );
    let closed = take_back(&record, &[], id("owner")).unwrap();
    let erased = prepare_erase(&closed.record, &[]).unwrap();
    for (state, row) in [
        (ValueState::TakenBack, &closed.record),
        (ValueState::Erased, &erased.closed.record),
    ] {
        let listed = ListedSecret::from(row);
        assert_eq!((listed.state, listed.open_lends), (state, 0));
    }
    record.versions.clear();
    assert_eq!(ListedSecret::from(&record).version, 0);
}
