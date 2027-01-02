//! `compute.rent.down`: stops a box, or deletes a box or a volume. Gone is said only once the service says so.

use super::{Entry, answer, evidence, unreadable};
use crate::forms::About;
use crate::{ports, wire, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::Batch;
use core_pack_api::{Answer, FarAnswer};
use forms_compute::kit::whole;
use forms_compute::names::words as said;
use forms_compute::rent::{Down, DownAction, RentState, ResourceKind};

/// The longest id of a thing at the service.
const ID_MAX: usize = 64;

impl Entry<'_> {
    pub(super) fn down(&self, ask: Down) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        let refused = |word: Name| answer(&RentState::Refused { word }, Batch::new());
        whole::resource_id(&ask.resource.id, ID_MAX).ok_or_else(|| unreadable("the id"))?;
        if ask.resource.owner_tag != bound.tag {
            return refused(words::NOT_ITS_OWN);
        }
        let resource = ask.resource.clone();
        let request = match (ask.action, resource.kind) {
            (DownAction::DeleteVolume, ResourceKind::Volume) => {
                wire::delete_volume(&resource.id, &ask.op_id)
            }
            (DownAction::Stop | DownAction::DeleteBox, ResourceKind::Box) => {
                let far = self.get(bound.with_login(wire::one_box(&resource.id)))?;
                if far.status == 404 {
                    return answer(&self.gone(&bound, &resource.id)?.0, Batch::new());
                }
                let seen = wire::box_seen(&far).ok_or_else(|| unreadable("the service's box"))?;
                // The id may have been given out again: the same box is the same incarnation, under our tag.
                if seen.incarnation != resource.incarnation || seen.vault_tag != bound.tag {
                    return refused(words::NOT_ITS_OWN);
                }
                match ask.action {
                    DownAction::Stop => wire::stop(&resource.id, &ask.op_id),
                    _ => wire::delete_box(&resource.id, &resource.incarnation, &ask.op_id),
                }
            }
            _ => return refused(said::UNSUPPORTED),
        };
        // This end is on its way: a repeat of the ask is the same end.
        if self
            .request(&ask.op_id)
            .is_some_and(|(_, row)| row.told.is_none())
        {
            return answer(&RentState::Stopping { resource }, Batch::new());
        }
        if self.cx.at > ask.not_after {
            return refused(words::TOO_LATE);
        }
        let about = About::End { op_id: ask.op_id };
        let batch = self.send(ports::END, bound.with_login(request), ask.op_id, about)?;
        answer(&RentState::Stopping { resource }, batch)
    }

    /// What the service says of a box it no longer lists, by its id or its name, and the digest of its word.
    pub(super) fn gone(
        &self,
        bound: &super::account::Bound,
        name: &str,
    ) -> Result<(RentState, Id), Refusal> {
        let far: FarAnswer = self.get(bound.with_login(wire::ended(name)))?;
        let state = match wire::end_seen(&far) {
            Some((at, billed_ms)) => RentState::Gone {
                at,
                billed_ms: Some(billed_ms),
            },
            None if wire::surely_never(&far) => RentState::NeverCreated,
            None => RentState::CannotTell {
                word: said::IN_DOUBT,
            },
        };
        Ok((state, evidence(&far.body)))
    }
}
