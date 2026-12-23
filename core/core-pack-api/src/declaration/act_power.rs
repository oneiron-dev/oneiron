//! Declared privileged act powers (`x.power.y`) on a pack or core [`super::Declaration`].
//!
//! Replaces live `<first>.owner_open.<rest>` Setting keys: each privileged act power is declared
//! directly on the owning declaration beside its verb, carries its `risky` mark, and (when shut,
//! i.e. shipped in no role preset) records the guarded [`Loss`] explaining why it was not shipped.
//! The loss is informational only and never creates a second ask.

use core_base::register::Name;
pub use core_decls::grant::{act_power_name, verb_of_act_power};
use core_decls::setting::Loss;
use serde::{Deserialize, Serialize};

/// One verb's declared privileged act power (`x.power.y`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActPowerDecl {
    /// Exact verb name (`x.y`).
    pub verb: Name,
    /// Registered exact act power (`x.power.y`).
    pub power: Name,
    /// True when holding or granting this power is risky (Owner-answered ask).
    pub risky: bool,
    /// Guarded loss explaining why a shut act power is not shipped in any role preset;
    /// `None` for open act powers. Informational only: never creates a second ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss: Option<Loss>,
}

impl ActPowerDecl {
    /// Constructs an act power declaration with explicit fields.
    pub fn new(verb: Name, power: Name, risky: bool, loss: Option<Loss>) -> Self {
        Self {
            verb,
            power,
            risky,
            loss,
        }
    }

    /// An open risky act power (`x.power.y`, `risky: true`, `loss: None`); shipped role(s) are
    /// declared in the pack's `words.role_presets` (or core's role rows).
    pub fn open(verb: Name) -> Self {
        let power = act_power_name(verb.as_str())
            .expect("declared act-power verb produces a valid x.power.y name");
        Self {
            verb,
            power,
            risky: true,
            loss: None,
        }
    }

    /// A shut risky act power (`x.power.y`, `risky: true`, `loss: Some(loss)`); shipped in no role.
    pub fn shut(verb: Name, loss: Loss) -> Self {
        let power = act_power_name(verb.as_str())
            .expect("declared act-power verb produces a valid x.power.y name");
        Self {
            verb,
            power,
            risky: true,
            loss: Some(loss),
        }
    }

    /// True when this act power is shut (declares a guarded loss explaining why no role ships it).
    pub fn is_shut(&self) -> bool {
        self.loss.is_some()
    }
}
