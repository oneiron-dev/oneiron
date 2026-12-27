//! People's share of the first commit and of the three starts (step 2, 4.5; step 3, 1.4 "From
//! nothing to a root"), and People's share of the check that one way to own the vault remains.
//!
//! - The first commit, the same in all three: the first person, a row signed by nobody
//!   ([`crate::person::first_person`]).
//! - Start A, the owner's own machine: in the rooting commit the owner's key, which roots the
//!   vault, signs the admission of the rows, enrols itself for the first person (bound in the
//!   same write) and sets the first recovery root ([`root_self_hosted`]).
//! - Start B, our host: our host's key signs the admission; the first person holds no key and
//!   proves by sign-in ([`root_hosted`]). The first owner key later takes the host's enrolment,
//!   the person's own binding and the recovery root, in one commit ([`enrol_key`],
//!   [`crate::keys::binding_draft`], [`set_recovery_root_keys`]).
//! - Start C, no root: the first commit alone; the part is made from rows
//!   ([`crate::person::part_from_rows`]) and the one owner proves as this host proves its owner.
// CHOICE[C49]: three starts, one with no root yet; the rooting is one commit, signed acts for the rows it holds.

use crate::acts::{ActDraft, KeyClass, Rooting};
use crate::keys::{enrol_key, set_recovery_root_keys, set_recovery_root_unheld_anchor_for_tests};
use crate::person::rooting_admissions;
use crate::{PeoplePart, PersonId, words};
use core_base::register::Refusal;
use core_secret::{PublicKey, Signature};

/// The acts of People in start A's rooting commit, in the order the Gate folds them. Every one is
/// signed by `owner_key`, the key that roots the vault. `rows` is the part the rows gave
/// ([`crate::person::part_from_rows`]); the Gate folds the acts into an EMPTY part, because from
/// the rooting on the part is the log's (VA-12). The Gate hands `person_is_owner` for the first
/// person from Grant's default Grants of the same commit.
/// `kit_second` is the second public key of the recovery root, made from the kit's seed alone
/// (card T24): the root names both keys.
pub fn root_self_hosted_with_kit(
    rows: &PeoplePart,
    owner_key: PublicKey,
    recovery_root: PublicKey,
    kit_second: PublicKey,
    root_possession: Signature,
) -> Result<Vec<ActDraft>, Refusal> {
    let first = rows.first_person().ok_or_else(|| Refusal::new(words::PERSON_UNKNOWN, "the first commit wrote no first person"))?;
    let mut acts = rooting_admissions(rows);
    acts.push(enrol_key(rows, first, owner_key, KeyClass::Device, None)?);
    acts.push(set_recovery_root_keys(rows, first, recovery_root, Some(kit_second), Some(root_possession))?);
    Ok(acts)
}

/// The one-key form of [`root_self_hosted_with_kit`]. The root it sets names a second key that
/// nobody holds, so it has NO kit ([`set_recovery_root_unheld_anchor_for_tests`]).
// TRIAL[join-T24-anchor]: the Gate's rooting (`open/rooting.rs`) still calls this form with one key, and every rooted vault of the Gate's tests comes through it. It moves to `root_self_hosted_with_kit` with the kit's second key; then this form refuses, as `keys::set_recovery_root` does.
pub fn root_self_hosted(rows: &PeoplePart, owner_key: PublicKey, recovery_root: PublicKey, root_possession: Signature) -> Result<Vec<ActDraft>, Refusal> {
    let first = rows.first_person().ok_or_else(|| Refusal::new(words::PERSON_UNKNOWN, "the first commit wrote no first person"))?;
    let mut acts = rooting_admissions(rows);
    acts.push(enrol_key(rows, first, owner_key, KeyClass::Device, None)?);
    acts.push(set_recovery_root_unheld_anchor_for_tests(rows, first, recovery_root, Some(root_possession))?);
    Ok(acts)
}

/// The acts of People in start B's rooting commit: the admission of the rows, signed by our
/// host's key, folded into an empty part as in start A. No binding of a person to a key: the
/// first person holds none yet.
pub fn root_hosted(rows: &PeoplePart) -> Result<Vec<ActDraft>, Refusal> {
    if rows.first_person().is_none() {
        return Err(Refusal::new(words::PERSON_UNKNOWN, "the first commit wrote no first person"));
    }
    Ok(rooting_admissions(rows))
}

/// Keep the delete alternative visible even when the guard holds a removal for review.
pub const LOCK_OUT_WAY: &str = "to end the vault, delete the vault instead";

/// The Gate supplies the decision at the removal's parents, not a setting at the new tip.
pub fn check_commit_with_lockout_override(
    after: &PeoplePart,
    rooting: &Rooting,
    owners: &[PersonId],
    allow_no_owner: bool,
) -> Result<(), Refusal> {
    if allow_no_owner && !owners.iter().any(|o| after.is_in(o)) {
        return Ok(());
    }
    check_commit(after, rooting, owners)
}

/// People's share of the check of step 2's choice 19, run by the Gate in the commit of every
/// change of keys, owners or recovery, over the part as it stands after the commit (VA-3).
/// `owners` is Grant's list of the vault's Owners after the commit: People cannot tell who is one.
///
/// It checks: an Owner is in (with Grant's list; GR-5 itself is Grant's); one of them still has
/// a way to own the vault; and once an owner key stands, a recovery root stands too (PE-8).
/// "One way to open the vault remains" is Secret's half (the data key's wraps), not checked here
/// (TRIAL[people-14]).
///
/// This is the strict check. A reviewed removal of the last Owner goes through
/// [`check_commit_with_lockout_override`]; a surviving Owner still needs a way back in.
// CHOICE[C25]: the Gate checks in the commit that a way to own remains; this is People's share of that check.
// TRIAL[people-21]: removing start A's owner key, which is the root, ends only the binding (ARCH-0043 #owner-enrol); no check here, and the lost device keeps the root.
pub fn check_commit(after: &PeoplePart, rooting: &Rooting, owners: &[PersonId]) -> Result<(), Refusal> {
    let owners_in: Vec<&PersonId> = owners.iter().filter(|o| after.is_in(o)).collect();
    if owners_in.is_empty() {
        return Err(Refusal::new(words::NO_OWNER_IN, format!("after this change the vault would have no Owner in; {LOCK_OUT_WAY}")));
    }
    if !owners_in.iter().any(|o| after.has_way_to_own(o, rooting)) {
        return Err(Refusal::new(words::NO_WAY_TO_OWN, format!("after this change no Owner of the vault would have a way back in; {LOCK_OUT_WAY}")));
    }
    if after.owner_key_required() && !owners_in.iter().any(|o| after.recovery_root_of(o).is_some()) {
        return Err(Refusal::new(words::RECOVERY_ROOT_MISSING, format!("an owner key stands and no recovery root does, so a lost key would leave no way back in; set a recovery root first")));
    }
    Ok(())
}
