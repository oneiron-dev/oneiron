//! Updates: `hubs.update.check`, the job `hubs.update`, `hubs.update.settle`, `hubs.updates`. Old rules
//! (`update_proposal`): the policy of the ref decides first; an update for something that came through another
//! ref changes nothing; an update that needs more than the version in use changes nothing until its ask is
//! answered. What a package needs is read by its taker, and no operation of `hubs.taker` tells this pack yet: so
//! every newer hash counts as needing more, it is PROPOSED, and a person's `hubs.update.settle` is the answer.
//! The package of a proposal is kept by its hash at the look, so the bytes that are taken are the bytes proposed.

use super::package::Fetching;
use super::take::Taking;
use super::{HubsBody, done, draft, encode, key_of_this_act, origin_prefix, own_row, own_rows, ref_key, stored, under_hash, updates_prefix};
use crate::forms::{HubArgs, PackageOfRef, RefArgs, RefRow, UpdateRow, UpdateSeen, UpdateSettle, UpdateSettled, UpdateState, UpdatesChecked};
use crate::update_proposal::{UpdatePlan, plan_update};
use crate::{kinds, purposes, receipt_words, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, HeldAct};

/// The prefix of a ref's update rows: under its hub, by the fingerprint of the ref's text. A proposal is written
/// at a key of its own act under it (a key an erase closed stays shut, and the next newer hash must still find a
/// place), and the one before it is deleted: one row per ref stands.
fn update_prefix(hub: &Id, ref_string: &str) -> Vec<u8> {
    [&updates_prefix(hub)[..], &Id::of(purposes::REF, &[ref_string.as_bytes()]).to_stored(), b"/"].concat()
}

/// The update row of a ref that stands, as the act may see it.
fn standing_update(view: &dyn View, cx: &ActContext, hub: &Id, ref_string: &str) -> Option<(RowKey, Row, UpdateRow)> {
    own_rows(view, cx, &kinds::UPDATE, &update_prefix(hub, ref_string)).into_iter().filter_map(|(key, row)| stored::<UpdateRow>(&row).ok().map(|update| (key, row, update))).next_back()
}

fn no_such_update() -> Refusal {
    Refusal::new(words::NO_SUCH_UPDATE, "no update of that ref is proposed here, or it was taken already")
}

/// What one look for an update comes to.
enum Looked {
    Waiting(HeldAct),
    Looked { batch: Batch, proposed: bool },
}

impl HubsBody {
    /// One look: the ref is fetched as `hubs.fetch` fetches it; a hash that is not the one taken from this ref
    /// is an update, proposed once. A ref nothing was taken from has nothing to update.
    fn look(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &RefArgs) -> Result<Looked, Refusal> {
        let (kept, batch, followed, place) = match self.fetch_ref(cx, view, core, args)? {
            Fetching::Waiting(held) => return Ok(Looked::Waiting(held)),
            Fetching::Kept { kept, batch, followed, place } => (kept, batch, followed, place),
        };
        let nothing = |batch| Ok(Looked::Looked { batch, proposed: false });
        let Some(in_use) = followed.latest_taken.filter(|taken| *taken != kept.content_hash) else {
            return nothing(batch);
        };
        // The same hash is proposed once: a proposal that stands, was taken or was declined is not written again.
        let standing = standing_update(view, cx, &args.hub, &followed.ref_string);
        if standing.as_ref().is_some_and(|(_, _, row)| row.content_hash == kept.content_hash) {
            return nothing(batch);
        }
        // Whether the thing in use came through this hub and ref: none when it has no origin row at all.
        // The exact prefix of this hub and ref is read first; the hash's other origins only when it holds none.
        let from_this_ref = !own_rows(view, cx, &kinds::ORIGIN, &origin_prefix(&in_use, &args.hub, &followed.ref_string)).is_empty();
        let origin_matches = if from_this_ref { Some(true) } else { (!own_rows(view, cx, &kinds::ORIGIN, &under_hash(&in_use)).is_empty()).then_some(false) };
        let needs_more = true;
        match plan_update(followed.policy, origin_matches, needs_more, false, false) {
            UpdatePlan::RefusedByPolicy => nothing(batch),
            UpdatePlan::Take { .. } | UpdatePlan::Propose => {
                let key = key_of_this_act(kinds::UPDATE, &update_prefix(&args.hub, &followed.ref_string), cx);
                let row = UpdateRow { hub: args.hub, ref_string: followed.ref_string.clone(), in_use, content_hash: kept.content_hash, state: UpdateState::Proposed };
                let batch = standing.into_iter().filter(|(earlier, _, _)| *earlier != key).fold(batch.put(draft(key.clone(), kinds::UPDATE, place, &row)?), |batch, (earlier, _, _)| batch.delete(earlier));
                Ok(Looked::Looked { batch, proposed: true })
            }
        }
    }

    /// `hubs.update.check`: one followed ref.
    pub(super) fn update_check(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: RefArgs) -> Result<Answer, Refusal> {
        match self.look(cx, view, core, &args)? {
            Looked::Waiting(held) => Ok(Answer::waiting_on(held)),
            Looked::Looked { batch, proposed } => checked(UpdatesChecked { refs: 1, proposed: u32::from(proposed), refused: 0 }, batch),
        }
    }

    /// The job `hubs.update`, and the same verb by hand: every followed ref the act may see from which something
    /// was taken, in key order. A ref whose look is refused (its hub did not answer, the bytes are not the pin)
    /// is counted and the others go on.
    pub(super) fn update_job(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let mut out = UpdatesChecked { refs: 0, proposed: 0, refused: 0 };
        let mut batch = Batch::new();
        for (key, row) in own_rows(view, cx, &kinds::REF, &[]) {
            let (Some(hub), Ok(followed)) = (key.key.get(..33).and_then(Id::from_stored), stored::<RefRow>(&row)) else { continue };
            if followed.latest_taken.is_none() {
                continue;
            }
            out.refs += 1;
            match self.look(cx, view, core, &RefArgs { hub, ref_string: followed.ref_string }) {
                Ok(Looked::Waiting(held)) => return Ok(Answer::waiting_on(held)),
                Ok(Looked::Looked { batch: looked, proposed }) => {
                    batch = batch.and(looked);
                    out.proposed += u32::from(proposed);
                }
                Err(_) => out.refused += 1,
            }
        }
        checked(out, batch)
    }

    /// `hubs.update.settle`: a person's answer to a proposed update. Taken: the proposed package goes to its
    /// taker as `hubs.take` hands it. Declined: nothing changes; the other answer takes a decline back.
    /// Old rule (the old settlement door: "hub update proposal pin changed", "proposal changed during its fetch",
    /// "ref policy changed"): the settlement is of the proposal that was shown, for the ref as it stood, and for
    /// the hash that is in use today; each is checked here, before the taker is called.
    pub(super) fn update_settle(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: UpdateSettle) -> Result<Answer, Refusal> {
        let (key, row, update) = standing_update(view, cx, &args.hub, &args.ref_string).ok_or_else(no_such_update)?;
        if update.state == UpdateState::Taken {
            return Err(no_such_update());
        }
        let changed = |what: &str| Refusal::new(words::UPDATE_CHANGED, format!("{what} since the update was shown: nothing was taken; read hubs.updates again"));
        if row.version() != args.proposal {
            return Err(changed("another proposal replaced this one, or its state changed,"));
        }
        let followed = own_row(view, cx, &ref_key(&args.hub, &args.ref_string)).ok_or_else(|| changed("the followed ref was removed"))?;
        if followed.version() != args.ref_version {
            return Err(changed("the followed ref's row changed (its pin, its policy or what was taken from it)"));
        }
        if stored::<RefRow>(&followed)?.latest_taken.as_deref() != Some(update.in_use.as_str()) {
            return Err(changed("the hash in use is no longer the one the update was proposed for"));
        }
        if !args.take {
            let declined = UpdateRow { state: UpdateState::Declined, ..update };
            return done(&UpdateSettled { state: UpdateState::Declined, taken: None }, Batch::new().put(draft(key, kinds::UPDATE, row.place, &declined)?));
        }
        match self.take_package(cx, view, core, &PackageOfRef { hub: args.hub, ref_string: args.ref_string, content_hash: update.content_hash.clone() })? {
            Taking::Waiting(held) => Ok(Answer::waiting_on(held)),
            Taking::Taken { taken, batch } => {
                let settled = UpdateRow { state: UpdateState::Taken, ..update };
                Ok(done(&UpdateSettled { state: UpdateState::Taken, taken }, batch.put(draft(key, kinds::UPDATE, row.place, &settled)?))?.ending_in(receipt_words::TAKEN))
            }
        }
    }

    /// `hubs.updates`: the update rows of one hub, each with what a settlement of it names: the version of the
    /// proposal's row and of its followed ref's row. An update whose ref is not shown cannot be settled and is
    /// not listed.
    pub(super) fn updates(&self, cx: &ActContext, view: &dyn View, args: HubArgs) -> Result<Answer, Refusal> {
        let seen = |(_, row): &(RowKey, Row)| {
            let update: UpdateRow = stored(row).ok()?;
            let ref_version = own_row(view, cx, &ref_key(&update.hub, &update.ref_string))?.version();
            Some(UpdateSeen { update, proposal: row.version(), ref_version })
        };
        let updates: Vec<UpdateSeen> = own_rows(view, cx, &kinds::UPDATE, &updates_prefix(&args.hub)).iter().filter_map(seen).collect();
        Ok(Answer { output: encode(&updates), ..Answer::default() })
    }
}

fn checked(out: UpdatesChecked, batch: Batch) -> Result<Answer, Refusal> {
    let answer = done(&out, batch)?;
    Ok(if out.proposed > 0 { answer.ending_in(receipt_words::UPDATE_PROPOSED) } else { answer })
}
