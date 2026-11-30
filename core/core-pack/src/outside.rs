//! What comes back from an effect that left the vault (card T12, "How the answer comes back"). The Gate records the
//! outcome on the intent in one commit, with a mark that it is owed to the pack that sent; the pack's entry
//! (`VerbDecl::on_outcome`, a verb only the core calls) then hears it as an act of its own. The type is Pack's, so
//! that the Gate's record and the entry's input are one value.

use core_base::register::Name;
use serde::{Deserialize, Serialize};

/// How an intent ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntentOutcome {
    /// The far side took it; its answer, stripped of every secret value (DESIGN.md 3.16).
    Sent { answer: Vec<u8> },
    /// It did not happen: the far side said it failed, or it was refused before it was sent
    /// (`before_send`: the route, the secret's binding, the Grant at the start).
    Failed { word: Name, why: String, before_send: bool },
    /// The owner, asked about an unknown send, said "leave it": closed as not confirmed. The
    /// effect may have left (LN-5: its hold stays held).
    NotConfirmed,
}
