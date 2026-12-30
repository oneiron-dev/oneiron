//! Updates: `hubs.update.check`, the job `hubs.update`, `hubs.update.settle`, `hubs.updates`. Old rules
//! (`update_proposal`): the policy of the ref decides first; an update for something that came through another
//! ref changes nothing; an update that needs more than the version in use changes nothing until its ask is
//! answered. Only an opted-in ref with two readable surfaces can take without an answer.
//! The package of a proposal is kept by its hash at the look, so the bytes that are taken are the bytes proposed.

use super::package::{Fetching, files_of, package_shown};
use super::scan::SKILL_RECORD;
use super::take::Taking;
use super::{
    HubsBody, done, draft, encode, key_of_this_act, origin_prefix, own_row, own_rows, ref_key,
    stored, under_hash, updates_prefix,
};
use crate::forms::{
    HubArgs, PackageFile, PackageOfRef, RefArgs, RefRow, UpdateRow, UpdateSeen, UpdateSettle,
    UpdateSettled, UpdateState, UpdatesChecked,
};
use crate::static_scan::capability_surface;
use crate::update_proposal::{CapabilitySurface, UpdatePlan, plan_update};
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

fn surface(files: &[PackageFile]) -> Option<CapabilitySurface> {
    let record = files.iter().find(|file| file.path == SKILL_RECORD)?;
    capability_surface(&record.content)
}

/// No baseline (including a drop or a take before caching began) means ask.
/// Compare only the bytes taken from this source, never another ref's package.
fn in_use_surface(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    of: &PackageOfRef,
    followed: &RefRow,
) -> Option<CapabilitySurface> {
    let (key, _, package) = package_shown(view, cx, of).ok()?;
    if package.kind != followed.kind || package.taker != followed.taker
        || package.hub != of.hub || package.ref_string != of.ref_string
        || package.resolved.as_ref().is_some_and(|r| r.member.member_path != SKILL_RECORD)
    {
        return None;
    }
    let files = files_of(view, core, &key, &package).ok()?;
    let parts = files.iter().map(|f| (f.path.as_str(), f.content.as_slice()));
    if crate::package_tree::tree_hash(parts).ok()? != of.content_hash {
        return None;
    }
    surface(&files)
}

impl HubsBody {
    /// A new hash on a ref already in use is taken or proposed once.
    fn look(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: &RefArgs,
    ) -> Result<Looked, Refusal> {
        let fetched = self.fetch_ref(cx, view, core, args)?;
        let (kept, mut batch, seen, followed, place, fresh) = match fetched {
            Fetching::Waiting(held) => return Ok(Looked::Waiting(held)),
            Fetching::Kept { kept, batch, seen, followed, place, fresh } => {
                (kept, batch, seen, followed, place, fresh)
            }
        };
        let nothing = |batch| Ok(Looked::Looked { batch, proposed: false });
        let Some(in_use) = followed.latest_taken.as_deref().filter(|h| *h != kept.content_hash) else {
            return nothing(batch.and(seen));
        };
        // Do not reopen a standing, taken or declined update of these same bytes.
        let standing = standing_update(view, cx, &args.hub, &followed.ref_string);
        if standing.as_ref().is_some_and(|(_, _, row)| row.content_hash == kept.content_hash) {
            return nothing(batch.and(seen));
        }
        let prefix = origin_prefix(in_use, &args.hub, &followed.ref_string);
        let origin_matches = if !own_rows(view, cx, &kinds::ORIGIN, &prefix).is_empty() {
            Some(true)
        } else {
            (!own_rows(view, cx, &kinds::ORIGIN, &under_hash(in_use)).is_empty()).then_some(false)
        };
        let package = |hash: &str| PackageOfRef {
            hub: args.hub,
            ref_string: followed.ref_string.clone(),
            content_hash: hash.to_owned(),
        };
        let needs_more = !followed.take_updates || !surface(&fresh.files).is_some_and(|new| {
            in_use_surface(cx, view, core, &package(in_use), &followed)
                .is_some_and(|prior| new.is_same_or_narrower_than(&prior))
        });
        let plan = plan_update(followed.policy, origin_matches, needs_more, false, false);
        let (state, changes) = match plan {
            UpdatePlan::RefusedByPolicy => return nothing(batch.and(seen)),
            UpdatePlan::Propose => (UpdateState::Proposed, seen),
            UpdatePlan::Take { propose_if_refused } => {
                let of = package(&kept.content_hash);
                match self.take_package(cx, view, core, &of, Some(fresh)) {
                    Ok(Taking::Waiting(held)) => return Ok(Looked::Waiting(held)),
                    Ok(Taking::Taken { batch: taken_batch, .. }) => {
                        (UpdateState::Taken, taken_batch)
                    }
                    Err(_) if propose_if_refused => (UpdateState::Proposed, seen),
                    Err(err) => return Err(err),
                }
            }
        };
        batch = batch.and(changes);
        let prefix = update_prefix(&args.hub, &followed.ref_string);
        let key = key_of_this_act(kinds::UPDATE, &prefix, cx);
        let row = UpdateRow {
            hub: args.hub,
            ref_string: followed.ref_string,
            in_use: in_use.to_owned(),
            content_hash: kept.content_hash,
            state,
        };
        if let Some((earlier, _, _)) = standing.filter(|(earlier, _, _)| *earlier != key) {
            batch = batch.delete(earlier);
        }
        batch = batch.put(draft(key, kinds::UPDATE, place, &row)?);
        Ok(Looked::Looked { batch, proposed: state == UpdateState::Proposed })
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
        let of = PackageOfRef {
            hub: args.hub,
            ref_string: args.ref_string,
            content_hash: update.content_hash.clone(),
        };
        match self.take_package(cx, view, core, &of, None)? {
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
