//! `compute.rent.down`: stops or deletes a box. A stop here is also a delete, which the box was made with. That it is
//! gone is not said on an answer to the end: a whole listing without it says so.

use super::{Entry, answer, unreadable};
use crate::forms::{About, RequestRow};
use crate::{kinds, ports, wire, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use forms_compute::kit::whole;
use forms_compute::names::words as said;
use forms_compute::rent::{Down, DownAction, RentState, ResourceKind};

/// The longest id of a box at Daytona.
const ID_MAX: usize = 64;

impl Entry<'_> {
    pub(super) fn down(&self, ask: Down) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        // Under a key of another organization a box that bills is not found either.
        self.key_of(&bound)?;
        let refused = |word: Name| answer(&RentState::Refused { word }, Batch::new());
        whole::resource_id(&ask.resource.id, ID_MAX).ok_or_else(|| unreadable("the id"))?;
        if ask.resource.owner_tag != bound.tag || ask.resource.incarnation != ask.resource.id {
            return refused(words::NOT_ITS_OWN);
        }
        let id = ask.resource.id.clone();
        let request = match (ask.action, ask.resource.kind) {
            (DownAction::Stop, ResourceKind::Box) => wire::stop(&id),
            (DownAction::DeleteBox, ResourceKind::Box) => wire::delete(&id),
            // No volume and no snapshot is made here.
            _ => return refused(said::UNSUPPORTED),
        };
        let resource = ask.resource.clone();
        let far = self.read(&bound, wire::one_box(&id))?;
        if far.status == 404 {
            let boxes = self.listing(&bound)?;
            if !boxes.whole || boxes.boxes.iter().any(|one| one.id == id) {
                let word = said::IN_DOUBT;
                return answer(&RentState::CannotTell { word }, Batch::new());
            }
            let gone = RentState::Gone {
                at: self.cx.at,
                billed_ms: None,
            };
            return answer(&gone, self.ended(&ask)?);
        }
        let seen = wire::box_seen(&far).ok_or_else(|| unreadable("Daytona's box"))?;
        if seen.id != id || seen.vault_tag != bound.tag {
            return refused(words::NOT_ITS_OWN);
        }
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
            create_key: ask.resource.create_key,
        };
        let request = bound.with_login(request);
        let batch = self.send(ports::END, request, ask.op_id, about, Some(id))?;
        answer(&RentState::Stopping { resource }, batch)
    }
    /// Writes down that the box of a create is proved gone: nothing of it needs the account's key any more.
    fn ended(&self, ask: &Down) -> Result<Batch, Refusal> {
        let create_key = &ask.resource.create_key;
        let its_own = |row: &RequestRow| {
            row.about.account() == ask.ctx.account
                && row.sandbox.as_ref().is_none_or(|id| *id == ask.resource.id)
        };
        match self.request(create_key) {
            Some((was, mut row)) if !row.ended && its_own(&row) => {
                row.ended = true;
                let key = RowKey::by_id(kinds::REQUEST, *create_key);
                self.keep(key, Expected::Version(was.version()), &row)
            }
            _ => Ok(Batch::new()),
        }
    }
}
