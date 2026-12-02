// PORTED FROM crates/oneiron/src/channel_identity/assignment.rs @ fc850abbb26
// (with transition.rs law K and the rule of assignment/delete.rs that an erased row routes nothing)
//! An address is given once: one live holder for an address on a platform, and a released address of the
//! vault's own is given to nobody else inside its hold (CHID-I2).
//!
//! The old private tables (the slot, the erased marks, the re-keys behind a process lock) become the unique key
//! of `identity.address` and its state; what is left is the rule over the rows the spine reads at that key.

use crate::address_form::AddressKey;
use crate::address_life::{AddressLife, AddressState};

/// One row that names an address key, as the spine read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyHolder<I> {
    pub id: I,
    pub life: AddressLife,
    /// The row was erased and stays marked, so that a replay cannot bring it back.
    pub erased: bool,
}

/// Why an address cannot be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignmentRefusal {
    /// Another row holds the address.
    HeldByAnother,
    /// The address of the vault's own was released and is held back from everyone else until its hold ends.
    HeldBack,
    /// Another address's alias routes this address.
    AliasOfAnother,
    /// A stored row's key moved (law K).
    KeyMoved,
}

impl AssignmentRefusal {
    /// The word the refusal is told by.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::HeldByAnother => "identity.address_held",
            Self::HeldBack => "identity.held_back",
            Self::AliasOfAnother => "identity.address_is_an_alias",
            Self::KeyMoved => "identity.address_key_moved",
        }
    }
}

/// Whether a row still holds its address at `at`.
///
/// An address of the vault's own holds it through every state until its hold ends (an erased one too: its
/// erase does not end the hold). A delegated account holds nothing once it is released: the address was never
/// the vault's to hold back, and the owner may bind it again at once.
#[must_use]
pub const fn holds_key(life: &AddressLife, at: u64) -> bool {
    if !life.shape.is_vault_held() {
        return matches!(life.state, AddressState::Requested | AddressState::Pending(_) | AddressState::Active);
    }
    match life.state {
        AddressState::HeldBack { until } | AddressState::Ended { held_back_until: Some(until) } => at < until,
        _ => true,
    }
}

/// Whether `claimant` may hold the address that `holders` name at `at`.
///
/// `alias_of_another` is the spine's reading of the alias rows: another address's alias routes this one.
///
/// # Errors
/// [`AssignmentRefusal::HeldBack`] when a released address of the vault's own is inside its hold,
/// [`AssignmentRefusal::HeldByAnother`] when another row holds it, [`AssignmentRefusal::AliasOfAnother`].
pub fn check_claim<I: PartialEq>(
    claimant: &I,
    claimant_life: &AddressLife,
    holders: &[KeyHolder<I>],
    alias_of_another: bool,
    at: u64,
) -> Result<(), AssignmentRefusal> {
    if !holds_key(claimant_life, at) {
        return Ok(());
    }
    for holder in holders.iter().filter(|holder| holder.id != *claimant && holds_key(&holder.life, at)) {
        let retiring = matches!(
            holder.life.state,
            AddressState::Released | AddressState::HeldBack { .. } | AddressState::Ended { .. }
        );
        if holder.life.shape.is_vault_held() && (retiring || holder.erased) {
            return Err(AssignmentRefusal::HeldBack);
        }
        return Err(AssignmentRefusal::HeldByAnother);
    }
    if alias_of_another {
        return Err(AssignmentRefusal::AliasOfAnother);
    }
    Ok(())
}

/// Law K: a stored row's key does not move across a step.
///
/// # Errors
/// [`AssignmentRefusal::KeyMoved`].
pub fn check_key_kept(prior: &AddressKey, next: &AddressKey) -> Result<(), AssignmentRefusal> {
    if prior == next { Ok(()) } else { Err(AssignmentRefusal::KeyMoved) }
}

/// Which row a message arriving for an address goes to: the current holder, or the last retiring delegated
/// predecessor.
///
/// An erased holder routes nothing: not to itself and not to a retiring predecessor (FIX 5990). A holder that is
/// live, rotating, released or held back takes it. Else a delegated predecessor that is released takes it, so a
/// pending holder does not hide what is still on its way to the one before. Else the holder, whatever its state
/// (the caller reads its [`AddressLife::inbound`]).
#[must_use]
pub fn route_inbound<I: Copy>(holder: Option<&KeyHolder<I>>, predecessor: Option<&KeyHolder<I>>) -> Option<I> {
    if holder.is_some_and(|holder| holder.erased) {
        return None;
    }
    if let Some(holder) = holder
        && matches!(
            holder.life.state,
            AddressState::Active | AddressState::Rotating | AddressState::Released | AddressState::HeldBack { .. }
        )
    {
        return Some(holder.id);
    }
    if let Some(predecessor) = predecessor
        && !predecessor.life.shape.is_vault_held()
        && predecessor.life.state == AddressState::Released
    {
        return Some(predecessor.id);
    }
    holder.map(|holder| holder.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::address_life::{AddressShape, FulfilmentLane};

    fn life(shape: AddressShape, state: AddressState) -> AddressLife {
        AddressLife { shape, state, changed_at: 0 }
    }

    fn holder(id: u8, shape: AddressShape, state: AddressState) -> KeyHolder<u8> {
        KeyHolder { id, life: life(shape, state), erased: false }
    }

    const NEW: AddressState = AddressState::Requested;

    #[test]
    fn one_live_holder_for_an_address() {
        let live = [holder(1, AddressShape::OwnAddress, AddressState::Active)];
        let claim = life(AddressShape::OwnAddress, NEW);
        assert_eq!(check_claim(&2, &claim, &live, false, 0), Err(AssignmentRefusal::HeldByAnother));
        assert_eq!(check_claim(&1, &claim, &live, false, 0), Ok(()), "a row is never its own holder");
        assert_eq!(check_claim(&2, &claim, &[], true, 0), Err(AssignmentRefusal::AliasOfAnother));
    }

    #[test]
    fn a_released_address_of_the_vaults_own_is_held_back_inside_its_hold_and_free_after_it() {
        let held = [holder(1, AddressShape::OwnAddress, AddressState::HeldBack { until: 100 })];
        let claim = life(AddressShape::OwnAddress, NEW);
        assert_eq!(check_claim(&2, &claim, &held, false, 99), Err(AssignmentRefusal::HeldBack));
        assert_eq!(check_claim(&2, &claim, &held, false, 100), Ok(()));
        // Ending the row does not shorten the hold.
        let ended = [holder(1, AddressShape::OwnAddress, AddressState::Ended { held_back_until: Some(100) })];
        assert_eq!(check_claim(&2, &claim, &ended, false, 99), Err(AssignmentRefusal::HeldBack));
        let released = [holder(1, AddressShape::OwnAddress, AddressState::Released)];
        assert_eq!(check_claim(&2, &claim, &released, false, u64::MAX), Err(AssignmentRefusal::HeldBack));
    }

    #[test]
    fn an_erased_address_of_the_vaults_own_still_holds_and_routes_nothing() {
        let erased = KeyHolder { erased: true, ..holder(1, AddressShape::OwnAddress, AddressState::Active) };
        let claim = life(AddressShape::OwnAddress, NEW);
        assert_eq!(check_claim(&2, &claim, &[erased], false, 0), Err(AssignmentRefusal::HeldBack));
        let predecessor = holder(3, AddressShape::Delegated, AddressState::Released);
        assert_eq!(route_inbound(Some(&erased), Some(&predecessor)), None, "FIX 5990");
    }

    #[test]
    fn a_released_delegated_account_frees_its_address_at_once() {
        for state in [AddressState::Released, AddressState::Ended { held_back_until: None }] {
            let gone = [holder(1, AddressShape::Delegated, state)];
            assert_eq!(check_claim(&2, &life(AddressShape::Delegated, NEW), &gone, false, 0), Ok(()));
        }
        // A claimant that would hold nothing conflicts with nothing.
        let live = [holder(1, AddressShape::OwnAddress, AddressState::Active)];
        let retired = life(AddressShape::Delegated, AddressState::Released);
        assert_eq!(check_claim(&2, &retired, &live, false, 0), Ok(()));
    }

    #[test]
    fn a_pending_holder_does_not_hide_what_is_on_its_way_to_a_retiring_delegated_one() {
        let pending = holder(2, AddressShape::Delegated, AddressState::Pending(FulfilmentLane::Api));
        let before = holder(1, AddressShape::Delegated, AddressState::Released);
        assert_eq!(route_inbound(Some(&pending), Some(&before)), Some(1));
        let active = holder(2, AddressShape::Delegated, AddressState::Active);
        assert_eq!(route_inbound(Some(&active), Some(&before)), Some(2));
        let own_before = holder(1, AddressShape::OwnAddress, AddressState::Released);
        assert_eq!(route_inbound(Some(&pending), Some(&own_before)), Some(2));
        assert_eq!(route_inbound::<u8>(None, None), None);
    }

    #[test]
    fn a_stored_rows_key_does_not_move() {
        let key = AddressKey::of("email", "a@example.com");
        assert_eq!(check_key_kept(&key, &AddressKey::of("EMAIL", "A@example.com")), Ok(()));
        assert_eq!(check_key_kept(&key, &AddressKey::of("email", "b@example.com")), Err(AssignmentRefusal::KeyMoved));
    }
}
