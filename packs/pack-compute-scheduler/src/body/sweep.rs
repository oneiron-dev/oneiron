//! The sweep: what the provider shows of every create that may stand, and the guards that did not fire. It asks for no
//! delete itself.

use super::book::Book;
use super::leased::Leased;
use super::{Entry, answer};
use crate::forms::AttemptPhase;
use crate::forms::stored::Kept;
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

impl Entry<'_> {
    pub(super) fn sweep_pass(&self) -> Result<Answer, Refusal> {
        let now = self.cx.at;
        let book = Book::read(self);
        let old = |at: Moment| now.0.saturating_sub(at.0) >= NEW_MS;
        let stand = book.boxes.iter();
        let stand = stand.filter(|one| one.gone_at.is_none() && old(one.made_at));
        let mut stand: Vec<_> = stand.map(|one| (one.looked_at, one.create_key)).collect();
        // Where there are more than one pass asks about, the ones that waited longest are next.
        stand.sort();
        let many = stand.len() > LOOKS_MAX;
        let mut seen = super::pass(0);
        let (mut batch, mut read) = (Batch::new(), BTreeMap::<Id, Leased>::new());
        for (_, key) in stand {
            let Some(mut it) = Leased::of(self, &key) else {
                continue;
            };
            // One that is given back and shows nothing has nothing to look for.
            if it.is_gone() {
                continue;
            }
            if (seen.looked_at as usize) < LOOKS_MAX {
                seen.looked_at += 1;
                let wrong = match self.look_up(&it) {
                    Ok(reply) => it.answered(&reply, now),
                    Err(word) => Some(word),
                };
                let doubt = [words::UNKNOWN_RESOURCE, words::EXCESS, words::IN_DOUBT];
                let told = wrong.clone().filter(|word| doubt.contains(word));
                if let Some(word) = told.or(it.disputed().filter(|_| it.is_changed())) {
                    batch = batch.and(self.noticed(&it.made, word, &it.made.key.place));
                }
                seen.missed.extend(wrong.map(|word| (it.made.lease, word)));
                seen.moved += u32::from(it.is_changed());
                it.made.looked_at = many.then_some(now).or(it.made.looked_at);
            }
            // The guard did not end what it has to, by the guard's own rule.
            let due = self.policy_of(&it.made);
            let due = due.is_some_and(|policy| self.guards(&it, &policy, None).0.is_some());
            it.touched = !it.is_gone() && it.permit.phase != AttemptPhase::AwaitInvoice && due;
            read.insert(key, it);
        }
        let (judged, ended) =
            self.judged(&book, &book.domains.iter().map(|one| one.domain).collect());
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
        let all = read.values();
        batch = all.fold(batch, |batch, it| batch.and(it.writes()));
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
