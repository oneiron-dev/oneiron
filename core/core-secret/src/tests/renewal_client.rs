//! A login that renews itself for a client the issuer knows (`crate::renewal`): the client's id and secret in the
//! renewal and nowhere else, renewal ahead of expiry, a kept value the issuer replaced, and a login it ended.
//! Every value here is made up.

use super::keystore_file::keystore_file_contents;
use super::second_pass::{WitnessingWriter, digest};
use super::*;
use crate::broker::{place_renewed, place_renewed_for_client, release, renewal_request};
use crate::custody::{retire_after, sweep_deposits};
use crate::renewal::{Bought, RenewalAnswer, RenewalClient, deposit_replaced, end_login, expiry, read_renewal_answer, renew_ahead_in_force, renew_ahead_key, renewal_due, renews_after_refusal, replace_deposited};
use core_decls::setting::{SetBy, Value};

const REFRESH: &str = "stand-in-refresh-0001";
const REPLACED: &str = "stand-in-refresh-0002";
const ACCESS: &str = "stand-in-access-0001";
const CLIENT_SECRET: &str = "stand-in-client-secret-0001";
const CLIENT_ID: &str = "stand-in-client-id.apps.example";

fn issuer() -> Destination {
    Destination { host: "issuer.example".into(), subdomains: false }
}

fn kept_as(ks: &mut Keystore, value: &str, placement: Placement) -> Kept {
    let ask = PutAsk { place: world_place(), bindings: vec![binding()], placement, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) };
    put(ks, SecretValue::from_text(value), ask).unwrap()
}

fn login_of(client: RenewalClient) -> Placement {
    Placement::BearerRenewedByClient { issuer: issuer(), path: "/token".into(), client }
}

fn public() -> RenewalClient {
    RenewalClient::Public { id: CLIENT_ID.into() }
}

fn admitted(record: &CustodyRecord) -> AdmittedUse {
    let request = OutsideRequest { host: binding().destination.host.clone(), method: "GET".into(), path: "/messages".into() };
    admit_use(record, UseAsk { granted: Some(binding()), request, hold: None }, &RequestTable::default()).unwrap()
}

/// The body of the renewal of `login`, as text.
fn renewal_body(ks: &Keystore, login: &CustodyRecord, client: Option<&CustodyRecord>) -> String {
    let renewal = renewal_request(ks, login, client, &admitted(login)).unwrap().expect("a login that renews itself");
    assert_eq!((&renewal.issuer, renewal.path.as_str()), (&issuer(), "/token"), "it goes to the issuer the Owner named at the put");
    String::from_utf8(renewal.body().to_vec()).unwrap()
}

/// What an issuer answers to a renewal it takes.
fn bought(refresh: Option<&str>) -> Bought {
    let refresh = refresh.map(|value| format!(r#", "refresh_token": "{value}""#)).unwrap_or_default();
    let body = format!(r#"{{"token_type": "Bearer", "scope": "access_token", "access_token": "{ACCESS}", "expires_in": 3600{refresh}}}"#);
    let RenewalAnswer::Bought(bought) = read_renewal_answer(200, body.as_bytes()) else { panic!("the issuer's answer names a short-lived value") };
    bought
}

#[test]
fn a_confidential_clients_renewal_carries_its_id_and_secret_and_goes_to_the_issuer_alone() {
    let mut ks = Keystore::in_memory();
    let client = kept_as(
        &mut ks,
        CLIENT_SECRET,
        Placement::ClientSecret { issuer: issuer() },
    )
    .record;
    let login = kept_as(
        &mut ks,
        REFRESH,
        login_of(RenewalClient::Confidential {
            id: CLIENT_ID.into(),
            secret: client.handle(),
        }),
    )
    .record;
    assert_eq!(
        renewal_body(&ks, &login, Some(&client)),
        format!(
            "grant_type=refresh_token&refresh_token={REFRESH}&client_id={CLIENT_ID}&client_secret={CLIENT_SECRET}"
        )
    );

    // Neither kept value goes into a request of a caller, whatever binding the Owner gave it; a client's secret has no renewal of its own.
    for record in [&login, &client] {
        assert_eq!(
            place(&ks, record, admitted(record)).unwrap_err().word,
            words::WRONG_SECRET
        );
    }
    assert!(
        renewal_request(&ks, &client, None, &admitted(&client))
            .unwrap()
            .is_none()
    );

    // A login sends no other kept value to its issuer by naming it as its client's secret: not a plain kept
    // value, and not the secret of a client at another issuer.
    let plain = keep(&mut ks, "stand-in-plain-value-0001", false);
    let elsewhere = kept_as(
        &mut ks,
        "stand-in-client-secret-0002",
        Placement::ClientSecret {
            issuer: Destination {
                host: "other-issuer.example".into(),
                subdomains: false,
            },
        },
    )
    .record;
    for other in [&plain, &elsewhere] {
        let greedy = kept_as(
            &mut ks,
            "stand-in-refresh-0009",
            login_of(RenewalClient::Confidential {
                id: CLIENT_ID.into(),
                secret: other.handle(),
            }),
        )
        .record;
        assert_eq!(
            renewal_request(&ks, &greedy, Some(other), &admitted(&greedy))
                .unwrap_err()
                .word,
            words::WRONG_SECRET
        );
    }

    // A value adds no field to the form: what could end one is percent-encoded.
    let odd = kept_as(
        &mut ks,
        "stand-in&grant_type=x y",
        Placement::ClientSecret { issuer: issuer() },
    )
    .record;
    let login = kept_as(
        &mut ks,
        "stand-in-refresh-0008",
        login_of(RenewalClient::Confidential {
            id: "id&a=b".into(),
            secret: odd.handle(),
        }),
    )
    .record;
    assert_eq!(
        renewal_body(&ks, &login, Some(&odd)),
        "grant_type=refresh_token&refresh_token=stand-in-refresh-0008&client_id=id%26a%3Db&client_secret=stand-in%26grant_type%3Dx%20y"
    );
    // The body is sized for the longest form of every field, so it never grows and leaves no unwiped copy: three
    // values of which every byte is escaped.
    let every_byte = kept_as(
        &mut ks,
        "&&&&&&&&",
        Placement::ClientSecret { issuer: issuer() },
    )
    .record;
    let login = kept_as(
        &mut ks,
        "========",
        login_of(RenewalClient::Confidential {
            id: "    ".into(),
            secret: every_byte.handle(),
        }),
    )
    .record;
    assert_eq!(
        renewal_body(&ks, &login, Some(&every_byte)),
        format!(
            "grant_type=refresh_token&refresh_token={}&client_id={}&client_secret={}",
            "%3D".repeat(8),
            "%20".repeat(4),
            "%26".repeat(8)
        )
    );
}
#[test]
fn a_short_lived_value_is_bought_again_from_the_time_ahead_of_its_end_and_one_refusal_forces_one_renewal() {
    // The Setting: normal, 60 seconds by default; a value that does not read is the default.
    let key = renew_ahead_key();
    assert_eq!((key.set_by, key.default.as_int()), (SetBy::Normal, Some(60)));
    let ahead = renew_ahead_in_force(None);
    assert_eq!([ahead, renew_ahead_in_force(Some(&Value::Int(300))), renew_ahead_in_force(Some(&Value::Int(-1))), renew_ahead_in_force(Some(&Value::Bool(true)))], [60, 300, 60, 60]);

    // The boundary: used until 60 seconds before its end, bought again from that moment on.
    let end = expiry(Moment(1_000_000), bought(None).lives_seconds).unwrap();
    assert_eq!(end, Moment(1_000_000 + 3_600_000));
    assert!(!renewal_due(Moment(end.0 - 60_001), Some(end), ahead));
    assert!(renewal_due(Moment(end.0 - 60_000), Some(end), ahead));
    assert!(renewal_due(Moment(end.0 + 1), Some(end), ahead));
    assert!(!renewal_due(Moment(end.0 - 1), Some(end), 0) && renewal_due(end, Some(end), 0));
    // An answer that names no life: the value is placed until the far side refuses it. No sum overflows.
    assert!(!renewal_due(Moment(u64::MAX), expiry(Moment(5), None), ahead));
    assert_eq!(expiry(Moment(u64::MAX), Some(u64::MAX)), Some(Moment(u64::MAX)));
    assert!(renewal_due(Moment(u64::MAX), Some(Moment(7)), u64::MAX));

    // "Not authorized" forces one renewal for one request; the second refusal goes to the caller.
    assert!(renews_after_refusal(401, false));
    assert!(!renews_after_refusal(401, true) && !renews_after_refusal(403, false) && !renews_after_refusal(200, false));
}

#[test]
fn a_replaced_refresh_value_is_kept_under_the_same_handle_and_the_old_bytes_leave_the_keystores_file() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let mut writer = WitnessingWriter::open(&mut ks);
    let login = kept_as(&mut ks, REFRESH, login_of(public())).record;
    let settle = |ks: &mut Keystore, committed: &CustodyRecord| {
        let committed = committed.clone();
        sweep_deposits(ks, &BTreeSet::new(), &move |_: &SecretId| Ok(Some(committed.clone()))).unwrap()
    };
    settle(&mut ks, &login);
    let old_key = login.versions[0].wrap.0.to_stored();
    assert!(contains(&keystore_file_contents(folder.path()), &old_key));

    // An issuer that says the same kept value back replaces nothing.
    let mut same = bought(Some(REFRESH));
    assert_eq!((same.short_lived(), same.lives_seconds), (ACCESS.as_bytes(), Some(3600)));
    assert!(deposit_replaced(&mut ks, &login, &mut same, &mut os_draw).unwrap().is_none());
    assert!(deposit_replaced(&mut ks, &login, &mut bought(None), &mut os_draw).unwrap().is_none());

    // A new one: deposited first, then one row under the same id, with the old sealed bytes out of it.
    let mut answer = bought(Some(REPLACED));
    let pending = deposit_replaced(&mut ks, &login, &mut answer, &mut os_draw).unwrap().expect("a new kept value");
    assert!(deposit_replaced(&mut ks, &login, &mut answer, &mut os_draw).unwrap().is_none(), "the new value is taken once");
    let (replaced, receipt) = replace_deposited(&ks, &login, pending, Moment(30)).unwrap();
    assert_eq!((replaced.id, replaced.handle(), replaced.version()), (login.id, login.handle(), 2));
    assert_eq!(receipt, CustodyReceipt::ReplacedByIssuer { secret: login.id, from: 1, to: 2 });
    assert!(replaced.versions[0].sealed.is_none() && replaced.versions[1].sealed.is_some());
    // Until the commit nothing is destroyed: a commit that is refused leaves the old value in use.
    assert!(renewal_body(&ks, &login, None).contains(REFRESH));

    // After the commit, against its witness, the old version's key goes: the old value opens in no copy.
    let commit = writer.commit(&[digest(&replaced)]);
    assert_eq!(retire_after(&mut ks, &replaced, &commit).unwrap().retired, 1);
    settle(&mut ks, &replaced);
    let file = keystore_file_contents(folder.path());
    assert!(!contains(&file, &old_key) && !contains(&file, REFRESH.as_bytes()) && !contains(&file, REPLACED.as_bytes()));
    assert_eq!(open_version(&ks, &login, 1).unwrap_err().word, words::CANNOT_OPEN, "the row as it was before opens nothing");
    assert_eq!(renewal_body(&ks, &replaced, None), format!("grant_type=refresh_token&refresh_token={REPLACED}&client_id={CLIENT_ID}"));
    // Both values stay masked by the one handle (SE-4).
    assert_eq!(ks.mask_known_values(&format!("{REFRESH} {REPLACED}")), format!("{0} {0}", login.handle().text()));
    // A value that does not renew itself is not replaced this way.
    let plain = keep(&mut ks, "stand-in-plain-value-0002", false);
    assert_eq!(deposit_replaced(&mut ks, &plain, &mut bought(Some(REPLACED)), &mut os_draw).unwrap_err().word, words::WRONG_SECRET);
}

#[test]
fn a_lost_answer_changes_nothing_and_an_issuer_that_then_refuses_the_kept_value_ends_the_login_until_the_owner_connects_again() {
    let mut ks = Keystore::in_memory();
    let login = kept_as(&mut ks, REFRESH, login_of(public())).record;
    // No answer, a failure of the issuer, an answer that names no value: nothing changes, and no word is custody's.
    for (status, body) in [(0, &b""[..]), (502, b"bad gateway"), (200, br#"{"token_type": "Bearer"}"#), (200, br#"{"note": "access_token", "access_token": 7"#), (400, br#"{"error": "invalid_request"}"#)] {
        let answer = read_renewal_answer(status, body);
        assert!(matches!(answer, RenewalAnswer::NoAnswer) && answer.refusal("issuer.example").is_none(), "{status}");
    }
    // The kept value is sent once more.
    assert!(renewal_body(&ks, &login, None).contains(REFRESH));
    // The issuer refuses it: the login is ended, in one row, and no further request is made for it.
    let answer = read_renewal_answer(400, br#"{"error": "invalid_grant", "error_description": "the value was ended"}"#);
    assert!(matches!(answer, RenewalAnswer::LoginEnded));
    assert_eq!(answer.refusal("issuer.example").unwrap().word, words::LOGIN_ENDED);
    let (ended, receipt) = end_login(&login).unwrap();
    assert_eq!(receipt, CustodyReceipt::LoginEnded { secret: login.id, version: 1 });
    for _ in 0..2 {
        let refused = renewal_request(&ks, &ended, None, &admitted(&ended)).unwrap_err();
        assert_eq!(refused.word, words::LOGIN_ENDED);
        assert!(refused.why.contains("issuer.example") && refused.why.contains("connect it again"), "{}", refused.why);
    }
    assert_eq!(place_renewed(&ks, &ended, admitted(&ended), ACCESS.as_bytes()).unwrap_err().word, words::LOGIN_ENDED, "a short-lived value it bought before is placed no more");
    // The Owner connects again: a rotation, under the handle a pack's row holds.
    let (again, _) = rotate(&mut ks, &ended, SecretValue::from_text("stand-in-refresh-0003"), id("owner"), Moment(40)).unwrap();
    assert_eq!(again.handle(), login.handle());
    assert!(renewal_body(&ks, &again, None).contains("stand-in-refresh-0003"));
    // A value that does not renew itself has no such end.
    let plain = keep(&mut ks, "stand-in-plain-value-0003", false);
    assert_eq!(end_login(&plain).unwrap_err().word, words::WRONG_SECRET);
}

/// The reading of the renewal piece, HIGH 7: what an issuer answers as the short-lived value is placed in a request
/// to the CALLER'S host. An answer that repeats the kept value or the secret of the login's client there (alone or
/// inside a longer value) would send a value that only the issuer may see to that host: it is not placed.
#[test]
fn a_short_lived_value_that_repeats_the_kept_value_or_the_clients_secret_is_not_placed() {
    let mut ks = Keystore::in_memory();
    let client = kept_as(&mut ks, CLIENT_SECRET, Placement::ClientSecret { issuer: issuer() }).record;
    let login = kept_as(&mut ks, REFRESH, login_of(RenewalClient::Confidential { id: CLIENT_ID.into(), secret: client.handle() })).record;
    let word = |placed: Result<crate::broker::PlacedRequest, core_base::register::Refusal>| placed.map(|_| ()).unwrap_err().word;
    for repeats in [REFRESH.to_string(), format!("x{REFRESH}y"), CLIENT_SECRET.to_string(), format!("{CLIENT_SECRET}-and-more")] {
        assert_eq!(word(place_renewed_for_client(&ks, &login, Some(&client), admitted(&login), repeats.as_bytes())), words::SHORT_LIVED_VALUE_REPEATS_A_KEPT_ONE, "{repeats}");
    }
    // A value of its own is placed; and the client's secret is read as the renewal reads it, or nothing is placed.
    assert!(place_renewed_for_client(&ks, &login, Some(&client), admitted(&login), ACCESS.as_bytes()).is_ok());
    assert_eq!(word(place_renewed_for_client(&ks, &login, None, admitted(&login), ACCESS.as_bytes())), words::CLIENT_NOT_CONNECTED);
    let public = kept_as(&mut ks, "stand-in-refresh-0003", login_of(public())).record;
    assert!(place_renewed_for_client(&ks, &public, None, admitted(&public), ACCESS.as_bytes()).is_ok(), "a public client has no secret to hand in");
}

/// The second reading of the mend, HIGH 2: the door that is handed no client's record places no short-lived value
/// for a login that names a client's secret. It has nothing to compare the value with, so an answer that gave the
/// client's secret as the short-lived value would ride in the header to the caller's host. The checked door is the
/// one way for such a login; a login with a public client is placed as before.
#[test]
fn the_door_without_a_client_refuses_a_login_that_names_a_clients_secret() {
    let mut ks = Keystore::in_memory();
    let client = kept_as(
        &mut ks,
        CLIENT_SECRET,
        Placement::ClientSecret { issuer: issuer() },
    )
    .record;
    let login = kept_as(
        &mut ks,
        REFRESH,
        login_of(RenewalClient::Confidential {
            id: CLIENT_ID.into(),
            secret: client.handle(),
        }),
    )
    .record;
    for short_lived in [ACCESS, CLIENT_SECRET] {
        let placed = place_renewed(&ks, &login, admitted(&login), short_lived.as_bytes());
        assert_eq!(
            placed.map(|_| ()).unwrap_err().word,
            words::CLIENT_NOT_CONNECTED,
            "{short_lived}"
        );
    }
    assert!(
        place_renewed_for_client(
            &ks,
            &login,
            Some(&client),
            admitted(&login),
            ACCESS.as_bytes()
        )
        .is_ok(),
        "the checked door"
    );
    let public = kept_as(&mut ks, "stand-in-refresh-0003", login_of(public())).record;
    assert!(
        place_renewed(&ks, &public, admitted(&public), ACCESS.as_bytes()).is_ok(),
        "a public client names no secret"
    );
}
/// The reading of the renewal piece, MED on `broker.rs`: the answer to a placed request of a login with a
/// confidential client is stripped of every form of the client's secret too, as of the two values of the login.
/// The masking of known values finds the literal bytes alone; an encoded reflection goes in the strip.
#[test]
fn an_answer_that_reflects_the_clients_secret_in_an_encoded_form_is_stripped_of_it() {
    let mut ks = Keystore::in_memory();
    let client = kept_as(&mut ks, "stand-in/client+secret=0001", Placement::ClientSecret { issuer: issuer() }).record;
    let login = kept_as(&mut ks, REFRESH, login_of(RenewalClient::Confidential { id: CLIENT_ID.into(), secret: client.handle() })).record;
    let placed = place_renewed_for_client(&ks, &login, Some(&client), admitted(&login), ACCESS.as_bytes()).unwrap();
    let released = String::from_utf8(release(&ks, Some(&placed), br#"{"echo": "client_secret=stand-in%2Fclient%2Bsecret%3D0001", "also": "stand-in\/client+secret=0001"}"#)).unwrap();
    assert!(!released.contains("%2Fclient") && !released.contains("client+secret"), "{released}");
}

/// The reading of the renewal piece, MED on `renewal.rs:250`: the commit that ends a login owes the retirement of
/// its keys. An ended login reads "kept" with no sealed bytes; against the witness of that commit, and at the
/// resume after a stop, the key of its newest version goes too, so the row as it was BEFORE the end (in an older
/// image) opens nothing. The Owner connects again by a rotation, whose new key is not touched.
#[test]
fn the_commit_that_ends_a_login_owes_the_retirement_of_its_last_key() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let login = kept_as(&mut ks, REFRESH, login_of(public())).record;
    let (ended, _) = end_login(&login).unwrap();
    assert!(renewal_body(&ks, &login, None).contains(REFRESH), "until the commit nothing is destroyed");
    let commit = writer.commit(&[digest(&ended)]);
    assert_eq!(retire_after(&mut ks, &ended, &commit).unwrap().retired, 1, "the newest version's key: it seals nothing the record still holds");
    assert_eq!(open_version(&ks, &login, 1).unwrap_err().word, words::CANNOT_OPEN, "the row as it was before the end opens nothing");
    // After a stop between the commit and the retirement, the resume does the same.
    let again = kept_as(&mut ks, "stand-in-refresh-0004", login_of(public())).record;
    let (ended_again, _) = end_login(&again).unwrap();
    assert_eq!(crate::custody::resume_retires(&mut ks, std::slice::from_ref(&ended_again)).unwrap()[0].retired, 1);
    assert_eq!(open_version(&ks, &again, 1).unwrap_err().word, words::CANNOT_OPEN);
    // Connected again: the rotation's key stays through a retirement of the rotated record.
    let (connected, _) = rotate(&mut ks, &ended, SecretValue::from_text("stand-in-refresh-0005"), id("owner"), Moment(40)).unwrap();
    assert_eq!(crate::custody::resume_retires(&mut ks, std::slice::from_ref(&connected)).unwrap()[0].retired, 0);
    assert!(renewal_body(&ks, &connected, None).contains("stand-in-refresh-0005"));
}

/// The operating system's randomness as a draw handed in: what a host hands to a path that seals or saves.
fn os_draw(bytes: &mut [u8]) -> Result<(), leaf_crypto::Error> {
    getrandom::fill(bytes).map_err(|_| leaf_crypto::Error::Rng)
}

#[test]
fn the_debug_texts_of_a_renewal_hold_neither_value() {
    let mut ks = Keystore::in_memory();
    let login = kept_as(&mut ks, REFRESH, login_of(public())).record;
    let request = renewal_request(&ks, &login, None, &admitted(&login))
        .unwrap()
        .unwrap();
    let texts = format!("{request:?} {:?}", bought(Some(REPLACED)));
    let bytes = |value: &str| {
        format!("{:?}", value.as_bytes())
            .trim_matches(['[', ']'])
            .to_owned()
    };
    for value in [REFRESH, ACCESS, REPLACED] {
        assert!(
            !texts.contains(value) && !texts.contains(&bytes(value)),
            "{texts}"
        );
    }
}

#[test]
fn a_clients_secret_that_was_taken_back_goes_in_no_renewal() {
    let mut ks = Keystore::in_memory();
    let client = kept_as(
        &mut ks,
        CLIENT_SECRET,
        Placement::ClientSecret { issuer: issuer() },
    )
    .record;
    let login = kept_as(
        &mut ks,
        REFRESH,
        login_of(RenewalClient::Confidential {
            id: CLIENT_ID.into(),
            secret: client.handle(),
        }),
    )
    .record;
    let closed = take_back(&client, &[], id("owner")).unwrap().record;
    let refused = renewal_request(&ks, &login, Some(&closed), &admitted(&login)).unwrap_err();
    assert_eq!(refused.word, words::CLIENT_NOT_CONNECTED);
}

#[test]
fn a_failed_deposit_replaced_keeps_the_new_refresh_value_for_retry() {
    let mut ks = Keystore::in_memory();
    let login = kept_as(&mut ks, REFRESH, login_of(public())).record;
    let plain = keep(&mut ks, "stand-in-plain-value-0004", false);

    assert!(!bought(None).has_replaced());
    let mut answer = bought(Some(REPLACED));
    assert!(answer.has_replaced());

    // A non-renewing record fails before touching custody and leaves the replaced value intact.
    let wrong = deposit_replaced(&mut ks, &plain, &mut answer, &mut os_draw).unwrap_err();
    assert_eq!(wrong.word, words::WRONG_SECRET);
    assert!(answer.has_replaced());

    // A transient RNG failure during deposit leaves the replaced value intact in `Bought`.
    let mut failing_draw = |_: &mut [u8]| Err(leaf_crypto::Error::Rng);
    let rng_err = deposit_replaced(&mut ks, &login, &mut answer, &mut failing_draw).unwrap_err();
    assert_eq!(rng_err.word, words::DRAW_GAVE_NO_BYTES);
    assert!(answer.has_replaced());

    // A subsequent try deposits the preserved value and clears it once deposited.
    let pending = deposit_replaced(&mut ks, &login, &mut answer, &mut os_draw)
        .unwrap()
        .expect("preserved replaced value deposits on retry");
    assert!(!answer.has_replaced());
    assert!(
        deposit_replaced(&mut ks, &login, &mut answer, &mut os_draw)
            .unwrap()
            .is_none(),
        "second call after a successful deposit returns None"
    );

    let (replaced, _) = replace_deposited(&ks, &login, pending, Moment(30)).unwrap();
    assert_eq!(replaced.version(), 2);
    assert_eq!(
        renewal_body(&ks, &replaced, None),
        format!("grant_type=refresh_token&refresh_token={REPLACED}&client_id={CLIENT_ID}")
    );
}
