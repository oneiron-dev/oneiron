//! Notion 8: **People** (DESIGN.md 3.2; step 2, 5.1 row 8 and seam 3; step 3, 1.6).
//!
//! The one decision it hides: how someone is proved to be who they say: a key, a passkey, a
//! sign-in vouched for by our host, the one owner of a vault with no root on its one machine, and
//! which proof may enrol a new key (the way back in, DESIGN.md 3.1).
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`PersonId`],
//! [`PersonKind`], [`Standing`], [`PeoplePart`] with `person_of_key`, `standing`, `kind`,
//! `is_in`, `admit`, `bind_key`, `unbind_key`, `put_out`, `everyone_in`, `keys_of`.
//!
//! What this crate adds beside the fixed surface:
//! - the person, an entity of Memory of the declared kind `people.person` ([`person`]): humans
//!   and agents in one roster with one kind field. A machine is not a person; a contact is not a
//!   person; what a person is like (persona, profile) is a pack's;
//! - the invitation and its life ([`invitation`]), a person in or out, an owner's key, the way
//!   back in: step 3's tables as [`Life`](core_base::register::Life) statics;
//! - the rules of People's own kinds of signed act ([`acts`]): `ACT_KINDS`, their payloads and
//!   `fold_act`, which fills [`PeoplePart`];
//! - the proof of a caller ([`proof::prove`]);
//! - People's share of the first commit and of the three starts ([`start`]), and of the check
//!   that one way to own the vault remains ([`start::check_commit`]).
//!
//! Who is an Owner, and whether a signer holds a power, are Grant's (step 2, choice 17): they
//! arrive as values the Gate fills ([`acts::Handed`]). People never reads a Grant.
//!
//! Added in the second pass (NOTES.md, "Second pass"), all beside the fixed surface: the proof of
//! an invitee and the accept in one act ([`invitee`]); who must sign each kind, as data
//! ([`signer`]); each key's start and end of standing ([`PeoplePart::key_standing_acts`],
//! [`PeoplePart::stood_at`]).
//!
//! Added in the core wave: whom a signer proves, the one answer every notion reads ([`whom`]);
//! the way back in as card T24 has it: the recovery box's key opens a hold, the machine at the
//! vault's root settles it once ([`keys::open_hold`], [`keys::settle_hold`]); which standing each
//! kind ends ([`acts::ends`]) and from which act a key spoke ([`PeoplePart::spoke_at`]).
//!
//! Added in the second core wave (card T23 as the owner ruled it on 1 Dec 2026): a person proved
//! by a sign-in alone. An invitation may ask for the invitee's account at the machine that admits
//! it ([`invitee::accept_by_account`]); the person's record binds the account ([`AccountBound`]);
//! an act that names the person as its actor and is signed by that machine, holding the power to
//! sign people in, is theirs ([`whom`]). How an actor was proved ([`HowProved`]) is part of the
//! answer, for a receipt and for a rule that asks for more than a sign-in
//! ([`asks_more_than_a_sign_in`]).
//! Our host's vouch for a sign-in names the account ([`Presented::Account`], join line D16): a
//! sign-in to another account of the same machine proves nobody. An invitee who holds no key
//! accepts on our host's vouch for that invitation ([`invitee::prove_invitee_by_vouch`]).

pub mod acts;
pub mod invitation;
pub mod invitee;
pub mod keys;
pub mod person;
pub mod proof;
pub mod signer;
pub mod start;
pub mod whom;

#[cfg(test)]
mod tests;

pub use acts::{
    ACT_KINDS, ActDraft, Ended, FirstAdmission, Handed, HoldRecord, KeyClass, KeyRecord, KeyState, OWNER_KEY_LIFE, Power,
    Rooting, WAY_BACK_LIFE, WayBackState, ends, fold_act, fold_act_at, person_about, power_judged_for, standing_taken,
};
pub use invitation::{Invitation, InvitationId, InvitationState};
pub use invitee::{PresentedInvitee, ProvedInvitee, prove_invitee, prove_invitee_sealed};
pub use person::{PERSON_LIFE, PersonMove, PersonState};
pub use proof::{Challenge, Presented, ProofKind, Proved, Strength, prove};
pub use signer::before_split::{Signer, signer_for};
pub use signer::{SignerWanted, signer_of};
pub use whom::{At, HowProved, ProvedBy, SignerProves, SignerSeen, asks_more_than_a_sign_in, whom_signer_proves};

use core_base::fingerprint::Id;
use core_base::register::{Invariant, Name};
use core_secret::PublicKey;
use core_rows::store::KindDecl;
use core_vault::{ActId, Ancestry};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The id and the kind of a person are forms of the seam (a pack names them in the input of `people.invite`): defined
/// once in `core_decls::people`, used from here.
pub use core_decls::people::{PersonId, PersonKind};

/// Whether a person is in the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Standing {
    In,
    Out,
}

/// The account a person's record binds at a machine that may sign people in (card T23). No mail
/// address is here or on the log: `subject` is that machine's own opaque name for the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountBound {
    pub machine: Id,
    pub subject: Id,
    /// The act that bound it: a signed act counts on the binding only when it had seen that act.
    /// `None` for a binding read from the rows of a vault with no root.
    pub by: Option<ActId>,
}

/// People's part of the folded state: who is in, of which kind, and which key speaks for whom.
/// Filled by People's rules for its own kinds of signed act; with no root, from the rows of this
/// one machine (step 2, 4.5 start C). Handed to Grant's judgement as a value.
///
/// Beside the two fixed fields it holds what the hosted fold and the way back in need
/// (TRIAL[people-9]): the roster's memory of every key ever enrolled, live or removed; the
/// recovery root of each person; the waits of a way back in; the switch back to web sign-in;
/// and the first person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PeoplePart {
    persons: BTreeMap<PersonId, (PersonKind, Standing)>,
    keys: BTreeMap<PublicKey, PersonId>,
    /// The first person: the one written by the first commit (step 2, 4.5).
    first: Option<PersonId>,
    /// The roster's memory: a row is never deleted, so "this vault has had an owner key" and "a
    /// removed key never comes back" are readable in every state (ARCH-0096 1.5).
    roster: BTreeMap<PublicKey, KeyRecord>,
    /// The recovery root of a person: the authority key of their recovery kit (ARCH-0096 1.3).
    recovery_roots: BTreeMap<PersonId, PublicKey>,
    /// The waits of a way back in by sign-in, by the id of the act that started each.
    holds: BTreeMap<ActId, HoldRecord>,
    /// "Switch back to web sign-in": the owner keys the switch saw (ARCH-0096 1.5).
    sign_in_switch: Option<BTreeSet<PublicKey>>,
    /// Per key: the act that started its standing and the act that ended it (gate-g4-1; Vault's
    /// TRIAL[vault-10]). Filled by [`acts::fold_act`] for every act that counts.
    key_acts: BTreeMap<PublicKey, (Option<ActId>, Option<ActId>)>,
    /// The invitations an invitee's accept has spent (PE-4 in the fold).
    accepted: BTreeSet<InvitationId>,
    /// The second public key of each person's recovery root: the kit's, never the box's (card T24).
    anchors: BTreeMap<PersonId, PublicKey>,
    /// The rooting's admission of the first person: written once ([`acts::FirstAdmission`]).
    first_admission: Option<acts::FirstAdmission>,
    /// Per key: the act that bound it to its person ([`PeoplePart::spoke_at`]).
    bound_acts: BTreeMap<PublicKey, ActId>,
    /// Per key: every OTHER act that bound it on a branch beside [`PeoplePart::key_bound_by`]'s, refused here only
    /// because that one came first in Vault's order ([`PeoplePart::note_bound_beside`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    bound_beside: BTreeMap<PublicKey, BTreeSet<ActId>>,
    /// Per person: every act that put them out, by which Scope's rosters erased their lines
    /// ([`PeoplePart::erased_before`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    put_out_acts: BTreeMap<PersonId, BTreeSet<ActId>>,
    /// Per person: the account their record binds ([`AccountBound`]), written by their accept.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    accounts: BTreeMap<PersonId, AccountBound>,
    /// Per person: each put-out an Owner lifted, and the let-back-in that lifted it
    /// ([`PeoplePart::put_out_lifted`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    lifted_by: BTreeMap<PersonId, BTreeMap<ActId, ActId>>,
    /// Per key: every end of its standing after the first ([`PeoplePart::key_standing_acts`] keeps
    /// the first): a put-out after a let-back-in ends the key again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    ended_again: BTreeMap<PublicKey, BTreeSet<ActId>>,
    /// Per person who is out: the account their record bound when they went out, which a
    /// let-back-in gives back.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    accounts_out: BTreeMap<PersonId, AccountBound>,
    /// Card T23-FIRST-KEY: every sudo mark folded ([`acts::KIND_SUDO_MARK`]), with the key that signed it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sudo_marks: BTreeMap<ActId, (acts::SudoMark, PublicKey)>,
    /// Whose power to add people was judged at each person's first admission. Never authority.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    brought_by: BTreeMap<PersonId, PersonId>,
    /// Per agent bound as a companion: the one person behind it, as the last bind said and until an unbind
    /// ([`PeoplePart::companion_of`]). Not who brought it in: that is history, and who it stands for can change.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    companion_of: BTreeMap<PersonId, PersonId>,
}

impl PeoplePart {
    /// The person a key speaks for, if the key is bound and the person is in.
    pub fn person_of_key(&self, key: &PublicKey) -> Option<PersonId> {
        let p = self.keys.get(key)?;
        self.is_in(p).then_some(*p)
    }
    /// Every key that speaks for a person now: each bound key whose person is in, as [`PeoplePart::person_of_key`]
    /// answers it, in key order.
    pub fn speaking_keys(&self) -> impl Iterator<Item = (PublicKey, PersonId)> + '_ {
        self.keys.iter().filter(|(_, p)| self.is_in(p)).map(|(k, p)| (*k, *p))
    }
    pub fn standing(&self, person: &PersonId) -> Option<Standing> {
        self.persons.get(person).map(|(_, s)| *s)
    }
    pub fn kind(&self, person: &PersonId) -> Option<PersonKind> {
        self.persons.get(person).map(|(k, _)| *k)
    }
    pub fn is_in(&self, person: &PersonId) -> bool {
        self.standing(person) == Some(Standing::In)
    }
    /// Who brought this person in, even if the one who brought them in is now out.
    pub fn brought_by(&self, person: &PersonId) -> Option<PersonId> {
        self.brought_by.get(person).copied()
    }
    /// The person behind an agent bound as a companion, only while both are in: the companion of a person put out
    /// reads as bound to nobody. The kept entry is not erased, and speaks again when they are let back in.
    pub fn companion_of(&self, agent: &PersonId) -> Option<PersonId> {
        let behind = self.companion_of.get(agent)?;
        (self.is_in(agent) && self.is_in(behind)).then_some(*behind)
    }
    /// The agents bound to a person as [`PeoplePart::companion_of`] reads them, in id order.
    pub fn companions_of(&self, person: &PersonId) -> Vec<PersonId> {
        let theirs = |agent: &&PersonId| self.companion_of(agent) == Some(*person);
        self.companion_of.keys().filter(theirs).copied().collect()
    }
    fn admit_by(&mut self, person: PersonId, kind: PersonKind, by: Option<PersonId>) {
        if !self.persons.contains_key(&person) && let Some(by) = by {
            self.brought_by.entry(person).or_insert(by);
        }
        self.admit(person, kind);
    }
    /// A person comes in (or comes back in).
    pub fn admit(&mut self, person: PersonId, kind: PersonKind) {
        self.persons.insert(person, (kind, Standing::In));
    }
    /// A key is bound to a person.
    pub fn bind_key(&mut self, person: PersonId, key: PublicKey) {
        self.keys.insert(key, person);
    }
    /// A key no longer speaks for anyone.
    pub fn unbind_key(&mut self, key: &PublicKey) {
        self.keys.remove(key);
    }
    /// A person is put out. Their keys stay bound and speak for nobody while they are out. The
    /// account their record bound ends here; a let-back-in gives it back.
    pub fn put_out(&mut self, person: &PersonId) {
        if let Some(entry) = self.persons.get_mut(person) {
            entry.1 = Standing::Out;
        }
        if let Some(account) = self.accounts.remove(person) {
            self.accounts_out.insert(*person, account);
        }
    }
    /// A person who is out comes back in by the act `by`, as the same record. It lifts every
    /// put-out of theirs not lifted yet that it had seen (`had_seen`): for the acts that had seen
    /// `by`, their bound keys speak for them again, and the account their record bound when they
    /// went out binds them again, bound by `by`.
    pub(crate) fn let_back_in(&mut self, person: &PersonId, by: ActId, had_seen: impl Fn(&ActId) -> bool) {
        if let Some(entry) = self.persons.get_mut(person) {
            entry.1 = Standing::In;
        }
        let lifted = self.lifted_by.entry(*person).or_default();
        for out in self.put_out_acts.get(person).into_iter().flatten().filter(|out| had_seen(out)) {
            lifted.entry(*out).or_insert(by);
        }
        if let Some(account) = self.accounts_out.remove(person) {
            self.accounts.insert(*person, AccountBound { by: Some(by), ..account });
        }
    }
    /// The let-back-in that lifted the put-out `end` of `person`, if one did.
    fn lift_of(&self, person: &PersonId, end: &ActId) -> Option<&ActId> {
        self.lifted_by.get(person)?.get(end)
    }
    /// True when `end` put `person` out and an act with these parents had seen the let-back-in
    /// that lifted it: for that act the end no longer holds. A put-out the act had not seen
    /// lifted, or one after the last let-back-in, holds.
    pub fn put_out_lifted(&self, person: &PersonId, end: &ActId, parents: &[ActId], ancestry: &Ancestry) -> bool {
        self.lift_of(person, end).is_some_and(|back| had_seen(back, parents, ancestry))
    }
    /// True when `end`, an end of `key`'s standing, is lifted for an act with these parents: a
    /// put-out of the key's person whose let-back-in the act had seen. A removal is no put-out and
    /// is never lifted (PE-9). People's one rule for it; the Gate asks it of its own map of proved
    /// ends.
    pub fn end_lifted(&self, key: &PublicKey, end: &ActId, parents: &[ActId], ancestry: &Ancestry) -> bool {
        self.end_lifted_for(key, end, |back| had_seen(back, parents, ancestry))
    }
    /// [`PeoplePart::end_lifted`] for an act that knows the acts `knows` says yes to.
    fn end_lifted_for(&self, key: &PublicKey, end: &ActId, knows: impl Fn(&ActId) -> bool) -> bool {
        self.roster.get(key).and_then(|r| self.lift_of(&r.person, end)).is_some_and(knows)
    }
    /// Whether the end `end` of `key` holds for an act with these parents: it reaches the act, and
    /// it is not lifted for it ([`PeoplePart::end_lifted`]).
    fn end_holds(&self, key: &PublicKey, end: &ActId, act: Option<&ActId>, parents: &[ActId], ancestry: &Ancestry) -> bool {
        act.is_none_or(|act| ancestry.reaches(end, act)) && !self.end_lifted(key, end, parents, ancestry)
    }
    /// Every end of `key`'s standing: the first, and each after a let-back-in.
    fn ends_of(&self, key: &PublicKey) -> impl Iterator<Item = ActId> + '_ {
        self.key_standing_acts(key).1.into_iter().chain(self.ended_again.get(key).into_iter().flatten().copied())
    }
    /// The end of `key`'s standing that holds now: the first of its ends that no let-back-in lifted (MED 6 of the
    /// second reading of c-people-4: a key put out, let back in and put out again is ended by the second put-out).
    pub fn key_standing_end(&self, key: &PublicKey) -> Option<ActId> {
        self.ends_of(key).find(|end| !self.end_lifted_now(key, end))
    }
    /// True when a let-back-in folded so far lifted `end`, an end of `key`'s standing.
    pub fn end_lifted_now(&self, key: &PublicKey, end: &ActId) -> bool {
        self.end_lifted_for(key, end, |_| true)
    }
    /// Everyone who is in, in id order.
    pub fn everyone_in(&self) -> Vec<PersonId> {
        self.persons.iter().filter(|(_, (_, s))| *s == Standing::In).map(|(p, _)| *p).collect()
    }
    /// Card T23-FIRST-KEY: true when the act `signer` signs at `at` for `person`, written right after the sudo mark
    /// `parent` (its one parent), is a risky change the mark stands in for a key for: the mark names the person and
    /// was signed by the same key (the machine that may sign people in: People's fold took no other signer), the vault
    /// is hosted, the person holds no key of their own (no passkey, no device key: one who holds a key uses it), and
    /// the mode's last use is not older than `idle_ms` at `at`. Whether the person is an Owner is Grant's, asked beside.
    pub fn sudo_mark_stands_in(&self, rooting: &Rooting, parent: &ActId, signer: &PublicKey, person: PersonId, at: core_rows::scope::Moment, idle_ms: u64) -> bool {
        let Some((mark, by)) = self.sudo_marks.get(parent) else { return false };
        matches!(rooting, Rooting::Hosted { .. })
            && mark.person == person
            && by == signer
            && self.keys_of(&person).is_empty()
            && mark.last_use <= at
            && at.0 - mark.last_use.0 < idle_ms
    }
    pub(crate) fn note_sudo_mark(&mut self, act: ActId, mark: acts::SudoMark, signer: PublicKey) {
        self.sudo_marks.insert(act, (mark, signer));
    }
    /// The keys bound to a person.
    pub fn keys_of(&self, person: &PersonId) -> Vec<PublicKey> {
        self.keys.iter().filter(|(_, p)| *p == person).map(|(k, _)| *k).collect()
    }
    /// Every key of a person that stands on the roster, bound or only enrolled: what an end of
    /// the person's standing takes ([`acts::standing_taken`]).
    pub fn standing_keys_of(&self, person: &PersonId) -> Vec<PublicKey> {
        self.roster.iter().filter(|(_, r)| r.person == *person && r.state != KeyState::Without).map(|(k, _)| *k).collect()
    }

    // --- Added beside the fixed surface ------------------------------------------------------

    /// The first person of the vault, if the first commit wrote one.
    pub fn first_person(&self) -> Option<PersonId> {
        self.first
    }
    /// The immutable proof of the first seal: who the rooting admitted first, by which act, signed
    /// by which root. `None` with no root.
    pub fn first_admission(&self) -> Option<acts::FirstAdmission> {
        self.first_admission
    }
    /// Card T2: what this part no longer holds that `before` held, for an act that counted: the
    /// keys that stood and no longer stand, the persons no longer in, our host's word for owning.
    pub fn ended_since(&self, before: &PeoplePart) -> Vec<acts::Ended> {
        use acts::Ended;
        let keys = before.roster.keys().filter(|k| before.key_stands(k) && !self.key_stands(k)).map(|k| Ended::Key(*k));
        let persons = before.everyone_in().into_iter().filter(|p| !self.is_in(p)).map(Ended::Person);
        let host = (!before.owner_key_required() && self.owner_key_required()).then_some(Ended::HostWordForOwning);
        keys.chain(persons).chain(host).collect()
    }
    /// What the roster remembers of a key, live or removed.
    pub fn key_record(&self, key: &PublicKey) -> Option<&KeyRecord> {
        self.roster.get(key)
    }
    /// The recovery root of a person, while it stands.
    pub fn recovery_root_of(&self, person: &PersonId) -> Option<PublicKey> {
        self.recovery_roots.get(person).copied()
    }
    /// One wait of a way back in.
    pub fn hold(&self, id: &ActId) -> Option<&HoldRecord> {
        self.holds.get(id)
    }
    /// The person whose live recovery root has `key` as its authority key.
    pub fn recovery_root_holder(&self, key: &PublicKey) -> Option<PersonId> {
        self.recovery_roots.iter().find(|(_, root)| *root == key).map(|(person, _)| *person)
    }
    /// True when the act is signed by a recovery root's authority key and shows the kit's second
    /// signature: the printed kit, which signs as an owner key (card T24).
    pub fn signed_by_kit(&self, body: &core_vault::ActBody) -> bool {
        self.recovery_root_holder(&body.signer)
            .and_then(|person| self.anchors.get(&person))
            .is_some_and(|anchor| acts::kit_second_verifies(anchor, body))
    }
    /// The second public key of a person's recovery root, when the root names one.
    pub fn kit_anchor_of(&self, person: &PersonId) -> Option<PublicKey> {
        self.anchors.get(person).copied()
    }
    /// True when the act is signed by a recovery root's authority key ALONE: what the recovery
    /// box releases. It opens a hold and proves nobody for anything else (card T24).
    pub fn signed_by_box(&self, body: &core_vault::ActBody) -> bool {
        self.recovery_root_holder(&body.signer).is_some() && !self.signed_by_kit(body)
    }
    /// Every key the roster ever held for a person, in any state: the candidates a question asked at an act's own
    /// ancestry starts from (`stood_for` then decides), so an end folded first removes no candidate.
    pub fn roster_keys_of(&self, person: &PersonId) -> Vec<PublicKey> {
        self.roster.iter().filter(|(_, r)| r.person == *person).map(|(k, _)| *k).collect()
    }

    /// The live owner-grade keys of a person: what the Gate must remove when Grant ends that
    /// person's Owner standing (ARCH-0043 `#owner-enrol`, TRANSFER-REVOKE = A).
    pub fn owner_keys_of(&self, person: &PersonId) -> Vec<PublicKey> {
        self.roster
            .iter()
            .filter(|(_, r)| r.person == *person && r.owner_grade && r.state != KeyState::Without)
            .map(|(k, _)| *k)
            .collect()
    }

    /// "The vault asks for an owner key" (ARCH-0096 4.1, `owner_key_required`): the roster has
    /// ever held an owner key that no switch back to web sign-in saw. From then on a sign-in
    /// alone no longer vouches for owning (PE-7). It reads the roster's memory, so removing the
    /// last key does not turn it off.
    pub fn owner_key_required(&self) -> bool {
        self.roster.iter().any(|(k, r)| {
            r.owner_grade && r.was_bound && !self.sign_in_switch.as_ref().is_some_and(|saw| saw.contains(k))
        })
    }

    /// True when `person` still has a way to own the vault under `rooting`: with no root, the one
    /// owner on its one machine; on our host while the account vouches, the sign-in; otherwise a
    /// live owner-grade key bound to them (their recovery root's key counts).
    pub fn has_way_to_own(&self, person: &PersonId, rooting: &Rooting) -> bool {
        if !self.is_in(person) {
            return false;
        }
        match rooting {
            Rooting::None => self.first == Some(*person),
            Rooting::Hosted { .. } if !self.owner_key_required() => true,
            _ => self
                .keys
                .iter()
                .any(|(k, p)| p == person && self.roster.get(k).is_some_and(|r| r.owner_grade && r.state == KeyState::With)),
        }
    }

    // --- Added in the second pass ------------------------------------------------------------

    /// True when a key stands in this state: enrolled or bound for a person who is in. The same
    /// test the Gate made itself (gate-g4-1), for a person's keys only: the root is Vault's and a
    /// machine's key is Machine's.
    fn key_stands(&self, key: &PublicKey) -> bool {
        self.roster.get(key).is_some_and(|r| matches!(r.state, KeyState::With | KeyState::Enrolled) && self.is_in(&r.person))
    }

    /// The act that started the key's standing, and the act that ended it (a removal, the
    /// landing of a way back in that removes it, a new recovery root in its place, its person put
    /// out): the first of each. A key that stands again after a let-back-in keeps its later ends
    /// beside them, and `stood_at` and `stood_for` read them all.
    pub fn key_standing_acts(&self, key: &PublicKey) -> (Option<ActId>, Option<ActId>) {
        self.key_acts.get(key).copied().unwrap_or((None, None))
    }

    /// Whether a key stood when an act with these parents was written (VA-11): the act that
    /// started its standing is among the act's ancestors, and no end of it is held here. The form
    /// of Machine's `stood_at`; the Gate asks it for a signer that is a person's key.
    // TRIAL[people-24]: only the ends folded before the act are seen (gate-g4-13 stays): an end concurrent with the act that sorts after it does not stop it. It goes when the Gate's two passes of card T2 call `stood_for` instead.
    pub fn stood_at(&self, key: &PublicKey, parents: &[ActId], ancestry: &Ancestry) -> bool {
        let (Some(start), _) = self.key_standing_acts(key) else { return false };
        self.key_stands(key) && had_seen(&start, parents, ancestry) && self.ends_of(key).all(|end| !self.end_holds(key, &end, None, parents, ancestry))
    }

    /// Whether a key SPOKE for its person when an act with these parents was written (card T23):
    /// the act that BOUND it is among the act's ancestors, and no end of it is held here. For a
    /// key our host enrolled, that is the person's own binding, not the enrolment (PE-6): an act
    /// that had seen only the enrolment is signed by a key that proved nobody yet.
    pub fn spoke_at(&self, key: &PublicKey, parents: &[ActId], ancestry: &Ancestry) -> bool {
        let Some(bound) = self.bound_acts.get(key) else { return false };
        self.stood_at(key, parents, ancestry) && had_seen(bound, parents, ancestry)
    }

    /// The act that bound a key to its person ([`PeoplePart::spoke_at`] reads the same record).
    /// `None` for a key no act of the log bound (a part read from the rows of one machine).
    pub fn key_bound_by(&self, key: &PublicKey) -> Option<ActId> {
        self.bound_acts.get(key).copied()
    }
    /// Whether an act that binds `key` is among an act's ancestors (`seen`): the binding that counted here, or one beside
    /// it on another branch ([`PeoplePart::note_bound_beside`]). The same answer on every machine that holds the act,
    /// whichever of two bindings of one key Vault's order met first.
    pub fn key_bound_among(&self, key: &PublicKey, seen: impl Fn(&ActId) -> bool) -> bool {
        self.bound_acts.get(key).is_some_and(&seen) || self.bound_beside.get(key).is_some_and(|beside| beside.iter().any(&seen))
    }
    /// The Gate's note of `act`, which binds `key` and counted for nothing only because the key's binding on a branch
    /// beside it came first in Vault's order: it is a binding of the key for the acts that descend from it
    /// ([`PeoplePart::key_bound_among`]). What it can NOT reach: the roster, a key's standing or grade.
    pub fn note_bound_beside(&mut self, key: PublicKey, act: ActId) {
        self.bound_beside.entry(key).or_default().insert(act);
    }
    /// The hold of `person`'s way back that names `key`, has landed by an end among `parents`, and names `settler` to
    /// settle it: the hold a landing's enrolment, signed by that machine, lands. Any other act that names the end lands
    /// no hold.
    pub fn hold_landed_for(&self, key: &PublicKey, person: &PersonId, parents: &[ActId], settler: Id) -> Option<ActId> {
        let landed = |h: &acts::HoldRecord| {
            h.new_key == *key && h.person == *person && h.settles == settler && h.state == WayBackState::Landed && h.ended_by.is_some_and(|end| parents.contains(&end))
        };
        self.holds.iter().find(|(_, h)| landed(h)).map(|(id, _)| *id)
    }
    /// Whether `person` held a key of their own as an act knew it (card T23, "an invitation to be
    /// an Owner asks for a key"): a key bound to them by an act the act had seen (`knows`), with
    /// no end of that key's standing among the acts it had seen. It reads the roster's memory and
    /// never the keys as folded so far, so the answer is one whichever of the act and a removal of
    /// its moment the fold meets first. A key no act of the log bound (a part read from the rows
    /// of one machine) counts while it is bound. A put-out of the person that the act had seen, and
    /// whose let-back-in it had not seen, ends every key of theirs for it, whichever end the roster
    /// kept for the key; an end the act knew lifted holds no more ([`PeoplePart::end_lifted`]).
    pub fn held_a_key(&self, person: &PersonId, knows: impl Fn(&ActId) -> bool) -> bool {
        let theirs = |key: &&PublicKey| self.keys.get(*key) == Some(person) || self.roster.get(*key).is_some_and(|r| r.person == *person);
        let out = self.erased_by(person).iter().any(|end| knows(end) && !self.lift_of(person, end).is_some_and(&knows));
        !out && self.keys.keys().chain(self.roster.keys()).filter(theirs).any(|key| {
            let bound = self.bound_acts.get(key).map_or(self.keys.contains_key(key), &knows);
            bound && self.ends_of(key).all(|end| !knows(&end) || self.end_lifted_for(key, &end, &knows))
        })
    }

    /// Card T2's form of VA-11 for a person's key, for a fold that has proved the ends first: the
    /// key's start is among the act's ancestors, and the end of its standing, if one is held
    /// here, had seen the act. An end reaches every act it had not seen, whichever sorts first.
    pub fn stood_for(&self, key: &PublicKey, act: &ActId, parents: &[ActId], ancestry: &Ancestry) -> bool {
        let (Some(start), _) = self.key_standing_acts(key) else { return false };
        had_seen(&start, parents, ancestry) && self.ends_of(key).all(|end| !self.end_holds(key, &end, Some(act), parents, ancestry))
    }

    /// The acts that put `person` out, by which Scope's rosters erased their lines, in id order.
    pub fn erased_by(&self, person: &PersonId) -> Vec<ActId> {
        self.put_out_acts.get(person).map(|s| s.iter().copied().collect()).unwrap_or_default()
    }

    /// True when an act with these parents was written after an act that erased `person`: one
    /// that put them out is among the parents or their ancestors, and the act had not seen the
    /// let-back-in that lifted it. Scope's `erased` value.
    pub fn erased_before(&self, person: &PersonId, parents: &[ActId], ancestry: &Ancestry) -> bool {
        self.put_out_acts.get(person).is_some_and(|s| s.iter().any(|id| had_seen(id, parents, ancestry) && !self.put_out_lifted(person, id, parents, ancestry)))
    }

    /// The account a person's record binds, at the machine that signs them in.
    pub fn account_of(&self, person: &PersonId) -> Option<&AccountBound> {
        self.accounts.get(person)
    }

    /// Records the start and the end of standing of every key whose standing this act changed,
    /// against the part as it stood before the act.
    fn note_standing(&mut self, before: &PeoplePart, act: ActId) {
        let changed: Vec<(PublicKey, bool)> = self
            .roster
            .keys()
            .filter_map(|k| {
                let (was, is) = (before.key_stands(k), self.key_stands(k));
                (was != is).then_some((*k, is))
            })
            .collect();
        // The first start and the first end are written once; a key stands again only by a
        // let-back-in of its person (a removed key never does, PE-9), and each later end is kept.
        for (key, starts) in changed {
            let entry = self.key_acts.entry(key).or_insert((None, None));
            match starts {
                true if entry.0.is_none() => entry.0 = Some(act),
                false if entry.1.is_none() => entry.1 = Some(act),
                false => _ = self.ended_again.entry(key).or_default().insert(act),
                true => {}
            }
        }
        // A key removed while its person is out changed no standing; its removal is an end too, so
        // no let-back-in brings it back.
        let removed: Vec<PublicKey> = self
            .roster
            .iter()
            .filter(|(k, r)| r.state == KeyState::Without && before.roster.get(*k).is_some_and(|b| b.state != KeyState::Without) && !before.key_stands(k))
            .map(|(k, _)| *k)
            .collect();
        for key in removed {
            self.ended_again.entry(key).or_default().insert(act);
        }
        // The act that put each person out: Scope erases their lines by it.
        let out: Vec<PersonId> = self.persons.iter().filter(|(p, (_, s))| *s == Standing::Out && before.is_in(p)).map(|(p, _)| *p).collect();
        for person in out {
            self.put_out_acts.entry(person).or_default().insert(act);
        }
        // The act that bound each key: its enrolment, or on our host the person's own binding.
        let bound: Vec<PublicKey> = self.keys.keys().filter(|k| !before.keys.contains_key(k)).copied().collect();
        for key in bound {
            self.bound_acts.entry(key).or_insert(act);
        }
    }
}

/// True when an act with these parents had seen the act `id`: it is one of them, or an ancestor
/// of one. People's one place for this question.
pub(crate) fn had_seen(id: &ActId, parents: &[ActId], ancestry: &Ancestry) -> bool {
    parents.contains(id) || parents.iter().any(|p| ancestry.is_ancestor(id, p))
}

/// The kinds of row People declares: the person (an entity of Memory) and the invitation.
pub fn kinds() -> Vec<KindDecl> {
    vec![person::kind_decl(), invitation::kind_decl()]
}

/// The words a refusal of People can end in.
pub mod words {
    use core_base::register::Name;
    /// A kind of signed act that is not People's.
    pub const NOT_PEOPLES_KIND: Name = Name::new("people.not_peoples_kind");
    /// The payload does not read in the form its kind declares.
    pub const BAD_PAYLOAD: Name = Name::new("people.bad_payload");
    /// A vault with no root folds no signed act (VA-12).
    pub const NO_ROOT: Name = Name::new("people.no_root");
    /// A proof that is only for a vault with no root, offered in a rooted one.
    pub const ROOTED: Name = Name::new("people.rooted");
    /// The person is not on the roster.
    pub const PERSON_UNKNOWN: Name = Name::new("people.person_unknown");
    /// The person is not in.
    pub const PERSON_NOT_IN: Name = Name::new("people.person_not_in");
    /// The person is already on the roster (PE-1: one record per person).
    pub const ALREADY_ON_ROSTER: Name = Name::new("people.already_on_roster");
    /// Grant's judgement, handed in, says the signer lacks the power this act needs.
    pub const SIGNER_LACKS_POWER: Name = Name::new("people.signer_lacks_power");
    /// The act would put out the vault's last Owner (GR-5, Grant's answer handed in).
    pub const LAST_OWNER: Name = Name::new("people.last_owner");
    /// Only the root signs the acts of the rooting commit, and only before any key is enrolled.
    pub const NOT_THE_ROOTING: Name = Name::new("people.not_the_rooting");
    /// The key was enrolled before, live or removed: it is never enrolled again (PE-9).
    pub const KEY_NOT_FRESH: Name = Name::new("people.key_not_fresh");
    /// Nothing that is already the person's vouches for the new key (PE-3).
    pub const NO_VOUCHER: Name = Name::new("people.no_voucher");
    /// The new key did not prove that its holder holds it.
    pub const NO_POSSESSION: Name = Name::new("people.no_possession");
    /// The host signs alone where the person's own key must sign (PE-6, PE-7, VA-7).
    pub const HOST_ALONE: Name = Name::new("people.host_alone");
    /// A passkey, or a key only a passkey vouched for, may not do this (PE-10).
    pub const LIMITED_KEY: Name = Name::new("people.limited_key");
    /// An owner key is removed only by an owner key (PE-11); with no owner key nobody puts an Owner
    /// out, and no other person removes a key of an Owner.
    pub const NOT_AN_OWNER_KEY: Name = Name::new("people.not_an_owner_key");
    /// The key is not live for this person.
    pub const KEY_NOT_LIVE: Name = Name::new("people.key_not_live");
    /// A binding is signed by the key it binds.
    pub const BINDING_NOT_SELF: Name = Name::new("people.binding_not_self");
    /// The person has no recovery root, so this way back in does not exist (VA-4: no fall to a
    /// weaker proof).
    pub const NO_RECOVERY_ROOT: Name = Name::new("people.no_recovery_root");
    /// The wait of a way back in is unknown, or no longer waiting (VA-5: a cancel is final).
    pub const HOLD_NOT_WAITING: Name = Name::new("people.hold_not_waiting");
    /// The landing's stamp is not past the wait's end.
    pub const WAIT_NOT_OVER: Name = Name::new("people.wait_not_over");
    /// The hold's end is not its stamp plus the recovery wait in force (the Setting
    /// `people.recovery_wait_ms`, risky: the Owner changes it).
    pub const WAIT_NOT_IN_FORCE: Name = Name::new("people.wait_not_in_force");
    /// The recovery root's authority key alone, the box's release, signed something other than
    /// the opening of a hold (card T24).
    pub const BOX_OPENS_A_HOLD_ONLY: Name = Name::new("people.box_opens_a_hold_only");
    /// A recovery root was to be set with its second key missing (card T24).
    pub const RECOVERY_ROOT_ONE_KEY: Name = Name::new("people.recovery_root_one_key");
    /// A hold was to be opened that names no machine to settle it (card T24).
    pub const HOLD_NAMES_NO_SETTLER: Name = Name::new("people.hold_names_no_settler");
    /// A request to cancel a hold that has its end already (card T24).
    pub const CANCEL_TOO_LATE: Name = Name::new("people.cancel_too_late");
    /// The switch back to web sign-in exists only on our host.
    pub const NOT_HOSTED: Name = Name::new("people.not_hosted");
    /// The invitation is not on this machine's rows.
    pub const INVITATION_UNKNOWN: Name = Name::new("people.invitation_unknown");
    /// The invitation was accepted, declined, withdrawn or ran out (PE-4).
    pub const INVITATION_CLOSED: Name = Name::new("people.invitation_closed");
    /// The invitation's end has passed (PE-4).
    pub const INVITATION_RAN_OUT: Name = Name::new("people.invitation_ran_out");
    /// The invitation's end has not passed yet.
    pub const INVITATION_NOT_OVER: Name = Name::new("people.invitation_not_over");
    /// The invitation is admitted on another machine (PE-5).
    pub const WRONG_MACHINE: Name = Name::new("people.wrong_machine");
    /// The signed admission does not match the invitation.
    pub const ADMISSION_MISMATCH: Name = Name::new("people.admission_mismatch");
    /// A signature of a proof does not verify.
    pub const BAD_PROOF: Name = Name::new("people.bad_proof");
    /// The key of a proof is bound to nobody who is in.
    pub const KEY_NOT_BOUND: Name = Name::new("people.key_not_bound");
    /// The proof is weaker than the one asked for (VA-4).
    pub const PROOF_TOO_WEAK: Name = Name::new("people.proof_too_weak");
    /// The proof does not count for owning (PE-7).
    pub const NOT_OWNER_GRADE: Name = Name::new("people.not_owner_grade");
    /// After the commit no Owner is in (Grant's list of Owners handed in).
    pub const NO_OWNER_IN: Name = Name::new("people.no_owner_in");
    /// After the commit no Owner has a way to own the vault (VA-3, People's share).
    pub const NO_WAY_TO_OWN: Name = Name::new("people.no_way_to_own");
    /// An owner key stands and no recovery root does (PE-8).
    pub const RECOVERY_ROOT_MISSING: Name = Name::new("people.recovery_root_missing");
    /// The person row is not on this machine's rows.
    pub const ROW_MISSING: Name = Name::new("people.row_missing");
    /// The secret presented does not open the invitation's commitment (second pass).
    pub const INVITATION_SECRET_WRONG: Name = Name::new("people.invitation_secret_wrong");
    /// The invitation names the key its invitee will hold, and this is another key.
    pub const NOT_THE_INVITEE: Name = Name::new("people.not_the_invitee");
    /// The invitation was made without a link's secret, so no invitee can prove it.
    pub const NO_INVITEE_PROOF: Name = Name::new("people.no_invitee_proof");
    /// The invitation asks for the other proof: a key where an account was presented, or an
    /// account where a key was.
    pub const OTHER_PROOF_ASKED: Name = Name::new("people.other_proof_asked");
    /// A sign-in that proves nobody here (PE-5, PE-12): the person's record binds no account at
    /// this machine; or an accept by account is not signed by the machine the invitation names,
    /// holding the power to sign people in, for the invitee as its actor.
    pub const NOT_SIGNED_IN_HERE: Name = Name::new("people.not_signed_in_here");
    /// A sign-in that our host vouches for names another account of this machine than the one
    /// the person's record binds, or no account (join line D16).
    pub const OTHER_ACCOUNT: Name = Name::new("people.other_account");
    /// More than a sign-in is asked: the Owner's key on a device lets the act through.
    pub const OWNER_KEY_ASKED: Name = Name::new("people.owner_key_asked");
    /// The caller is none of those who may bind an agent as a companion, change who is behind it, or unbind it.
    pub const MAY_NOT_BIND_COMPANION: Name = Name::new("people.may_not_bind_companion");
    /// Only an agent is bound as a companion, and the one named is a human.
    pub const NOT_AN_AGENT: Name = Name::new("people.not_an_agent");
    /// The person behind an agent is not the agent itself.
    pub const COMPANION_OF_ITSELF: Name = Name::new("people.companion_of_itself");
    /// An agent bound to nobody is not unbound.
    pub const NOT_BOUND: Name = Name::new("people.not_bound");
}

/// Every word above, for the Register of words.
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        NOT_PEOPLES_KIND, BAD_PAYLOAD, NO_ROOT, ROOTED, PERSON_UNKNOWN, PERSON_NOT_IN, ALREADY_ON_ROSTER,
        SIGNER_LACKS_POWER, LAST_OWNER, NOT_THE_ROOTING, KEY_NOT_FRESH, NO_VOUCHER, NO_POSSESSION, HOST_ALONE,
        LIMITED_KEY, NOT_AN_OWNER_KEY, KEY_NOT_LIVE, BINDING_NOT_SELF, NO_RECOVERY_ROOT, HOLD_NOT_WAITING,
        WAIT_NOT_OVER, NOT_HOSTED, INVITATION_UNKNOWN, INVITATION_CLOSED, INVITATION_RAN_OUT,
        INVITATION_NOT_OVER, WRONG_MACHINE, ADMISSION_MISMATCH, BAD_PROOF, KEY_NOT_BOUND, PROOF_TOO_WEAK,
        NOT_OWNER_GRADE, NO_OWNER_IN, NO_WAY_TO_OWN, RECOVERY_ROOT_MISSING, ROW_MISSING,
        INVITATION_SECRET_WRONG, NOT_THE_INVITEE, NO_INVITEE_PROOF, WAIT_NOT_IN_FORCE, BOX_OPENS_A_HOLD_ONLY,
        RECOVERY_ROOT_ONE_KEY, HOLD_NAMES_NO_SETTLER, CANCEL_TOO_LATE, OTHER_PROOF_ASKED, NOT_SIGNED_IN_HERE,
        OTHER_ACCOUNT, OWNER_KEY_ASKED,
        MAY_NOT_BIND_COMPANION, NOT_AN_AGENT, COMPANION_OF_ITSELF, NOT_BOUND,
    ]
}

/// The purposes People signs and names under, for `check_purposes_distinct` at `open`.
pub fn purposes() -> Vec<(&'static str, core_base::fingerprint::Purpose)> {
    vec![
        ("people", PersonId::PURPOSE),
        ("people", InvitationId::PURPOSE),
        ("people", acts::PURPOSE_KEY_POSSESSION),
        ("people", acts::PURPOSE_KIT_SECOND),
        ("people", proof::PURPOSE_CALLER_PROOF),
        ("people", proof::PURPOSE_SEALED_CALLER_PROOF),
        ("people", proof::PURPOSE_SIGN_IN_VOUCH),
        ("people", proof::PURPOSE_KIT_CALLER),
        ("people", invitee::PURPOSE_INVITATION_SECRET),
        ("people", invitee::PURPOSE_INVITER_ADMISSION),
        ("people", invitee::PURPOSE_INVITER_ADMISSION_BY_ACCOUNT),
        ("people", invitee::PURPOSE_INVITEE_PROOF),
        ("people", invitee::PURPOSE_SEALED_INVITEE_PROOF),
        ("people", invitee::PURPOSE_INVITEE_SIGN_IN_VOUCH),
    ]
}

/// Every invariant of People. PE-1 to PE-5 are step 3's (1.6). PE-6 to PE-11 are rules of the
/// accepted pages that step 3 names in prose but gives no id; each says its carrier. PE-12 and
/// PE-13 are card T23's, PE-12 as the owner ruled it on 1 Dec 2026. VA-4, VA-5
/// and VA-7 are step 3's ids of the way back in, whose table step 3 writes under Vault (1.4) and
/// which this crate builds (TRIAL[people-1]).
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "PE-1", says: "One roster for humans and agents; one record per person in a vault." },
    Invariant { id: "PE-2", says: "Leaving or being removed ends access; it deletes neither the person nor what they wrote." },
    Invariant { id: "PE-3", says: "A new key becomes an owner's only when something already theirs vouches for it." },
    Invariant { id: "PE-4", says: "An invitation is accepted at most once, and never after it was withdrawn or ran out." },
    Invariant { id: "PE-5", says: "An invitation is admitted on one machine only, the one it names." },
    Invariant {
        id: "PE-6",
        says: "On our host a key the host vouched for speaks for the person only after the person's own binding, signed by that key; a binding the host signs alone is refused (ARCH-0043 #owner-enrol).",
    },
    Invariant {
        id: "PE-7",
        says: "Once a vault has held an owner key, a sign-in alone no longer vouches for owning, unless an owner switched that back with a key; the switch speaks for the keys it saw (ARCH-0096 1.5).",
    },
    Invariant {
        id: "PE-8",
        says: "The vault's first owner key makes the recovery root in the same commit (ARCH-0096 4.3).",
    },
    Invariant { id: "PE-9", says: "A removed key never comes back: the roster remembers every key (ARCH-0096 1.5)." },
    Invariant {
        id: "PE-10",
        says: "A passkey, and a key only a passkey vouched for, removes no other key, sets no recovery root and turns no switch; a key only a passkey vouched for vouches for no further key (identity hub #way-back-passkey-vouched).",
    },
    Invariant {
        id: "PE-11",
        says: "Only an owner key removes an owner key; the host never does once the key was held (ARCH-0096 1.2; ARCH-0043 #owner-key-move).",
    },
    Invariant {
        id: "PE-12",
        says: "An act made for a person names that person as its actor. The signer proves the actor when it is a key bound to that person, or their kit, or a machine that may sign people in at which that person's record binds an account; on our host while the vault holds no owner key, our host's key proves the first Owner's own sign-in. Any other signer proves nobody (card T23).",
    },
    Invariant { id: "PE-13", says: "A machine's word binds no key and is never possession: a key our host holds is nobody's (card T23)." },
    Invariant { id: "VA-4", says: "The way back in never falls silently to a weaker proof." },
    Invariant {
        id: "VA-5",
        says: "A way back in opened with the box's key is held for the wait in force and is settled once, by the machine at the vault's root: cancelled if a request of any owner key or of the kit reached it before the end, else landed at or after it. The box's key signs nothing but the opening of a hold.",
    },
    Invariant { id: "VA-7", says: "No staff override." },
];
