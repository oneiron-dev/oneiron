//! Grant's fold in the seam's one form (`core_rows::act::FoldRule`, card T1), with the standing each
//! of Grant's kinds of signed act ends (card T2: "Each kind of signed act gets one field in the
//! Register: the standing it ends, or none").

use crate::fold::{self, ACT_KINDS, GrantPart, Handed, SignerProves, act_kinds};
use core_base::register::{Name, Refusal};
use core_rows::act::{ActParts, FoldRule};

/// The standings Grant's ends take away. WHICH Grant, pass, guest Grant or pact one act ends is read
/// from the act by [`crate::ends::ends_of`].
pub mod standing {
    use core_base::register::Name;
    /// A Grant, as a whole or some of its powers: a take-back, a give-up, a narrowing, a lapse.
    pub const GRANT: Name = Name::new("grant.standing.grant");
    /// A one-time pass: its take-back or its end.
    pub const PASS: Name = Name::new("grant.standing.pass");
    /// One guest Grant under a pact.
    pub const GUEST: Name = Name::new("grant.standing.guest");
    /// A pact, with every guest Grant under it.
    pub const PACT: Name = Name::new("grant.standing.pact");
}

/// Grant's rule for the Gate's fold.
#[derive(Clone, Copy, Debug, Default)]
pub struct GrantRule;

/// What the Gate hands Grant's rule: People's answer for the act's signer (card T23) and the values
/// of [`Handed`] (its `rooting` is not read: People's answer has settled who signed).
#[derive(Clone, Copy, Debug)]
pub struct RuleHanded<'a> {
    pub proves: &'a SignerProves,
    pub handed: Handed<'a>,
}

impl FoldRule for GrantRule {
    type Part = GrantPart;
    type Handed<'a> = RuleHanded<'a>;
    fn kinds(&self) -> &[Name] {
        ACT_KINDS
    }
    fn fold_act(&self, part: &mut GrantPart, act: &ActParts, handed: &RuleHanded<'_>) -> Result<(), Refusal> {
        fold::fold_parts(part, act, handed.proves, &handed.handed)
    }
    fn ends(&self, kind: &Name) -> Option<Name> {
        use act_kinds as k;
        if *kind == k::TAKE_BACK || *kind == k::LAPSE || *kind == k::NARROW {
            Some(standing::GRANT)
        } else if *kind == k::PASS_TAKE_BACK || *kind == k::PASS_END {
            Some(standing::PASS)
        } else if *kind == k::GUEST_TAKE_BACK {
            Some(standing::GUEST)
        } else if *kind == k::PACT_END {
            Some(standing::PACT)
        } else {
            None
        }
    }
}
