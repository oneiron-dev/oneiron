// PORTED FROM crates/oneiron-server/src/models/rerank.rs @ fc850abbb26
//! The rerank codec and its batching. PORT of `crates/oneiron-server/src/models/rerank.rs` (400: `parts`,
//! `indexed_scores`, the classing of a status) and `rerank/batches.rs` (140). A call over more documents than one
//! provider request carries goes in batches of at most the Setting `wire_rerank.batch_documents` (old
//! `BATCH_DOCUMENTS`, 50: a transport's batch, never a limit on the call), in order; each batch's scores land at
//! their documents' places, every document scored once, in the caller's order and never cut to a top few (FIX 9514).
//!
//! The old call answered the scores of its finished batches as a PARTIAL when a later batch failed, never as a full
//! list (`rerank/outcome.rs`, 109, FIX 11228): [`ended`] answers them with the failure as the terminal's `partial`
//! (the port's form since the offering pack's names of its third mend run). The old check of the call's line
//! before a later batch (`line_admits`) is the walk's and the payer's, not a wire's.

use crate::wire_common::{fail, is_limit_status, limit_failure};
use crate::forms::{CallKind, Failure, FailureClass, Message, Part, Role, SlotRequest, WireReply, WireRequest, WireResult};
use serde_json::{Value, json};

/// The path of a rerank request, after the route's base path.
pub const PATH: &str = "/rerank";

fn one_text(message: &Message) -> Option<&str> {
    match message.parts.as_slice() {
        [Part::Text { text, .. }] => Some(text),
        _ => None,
    }
}

/// Old `parts`: the query and the documents of a rerank call. Message 0 is the query, one text; each further
/// message is one document, one text (the port's form). A system message is not part of the protocol and is not
/// sent. A blank query, no document, a tool, a param or a provider option refuses the call.
pub fn query_and_documents(request: &SlotRequest) -> WireResult<(&str, Vec<&str>)> {
    let invalid = || fail(FailureClass::InvalidRequest, "rerank request");
    let mut messages = request.messages.iter().filter(|message| message.role != Role::System);
    let query = messages.next().and_then(one_text).ok_or_else(invalid)?;
    let documents = messages.map(one_text).collect::<Option<Vec<_>>>().ok_or_else(invalid)?;
    let carried = matches!(request.kind, CallKind::Rerank | CallKind::Score);
    if !carried || query.trim().is_empty() || documents.is_empty() || !request.tools.is_empty() || !request.params.is_empty() || !request.provider_options.is_empty() {
        return Err(invalid());
    }
    Ok((query, documents))
}

/// One provider request's documents, and where the first of them sits in the call (old `RerankBatch`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batch<'a> {
    pub offset: usize,
    pub documents: &'a [&'a str],
}

/// Old `rerank_batches`: `documents` in batches of at most `batch_documents` (one at least), in order.
pub fn batches<'a>(documents: &'a [&'a str], batch_documents: usize) -> impl Iterator<Item = Batch<'a>> + 'a {
    let size = batch_documents.max(1);
    documents.chunks(size).enumerate().map(move |(index, documents)| Batch { offset: index * size, documents })
}

/// Old `send_batch`, its request: the query and the batch's documents; every one of them is scored (`top_n` is
/// their count) and none is sent back.
pub fn batch_request(wire_model: &str, query: &str, batch: &Batch<'_>) -> WireRequest {
    let body = json!({ "model": wire_model, "query": query, "documents": batch.documents, "top_n": batch.documents.len(), "return_documents": false });
    WireRequest { method: "POST".into(), path: PATH.into(), query: Vec::new(), headers: vec![("content-type".into(), "application/json".into())], body: serde_json::to_vec(&body).expect("JSON values encode") }
}

/// Old `send_batch`, its reading: a status as one failure class (a limit refusal with its reset; 401 and 403
/// `auth`; another 4xx `invalid_request`; else `server_error`), then a score for each of the batch's `count`
/// documents and the tokens the provider counted (none when it counted none).
pub fn batch_answer(reply: WireReply<'_>, count: usize) -> WireResult<(Vec<f32>, Option<u64>)> {
    let body: Value = serde_json::from_slice(reply.body).unwrap_or(Value::Null);
    match reply.status {
        200..=299 => {}
        status if is_limit_status(status, &body) => return Err(limit_failure(status, reply.headers, &body)),
        401 | 403 => return Err(Failure::of(FailureClass::Auth)),
        400..=499 => return Err(Failure::of(FailureClass::InvalidRequest)),
        _ => return Err(Failure::of(FailureClass::ServerError)),
    }
    let scores = indexed_scores(&body, count).ok_or_else(|| fail(FailureClass::Empty, "scores"))?;
    // The old transport spoke to model servers that count tokens in `usage`. The hosted provider of this path
    // answers no `usage`: it bills in search units (`meta.billed_units.search_units`), which are not tokens and
    // are never counted as tokens here.
    // NAMES[model-routing]: the port's usage has no place for a unit that is no token (a search unit).
    let tokens = body.get("usage").and_then(|usage| usage.get("total_tokens").or_else(|| usage.get("prompt_tokens"))).and_then(Value::as_u64);
    Ok((scores, tokens))
}

/// Old `indexed_scores`: every document's score, in document order: each index once, each score a finite number.
/// Anything else is no answer.
pub fn indexed_scores(body: &Value, count: usize) -> Option<Vec<f32>> {
    let results = body.get("results")?.as_array()?;
    if results.len() != count {
        return None;
    }
    let mut scores = vec![None; count];
    for row in results {
        let index = usize::try_from(row.get("index")?.as_u64()?).ok()?;
        // A relevance score is compared, never summed: f32 holds its order.
        let score = row.get("relevance_score")?.as_f64()? as f32;
        if !score.is_finite() || scores.get(index)?.is_some() {
            return None;
        }
        scores[index] = Some(score);
    }
    scores.into_iter().collect()
}

/// Old `merge_indexed_scores`: lands a batch's `answered` scores, one for each document of it in order, at their
/// places in the call's `scores`, each place once. None when the batch answered for other documents than it sent.
pub fn merge(scores: &mut [Option<f32>], batch: &Batch<'_>, answered: Vec<f32>) -> Option<()> {
    if answered.len() != batch.documents.len() {
        return None;
    }
    for (index, score) in answered.into_iter().enumerate() {
        let place = scores.get_mut(batch.offset.checked_add(index)?)?;
        if place.is_some() {
            return None;
        }
        *place = Some(score);
    }
    Some(())
}

/// How a call whose batches ended answers (old `generate`'s end, FIX 11228). Every document scored: a whole
/// answer. A LATER batch failed: the scores of the batches before it, each under its document's own index, with
/// that failure as the terminal's `partial`, never a full list. The first batch failed: the call failed. A
/// document no batch scored, with no failure: an empty answer, never a shorter list.
pub fn ended(scores: &[Option<f32>], failed: Option<Failure>) -> WireResult<(Vec<Part>, Option<Failure>)> {
    let parts: Vec<Part> = scores.iter().enumerate().filter_map(|(index, score)| Some(Part::Score { index: u32::try_from(index).ok()?, score: (*score)? })).collect();
    match failed {
        Some(failure) if parts.is_empty() => Err(failure),
        Some(failure) => Ok((parts, Some(failure))),
        None if parts.len() == scores.len() => Ok((parts, None)),
        None => Err(fail(FailureClass::Empty, "scores")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{Route, limits_not_stated};
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    fn request(messages: Vec<(Role, Vec<&str>)>) -> SlotRequest {
        let route = Route { provider: "p".into(), codec: "cohere.rerank".into(), host: None, base_path: "/v1".into(), login: None };
        let messages = messages.into_iter().map(|(role, texts)| Message { role, parts: texts.into_iter().map(|text| Part::Text { text: text.into(), signature: None }).collect() }).collect();
        SlotRequest { kind: CallKind::Rerank, model: "stand-in-reranker".into(), route, messages, tools: Vec::new(), params: BTreeMap::new(), provider_options: BTreeMap::new(), schema: None, deadline: None, limits: limits_not_stated(), voice: None, raw_controls: Vec::new() }
    }

    proptest! {
        /// FIX 9514: whatever the count of documents and the size of a batch, every document is sent once, in the
        /// caller's order, and every score lands once at its own document's place.
        #[test]
        fn documents_go_in_batches_in_order_and_every_score_lands_once_at_its_own_place_fix_9514(count in 1usize..180, size in 0usize..70) {
            let texts: Vec<String> = (0..count).map(|n| format!("document {n}")).collect();
            let documents: Vec<&str> = texts.iter().map(String::as_str).collect();
            let mut scores = vec![None; count];
            let mut sent = Vec::new();
            for batch in batches(&documents, size) {
                prop_assert!(!batch.documents.is_empty() && batch.documents.len() <= size.max(1));
                sent.extend_from_slice(batch.documents);
                let answered: Vec<f32> = (0..batch.documents.len()).map(|index| (batch.offset + index) as f32).collect();
                prop_assert!(merge(&mut scores, &batch, answered.clone()).is_some());
                prop_assert!(merge(&mut scores, &batch, answered).is_none(), "a place is scored once");
            }
            prop_assert_eq!(&sent, &documents);
            let scores: Vec<f32> = scores.into_iter().collect::<Option<_>>().expect("every document scored");
            prop_assert!(scores.iter().enumerate().all(|(index, score)| *score == index as f32));
        }
    }

    #[test]
    fn a_rerank_call_is_one_query_and_its_documents_and_a_batch_asks_a_score_for_every_one() {
        let call = request(vec![(Role::System, vec!["an instruction"]), (Role::User, vec!["the query"]), (Role::User, vec!["first"]), (Role::User, vec!["second"])]);
        let (query, documents) = query_and_documents(&call).unwrap();
        assert_eq!((query, &documents[..]), ("the query", &["first", "second"][..]), "the system message is not sent");
        let batch = batches(&documents, 50).next().unwrap();
        let sent = batch_request("stand-in-reranker", query, &batch);
        assert_eq!((sent.method.as_str(), sent.path.as_str()), ("POST", PATH));
        let body: Value = serde_json::from_slice(&sent.body).unwrap();
        assert_eq!(body, json!({ "model": "stand-in-reranker", "query": "the query", "documents": ["first", "second"], "top_n": 2, "return_documents": false }));
        let mut with_param = call.clone();
        with_param.params.insert("top_n".into(), "1".into());
        for refused in [request(vec![(Role::User, vec![" "]), (Role::User, vec!["d"])]), request(vec![(Role::User, vec!["q"])]), request(vec![(Role::User, vec!["q"]), (Role::User, vec!["a", "b"])]), with_param] {
            assert_eq!(query_and_documents(&refused).unwrap_err().class, FailureClass::InvalidRequest);
        }
    }

    #[test]
    fn a_batch_answer_scores_each_index_once_and_a_status_is_one_failure_class() {
        let reply = |status: u16, headers: &[(String, String)], body: Value| batch_answer(WireReply { status, headers, body: &serde_json::to_vec(&body).unwrap() }, 2);
        let good = json!({ "results": [{ "index": 1, "relevance_score": 0.25 }, { "index": 0, "relevance_score": 0.75 }], "usage": { "total_tokens": 12 } });
        assert_eq!(reply(200, &[], good).unwrap(), (vec![0.75, 0.25], Some(12)));
        let no_usage = json!({ "results": [{ "index": 0, "relevance_score": 1.0 }, { "index": 1, "relevance_score": 0.0 }] });
        assert_eq!(reply(200, &[], no_usage).unwrap().1, None, "no tokens are guessed");
        // The hosted provider's documented answer of this path: scores by index, billed in search units, no `usage`.
        let hosted = json!({ "id": "stand-in-id", "results": [{ "index": 1, "relevance_score": 0.5 }, { "index": 0, "relevance_score": 0.9 }], "meta": { "api_version": { "version": "1" }, "billed_units": { "search_units": 1 } } });
        assert_eq!(reply(200, &[], hosted).unwrap(), (vec![0.9, 0.5], None), "a search unit is not a token");
        for bad in [
            json!({ "results": [{ "index": 0, "relevance_score": 0.5 }] }),
            json!({ "results": [{ "index": 0, "relevance_score": 0.5 }, { "index": 0, "relevance_score": 0.4 }] }),
            json!({ "results": [{ "index": 0, "relevance_score": 0.5 }, { "index": 2, "relevance_score": 0.4 }] }),
            json!({ "results": [{ "index": 0, "relevance_score": 0.5 }, { "index": 1, "relevance_score": "high" }] }),
        ] {
            assert_eq!(reply(200, &[], bad).unwrap_err().class, FailureClass::Empty);
        }
        let wait = [("retry-after".to_string(), "30".to_string())];
        let limited = reply(429, &wait, json!({ "message": "too many requests" })).unwrap_err();
        assert_eq!((limited.class, limited.retry_after_secs), (FailureClass::RateLimited, Some(30)));
        assert_eq!(reply(401, &[], json!({})).unwrap_err().class, FailureClass::Auth);
        assert_eq!(reply(422, &[], json!({})).unwrap_err().class, FailureClass::InvalidRequest);
        assert_eq!(reply(503, &[], json!({})).unwrap_err().class, FailureClass::ServerError);
    }

    /// Old FIX 11228 (`crates/oneiron-server/src/models/rerank.rs`, the end of `generate`): a later batch that
    /// fails leaves the finished batches' scores, each at its own document, as a partial answer with the failure
    /// beside it; a first batch that fails fails the call; a document nobody scored is never a whole answer.
    #[test]
    fn a_later_batch_that_fails_leaves_the_finished_scores_at_their_own_places_as_a_partial_answer() {
        let failure = Failure::of(FailureClass::ServerError);
        let (parts, partial) = ended(&[Some(0.5), Some(0.25), None, None], Some(failure.clone())).unwrap();
        assert_eq!(parts, vec![Part::Score { index: 0, score: 0.5 }, Part::Score { index: 1, score: 0.25 }]);
        assert_eq!(partial, Some(failure.clone()));
        assert_eq!(ended(&[None, None], Some(failure.clone())), Err(failure), "the first batch failed: the call failed");
        let (whole, partial) = ended(&[Some(0.5), Some(0.25)], None).unwrap();
        assert_eq!((whole.len(), partial), (2, None));
        assert_eq!(ended(&[Some(0.5), None], None).unwrap_err().class, FailureClass::Empty, "an unscored document is never a whole answer");
    }
}
