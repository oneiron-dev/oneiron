//! `compute.rent.down`: ends a box, or deletes a scratch volume. A box keeps nothing when it stops, so a stop is its
//! end too. Gone is said on the control app's word alone.

use super::look_up::{box_is, gone};
use super::*;

/// The longest id of a thing at Modal.
const ID_MAX: usize = 64;

/// What is asked for, or what is already so.
type Step = Result<RequestFrame, RentState>;

impl Entry<'_> {
    /// An end is never kept back for the sake of the control app's version: what stands costs.
    pub(super) fn down(&self, ask: Down) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        self.is_ours(&bound)?;
        let resource = ask.resource.clone();
        whole::resource_id(&resource.id, ID_MAX).ok_or_else(|| unreadable("the id"))?;
        if resource.owner_tag != bound.tag {
            return say(&refused(words::NOT_ITS_OWN));
        }
        let step = match (ask.action, resource.kind) {
            (DownAction::Stop | DownAction::DeleteBox, ResourceKind::Box) => {
                self.end_of_box(&bound, &resource)?
            }
            (DownAction::DeleteVolume, ResourceKind::Volume) => {
                self.end_of_volume(&bound, &resource)?
            }
            _ => return say(&refused(said::UNSUPPORTED)),
        };
        let request = match step {
            Ok(request) => request,
            Err(state) => {
                let box_gone = matches!(state, RentState::Gone { .. });
                let proved = box_gone && resource.kind == ResourceKind::Box;
                return answer(&state, self.ended(&ask, proved)?);
            }
        };
        let stopping = RentState::Stopping { resource };
        // This end is on its way: a repeat of the ask is the same end.
        let same = self.request(&ask.op_id);
        if same.is_some_and(|(_, row)| row.told.is_none()) {
            return say(&stopping);
        }
        if self.cx.at > ask.not_after {
            return say(&refused(words::TOO_LATE));
        }
        let about = About::End(ask.ctx.account);
        let batch = self.send(&bound, ports::END, request, ask.op_id, about)?;
        answer(&stopping, batch)
    }

    /// Writes down that the box of a create is proved gone: nothing of it needs the account's token any more.
    fn ended(&self, ask: &Down, proved: bool) -> Result<Batch, Refusal> {
        let key = ask.resource.create_key;
        match self.request(&key).filter(|_| proved) {
            Some((was, mut row)) if row.about.account() == ask.ctx.account && !row.ended => {
                row.ended = true;
                let was = Expected::Version(was.version());
                self.keep(RowKey::by_id(kinds::REQUEST, key), was, &row)
            }
            _ => Ok(Batch::new()),
        }
    }

    fn end_of_box(&self, bound: &Bound, resource: &ResourceRef) -> Result<Step, Refusal> {
        let key = &resource.create_key;
        if resource.incarnation != resource.id {
            return Ok(Err(refused(words::NOT_ITS_OWN)));
        }
        let far = self.read(bound, wire::sandbox(key))?;
        if far.status == 404 {
            let row = self.request(key).map(|(_, row)| row);
            return Ok(Err(self.forgotten(row.as_ref())));
        }
        let made = wire::made(&far).ok_or_else(|| unreadable("the sandbox"))?;
        Ok(match made {
            Made::Box(one) if !box_is(&one, resource, bound) => Err(refused(words::NOT_ITS_OWN)),
            Made::Box(one) if one.over => Err(gone(&one, self.cx.at)),
            Made::Box(_) => Ok(wire::delete_sandbox(key)),
            _ => Err(cannot_tell(said::IN_DOUBT)),
        })
    }

    /// Only the one scratch volume of this vault that was asked for, by the id Modal gave it, and that no box holds.
    /// Another one is the Owner's own to delete, at Modal.
    fn end_of_volume(&self, bound: &Bound, resource: &ResourceRef) -> Result<Step, Refusal> {
        let (meter, _) = self.reading(bound, self.cx.at)?;
        let name = &resource.id;
        let Some(one) = meter.volumes.iter().find(|one| one.id == *name) else {
            return Ok(Err(self.no_volume(&meter)));
        };
        Ok(match one {
            one if !one.scratch => Err(refused(words::NOT_SCRATCH)),
            one if one.vault_tag != bound.tag || one.incarnation != resource.incarnation => {
                Err(refused(words::NOT_ITS_OWN))
            }
            one if one.mounted != Some(false) => Err(refused(said::VOLUME_HELD)),
            one => wire::delete_volume(name, &one.incarnation, self.cx.at)
                .map(Ok)
                .ok_or_else(|| unreadable("the time"))?,
        })
    }
}
