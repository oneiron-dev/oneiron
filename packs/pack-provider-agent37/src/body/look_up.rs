//! `compute.rent.look_up`: what became of the instance of a key, found by its name among all of them.

use super::{Entry, box_ref, cannot, evidence, say, unreadable};
use crate::forms::{About, RequestRow};
use crate::{guard, wire, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use forms_compute::V1;
use forms_compute::kit::{label, moment};
use forms_compute::names::words as said;
use forms_compute::rent::{
    BoxObs, BoxPhase, LookUp, LookupReply, RentState, ResourceRef, UpOutcome,
};

/// A create leaves well within this time of its act.
const LEAVES_WITHIN_MS: u64 = 60_000;
/// By then the list shows an instance that was made.
const LISTED_WITHIN_MS: u64 = 600_000;
/// Until then an instance that was made cannot be gone by itself: it is deleted after this long asleep.
const STANDS_AT_LEAST_MS: u64 = guard::DELETE_SECONDS * 1_000;

impl Entry<'_> {
    pub(super) fn look_up(&self, ask: LookUp) -> Result<Answer, Refusal> {
        let (bound, tag) = self.bound(&ask.ctx)?;
        let name = label::key_label(&ask.create_key);
        let far = self.get(bound.with_login(wire::instances()))?;
        let listed = wire::instances_seen(&far).ok_or_else(|| unreadable("the instances"))?;
        let row = self.request(&ask.create_key).map(|(_, row)| row);
        let effect = row.as_ref().and_then(|row| match &row.about {
            About::Create(create) => Some(create.effect),
            About::End(_) => None,
        });
        let named = listed.items.iter().filter(|one| one.seen.lease_tag == name);
        let named: Vec<_> = named.collect();
        let state = match (named.as_slice(), effect) {
            ([one], Some(effect)) if one.is_of(&tag, &name) => {
                let resource = box_ref(&one.seen.id, &tag, &ask.create_key, &effect);
                self.state_of(&one.seen, resource)
            }
            ([one], None) if one.is_of(&tag, &name) => cannot(said::UNKNOWN_RESOURCE),
            ([], _) if !listed.whole => cannot(said::PARTIAL_READING),
            ([], _) => self.absent(row.as_ref()),
            _ => RentState::Refused {
                word: words::NOT_ITS_OWN,
            },
        };
        say(&LookupReply {
            v: V1,
            state,
            as_of: self.cx.at,
            whole: listed.whole,
            evidence: evidence(&far.body),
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
            // It stood, and stands no more; Agent37 says neither why nor since when.
            Some(UpOutcome::Sent) => RentState::Gone { at, billed_ms },
            // It may not have left yet.
            None if within(LEAVES_WITHIN_MS) => RentState::Requested,
            // It left and is never sent again. Not listed by now, it was not made.
            Some(_) if !within(LISTED_WITHIN_MS) && within(STANDS_AT_LEAST_MS) => {
                RentState::NeverCreated
            }
            // So much later it may also have stood and gone by itself: it is not there, and may have cost.
            Some(_) if !within(STANDS_AT_LEAST_MS) => RentState::Gone { at, billed_ms },
            _ => cannot(said::IN_DOUBT),
        }
    }

    fn state_of(&self, one: &BoxObs, resource: ResourceRef) -> RentState {
        match one.phase {
            BoxPhase::Starting => RentState::Starting { resource },
            // It is reached through Agent37's own second host: it has no address of its own.
            BoxPhase::Running => RentState::Up {
                resource,
                address: String::new(),
                started_at: one.created_at.unwrap_or(Moment(0)),
            },
            BoxPhase::Stopped => RentState::Stopped {
                resource,
                since: self.cx.at,
            },
            BoxPhase::Deleting => RentState::Stopping { resource },
            BoxPhase::Unknown => cannot(said::IN_DOUBT),
        }
    }
}
