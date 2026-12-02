//! The life of an address: bound and unbound (an account a person has), requested, settled, rotated and released
//! (an address of the vault's own, through the pack that provides it), and the signals seen for it.

use super::{Run, address_id, address_key, decode, done, encode, normal, refuse, secs, signal_key, unreadable};
use crate::address_life::{AddressLife, AddressShape, AddressState, AddressStep, AuthMode, FulfilmentLane, HoldWindow, LifeRefusal, hold_until};
use crate::assignment::{AssignmentRefusal, KeyHolder, check_claim};
use crate::forms::{AddressRef, AddressRow, BindArgs, Changed, Described, ProveRequest, Proved, ProvisionRequest, Provisioned, ReleaseRequest, Released, RequestArgs, SignalArgs, SignalNoted, SignalRow, StateSeen};
use crate::selection::Face;
use crate::{keys, kinds, port, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use core_pack_api::{Answer, PortAnswer, PortCall};

/// A step that is not on the address's table: a rotate or a hold of a delegated account is not offered
/// (the vault neither mints nor holds back what it does not own); any other is no step from this state.
fn life_refusal(refusal: LifeRefusal) -> Refusal {
    let word = if matches!(refusal, LifeRefusal::NotForDelegated) { words::NOT_OFFERED } else { words::NO_SUCH_STEP };
    refuse(word, format!("the address does not take that step: {}", refusal.word()))
}

/// What a port call of the provider gave: its answer, or the held act this act waits on.
enum Asked<T> {
    Answered(T),
    Waits(Answer),
    /// The filler's act was done in an earlier run of this act and its answer is not at hand.
    NotAtHand,
}

impl Run<'_> {
    /// One call of the pack that provides this kind of address.
    fn ask<T: serde::de::DeserializeOwned>(&self, provider: &Name, operation: Name, request: &[u8]) -> Result<Asked<T>, Refusal> {
        match self.core.call_port(&PortCall::new(port::PROVIDER, operation).filled_by(provider.clone()), request, None) {
            PortAnswer::Answered(bytes) => Ok(Asked::Answered(decode(&bytes, "the provider's answer")?)),
            PortAnswer::Held(held) => Ok(Asked::Waits(Answer::waiting_on(held))),
            PortAnswer::DoneNotAtHand(_) => Ok(Asked::NotAtHand),
            other => Err(other.answered().err().unwrap_or_else(|| unreadable("the port's answer"))),
        }
    }

    /// The batch that writes an address's row: a new one where none stood, else over the version read.
    fn put_address(&self, identity: Id, place: Place, was: Option<&Row>, row: &AddressRow) -> Result<Batch, Refusal> {
        let key = address_key(identity);
        let draft = Draft::in_form(key.clone(), kinds::ADDRESS, place, row).map_err(|_| unreadable("the address row"))?;
        Ok(Batch::new().expect(key, was.map_or(Expected::Absent, |row| Expected::Version(row.version()))).put(draft))
    }

    fn changed(identity: Id, row: &AddressRow) -> Changed {
        let held_back_until = match row.life.state {
            AddressState::HeldBack { until } => Some(Moment(until.saturating_mul(1000))),
            _ => None,
        };
        Changed { identity, state: StateSeen::of(row.life.state), held_back_until }
    }

    /// May the person `claimant` hold the address at `identity` now, with a life of `life`? The row is read
    /// whatever its place: an address has one holder in the vault. Answers the row that stands there, and its body
    /// when it is the claimant's own live row of the same kind (a second call changes nothing outside).
    /// A released address of the vault's own inside its hold answers `identity.held_back`, and the key that would
    /// let it through is `identity.release.hold`; a live address of another, or of another kind, is taken.
    fn check_free(&self, identity: Id, claimant: Id, life: &AddressLife) -> Result<(Option<Row>, Option<AddressRow>), Refusal> {
        let Some(row) = self.view.get(&address_key(identity)) else { return Ok((None, None)) };
        let holder = row.read_in_form::<AddressRow>().map_err(|_| unreadable("the address row"))?;
        let live = matches!(holder.life.state, AddressState::Requested | AddressState::Pending(_) | AddressState::Active | AddressState::Rotating);
        if live && (holder.speaks_for != claimant || holder.life.shape.is_vault_held() != life.shape.is_vault_held()) {
            return Err(refuse(words::ADDRESS_TAKEN, "the address has a holder"));
        }
        check_claim(&claimant, life, &[KeyHolder { id: holder.speaks_for, life: holder.life, erased: false }], false, secs(self.cx)).map_err(|refusal| match refusal {
            AssignmentRefusal::HeldBack => refuse(words::HELD_BACK, format!("the address was released and is held back from everyone else until its hold ends ({} says for how long)", keys::RELEASE_HOLD)),
            _ => refuse(words::ADDRESS_TAKEN, "the address has a holder"),
        })?;
        Ok((Some(row), live.then_some(holder)))
    }

    /// `identity.bind`: an account the person the act is for already has, under a login the keystore keeps.
    // NEED[G18]: the body records the login's handle; it cannot put a login into custody or prove it stands there.
    pub(super) fn bind(&self, args: BindArgs) -> Result<Answer, Refusal> {
        let key = normal(&args.platform, &args.address)?;
        let identity = address_id(key.platform(), key.address());
        let at = secs(self.cx);
        let window = HoldWindow { min_secs: 0, max_secs: None };
        let born = AddressLife::requested(AddressShape::Delegated, at);
        born.check_birth(AuthMode::OAuth).map_err(life_refusal)?;
        let (was, _) = self.check_free(identity, self.cx.for_whom.id, &born)?;
        let life = born.step(AddressStep::Bind(FulfilmentLane::Manual), at, window).and_then(|life| life.step(AddressStep::Fulfil, at, window)).map_err(life_refusal)?;
        // The mode its sends start at is the Setting's value at the binding.
        let start_mode = self.cx.settings.get(&keys::DELEGATED_START_MODE).and_then(Value::as_name).cloned().unwrap_or(crate::declaration::START_MODE_ALWAYS_ASK);
        let row = AddressRow { platform: args.platform, address: key.address().to_owned(), face: Face::OwnerAccount, speaks_for: self.cx.for_whom.id, facet: args.facet, login: Some(args.login), provider: None, life, asked_under: None, start_mode: Some(start_mode) };
        let batch = self.put_address(identity, self.cx.place, was.as_ref(), &row)?;
        done(&Self::changed(identity, &row), Answer { batch, ..Answer::default() }.ending_in(words::BOUND))
    }

    /// `identity.unbind`: the account is the person's as before; the row keeps no handle of its login.
    pub(super) fn unbind(&self, args: AddressRef) -> Result<Answer, Refusal> {
        let (was, mut row) = self.address_or_refuse(args.identity)?;
        if row.life.shape.is_vault_held() {
            return Err(refuse(words::NOT_OFFERED, format!("an address of the vault's own is released ({}), not unbound", verbs::RELEASE)));
        }
        if row.speaks_for != self.cx.for_whom.id {
            return Err(refuse(words::NO_SUCH_ADDRESS, "no address stands under that id here"));
        }
        let at = secs(self.cx);
        let window = HoldWindow { min_secs: 0, max_secs: None };
        row.life = row.life.step(AddressStep::Release, at, window).and_then(|life| life.step(AddressStep::End, at, window)).map_err(life_refusal)?;
        row.login = None;
        let batch = self.put_address(args.identity, was.place, Some(&was), &row)?;
        done(&Self::changed(args.identity, &row), Answer { batch, ..Answer::default() }.ending_in(words::UNBOUND))
    }

    /// `identity.request`: an address of the vault's own, asked of its provider once, under this act's id.
    pub(super) fn request(&self, args: RequestArgs) -> Result<Answer, Refusal> {
        if !args.shape.is_vault_held() {
            return Err(refuse(words::NOT_OFFERED, format!("an account a person already has is bound ({}), not requested", verbs::BIND)));
        }
        let key = normal(&args.platform, &args.address)?;
        let identity = address_id(key.platform(), key.address());
        let life = AddressLife::requested(args.shape, secs(self.cx));
        let (was, standing) = self.check_free(identity, args.speaks_for, &life)?;
        // The address is this person's already, asked for or live: nothing is asked of the provider again.
        if let Some(standing) = standing {
            return done(&Self::changed(identity, &standing), Answer::default());
        }
        // What the provider gives, before any request for an address is made of it.
        let described: Described = match self.ask(&args.provider, port::DESCRIBE, &[])? {
            Asked::Answered(described) => described,
            Asked::Waits(answer) => return Ok(answer),
            Asked::NotAtHand => return Err(unreadable("the provider's description")),
        };
        if described.platform != args.platform || !described.shapes.contains(&args.shape) {
            return Err(refuse(words::NOT_OFFERED, "the provider does not give this kind of address"));
        }
        let asked = ProvisionRequest { key: self.cx.act, identity, platform: args.platform.clone(), address: key.address().to_owned(), shape: args.shape, speaks_for: args.speaks_for };
        let mut row = AddressRow { platform: args.platform, address: key.address().to_owned(), face: args.face, speaks_for: args.speaks_for, facet: args.facet, login: None, provider: Some(args.provider.clone()), life, asked_under: Some(self.cx.act), start_mode: None };
        let outcome = match self.ask::<Provisioned>(&args.provider, port::PROVISION, &encode(&asked))? {
            Asked::Answered(outcome) => outcome,
            Asked::Waits(answer) => return Ok(answer),
            // Asked in an earlier run of this act: the outcome is not known here, and `prove` is asked for it.
            Asked::NotAtHand => Provisioned::Unknown,
        };
        let (word, due) = match outcome {
            Provisioned::Failed { reason } => return Err(refuse(words::PROVIDER_FAILED, format!("the provider did not make the address: {}", one_word(&reason)))),
            // The outcome is known: the provider holds the address. It is given to its person at the next firing.
            Provisioned::Held { login } => {
                self.provisioned(&mut row, login)?;
                (words::PROVISIONED, self.cx.at)
            }
            // Not known yet: the row stays requested and the provider's `prove` is asked later. No second request.
            Provisioned::Leaving | Provisioned::Unknown => (words::REQUESTED, Moment(self.cx.at.0.saturating_add(self.int(&keys::SETTLE_AFTER_MS)))),
        };
        let batch = self.put_address(identity, self.cx.place, was.as_ref(), &row)?;
        done(&Self::changed(identity, &row), Answer { batch, ..Answer::default() }.arming(verbs::SETTLE, address_key(identity), due).ending_in(word))
    }

    /// The provider holds the address: requested becomes provisioned, and the row names its login's handle.
    fn provisioned(&self, row: &mut AddressRow, login: Option<Id>) -> Result<(), Refusal> {
        row.life = row.life.step(AddressStep::Bind(FulfilmentLane::Api), secs(self.cx), HoldWindow { min_secs: 0, max_secs: None }).map_err(life_refusal)?;
        row.login = login;
        row.asked_under = None;
        Ok(())
    }

    /// `identity.settle`, the job armed for one address: a provisioned (or rotating) address becomes bound; a
    /// requested one is asked of the provider's `prove`, never requested again.
    pub(super) fn settle(&self, key: RowKey) -> Result<Answer, Refusal> {
        let identity = Id::from_stored(&key.key).filter(|_| key.table == kinds::ADDRESS).ok_or_else(|| unreadable("the address's key"))?;
        let (was, mut row) = self.address_or_refuse(identity)?;
        let at = secs(self.cx);
        let window = HoldWindow { min_secs: 0, max_secs: None };
        let mut answer = Answer::default();
        match (row.life.state, row.asked_under, row.provider.clone()) {
            (AddressState::Pending(_), _, _) | (AddressState::Rotating, None, _) => {
                row.life = row.life.step(AddressStep::Fulfil, at, window).map_err(life_refusal)?;
                answer = answer.ending_in(words::BOUND);
            }
            (AddressState::Requested | AddressState::Rotating, Some(asked_under), Some(provider)) => {
                let request = ProveRequest { key: asked_under, identity, platform: row.platform.clone(), address: row.address.clone() };
                let proved = match self.ask::<Proved>(&provider, port::PROVE, &encode(&request))? {
                    Asked::Answered(proved) => proved,
                    Asked::Waits(answer) => return Ok(answer),
                    Asked::NotAtHand => Proved::CannotTell,
                };
                match proved {
                    Proved::Held { login } if row.life.state == AddressState::Requested => {
                        self.provisioned(&mut row, login)?;
                        answer = answer.arming(verbs::SETTLE, key.clone(), self.cx.at).ending_in(words::PROVISIONED);
                    }
                    Proved::Held { login } => {
                        row.life = row.life.step(AddressStep::Fulfil, at, window).map_err(life_refusal)?;
                        (row.login, row.asked_under) = (login.or(row.login), None);
                        answer = answer.ending_in(words::ROTATED);
                    }
                    Proved::StillLeaving => return done(&Self::changed(identity, &row), answer.arming(verbs::SETTLE, key, Moment(self.cx.at.0.saturating_add(self.int(&keys::SETTLE_AFTER_MS))))),
                    // Proof that the request never arrived: a requested address that was never made holds nothing
                    // and its row goes; a rotation that never arrived leaves the address as live as it was.
                    Proved::NotHeld if row.life.state == AddressState::Requested => {
                        let batch = Batch::new().expect(key.clone(), Expected::Version(was.version())).delete(key);
                        return done(&Changed { identity, state: StateSeen::Ended, held_back_until: None }, Answer { batch, ..answer });
                    }
                    Proved::NotHeld => {
                        row.life = row.life.step(AddressStep::Fulfil, at, window).map_err(life_refusal)?;
                        row.asked_under = None;
                    }
                    // Nobody can tell: the row rests as it is, and a person asks again (`identity.settle` by hand).
                    Proved::CannotTell => return done(&Self::changed(identity, &row), answer),
                }
            }
            // Nothing is open for this address: the firing ends done and changes nothing.
            _ => return done(&Self::changed(identity, &row), answer),
        }
        let batch = self.put_address(identity, was.place, Some(&was), &row)?;
        done(&Self::changed(identity, &row), Answer { batch, ..answer })
    }

    /// `identity.release`: an address of the vault's own stops sending and is held back from everyone else for
    /// `identity.release.hold`, read when the step is taken. What arrives is still routed to its last holder.
    pub(super) fn release(&self, args: AddressRef) -> Result<Answer, Refusal> {
        let (was, mut row) = self.address_or_refuse(args.identity)?;
        let (at, hold) = (secs(self.cx), self.int(&keys::RELEASE_HOLD));
        let until = hold_until(at, hold).map_err(life_refusal)?;
        let window = HoldWindow { min_secs: hold, max_secs: None };
        // The hold is the first step a delegated account's table refuses: it is checked before anything is asked.
        if !row.life.shape.is_vault_held() {
            return Err(life_refusal(LifeRefusal::NotForDelegated));
        }
        row.life = row.life.step(AddressStep::Release, at, window).and_then(|life| life.step(AddressStep::HoldBack { until }, at, window)).map_err(life_refusal)?;
        row.asked_under = None;
        if let Some(provider) = row.provider.clone() {
            let request = ReleaseRequest { key: self.cx.act, identity: args.identity, platform: row.platform.clone(), address: row.address.clone(), hold_until: Some(Moment(until.saturating_mul(1000))) };
            match self.ask::<Released>(&provider, port::RELEASE, &encode(&request))? {
                Asked::Answered(Released::Failed { reason }) => return Err(refuse(words::PROVIDER_FAILED, format!("the provider did not release the address: {}", one_word(&reason)))),
                Asked::Waits(answer) => return Ok(answer),
                Asked::Answered(Released::Done | Released::Leaving) | Asked::NotAtHand => {}
            }
        }
        let batch = self.put_address(args.identity, was.place, Some(&was), &row)?;
        done(&Self::changed(args.identity, &row), Answer { batch, ..Answer::default() }.ending_in(words::HELD_BACK_NOW))
    }

    /// `identity.rotate`: a new account behind a live address of the vault's own, asked of its provider once.
    pub(super) fn rotate(&self, args: AddressRef) -> Result<Answer, Refusal> {
        let (was, mut row) = self.address_or_refuse(args.identity)?;
        let at = secs(self.cx);
        row.life = row.life.step(AddressStep::Rotate, at, HoldWindow { min_secs: 0, max_secs: None }).map_err(life_refusal)?;
        let provider = row.provider.clone().ok_or_else(|| refuse(words::NOT_OFFERED, "no provider stands behind this address"))?;
        // An operation a provider does not offer is refused with a word, before any request leaves.
        match self.ask::<Described>(&provider, port::DESCRIBE, &[])? {
            Asked::Answered(described) if described.rotates => {}
            Asked::Waits(answer) => return Ok(answer),
            _ => return Err(refuse(words::NOT_OFFERED, "the provider does not rotate an address")),
        }
        let asked = ProvisionRequest { key: self.cx.act, identity: args.identity, platform: row.platform.clone(), address: row.address.clone(), shape: row.life.shape, speaks_for: row.speaks_for };
        row.asked_under = Some(self.cx.act);
        let due = match self.ask::<Provisioned>(&provider, port::PROVISION, &encode(&asked))? {
            Asked::Answered(Provisioned::Failed { reason }) => return Err(refuse(words::PROVIDER_FAILED, format!("the provider did not rotate the address: {}", one_word(&reason)))),
            Asked::Waits(answer) => return Ok(answer),
            Asked::Answered(Provisioned::Held { login }) => {
                (row.login, row.asked_under) = (login.or(row.login), None);
                self.cx.at
            }
            Asked::Answered(Provisioned::Leaving | Provisioned::Unknown) | Asked::NotAtHand => Moment(self.cx.at.0.saturating_add(self.int(&keys::SETTLE_AFTER_MS))),
        };
        let batch = self.put_address(args.identity, was.place, Some(&was), &row)?;
        done(&Self::changed(args.identity, &row), Answer { batch, ..Answer::default() }.arming(verbs::SETTLE, address_key(args.identity), due).ending_in(words::ROTATED))
    }

    /// `identity.signal.note`: one signal of a sort per row it was seen on. An id, a sort and a moment: no word.
    pub(super) fn note_signal(&self, args: SignalArgs) -> Result<Answer, Refusal> {
        let (address, _) = self.address_or_refuse(args.identity)?;
        let key = signal_key(args.identity, args.sort, &args.about);
        if self.view.get(&key).is_some() {
            return done(&SignalNoted { standing: self.standing(args.identity, None) }, Answer::default());
        }
        let draft = Draft::in_form(key, kinds::SIGNAL, address.place, &SignalRow { sort: args.sort, at: self.cx.at }).map_err(|_| unreadable("the signal row"))?;
        done(&SignalNoted { standing: self.standing(args.identity, Some(args.sort)) }, Answer { batch: Batch::new().put(draft), ..Answer::default() })
    }
}

/// The provider's reason, cut to one word of at most 64 bytes: a refusal carries no text of the outside.
fn one_word(reason: &str) -> String {
    reason.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')).take(64).collect()
}
