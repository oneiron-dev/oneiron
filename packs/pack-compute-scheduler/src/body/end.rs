//! How a lease ends: by the one it is for, by the Owner, or by itself. The guard of each create is armed when it is
//! paid and again at each firing, until the provider proved that nothing stands.

use super::leased::Leased;
use super::{Cut, Entry, not_found, refuse, stale, written};
use crate::forms::rent::{Down, DownAction, RentState, ResourceKind, ResourceRef};
use crate::forms::seen::{
    LeaseDoneArgs, LeaseReleaseArgs, PassSeen, UnknownLetGoArgs, VolumeDestroyArgs,
};
use crate::forms::stored::{self, Kept};
use crate::forms::{
    DomainRow, DomainStatus, ExecRow, FundingPolicyRow, LeaseRow, Revision, UnknownRow, V1,
    VolumePhase, VolumeUsageRow, encode, read_exact,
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
        provider: &Name,
        account: &Id,
        place: &Place,
        resource: &ResourceRef,
        disposal_rev: Option<Revision>,
    ) -> Result<RentState, Name> {
        let bound = self.account_of(provider, account);
        let (_, bound) = bound.ok_or(words::NOT_BOUND)?;
        let ask = Down {
            v: V1,
            ctx: offer::ctx(place, &bound),
            op_id: end_id(resource, self.cx.at),
            resource: resource.clone(),
            action: action(resource.kind),
            not_after: Moment(self.cx.at.0.saturating_add(LEAVES_WITHIN_MS)),
            disposal_rev,
        };
        let said = self.ask_provider(op::DOWN, provider, place, &ask);
        let bytes = said.map_err(|refusal| refusal.word)?;
        match read_exact::<RentState>(&bytes).ok_or(words::BAD_FORM)? {
            RentState::Refused { word } | RentState::CannotTell { word } => Err(word),
            state => Ok(state),
        }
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
        let (made, place) = (&it.made, it.made.key.place);
        match self.take_down(&made.provider, &made.account, &place, &resource, None) {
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

    /// The commands of a lease.
    fn commands(&self, lease: &Id) -> Vec<ExecRow> {
        let rows = self.all::<ExecRow>(&lease.to_stored(), Cut::All);
        rows.into_iter().map(|(_, one)| one).collect()
    }

    fn status_of(&self, domain: &Id) -> DomainStatus {
        let found = self.find::<DomainRow>(&stored::domain(domain), Cut::All);
        found.map_or(DomainStatus::StopNew, |(_, one)| one.status)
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
        let mut seen = PassSeen {
            v: V1,
            looked_at: 1,
            moved: 0,
            missed: Vec::new(),
        };
        if it.is_gone() {
            return Ok(self.reap(&it, &policy, seen, about));
        }
        let idle = RentState::Requested;
        let (state, last_used, ending, done) = match &it.state {
            Some(one) => (&one.state, one.last_used, one.ending.as_ref(), one.done),
            // Its lease was erased: nobody uses it.
            None => (&idle, it.made.made_at, None, true),
        };
        let last_use = leak::last_use(last_used, &self.commands(&it.made.lease));
        let guarded = Guarded {
            stop_by: it.made.stop_by,
            last_use,
            state,
            ending,
            cancel: it.permit.cancel.as_ref().filter(|_| it.is_its_round()),
            done,
            unpaid: it.is_given_back(),
            status: self.status_of(&it.made.billing_domain),
        };
        let Some(why) = leak::why_end(&guarded, &policy, now) else {
            let ends = leak::ends_at(it.made.stop_by, last_use, &policy);
            return Ok(Answer::default().arming(verb::LEASE_EXPIRE, about, ends));
        };
        let wrong = self.end(&mut it, why);
        let mut batch = it.writes();
        seen.moved = u32::from(it.is_changed());
        if let Some(word) = wrong {
            batch = batch.and(self.noticed(&it.made, word.clone(), &it.made.key.place));
            seen.missed.push((it.made.lease, word));
        }
        let again = policy.guard_interval_ms.max(LOOK_AGAIN_MS);
        let again = Moment(now.0.saturating_add(again));
        Ok(super::answer(&seen, batch).arming(verb::LEASE_EXPIRE, about, again))
    }

    /// Deletes the scratch volumes of a lease whose box is gone, each once its time has come.
    fn reap(
        &self,
        it: &Leased,
        policy: &FundingPolicyRow,
        mut seen: PassSeen,
        about: RowKey,
    ) -> Answer {
        let (made, now) = (&it.made, self.cx.at);
        let of_it = self.all::<VolumeUsageRow>(&made.storage_domain.to_stored(), Cut::All);
        let mut batch = Batch::new();
        let mut next: Option<Moment> = None;
        for (row, volume) in of_it {
            if volume.resource.create_key != made.create_key {
                continue;
            }
            let Some(mut due) = leak::reaped_at(&volume, policy) else {
                continue;
            };
            if due <= now {
                due = Moment(now.0.saturating_add(LEAVES_WITHIN_MS));
                let (place, it) = (&made.key.place, &volume.resource);
                let asked = self.take_down(&volume.provider, &volume.account, place, it, None);
                match asked {
                    Ok(_) => {
                        seen.moved += 1;
                        let phase = VolumePhase::Deleting;
                        if volume.phase != phase {
                            let new = VolumeUsageRow { phase, ..volume };
                            batch = batch.and(new.over(row.place, Some(&row)));
                        }
                    }
                    Err(word) => seen.missed.push((made.lease, word)),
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
        let due = if done {
            Moment(now.0.saturating_add(DONE_REST_MS))
        } else {
            let policy = self.policy_of(&it.made);
            let policy = policy.ok_or_else(|| not_found("policy"))?;
            leak::ends_at(it.made.stop_by, now, &policy)
        };
        let said = written(lease.lease, word, it.writes());
        Ok(said.arming(verb::LEASE_EXPIRE, it.made.row_key(), due))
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
        let said = written(lease.lease, word, it.writes());
        Ok(said.arming(verb::LEASE_EXPIRE, it.made.row_key(), again))
    }

    /// The thing was in a reading of late: what nobody saw for long may be another by now.
    fn shown_lately(&self, seen_at: Moment) -> Result<(), Refusal> {
        let fresh = self.cx.at.0.saturating_sub(seen_at.0) <= SHOWN_WITHIN_MS;
        let why = "no reading of late shows it: wait for the next one";
        fresh
            .then_some(())
            .ok_or_else(|| refuse(words::STALE_READING, why))
    }

    fn taken(&self, word: Name) -> Refusal {
        refuse(
            words::DENIED_BY_PROVIDER,
            format!("the provider does not take it down: {word}"),
        )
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
        self.as_it_stood(&a.volume_rev, &at, &row)?;
        if volume.mounted != Some(false) {
            let why = "a box may have it mounted";
            return Err(refuse(words::VOLUME_HELD, why));
        }
        self.shown_lately(volume.seen_at)?;
        let (of, rev) = ((&volume.provider, &volume.account), Some(a.volume_rev));
        self.take_down(of.0, of.1, &row.place, &volume.resource, rev)
            .map_err(|word| self.taken(word))?;
        let new = VolumeUsageRow {
            phase: VolumePhase::Deleting,
            ..volume
        };
        let batch = new.over(row.place, Some(&row));
        Ok(written(a.storage_domain, words::ASKED, batch))
    }

    fn as_it_stood(&self, seen: &Revision, at: &RowKey, row: &Row) -> Result<(), Refusal> {
        ((&seen.row, seen.version) == (at, row.version()))
            .then_some(())
            .ok_or_else(|| stale("the thing"))
    }

    /// `compute.unknown.let_go`: the Owner lets go what no row here knows, as the very thing that was listed of late:
    /// its provider compares the id, the incarnation and the vault's tag before it takes anything down.
    pub(super) fn let_go(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: UnknownLetGoArgs = self.args()?;
        let at = a.unknown_rev.row.clone();
        let found = self.find::<UnknownRow>(&at, Cut::Inside);
        let (row, it) = found
            .filter(|(row, one)| row.place == self.cx.place && one.resource == a.resource)
            .ok_or_else(|| not_found("thing"))?;
        self.as_it_stood(&a.unknown_rev, &at, &row)?;
        self.shown_lately(it.last_seen)?;
        let rev = Some(a.unknown_rev);
        self.take_down(&it.provider, &it.account, &row.place, &it.resource, rev)
            .map_err(|word| self.taken(word))?;
        let about = it.storage_domain;
        let batch = UnknownRow { let_go: true, ..it }.over(row.place, Some(&row));
        Ok(written(about, words::ASKED, batch))
    }
}
