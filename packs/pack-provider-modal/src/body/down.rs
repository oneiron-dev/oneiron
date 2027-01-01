//! `compute.rent.down`: ends a box, or deletes a scratch volume. A box keeps nothing when it stops, so a stop is its
//! end too. Gone is said on the control app's word alone.

use super::look_up::{box_is, gone};
use super::{Entry, answer, unreadable};
use crate::forms::About;
use crate::wire::{self, Made};
use crate::{ports, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::Batch;
use core_pack_api::{Answer, RequestFrame};
use forms_compute::kit::whole;
use forms_compute::names::words as said;
use forms_compute::rent::{Down, DownAction, RentState, ResourceKind};

/// The longest id of a thing at Modal.
const ID_MAX: usize = 64;

/// What is asked for, or what is already so.
type Step = Result<RequestFrame, RentState>;

impl Entry<'_> {
    /// An end is never kept back for the sake of the control app's version: what stands costs.
    pub(super) fn down(&self, ask: Down) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        self.app_of(&bound)?;
        let refused = |word: Name| answer(&RentState::Refused { word }, Batch::new());
        let resource = ask.resource.clone();
        whole::resource_id(&resource.id, ID_MAX).ok_or_else(|| unreadable("the id"))?;
        if resource.owner_tag != bound.tag || resource.incarnation != resource.id {
            return refused(words::NOT_ITS_OWN);
        }
        let step = match (ask.action, resource.kind) {
            (DownAction::Stop | DownAction::DeleteBox, ResourceKind::Box) => {
                self.end_of_box(&bound, &ask)?
            }
            (DownAction::DeleteVolume, ResourceKind::Volume) => self.end_of_volume(&bound, &ask)?,
            _ => return refused(said::UNSUPPORTED),
        };
        let request = match step {
            Ok(request) => request,
            Err(state) => return answer(&state, Batch::new()),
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
        let about = About::End {
            account: ask.ctx.account,
        };
        let request = bound.with_login(request);
        let batch = self.send(ports::END, request, ask.op_id, about)?;
        answer(&RentState::Stopping { resource }, batch)
    }

    fn end_of_box(&self, bound: &super::account::Bound, ask: &Down) -> Result<Step, Refusal> {
        let key = &ask.resource.create_key;
        let far = self.read(bound, wire::sandbox(key))?;
        if far.status == 404 {
            let row = self.request(key).map(|(_, row)| row);
            return Ok(Err(self.forgotten(row.as_ref())));
        }
        Ok(match wire::made(&far) {
            Some(Made::Box(one)) if !box_is(&one, &ask.resource, bound) => {
                Err(RentState::Refused {
                    word: words::NOT_ITS_OWN,
                })
            }
            Some(Made::Box(one)) if one.phase.is_none() => Err(gone(&one, self.cx.at)),
            Some(Made::Box(_)) => Ok(wire::delete_sandbox(key)),
            Some(_) => Err(RentState::CannotTell {
                word: said::IN_DOUBT,
            }),
            None => return Err(unreadable("the sandbox")),
        })
    }

    /// Only a scratch volume of this vault that no box holds. Another one is the Owner's own to delete, at Modal.
    fn end_of_volume(&self, bound: &super::account::Bound, ask: &Down) -> Result<Step, Refusal> {
        let (meter, _) = self.reading(bound, self.cx.at)?;
        let refused = |word: Name| RentState::Refused { word };
        let name = &ask.resource.id;
        Ok(match meter.volumes.iter().find(|one| one.name == *name) {
            None => Err(self.no_volume(&meter)),
            Some(one) if !one.scratch => Err(refused(words::NOT_SCRATCH)),
            Some(one) if one.vault_tag != bound.tag => Err(refused(words::NOT_ITS_OWN)),
            Some(one) if one.mounted != Some(false) => Err(refused(said::VOLUME_HELD)),
            Some(_) => {
                let request = wire::delete_volume(name, self.cx.at);
                Ok(request.ok_or_else(|| unreadable("the time"))?)
            }
        })
    }
}
