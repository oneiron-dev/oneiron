//! The kind of a lane job, read from the ticket the Gate keeps and held against the Owner's typed
//! entries for that machine and place. A note's text or a directory never chooses it.
//!
//! The ticket's `rule` is `<route>;lane-v1:<kind>:<admission epoch>`. The route is a frozen
//! `plan-v1:` selection, or `machine-only` for work that asks no model.

use super::super::{detached, place_exit, reports};
use super::{Call, invalid, refuse};
use crate::forms::{AdmissionArgs, JobTicket, LANE_V1, WorkloadPin, route_of};
use crate::{fleet, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;

/// The route of work that asks no model. Its pin holds this word as one whole element of `args`, so
/// the pinned entry itself says which of the two routes it takes.
const MACHINE_ONLY: &str = "machine-only";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Build,
    Tester,
    Work,
    Reprove,
    Ahead,
}

impl Kind {
    const ALL: [Kind; 5] = [
        Kind::Build,
        Kind::Tester,
        Kind::Work,
        Kind::Reprove,
        Kind::Ahead,
    ];

    /// The work role the Owner lists this kind's entries under.
    fn role(self) -> &'static str {
        match self {
            Kind::Build => "build",
            Kind::Tester => "tester",
            Kind::Work => "work",
            Kind::Reprove => "reprove",
            Kind::Ahead => "ahead",
        }
    }

    fn of(role: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.role() == role)
    }
}

/// What a ticket's `rule` says after its route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Lane {
    kind: Kind,
    epoch: Id,
}

impl Lane {
    fn of(rule: &str) -> Option<Lane> {
        let (_, lane) = rule.split_once(LANE_V1)?;
        let (role, epoch) = lane.split_once(':')?;
        Some(Lane {
            kind: Kind::of(role)?,
            epoch: Id::from_stored(&hex::decode::<33>(epoch)?)?,
        })
    }
}

fn machine_only(ticket: &JobTicket) -> bool {
    route_of(&ticket.rule) == MACHINE_ONLY
}

/// Machine-only work names no model at all. All other work names one.
pub(super) fn names_its_model(ticket: &JobTicket) -> bool {
    if machine_only(ticket) {
        ticket.model.is_empty()
    } else {
        !ticket.model.trim().is_empty()
    }
}

/// What the pin's `args` have to hold of a ticket that has no frozen selection. `lane_of` looks for
/// the word of the machine-only route there.
pub(super) fn named(ticket: &JobTicket) -> Vec<&str> {
    if machine_only(ticket) {
        vec![&ticket.entry, &ticket.revision]
    } else {
        vec![&ticket.entry, &ticket.model, &ticket.revision, &ticket.rule]
    }
}

/// The lane a ticket is bound to, or none for an ordinary job. The ticket takes the route its pinned
/// entry is made for, and neither route stands in for the other. The kind stands in the ticket's
/// role, in its `rule` and in its frozen selection, and all of them agree. Machine-only work claims
/// no device.
fn lane_of(ticket: &JobTicket, pin: &WorkloadPin) -> Result<Option<Lane>, Refusal> {
    let role = ticket.order.wishes.role.as_str();
    let machine_only = machine_only(ticket);
    if pin.args.iter().any(|arg| arg == MACHINE_ONLY) != machine_only {
        return Err(invalid());
    }
    if !ticket.rule.contains(LANE_V1) && !machine_only && Kind::of(role).is_none() {
        return Ok(None);
    }
    let lane = Lane::of(&ticket.rule).ok_or_else(invalid)?;
    let stands = if machine_only {
        pin.request.devices.is_empty()
    } else {
        detached::decode_selection(&ticket.rule)?.role == role
    };
    if !stands || lane.kind.role() != role {
        return Err(invalid());
    }
    Ok(Some(lane))
}

/// Holds a lane job against the live projection, when its ticket is authorised and again when it is
/// redeemed: one machine is its destination, the Owner lists this workload for this kind there or
/// set no list, the admission epoch is the ticket's, and the lead is in the room that sees the
/// result.
pub(super) fn admit(
    call: &Call,
    ticket: &JobTicket,
    pin: &WorkloadPin,
    batch: Batch,
) -> Result<Batch, Refusal> {
    let Some(bound) = lane_of(ticket, pin)? else {
        return Ok(batch);
    };
    let [machine] = *ticket.order.limits.machines.as_slice() else {
        return Err(invalid());
    };
    let workload = &ticket.order.workload;
    let asked = AdmissionArgs {
        machine,
        role: bound.kind.role().into(),
        place: call.cx.place,
    };
    let live = place_exit::lane(call, &asked)?;
    if live.epoch != Some(bound.epoch)
        || place_exit::entries(call, machine, &asked.role)
            .is_some_and(|listed| !listed.contains(workload))
        || !reports::in_room(call, ticket.target.room, ticket.target.lead)
    {
        return Err(invalid());
    }
    if !live.allowed.contains(workload) {
        return Err(refuse(
            words::LANE_CLOSED,
            "the lane admits no work of this entry now",
        ));
    }
    Ok(fleet::expect_slot_evidence(call, batch, machine))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;
    use proptest::sample::Index;

    fn lanes() -> impl Strategy<Value = Lane> {
        (0..Kind::ALL.len(), any::<[u8; 32]>()).prop_map(|(at, seed)| Lane {
            kind: Kind::ALL[at],
            epoch: Id::of(Purpose::new("gpu.test_epoch"), &[&seed]),
        })
    }

    fn spelled(lane: Lane) -> String {
        format!("{}:{}", lane.kind.role(), lane.epoch.to_hex())
    }

    proptest! {
        /// A lane reads back from its spelling after any route, and the route is what stood before.
        #[test]
        fn a_lane_reads_back(lane in lanes(), route in "[a-z0-9:;-]{0,40}") {
            let rule = format!("{route}{LANE_V1}{}", spelled(lane));
            prop_assume!(!route.contains(LANE_V1));
            prop_assert_eq!(Lane::of(&rule), Some(lane));
            prop_assert_eq!(route_of(&rule), route.as_str());
        }

        /// One letter cut or put in its place makes no lane, or another one that is spelled just so.
        #[test]
        fn a_lane_has_one_spelling(lane in lanes(), at in any::<Index>(), put in "[0-9a-gA-F:; ]?") {
            let mut text = spelled(lane);
            let at = at.index(text.len());
            text.replace_range(at..=at, &put);
            let read = Lane::of(&format!("{MACHINE_ONLY}{LANE_V1}{text}"));
            prop_assert!(read.is_none_or(|read| spelled(read) == text));
        }
    }
}
