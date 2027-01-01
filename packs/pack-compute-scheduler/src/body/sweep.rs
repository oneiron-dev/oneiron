//! The sweep: what the provider shows of every create that may stand, and the guards that did not fire. It asks for no
//! delete itself.

use super::book::Book;
use super::leased::Leased;
use super::{Entry, answer};
use crate::forms::rent::RentState;
use crate::forms::seen::PassSeen;
use crate::forms::stored::Kept;
use crate::forms::{AttemptPhase, V1};
use crate::names::{verb, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Batch;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry as Slot;

/// The most creates one pass asks about: each is a request to a provider.
const LOOKS_MAX: usize = 32;
/// How long a create is left alone before it is looked up: its word is on its way.
const NEW_MS: u64 = 60_000;
const MINUTE_MS: u64 = 60_000;

impl Entry<'_> {
    pub(super) fn sweep_pass(&self) -> Result<Answer, Refusal> {
        let now = self.cx.at;
        let book = Book::read(self);
        let old = |at: Moment| now.0.saturating_sub(at.0) >= NEW_MS;
        let mut stand: Vec<Id> = book
            .boxes()
            .filter(|one| one.gone_at.is_none() && old(one.made_at))
            .map(|one| one.create_key)
            .collect();
        // Where there are more than one pass asks about, each pass starts where the one before ended.
        let passes = usize::try_from(now.0 / MINUTE_MS).unwrap_or(0);
        if let Some(from) = passes
            .wrapping_mul(LOOKS_MAX)
            .checked_rem(stand.len())
            .filter(|_| stand.len() > LOOKS_MAX)
        {
            stand.rotate_left(from);
        }
        let mut seen = PassSeen {
            v: V1,
            looked_at: 0,
            moved: 0,
            missed: Vec::new(),
        };
        let (mut batch, mut read) = (Batch::new(), BTreeMap::<Id, Leased>::new());
        for key in stand.into_iter().take(LOOKS_MAX) {
            let Some(mut it) = Leased::of(self, &key) else {
                continue;
            };
            // One that is given back and shows nothing has nothing to look for.
            if it.is_gone() {
                continue;
            }
            seen.looked_at += 1;
            let wrong = match self.look_up(&it) {
                Ok(reply) => it.answered(&reply, now),
                Err(word) => Some(word),
            };
            if let Some(word) = wrong {
                let doubt = [words::UNKNOWN_RESOURCE, words::EXCESS, words::IN_DOUBT];
                if doubt.contains(&word) {
                    batch = batch.and(self.noticed(&it.made, word.clone(), &it.made.key.place));
                }
                seen.missed.push((it.made.lease, word));
            }
            seen.moved += u32::from(it.is_changed());
            let state = it.state.as_ref();
            let ending = state.is_some_and(|one| one.ending.is_some());
            let stopped = state.is_some_and(|one| matches!(one.state, RentState::Stopped { .. }));
            let late = it.made.stop_by <= now || it.permit.cancel.is_some();
            let stands = it.permit.phase != AttemptPhase::AwaitInvoice;
            // The guard did not end it, or it stopped before its time: its disk bills on.
            it.touched =
                !it.is_gone() && stands && !ending && (stopped || late || it.is_given_back());
            read.insert(key, it);
        }
        let (judged, ended) = self.judged(&book, &book.domains().map(|one| one.domain).collect());
        batch = batch.and(judged);
        for key in ended {
            if let Slot::Vacant(one) = read.entry(key)
                && let Some(it) = Leased::of(self, &key)
            {
                one.insert(it);
            }
            if let Some(it) = read.get_mut(&key) {
                it.touched = !it.is_gone();
            }
        }
        batch = read
            .values()
            .fold(batch, |batch, it| batch.and(it.writes()));
        let due = read.values().filter(|it| it.touched);
        let due: Vec<_> = due.map(|it| it.made.row_key()).collect();
        if batch.is_empty() && due.is_empty() && seen.missed.is_empty() {
            return Ok(Answer::default());
        }
        let said = answer(&seen, batch);
        Ok(due.into_iter().fold(said, |said, about| {
            said.arming(verb::LEASE_EXPIRE, about, now)
        }))
    }
}
