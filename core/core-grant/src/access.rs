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
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{EndChoice, GrantKind, SHARE_LINK_LASTS_DEFAULT_MS, keys};
use core_decls::setting::{AbsentEnd, CompareRule, KeyDecl, Value, ValueType};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Draft, RowKey, View};
use serde::{Deserialize, Serialize};
use crate::{CircleRef, Fallback};
use core_decls::setting::PlaceKind;
use std::collections::BTreeMap;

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
/// absent value (no end, no pause) is the loosest.
pub fn setting_keys() -> Vec<KeyDecl> {
    let int = |name: Name, default: Value| KeyDecl::new(name, default, Value::Int(0), CompareRule::SmallerIsStricter).risky();
    vec![
        int(keys::MAX_HOPS, Value::Int(DEFAULT_HOPS)),
        KeyDecl::new(
            keys::LAST_OWNER_LOCKOUT,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
        KeyDecl::new(
            keys::CIRCLE_FALLBACK,
            fallback_value(Policy::default().fallback),
            fallback_value(Fallback::default()),
            CompareRule::NotComparable,
        )
        .risky(),
        KeyDecl::new(
            keys::CIRCLE_VISIBILITY,
            Value::Text("private".into()),
            Value::Text("private".into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Circle])
        .risky(),
        int(keys::PERSON_ACCESS_ENDS_AFTER_MS, Value::Absent)
            .absent(AbsentEnd::Loosest, ValueType::Int),
        int(keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS, Value::Absent)
            .absent(AbsentEnd::Loosest, ValueType::Int),
        int(
            keys::SHARE_LINK_LASTS_MS,
            Value::Int(SHARE_LINK_LASTS_DEFAULT_MS),
        ),
        int(keys::DELEGATE_ENDS_AFTER_MS, Value::Absent).absent(AbsentEnd::Loosest, ValueType::Int),
    ]
}

/// The kind a give is written with (S19): the end the giver left to the vault's default is resolved here, at the
/// give, from the values in force of `grant.person_access_ends_after_ms` (for an ordinary Grant to a person) and
/// `grant.delegate_ends_after_ms` (for a Delegate's); absent gives no end. An end the giver wrote, or `Never`, stays.
/// It can NOT change a Grant already given: the Gate's body of `grant.give` calls it on the give it drafts.
pub fn end_at_give(kind: GrantKind, holder: &Holder, person_ends_after: &Value, delegate_ends_after: &Value, now: Moment) -> GrantKind {
    let after = |value: &Value| match value.as_int().and_then(|ms| u64::try_from(ms).ok()) {
        Some(ms) => EndChoice::At(Moment(now.0.saturating_add(ms))),
        None => EndChoice::Never,
    };
    match kind {
        GrantKind::Ordinary | GrantKind::OrdinaryEnding { end: EndChoice::Default } if holder.kind == HolderKind::Person => {
            match after(person_ends_after) {
                EndChoice::Never if kind == GrantKind::Ordinary => kind,
                end => GrantKind::OrdinaryEnding { end },
            }
        }
        GrantKind::OrdinaryEnding { end: EndChoice::Default } => GrantKind::OrdinaryEnding { end: EndChoice::Never },
        GrantKind::DelegateEnding { end: EndChoice::Default } => GrantKind::DelegateEnding { end: after(delegate_ends_after) },
        GrantKind::Proposal { end: EndChoice::Default } if holder.kind == HolderKind::Person => {
            GrantKind::Proposal { end: after(person_ends_after) }
        }
        GrantKind::Proposal { end: EndChoice::Default } => {
            GrantKind::Proposal { end: EndChoice::Never }
        }
        other => other,
    }
}

pub const DEFAULT_HOPS: i64 = 8;

/// The resolved risky Settings, not another source of authority. The Gate
/// refreshes these from the same folded slots as the role table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    pub max_hops: usize,
    pub last_owner_lockout: bool,
    pub fallback: Fallback,
    pub visibility: BTreeMap<CircleRef, Visibility>,
    pub default_visibility: Visibility,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Visibility {
    #[default]
    Private,
    SelfBadge,
    MemberList,
}

impl Visibility {
    pub fn read(value: &Value) -> Self {
        match value.as_text() {
            Some("self_badge") => Self::SelfBadge,
            Some("member_list") => Self::MemberList,
            _ => Self::Private,
        }
    }
}

impl Default for Policy {
    fn default() -> Self {
        let stranger = Some(crate::circles::starter("stranger"));
        Self {
            max_hops: DEFAULT_HOPS as usize,
            last_owner_lockout: true,
            fallback: Fallback {
                unverified: stranger,
                unclassified: stranger,
            },
            visibility: BTreeMap::new(),
            default_visibility: Visibility::Private,
        }
    }
}

pub fn fallback_value(f: Fallback) -> Value {
    let slot = |c: Option<CircleRef>| c.map_or(Value::Absent, |c| Value::Text(c.0.to_hex()));
    Value::Map(BTreeMap::from([
        ("unverified".into(), slot(f.unverified)),
        ("unclassified".into(), slot(f.unclassified)),
    ]))
}

impl Policy {
    pub fn resolved(mut read: impl FnMut(Name) -> Value) -> Self {
        let fallback = read(keys::CIRCLE_FALLBACK);
        let slot = |key: &str| {
            let Value::Map(map) = &fallback else {
                return None;
            };
            let raw = core_base::hex::decode::<33>(map.get(key)?.as_text()?)?;
            Id::from_stored(&raw).map(CircleRef)
        };
        Self {
            max_hops: read(keys::MAX_HOPS).as_int().unwrap_or(0).max(0) as usize,
            last_owner_lockout: read(keys::LAST_OWNER_LOCKOUT).as_bool().unwrap_or(true),
            fallback: Fallback {
                unverified: slot("unverified"),
                unclassified: slot("unclassified"),
            },
            visibility: BTreeMap::new(),
            default_visibility: Visibility::read(&read(keys::CIRCLE_VISIBILITY)),
        }
    }
}
