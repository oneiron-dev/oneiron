use crate::call::tests::at;
use crate::effect::IntentKey;
use crate::effect::tests::streams::{Bench, DUPLEX, HTTP, OUTER_HTTP, OnOpen, response};
use crate::{live, meter::Stage};
use core_pack_api::outside::duplex::{Fallback, Outcome, words};
use core_pack_api::outside::named::{Finished, Outcome as NamedOutcome, Reported};

fn stage(b: &Bench, key: IntentKey) -> Stage {
    b.gate
        .read_metered(key.sent_under(), at(b.clock))
        .unwrap()
        .unwrap()
        .stage
}

fn answer(body: &[u8]) -> Finished {
    Finished {
        answer: body.to_vec(),
        reported: Reported::default(),
    }
}

#[test]
fn cancel_duplex_does_not_orphan_non_duplex_named_send() {
    let mut b = Bench::socket(false, 30_000);
    for (verb, body) in [
        (OUTER_HTTP, b"http-still-alive".as_slice()),
        (HTTP, b"direct-http-ok"),
    ] {
        let req = b.held(verb.clone(), &("primary", None::<u64>));
        b.tick();
        let key = if verb == OUTER_HTTP {
            live::awaited_key(&b.gate.store.snapshot(), req.call).expect("nested intent")
        } else {
            IntentKey {
                call: req.call,
                number: 0,
            }
        };
        assert!(b.gate.sessions.named.contains_key(&key));
        let outer = (verb == OUTER_HTTP).then_some(req.call);
        for call in outer.into_iter().chain([key.call]) {
            b.clock += 10;
            assert_eq!(b.gate.cancel_duplex(call, at(b.clock)).unwrap(), None);
            assert!(b.gate.sessions.named.contains_key(&key));
        }
        b.port
            .jobs
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .push(response(body));
        assert_eq!(
            b.finish::<NamedOutcome>(&req),
            NamedOutcome::Finished(answer(body))
        );
        assert_eq!(stage(&b, key), Stage::Settled);
        assert!(b.gate.sessions.named.is_empty());
    }
    assert_eq!(b.port.jobs.lock().unwrap().len(), 2);
}

#[test]
fn sync_first_send_failure_is_unavailable_and_allows_fallback() {
    use words::{CUT_AFTER_SEND, STEP, UNAVAILABLE};
    let mut b = Bench::socket(false, 30_000);
    let fallback_answer = b"http-fallback-after-dead-reuse";
    for (nth, cause, fallback, expected, settlement, starts) in [
        (
            1,
            CUT_AFTER_SEND,
            Fallback::None,
            Outcome::Unavailable { word: UNAVAILABLE },
            Stage::Returned,
            0,
        ),
        (
            1,
            STEP,
            Fallback::None,
            Outcome::Unavailable { word: STEP },
            Stage::Returned,
            0,
        ),
        (
            1,
            CUT_AFTER_SEND,
            Fallback::Http,
            Outcome::Terminal(answer(fallback_answer)),
            Stage::Settled,
            1,
        ),
        // The second message fails after the first has left. Falling back would send twice.
        (
            2,
            CUT_AFTER_SEND,
            Fallback::Http,
            Outcome::CutAfterSend {
                word: CUT_AFTER_SEND,
            },
            Stage::Unknown,
            1,
        ),
    ] {
        *b.port.fail_at.lock().unwrap() = Some((nth, cause));
        if matches!(expected, Outcome::Terminal(_)) {
            b.port.next.lock().unwrap().push(response(fallback_answer));
        }
        let req = b.held(
            DUPLEX,
            &(OnOpen::Messages(nth as u8), fallback, None::<u64>),
        );
        assert_eq!(b.finish::<Outcome>(&req), expected);
        assert_eq!(
            stage(
                &b,
                IntentKey {
                    call: req.call,
                    number: 0
                }
            ),
            settlement
        );
        assert_eq!(b.port.jobs.lock().unwrap().len(), starts);
        let conns = b.port.connects.lock().unwrap();
        assert_eq!(
            conns.last().unwrap().lane.lock().unwrap().sent.len(),
            nth - 1
        );
    }
}
