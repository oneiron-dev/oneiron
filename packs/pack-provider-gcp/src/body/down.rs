//! `compute.rent.down`: stops a machine, or deletes a machine or a disk. Gone is said only on Google's own word.

use super::account::Kept;
use super::{Entry, answer, cannot, refused, say, unreadable};
use crate::forms::About;
use crate::{ports, wire, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use forms_compute::kit::moment;
use forms_compute::names::words as said;
use forms_compute::rent::{BoxPhase, Down, DownAction, RentState, ResourceKind, ResourceRef};

impl Entry<'_> {
    pub(super) fn down(&self, ask: Down) -> Result<Answer, Refusal> {
        let (bound, tag) = self.bound(&ask.ctx)?;
        let resource = ask.resource.clone();
        let (zone, name) = wire::read_place_id(&resource.id).ok_or_else(|| unreadable("the id"))?;
        if resource.owner_tag != tag || !self.made_here(&resource) {
            return refused(words::NOT_ITS_OWN);
        }
        let (what, stop) = match (ask.action, resource.kind) {
            (DownAction::DeleteVolume, ResourceKind::Volume) => ("disks", false),
            (DownAction::DeleteBox, ResourceKind::Box) => ("instances", false),
            (DownAction::Stop, ResourceKind::Box) => ("instances", true),
            _ => return refused(said::UNSUPPORTED),
        };
        let project = &bound.row.project;
        let far = self.get(bound.with_login(wire::one(project, zone, what, name)))?;
        if far.status == 404 {
            let (at, billed_ms) = (self.cx.at, None);
            return say(&match what {
                "instances" => self.gone(&bound, &resource)?.0,
                _ => RentState::Gone { at, billed_ms },
            });
        }
        // An id may be given out again: the same thing is the same number, under both our tags.
        let ours = wire::is_it(&far, &resource);
        if what == "disks" {
            let disk = wire::seen(&far, wire::disk).ok_or_else(|| unreadable("the disk"))?;
            let held = [
                (!ours, words::NOT_ITS_OWN),
                (disk.mounted != Some(false), said::BUSY),
                // A lease's label does not say that its data may go: the disk's own mark does, or a row that lets it go.
                (
                    !disk.scratch && ask.disposal_rev.is_none(),
                    said::VOLUME_HELD,
                ),
            ];
            if let Some((_, word)) = held.into_iter().find(|(holds, _)| *holds) {
                return refused(word);
            }
        } else {
            let machine = wire::seen(&far, wire::machine);
            let machine = machine.ok_or_else(|| unreadable("the machine"))?;
            match machine.seen.phase {
                _ if !ours => return refused(words::NOT_ITS_OWN),
                BoxPhase::Deleting => return say(&RentState::Stopping { resource }),
                BoxPhase::Stopped if stop => {
                    let since = machine.stopped.unwrap_or(self.cx.at);
                    return say(&RentState::Stopped { resource, since });
                }
                _ => {}
            }
        }
        let request = wire::end(project, zone, what, name, stop, &ask.op_id);
        // This end is on its way, and a repeat of the ask is the same end. Past its time nobody can say whether it left.
        let sent = self.request(&ask.op_id).map(|(_, row)| row);
        if let Some(row) = sent.filter(|row| row.told.is_none()) {
            return say(&match self.cx.at < row.not_after {
                true => RentState::Stopping { resource },
                false => cannot(said::IN_DOUBT),
            });
        }
        if self.cx.at >= ask.not_after {
            return refused(words::TOO_LATE);
        }
        let about = (About::End(ask.op_id), ask.not_after);
        let batch = self.send(ports::END, bound.with_login(request), ask.op_id, about)?;
        answer(&RentState::Stopping { resource }, batch)
    }

    /// What ended a machine that no longer stands, by everything Google did to its number, and the digest of its word.
    pub(super) fn gone(
        &self,
        bound: &Kept,
        resource: &ResourceRef,
    ) -> Result<(RentState, Id), Refusal> {
        // Everything that was done to this number, also what Google did by itself.
        let of = format!("targetId = {}", resource.incarnation);
        let (done, proof) = self.listing(bound, ("operations", wire::operation), &of, "")?;
        let of_it = |kind: &'static str| {
            let same = Some(&resource.incarnation);
            let of_it = done
                .items
                .iter()
                .filter(move |one| one.target.as_ref() == same);
            of_it.filter(move |one| one.failed.is_none() && one.kind.to_lowercase().contains(kind))
        };
        let made = of_it("insert").find_map(|one| one.began);
        let taken = of_it("preempted").next();
        let deleted = of_it("delete").find_map(|one| one.ended.filter(|_| one.done));
        let state = match (taken, deleted) {
            (Some(taken), _) => RentState::TakenAway {
                resource: resource.clone(),
                at: taken.ended.or(taken.began).unwrap_or(self.cx.at),
            },
            (None, Some(at)) => RentState::Gone {
                at,
                billed_ms: made.and_then(|made| moment::between(made, at)),
            },
            (None, None) if done.complete() => cannot(said::IN_DOUBT),
            (None, None) => cannot(said::PARTIAL_READING),
        };
        Ok((state, proof))
    }
}
