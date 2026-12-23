//! The broker's outside request is a port the host fills: the core sends nothing itself, and
//! nothing of the value comes back through the port's answer or its refusal (SC12, SC10).

use super::*;
use crate::broker::{OutsideSend, PlacedRequest, use_through};
use core_base::register::Refusal;

/// A host's port that echoes what it was handed: the header's value, and the value rotated away.
struct Echo {
    old: String,
    fail: bool,
    sent: u32,
}

impl OutsideSend for Echo {
    fn send(&mut self, request: &PlacedRequest) -> Result<Vec<u8>, Refusal> {
        self.sent += 1;
        let (_, header) = request.secret_header();
        let echoed = format!(
            "{{\"auth\":\"{}\",\"previous\":\"{}\"}}",
            String::from_utf8_lossy(header),
            self.old
        );
        if self.fail {
            Err(Refusal::new(words::WRONG_DESTINATION, echoed))
        } else {
            Ok(echoed.into_bytes())
        }
    }
}

#[test]
fn a_use_sends_through_the_hosts_port_and_nothing_of_any_version_comes_back() {
    let mut ks = Keystore::in_memory();
    let (v1, v2) = (fake_openai_key('m'), fake_openai_key('n'));
    let kept = keep(&mut ks, &v1, false);
    let (rotated, _) = rotate(
        &mut ks,
        &kept,
        SecretValue::from_text(&v2),
        id("owner"),
        Moment(30),
    )
    .unwrap();
    let table = RequestTable::default();
    let ask = || UseAsk {
        granted: Some(binding()),
        request: OutsideRequest {
            host: binding().destination.host.clone(),
            method: "POST".into(),
            path: "/v1/send".into(),
        },
        hold: None,
    };

    let mut port = Echo {
        old: v1.clone(),
        fail: false,
        sent: 0,
    };
    let answer = String::from_utf8(
        use_through(
            &ks,
            &rotated,
            admit_use(&rotated, ask(), &table).unwrap(),
            &mut port,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(port.sent, 1, "one admission, one request");
    assert!(!answer.contains(&v2) && !answer.contains(&v1), "{answer}");
    assert!(
        answer.contains(&kept.handle().text()),
        "the rotated value is masked by its handle"
    );

    let mut port = Echo {
        old: v1.clone(),
        fail: true,
        sent: 0,
    };
    let refused = use_through(
        &ks,
        &rotated,
        admit_use(&rotated, ask(), &table).unwrap(),
        &mut port,
    )
    .unwrap_err();
    assert!(
        !refused.why.contains(&v2) && !refused.why.contains(&v1),
        "a refusal of the port carries no value"
    );

    // A value whose stripping could not be sure is never placed (the old broker's watchable rule).
    let short = keep(&mut ks, "abc1234", false);
    let refused = use_through(
        &ks,
        &short,
        admit_use(&short, ask(), &table).unwrap(),
        &mut port,
    )
    .unwrap_err();
    assert_eq!(refused.word, words::VALUE_NOT_WATCHABLE);
}

/// The old broker's `check_path`: a path that the service would resolve otherwise than the pack's
/// table sorts it is refused before any key is read.
#[test]
fn a_use_whose_path_is_not_plain_is_refused_before_the_value_is_read() {
    let mut ks = Keystore::in_memory();
    let record = keep(&mut ks, &fake_openai_key('p'), false);
    let ask = |path: &str| UseAsk {
        granted: Some(binding()),
        request: OutsideRequest {
            host: binding().destination.host.clone(),
            method: "POST".into(),
            path: path.into(),
        },
        hold: None,
    };
    for path in [
        "/v1/../admin",
        "/v1/./send",
        "/v1/%2e%2e/admin",
        "/v1//send",
        "v1/send",
        "/v1/send#x",
        "/v1\\send",
        "/v1/se nd",
    ] {
        assert_eq!(
            admit_use(&record, ask(path), &RequestTable::default())
                .unwrap_err()
                .word,
            words::PATH_NOT_PLAIN,
            "{path}"
        );
    }
    for path in ["/", "/v1/send", "/v1/send?page=2"] {
        assert!(
            admit_use(&record, ask(path), &RequestTable::default()).is_ok(),
            "{path}"
        );
    }
}
