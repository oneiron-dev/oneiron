//! An outside filing is evidence, not an act on the subject. Only the last filing counts,
//! and the Owner's policy is checked again at every read.

use crate::body::out;
use crate::forms::{
    Filing, ReviewArgs, ReviewDecision, ReviewPhase, ReviewRead, ReviewReceipt, ReviewRule,
    ReviewSeen, ReviewStatus, ReviewSubject,
};
use crate::{FILING_ROW, REVIEW_KEY_ROW, REVIEW_ROW, keys, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

#[derive(Serialize, Deserialize)]
struct Question {
    issuer: Id,
    subject: ReviewSubject,
}

fn refused(why: &str) -> Refusal {
    Refusal::new(words::REVIEW_REFUSED, why.to_owned())
}

fn decode<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Result<T, Refusal> {
    let value = postcard::from_bytes(bytes).map_err(|_| refused("invalid review input"))?;
    if out(&value) != bytes {
        return Err(refused("noncanonical review input"));
    }
    Ok(value)
}

fn commit(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn valid(subject: &ReviewSubject, place: Place) -> bool {
    subject.place == place
        && !subject.manifest.is_empty()
        && !subject.work.is_empty()
        && subject
            .work
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && commit(&subject.base)
        && commit(&subject.hand_in)
}

fn empowered(cx: &ActContext, subject: &ReviewSubject, referee: Id) -> bool {
    let Some(Value::Text(policy)) = cx.settings.get(&keys::REVIEW_POLICY) else {
        return false;
    };
    let rule = ReviewRule {
        place: cx.place,
        phase: subject.phase,
        policy: subject.policy,
        referee,
    };
    serde_json::from_str::<Vec<ReviewRule>>(policy).is_ok_and(|rules| rules.contains(&rule))
}

fn load(view: &dyn View, place: Place, request: Id) -> Result<(Question, Vec<Filing>), Refusal> {
    let question = view
        .get(&RowKey::by_id(REVIEW_ROW, request))
        .filter(|row| row.place == place)
        .and_then(|row| row.read())
        .ok_or_else(|| refused("no review request here"))?;
    let history = view
        .scan(&FILING_ROW, &request.to_stored())
        .into_iter()
        .filter(|(_, row)| row.place == place)
        .map(|(_, row)| row.read().ok_or_else(|| refused("unreadable filing")))
        .collect::<Result<_, _>>()?;
    Ok((question, history))
}

/// The questions asked outside about a work in the phase `Ahead` at this place, for its landing to read again in its
/// turn. Which of them is about the commit it would push, and what became of each, is judged there.
pub(crate) fn ahead_of(view: &dyn View, place: Place, work: &str) -> Vec<Id> {
    view.scan(&REVIEW_ROW, b"")
        .into_iter()
        .filter(|(_, row)| row.place == place)
        .filter_map(|(key, row)| Some((key, row.read::<Question>()?.subject)))
        .filter(|(_, subject)| subject.work == work && subject.phase == ReviewPhase::Ahead)
        .filter_map(|(key, _)| Id::from_stored(&key))
        .collect()
}

fn entry(cx: &ActContext, view: &dyn View, actor: Id, args: &ReviewArgs) -> Result<Draft, Refusal> {
    match args {
        ReviewArgs::Request { subject, .. } => {
            if !valid(subject, cx.place) {
                return Err(refused("invalid review subject"));
            }
            let question = Question {
                issuer: actor,
                subject: subject.clone(),
            };
            Ok(Draft::of(
                RowKey::by_id(REVIEW_ROW, cx.act),
                REVIEW_ROW,
                cx.place,
                &question,
            ))
        }
        ReviewArgs::File {
            request,
            issuer,
            subject,
            decision,
            supersedes,
            ..
        } => {
            let (q, history) = load(view, cx.place, *request)?;
            if q.issuer != *issuer || q.subject != *subject {
                return Err(refused("filing does not match the request"));
            }
            if actor == q.issuer || !empowered(cx, &q.subject, actor) {
                return Err(refused("not an empowered outside referee"));
            }
            if *supersedes != history.last().map(|f| f.id) {
                return Err(refused("filing must supersede the latest filing"));
            }
            // View scans in key order. An absent next revision also guards against racing filers.
            let mut key = request.to_stored().to_vec();
            key.push(b'/');
            key.extend_from_slice(&(history.len() as u64).to_be_bytes());
            let filing = Filing {
                id: cx.act,
                reviewer: actor,
                decision: *decision,
                supersedes: *supersedes,
            };
            Ok(Draft::of(
                RowKey::new(FILING_ROW, key),
                FILING_ROW,
                cx.place,
                &filing,
            ))
        }
    }
}

pub(crate) fn write(cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
    let actor = cx
        .actor
        .person_id()
        .filter(|_| cx.actor == cx.for_whom)
        .ok_or_else(|| refused("review requires the person's own act"))?;
    let args: ReviewArgs = decode(&decode::<ActInput>(input)?.args)?;
    let key = match &args {
        ReviewArgs::Request { key, .. } | ReviewArgs::File { key, .. } => key,
    };
    let replay = RowKey::new(REVIEW_KEY_ROW, out(&(actor, cx.place, key)));
    if let Some(row) = view.get(&replay) {
        let (original, id) = row
            .read::<(ReviewArgs, Id)>()
            .ok_or_else(|| refused("unreadable review key"))?;
        if original != args {
            return Err(refused("review key already used for different arguments"));
        }
        return Ok(Answer {
            output: out(&ReviewReceipt { id }),
            ..Answer::default()
        });
    }
    let draft = entry(cx, view, actor, &args)?;
    let batch = Batch::new()
        .expect(replay.clone(), Expected::Absent)
        .expect(draft.key.clone(), Expected::Absent)
        .put(draft)
        .put(Draft::of(replay, REVIEW_KEY_ROW, cx.place, &(args, cx.act)));
    Ok(Answer {
        batch,
        output: out(&ReviewReceipt { id: cx.act }),
        ..Answer::default()
    })
}

pub(crate) fn read(cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
    let ReviewRead { request } = decode(&decode::<ActInput>(input)?.args)?;
    let (Question { issuer, subject }, history) = load(view, cx.place, request)?;
    let (status, effective) = match history.last() {
        None => (ReviewStatus::Pending, None),
        Some(f) if !empowered(cx, &subject, f.reviewer) => (ReviewStatus::Stale, None),
        Some(f) => {
            let status = match f.decision {
                ReviewDecision::Approve => ReviewStatus::Cleared,
                ReviewDecision::Reject => ReviewStatus::Dissent,
            };
            (status, Some(f.id))
        }
    };
    let seen = ReviewSeen {
        request,
        issuer,
        subject,
        status,
        history,
        effective,
    };
    Ok(Answer {
        output: out(&seen),
        ..Answer::default()
    })
}
