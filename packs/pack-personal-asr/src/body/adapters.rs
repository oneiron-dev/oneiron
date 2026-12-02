//! A person's adapters: the list, the promotion of a candidate that is better, and the way back in one act.

use super::{AsrBody, adapters_of, answer, draft, in_force, person, place_of, rows_anywhere};
use crate::forms::{AdapterRef, AdapterSeen, AdaptersListed, InForce};
use crate::rows::{self, AdapterRow, AdapterState};
use crate::scoring;
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer};

/// The numbers a candidate is compared with: those of the adapter in force on the same held-out clips, or the stock
/// base's when none is in force. In force since the candidate was measured: it is not compared (measure again).
/// A candidate with no numbers is compared with nothing.
pub(crate) fn compared_with(candidate: &AdapterRow, now: Option<&AdapterRow>) -> Result<rows::Numbers, scoring::NotBetter> {
    if candidate.numbers.clips == 0 {
        return Err(scoring::NotBetter::NoNumbers);
    }
    match (now, candidate.against) {
        (None, _) => Ok(candidate.stock),
        (Some(now), Some((version, numbers))) if now.version == version => Ok(numbers),
        (Some(_), _) => Err(scoring::NotBetter::OtherClips),
    }
}

/// The batch that puts `next` in force and retires `now`; `next.before` is set to `before`. Each row stays where it
/// stands; a new one (a candidate the settle job promotes as it writes it) is written at `new_at`.
pub(crate) fn put_in_force(mut batch: Batch, view: &dyn View, new_at: Place, person: Id, next: &AdapterRow, now: Option<&AdapterRow>, before: Option<u32>) -> Batch {
    if let Some(now) = now {
        let key = rows::adapter_key(person, now.run);
        let retired = AdapterRow { state: AdapterState::Retired, ..now.clone() };
        batch = batch.put(draft(key.clone(), kinds::ADAPTER, place_of(view, &key, new_at), &retired));
    }
    let key = rows::adapter_key(person, next.run);
    let next = AdapterRow { state: AdapterState::InForce, before, ..next.clone() };
    batch.put(draft(key.clone(), kinds::ADAPTER, place_of(view, &key, new_at), &next))
}

impl AsrBody {
    pub(super) fn adapters_list(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let () = self.args(&verbs::ADAPTERS_LIST, cx, input)?;
        let person = person(cx)?;
        let adapters = adapters_of(view, person, cx)
            .into_iter()
            .map(|a| AdapterSeen { version: a.version, base: a.base, run: a.run, bytes: a.bytes, hash: a.blob, numbers: a.numbers, state: a.state })
            .collect();
        Ok(answer(&AdaptersListed { adapters }, Batch::new()))
    }

    pub(super) fn adapter_promote(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let AdapterRef { version } = self.args(&verbs::ADAPTER_PROMOTE, cx, input)?;
        let person = person(cx)?;
        let adapters = adapters_of(view, person, cx);
        let candidate = adapters.iter().find(|a| a.version == version).ok_or_else(|| Refusal::new(words::NO_SUCH_ADAPTER, "no adapter of that version stands for this person here"))?;
        if candidate.state != AdapterState::Candidate {
            return Err(Refusal::new(words::NOT_A_CANDIDATE, "that version is not a candidate"));
        }
        // The version in force is the person's at ANY place: promoted from a facet where it does not stand, the
        // retire of it is outside the act's place and the Gate refuses the whole act; never two in force.
        let everywhere: Vec<AdapterRow> = rows_anywhere(view, &kinds::ADAPTER, person, "adapter");
        let now = in_force(&everywhere);
        let not_better = |nb: scoring::NotBetter| Refusal::new(words::NOT_BETTER, format!("not promoted: {}", nb.says()));
        let against = compared_with(candidate, now).map_err(not_better)?;
        scoring::verdict(&candidate.numbers, &against).map_err(not_better)?;
        let before = now.map(|a| a.version);
        Ok(answer(&InForce { version, before }, put_in_force(Batch::new(), view, cx.place, person, candidate, now, before)))
    }

    pub(super) fn adapter_back(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let () = self.args(&verbs::ADAPTER_BACK, cx, input)?;
        let person = person(cx)?;
        let adapters = adapters_of(view, person, cx);
        let no_earlier = || Refusal::new(words::NO_EARLIER_VERSION, "no earlier version stands for this person here");
        let now = in_force(&adapters).ok_or_else(no_earlier)?;
        let earlier = now.before.and_then(|v| adapters.iter().find(|a| a.version == v)).ok_or_else(no_earlier)?;
        // The earlier version keeps the version it was put in force after: going back again walks further back.
        let batch = put_in_force(Batch::new(), view, cx.place, person, earlier, Some(now), earlier.before);
        Ok(answer(&InForce { version: earlier.version, before: Some(now.version) }, batch))
    }
}
