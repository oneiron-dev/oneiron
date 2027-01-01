//! Both the refresh value and its short-lived replacement must stay out of replies.

use super::*;
use crate::broker::{place_renewed, renewal_request};

#[test]
fn a_renewed_logins_kept_value_goes_to_its_issuer_only_and_an_answer_is_stripped_of_both_values() {
    let mut ks = Keystore::in_memory();
    let (refresh, short_lived) = ("stand-in-refresh-0001", "stand-in-access-0001");
    let placement = Placement::BearerRenewed {
        issuer: issuer(),
        path: "/token".into(),
    };
    let record = kept_as(&mut ks, refresh, placement);
    assert_eq!(
        place(&ks, &record, admitted(&record)).unwrap_err().word,
        words::WRONG_SECRET
    );
    assert_eq!(
        super::renewal_client::renewal_body(&ks, &record, None),
        format!("grant_type=refresh_token&refresh_token={refresh}")
    );

    // What is placed is the short-lived value, and an answer that says either value back holds neither.
    let placed = place_renewed(&ks, &record, admitted(&record), short_lived.as_bytes()).unwrap();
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
        place_renewed(&ks, &record, admitted(&record), b"short")
            .unwrap_err()
            .word,
        words::VALUE_NOT_WATCHABLE
    );
    let plain = keep(&mut ks, &fake_openai_key('R'), false);
    let use_of_plain = admitted(&plain);
    assert!(
        renewal_request(&ks, &plain, None, &use_of_plain)
            .unwrap()
            .is_none()
    );
}
