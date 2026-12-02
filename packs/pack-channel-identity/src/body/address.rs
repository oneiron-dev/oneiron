//! The life of an address: bound and unbound (an account a person has), requested, settled, rotated and released
//! (an address of the vault's own, through the pack that provides it), and the signals seen for it.

use super::{Run, address_id, address_key, done, encode, is_its_own_rows, normal, refuse, secs, signal_key, unreadable};
use crate::address_life::{AddressLife, AddressShape, AddressState, AddressStep, AuthMode, FulfilmentLane, HoldWindow, LifeRefusal, hold_until};
use crate::assignment::{AssignmentRefusal, KeyHolder, check_claim};
use crate::forms::{AddressRef, AddressRow, BindArgs, Changed, Described, MakeTold, ProveRequest, Proved, ProvisionRequest, Provisioned, ReleaseRequest, Released, RequestArgs, SignalArgs, SignalNoted, SignalRow, StateSeen};
use crate::selection::Face;
use crate::{keys, kinds, port, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Writer, WriterClass, read_entity};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use core_pack_api::{Answer, PortAnswer, PortCall};

/// A step that is not on the address's table: a rotate or a hold of a delegated account is not offered
/// (the vault neither mints nor holds back what it does not own); any other is no step from this state.
fn life_refusal(refusal: LifeRefusal) -> Refusal {
    let word = if matches!(refusal, LifeRefusal::NotForDelegated) { words::NOT_OFFERED } else { words::NO_SUCH_STEP };
    refuse(word, format!("the address does not take that step: {}", refusal.word()))
}

/// The core's kind of a person of the vault, human or agent: a row of Memory's that a body reads through its view.
const PERSON: Name = Name::new("people.person");

/// The most bytes of a provider's own reference that a row keeps. A ceiling that keeps a row small, no policy:
/// a provider's reference names its instance and its account.
const REFERENCE_CEILING: usize = 4096;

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
        let ends_in_a_reference = operation == port::PROVISION || operation == port::PROVE;
        match self.core.call_port(&PortCall::new(port::PROVIDER, operation).filled_by(provider.clone()), request, None) {
            PortAnswer::Answered(bytes) if ends_in_a_reference => Ok(Asked::Answered(super::read_answer_with_reference(&bytes)?)),
            PortAnswer::Answered(bytes) => Ok(Asked::Answered(super::decode(&bytes, "the provider's answer")?)),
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

    /// The old rule of the mail provider's adapter, kept ONCE here for every provider: an address of the vault's
    /// own is an agent's. Two proofs, both the Gate's: the act's own proved writer is that agent (an agent asks
    /// for itself; its act is not shown its own row of `people.person`), or the row `people.person` of the one it
    /// would speak for, as this act is shown it, is a person of the kind agent who is in. A human, someone who
    /// left, a person this act is not shown and an id that is nobody's are refused with one word, before anything
    /// is asked of a provider.
    fn check_an_agents(&self, speaks_for: Id) -> Result<(), Refusal> {
        let the_agent_who_asks = matches!(self.core.memory().writer(), Some(Writer { id, class: WriterClass::Agent }) if id == speaks_for);
        let an_agent_who_is_in = || {
            read_entity(self.view, &EntityId(speaks_for)).is_some_and(|(_, person)| {
                let fact = |name: &str| person.fields.get(name).map(String::as_str);
                person.kind == PERSON && fact("kind") == Some("agent") && fact("standing") == Some("in")
            })
        };
        if the_agent_who_asks || an_agent_who_is_in() {
            return Ok(());
        }
        Err(refuse(words::NOT_AN_AGENTS, format!("an address of the vault's own speaks for an agent of the vault; a person binds an account they have ({})", verbs::BIND)))
    }

    /// A provider is asked about a row only when the row holds the address its own key is made from: a row that
    /// arrived holding another address is data, not proof.
    fn check_its_own_rows(identity: Id, row: &AddressRow) -> Result<(), Refusal> {
        if is_its_own_rows(identity, row.platform.as_str(), &row.address) {
            return Ok(());
        }
        Err(refuse(words::NOT_ITS_ROWS, "the row does not hold the address its key is made from: nothing is asked of a provider for it"))
    }

    /// The request to make the address of a row, under `key`: the one `provision` for that key.
    fn provision_request(identity: Id, row: &AddressRow, key: Id) -> Result<ProvisionRequest, Refusal> {
        Self::check_its_own_rows(identity, row)?;
        Ok(ProvisionRequest { key, identity, platform: row.platform.clone(), address: row.address.clone(), shape: row.life.shape, speaks_for: row.speaks_for })
    }

    /// The provider's reference is kept as handed, in place of the one the row held; an empty one changes nothing.
    fn keep_reference(row: &mut AddressRow, reference: Vec<u8>) -> Result<(), Refusal> {
        if reference.len() > REFERENCE_CEILING {
            return Err(refuse(words::PROVIDER_FAILED, format!("the provider's reference is over the ceiling of {REFERENCE_CEILING} bytes")));
        }
        if !reference.is_empty() {
            row.reference = reference;
        }
        Ok(())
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
        // A row that is no longer live would be written over by this act. One that stands outside the call's place
        // is not this act's to write: refused here, before anything is asked of a provider (the put would be
        // refused after the provider had been asked).
        if !live && !row.place.is_inside(&self.cx.place) {
            return Err(refuse(words::ADDRESS_TAKEN, "the address has a row at another place: it is asked for there"));
        }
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
        let row = AddressRow { platform: args.platform, address: key.address().to_owned(), face: Face::OwnerAccount, speaks_for: self.cx.for_whom.id, facet: args.facet, login: Some(args.login), provider: None, life, asked_under: None, start_mode: Some(start_mode), reference: Vec::new(), provider_released: false };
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
        // The address is this person's already, asked for or live: no second `provision`. A make that was
        // journalled under a key and is still open is looked up through `prove` now (the job, armed for this moment).
        if let Some(standing) = standing {
            let open_here = standing.asked_under.is_some() && was.as_ref().is_some_and(|row| row.place.is_inside(&self.cx.place));
            let answer = if open_here { Answer::default().arming(verbs::SETTLE, address_key(identity), self.cx.at) } else { Answer::default() };
            return done(&Self::changed(identity, &standing), answer);
        }
        self.check_an_agents(args.speaks_for)?;
        // What the provider gives, before any request for an address is made of it.
        let described: Described = match self.ask(&args.provider, port::DESCRIBE, &[])? {
            Asked::Answered(described) => described,
            Asked::Waits(answer) => return Ok(answer),
            Asked::NotAtHand => return Err(unreadable("the provider's description")),
        };
        if described.platform != args.platform || !described.shapes.contains(&args.shape) {
            return Err(refuse(words::NOT_OFFERED, "the provider does not give this kind of address"));
        }
        // The make is journalled under this act's id: the row says so until its outcome is known.
        let mut row = AddressRow { platform: args.platform, address: key.address().to_owned(), face: args.face, speaks_for: args.speaks_for, facet: args.facet, login: None, provider: Some(args.provider.clone()), life, asked_under: Some(self.cx.act), start_mode: None, reference: Vec::new(), provider_released: false };
        let asked = Self::provision_request(identity, &row, self.cx.act)?;
        let outcome = match self.ask::<Provisioned>(&args.provider, port::PROVISION, &encode(&asked))? {
            Asked::Answered(outcome) => outcome,
            Asked::Waits(answer) => return Ok(answer),
            // Asked in an earlier run of this act: the outcome is not known here, and `prove` is asked for it.
            Asked::NotAtHand => Provisioned::Unknown { reference: Vec::new() },
        };
        let later = Moment(self.cx.at.0.saturating_add(self.int(&keys::SETTLE_AFTER_MS)));
        let (word, due) = match outcome {
            Provisioned::Failed { reason } => return Err(refuse(words::PROVIDER_FAILED, format!("the provider did not make the address: {}", one_word(&reason)))),
            // The outcome is known: the provider holds the address. It is given to its person at the next firing.
            Provisioned::Held { login, reference } => {
                self.provisioned(&mut row, login, reference)?;
                (words::PROVISIONED, self.cx.at)
            }
            // Not known yet: the row stays requested and the provider's `prove` is asked later, with the
            // reference the provider gave for what it asked for. No second request.
            Provisioned::Unknown { reference } => {
                Self::keep_reference(&mut row, reference)?;
                (words::REQUESTED, later)
            }
            Provisioned::Leaving => (words::REQUESTED, later),
        };
        let batch = self.put_address(identity, self.cx.place, was.as_ref(), &row)?;
        done(&Self::changed(identity, &row), Answer { batch, ..Answer::default() }.arming(verbs::SETTLE, address_key(identity), due).ending_in(word))
    }

    /// The provider holds the address: requested becomes provisioned, and the row names its login's handle.
    fn provisioned(&self, row: &mut AddressRow, login: Option<Id>, reference: Vec<u8>) -> Result<(), Refusal> {
        row.life = row.life.step(AddressStep::Bind(FulfilmentLane::Api), secs(self.cx), HoldWindow { min_secs: 0, max_secs: None }).map_err(life_refusal)?;
        row.login = login;
        row.asked_under = None;
        Self::keep_reference(row, reference)
    }

    /// The make under the row's key made nothing: a requested address that was never made holds nothing and its
    /// row goes; a rotation that never arrived leaves the address as live as it was.
    fn not_made(&self, identity: Id, was: &Row, mut row: AddressRow) -> Result<(Changed, Answer), Refusal> {
        let key = address_key(identity);
        if row.life.state == AddressState::Requested {
            let batch = Batch::new().expect(key.clone(), Expected::Version(was.version())).delete(key);
            return Ok((Changed { identity, state: StateSeen::Ended, held_back_until: None }, Answer { batch, ..Answer::default() }.ending_in(words::NOT_MADE)));
        }
        row.life = row.life.step(AddressStep::Fulfil, secs(self.cx), HoldWindow { min_secs: 0, max_secs: None }).map_err(life_refusal)?;
        row.asked_under = None;
        let batch = self.put_address(identity, was.place, Some(was), &row)?;
        Ok((Self::changed(identity, &row), Answer { batch, ..Answer::default() }))
    }

    /// The entry of `identity.provider.make_told`: the provider's own act tells what became of the make it
    /// journalled under a key. Heard only from the pack that provides the address, in an act of its own: anyone
    /// else is told that no address waits. "Made" is a word and proves nothing: the provider's `prove` is asked.
    pub(super) fn make_told(&self, told: MakeTold) -> Result<Answer, Refusal> {
        let not_there = || refuse(words::NO_SUCH_ADDRESS, "no address waits for a make under that key here");
        let waits = self.addresses().into_iter().find(|(_, row)| row.asked_under == Some(told.key) && row.provider.as_ref().is_some_and(|provider| self.cx.is_own_act_of(provider)));
        let (identity, _) = waits.ok_or_else(not_there)?;
        let (was, row) = self.address(identity).ok_or_else(not_there)?;
        if told.made {
            return Ok(Answer::default().arming(verbs::SETTLE, address_key(identity), self.cx.at));
        }
        Ok(self.not_made(identity, &was, row)?.1)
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
                Self::check_its_own_rows(identity, &row)?;
                let request = ProveRequest { key: asked_under, identity, platform: row.platform.clone(), address: row.address.clone(), reference: row.reference.clone() };
                let proved = match self.ask::<Proved>(&provider, port::PROVE, &encode(&request))? {
                    Asked::Answered(proved) => proved,
                    Asked::Waits(answer) => return Ok(answer),
                    Asked::NotAtHand => Proved::CannotTell,
                };
                match proved {
                    Proved::Held { login, reference } if row.life.state == AddressState::Requested => {
                        self.provisioned(&mut row, login, reference)?;
                        // The next firing gives it to its person. One millisecond after this firing's own moment,
                        // and only because of a fault of the core (need CHID-N3): an arming for the very moment
                        // this firing was due at is not fired again. With the core mended this is `self.cx.at`.
                        answer = answer.arming(verbs::SETTLE, key.clone(), Moment(self.cx.at.0.saturating_add(1))).ending_in(words::PROVISIONED);
                    }
                    Proved::Held { login, reference } => {
                        row.life = row.life.step(AddressStep::Fulfil, at, window).map_err(life_refusal)?;
                        (row.login, row.asked_under) = (login.or(row.login), None);
                        Self::keep_reference(&mut row, reference)?;
                        answer = answer.ending_in(words::ROTATED);
                    }
                    Proved::StillLeaving => return done(&Self::changed(identity, &row), answer.arming(verbs::SETTLE, key, Moment(self.cx.at.0.saturating_add(self.int(&keys::SETTLE_AFTER_MS))))),
                    // Proof that the request never arrived.
                    Proved::NotHeld => {
                        let (changed, answer) = self.not_made(identity, &was, row)?;
                        return done(&changed, answer);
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
        let mut word = words::HELD_BACK_NOW;
        if let Some(provider) = row.provider.clone() {
            Self::check_its_own_rows(args.identity, &row)?;
            let request = ReleaseRequest { key: self.cx.act, identity: args.identity, platform: row.platform.clone(), address: row.address.clone(), hold_until: Some(Moment(until.saturating_mul(1000))), reference: row.reference.clone() };
            match self.ask::<Released>(&provider, port::RELEASE, &encode(&request)) {
                Ok(Asked::Answered(Released::Failed { reason })) => return Err(refuse(words::PROVIDER_FAILED, format!("the provider did not release the address: {}", one_word(&reason)))),
                Ok(Asked::Waits(answer)) => return Ok(answer),
                Ok(Asked::Answered(Released::Done)) => row.provider_released = true,
                Ok(Asked::Answered(Released::Leaving) | Asked::NotAtHand) => {}
                // The provider offers no release (it closes no account): the address is held back here all the
                // same, and neither the row nor the receipt says that the provider gave it back.
                Err(refusal) if refusal.word == words::NOT_OFFERED => word = words::HELD_BACK_HERE,
                Err(refusal) => return Err(refusal),
            }
        }
        let batch = self.put_address(args.identity, was.place, Some(&was), &row)?;
        done(&Self::changed(args.identity, &row), Answer { batch, ..Answer::default() }.ending_in(word))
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
        let asked = Self::provision_request(args.identity, &row, self.cx.act)?;
        row.asked_under = Some(self.cx.act);
        let due = match self.ask::<Provisioned>(&provider, port::PROVISION, &encode(&asked))? {
            Asked::Answered(Provisioned::Failed { reason }) => return Err(refuse(words::PROVIDER_FAILED, format!("the provider did not rotate the address: {}", one_word(&reason)))),
            Asked::Waits(answer) => return Ok(answer),
            Asked::Answered(Provisioned::Held { login, reference }) => {
                (row.login, row.asked_under) = (login.or(row.login), None);
                Self::keep_reference(&mut row, reference)?;
                self.cx.at
            }
            Asked::Answered(Provisioned::Unknown { reference }) => {
                Self::keep_reference(&mut row, reference)?;
                Moment(self.cx.at.0.saturating_add(self.int(&keys::SETTLE_AFTER_MS)))
            }
            Asked::Answered(Provisioned::Leaving) | Asked::NotAtHand => Moment(self.cx.at.0.saturating_add(self.int(&keys::SETTLE_AFTER_MS))),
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
