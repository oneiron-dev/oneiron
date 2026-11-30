//! The part as an act's own ancestors knew it (card T2; ARCH-0040 `#vault-authority`: "a grant
//! authorizes only its own causal descendants").
//!
//! Grant's own signed acts (a give, a narrowing, a take-back or give-up, a delegation, a pass) are
//! judged on what their signer held AT THE ACT'S PARENTS, never on the part as folded so far: the
//! fold meets two acts of one moment in either order, and the authority of each must be the same in
//! both. An end the act had not seen does not take its authority away here; it reaches the act by
//! the one rule of [`crate::ends::reaches_whole`], met in both orders.

use crate::fold::GrantPart;
use crate::types::GrantState;
use core_vault::ActId;
use std::collections::BTreeSet;

impl GrantPart {
    /// The part as an act that knew exactly the acts in `known` saw it: a Grant whose give it had
    /// not seen is absent; a Grant whose end it had not seen stands; a widening or a narrowing it had
    /// not seen is not applied (a maximum lowered by it included); a take-back it had not seen is
    /// not held.
    pub(crate) fn as_known(&self, known: &BTreeSet<ActId>) -> GrantPart {
        let unseen = |act: &Option<ActId>| act.is_some_and(|a| !known.contains(&a));
        let mut out = self.clone();
        out.grants.retain(|_, e| !unseen(&e.started_by));
        for e in out.grants.values_mut() {
            if let Some(first) = e.widenings.iter().position(|(act, _)| !known.contains(act)) {
                e.grant = e.widenings[first].1.clone();
                e.given_by = first.checked_sub(1).map(|i| e.widenings[i].0).or(e.started_by);
                e.widenings.truncate(first);
                e.narrowed_by.clear();
                (e.lowered_by, e.maxima_given) = e.lowered_before.get(first).cloned().unwrap_or_default();
                e.lowered_before.truncate(first);
            }
            if !e.lowered_by.is_empty() {
                e.grant.line_maxima = e.maxima_with(|by| !unseen(by));
                e.lowered_by.retain(|(by, _)| !unseen(by));
            }
            if !e.narrowed_by.is_empty() {
                let acts = std::mem::take(&mut e.narrowed_by);
                let kept: Vec<_> = e.grant.narrowings.drain(..).zip(acts.iter().copied().chain(std::iter::repeat(None))).filter(|(_, by)| !unseen(by)).collect();
                (e.grant.narrowings, e.narrowed_by) = kept.into_iter().unzip();
            }
            if e.state == GrantState::Ended && !e.ends.is_empty() {
                e.ends.retain(|act, _| known.contains(act));
                match e.ends.first_key_value().map(|(a, c)| (*a, *c)) {
                    Some((first, how)) => (e.ended_by, e.cause) = (Some(first), Some(how)),
                    None => (e.state, e.ended_by, e.cause) = (GrantState::Standing, None, None),
                }
            } else if e.state == GrantState::Ended && unseen(&e.ended_by) {
                e.state = GrantState::Standing;
                e.ended_by = None;
                e.cause = None;
            }
        }
        for ids in out.by_holder.values_mut() {
            ids.retain(|id| out.grants.contains_key(id));
        }
        for ends in out.take_backs.values_mut() {
            ends.retain(|(act, _)| known.contains(act));
        }
        out
    }
}
