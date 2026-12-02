//! `critic.get` and `critic.list` (REWRITE of the old `critic/review/doors.rs`): the view the Gate
//! narrowed gives only rows the reader may read; a review out of the call's place answers as none.

use super::{CriticBody, findings_written, output, parts_of, review_at, review_key, review_prefix, reviews_of, row_in_form};
use crate::forms::{FindingBody, FindingSeen, GetArgs, ListArgs, OutcomeBody, ReviewBody, ReviewListed, ReviewSeen, ReviewsSeen, TriageBody};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Row, View};
use core_pack_api::{ActContext, Answer};

/// The largest page `critic.list` answers: a ceiling in code that keeps one read short; no policy. A `count` of 0
/// gives this many; a larger `count` is refused, naming it.
const LIST_PAGE_CEILING: u32 = 1_000;

impl CriticBody {
    pub(super) fn get(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let (_, args): (_, GetArgs) = self.input(&verbs::GET, cx, input)?;
        let (_, mut body) = review_at(view, cx, &args.review)?;
        // The count of findings written, as the answer has always carried it: from the review's rows, not its own field.
        body.findings = findings_written(view, &args.review);
        let findings = parts_of::<FindingBody>(view, &kinds::FINDING, &args.review)?.into_iter().map(|(finding, body)| FindingSeen { finding, body }).collect();
        let seen = ReviewSeen {
            review: args.review,
            body,
            findings,
            triages: parts_of::<TriageBody>(view, &kinds::TRIAGE, &args.review)?,
            outcomes: parts_of::<OutcomeBody>(view, &kinds::OUTCOME, &args.review)?,
        };
        Ok(Answer { output: output(&seen), batch: Batch::new(), ..Answer::default() })
    }

    pub(super) fn list(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let (_, args): (_, ListArgs) = self.input(&verbs::LIST, cx, input)?;
        if args.count > LIST_PAGE_CEILING {
            return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("critic.list answers at most {LIST_PAGE_CEILING} reviews in one page (a ceiling in code)")));
        }
        let page = if args.count == 0 { LIST_PAGE_CEILING } else { args.count } as usize;
        let mut seen = ReviewsSeen::default();
        // The reviews of one row are read by that row's prefix; with no row named, every review at the place.
        let rows: Vec<(Id, Row)> = match &args.subject {
            Some(subject) => reviews_of(view, subject).into_iter().filter_map(|review| Some((review, view.get(&review_key(&review))?))).collect(),
            None => view.scan(&kinds::REVIEW, &[]).into_iter().filter_map(|(key, row)| Some((Id::from_stored(&key)?, row))).collect(),
        };
        for (review, row) in rows {
            if !row.place.is_inside(&cx.place) {
                continue;
            }
            let body: ReviewBody = row_in_form(&row)?;
            if seen.reviews.len() == page {
                seen.more = true;
                break;
            }
            let prefix = review_prefix(&review);
            seen.reviews.push(ReviewListed {
                review,
                subject: body.subject,
                findings: view.scan(&kinds::FINDING, &prefix).len() as u32,
                triaged: !view.scan(&kinds::TRIAGE, &prefix).is_empty(),
                outcomes: view.scan(&kinds::OUTCOME, &prefix).len() as u32,
            });
        }
        Ok(Answer { output: output(&seen), batch: Batch::new(), ..Answer::default() })
    }
}
