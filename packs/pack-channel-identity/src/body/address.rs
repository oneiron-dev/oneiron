//! The life of an address: bound and unbound (an account a person has), reserved, made, settled and released
//! (an address of the vault's own, through the pack that provides it), and the signals its provider tells.

use super::{Run, address_id, address_key, decode, derived_local_part, done, encode, is_its_own_rows, make_key, normal, own_address_id, refuse, secs, signal_key, unreadable};
use crate::address_form::AddressKey;
use crate::address_life::{AddressLife, AddressShape, AddressState, AddressStep, AuthMode, FulfilmentLane, HoldWindow, LifeRefusal, hold_until};
use crate::assignment::{AssignmentRefusal, KeyHolder, check_claim, holds_key};
use crate::forms::{AddressRef, AddressRow, BindArgs, Changed, Described, MakeTold, ProveRequest, Proved, ProvisionRequest, Provisioned, ReleaseRequest, Released, RequestArgs, ReserveArgs, SignalArgs, SignalNoted, SignalRow, StateSeen, TextRow};
use crate::selection::Face;
use crate::{heard, keys, kinds, port, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Writer, WriterClass, read_entity};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use core_pack_api::{ActInput, Answer, HeardChanges, InnerCall, PortAnswer, PortCall};

/// A step that is not on the address's table: a hold of an account a person bound is not offered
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
    /// The filler's act was done in an earlier run of this act and its answer is not at hand, or its answer does
    /// not read as the port's form: what became of the call is not known here.
    NotKnown,
}

const NO_WINDOW: HoldWindow = HoldWindow { min_secs: 0, max_secs: None };

impl Run<'_> {
    /// One call of the pack that provides this kind of address. A provider's answer is read in its exact form;
    /// one that does not read tells nothing, and ends no act that a provider already answered.
    fn ask<T: serde::de::DeserializeOwned>(&self, provider: &Name, operation: Name, request: &[u8]) -> Result<Asked<T>, Refusal> {
        match self.core.call_port(&PortCall::new(port::PROVIDER, operation).filled_by(provider.clone()), request, None) {
            PortAnswer::Answered(bytes) => Ok(postcard::from_bytes(&bytes).map_or(Asked::NotKnown, Asked::Answered)),
            PortAnswer::Held(held) => Ok(Asked::Waits(Answer::waiting_on(held))),
            PortAnswer::DoneNotAtHand(_) => Ok(Asked::NotKnown),
            other => Err(other.answered().err().unwrap_or_else(|| unreadable("the port's answer"))),
        }
    }

    /// One verb of this pack as an act of its own inside this one: its batch is committed before this body goes on.
    fn inner<T: serde::Serialize>(&self, verb: &Name, args: &T) -> Result<Asked<Changed>, Refusal> {
        match self.core.call_verb(verb, &ActInput { args: encode(args), ..ActInput::default() }.encode()) {
            InnerCall::Done(bytes) => Ok(Asked::Answered(decode(&bytes, "the inner act's answer")?)),
            InnerCall::Held(held) => Ok(Asked::Waits(Answer::waiting_on(held))),
            InnerCall::DoneNotAtHand(_) => Ok(Asked::NotKnown),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    /// The batch that writes an address's row through Memory's own put, a new one where none stood, else over
    /// the version read: a key an erase shut answers `memory.row_erased` here, before any provider is asked.
    /// While the row that stood still holds its address, who it speaks for, its text, its shape and its
    /// provider do not change (the old rule of the stored assignment: custody and binding are immutable).
    fn put_address(&self, identity: Id, place: Place, was: Option<&Row>, row: &AddressRow) -> Result<Batch, Refusal> {
        if let Some(old) = was.and_then(|was| was.read_in_form::<AddressRow>().ok()).filter(|old| holds_key(&old.life, secs(self.cx)) && !old.no_make) {
            let same = (&old.platform, &old.address, old.speaks_for, old.life.shape, &old.provider) == (&row.platform, &row.address, row.speaks_for, row.life.shape, &row.provider);
            if !same {
                return Err(refuse(words::ADDRESS_TAKEN, "the holder, the shape and the provider of an address do not change while it is held"));
            }
        }
        let key = address_key(identity);
        let draft = Draft::in_form(key.clone(), kinds::ADDRESS, place, row).map_err(|_| unreadable("the address row"))?;
        let put = self.core.memory().put_table_row(self.view, self.kind(&kinds::ADDRESS), &self.writer(), draft, &[])?;
        Ok(Batch::new().expect(key, was.map_or(Expected::Absent, |row| Expected::Version(row.version()))).and(put))
    }

    /// The key of the row by an address's TEXT: the fingerprint of the platform and the text.
    fn text_key(row: &AddressRow) -> RowKey {
        RowKey::by_id(kinds::ADDRESS_TEXT, address_id(row.platform.as_str(), &row.address))
    }

    fn text_draft(&self, identity: Id, row: &AddressRow) -> Result<Draft, Refusal> {
        Draft::in_form(Self::text_key(row), kinds::ADDRESS_TEXT, self.cx.place, &TextRow { identity }).map_err(|_| unreadable("the row by the address's text"))
    }

    /// THE ERASE FENCE, before any provider is asked: the text of an address that was made and then erased is
    /// reserved or bound by nobody again, under whatever key the request comes (the old fence at admission: an
    /// erased address of the vault's own still holds its address). The row by the text went with the erased
    /// address and its key is shut: Memory refuses a put there (`memory.row_erased` or `memory.not_shown`), and
    /// this asks Memory for that put and throws the batch away. A row that stands shuts nothing.
    fn check_text_not_erased(&self, identity: Id, row: &AddressRow) -> Result<(), Refusal> {
        if self.view.get(&Self::text_key(row)).is_some() {
            return Ok(());
        }
        self.core.memory().put_table_row(self.view, self.kind(&kinds::ADDRESS_TEXT), &self.writer(), self.text_draft(identity, row)?, &[]).map(|_| ())
    }

    /// The row by the address's TEXT, put with the address's row once the address is really HELD (provisioned, or
    /// bound) and written from it: one row per platform and address, under the text's fingerprint. An erase of the
    /// address takes it and shuts its key. A reservation that is never made writes none, so an erase of a dead
    /// reservation shuts nothing; a row that names this address already is left as it is.
    fn with_text_row(&self, identity: Id, row: &AddressRow, batch: Batch) -> Result<Batch, Refusal> {
        let key = Self::text_key(row);
        let stands = self.view.get(&key);
        if stands.as_ref().and_then(|stands| stands.read_in_form::<TextRow>().ok()).is_some_and(|names| names.identity == identity) {
            return Ok(batch);
        }
        let batch = batch.expect(key, stands.map_or(Expected::Absent, |row| Expected::Version(row.version())));
        let put = self.core.memory().put_table_row_in_batch(self.view, self.kind(&kinds::ADDRESS_TEXT), &self.writer(), self.text_draft(identity, row)?, &[address_key(identity)], &batch)?;
        Ok(batch.and(put))
    }

    /// What the provider says it gives, read before a row is reserved for it and again before its `provision` is
    /// asked: the platform and the shape must be among them, and it must name no price.
    // NEED[G73]: a price a provider names cannot be bound to a hold of the payer's: a priced make is not asked.
    fn check_offered(&self, provider: &Name, platform: &Name, shape: AddressShape) -> Result<Option<Answer>, Refusal> {
        let described: Described = match self.ask(provider, port::DESCRIBE, &[])? {
            Asked::Answered(described) => described,
            Asked::Waits(answer) => return Ok(Some(answer)),
            Asked::NotKnown => return Err(unreadable("the provider's description")),
        };
        if &described.platform != platform || !described.shapes.contains(&shape) {
            return Err(refuse(words::NOT_OFFERED, "the provider does not give this kind of address"));
        }
        if described.price_minor.is_some() || described.currency.is_some() {
            return Err(refuse(words::PRICED_MAKE, "the provider names a price for this address, whole or in part, and the Gate cannot bind a provider's quote to the payer's hold yet (need G73): nothing is asked of it"));
        }
        Ok(None)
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
        if is_its_own_rows(identity, row) {
            return Ok(());
        }
        Err(refuse(words::NOT_ITS_ROWS, "the row does not hold the address its key is made from: nothing is asked of a provider for it"))
    }

    /// The provider's reference as a row keeps it: as handed, or none when it is over the ceiling.
    fn keep_reference(row: &mut AddressRow, reference: Vec<u8>) {
        if !reference.is_empty() && reference.len() <= REFERENCE_CEILING {
            row.reference = reference;
        }
    }

    fn changed(identity: Id, row: &AddressRow) -> Changed {
        let held_back_until = match row.life.state {
            AddressState::HeldBack { until } => Some(Moment(until.saturating_mul(1000))),
            _ => None,
        };
        Changed { identity, state: row.state_seen(), held_back_until }
    }

    /// May the person `claimant` hold the address `text` now, with a life of `life`, from `provider`? Every row
    /// that names the text is read, whatever its place and its key: an address has one holder in the vault.
    /// - A row of the text outside the act's place: one answer, `identity.address_taken`, whatever stands there
    ///   and whoever holds it, before anything else is looked at.
    /// - A released address of the vault's own inside its hold answers `identity.held_back` to everyone else,
    ///   and the key that would let it through is `identity.release.hold`; a live address of another is taken.
    /// - The claimant's own row that still holds the address is answered (the caller goes on from it) only for
    ///   the same shape from the same provider: a hold stands across every change of binding, and a held-back
    ///   address of the vault's own is not bound as an account and unbound to drop its hold.
    fn claim(&self, text: &AddressKey, claimant: Id, life: &AddressLife, provider: Option<&Name>) -> Result<Option<(Id, Row, AddressRow)>, Refusal> {
        let rows: Vec<_> = self.every_address().into_iter().filter(|(_, _, row)| row.platform.as_str() == text.platform() && row.address == text.address() && !row.no_make).collect();
        let taken = || refuse(words::ADDRESS_TAKEN, "the address is not to be had here");
        let held_back = || refuse(words::HELD_BACK, format!("the address was released and is held back until its hold ends ({} says for how long)", keys::RELEASE_HOLD));
        if rows.iter().any(|(_, row, _)| !row.place.is_inside(&self.cx.place)) {
            return Err(taken());
        }
        let at = secs(self.cx);
        let holders: Vec<KeyHolder<Id>> = rows.iter().map(|(_, _, row)| KeyHolder { id: row.speaks_for, life: row.life, erased: false }).collect();
        check_claim(&claimant, life, &holders, false, at).map_err(|refusal| if refusal == AssignmentRefusal::HeldBack { held_back() } else { taken() })?;
        let Some((identity, was, row)) = rows.into_iter().find(|(_, _, row)| row.speaks_for == claimant && holds_key(&row.life, at)) else { return Ok(None) };
        if row.life.shape != life.shape || row.provider.as_ref() != provider {
            let live = matches!(row.life.state, AddressState::Requested | AddressState::Pending(_) | AddressState::Active | AddressState::Rotating);
            return Err(if live { taken() } else { held_back() });
        }
        Ok(Some((identity, was, row)))
    }

    /// `identity.bind`: an account the person the act is for already has, under a login the keystore keeps.
    // NEED[G18]: the body records the login's handle; it cannot put a login into custody or prove it stands there.
    pub(super) fn bind(&self, args: BindArgs) -> Result<Answer, Refusal> {
        let text = normal(&args.platform, &args.address)?;
        let identity = address_id(text.platform(), text.address());
        let at = secs(self.cx);
        let born = AddressLife::requested(AddressShape::Delegated, at);
        born.check_birth(AuthMode::OAuth).map_err(life_refusal)?;
        let own = self.claim(&text, self.cx.for_whom.id, &born, None)?;
        // A second binding of the person's own live account keeps its giving (its passports stand) and names the
        // login anew; any other binding is a new giving of the address, under this act's id.
        let assignment = own.as_ref().and_then(|(_, _, row)| row.assignment).unwrap_or(self.cx.act);
        let was = self.view.get(&address_key(identity));
        let life = born.step(AddressStep::Bind(FulfilmentLane::Manual), at, NO_WINDOW).and_then(|life| life.step(AddressStep::Fulfil, at, NO_WINDOW)).map_err(life_refusal)?;
        // The mode its sends start at is the Setting's value at the binding.
        let start_mode = self.cx.settings.get(&keys::DELEGATED_START_MODE).and_then(Value::as_name).cloned().unwrap_or(crate::declaration::START_MODE_ALWAYS_ASK);
        let row = AddressRow { platform: args.platform, address: text.address().to_owned(), face: Face::OwnerAccount, speaks_for: self.cx.for_whom.id, facet: args.facet, login: Some(args.login), provider: None, life, asked_under: None, start_mode: Some(start_mode), reference: Vec::new(), provider_released: false, asked: false, make_opened: false, reads: 0, no_make: false, assignment: Some(assignment), born_under: None };
        self.check_text_not_erased(identity, &row)?;
        let batch = self.with_text_row(identity, &row, self.put_address(identity, self.cx.place, was.as_ref(), &row)?)?;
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
        row.life = row.life.step(AddressStep::Release, at, NO_WINDOW).and_then(|life| life.step(AddressStep::End, at, NO_WINDOW)).map_err(life_refusal)?;
        row.login = None;
        let batch = self.put_address(args.identity, was.place, Some(&was), &row)?;
        done(&Self::changed(args.identity, &row), Answer { batch, ..Answer::default() }.ending_in(words::UNBOUND))
    }

    /// `identity.request`: an address of the vault's own. Three acts of this pack inside this one, each committed
    /// before the next: the row is reserved ([`Self::reserve`]), the row says that its make is asked
    /// ([`Self::open_make`]), then its one make is asked from the committed row ([`Self::make`]). This act
    /// writes nothing itself.
    pub(super) fn request(&self, args: RequestArgs) -> Result<Answer, Refusal> {
        let reserved = match self.inner(&verbs::RESERVE, &ReserveArgs { request: args.clone(), key: self.cx.act })? {
            Asked::Answered(reserved) => reserved,
            Asked::Waits(answer) => return Ok(answer),
            // Reserved in an earlier run of this act and its answer is not at hand: the row is the one whose make
            // key is this act's (a fresh row, or the last holder's old row taken again), else the person's open
            // reservation that was answered, else the row under this act's own key.
            Asked::NotKnown => {
                let under_this_act = |(identity, row): &(Id, AddressRow)| row.asked_under == Some(make_key(*identity, self.cx.act));
                match self.addresses().into_iter().find(under_this_act).or_else(|| self.open_reservation(&args)) {
                    Some((identity, row)) => Self::changed(identity, &row),
                    None => Changed { identity: own_address_id(args.speaks_for, self.cx.act), state: StateSeen::Requested, held_back_until: None },
                }
            }
        };
        // Live, provisioned or over: the address is its person's already and nothing is asked of a provider.
        if !matches!(reserved.state, StateSeen::Requested | StateSeen::Unresolved) {
            return done(&reserved, Answer::default());
        }
        let address = AddressRef { identity: reserved.identity };
        if let Asked::Waits(answer) = self.inner(&verbs::OPEN_MAKE, &address)? {
            return Ok(answer);
        }
        match self.inner(&verbs::MAKE, &address)? {
            Asked::Answered(made) => done(&made, Answer::default()),
            Asked::Waits(answer) => Ok(answer),
            Asked::NotKnown => done(&reserved, Answer::default()),
        }
    }

    /// The open reservation of the person a request speaks for, when the request names a DOMAIN alone: a row
    /// inside the call's place for the same platform, shape and provider, at that domain, whose make is not
    /// settled (requested, with or without an answer of its provider). A request that names a whole address
    /// names its row by its text and finds none here.
    fn open_reservation(&self, args: &RequestArgs) -> Option<(Id, AddressRow)> {
        if args.address.contains('@') {
            return None;
        }
        let asked = AddressKey::of(args.platform.as_str(), &format!("a@{}", args.address));
        let domain = asked.address().rsplit_once('@')?.1;
        self.addresses().into_iter().find(|(_, row)| {
            let open = row.life.state == AddressState::Requested && !row.no_make;
            let same = (row.speaks_for, &row.platform, row.life.shape, row.provider.as_ref()) == (args.speaks_for, &args.platform, args.shape, Some(&args.provider));
            open && same && row.address.rsplit_once('@').is_some_and(|(_, at)| at == domain)
        })
    }

    /// `identity.reserve`: the row `requested` of an address of the vault's own, with the key its one make is
    /// asked under. No `provision` is asked here: this act's commit is what a make is asked from.
    pub(super) fn reserve(&self, ReserveArgs { request: args, key }: ReserveArgs) -> Result<Answer, Refusal> {
        if !args.shape.is_vault_held() {
            return Err(refuse(words::NOT_OFFERED, format!("an account a person already has is bound ({}), not requested", verbs::BIND)));
        }
        // The usual request names the domain alone, and its local part is derived from a NEW id each time. The
        // same person's reservation at that domain from that provider whose make is still open (asked for, or
        // unresolved) is answered instead: no second address is reserved, and no second one made, beside it.
        if let Some((identity, row)) = self.open_reservation(&args) {
            return done(&Self::changed(identity, &row), Answer::default());
        }
        let fresh = own_address_id(args.speaks_for, key);
        // The whole address, or a domain alone: then the local part is the one derived from the address's id.
        let address = if args.address.contains('@') { args.address.clone() } else { format!("{}@{}", derived_local_part(fresh), args.address) };
        let text = normal(&args.platform, &address)?;
        let life = AddressLife::requested(args.shape, secs(self.cx));
        let own = self.claim(&text, args.speaks_for, &life, Some(&args.provider))?;
        let live = |row: &AddressRow| matches!(row.life.state, AddressState::Requested | AddressState::Pending(_) | AddressState::Active | AddressState::Rotating);
        // The address is this person's already, asked for or live: nothing is written.
        if let Some((identity, _, row)) = own.as_ref().filter(|(_, _, row)| live(row)) {
            return done(&Self::changed(*identity, row), Answer::default());
        }
        self.check_an_agents(args.speaks_for)?;
        // What the provider gives and what it costs, before a row is reserved for it.
        if let Some(waits) = self.check_offered(&args.provider, &args.platform, args.shape)? {
            return Ok(waits);
        }
        let (identity, was, row) = match own {
            // The last holder takes the SAME giving of the address again inside its hold: the same row, a new make.
            Some((identity, was, row)) => (identity, Some(was), AddressRow { life, login: None, asked_under: Some(make_key(identity, key)), reference: Vec::new(), provider_released: false, asked: false, make_opened: false, reads: 0, ..row }),
            None => {
                let row = AddressRow { platform: args.platform, address: text.address().to_owned(), face: args.face, speaks_for: args.speaks_for, facet: args.facet, login: None, provider: Some(args.provider), life, asked_under: Some(make_key(fresh, key)), start_mode: None, reference: Vec::new(), provider_released: false, asked: false, make_opened: false, reads: 0, no_make: false, assignment: Some(fresh), born_under: Some(key) };
                (fresh, None, row)
            }
        };
        self.check_text_not_erased(identity, &row)?;
        let batch = self.put_address(identity, self.cx.place, was.as_ref(), &row)?;
        done(&Self::changed(identity, &row), Answer { batch, ..Answer::default() }.ending_in(words::REQUESTED))
    }

    /// `identity.make`: the one `provision` of a reserved address, asked from its committed row under the row's
    /// own make key. A make that was asked before is never asked again: its outcome is read (`prove`).
    /// Whatever the provider answers, the row says that the make was asked: a "made nothing" ends the row for
    /// good, and an answer that does not read leaves the outcome to be looked up.
    pub(super) fn make(&self, args: AddressRef) -> Result<Answer, Refusal> {
        let (was, mut row) = self.address_or_refuse(args.identity)?;
        let key = address_key(args.identity);
        let (AddressState::Requested, false, Some(asked_under), Some(provider)) = (row.life.state, row.no_make, row.asked_under, row.provider.clone()) else {
            return done(&Self::changed(args.identity, &row), Answer::default());
        };
        if row.asked {
            return done(&Self::changed(args.identity, &row), Answer::default().arming(verbs::SETTLE, key, self.cx.at));
        }
        if !row.make_opened {
            return Err(refuse(words::NO_SUCH_STEP, format!("the make of a reservation is opened ({}) before a provider is asked; {} does both", verbs::OPEN_MAKE, verbs::REQUEST)));
        }
        Self::check_its_own_rows(args.identity, &row)?;
        self.check_text_not_erased(args.identity, &row)?;
        // A provider that names a price since the row was reserved is asked to make nothing either.
        if let Some(waits) = self.check_offered(&provider, &row.platform, row.life.shape)? {
            return Ok(waits);
        }
        let request = ProvisionRequest { key: asked_under, identity: args.identity, platform: row.platform.clone(), address: row.address.clone(), shape: row.life.shape, speaks_for: row.speaks_for };
        let outcome = match self.ask::<Provisioned>(&provider, port::PROVISION, &encode(&request))? {
            Asked::Answered(outcome) => outcome,
            Asked::Waits(answer) => return Ok(answer),
            Asked::NotKnown => Provisioned::Unknown { reference: Vec::new() },
        };
        row.asked = true;
        let later = Moment(self.cx.at.0.saturating_add(self.int(&keys::SETTLE_AFTER_MS)));
        let mut answer = Answer::default();
        match outcome {
            // The provider says it made nothing: the row says "not made" for good.
            Provisioned::Failed { .. } => {
                (row.no_make, row.asked_under) = (true, None);
                answer = answer.ending_in(words::NOT_MADE);
            }
            // The provider holds the address. It is given to its person at the next firing.
            Provisioned::Held { login, reference } if reference.len() <= REFERENCE_CEILING => {
                self.provisioned(&mut row, login, reference)?;
                answer = answer.arming(verbs::SETTLE, key, self.cx.at).ending_in(words::PROVISIONED);
            }
            // Not known yet: the row stays requested and the provider's `prove` is asked later, with the
            // reference the provider gave for what it asked for. No second request.
            Provisioned::Unknown { reference } | Provisioned::Held { reference, .. } => {
                Self::keep_reference(&mut row, reference);
                answer = answer.arming(verbs::SETTLE, key, later).ending_in(words::REQUESTED);
            }
            Provisioned::Leaving => answer = answer.arming(verbs::SETTLE, key, later).ending_in(words::REQUESTED),
        }
        let batch = self.put_address(args.identity, was.place, Some(&was), &row)?;
        let batch = if matches!(row.life.state, AddressState::Pending(_)) { self.with_text_row(args.identity, &row, batch)? } else { batch };
        done(&Self::changed(args.identity, &row), Answer { batch, ..answer })
    }

    /// `identity.make.open`: the row says that its make is asked. This act's commit stands BEFORE `identity.make`
    /// asks the provider's `provision`, so no provision is ever out for a row that says "never asked": a withdraw
    /// that arrives while the provision is on its way meets an opened row and frees nothing. What the provider
    /// gives is read first: a make that would be refused for its price or its kind is not opened.
    pub(super) fn open_make(&self, args: AddressRef) -> Result<Answer, Refusal> {
        let (was, mut row) = self.address_or_refuse(args.identity)?;
        let (AddressState::Requested, false, false, false, Some(_), Some(provider)) = (row.life.state, row.no_make, row.asked, row.make_opened, row.asked_under, row.provider.clone()) else {
            return done(&Self::changed(args.identity, &row), Answer::default());
        };
        Self::check_its_own_rows(args.identity, &row)?;
        self.check_text_not_erased(args.identity, &row)?;
        if let Some(waits) = self.check_offered(&provider, &row.platform, row.life.shape)? {
            return Ok(waits);
        }
        row.make_opened = true;
        let batch = self.put_address(args.identity, was.place, Some(&was), &row)?;
        done(&Self::changed(args.identity, &row), Answer { batch, ..Answer::default() })
    }

    /// The provider's `prove` for the make that is open under the row's key.
    fn ask_prove(&self, identity: Id, row: &AddressRow, asked_under: Id, provider: &Name) -> Result<Asked<Proved>, Refusal> {
        Self::check_its_own_rows(identity, row)?;
        let request = ProveRequest { key: asked_under, identity, platform: row.platform.clone(), address: row.address.clone(), reference: row.reference.clone() };
        self.ask::<Proved>(provider, port::PROVE, &encode(&request))
    }

    /// `identity.withdraw`: a reservation is given up. One whose make was never opened says "not made" for good
    /// and holds nothing: the text is free for a fresh request. One whose make was opened or asked is NOT freed
    /// on what this machine believes: the provider's `prove` is asked. "Not held" (the make never left): the row
    /// says "not made" and the text is free. "Held": the account is there, the row is provisioned and then bound,
    /// and it is given back as an account is (`identity.release`). No proof: refused, and the row stands.
    pub(super) fn withdraw(&self, args: AddressRef) -> Result<Answer, Refusal> {
        let (was, mut row) = self.address_or_refuse(args.identity)?;
        if row.no_make {
            return done(&Self::changed(args.identity, &row), Answer::default());
        }
        if row.life.state != AddressState::Requested || !row.life.shape.is_vault_held() {
            return Err(life_refusal(LifeRefusal::NotOnTable));
        }
        if !(row.asked || row.make_opened) {
            let (changed, answer) = self.not_made(args.identity, &was, row)?;
            return done(&changed, answer);
        }
        let unresolved = || refuse(words::MAKE_UNRESOLVED, "the make of this address was asked of its provider and the provider gives no proof of what became of it: it is settled or told, not withdrawn");
        let (asked_under, provider) = row.asked_under.zip(row.provider.clone()).ok_or_else(unresolved)?;
        match self.ask_prove(args.identity, &row, asked_under, &provider)? {
            Asked::Waits(answer) => Ok(answer),
            Asked::Answered(Proved::NotHeld) => {
                let (changed, answer) = self.not_made(args.identity, &was, row)?;
                done(&changed, answer)
            }
            Asked::Answered(Proved::Held { login, reference }) if reference.len() <= REFERENCE_CEILING => {
                self.provisioned(&mut row, login, reference)?;
                let batch = self.with_text_row(args.identity, &row, self.put_address(args.identity, was.place, Some(&was), &row)?)?;
                done(&Self::changed(args.identity, &row), Answer { batch, ..Answer::default() }.arming(verbs::SETTLE, address_key(args.identity), self.cx.at).ending_in(words::PROVISIONED))
            }
            Asked::Answered(_) | Asked::NotKnown => Err(unresolved()),
        }
    }

    /// The provider holds the address: requested becomes provisioned, and the row names its login's handle.
    fn provisioned(&self, row: &mut AddressRow, login: Option<Id>, reference: Vec<u8>) -> Result<(), Refusal> {
        row.life = row.life.step(AddressStep::Bind(FulfilmentLane::Api), secs(self.cx), NO_WINDOW).map_err(life_refusal)?;
        (row.login, row.asked_under, row.reads, row.make_opened) = (login, None, 0, false);
        Self::keep_reference(row, reference);
        Ok(())
    }

    /// The make under the row's key made nothing: the row says so for good and holds nothing. It is not deleted
    /// (a delete does not travel: another machine would bring the open row back); a fresh request is a new row
    /// under a new key, and no step opens this one again.
    fn not_made(&self, identity: Id, was: &Row, mut row: AddressRow) -> Result<(Changed, Answer), Refusal> {
        (row.no_make, row.asked_under) = (true, None);
        let batch = self.put_address(identity, was.place, Some(was), &row)?;
        Ok((Self::changed(identity, &row), Answer { batch, ..Answer::default() }.ending_in(words::NOT_MADE)))
    }

    /// The entry of `identity.provider.make_told`: the provider's own act tells what became of the make it
    /// journalled under a key. Heard only from the pack that provides the address, in an act of its own: anyone
    /// else is told that no address waits. "Made" is a word and proves nothing: the provider's `prove` is asked.
    pub(super) fn make_told(&self, told: MakeTold) -> Result<Answer, Refusal> {
        let not_there = || refuse(words::NO_SUCH_ADDRESS, "no address waits for a make under that key here");
        let waits = self.addresses().into_iter().find(|(_, row)| (row.asked || row.make_opened) && row.asked_under == Some(told.key) && row.provider.as_ref().is_some_and(|provider| self.cx.is_own_act_of(provider)));
        let (identity, _) = waits.ok_or_else(not_there)?;
        let (was, row) = self.address(identity).ok_or_else(not_there)?;
        if told.made {
            return Ok(Answer::default().arming(verbs::SETTLE, address_key(identity), self.cx.at));
        }
        Ok(self.not_made(identity, &was, row)?.1)
    }

    /// `identity.settle`, the job armed for one address: a provisioned address becomes bound; a requested one
    /// whose make was asked is asked of the provider's `prove`. It never asks a `provision`.
    pub(super) fn settle(&self, key: RowKey) -> Result<Answer, Refusal> {
        let identity = Id::from_stored(&key.key).filter(|_| key.table == kinds::ADDRESS).ok_or_else(|| unreadable("the address's key"))?;
        let (was, mut row) = self.address_or_refuse(identity)?;
        let mut answer = Answer::default();
        let again = Moment(self.cx.at.0.saturating_add(self.int(&keys::SETTLE_AFTER_MS)));
        match (row.life.state, row.asked_under, row.provider.clone()) {
            (AddressState::Pending(_), _, _) => {
                row.life = row.life.step(AddressStep::Fulfil, secs(self.cx), NO_WINDOW).map_err(life_refusal)?;
                answer = answer.ending_in(words::BOUND);
            }
            (AddressState::Requested, Some(asked_under), Some(provider)) if (row.asked || row.make_opened) && !row.no_make => {
                let proved = match self.ask_prove(identity, &row, asked_under, &provider)? {
                    Asked::Answered(proved) => proved,
                    Asked::Waits(answer) => return Ok(answer),
                    Asked::NotKnown => Proved::CannotTell,
                };
                match proved {
                    Proved::Held { login, reference } if reference.len() <= REFERENCE_CEILING => {
                        self.provisioned(&mut row, login, reference)?;
                        // The next firing gives it to its person. One millisecond after this firing's own moment,
                        // and only because of a fault of the core (need CHID-N3): an arming for the very moment
                        // this firing was due at is not fired again. With the core mended this is `self.cx.at`.
                        answer = answer.arming(verbs::SETTLE, key.clone(), Moment(self.cx.at.0.saturating_add(1))).ending_in(words::PROVISIONED);
                    }
                    Proved::StillLeaving => return done(&Self::changed(identity, &row), answer.arming(verbs::SETTLE, key, again)),
                    // Proof that the request never arrived.
                    Proved::NotHeld => {
                        let (changed, answer) = self.not_made(identity, &was, row)?;
                        return done(&changed, answer);
                    }
                    // Nobody can tell: the address is shown as unresolved, and the READ is armed again while the
                    // count of such answers is under `identity.settle.reads`. No `provision` is asked from here;
                    // past the bound a person's `identity.request` for the address asks the read once more.
                    Proved::CannotTell | Proved::Held { .. } => {
                        row.reads = row.reads.saturating_add(1);
                        if u64::from(row.reads) < self.int(&keys::SETTLE_READS) {
                            answer = answer.arming(verbs::SETTLE, key.clone(), again);
                        }
                        answer = answer.ending_in(words::UNRESOLVED);
                    }
                }
            }
            // Nothing is open for this address: the firing ends done and changes nothing.
            _ => return done(&Self::changed(identity, &row), answer),
        }
        let batch = self.put_address(identity, was.place, Some(&was), &row)?;
        let batch = if matches!(row.life.state, AddressState::Pending(_)) { self.with_text_row(identity, &row, batch)? } else { batch };
        done(&Self::changed(identity, &row), Answer { batch, ..answer })
    }

    /// Seconds of `identity.release.hold` in force. A value under zero is no hold anyone set: it is refused,
    /// never read as "no hold".
    fn hold_secs(&self) -> Result<u64, Refusal> {
        let default = self.decl.keys.iter().find(|decl| decl.name == keys::RELEASE_HOLD).and_then(|decl| decl.default.as_int());
        let value = self.cx.settings.get(&keys::RELEASE_HOLD).and_then(Value::as_int).or(default).unwrap_or(crate::declaration::RELEASE_HOLD_SECS);
        u64::try_from(value).map_err(|_| refuse(words::UNREADABLE, format!("{} is under zero: an address is released under a hold of zero seconds or more", keys::RELEASE_HOLD)))
    }

    /// `identity.release`: an address of the vault's own stops sending and is held back from everyone else for
    /// `identity.release.hold`, read when the step is taken. What arrives is still routed to its last holder.
    /// Refused while a make of the address is open: an open make is settled first, so no late make finds a row
    /// with nothing to settle.
    pub(super) fn release(&self, args: AddressRef) -> Result<Answer, Refusal> {
        let (was, mut row) = self.address_or_refuse(args.identity)?;
        let (at, hold) = (secs(self.cx), self.hold_secs()?);
        let until = hold_until(at, hold).map_err(life_refusal)?;
        let window = HoldWindow { min_secs: hold, max_secs: None };
        // The hold is the first step a delegated account's table refuses: it is checked before anything is asked.
        if !row.life.shape.is_vault_held() {
            return Err(life_refusal(LifeRefusal::NotForDelegated));
        }
        if row.asked_under.is_some() && !row.no_make {
            return Err(refuse(words::MAKE_UNRESOLVED, "a make of this address is open: it is settled, or told as not made, before the address is released"));
        }
        row.life = row.life.step(AddressStep::Release, at, window).and_then(|life| life.step(AddressStep::HoldBack { until }, at, window)).map_err(life_refusal)?;
        let mut word = words::HELD_BACK_NOW;
        if let Some(provider) = row.provider.clone() {
            Self::check_its_own_rows(args.identity, &row)?;
            let request = ReleaseRequest { key: self.cx.act, identity: args.identity, platform: row.platform.clone(), address: row.address.clone(), hold_until: Some(Moment(until.saturating_mul(1000))), reference: row.reference.clone() };
            match self.ask::<Released>(&provider, port::RELEASE, &encode(&request)) {
                Ok(Asked::Answered(Released::Failed { reason })) => return Err(refuse(words::PROVIDER_FAILED, format!("the provider did not release the address: {}", one_word(&reason)))),
                Ok(Asked::Waits(answer)) => return Ok(answer),
                Ok(Asked::Answered(Released::Done)) => row.provider_released = true,
                Ok(Asked::Answered(Released::Leaving) | Asked::NotKnown) => {}
                // The provider offers no release (it closes no account): the address is held back here all the
                // same, and neither the row nor the receipt says that the provider gave it back.
                Err(refusal) if refusal.word == words::NOT_OFFERED => word = words::HELD_BACK_HERE,
                Err(refusal) => return Err(refusal),
            }
        }
        let batch = self.put_address(args.identity, was.place, Some(&was), &row)?;
        done(&Self::changed(args.identity, &row), Answer { batch, ..Answer::default() }.ending_in(word))
    }

    /// The entry of `identity.provider.signal_told`: one signal of a sort per row it was seen on, told by the
    /// own act of the pack that provides the address. A signal is evidence or it is nothing: no person's call
    /// reaches this entry, and a telling by any other pack is told that no such address stands.
    // NEED[G2]: the signals of an account a person bound (no provider) wait for the entry that hears its platform.
    pub(super) fn note_signal(&self, args: SignalArgs) -> Result<Answer, Refusal> {
        let (address, row) = self.address_or_refuse(args.identity)?;
        if !row.provider.as_ref().is_some_and(|provider| self.cx.is_own_act_of(provider)) {
            return Err(refuse(words::NO_SUCH_ADDRESS, "no address stands under that id here"));
        }
        let key = signal_key(args.identity, args.sort, &args.about);
        if self.view.get(&key).is_some() {
            return done(&SignalNoted { standing: self.standing(args.identity, None) }, Answer::default());
        }
        let draft = Draft::in_form(key, kinds::SIGNAL, address.place, &SignalRow { sort: args.sort, at: self.cx.at }).map_err(|_| unreadable("the signal row"))?;
        done(&SignalNoted { standing: self.standing(args.identity, Some(args.sort)) }, Answer { batch: Batch::new().put(draft), ..Answer::default() })
    }

    /// The entry that hears (`identity.heard`): for each delivery of `channels` it is told of, one signal of the
    /// sort the delivery's state proves, for the address that spoke, at that address's place. The evidence is the
    /// row itself, read through this act's own view: a row that is gone, does not read, proves nothing yet or
    /// names no address of this vault writes nothing. One signal of a sort per delivery row: told again, the same row.
    pub(super) fn heard(&self, input: &[u8]) -> Result<Answer, Refusal> {
        let mut batch = Batch::new();
        for change in HeardChanges::read(input)?.changes.iter().filter(|change| change.kind == heard::DELIVERY) {
            let Some(delivery) = self.view.get(&change.key).and_then(|row| row.read_in_form::<heard::Delivery>().ok()) else { continue };
            // The entry runs at the vault's level as the pack's own act: the address is read wherever it stands.
            let address = self.view.get(&address_key(delivery.identity)).filter(|row| row.read_in_form::<AddressRow>().is_ok());
            let (Some(sort), Some(address)) = (heard::signal_of(&delivery), address) else {
                continue;
            };
            let key = signal_key(delivery.identity, sort, &change.key);
            if self.view.get(&key).is_none() {
                batch = batch.put(Draft::in_form(key, kinds::SIGNAL, address.place, &SignalRow { sort, at: self.cx.at }).map_err(|_| unreadable("the signal row"))?);
            }
        }
        Ok(Answer { batch, ..Answer::default() })
    }
}

/// The provider's reason, cut to one word of at most 64 bytes: a refusal carries no text of the outside.
fn one_word(reason: &str) -> String {
    reason.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')).take(64).collect()
}
