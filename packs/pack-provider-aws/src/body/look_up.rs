//! `compute.rent.look_up`: what became of the instance of a key, found by the tag of its create.

use super::{Entry, box_ref, cannot, say};
use crate::forms::{About, RequestRow};
use crate::wire::{self, Instance};
use crate::words;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use forms_compute::V1;
use forms_compute::kit::{label, moment};
use forms_compute::names::words as said;
use forms_compute::rent::{BoxPhase, LookUp, LookupReply, RentState, ResourceRef, UpOutcome};

/// A create leaves well within this time of its act.
const LEAVES_WITHIN_MS: u64 = 60_000;
/// By then the list shows an instance that was made.
const LISTED_WITHIN_MS: u64 = 600_000;
/// EC2 shows an instance for about an hour after it ended, so until then one that was made is shown, standing or ended.
const SHOWN_AT_LEAST_MS: u64 = 3_600_000;

impl Entry<'_> {
    pub(super) fn look_up(&self, ask: LookUp) -> Result<Answer, Refusal> {
        let (bound, tag) = self.bound(&ask.ctx)?;
        let name = label::key_label(&ask.create_key);
        let listed = self.instances(&bound, wire::instances_of(&bound.row.region, &name))?;
        let whole = listed.next.is_none();
        let row = self.request(&ask.create_key).map(|(_, row)| row);
        let effect = row.as_ref().and_then(|row| match &row.about {
            About::Create(create) => Some(create.effect),
            About::End(_) => None,
        });
        let not_ours = |one| wire::not_ours(one, &bound.row.owner_id, &tag, &name);
        let state = match (listed.items.as_slice(), effect) {
            ([], _) if !whole => cannot(said::PARTIAL_READING),
            ([], _) => self.absent(row.as_ref()),
            ([one], effect) => match (not_ours(one), effect) {
                (Some(word), _) => RentState::Refused { word },
                (None, None) => cannot(said::UNKNOWN_RESOURCE),
                (None, Some(effect)) => {
                    let resource = box_ref(&one.seen.id, &tag, &ask.create_key, &effect);
                    self.state_of(one, resource)
                }
            },
            // One create makes one.
            _ => RentState::Refused {
                word: words::NOT_ITS_OWN,
            },
        };
        say(&LookupReply {
            v: V1,
            state,
            as_of: self.cx.at,
            whole,
            evidence: listed.proof,
        })
    }

    /// What a whole list that does not show it proves, by what is known of its create.
    fn absent(&self, row: Option<&RequestRow>) -> RentState {
        let Some(row) = row else {
            return cannot(said::IN_DOUBT);
        };
        let within = |ms| moment::after(row.asked_at, ms).is_some_and(|then| self.cx.at < then);
        let (at, billed_ms) = (self.cx.at, None);
        match row.told {
            Some(UpOutcome::DefinitelyUnsent) => RentState::NeverCreated,
            // It stood, and stands no more; AWS forgot it.
            Some(UpOutcome::Sent) => RentState::Gone { at, billed_ms },
            // It may not have left yet.
            None if within(LEAVES_WITHIN_MS) => RentState::Requested,
            // It left and is never sent again. Not listed by now, it was not made.
            Some(_) if !within(LISTED_WITHIN_MS) && within(SHOWN_AT_LEAST_MS) => {
                RentState::NeverCreated
            }
            // So much later one that stood and ended would be forgotten too: it is not there, and may have cost.
            Some(_) if !within(SHOWN_AT_LEAST_MS) => RentState::Gone { at, billed_ms },
            _ => cannot(said::IN_DOUBT),
        }
    }

    pub(super) fn state_of(&self, one: &Instance, resource: ResourceRef) -> RentState {
        let (at, billed_ms) = (self.cx.at, None);
        match one.seen.phase {
            _ if one.taken => RentState::TakenAway { resource, at },
            // EC2 shows no moment of its end as a field.
            _ if one.ended => RentState::Gone { at, billed_ms },
            BoxPhase::Starting => RentState::Starting { resource },
            BoxPhase::Running => RentState::Up {
                resource,
                address: one.address.clone(),
                started_at: one.seen.created_at.unwrap_or(Moment(0)),
            },
            BoxPhase::Stopped => RentState::Stopped {
                resource,
                since: at,
            },
            BoxPhase::Deleting => RentState::Stopping { resource },
            BoxPhase::Unknown => cannot(said::IN_DOUBT),
        }
    }
}
