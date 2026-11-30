//! The moves of an owner's key and of the way back in (step 3, 1.6 "an owner's key"; 1.4 "the
//! way back in"). Each is a signed act: a move gives the act's draft, checked against the part
//! as far as People can before signing; the rule in [`crate::acts`] is the judgement.
//!
//! The way back in (DESIGN.md 3.1, "Kept from the accepted pages"; ARCH-0096 1.4):
//! - another key of theirs vouches: [`enrol_key`], signed by that key, no wait;
//! - the printed kit: [`enrol_key`] signed by the recovery root's key, no wait;
//! - sign-in and recovery PIN: [`start_way_back_by_sign_in`], signed by the recovery root's key as
//!   the recovery box releases it; the owner-grade change waits. What the Gate must wire for it
//!   is in [`WayBackStart`].
//!
//! There is no other way: our host's key enrols no owner key once the vault has held one, and no
//! move here takes our host's word for an owner-grade change (VA-4, VA-7: no staff override).

use crate::acts::{
    ActDraft, HumanBinding, KIND_HUMAN_BINDING, KIND_KEY_ENROLLED, KIND_KEY_REMOVED, KIND_RECOVERY_ROOT_SET, KIND_SIGN_IN_SWITCH,
    KIND_WAY_BACK_CANCELLED, KIND_WAY_BACK_HELD, KIND_WAY_BACK_LANDED, KeyClass, KeyEnrolment, KeyRemoval, KeyState,
    RecoveryRootSet, SignInSwitch, WAY_BACK_LIFE, WayBackAnswer, WayBackHeld, WayBackMove, WayBackState,
};
use crate::{PeoplePart, PersonId, words};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_rows::scope::Moment;
use core_secret::{PublicKey, Signature};
use core_vault::ActId;

fn fresh(part: &PeoplePart, key: &PublicKey) -> Result<(), Refusal> {
    if part.key_record(key).is_some() || part.person_of_key(key).is_some() {
        return Err(Refusal::new(words::KEY_NOT_FRESH, "this key was enrolled before; a key is never enrolled twice"));
    }
    Ok(())
}

fn person_in(part: &PeoplePart, person: &PersonId) -> Result<(), Refusal> {
    if part.is_in(person) { Ok(()) } else { Err(Refusal::new(words::PERSON_NOT_IN, "the person is not in")) }
}

/// Enrol a key for a person. The Gate has it signed by what vouches: a key of theirs, their
/// recovery root's key (the kit), our host (while the account vouches), or, for a person who
/// holds no key yet, a holder of the power to add people.
pub fn enrol_key(part: &PeoplePart, person: PersonId, key: PublicKey, class: KeyClass, possession: Option<Signature>) -> Result<ActDraft, Refusal> {
    person_in(part, &person)?;
    fresh(part, &key)?;
    Ok(ActDraft::of(KIND_KEY_ENROLLED, &KeyEnrolment { person, key, class, possession }))
}

/// The person's own human binding of a key our host enrolled, signed by that key (PE-6).
pub fn bind_own_key(part: &PeoplePart, person: PersonId, key: PublicKey) -> Result<ActDraft, Refusal> {
    match part.key_record(&key) {
        Some(r) if r.person == person && r.state == KeyState::Enrolled => {
            Ok(ActDraft::of(KIND_HUMAN_BINDING, &HumanBinding { person, key }))
        }
        _ => Err(Refusal::new(words::KEY_NOT_LIVE, "the key is not enrolled and waiting for its binding")),
    }
}

/// The draft of a person's own binding for a key that the same commit enrols (start B's first
/// owner key), before the part holds it.
pub fn binding_draft(person: PersonId, key: PublicKey) -> ActDraft {
    ActDraft::of(KIND_HUMAN_BINDING, &HumanBinding { person, key })
}

/// Remove a key, by a key that still stands (step 3, 1.6, last row).
pub fn remove_key(part: &PeoplePart, person: PersonId, key: PublicKey) -> Result<ActDraft, Refusal> {
    match part.key_record(&key) {
        Some(r) if r.person == person && r.state != KeyState::Without => Ok(ActDraft::of(KIND_KEY_REMOVED, &KeyRemoval { person, key })),
        _ => Err(Refusal::new(words::KEY_NOT_LIVE, "the key is not live for this person")),
    }
}

/// Reset a person's passkeys: one removal for each passkey they hold, for ONE commit. Each is
/// signed by a live key of theirs that is no passkey's (PE-10), so the fold judges the signer's
/// proof again in the commit that removes them; what a removed passkey vouched for by a step-up
/// ends with it, because the key no longer stands (VA-11).
pub fn reset_passkeys(part: &PeoplePart, person: PersonId) -> Result<Vec<ActDraft>, Refusal> {
    person_in(part, &person)?;
    let live = |r: &crate::acts::KeyRecord| r.person == person && r.class == KeyClass::Passkey && r.state != KeyState::Without;
    Ok(part.roster.iter().filter(|(_, r)| live(r)).map(|(key, _)| ActDraft::of(KIND_KEY_REMOVED, &KeyRemoval { person, key: *key })).collect())
}

/// Set the person's recovery root, signed by a key of theirs (the vault's first owner key does it
/// in the commit that makes it, PE-8), or by the kit when it is issued again. It names both public
/// keys of the root (card T24): `root`, the authority key, which the recovery box also holds, and
/// `anchor`, made from the kit's seed alone.
pub fn set_recovery_root_keys(
    part: &PeoplePart,
    person: PersonId,
    root: PublicKey,
    anchor: Option<PublicKey>,
    possession: Option<Signature>,
) -> Result<ActDraft, Refusal> {
    person_in(part, &person)?;
    fresh(part, &root)?;
    if let Some(anchor) = &anchor {
        fresh(part, anchor)?;
    }
    Ok(ActDraft::of(KIND_RECOVERY_ROOT_SET, &RecoveryRootSet { person, root, possession, anchor }))
}

// TRIAL[join-T24-anchor]: the Gate's rooting and its `people.set_recovery_root` hand one key; this form goes when they hand the anchor too.
pub fn set_recovery_root(part: &PeoplePart, person: PersonId, root: PublicKey, possession: Option<Signature>) -> Result<ActDraft, Refusal> {
    set_recovery_root_keys(part, person, root, None, possession)
}

/// "Switch back to web sign-in", signed by an owner key. It speaks for the owner keys it saw: all
/// that the roster holds now.
pub fn switch_back_to_sign_in(part: &PeoplePart) -> ActDraft {
    let saw: Vec<PublicKey> = part.roster.iter().filter(|(_, r)| r.owner_grade).map(|(k, _)| *k).collect();
    ActDraft::of(KIND_SIGN_IN_SWITCH, &SignInSwitch { saw })
}

/// What starting the way back in by sign-in gives, and what the Gate must wire around it:
/// - `act`: signed by the person's recovery root key as the recovery box releases it after the
///   sign-in and the recovery PIN; folded at once, it holds the enrolment and the removals;
/// - `due`: the Gate of the settling machine writes a due row of Schedule at this moment; when it
///   fires, `tick` calls [`land_way_back`] and appends the landing in one commit (step 3 1.4, "the
///   wait ends"). At wait 0 `due` is the hold's own stamp and the landing goes into the commit
///   that opens the hold;
/// - `ask`: the keys of the person that may cancel (VA-5). The Gate opens a Check-in ask to
///   them; an answer "cancel" is the act of [`cancel_way_back`], signed by one of them;
/// - the data opening at once is Secret's (the box releases the data key's seed at once).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WayBackStart {
    pub act: ActDraft,
    pub due: Moment,
    pub ask: Vec<PublicKey>,
}

/// What the opener of a hold asks for: the new key with its proof of possession, and the lost
/// keys to remove, as one attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WayBackAsk {
    pub person: PersonId,
    pub new_key: PublicKey,
    pub class: KeyClass,
    pub possession: Signature,
    pub remove: Vec<PublicKey>,
}

/// Start the way back in by sign-in and recovery PIN: open a hold (card T24). Refused when the
/// person has no recovery root: then this way does not exist, and nothing weaker takes its place
/// (VA-4). `now` is the stamp the Gate gives the hold; `wait` is the recovery wait in force at
/// the hold's parents ([`crate::acts::RECOVERY_WAIT`]); `settles` is the machine whose Gate
/// makes the hold: only its landing counts.
pub fn open_hold(part: &PeoplePart, ask: WayBackAsk, now: Moment, wait: u64, settles: Id) -> Result<WayBackStart, Refusal> {
    hold_start(part, ask, now, wait, Some(settles))
}

// TRIAL[join-T24-settles]: the Gate's `people.start_way_back` names no settling machine yet; this form goes when it calls `open_hold` with its machine.
#[allow(clippy::too_many_arguments)]
pub fn start_way_back_by_sign_in(
    part: &PeoplePart,
    person: PersonId,
    new_key: PublicKey,
    class: KeyClass,
    possession: Signature,
    remove: Vec<PublicKey>,
    now: Moment,
    wait: u64,
) -> Result<WayBackStart, Refusal> {
    hold_start(part, WayBackAsk { person, new_key, class, possession, remove }, now, wait, None)
}

fn hold_start(part: &PeoplePart, ask: WayBackAsk, now: Moment, wait: u64, settles: Option<Id>) -> Result<WayBackStart, Refusal> {
    let WayBackAsk { person, new_key, class, possession, remove } = ask;
    person_in(part, &person)?;
    if part.recovery_root_of(&person).is_none() {
        return Err(Refusal::new(words::NO_RECOVERY_ROOT, "the person has no recovery root, so there is no way back by sign-in"));
    }
    fresh(part, &new_key)?;
    WAY_BACK_LIFE.go(WayBackState::Rooted, WayBackMove::Start, WayBackState::Waiting)?;
    let due = Moment(now.0.saturating_add(wait));
    let act = ActDraft::of(KIND_WAY_BACK_HELD, &WayBackHeld { person, new_key, class, possession, remove, ends_at: due, settles });
    let root = part.recovery_root_of(&person);
    let ask = part.keys_of(&person).into_iter().filter(|k| Some(*k) != root).collect();
    Ok(WayBackStart { act, due, ask })
}

/// Cancel a wait, by any other key of the person or the kit (VA-5).
pub fn cancel_way_back(part: &PeoplePart, hold: ActId) -> Result<ActDraft, Refusal> {
    let state = part.hold(&hold).map_or(WayBackState::Rooted, |h| h.state);
    WAY_BACK_LIFE.go(state, WayBackMove::Cancel, WayBackState::Cancelled)?;
    Ok(ActDraft::of(KIND_WAY_BACK_CANCELLED, &WayBackAnswer { hold }))
}

/// Land a wait whose end has passed, at `tick`: the settling machine signs it, and only while it
/// holds no cancel (a cancel that reached it is final, VA-5).
pub fn land_way_back(part: &PeoplePart, hold: ActId, now: Moment) -> Result<ActDraft, Refusal> {
    let h = part.hold(&hold).ok_or_else(|| Refusal::new(words::HOLD_NOT_WAITING, "no such wait"))?;
    if !h.cancels.is_empty() {
        return Err(Refusal::new(words::HOLD_NOT_WAITING, "the wait was cancelled; a cancel is final"));
    }
    if now < h.ends_at {
        return Err(Refusal::new(words::WAIT_NOT_OVER, "the wait has not ended"));
    }
    WAY_BACK_LIFE.go(h.state, WayBackMove::WaitEnds, WayBackState::Landed)?;
    Ok(ActDraft::of(KIND_WAY_BACK_LANDED, &WayBackAnswer { hold }))
}
