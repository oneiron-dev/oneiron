//! Whom a signer proves (card T23): the ONE answer of People that every notion reads.
//!
//! Every signed act has one signer. Whether that signer speaks for a person, and for which one,
//! is People's to say and nobody else's: Grant (whose power is judged), Machine (whose machine
//! it is) and Project (whose revision it is) read [`whom_signer_proves`] and keep no rule of
//! their own. A person is proved in one of two ways (PE-12): by a KEY of their own that stood at
//! the act's parents; or by the WORD OF A MACHINE that holds the power to sign people in, for the
//! person the act's frame names as its actor, when that person's record binds an account at that
//! machine (the owner's ruling of 1 Dec 2026 on card T23: a member who only signs in acts for
//! everything their Grant covers, an Admin too). On our host, while the vault holds no owner key,
//! our host's key also carries the first Owner's own sign-in (ARCH-0096 1.1, "owning rides
//! sign-in" before the first owner key).
//!
//! What it never says: that a role proves anyone; that the word of a machine WITHOUT the power to
//! sign people in proves anyone (a rented node, another member's machine); that a machine's word
//! is a key (PE-13) or stands for owning once the vault has held an owner key (PE-7).
//!
//! HOW the actor was proved ([`HowProved`]: own key, kit, the machine's word) is part of the answer:
//! a receipt says it, and a rule that asks for more than a sign-in reads it
//! ([`asks_more_than_a_sign_in`]).
// CHOICE[T23]: one door for humans and agents. A signer proves a person by a key of that person's own, or by the word of a machine that may sign people in at which the person's record binds an account; our host's word stands for owning only for the first Owner's sign-in while the vault holds no owner key.

use crate::acts::{Ended, KeyClass, Rooting};
use crate::{PeoplePart, PersonId, had_seen, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_secret::PublicKey;
use core_vault::{ActId, Ancestry, SignedAct};
use std::collections::BTreeMap;

/// How the signer proves the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProvedBy {
    /// A key bound to the person, standing at the act's parents.
    Key { class: KeyClass, owner_grade: bool, limited: bool },
    /// The person's printed kit: their recovery root's authority key with the seed's second
    /// signature. It signs as an owner key (card T24).
    Kit { owner_grade: bool },
    /// Our host's key, for the first Owner's own sign-in, while the vault holds no owner key.
    FirstOwnerSignIn,
    /// A person's sign-in at a machine that holds the power to sign people in, at which their
    /// record binds an account. It counts for everything the person's Grant covers; it is never a
    /// key and never counts for owning.
    HostedSignIn,
}

/// HOW the actor of an act was proved, in the three ways a receipt names and a rule reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HowProved {
    /// A key on a device of the person's own. A passkey is such a key.
    OwnKey,
    /// The person's printed kit.
    Kit,
    /// The word of a machine: a sign-in, and nothing the person holds.
    MachineWord,
}

impl HowProved {
    /// What a receipt says of the proof. A sign-in is never called a key.
    pub fn says(self) -> &'static str {
        match self {
            HowProved::OwnKey => "proved by a key of their own",
            HowProved::Kit => "proved by their kit",
            HowProved::MachineWord => "proved by the machine's word",
        }
    }
    /// More than a sign-in: something the person holds signed, a key on a device of theirs or
    /// their kit. No other factor exists.
    pub fn more_than_a_sign_in(self) -> bool {
        self != HowProved::MachineWord
    }
}

/// The key of the Setting that lets a sign-in alone change a risky Setting, or a Setting's mark,
/// on a vault whose people are signed in by a host. RISKY, and off by default. Setting's catalogue
/// declares it; the rule that judges a Setting's change is handed its value.
pub const SIGN_IN_CHANGES_RISKY_SETTINGS: Name = Name::new("people.sign_in_changes_risky_settings");

/// The owner's addition to card T23 (1 Dec 2026), as values: on a hosted vault a change of a RISKY
/// Setting, and of the mark risky or normal, asks for more than the sign-in. Read where a
/// Setting's change is judged, for a risky key or a change of a mark, unless the Setting
/// [`SIGN_IN_CHANGES_RISKY_SETTINGS`] is on. The refusal names what lets the act through. On a
/// person's own machines (no root, or the Owner's own root) nothing is asked.
pub fn asks_more_than_a_sign_in(rooting: &Rooting, how: HowProved) -> Result<(), Refusal> {
    if matches!(rooting, Rooting::Hosted { .. }) && !how.more_than_a_sign_in() {
        return Err(Refusal::new(
            words::OWNER_KEY_ASKED,
            "a sign-in alone does not change a risky Setting or a Setting's mark on a hosted vault; the Owner's key on a device lets it through (a passkey is such a key), and so does the Setting people.sign_in_changes_risky_settings",
        ));
    }
    Ok(())
}

/// The answer: the person, and how the signer proves them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignerProves {
    pub person: PersonId,
    pub by: ProvedBy,
}

impl SignerProves {
    /// True when the proof may carry owner-grade acts, if Grant says the person is an Owner.
    pub fn owner_grade(&self) -> bool {
        match self.by {
            ProvedBy::Key { owner_grade, limited, .. } => owner_grade && !limited,
            ProvedBy::Kit { owner_grade } => owner_grade,
            ProvedBy::FirstOwnerSignIn => true,
            ProvedBy::HostedSignIn => false,
        }
    }
    /// HOW the signer proves the person: the answer a receipt and a rule read.
    pub fn how(&self) -> HowProved {
        match self.by {
            ProvedBy::Key { .. } => HowProved::OwnKey,
            ProvedBy::Kit { .. } => HowProved::Kit,
            ProvedBy::FirstOwnerSignIn | ProvedBy::HostedSignIn => HowProved::MachineWord,
        }
    }
}

/// Where the question is asked: at the parents of a signed act, or of the part as it stands (for
/// what is not an act of the log, as a project's revision).
#[derive(Clone, Copy, Debug)]
pub enum At<'a> {
    Parents { parents: &'a [ActId], ancestry: &'a Ancestry },
    Now,
}

/// The word of a machine that signs people in, WHOLE: the machine and the Gate's whole map of proved
/// ends, handed together by the one call [`SignerSeen::signing_people_in`]. No value holds the
/// machine without the ends; which of them are the actor's put-outs is People's to pick, never the
/// caller's; and the act they are asked of is the one [`SignerSeen::of`] was handed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MachinesWord<'a> {
    machine: Id,
    ends: &'a BTreeMap<ActId, Vec<Ended>>,
}

/// The signer of one act, as values: its key, whether the act shows the kit's second signature
/// ([`PeoplePart::signed_by_kit`]), where it was signed, the actor the act names, and the word of
/// a machine that may sign people in.
#[derive(Clone, Copy, Debug)]
pub struct SignerSeen<'a> {
    pub(crate) key: PublicKey,
    pub(crate) kit_second: bool,
    pub(crate) at: At<'a>,
    /// The person the act's frame names as its actor beside the signer (`ActBody::actor`). `None`:
    /// the act is its signer's own.
    pub(crate) actor: Option<PersonId>,
    /// The signed act itself: its id (over its body and its signature) is what "the put-out had
    /// seen the act" is asked of. `None`: not an act of the log ([`SignerSeen::key_now`]).
    pub(crate) act: Option<&'a SignedAct>,
    /// The machine's word, built only by [`SignerSeen::signing_people_in`]. `None`: any other
    /// signer; its word proves nobody.
    pub(crate) machines_word: Option<MachinesWord<'a>>,
}

impl<'a> SignerSeen<'a> {
    /// The signer of a signed act of any notion's kind, with the actor its frame names. No machine
    /// is taken to sign people in until [`SignerSeen::signing_people_in`] hands one, whole.
    pub fn of(part: &PeoplePart, act: &'a SignedAct, ancestry: &'a Ancestry) -> SignerSeen<'a> {
        let body = &act.body;
        SignerSeen {
            key: body.signer,
            kit_second: part.signed_by_kit(body),
            at: At::Parents { parents: &body.parents, ancestry },
            actor: body.actor.map(PersonId),
            act: Some(act),
            machines_word: None,
        }
    }
    /// The signer of a signed act read of the part AS IT STANDS, for a rule of People's own fold:
    /// the fold's caller has judged the signer's standing at the act's parents, and the rule reads
    /// the part it folds into. RIGHT ONLY WHERE THAT PART IS THE FOLD OF THE ACT'S OWN ANCESTORS (the
    /// tip, the trunk, an end's own branch): it does not ask whether the key had spoken at the act's
    /// parents, as [`SignerSeen::of`] does. Where a proved end lands on a later state the answer can
    /// only be stricter (a key removed since proves nobody), and `fold_proved_end` reads the
    /// roster's record instead. It hands no machine's word: a sign-in at a machine that signs
    /// people in is never owner grade.
    pub(crate) fn as_folded(part: &PeoplePart, act: &'a SignedAct) -> SignerSeen<'a> {
        let body = &act.body;
        SignerSeen { key: body.signer, kit_second: part.signed_by_kit(body), at: At::Now, actor: body.actor.map(PersonId), act: Some(act), machines_word: None }
    }
    /// A key as the part stands now, for what is not an act of the log: no kit, no actor named.
    pub fn key_now(key: PublicKey) -> SignerSeen<'static> {
        SignerSeen { key, kit_second: false, at: At::Now, actor: None, act: None, machines_word: None }
    }
    /// The same signer with the machine's word, in ONE call, so that no fold hands the machine and
    /// forgets the put-outs (an act and a put-out of one moment then had two answers, by the order
    /// of arrival).
    /// - `machine`: Machine's and Grant's answers: the machine whose key the signer is, when that
    ///   machine holds the power to sign people in at the act's parents. `None`: any other signer.
    /// - `ends`: the Gate's WHOLE map of the ends of People's it proved on their own branches (card
    ///   T2): each end's act and what it ended, for every person and key, also those the act had
    ///   seen. The caller filters nothing; a vault with no proved end hands its empty map. People
    ///   picks the put-outs of the actor: one that had not seen the act reaches it, so an act a
    ///   machine made for the actor at the put-out's moment, or after it, is nobody's, whichever of
    ///   the two the fold met first. An act the put-out had seen stays the actor's.
    pub fn signing_people_in(self, machine: Option<Id>, ends: &'a BTreeMap<ActId, Vec<Ended>>) -> SignerSeen<'a> {
        SignerSeen { machines_word: machine.map(|machine| MachinesWord { machine, ends }), ..self }
    }
}

/// WHOM DOES THIS SIGNER PROVE, AT THESE PARENTS. `None`: nobody, and the act counts for nothing
/// on any person's power.
///
/// - A key bound to a person who is in, standing at the parents, proves that person.
/// - A recovery root's authority key proves its person only with the kit's second signature.
///   Alone it is what the recovery box releases, and proves nobody: it enrols nothing, removes
///   nothing and gives nothing (card T24). People's own rule for the opening of a hold reads the
///   recovery root itself.
/// - A key proves its own person and no other: an act of a key that names another actor proves nobody.
/// - Our host's key proves the first Owner, while that person is in and the vault holds no owner
///   key (PE-7). Whether they are an Owner still is Grant's.
/// - A machine that holds the power to sign people in proves the actor the act names, when that
///   person is in and their record binds an account at that machine, by an act this one had seen.
///   A proved put-out of that person reaches every act it had not seen (card T2): such an act is
///   nobody's, and an act the put-out had seen stays theirs.
/// - Any other signer proves nobody: a machine without that power, a machine's act that names no
///   actor or one with no account there, a key enrolled on our host's word and not yet bound by
///   the person (PE-6), a removed key, a key of a person who is out.
pub fn whom_signer_proves(part: &PeoplePart, rooting: &Rooting, seen: &SignerSeen<'_>) -> Option<SignerProves> {
    let key = &seen.key;
    if let Some(person) = part.person_of_key(key) {
        if seen.actor.is_some_and(|actor| actor != person) {
            return None;
        }
        // At an act's parents the key must have SPOKEN for its person: the act that bound it is
        // among them. A key our host enrolled proves nobody to an act that saw only its enrolment.
        if let At::Parents { parents, ancestry } = seen.at
            && !part.spoke_at(key, parents, ancestry)
        {
            return None;
        }
        let rec = part.key_record(key);
        let owner_grade = rec.is_some_and(|r| r.owner_grade);
        let is_root = part.recovery_root_holder(key).is_some();
        let by = match (is_root, seen.kit_second) {
            (true, true) => ProvedBy::Kit { owner_grade },
            (true, false) => return None,
            (false, _) => ProvedBy::Key { class: rec.map_or(KeyClass::Device, |r| r.class), owner_grade, limited: rec.is_some_and(|r| r.limited) },
        };
        return Some(SignerProves { person, by });
    }
    if rooting.is_host(key)
        && !part.owner_key_required()
        && let Some(first) = part.first_person().filter(|p| part.is_in(p) && seen.actor.is_none_or(|actor| actor == *p))
    {
        return Some(SignerProves { person: first, by: ProvedBy::FirstOwnerSignIn });
    }
    // The machine's word: for the actor the act names, at the machine their record binds. A key the
    // roster ever held for a person is no machine's key (PE-13), whatever is handed in.
    let (actor, word) = (seen.actor?, seen.machines_word.filter(|_| part.key_record(key).is_none())?);
    let account = part.account_of(&actor).filter(|a| a.machine == word.machine && part.is_in(&actor))?;
    if let At::Parents { parents, ancestry } = seen.at {
        // Card T2: the binding is among the act's ancestors, and every proved put-out of the actor
        // (held in the part, or picked from the Gate's map of proved ends) has the act among its own. An end reaches
        // every act the END had not seen; one the binding itself had seen ended an earlier standing.
        let (bound, act) = (account.by.filter(|bound| had_seen(bound, parents, ancestry))?, seen.act?.id());
        let reached = |end: &ActId| !ancestry.is_ancestor(end, &bound) && ancestry.reaches(end, &act);
        let put_outs = word.ends.iter().filter(|(_, ended)| ended.contains(&Ended::Person(actor))).map(|(end, _)| end);
        if part.erased_by(&actor).iter().chain(put_outs).any(reached) {
            return None;
        }
    }
    Some(SignerProves { person: actor, by: ProvedBy::HostedSignIn })
}
