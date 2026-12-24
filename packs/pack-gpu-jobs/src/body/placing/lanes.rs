//! The part of its allowance that the lane of each waiting order has used in the period that holds now.
//!
//! A lane is a project whose Owner set an allowance. Which project is one, which period of it holds now and what that
//! allows stand in the lane economy's own rows, and its port `lane.share_used` answers from them. What ran is this pack's
//! to say: it hands the port when its attempts of the orders placed in that project ran. Where the port gives no answer no
//! part is known of any lane, and the word it ended with says why.

use super::*;
use crate::rank::Part;
use core_pack_api::PortAnswer;
use core_pack_api::rows::scope::Axis;

/// The lane economy, which fills its port itself.
// NAMES[pack-lane-economy]: `lane`, and `Runs { at, runs }`, the request of `lane.share_used`, mirrored by field order.
const LANE_ECONOMY: Name = Name::new("lane");

/// When the attempts of one project ran, each from its start to its end.
type Runs = Vec<(Moment, Moment)>;

/// When `attempt` ran: up to `now` while it has no end, and then never past its cutoff.
fn run_of(attempt: &AttemptRow, now: Moment) -> (Moment, Moment) {
    let started = attempt.started_at;
    let until = match &attempt.end {
        _ if attempt.launch_not_asked => started,
        Some(end) => Moment(started.0.saturating_add(end.occupied_ms)),
        None => attempt.cutoff_at.map_or(now, |cutoff| cutoff.min(now)),
    };
    (started, until)
}

/// The whole project a place lies in; `None`: it lies in none.
fn project_of(place: Place) -> Option<Place> {
    let whole = Place {
        facet: Axis::Whole,
        relationship: Axis::Whole,
        ..place
    };
    matches!(place.project, Axis::One(_)).then_some(whole)
}

/// What part of its allowance the lane of the project of `at`, where `order` lies, has used, when `runs` is what ran
/// there; `None`: no allowance is set. An answer that does not read is no answer. The loop asks from that place, and a
/// pass that a person calls from where it was called ([`Call::port_beside`]): the request says which place is asked for.
fn asked(call: &Call, (order, at): (Id, Place), runs: &Runs) -> Result<Option<Part>, Name> {
    let (port, operation) = (ports::LANE_SHARE_USED, ports::LANE_SHARE_USED);
    let beside = RowKey::by_id(kinds::ORDER, order);
    let port = call.port_beside(port, operation, &LANE_ECONOMY, &beside);
    let ended_with = |answer: PortAnswer| match answer.answered() {
        Err(refusal) => refusal.word,
        Ok(_) => words::PORT_ANSWER_UNREADABLE,
    };
    call.ask(&port, &(at, runs), None).map_err(ended_with)
}

/// The used part of the lane of each order of `waiting` that lies in one, or the word with which the port gave no answer.
/// It is asked only where it can matter who is next: two orders wait, and one of them lies in a project.
pub(super) fn parts(call: &Call, waiting: &[Waiting]) -> Result<BTreeMap<Id, Part>, Name> {
    let row_of = |id: Id| call.view.get(&RowKey::by_id(kinds::ORDER, id));
    let places: BTreeMap<Id, Place> = waiting
        .iter()
        .filter_map(|job| Some((job.id, row_of(job.id)?.place)))
        .collect();
    if places.len() < 2 {
        return Ok(BTreeMap::new());
    }
    // Each project is asked for beside an order in it: the loop may name no place where it was shown no row.
    let projects: BTreeMap<Place, (Id, Place)> = places
        .iter()
        .filter_map(|(id, at)| Some((project_of(*at)?, (*id, *at))))
        .collect();
    let mut lanes: BTreeMap<Place, Runs> = BTreeMap::new();
    for (project, order) in &projects {
        if asked(call, *order, &Runs::new())?.is_some() {
            lanes.insert(*project, Runs::new());
        }
    }
    // The orders of one place stand among themselves by the ported rule, whatever their lane has used.
    let distinct: BTreeSet<Option<Place>> = places.values().map(|at| project_of(*at)).collect();
    if lanes.is_empty() || distinct.len() < 2 {
        return Ok(BTreeMap::new());
    }
    for (_, row) in call.view.scan(&kinds::ATTEMPT, &[]) {
        let lane = project_of(row.place).and_then(|project| lanes.get_mut(&project));
        if let (Some(runs), Ok(attempt)) = (lane, row.read_in_form::<AttemptRow>()) {
            runs.push(run_of(&attempt, call.cx.at));
        }
    }
    let mut parts: BTreeMap<Place, Part> = BTreeMap::new();
    for (project, runs) in &lanes {
        parts.extend(asked(call, projects[project], runs)?.map(|part| (*project, part)));
    }
    let part_of = |at: Place| parts.get(&project_of(at)?).copied();
    let of_orders = places.into_iter();
    Ok(of_orders
        .filter_map(|(id, at)| Some((id, part_of(at)?)))
        .collect())
}
