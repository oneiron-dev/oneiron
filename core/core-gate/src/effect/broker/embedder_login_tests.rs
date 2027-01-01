use super::{test_login::*, *};
use crate::call::tests::{at, rooted::open_args};
use core_base::fingerprint::Purpose;
use core_rows::scope::Place;

#[test]
fn place_embedder_login_enforces_host_purpose_account_and_revocation() {
    const HOST: &str = "embed.example.test";
    const PURPOSE: Name = Name::new("wire_embed.serve");
    const VALUE: &str = "embed-broker-unit-secret-0001";
    let id = |tag: &str| {
        Id::of(
            Purpose::new("test.broker.embedder_login"),
            &[tag.as_bytes()],
        )
    };
    let mut args = open_args(vec![], vec![]);
    args.times = at(10);
    let mut gate = Gate::open(args).unwrap();
    let account = id("acct");
    let place = Place::whole_world(id("world"));
    let record = keep(&mut gate, place, binding(HOST, account, PURPOSE), VALUE, 11);
    let login = record.id.0;
    let place_login = |gate: &Gate, id, who, host, purpose| {
        gate.place_embedder_login(id, who, &[host], "/v1/embeddings", &[purpose])
    };
    let (placed, version) = place_login(&gate, login, account, HOST, PURPOSE).unwrap();
    assert_eq!(placed.secret_header().0, "authorization");
    assert_eq!(
        placed.secret_header().1,
        format!("Bearer {VALUE}").as_bytes()
    );
    let key = RowKey::by_id(TABLE_CUSTODY, login);
    assert_eq!(version, gate.store.snapshot().get(&key).unwrap().version());

    for (key, who, host, purpose) in [
        (login, account, "other.example.test", PURPOSE),
        (login, account, HOST, Name::new("mail.send")),
        (login, id("other-acct"), HOST, PURPOSE),
        (id("missing"), account, HOST, PURPOSE),
    ] {
        let err = place_login(&gate, key, who, host, purpose).unwrap_err();
        let expected = if key == login {
            core_secret::words::BINDING_NOT_ON_RECORD
        } else {
            words::SECRET_RECORD_MISSING
        };
        assert_eq!(err.word, expected);
        assert!(!err.why.contains(VALUE));
    }
    revoke(&mut gate, &record, 13);
    let revoked = place_login(&gate, login, account, HOST, PURPOSE).unwrap_err();
    assert!(!revoked.why.contains(VALUE));
}
