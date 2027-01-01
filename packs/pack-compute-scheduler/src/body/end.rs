//! How a lease ends: by the one it is for, by the Owner, or by itself. The guard of each create is armed when it is
//! paid and again at each firing, until the provider proved that nothing stands.

use super::book::Book;
use super::leased::Leased;
use super::{Cut, Entry, not_found, refuse, stale, written};
use crate::forms::rent::{Down, DownAction, RentState, RequestCtx, ResourceKind, ResourceRef};
use crate::forms::seen::{
    LeaseDoneArgs, LeaseReleaseArgs, PassSeen, UnknownLetGoArgs, VolumeDestroyArgs,
};
use crate::forms::stored::{self, Kept};
use crate::forms::{
    BoxUsageRow, CreditBucketRow, DomainRow, DomainStatus, ExecRow, FundingPolicyRow, LeaseRow,
    OfAccount, Revision, UnknownRow, V1, VolumePhase, VolumeUsageRow, encode, read_exact,
};
use crate::leak::{self, Guarded};
use crate::names::{op, verb, words};
use crate::permit::Move;
use crate::{offer, purposes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Row, RowKey};
use core_pack_api::{Answer, armed_about};

/// How long a lease that was called done can be taken up again.
const DONE_REST_MS: u64 = 60_000;
/// An end that did not leave by then does not leave: the guard asks again.
const LEAVES_WITHIN_MS: u64 = 300_000;
/// How soon the guard looks again at least, and how late a stale volume at most.
const LOOK_AGAIN_MS: u64 = 15_000;
/// How old the last reading may be that shows a thing the Owner lets go.
const SHOWN_WITHIN_MS: u64 = 900_000;

fn action(kind: ResourceKind) -> DownAction {
    match kind {
        ResourceKind::Box => DownAction::DeleteBox,
        ResourceKind::Volume => DownAction::DeleteVolume,
        ResourceKind::Snapshot => DownAction::DeleteSnapshot,
    }
}

/// The id of an end: the same for a while, so that one is on its way at a time, and then a new one. Of an end whose
/// answer was lost nobody hears again, and to take the same thing down twice does no harm.
fn end_id(resource: &ResourceRef, now: Moment) -> Id {
    let turn = now.0 / LEAVES_WITHIN_MS;
    Id::of(purposes::END, &[&encode(resource), &turn.to_be_bytes()])
}

impl Entry<'_> {
    /// Asks the provider to take one thing down. Its answer is no proof that it is gone, unless it says so.
    fn take_down(
        &self,
        ctx: RequestCtx,
        resource: &ResourceRef,
        disposal_rev: Option<Revision>,
    ) -> Result<RentState, Name> {
        let (provider, place) = (ctx.provider.clone(), ctx.place);
        let ask = Down {
            v: V1,
            ctx,
            op_id: end_id(resource, self.cx.at),
            resource: resource.clone(),
            action: action(resource.kind),
            not_after: Moment(self.cx.at.0.saturating_add(LEAVES_WITHIN_MS)),
            disposal_rev,
        };
        let said = self.ask_provider(op::DOWN, &provider, &place, &ask);
        let bytes = said.map_err(|refusal| refusal.word)?;
        match read_exact::<RentState>(&bytes).ok_or(words::BAD_FORM)? {
            RentState::Refused { word } | RentState::CannotTell { word } => Err(word),
            state => Ok(state),
        }
    }

    /// Whom a request about what stands beside a box goes to: as its create went, and as the account is bound where
    /// nobody here made it.
    fn ctx_for(
        &self,
        create_key: &Id,
        at: (&Name, &Id),
        place: &Place,
    ) -> Result<RequestCtx, Name> {
        let made = self.find::<BoxUsageRow>(&stored::box_usage(create_key), Cut::All);
        if let Some((_, made)) = made {
            return Ok(offer::ctx_of(&made));
        }
        let bound = self.account_of(at).map(|(_, one)| offer::ctx(place, &one));
        bound.ok_or(words::NOT_BOUND)
    }

    /// Ends the lease: looks at what stands, and asks for its delete. What is done of it is in `it`, and a word says
    /// what could not be done now.
    fn end(&self, it: &mut Leased, why: Name) -> Option<Name> {
        let now = self.cx.at;
        if let Some(state) = &mut it.state {
            state.ending.get_or_insert(why);
        }
        it.moved(Move::End, now);
        let wrong = match self.look_up(it) {
            Ok(reply) => it.answered(&reply, now),
            Err(word) => Some(word),
        };
        let Some(resource) = it.made.resource.clone().filter(|_| !it.is_gone()) else {
            return wrong;
        };
        match self.take_down(offer::ctx_of(&it.made), &resource, None) {
            Ok(RentState::Gone { at, billed_ms }) => {
                let evidence = Id::of(purposes::END, &[&encode(&(at, billed_ms))]);
                it.gone(at.min(now), billed_ms, evidence, now);
                it.saw(RentState::Gone { at, billed_ms });
                None
            }
            Ok(RentState::NeverCreated) => Some(words::IN_DOUBT),
            Ok(state) => {
                it.saw(state);
                wrong
            }
            Err(word) => Some(word),
        }
    }

    fn status_of(&self, domain: &Id) -> DomainStatus {
        let found = self.find::<DomainRow>(&stored::domain(domain), Cut::All);
        found.map_or(DomainStatus::StopNew, |(_, one)| one.status)
    }

    /// Until when the credit a create was made on is there, as it is enrolled now.
    fn funded_until(&self, it: &Leased) -> Moment {
        let drawn = it.permit.plan.as_ref().filter(|_| it.is_its_round());
        let drawn = drawn.and_then(|offer| offer.bucket);
        let bucket = drawn.and_then(|(bucket, period)| {
            self.find::<CreditBucketRow>(&stored::bucket(&bucket, &period), Cut::All)
        });
        bucket.map_or(Moment(u64::MAX), |(_, one)| one.closes_at)
    }

    /// Why a create ends now, if it does, and when its guard looks at it next: one rule for the guard, for the sweep
    /// that finds what the guard missed, and for every act that changes how it stands. `run`: a command as this act
    /// writes it.
    pub(super) fn guards(
        &self,
        it: &Leased,
        policy: &FundingPolicyRow,
        run: Option<&ExecRow>,
    ) -> (Option<Name>, Moment) {
        let idle = RentState::Requested;
        let rest = |at: Moment| Moment(at.0.saturating_add(DONE_REST_MS));
        let (state, last_used, ending, done) = match &it.state {
            Some(one) => {
                let done = one.done.then(|| rest(one.last_used));
                (&one.state, one.last_used, one.ending.as_ref(), done)
            }
            // Its lease was erased: nobody uses it.
            None => (&idle, it.made.made_at, None, Some(it.made.made_at)),
        };
        let written = self.all::<ExecRow>(&it.made.lease.to_stored(), Cut::All);
        let written = written.iter().map(|(_, one)| one);
        let written = written.filter(|one| run.is_none_or(|run| run.exec_id != one.exec_id));
        let guarded = Guarded {
            stop_by: it.made.stop_by.min(self.funded_until(it)),
            last_use: leak::last_use(last_used, written.chain(run)),
            state,
            ending,
            cancel: it.permit.cancel.as_ref().filter(|_| it.is_its_round()),
            done,
            unpaid: it.is_given_back(),
            status: self.status_of(&it.made.billing_domain),
        };
        let why = leak::why_end(&guarded, policy, self.cx.at);
        (why, leak::looks_at(&guarded, policy))
    }

    /// The answer, with the guard of the create due at the earliest end it has now.
    pub(super) fn guarding(&self, said: Answer, it: &Leased, run: Option<&ExecRow>) -> Answer {
        let Some(policy) = self.policy_of(&it.made).filter(|_| !it.is_gone()) else {
            return said;
        };
        let (why, next) = self.guards(it, &policy, run);
        let due = why.map_or(next, |_| self.cx.at);
        said.arming(verb::LEASE_EXPIRE, it.made.row_key(), due)
    }

    /// `compute.lease.expire`: the guard of one create. It ends what has to end, asks again until it is gone, and
    /// then deletes the scratch volumes it left.
    pub(super) fn expire(&self) -> Result<Answer, Refusal> {
        let about = armed_about(self.raw)?;
        let now = self.cx.at;
        let key = Id::from_stored(&about.key).filter(|key| stored::box_usage(key) == about);
        let Some(mut it) = key.and_then(|key| Leased::of(self, &key)) else {
            return Ok(Answer::default());
        };
        let policy = self.policy_of(&it.made);
        let policy = policy.ok_or_else(|| not_found("policy"))?;
        let mut seen = super::pass(1);
        if it.is_gone() {
            return Ok(self.reap(&it, &policy, seen, about));
        }
        let why = match self.guards(&it, &policy, None) {
            (Some(why), _) => why,
            (None, next) => {
                return Ok(Answer::default().arming(verb::LEASE_EXPIRE, about, next));
            }
        };
        let wrong = self.end(&mut it, why);
        let mut batch = self.settled(&it);
        seen.moved = u32::from(it.is_changed());
        if let Some(word) = wrong {
            if it.disputed().as_ref() != Some(&word) {
                batch = batch.and(self.noticed(&it.made, word.clone(), &it.made.key.place));
            }
            seen.missed.push((it.made.lease, word));
        }
        let again = policy.guard_interval_ms.max(LOOK_AGAIN_MS);
        let again = Moment(now.0.saturating_add(again));
        Ok(super::answer(&seen, batch).arming(verb::LEASE_EXPIRE, about, again))
    }

    /// Deletes the scratch volumes of a lease whose box is gone, each once its time has come. A volume is first
    /// written as one that is being deleted, over the very row that showed it free: work that would mount it writes
    /// that row too, so only one of the two goes through. The next firing then asks for its delete and names that
    /// row's version.
    fn reap(
        &self,
        it: &Leased,
        policy: &FundingPolicyRow,
        mut seen: PassSeen,
        about: RowKey,
    ) -> Answer {
        let (made, now) = (&it.made, self.cx.at);
        let of_it = self.all::<VolumeUsageRow>(&made.storage_domain.to_stored(), Cut::All);
        let book = Book::read(self);
        let mut batch = Batch::new();
        let mut next: Option<Moment> = None;
        for (row, volume) in of_it {
            if volume.resource.create_key != made.create_key {
                continue;
            }
            let Some(mut due) = leak::reaped_at(&volume, policy) else {
                continue;
            };
            // An old listing says nothing of who mounted it since.
            let meter = book.meter(volume.at());
            let fresh = now.0.saturating_sub(volume.seen_at.0) <= policy.max_age_ms
                && meter.is_some_and(|one| one.failing.is_none());
            if due <= now {
                due = Moment(now.0.saturating_add(LEAVES_WITHIN_MS));
                if !fresh || book.mounts(&volume) {
                    // The next listing says more.
                } else if volume.phase != VolumePhase::Deleting {
                    let phase = VolumePhase::Deleting;
                    batch = batch.and(VolumeUsageRow { phase, ..volume }.again(&row));
                    seen.moved += 1;
                    due = Moment(now.0.saturating_add(1));
                } else {
                    let (place, it) = (&made.key.place, &volume.resource);
                    let free = self.is_free_now(volume.at(), place, it);
                    let ask = |()| self.take_down(offer::ctx_of(made), it, Some(volume.rev(&row)));
                    if let Err(word) = free.and_then(ask) {
                        seen.missed.push((made.lease, word));
                    }
                }
            }
            next = Some(next.map_or(due, |next| next.min(due)));
        }
        let said = super::answer(&seen, batch);
        match next {
            Some(due) => said.arming(verb::LEASE_EXPIRE, about, due),
            None => said,
        }
    }

    /// The lease of this id that is the caller's, at the version he saw. The Owner's alone with `owner`.
    pub(super) fn his_lease(
        &self,
        lease: &Id,
        seen: Option<&Revision>,
    ) -> Result<(LeaseRow, Leased), Refusal> {
        let none = || not_found("lease");
        let found = self.find::<LeaseRow>(&stored::lease(lease), Cut::Inside);
        let (row, lease) = found.ok_or_else(none)?;
        let it = Leased::of(self, &lease.create_key).ok_or_else(none)?;
        if row.place != self.cx.place || !self.holds(&it.permit.actor, &lease.holder) {
            return Err(none());
        }
        if let Some(seen) = seen {
            let at = stored::lease_state(&lease.lease);
            let row = self.view.get(&at).ok_or_else(none)?;
            if (&seen.row, seen.version) != (&at, row.version()) {
                return Err(stale("the lease"));
            }
        }
        Ok((lease, it))
    }

    /// `compute.lease.done`: nobody needs it any more. It ends a little later, so that this can be taken back.
    pub(super) fn lease_done(&self, done: bool) -> Result<Answer, Refusal> {
        let a: LeaseDoneArgs = self.args()?;
        let (lease, mut it) = self.his_lease(&a.lease, Some(&a.lease_rev))?;
        let (gone, now) = (it.is_gone(), self.cx.at);
        let word = if done { words::DONE } else { words::UNDONE };
        let state = it.state.as_mut().ok_or_else(|| not_found("lease"))?;
        if !done && (state.ending.is_some() || gone) {
            let why = "the lease is being ended already";
            return Err(refuse(words::BUSY, why));
        }
        if state.done == done || gone {
            return Ok(written(lease.lease, word, Batch::new()));
        }
        (state.done, state.last_used) = (done, now);
        let said = written(lease.lease, word, it.writes());
        Ok(self.guarding(said, &it, None))
    }

    /// `compute.lease.release`: the Owner ends it now, used or not.
    pub(super) fn release_lease(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: LeaseReleaseArgs = self.args()?;
        let (lease, mut it) = self.his_lease(&a.lease, Some(&a.lease_rev))?;
        if it.is_gone() {
            return Ok(written(lease.lease, words::RELEASED, Batch::new()));
        }
        // What the provider does not do now, the guard asks for again.
        let wrong = self.end(&mut it, a.why);
        let word = wrong.map_or(words::RELEASED, |_| words::ASKED);
        let again = Moment(self.cx.at.0.saturating_add(LOOK_AGAIN_MS));
        let said = written(lease.lease, word, self.settled(&it));
        Ok(said.arming(verb::LEASE_EXPIRE, it.made.row_key(), again))
    }

    /// The thing was in a reading of late: what nobody saw for long may be another by now.
    fn shown_lately(&self, seen_at: Moment) -> Result<(), Refusal> {
        let fresh = self.cx.at.0.saturating_sub(seen_at.0) <= SHOWN_WITHIN_MS;
        let why = "no reading of late shows it: wait for the next one";
        let no = || refuse(words::STALE_READING, why);
        fresh.then_some(()).ok_or_else(no)
    }

    /// The thing is listed by its provider now, whole, as the very one, and nothing has it mounted.
    fn is_free_now(&self, at: (&Name, &Id), place: &Place, it: &ResourceRef) -> Result<(), Name> {
        let (_, bound) = self.account_of(at).ok_or(words::NOT_BOUND)?;
        let page = self.reading_of(place, &bound, &Book::read(self))?.page;
        let id = (&it.id, &it.incarnation);
        let (mut boxes, mut volumes) = (page.boxes.iter(), page.volumes.iter());
        let listed = match it.kind {
            ResourceKind::Box => boxes.any(|one| (&one.id, &one.incarnation) == id),
            _ => match volumes.find(|one| (&one.id, &one.incarnation) == id) {
                Some(one) if one.mounted != Some(false) => return Err(words::VOLUME_HELD),
                found => found.is_some(),
            },
        };
        listed.then_some(()).ok_or(words::NOT_FOUND)
    }

    /// Lets one thing go on the Owner's word: as he saw it, while a reading of late shows it, and only where a fresh
    /// listing shows it free.
    fn disposed(
        &self,
        (row, at): (&Row, (&Name, &Id)),
        it: &ResourceRef,
        (seen_at, seen, is): (Moment, Revision, Revision),
    ) -> Result<(), Refusal> {
        if seen != is {
            return Err(stale("the thing"));
        }
        self.shown_lately(seen_at)?;
        let free = self.is_free_now(at, &row.place, it);
        let asked = free
            .and_then(|()| self.ctx_for(&it.create_key, at, &row.place))
            .and_then(|ctx| self.take_down(ctx, it, Some(seen)));
        let no = |word| {
            let why = format!("the provider does not take it down: {word}");
            refuse(words::DENIED_BY_PROVIDER, why)
        };
        asked.map(drop).map_err(no)
    }

    /// `compute.volume.destroy`: the Owner lets a volume go, with what is on it. One that is mounted is not taken.
    pub(super) fn destroy_volume(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: VolumeDestroyArgs = self.args()?;
        let at = stored::volume_usage(&a.storage_domain, &a.resource.id, &a.resource.incarnation);
        let found = self.find::<VolumeUsageRow>(&at, Cut::Inside);
        let (row, volume) = found
            .filter(|(row, one)| row.place == self.cx.place && one.resource == a.resource)
            .ok_or_else(|| not_found("volume"))?;
        if volume.mounted != Some(false) || Book::read(self).mounts(&volume) {
            let why = "a box may have it mounted";
            return Err(refuse(words::VOLUME_HELD, why));
        }
        let seen = (volume.seen_at, a.volume_rev, volume.rev(&row));
        self.disposed((&row, volume.at()), &volume.resource, seen)?;
        let phase = VolumePhase::Deleting;
        let batch = VolumeUsageRow { phase, ..volume }.again(&row);
        Ok(written(a.storage_domain, words::ASKED, batch))
    }

    /// `compute.unknown.let_go`: the Owner lets go what no row here knows, as the very thing that was listed of late:
    /// its provider compares the id, the incarnation and the vault's tag before it takes anything down.
    pub(super) fn let_go(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: UnknownLetGoArgs = self.args()?;
        let found = self.find::<UnknownRow>(&a.unknown_rev.row, Cut::Inside);
        let (row, it) = found
            .filter(|(row, one)| row.place == self.cx.place && one.resource == a.resource)
            .ok_or_else(|| not_found("thing"))?;
        let seen = (it.last_seen, a.unknown_rev, it.rev(&row));
        self.disposed((&row, it.at()), &it.resource, seen)?;
        let about = it.storage_domain;
        let batch = UnknownRow { let_go: true, ..it }.again(&row);
        Ok(written(about, words::ASKED, batch))
    }
}
