//! A Responses continuation is valid only on the same route, for the same run and
//! an exact extension of the history. Keep fingerprints, never the transcript.

use super::{Wire, WireBody, kinds, owner_store, words};
use crate::forms::{ChainRow, Message, Role, SlotAnswer, SlotRequest};
use crate::responses::{self, ResponsesChain};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Saved {
    head: ChainRow,
    digests: Vec<Id>,
}

#[derive(Default)]
pub(super) struct Chain {
    pub prior: ResponsesChain,
    slot: Option<(RowKey, Expected)>,
}

impl WireBody {
    pub(super) fn chain(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        request: &SlotRequest,
        route_name: Option<&str>,
        endpoint: Option<Id>,
    ) -> Result<Chain, Refusal> {
        if self.wire != Wire::Responses || !owner_store(cx) {
            return Ok(Chain::default());
        }
        // Direct calls have no proved common run. Never share their ids across acts.
        let scope = (
            core.agent_run().map_or(cx.act, |run| run.id),
            cx.actor,
            cx.for_whom,
            cx.place,
            &request.route,
            route_name,
            endpoint,
            &request.model,
        );
        let bytes = postcard::to_allocvec(&scope).expect("plain data");
        let id = Id::of(Purpose::new("wire_responses.chain"), &[&bytes]);
        let key = RowKey::new(kinds::TABLE_RESPONSES_CHAIN, id.to_stored().to_vec());
        let mut prior = ResponsesChain::default();
        let mut expected = Expected::Absent;
        if let Some(row) = view.get(&key).filter(|row| row.place == cx.place) {
            let saved: Saved = row
                .read_in_form()
                .map_err(|_| self.refusal(words::UNREADABLE, "the Responses chain"))?;
            expected = Expected::Version(row.version());
            prior.response_id = Some(saved.head.provider_answer_id);
            prior.digests = saved.digests;
        }
        Ok(Chain {
            prior,
            slot: Some((key, expected)),
        })
    }
}

impl Chain {
    pub fn finish(
        self,
        cx: &ActContext,
        request: &SlotRequest,
        id: Option<&str>,
        answer: &SlotAnswer,
    ) -> Answer {
        let mut result = super::answered(answer);
        let Some((key, expected)) = self.slot else {
            return result;
        };
        // An unreadable answer or a forgotten id must not chain the next turn.
        let batch = match (answer, id.filter(|id| !id.trim().is_empty())) {
            (SlotAnswer::Served { parts, .. }, Some(id)) => {
                let message = Message {
                    role: Role::Assistant,
                    parts: parts.clone(),
                };
                let mut items = responses::input_items(request);
                items.extend(responses::items_of(&message));
                let saved = Saved {
                    head: ChainRow {
                        provider_answer_id: id.into(),
                        answered_at: cx.at,
                    },
                    digests: responses::item_digests(&items),
                };
                let draft = Draft::in_form(key.clone(), kinds::RESPONSES_CHAIN, cx.place, &saved)
                    .expect("plain data");
                Batch::new().put(draft)
            }
            _ if expected != Expected::Absent => Batch::new().delete(key.clone()),
            _ => return result,
        };
        result.batch = batch.expect(key, expected);
        result
    }
}
