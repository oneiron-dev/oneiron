//! A Grant authorizes only its causal descendants (ARCH-0040, card T2). Signed
//! acts must see the same authority in either fold order. Unseen ends reach
//! an act through [`crate::ends::reaches_whole`] outside this projection.

use crate::act_power::LegacyOpeningGrant;
use crate::ends::EndCause;
use crate::fold::GrantPart;
use crate::types::GrantState;
use core_vault::ActId;
use std::collections::{BTreeMap, BTreeSet};

/// Old rows may record only a single end, or an end without an act id.
fn project_end(
    known: &BTreeSet<ActId>,
    state: &mut GrantState,
    ends: &mut BTreeMap<ActId, EndCause>,
    ended_by: &mut Option<ActId>,
    cause: &mut Option<EndCause>,
) {
    if *state != GrantState::Ended {
        return;
    }
    if ends.is_empty() && ended_by.is_none_or(|by| known.contains(&by)) {
        return;
    }
    ends.retain(|act, _| known.contains(act));
    (*state, *ended_by, *cause) = match ends.first_key_value() {
        Some((&by, &how)) => (GrantState::Ended, Some(by), Some(how)),
        None => (GrantState::Standing, None, None),
    };
}

impl GrantPart {
    /// Reconstruct grants, roles and openings visible at an act's parents.
    pub(crate) fn as_known(&self, known: &BTreeSet<ActId>) -> GrantPart {
        let unseen = |act: &Option<ActId>| act.is_some_and(|a| !known.contains(&a));
        let mut out = self.clone();
        out.end_acts.retain(|act, _| known.contains(act));
        out.house_room_grants.clear();
        out.house_room_by_holder.clear();
        out.grants.retain(|_, e| !unseen(&e.started_by));
        for e in out.grants.values_mut() {
            if let Some(first) = e.widenings.iter().position(|(act, _)| !known.contains(act)) {
                e.grant = e.widenings[first].1.clone();
                e.given_by = first
                    .checked_sub(1)
                    .map(|i| e.widenings[i].0)
                    .or(e.started_by);
                e.widenings.truncate(first);
                e.narrowed_by.clear();
                (e.lowered_by, e.maxima_given) =
                    e.lowered_before.get(first).cloned().unwrap_or_default();
                e.lowered_before.truncate(first);
            }
            if !e.lowered_by.is_empty() {
                e.grant.line_maxima = e.maxima_with(|by| !unseen(by));
                e.lowered_by.retain(|(by, _)| !unseen(by));
            }
            if !e.narrowed_by.is_empty() {
                let acts = std::mem::take(&mut e.narrowed_by);
                (e.grant.narrowings, e.narrowed_by) = std::mem::take(&mut e.grant.narrowings)
                    .into_iter()
                    .zip(acts.into_iter().chain(std::iter::repeat(None)))
                    .filter(|(_, by)| !unseen(by))
                    .unzip();
            }
            project_end(
                known,
                &mut e.state,
                &mut e.ends,
                &mut e.ended_by,
                &mut e.cause,
            );
        }
        for ids in out.by_holder.values_mut() {
            ids.retain(|id| out.grants.contains_key(id));
        }
        for ends in out.take_backs.values_mut() {
            ends.retain(|(act, _)| known.contains(act));
        }
        out.role_powers = out
            .role_powers
            .into_iter()
            .filter_map(|(cell, hist)| hist.as_known(known).map(|h| (cell, h)))
            .collect();
        let sources_known = |grant: &LegacyOpeningGrant| {
            grant
                .source_ids
                .iter()
                .all(|id| known.contains(&ActId(*id)))
        };
        out.legacy_take_backs.retain(|_, rec| {
            if !sources_known(&rec.snapshot) {
                return false;
            }
            rec.ends.retain(|act, _| known.contains(act));
            let Some((&by, &how)) = rec.ends.first_key_value() else {
                return false;
            };
            rec.ended_by = Some(by);
            rec.cause = Some(how);
            true
        });
        out.legacy_openings.retain(|_, entry| {
            if !sources_known(&entry.grant) {
                return false;
            }
            project_end(
                known,
                &mut entry.grant.state,
                &mut entry.ends,
                &mut entry.ended_by,
                &mut entry.cause,
            );
            true
        });
        out.translated_grants
            .retain(|id, _| out.grants.contains_key(id));
        out
    }
}
