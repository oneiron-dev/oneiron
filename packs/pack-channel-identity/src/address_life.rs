// PORTED FROM crates/oneiron/src/channel_identity/lifecycle.rs @ fc850abbb26
// (with the rules of channel_identity/record.rs `step_edge` and `validate`, transition.rs laws B and K,
// binding.rs `ChannelIdentityFulfillment`, auth_mode.rs, custody.rs `inbound` / `holds_outbound_capability` /
// `required_auth_mode`, and crates/oneiron-authority/src/channel_identity_shape.rs)
//! The two lives of an address, as one state table.
//!
//! An address of the vault's own goes requested, pending, active, rotating, released, held back, ended. An
//! account of the owner's under a login he gave (delegated) goes requested, pending, active, released, ended:
//! it has no rotate and no hold, because the vault neither mints nor holds back an account it does not own
//! (CHID-I3). A step is taken only along an edge of the table; the moment of a step never goes back; the length
//! of the hold is handed in from the Setting `identity.release.hold` when the step is taken.

use serde::{Deserialize, Serialize};

/// The four shapes of an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AddressShape {
    /// An address of the agent's own.
    OwnAddress,
    /// A handle of its own.
    OwnHandle,
    /// A name inside a shared presence.
    SharedPresence,
    /// The owner's own account under a login he gave.
    Delegated,
}

impl AddressShape {
    /// Whether the vault itself holds the account (every shape but [`Self::Delegated`]).
    #[must_use]
    pub const fn is_vault_held(self) -> bool {
        !matches!(self, Self::Delegated)
    }

    /// The shape's word.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::OwnAddress => "own_address",
            Self::OwnHandle => "own_handle",
            Self::SharedPresence => "shared_presence",
            Self::Delegated => "delegated",
        }
    }
}

/// How a pending address is being made ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FulfilmentLane {
    /// The provider's answer.
    Api,
    /// A person does it by hand.
    Manual,
    /// A person reviews it.
    Review,
}

/// How the account is reached: names a mechanism, never holds a credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AuthMode {
    /// Inside the vault, with no outside login.
    Local,
    /// A provider's key the host keeps.
    ApiKey,
    /// A login the owner gave.
    OAuth,
}

/// The state of an address. Each state carries what it means: a pending row names its lane, a held-back row
/// the moment its hold ends; an ended row keeps that moment, so the end of the hold is still read after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AddressState {
    Requested,
    Pending(FulfilmentLane),
    Active,
    Rotating,
    Released,
    HeldBack { until: u64 },
    Ended { held_back_until: Option<u64> },
}

impl AddressState {
    /// The state's word, as the receipts end.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Pending(_) => "pending",
            Self::Active => "active",
            Self::Rotating => "rotating",
            Self::Released => "released",
            Self::HeldBack { .. } => "held_back",
            Self::Ended { .. } => "ended",
        }
    }
}

/// One step a caller asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AddressStep {
    /// Wait for the address on `lane`.
    Bind(FulfilmentLane),
    /// The provider (or a person) finished: the address is live.
    Fulfil,
    /// A new account behind a live address. The vault's own only.
    Rotate,
    /// Stop sending; what arrives is still routed.
    Release,
    /// Hold a released address back from everyone else until `until`. The vault's own only.
    HoldBack { until: u64 },
    /// Close the address out.
    End,
}

impl AddressStep {
    /// Whether this step says a delegated login is still live (a bind, a fulfil): the spine proves the login in
    /// custody before it takes one. Release and end do not, so a revoked login can always be closed out.
    #[must_use]
    pub const fn asserts_live_login(self) -> bool {
        matches!(self, Self::Bind(_) | Self::Fulfil)
    }
}

/// The bounds of a hold, read from the Setting when the step is taken: the shortest and, when one is set, the
/// longest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HoldWindow {
    pub min_secs: u64,
    pub max_secs: Option<u64>,
}

/// Why a step or a stored address is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifeRefusal {
    /// The step is not on this state's table.
    NotOnTable,
    /// A rotate or a hold of a delegated account: the vault neither mints nor holds back what it does not own.
    NotForDelegated,
    /// The moment of the step is before the address's last change.
    StepBeforeLastChange,
    /// The hold ends before its shortest length.
    HoldShorterThanSetting,
    /// The hold ends past its longest length.
    HoldLongerThanSetting,
    /// The moment and the hold overflow.
    HoldOverflows,
    /// A delegated account is born requested; every later state is a step from a row that exists.
    DelegatedBornPastRequested,
    /// A stored delegated row in a state it has no spelling for, or with the wrong auth mode.
    StoredOutOfForm,
}

impl LifeRefusal {
    /// The word the refusal is told by.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::NotOnTable => "identity.step_not_on_table",
            Self::NotForDelegated => "identity.not_for_a_delegated_account",
            Self::StepBeforeLastChange => "identity.step_before_last_change",
            Self::HoldShorterThanSetting => "identity.hold_shorter_than_setting",
            Self::HoldLongerThanSetting => "identity.hold_longer_than_setting",
            Self::HoldOverflows => "identity.hold_overflows",
            Self::DelegatedBornPastRequested => "identity.delegated_born_past_requested",
            Self::StoredOutOfForm => "identity.stored_out_of_form",
        }
    }
}

/// What a message arriving now can do for an address in this state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Inbound {
    /// Delivered.
    Deliver,
    /// Delivered: the address is released or held back, and what arrives is still routed.
    DeliverRetiring,
    /// Closed out.
    Closed,
    /// Not live yet.
    NotYetRoutable,
}

/// The life of one address: its shape, its state and the moment of its last change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AddressLife {
    pub shape: AddressShape,
    pub state: AddressState,
    pub changed_at: u64,
}

/// The moment a hold of `hold_secs` taken at `at` ends.
///
/// # Errors
/// [`LifeRefusal::HoldOverflows`].
pub fn hold_until(at: u64, hold_secs: u64) -> Result<u64, LifeRefusal> {
    at.checked_add(hold_secs).ok_or(LifeRefusal::HoldOverflows)
}

/// The auth mode a shape must carry, when it must carry one: a delegated account is reached by its login.
#[must_use]
pub const fn required_auth_mode(shape: AddressShape) -> Option<AuthMode> {
    match shape {
        AddressShape::Delegated => Some(AuthMode::OAuth),
        _ => None,
    }
}

impl AddressLife {
    /// A newly requested address.
    #[must_use]
    pub const fn requested(shape: AddressShape, at: u64) -> Self {
        Self { shape, state: AddressState::Requested, changed_at: at }
    }

    /// The check of a born row (law B): a delegated account is born requested; an address of the vault's own
    /// may be born in a later state (a home address inside the vault is born active).
    ///
    /// # Errors
    /// [`LifeRefusal::DelegatedBornPastRequested`], or as [`Self::check_stored`].
    pub fn check_birth(&self, auth: AuthMode) -> Result<(), LifeRefusal> {
        self.check_stored(auth)?;
        if !self.shape.is_vault_held() && self.state != AddressState::Requested {
            return Err(LifeRefusal::DelegatedBornPastRequested);
        }
        Ok(())
    }

    /// The check of a stored or arrived row: a delegated account is never rotating or held back, and is reached
    /// by its login.
    ///
    /// # Errors
    /// [`LifeRefusal::StoredOutOfForm`].
    pub fn check_stored(&self, auth: AuthMode) -> Result<(), LifeRefusal> {
        let delegated = !self.shape.is_vault_held();
        let no_spelling = matches!(
            self.state,
            AddressState::Rotating | AddressState::HeldBack { .. } | AddressState::Ended { held_back_until: Some(_) }
        );
        let wrong_auth = required_auth_mode(self.shape).is_some_and(|required| required != auth);
        if (delegated && no_spelling) || wrong_auth {
            return Err(LifeRefusal::StoredOutOfForm);
        }
        Ok(())
    }

    /// Takes `step` at `at`, a hold bounded by `window` (from `identity.release.hold`).
    ///
    /// # Errors
    /// [`LifeRefusal::StepBeforeLastChange`], [`LifeRefusal::NotForDelegated`], [`LifeRefusal::NotOnTable`], and
    /// for a hold [`LifeRefusal::HoldShorterThanSetting`], [`LifeRefusal::HoldLongerThanSetting`] or
    /// [`LifeRefusal::HoldOverflows`].
    pub fn step(&self, step: AddressStep, at: u64, window: HoldWindow) -> Result<Self, LifeRefusal> {
        if at < self.changed_at {
            return Err(LifeRefusal::StepBeforeLastChange);
        }
        let state = if self.shape.is_vault_held() {
            step_vault_held(self.state, step, at, window)?
        } else {
            step_delegated(self.state, step)?
        };
        Ok(Self { shape: self.shape, state, changed_at: at })
    }

    /// Whether a row in this state says a delegated login is still live (requested, pending, active): the spine
    /// proves the login in custody before it stores such a row (the old law C). False once the row is retiring,
    /// which is when the login may no longer be provable and must not be required.
    #[must_use]
    pub const fn asserts_live_login(&self) -> bool {
        !self.shape.is_vault_held()
            && matches!(self.state, AddressState::Requested | AddressState::Pending(_) | AddressState::Active)
    }

    /// What a message arriving now can do for this address.
    #[must_use]
    pub const fn inbound(&self) -> Inbound {
        match self.state {
            AddressState::Active | AddressState::Rotating => Inbound::Deliver,
            AddressState::Released | AddressState::HeldBack { .. } => Inbound::DeliverRetiring,
            AddressState::Ended { .. } => Inbound::Closed,
            AddressState::Requested | AddressState::Pending(_) => Inbound::NotYetRoutable,
        }
    }

    /// Whether the address may carry a send: only when active, and for a delegated account only while its
    /// login covers a send (`login_covers_send`, the spine's reading of the login in custody).
    #[must_use]
    pub const fn may_send(&self, login_covers_send: bool) -> bool {
        matches!(self.state, AddressState::Active) && (self.shape.is_vault_held() || login_covers_send)
    }
}

fn step_vault_held(
    state: AddressState,
    step: AddressStep,
    at: u64,
    window: HoldWindow,
) -> Result<AddressState, LifeRefusal> {
    use AddressState as S;
    use AddressStep as E;
    match (state, step) {
        (S::Requested, E::Bind(lane)) => Ok(S::Pending(lane)),
        (S::Pending(_) | S::Rotating, E::Fulfil) => Ok(S::Active),
        (S::Active, E::Rotate) => Ok(S::Rotating),
        (S::Active | S::Rotating, E::Release) => Ok(S::Released),
        (S::Released, E::HoldBack { until }) => {
            if until < hold_until(at, window.min_secs)? {
                return Err(LifeRefusal::HoldShorterThanSetting);
            }
            // A longest hold past the end of the clock bounds nothing.
            if window.max_secs.and_then(|max| at.checked_add(max)).is_some_and(|ceiling| until > ceiling) {
                return Err(LifeRefusal::HoldLongerThanSetting);
            }
            Ok(S::HeldBack { until })
        }
        (S::HeldBack { until }, E::End) => Ok(S::Ended { held_back_until: Some(until) }),
        _ => Err(LifeRefusal::NotOnTable),
    }
}

fn step_delegated(state: AddressState, step: AddressStep) -> Result<AddressState, LifeRefusal> {
    use AddressState as S;
    use AddressStep as E;
    match (state, step) {
        (_, E::Rotate | E::HoldBack { .. }) => Err(LifeRefusal::NotForDelegated),
        (S::Requested, E::Bind(lane)) => Ok(S::Pending(lane)),
        (S::Pending(_), E::Fulfil) => Ok(S::Active),
        (S::Active, E::Release) => Ok(S::Released),
        (S::Released, E::End) => Ok(S::Ended { held_back_until: None }),
        _ => Err(LifeRefusal::NotOnTable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAYS_90: u64 = 7_776_000;
    const WINDOW: HoldWindow = HoldWindow { min_secs: DAYS_90, max_secs: None };

    fn walk(shape: AddressShape, steps: &[AddressStep]) -> Result<AddressLife, LifeRefusal> {
        let mut life = AddressLife::requested(shape, 10);
        for (n, step) in steps.iter().enumerate() {
            life = life.step(*step, 10 + n as u64, WINDOW)?;
        }
        Ok(life)
    }

    #[test]
    fn an_address_of_the_vaults_own_walks_its_whole_life() {
        let until = 13 + DAYS_90;
        let steps = [
            AddressStep::Bind(FulfilmentLane::Api),
            AddressStep::Fulfil,
            AddressStep::Rotate,
            AddressStep::Fulfil,
            AddressStep::Release,
        ];
        let released = walk(AddressShape::OwnAddress, &steps).unwrap();
        assert_eq!(released.state, AddressState::Released);
        assert_eq!(released.inbound(), Inbound::DeliverRetiring, "what arrives for a released address is routed");
        let held = released.step(AddressStep::HoldBack { until: until + 2 }, 15, WINDOW).unwrap();
        assert_eq!(held.state, AddressState::HeldBack { until: until + 2 });
        let ended = held.step(AddressStep::End, 16, WINDOW).unwrap();
        assert_eq!(ended.state, AddressState::Ended { held_back_until: Some(until + 2) });
        assert_eq!(ended.inbound(), Inbound::Closed);
    }

    #[test]
    fn a_delegated_account_is_never_rotated_or_held_back() {
        let active = walk(AddressShape::Delegated, &[AddressStep::Bind(FulfilmentLane::Manual), AddressStep::Fulfil]);
        let active = active.unwrap();
        assert_eq!(active.step(AddressStep::Rotate, 20, WINDOW), Err(LifeRefusal::NotForDelegated));
        let released = active.step(AddressStep::Release, 20, WINDOW).unwrap();
        let hold = AddressStep::HoldBack { until: u64::MAX };
        assert_eq!(released.step(hold, 21, WINDOW), Err(LifeRefusal::NotForDelegated));
        let ended = released.step(AddressStep::End, 21, WINDOW).unwrap();
        assert_eq!(ended.state, AddressState::Ended { held_back_until: None });
    }

    #[test]
    fn a_step_off_the_table_is_refused_on_both_lives() {
        for shape in [AddressShape::OwnHandle, AddressShape::Delegated] {
            let requested = AddressLife::requested(shape, 1);
            assert_eq!(requested.step(AddressStep::Fulfil, 2, WINDOW), Err(LifeRefusal::NotOnTable));
            assert_eq!(requested.step(AddressStep::Release, 2, WINDOW), Err(LifeRefusal::NotOnTable));
            assert_eq!(requested.step(AddressStep::End, 2, WINDOW), Err(LifeRefusal::NotOnTable));
        }
        // A delegated account goes live from pending only, never from a rotate.
        let active = walk(AddressShape::OwnAddress, &[AddressStep::Bind(FulfilmentLane::Api), AddressStep::Fulfil]);
        assert_eq!(active.unwrap().step(AddressStep::End, 30, WINDOW), Err(LifeRefusal::NotOnTable));
    }

    #[test]
    fn a_step_never_goes_back_in_time() {
        let life = AddressLife::requested(AddressShape::OwnAddress, 100);
        let bind = AddressStep::Bind(FulfilmentLane::Api);
        assert_eq!(life.step(bind, 99, WINDOW), Err(LifeRefusal::StepBeforeLastChange));
        assert_eq!(life.step(bind, 100, WINDOW).unwrap().changed_at, 100);
    }

    #[test]
    fn the_hold_is_at_least_the_setting_and_at_most_its_ceiling() {
        let released = AddressLife { shape: AddressShape::OwnAddress, state: AddressState::Released, changed_at: 0 };
        let short = AddressStep::HoldBack { until: 100 + DAYS_90 - 1 };
        assert_eq!(released.step(short, 100, WINDOW), Err(LifeRefusal::HoldShorterThanSetting));
        let ceiling = HoldWindow { min_secs: 10, max_secs: Some(20) };
        assert_eq!(
            released.step(AddressStep::HoldBack { until: 121 }, 100, ceiling),
            Err(LifeRefusal::HoldLongerThanSetting)
        );
        assert!(released.step(AddressStep::HoldBack { until: 120 }, 100, ceiling).is_ok());
        // A ceiling past the end of the clock bounds nothing; a floor past it is refused.
        let far = HoldWindow { min_secs: 0, max_secs: Some(u64::MAX) };
        assert!(released.step(AddressStep::HoldBack { until: u64::MAX }, 100, far).is_ok());
        let over = HoldWindow { min_secs: u64::MAX, max_secs: None };
        assert_eq!(released.step(AddressStep::HoldBack { until: u64::MAX }, 100, over), Err(LifeRefusal::HoldOverflows));
        assert_eq!(hold_until(100, DAYS_90), Ok(100 + DAYS_90));
    }

    #[test]
    fn a_delegated_account_is_born_requested_and_reached_by_its_login() {
        let mut born = AddressLife::requested(AddressShape::Delegated, 1);
        assert_eq!(born.check_birth(AuthMode::OAuth), Ok(()));
        assert_eq!(born.check_birth(AuthMode::ApiKey), Err(LifeRefusal::StoredOutOfForm));
        born.state = AddressState::Active;
        assert_eq!(born.check_birth(AuthMode::OAuth), Err(LifeRefusal::DelegatedBornPastRequested));
        born.state = AddressState::HeldBack { until: 5 };
        assert_eq!(born.check_stored(AuthMode::OAuth), Err(LifeRefusal::StoredOutOfForm));
        // A home address inside the vault is born active.
        let home = AddressLife { shape: AddressShape::OwnHandle, state: AddressState::Active, changed_at: 1 };
        assert_eq!(home.check_birth(AuthMode::Local), Ok(()));
    }

    #[test]
    fn only_an_active_address_sends_and_a_delegated_one_only_while_its_login_covers_it() {
        let own = AddressLife { shape: AddressShape::OwnAddress, state: AddressState::Active, changed_at: 0 };
        assert!(own.may_send(false));
        let delegated = AddressLife { shape: AddressShape::Delegated, ..own };
        assert!(!delegated.may_send(false));
        assert!(delegated.may_send(true));
        let rotating = AddressLife { state: AddressState::Rotating, ..own };
        assert!(!rotating.may_send(true));
        assert!(AddressStep::Fulfil.asserts_live_login() && !AddressStep::Release.asserts_live_login());
        assert!(delegated.asserts_live_login() && !own.asserts_live_login());
        let retiring = AddressLife { state: AddressState::Released, ..delegated };
        assert!(!retiring.asserts_live_login(), "a revoked login can always be closed out");
    }
}
