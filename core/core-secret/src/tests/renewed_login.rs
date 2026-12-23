//! The rule of a login that renews itself (the mail design's gap mail-4): its kept value goes to its issuer, in
//! the body of one request, and into no request of a caller; the short-lived value it buys is what is placed, and
//! an answer is stripped of both.

use super::*;
use crate::broker::{place_renewed, renewal_request};

#[test]
fn a_renewed_logins_kept_value_goes_to_its_issuer_only_and_an_answer_is_stripped_of_both_values() {
    let mut ks = Keystore::in_memory();
    let (refresh, short_lived) = ("stand-in-refresh-0001", "stand-in-access-0001");
    let issuer = Destination {
        host: "issuer.example".into(),
        subdomains: false,
    };
    let placement = Placement::BearerRenewed {
        issuer: issuer.clone(),
        path: "/token".into(),
    };
    let ask = PutAsk {
        place: world_place(),
        bindings: vec![binding()],
        placement,
        paid: false,
        by: PutBy::Owner(id("owner")),
        now: Moment(10),
    };
    let record = put(&mut ks, SecretValue::from_text(refresh), ask)
        .unwrap()
        .record;
    let table = RequestTable::default();
    let admitted = || {
        admit_use(
            &record,
            UseAsk {
                granted: Some(binding()),
                request: OutsideRequest {
                    host: binding().destination.host.clone(),
                    method: "GET".into(),
                    path: "/messages".into(),
                },
                hold: None,
            },
            &table,
        )
        .unwrap()
    };

    // The kept value is never placed in a caller's request.
    assert_eq!(
        place(&ks, &record, admitted()).unwrap_err().word,
        words::WRONG_SECRET
    );
    // It goes to the issuer the Owner named at the put, in the body.
    let renewal = renewal_request(&ks, &record, None, &admitted())
        .unwrap()
        .expect("a login that renews itself");
    assert_eq!(
        (&renewal.issuer, renewal.path.as_str(), renewal.body()),
        (
            &issuer,
            "/token",
            format!("grant_type=refresh_token&refresh_token={refresh}").as_bytes()
        )
    );
    // What is placed is the short-lived value, and an answer that says either value back holds neither.
    let placed = place_renewed(&ks, &record, admitted(), short_lived.as_bytes()).unwrap();
    assert_eq!(
        placed.secret_header(),
        ("authorization", format!("Bearer {short_lived}").as_bytes())
    );
    assert!(placed.renewed());
    let stripped = placed
        .strip_answer(format!("you said {short_lived}, and before that {refresh}").as_bytes());
    assert!(
        !contains(&stripped, short_lived.as_bytes()) && !contains(&stripped, refresh.as_bytes()),
        "{}",
        String::from_utf8_lossy(&stripped)
    );
    // A short-lived value that could not be stripped for sure is not placed; a value that does not renew itself has no renewal.
    assert_eq!(
        place_renewed(&ks, &record, admitted(), b"short")
            .unwrap_err()
            .word,
        words::VALUE_NOT_WATCHABLE
    );
    let plain = keep(&mut ks, &fake_openai_key('R'), false);
    let use_of_plain = admit_use(
        &plain,
        UseAsk {
            granted: Some(binding()),
            request: OutsideRequest {
                host: binding().destination.host.clone(),
                method: "GET".into(),
                path: "/messages".into(),
            },
            hold: None,
        },
        &table,
    )
    .unwrap();
    assert!(
        renewal_request(&ks, &plain, None, &use_of_plain)
            .unwrap()
            .is_none()
    );
}
