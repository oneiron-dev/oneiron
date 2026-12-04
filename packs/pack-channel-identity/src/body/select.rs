//! Which address speaks on a thread, the thread's passport, and the reads.

use super::{Run, address_id, done, normal, passport_key, refuse, secs};
use crate::address_form::AddressKey;
use crate::address_life::Inbound;
use crate::assignment::{KeyHolder, route_inbound};
use crate::forms::{AddressRow, AddressSeen, PassportRow, PassportSeen, PinArgs, PinState, Pinned, ReadAnswer, ReadArgs, SelectArgs, Selected, SignalSeen, StateSeen};
use crate::rule_rows::rules_from_value;
use crate::selection::{Candidate, SelectionRefusal, ThreadPin, compile_rules, select_address};
use crate::address_life::AddressState;
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected};
use core_pack_api::Answer;

/// Every refusal of a selection where nothing fits is `identity.none_fits`; a rule set or an input out of form
/// is unreadable, with the ported refusal's own word in the sentence.
fn selection_refusal(refusal: SelectionRefusal) -> Refusal {
    let word = if refusal.word() == words::NONE_FITS.as_str() { words::NONE_FITS } else { words::UNREADABLE };
    refuse(word, format!("no address is selected: {}", refusal.word()))
}

impl Run<'_> {
    /// The mask of a live address is worn only while a send may go under it: active, and for an account under
    /// a login only while the row names the login's handle.
    // NEED[G18]: the body cannot ask the keystore whether the login still stands; the handle on the row is all it reads.
    fn may_speak(row: &AddressRow) -> bool {
        row.life.may_send(row.login.is_some())
    }

    fn seen(&self, identity: Id, row: &AddressRow) -> AddressSeen {
        let held_back_until = match row.life.state {
            AddressState::HeldBack { until } | AddressState::Ended { held_back_until: Some(until) } => Some(Moment(until.saturating_mul(1000))),
            _ => None,
        };
        AddressSeen {
            identity,
            platform: row.platform.clone(),
            address: row.address.clone(),
            shape: row.life.shape,
            face: row.face,
            speaks_for: row.speaks_for,
            facet: row.facet,
            provider: row.provider.clone(),
            state: StateSeen::of_row(row),
            held_back_until,
            standing: self.standing(identity, None),
            start_mode: row.start_mode.clone(),
        }
    }

    /// `identity.select`: the thread's passport first; else the rule rows; no fall to another face.
    /// `place` is the place the call's frame named: it must be the thread's own, the place the thread's row sits
    /// at as this act is shown it. A thread this act is not shown has no place a caller could name.
    pub(super) fn select(&self, args: SelectArgs, place: Place) -> Result<Answer, Refusal> {
        if self.view.get(&args.thread).is_none_or(|thread| thread.place != place) {
            return Err(refuse(core_pack_api::words::INPUT_FRAME, "the frame of identity.select names a place that is not the thread's own: a caller chooses no other place"));
        }
        // The candidates: the addresses of this platform, inside the call's place, that speak for the person the
        // act is for. An address that is not live stays a candidate, so a passport on it is refused, not replaced.
        // NEED[G20]: "may speak as this address" is a Grant at the address's row; until then the person it speaks for.
        let rows: Vec<(Id, AddressRow)> = self.addresses().into_iter().filter(|(_, row)| row.platform == args.platform && row.speaks_for == self.cx.for_whom.id).collect();
        let candidates: Vec<Candidate<Id>> = rows.iter().map(|(id, row)| Candidate { address: *id, face: row.face, active: Self::may_speak(row) }).collect();
        let passport = self.passport(&args.thread).map(|(_, passport)| passport);
        // A passport pins one giving of an address. When the address was given to another since (an account
        // unbound and bound by someone else), the passport chooses nothing and nobody speaks under it.
        if let Some(passport) = &passport
            && rows.iter().any(|(id, row)| *id == passport.identity && row.assignment != passport.assignment)
        {
            return Err(refuse(words::NONE_FITS, "the thread's passport names an address that was given to another since: nobody speaks under it"));
        }
        let pin = passport.as_ref().map(|passport| ThreadPin { thread: core_pack_api::base::hex::encode(&passport_key(&args.thread).key), address: passport.identity, facet: passport.facet });
        let chosen = match (&pin, args.relationship) {
            (Some(pin), _) => select_address::<Id>(&[], crate::selection::Relationship::WorkDeal, &[], &candidates, Some(pin)).map_err(selection_refusal)?,
            (None, Some(relationship)) => {
                // A rule row that names one address names it by its text: it is the caller's address that holds
                // that text now (an address of the vault's own has no id made from its text), a live one first.
                let named = |platform: &str, address: &str| {
                    let text = AddressKey::of(platform, address);
                    let holds = |row: &AddressRow| row.platform.as_str() == text.platform() && row.address == text.address() && !row.no_make;
                    let mut named = rows.iter().filter(|(_, row)| holds(row));
                    named.clone().find(|(_, row)| Self::may_speak(row)).or_else(|| named.next()).map_or_else(|| address_id(platform, address), |(id, _)| *id)
                };
                let set = match self.cx.settings.get(&keys::SELECT_RULES) {
                    Some(value) => rules_from_value(value, named).map_err(selection_refusal)?,
                    None => Vec::new(),
                };
                let rules = compile_rules(&set).map_err(selection_refusal)?;
                select_address(&rules, relationship, &[], &candidates, None).map_err(selection_refusal)?
            }
            // No passport and no relationship named: the rule rows cannot be read, and no face is picked past them.
            (None, None) => return Err(refuse(words::NONE_FITS, "the thread has no passport and the call names no relationship: no rule row can choose a face")),
        };
        let row = rows.iter().find(|(id, _)| *id == chosen.address).map(|(_, row)| row).ok_or_else(|| refuse(words::NONE_FITS, "the chosen address is not there"))?;
        let facet = if pin.is_some() { chosen.facet } else { row.facet };
        done(&Selected { identity: chosen.address, address: row.address.clone(), face: chosen.face, facet, pinned: pin.is_some() }, Answer::default())
    }

    /// `identity.pin` and `identity.repin`: the passport of a thread, one row by the thread's key, written from
    /// the thread's row. A pin never changes a passport that stands; the batch expects the row as it was read,
    /// so a second writer's stale batch is refused.
    pub(super) fn pin(&self, args: PinArgs, replace: bool) -> Result<Answer, Refusal> {
        let (_, address) = self.address_or_refuse(args.identity)?;
        // The sender pins the address it sends under: one that speaks for the person the act is for. The owner's
        // change names any live address of the place.
        if !replace && address.speaks_for != self.cx.for_whom.id {
            return Err(refuse(words::NO_SUCH_ADDRESS, "no address stands under that id here"));
        }
        if !Self::may_speak(&address) {
            return Err(refuse(words::NOT_LIVE, "the passport of a thread names a live address"));
        }
        let key = passport_key(&args.thread);
        let standing = self.passport(&args.thread);
        let (expected, state) = match &standing {
            Some((_, passport)) if passport.identity == args.identity && passport.assignment == address.assignment => return done(&Pinned { identity: args.identity, state: PinState::Kept }, Answer::default()),
            Some((_, passport)) if !replace => return Err(refuse(words::THREAD_PINNED, format!("the thread's passport names another address ({}); only the owner's change replaces it", passport.identity.short()))),
            Some((row, _)) => (Expected::Version(row.version()), PinState::Replaced),
            None => (Expected::Absent, PinState::Written),
        };
        let passport = PassportRow { thread: args.thread.clone(), identity: args.identity, facet: address.facet, pinned_at: self.cx.at, assignment: address.assignment };
        let draft = Draft::in_form(key.clone(), kinds::PASSPORT, self.cx.place, &passport).map_err(|_| super::unreadable("the passport"))?;
        // The thread's row is the passport's source: a thread this act is not shown is refused by Memory.
        let batch = self.core.memory().put_table_row(self.view, self.kind(&kinds::PASSPORT), &self.writer(), draft, &[args.thread])?;
        done(&Pinned { identity: args.identity, state }, Answer { batch: Batch::new().expect(key, expected).and(batch), ..Answer::default() }.ending_in(words::PINNED))
    }

    /// `identity.read`, and `identity.read.own` (`own`): the same reads, cut to the addresses that speak for the
    /// person the act is for. An address out of the reader's reach, in the place or outside it, is not there.
    pub(super) fn read(&self, args: ReadArgs, own: bool) -> Result<Answer, Refusal> {
        let reach = |row: &AddressRow| !own || row.speaks_for == self.cx.for_whom.id;
        let one = |identity: Id| self.address(identity).filter(|(_, row)| reach(row));
        let answer = match args {
            ReadArgs::Addresses => ReadAnswer::Addresses(self.addresses().iter().filter(|(_, row)| reach(row)).map(|(id, row)| self.seen(*id, row)).collect()),
            ReadArgs::Address { identity } => ReadAnswer::Addresses(one(identity).iter().map(|(_, row)| self.seen(identity, row)).collect()),
            ReadArgs::Signals { identity } => {
                let shown = one(identity).is_some();
                ReadAnswer::Signals(if shown { self.signals(identity).into_iter().map(|signal| SignalSeen { sort: signal.sort, at: signal.at }).collect() } else { Vec::new() })
            }
            ReadArgs::Passport { thread } => ReadAnswer::Passport(self.passport(&thread).map(|(_, passport)| PassportSeen { thread: passport.thread, identity: passport.identity, facet: passport.facet, pinned_at: passport.pinned_at })),
            // Who is handed what arrives: the live holder, and inside its hold the holder it was released from.
            // An address that is asked for or provisioned is not routable yet (the life's own reading).
            ReadArgs::Route { platform, address } => {
                let key = normal(&platform, &address)?;
                let holds = |row: &AddressRow| !row.no_make && crate::assignment::holds_key(&row.life, secs(self.cx)) && row.life.inbound() != Inbound::NotYetRoutable;
                let holder = self.addresses().into_iter().find(|(_, row)| row.platform.as_str() == key.platform() && row.address == key.address() && holds(row) && reach(row));
                let holder = holder.map(|(_, row)| KeyHolder { id: row.speaks_for, life: row.life, erased: false });
                ReadAnswer::Route(route_inbound(holder.as_ref(), None))
            }
        };
        done(&answer, Answer::default())
    }
}
