//! `compute.rent.look_up`: what became of the box of a key, or of a volume. The control app writes down what it was
//! asked for before it asks Modal, so its word is a proof; that it knows nothing is none.

use super::*;

/// A create leaves well within this time of its act.
const LEAVES_WITHIN_MS: u64 = 60_000;

type State = Result<RentState, Refusal>;

impl Entry<'_> {
    pub(super) fn look_up(&self, ask: LookUp) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        let volume = (ask.resource.as_ref()).filter(|one| one.kind == ResourceKind::Volume);
        let (state, whole, evidence) = if let Some(volume) = volume {
            let (meter, evidence) = self.reading(&bound, self.cx.at)?;
            let state = self.volume_state(&bound, volume, &meter);
            (state, meter.whole, evidence)
        } else {
            self.is_ours(&bound)?;
            let far = self.read(&bound, wire::sandbox(&ask.create_key))?;
            let state = self.box_state(&bound, &ask, &far)?;
            (state, true, wire::evidence(&far.body))
        };
        say(&LookupReply {
            v: V1,
            state,
            as_of: self.cx.at,
            whole,
            evidence,
        })
    }

    fn box_state(&self, bound: &Bound, ask: &LookUp, far: &FarAnswer) -> State {
        let row = self.request(&ask.create_key).map(|(_, row)| row);
        // The create of this key left under another account: this one's workspace says nothing of it.
        if (row.as_ref()).is_some_and(|row| row.about.account() != ask.ctx.account) {
            return Ok(cannot_tell(said::UNKNOWN_RESOURCE));
        }
        if far.status == 404 {
            return Ok(self.forgotten(row.as_ref()));
        }
        let name = label::key_label(&ask.create_key);
        let ours = |one: &BoxSeen| one.seen.vault_tag == bound.tag && one.seen.lease_tag == name;
        let made = wire::made(far).ok_or_else(|| unreadable("the sandbox"))?;
        Ok(match (made, row) {
            // It may be ours and may bill, and nobody takes it up.
            (Made::Box(one), _) if !ours(&one) => cannot_tell(words::NOT_ITS_OWN),
            // Our labels, and no create of this vault's rows: nobody takes it up either.
            (_, None) => cannot_tell(said::UNKNOWN_RESOURCE),
            (Made::Refused(reason), _) => refused(refusal_word(&reason)),
            (Made::Asked, _) => cannot_tell(said::NOT_CONFIRMED),
            (Made::Box(one), Some(row)) => self.state_of(&one, &row),
        })
    }

    /// The control app knows nothing of the key. A box that stood is gone once the time it was made with is over.
    /// Of a create that nobody can confirm it proves nothing: the request may still arrive.
    pub(super) fn forgotten(&self, row: Option<&RequestRow>) -> RentState {
        let Some(row) = row else {
            // No create of this key ever left this vault.
            return RentState::NeverCreated;
        };
        let ended = row.about.create().map(|one| one.ends_at);
        let ended = ended.filter(|at| *at <= self.cx.at);
        // A create that was asked for just now may not have left yet.
        let old = moment::after(row.asked_at, LEAVES_WITHIN_MS);
        match (row.told, ended) {
            _ if row.made_none() => RentState::NeverCreated,
            (_, Some(at)) if row.stood => gone_at(at),
            _ if row.stood => cannot_tell(said::IN_DOUBT),
            (None, _) if old.is_some_and(|old| self.cx.at < old) => RentState::Requested,
            _ => cannot_tell(said::NOT_CONFIRMED),
        }
    }

    fn state_of(&self, one: &BoxSeen, row: &RequestRow) -> RentState {
        let Some(create) = row.about.create() else {
            return cannot_tell(said::UNKNOWN_RESOURCE);
        };
        let resource = resource(&one.seen, create);
        match one.seen.phase {
            // However it ended: its time, no use, or Modal's own doing. Nothing of it is kept or bills.
            _ if one.over => gone(one, self.cx.at),
            BoxPhase::Starting => RentState::Starting { resource },
            BoxPhase::Running => RentState::Up {
                resource,
                address: one.seen.id.clone(),
                started_at: one.seen.created_at.unwrap_or(row.asked_at),
            },
            BoxPhase::Deleting => RentState::Stopping { resource },
            _ => cannot_tell(said::IN_DOUBT),
        }
    }

    /// A volume is the one that Modal gave this id. Another one of its name is none of it.
    fn volume_state(&self, bound: &Bound, asked: &ResourceRef, meter: &Meter) -> RentState {
        let mut volumes = meter.volumes.iter();
        match volumes.find(|one| one.incarnation == asked.incarnation) {
            None => self.no_volume(meter),
            Some(one) if one.vault_tag != bound.tag => refused(words::NOT_ITS_OWN),
            Some(one) => RentState::Up {
                resource: asked.clone(),
                address: one.id.clone(),
                started_at: one.created_at.unwrap_or(meter.as_of),
            },
        }
    }

    /// A volume that a whole reading does not list is gone.
    pub(super) fn no_volume(&self, meter: &Meter) -> RentState {
        match meter.whole {
            true => gone_at(self.cx.at),
            false => cannot_tell(said::PARTIAL_READING),
        }
    }
}

pub(super) fn gone(one: &BoxSeen, now: Moment) -> RentState {
    let billed_ms =
        (one.seen.created_at.zip(one.ended)).and_then(|(from, to)| moment::between(from, to));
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
        "volumes_unread" => said::PARTIAL_READING,
        "volume_exists" => said::VOLUME_HELD,
        "too_late" => words::TOO_LATE,
        _ => said::DENIED_BY_PROVIDER,
    }
}

/// Whether a box is the one a resource names, in this vault.
pub(super) fn box_is(one: &BoxSeen, resource: &ResourceRef, bound: &Bound) -> bool {
    one.seen.id == resource.id
        && one.seen.vault_tag == bound.tag
        && one.seen.lease_tag == label::key_label(&resource.create_key)
}

pub(super) fn resource(one: &BoxObs, create: &CreateRow) -> ResourceRef {
    ResourceRef {
        kind: ResourceKind::Box,
        id: one.id.clone(),
        incarnation: one.incarnation.clone(),
        owner_tag: one.vault_tag.clone(),
        create_key: create.create_key,
        original_effect: create.effect,
    }
}
