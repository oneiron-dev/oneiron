//! `compute.rent.look_up`: what became of the box of a key, or of a volume. The control app writes down what it was
//! asked for before it asks Modal, so its word is a proof; that it knows nothing is none.

use super::account::Bound;
use super::{Entry, answer, unreadable};
use crate::forms::{About, RequestRow};
use crate::wire::{self, BoxSeen, Made, Meter};
use crate::words;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Batch;
use forms_compute::V1;
use forms_compute::kit::{label, moment};
use forms_compute::names::words as said;
use forms_compute::rent::{
    BoxPhase, LookUp, LookupReply, RentState, ResourceKind, ResourceRef, UpOutcome,
};

/// A create leaves well within this time of its act.
const LEAVES_WITHIN_MS: u64 = 60_000;

impl Entry<'_> {
    pub(super) fn look_up(&self, ask: LookUp) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        let volume = (ask.resource.as_ref()).filter(|one| one.kind == ResourceKind::Volume);
        let (state, whole, evidence) = match volume {
            Some(volume) => {
                let (meter, evidence) = self.reading(&bound, self.cx.at)?;
                (
                    self.volume_state(&bound, volume, &meter),
                    meter.whole,
                    evidence,
                )
            }
            None => {
                self.app_of(&bound)?;
                let far = self.read(&bound, wire::sandbox(&ask.create_key))?;
                let state = self.box_state(&bound, &ask, &far)?;
                (state, true, wire::evidence(&far.body))
            }
        };
        let reply = LookupReply {
            v: V1,
            state,
            as_of: self.cx.at,
            whole,
            evidence,
        };
        answer(&reply, Batch::new())
    }

    fn box_state(
        &self,
        bound: &Bound,
        ask: &LookUp,
        far: &core_pack_api::FarAnswer,
    ) -> Result<RentState, Refusal> {
        let cannot_tell = |word: Name| RentState::CannotTell { word };
        let row = self.request(&ask.create_key).map(|(_, row)| row);
        // The create of this key left under another account: this one's workspace says nothing of it.
        if (row.as_ref()).is_some_and(|row| row.about.account() != ask.ctx.account) {
            return Ok(cannot_tell(said::UNKNOWN_RESOURCE));
        }
        if far.status == 404 {
            return Ok(self.forgotten(row.as_ref()));
        }
        let made = wire::made(far).ok_or_else(|| unreadable("the sandbox"))?;
        Ok(match (made, row) {
            (Made::Box(one), _)
                if one.vault_tag != bound.tag
                    || one.lease_tag != label::key_label(&ask.create_key) =>
            {
                RentState::Refused {
                    word: words::NOT_ITS_OWN,
                }
            }
            // Our labels, and no create of this vault's rows: nobody takes it up.
            (_, None) => cannot_tell(said::UNKNOWN_RESOURCE),
            (Made::Refused(reason), _) => RentState::Refused {
                word: refusal_word(&reason),
            },
            (Made::Asked, _) => cannot_tell(said::NOT_CONFIRMED),
            (Made::Box(one), Some(row)) => self.state_of(&one, &row, &ask.create_key),
        })
    }

    /// The control app knows nothing of the key. A box that stood is gone once the time it was made with is over.
    /// Of a create that nobody can confirm it proves nothing: the request may still arrive.
    pub(super) fn forgotten(&self, row: Option<&RequestRow>) -> RentState {
        let Some(row) = row else {
            // No create of this key ever left this vault.
            return RentState::NeverCreated;
        };
        let ends_at = match &row.about {
            About::Create { ends_at, .. } => *ends_at,
            _ => Moment(u64::MAX),
        };
        match row.told {
            Some(UpOutcome::DefinitelyUnsent | UpOutcome::RejectedFinal) => RentState::NeverCreated,
            _ if row.stood && ends_at <= self.cx.at => RentState::Gone {
                at: ends_at,
                billed_ms: None,
            },
            _ if row.stood => RentState::CannotTell {
                word: said::IN_DOUBT,
            },
            None if self.is_new(row) => RentState::Requested,
            _ => RentState::CannotTell {
                word: said::NOT_CONFIRMED,
            },
        }
    }

    /// A create that was asked for just now, and may not have left yet.
    fn is_new(&self, row: &RequestRow) -> bool {
        let old = moment::after(row.asked_at, LEAVES_WITHIN_MS);
        old.is_some_and(|old| self.cx.at < old)
    }

    fn state_of(&self, one: &BoxSeen, row: &RequestRow, create_key: &Id) -> RentState {
        let Some(effect) = row.about.effect() else {
            return RentState::CannotTell {
                word: said::UNKNOWN_RESOURCE,
            };
        };
        let resource = resource(one, *create_key, effect);
        match one.phase {
            Some(BoxPhase::Starting) => RentState::Starting { resource },
            Some(BoxPhase::Running) => RentState::Up {
                resource,
                address: one.id.clone(),
                started_at: one.created.unwrap_or(row.asked_at),
            },
            Some(BoxPhase::Deleting) => RentState::Stopping { resource },
            Some(_) => RentState::CannotTell {
                word: said::IN_DOUBT,
            },
            // However it ended: its time, no use, or Modal's own doing. Nothing of it is kept or bills.
            None => gone(one, self.cx.at),
        }
    }

    fn volume_state(&self, bound: &Bound, asked: &ResourceRef, meter: &Meter) -> RentState {
        match meter.volumes.iter().find(|one| one.name == asked.id) {
            None => self.no_volume(meter),
            Some(one) if one.vault_tag != bound.tag => RentState::Refused {
                word: words::NOT_ITS_OWN,
            },
            Some(one) => RentState::Up {
                resource: asked.clone(),
                address: one.name.clone(),
                started_at: one.created.unwrap_or(meter.as_of),
            },
        }
    }

    /// A volume that a whole reading does not list is gone.
    pub(super) fn no_volume(&self, meter: &Meter) -> RentState {
        match meter.whole {
            true => RentState::Gone {
                at: self.cx.at,
                billed_ms: None,
            },
            false => RentState::CannotTell {
                word: said::PARTIAL_READING,
            },
        }
    }
}

pub(super) fn gone(one: &BoxSeen, now: Moment) -> RentState {
    let billed_ms = (one.created.zip(one.ended)).and_then(|(from, to)| moment::between(from, to));
    RentState::Gone {
        at: one.ended.unwrap_or(now),
        billed_ms,
    }
}

/// Why the control app made nothing, in a word of the pack's.
pub(super) fn refusal_word(reason: &str) -> Name {
    match reason {
        "usage_limit" => words::USAGE_LIMIT,
        "volume_cap" => words::VOLUME_CAP,
        "too_late" => words::TOO_LATE,
        _ => said::DENIED_BY_PROVIDER,
    }
}

/// Whether a box is the one a resource names, in this vault.
pub(super) fn box_is(one: &BoxSeen, resource: &ResourceRef, bound: &Bound) -> bool {
    one.id == resource.id
        && one.vault_tag == bound.tag
        && one.lease_tag == label::key_label(&resource.create_key)
}

/// Modal gives no id twice, so the id is the incarnation too.
pub(super) fn resource(one: &BoxSeen, create_key: Id, original_effect: Id) -> ResourceRef {
    ResourceRef {
        kind: ResourceKind::Box,
        id: one.id.clone(),
        incarnation: one.id.clone(),
        owner_tag: one.vault_tag.clone(),
        create_key,
        original_effect,
    }
}
