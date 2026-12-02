//! How long access lasts when nobody writes an end (the owner's ruling on handing someone access, the re-check's
//! row S19): the declarations of the three Settings, and the pause of an app's or agent's Grant left unused.
//!
//! The core kept no last use of a Grant. This is the smallest row for it: one row of [`TABLE_LAST_USE`] per Grant,
//! holding the moment it was last used, drafted by [`last_use_row`]. The use is seen in the Gate alone (a call's
//! receipt names the Grants it stood under), so the Gate writes the row: at the give, at each call that stood under
//! the Grant, and at the Owner's resume, which is that same write. It reads the row and the Setting before the
//! judgement and asks [`paused`].
//!
//! What this can NOT do: end a Grant (a paused Grant stands, and its end is a take-back or the end its giver wrote),
//! pause a person's Grant, or let anything through that the judgement refuses: it only refuses more.

use crate::rows::{draft, read_body};
use crate::types::{Grant, GrantId, Holder, HolderKind};
use crate::words;
use core_base::register::{Name, Refusal};
use core_decls::grant::{AGENT_ACCESS_PAUSES_AFTER_UNUSED_DEFAULT_MS, SHARE_LINK_LASTS_DEFAULT_MS, keys};
use core_decls::setting::{AbsentEnd, CompareRule, KeyDecl, Value, ValueType};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Draft, RowKey, View};
use serde::{Deserialize, Serialize};

pub const TABLE_LAST_USE: Name = Name::new("grant.last_use");
pub const KIND_LAST_USE: Name = Name::new("grant.last_use");

/// The body of a row of [`TABLE_LAST_USE`]: when the Grant was last used, on the clock of the machine that used it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastUse {
    pub at: Moment,
}

/// The row that says `grant` was used at `at`, at the place the Gate names for the vault's own rows.
pub fn last_use_row(grant: GrantId, at: Moment, vault_place: &Place) -> Draft {
    draft(RowKey::by_id(TABLE_LAST_USE, grant.0), KIND_LAST_USE, *vault_place, &LastUse { at })
}

/// When `grant` was last used, as its row says; `None` with no row or one that does not read.
pub fn last_use_of(view: &dyn View, grant: &GrantId) -> Option<Moment> {
    view.get(&RowKey::by_id(TABLE_LAST_USE, grant.0)).and_then(|row| read_body::<LastUse>(&row)).map(|u| u.at)
}

/// Whether `holder` is an app or an agent: an installed pack, or a person of the agent kind. A machine is neither.
pub fn is_app_or_agent(holder: &Holder, people: &PeoplePart) -> bool {
    match holder.kind {
        HolderKind::Pack => true,
        HolderKind::Person => people.kind(&PersonId(holder.id)) == Some(PersonKind::Agent),
        HolderKind::Machine => false,
    }
}

/// The pause: a Grant of an app or agent last used longer ago than `pause_after` (the value in force of
/// `grant.agent_access_pauses_after_unused_ms`; absent: no pause) is refused with [`words::PAUSED`] until the Owner
/// resumes it. With no row of its last use it is not paused (the Gate writes one at the give).
pub fn paused(grant: &Grant, last_use: Option<Moment>, pause_after: &Value, people: &PeoplePart, now: Moment) -> Result<(), Refusal> {
    let (Some(used), Some(after)) = (last_use, pause_after.as_int()) else { return Ok(()) };
    if !is_app_or_agent(&grant.holder, people) || now.0.saturating_sub(used.0) < u64::try_from(after).unwrap_or(0) {
        return Ok(());
    }
    Err(Refusal::new(
        words::PAUSED,
        format!(
            "this Grant of an app or agent is paused: it went unused longer than {} allows; it is not ended, and the Owner resumes it with one act (grant.resume)",
            keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS
        ),
    ))
}

/// The declarations of Grant's Setting keys. Each is risky: the Owner changes it. The shorter is the stricter; the
/// absent value of the first two (no end, no pause) is the loosest.
pub fn setting_keys() -> Vec<KeyDecl> {
    let int = |name: Name, default: Value| KeyDecl::new(name, default, Value::Int(0), CompareRule::SmallerIsStricter).risky();
    vec![
        int(keys::PERSON_ACCESS_ENDS_AFTER_MS, Value::Absent).absent(AbsentEnd::Loosest, ValueType::Int),
        int(keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS, Value::Int(AGENT_ACCESS_PAUSES_AFTER_UNUSED_DEFAULT_MS)).absent(AbsentEnd::Loosest, ValueType::Int),
        int(keys::SHARE_LINK_LASTS_MS, Value::Int(SHARE_LINK_LASTS_DEFAULT_MS)),
    ]
}
