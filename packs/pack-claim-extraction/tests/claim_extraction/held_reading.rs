use super::dreamer::{REPLY, observation};
use super::gate::home;
use super::model::{self, PROVIDER, Route};
use super::test_model::requests;
use super::test_notes::notes;
use core_gate::{CallAnswer, ReceiptEnd};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, CompiledBody};
use pack_claim_extraction::forms::{CandidatesAsked, CandidatesFound, SourceAt, Unread, UnreadWhy};
use pack_claim_extraction::{declaration, theirs, verbs, words};
use proofs_host::{Steered, Steps, decode, models::encode, openings::overlaid};
use std::sync::{Arc, Mutex};

fn completed(found: &CandidatesFound, sources: &[SourceAt]) {
    assert_eq!(found.candidates.len(), 1, "{found:?}");
    assert_eq!(found.candidates[0].source, sources[0]);
    assert_eq!(found.candidates[0].predicate, "fact.moved");
    let unread = sources[1..].iter().cloned().map(|source| Unread {
        source,
        why: UnreadWhy::NotRead,
    });
    assert_eq!(found.unread, unread.collect::<Vec<_>>());
}

fn bound(frame: &ActInput, source: &SourceAt) {
    assert!(frame.binds.contains(&source.key));
    assert!(
        frame
            .binds
            .contains(&RowKey::new(Name::new("model.fill"), encode(&home())))
    );
}

#[test]
fn first_reading_resumes_once_even_in_a_batch() {
    for batch in [false, true] {
        let finished = Arc::new(Mutex::new(Vec::new()));
        let capture = Arc::clone(&finished);
        let extract = overlaid(
            &declaration(),
            pack_claim_extraction::body(),
            move |inner, verb, cx, view, input, core| {
                if verb != &verbs::CANDIDATES {
                    return None;
                }
                let result = inner.call(verb, cx, view, input, core);
                if let Ok(answer) = &result
                    && answer.waits_on.is_none()
                {
                    capture
                        .lock()
                        .unwrap()
                        .push(decode::<CandidatesFound>(&answer.output));
                }
                Some(result)
            },
        );
        let (hub, trace) = model::observed(pack_model_routing::body());
        let mut v = model::open(model::records(), &[Route::Held], REPLY, hub, extract);
        let member = v.let_in("Reader", Some(home()));
        // Entity labels can bind as context even when their text is unread.
        let mut sources = vec![model::note_at(&mut v, home(), model::WORDS, level::PUBLIC)];
        if batch {
            sources.push(model::note_at(&mut v, home(), "Next reading", level::PUBLIC));
        }
        let ask = CandidatesAsked { sources };
        let answer = v.call_as(&member.key, verbs::CANDIDATES, &ask, home());
        let CallAnswer::Held {
            receipt: waiting, ..
        } = answer
        else {
            panic!("expected a hold: {answer:?}")
        };
        assert!(!v.open_asks().is_empty());
        assert_eq!(requests(&mut v, PROVIDER), 0);
        let (receipts, refusals) = model::approve(&mut v);
        assert!(refusals.is_empty(), "{refusals:?}");
        assert!(
            receipts.iter().any(|r| r.call == waiting.call
                && r.verb == verbs::CANDIDATES
                && r.end == ReceiptEnd::Applied
                && r.word == Some(words::READ)),
            "{receipts:?}"
        );
        assert_eq!(requests(&mut v, PROVIDER), 1);
        let answers = finished.lock().unwrap();
        assert_eq!(answers.len(), 1);
        completed(&answers[0], &ask.sources);
        let trace = trace.lock().unwrap();
        assert!(!trace.is_empty());
        for frame in trace.iter() {
            bound(frame, &ask.sources[0]);
            for skipped in &ask.sources[1..] {
                assert!(!frame.binds.contains(&skipped.key));
            }
        }
    }
}

#[test]
fn a_held_reading_stops_the_calls_readings_and_the_rows_read_before_it_keep_their_candidates() {
    let steps = Steps::default();
    let (hub, trace) = model::observed(Steered::new(pack_model_routing::body(), steps.clone()));
    let mut v = model::open(
        notes(),
        &[Route::Held],
        REPLY,
        hub,
        pack_claim_extraction::body(),
    );
    let member = v.let_in("Reader", Some(home()));
    let sources = (1..=3)
        .map(|n| observation(&mut v, n, &format!("N{n}")))
        .collect();
    let ask = CandidatesAsked { sources };
    steps.next(theirs::MODEL_GENERATE, |call| {
        Ok(model::answered(call.cx.act, REPLY, vec![]))
    });
    let answer = v.call_as(&member.key, verbs::CANDIDATES, &ask, home());
    let CallAnswer::Done { output, receipt } = answer else {
        panic!("expected completed n1: {answer:?}")
    };
    assert_eq!(receipt.word, Some(words::READ));
    completed(&decode(&output), &ask.sources);
    let calls = trace.lock().unwrap();
    assert_eq!(calls.len(), 2, "the third reading must not start");
    for (frame, source) in calls.iter().zip(&ask.sources) {
        bound(frame, source);
    }
    assert_eq!(requests(&mut v, PROVIDER), 0, "the held filler has not run");
}
