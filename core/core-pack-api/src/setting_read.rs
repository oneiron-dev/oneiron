//! What a body reads of one of its pack's OWN Settings beside the value in force for its act
//! (`ActContext::settings`): the answer of [`crate::CoreCalls::setting_origin`]. The reads themselves are
//! entries of `CoreCalls` (`setting_at`, `setting_of_person`, `setting_origin`, beside `setting_at_row`); the rules
//! are Setting's, and the Gate asks them with the place, the actor and the view it judged for the act.

use core_base::fingerprint::Id;
use core_decls::grant::Holder;
use core_decls::setting::{SetBy, SettingPlace, Value};
use core_rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// A value in force with what set it and the key's mark (needs AV-3, C-4 and OPS-MARK-READ of the fan-out).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingOrigin {
    /// The value in force for the act: what `ActContext::settings` holds for the key.
    pub value: Value,
    /// The key's mark in force: `SetBy::Risky` or `SetBy::Normal`, as the Owner last moved it, else as declared.
    pub mark: SetBy,
    /// The signed acts that set the value in force: the heads of the row that decided it. One when that row is
    /// settled; several when acts made apart stand side by side; NONE when no signed act decided it (the accepted
    /// default is in force, the vault has no root, or the value is one machine's own choice). An act whose signer the
    /// vault cannot name as a person is left out.
    pub acts: Vec<SigningAct>,
}

/// One signed act of Setting, as the Gate proved it: the revision of a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigningAct {
    /// The act's id. The same act has the same id on every machine of the vault.
    pub act: Id,
    /// The moment the act was signed at, on its signer's recording clock.
    pub at: Moment,
    /// Who signed it.
    pub who: Holder,
}

/// A value in force with where it was set ([`crate::CoreCalls::setting_decided`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingDecided {
    /// The value in force for the act.
    pub value: Value,
    /// The key's mark in force.
    pub mark: SetBy,
    /// Every place whose own value is the one in force, the narrowest first and the vault last. Empty: no stored value
    /// decided (the default is in force).
    pub by: Vec<DecidedAt>,
}

/// A place whose own value decided one in force.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecidedAt {
    pub place: SettingPlace,
    /// The signed acts that set the value there, as [`SettingOrigin::acts`] says them.
    pub acts: Vec<SigningAct>,
}
