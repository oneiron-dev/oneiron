//! Notion 3: **Scope** (DESIGN.md 3.11; step 2, 5.1 row 3 and seams 4, 7, 3.12; step 3, 1.1).
//!
//! The one decision it hides: which axes "where" has, and how two places compare: inside,
//! outside, and the stricter of two.
//!
//! Scope sits below the Store, because every row carries its place. So this crate cannot name the
//! Store: it gives types, pure rules and the bodies of its own rows as bytes. The Gate reads and
//! writes those rows for it (`NOTES.md` of this crate says what that costs).
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`Moment`], [`Axis`],
//! [`Place`], [`Relation`], [`Window`], [`Sight`], [`ScopeValue`], [`Member`], [`Roster`],
//! [`ParentChain`].
//!
//! Built beside it:
//! - Scope's signed acts and their fold rule, card T1 ([`acts`]);
//! - the rosters Scope keeps (step 3, 1.1): a room's ([`room`], with its roles as data in
//!   [`roles`]) and a private thread's ([`thread`]), each the fold of a change log ([`log`]) whose
//!   merge keeps SP-4; pure moves that give the new roster and the line it adds;
//! - the scope given to a contact, a reader outside the vault ([`contact`], seam 4), and the one
//!   spelling of the address a contact is found by ([`address`]);
//! - who an audience names and who an addressed row is for ([`addressed`]);
//! - the relationship key of a row as a set, and its meet ([`relationship`]);
//! - where a new row is born and what a later write may not do to its stamp ([`placement`]);
//! - the audience rule ([`audience`]) and the route out ([`route`]), seam 4;
//! - the stricter of two, once, for Setting and Grant ([`stricter`]);
//! - the reader's scope from proved facts, the meet of everyone an answer reaches, and the reader
//!   rule NI-1 ([`reader`]);
//! - the one comparison of places along a project's ancestry, card T6 ([`ancestry`]);
//! - what a turn may draw on by who is present, the Owner or not ([`disclosure`]);
//! - the sensitivity bands a [`Sight::floor`] is compared with ([`level`]).
//!
//! Scope reads no clock and starts nothing; moments are handed in.
// OPEN[C-07]: when a new subject is a world or a new vault is hidden here: it changes what `Place::world` names and nothing outside this crate.

pub mod acts;
pub mod address;
pub mod addressed;
pub mod ancestry;
pub mod audience;
pub mod contact;
pub mod description;
pub mod disclosure;
pub mod house_agents;
pub mod log;
pub mod placement;
pub mod reader;
pub mod relationship;
pub mod roles;
pub mod room;
pub mod row_readers;
pub mod roster_read;
pub mod roster_rows;
pub mod route;
pub mod stricter;
pub mod thread;

#[cfg(test)]
mod two_threads;
#[cfg(test)]
mod test_values;
#[cfg(test)]
mod tests_plain_reader;
#[cfg(test)]
mod tests_let_back_in;
#[cfg(test)]
mod tests_held_reader;
#[cfg(test)]
mod tests_roster_read;
#[cfg(test)]
mod tests_room_status;

use core_base::fingerprint::Id;
use core_base::register::Name;
use serde::{Deserialize, Serialize};
pub use core_rows::scope::{Axis, Moment, Place, Relation, ScopeValue, Sight, Window, level};

// Reader and placement checks use equality for the entire band at or above SEALED.
const _: () = assert!(level::SEALED == u8::MAX);

/// The judgement over a scope value. The value itself is `core_rows::scope::ScopeValue`: data that a pack's body
/// is handed too. What it admits is decided here, by Scope.
pub trait ScopeValueRules {
    /// True when a row at `place`, written at `written`, of sensitivity `level`, may be shown to
    /// this reader: some sight holds the place, the moment and the level.
    fn admits(&self, place: &Place, written: Moment, level: u8) -> bool;
}

impl ScopeValueRules for ScopeValue {
    fn admits(&self, place: &Place, written: Moment, level: u8) -> bool {
        self.sights
            .iter()
            .any(|s| place.is_inside(&s.place) && s.window.contains(written) && level <= s.floor)
    }
}

/// One member of a place's roster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub who: Id,
    /// What this member may be shown there: "from now" or the full history is this window.
    pub window: Window,
    /// The role inside the place, when it has roles.
    pub role: Option<Name>,
}

/// The roster of a place (a room, a private thread, a project, the vault), as a value. For a
/// room and a private thread the rows are Scope's own; for a project the Gate makes it from the
/// project's signed roster; for the vault from Grant's view (step 2, 4.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roster {
    /// The id of the destination (the room, the thread, the project, the vault).
    pub of: Id,
    pub members: Vec<Member>,
}

impl Roster {
    pub fn member(&self, who: &Id) -> Option<&Member> {
        self.members.iter().find(|m| &m.who == who)
    }
}

/// The parents of a place, nearest first, as a value (step 2, 4.1: "the chain of a project's
/// parents"). Projects form a graph and a sub-project may have two parents, so this holds every
/// ancestor once, each with its distance; "the strictest wins" is taken over all of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ParentChain {
    /// `(distance from the place itself, ancestor)`; distance 0 is the place itself.
    pub ancestors: Vec<(u32, Place)>,
}

impl ParentChain {
    /// A place with no parents: the chain holds only the place itself.
    pub fn alone(place: Place) -> ParentChain {
        ParentChain { ancestors: vec![(0, place)] }
    }
    /// The places from the nearest to the farthest, each once at its shortest distance; equal
    /// distances are ordered by place, so every machine gives the same order.
    pub fn nearest_first(&self) -> Vec<Place> {
        let mut v = self.ancestors.clone();
        v.sort();
        let mut seen = std::collections::BTreeSet::new();
        v.into_iter().filter(|(_, p)| seen.insert(*p)).map(|(_, p)| p).collect()
    }
}

// ---------------------------------------------------------------------------------------------
// Beside the fixed surface
// ---------------------------------------------------------------------------------------------

/// Whether a person who makes a move is a human or an agent: People's answer, handed in by the
/// Gate as a value of Scope's own type (rule 2; People sits above Scope).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorKind {
    Human,
    Agent,
}

/// The person who makes a move on a roster, as the Gate proved it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actor {
    pub who: Id,
    pub kind: ActorKind,
}

/// A mover's standing in the vault, as the Gate proved it (Grant and People sit above Scope, so
/// their answer is handed in as a value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultStanding {
    Owner,
    Admin,
    Other,
}

/// Step 3's invariants of Scope (part 1.1).
pub const INVARIANTS: &[core_base::register::Invariant] = &[
    core_base::register::Invariant {
        id: "SP-1",
        says: "What a turn in a room may show is worked out from the room's roster and from who is present, at each read; nothing of it is stored.",
    },
    core_base::register::Invariant { id: "SP-2", says: "Being added to a room widens nothing an agent may read elsewhere." },
    core_base::register::Invariant { id: "SP-3", says: "Someone who was removed is shown nothing written after the removal." },
    core_base::register::Invariant { id: "SP-4", says: "A remove that meets an add made without knowing of it wins." },
];

/// The words a refusal of Scope ends in.
pub mod words {
    use core_base::register::Name;
    /// The one who moves is not in the room (or thread) and so holds no role there.
    pub const NOT_A_MEMBER: Name = Name::new("scope.not_a_member");
    /// The mover's role in the room does not hold the power the move needs.
    pub const ROLE_LACKS_POWER: Name = Name::new("scope.role_lacks_power");
    pub const UNKNOWN_ROLE: Name = Name::new("scope.unknown_role");
    pub const ROLE_DECLARED_TWICE: Name = Name::new("scope.role_declared_twice");
    /// By default an agent joins only by a mention or a task (ARCH-0006a `#rooms-threads`, item 6);
    /// the Setting [`crate::room::SETTING_AGENT_JOINS_BY_ITSELF`] lets it join by itself.
    pub const AGENT_NEVER_JOINS_ALONE: Name = Name::new("scope.agent_never_joins_alone");
    pub const NOT_THE_STARTER: Name = Name::new("scope.not_the_starter");
    /// A line of a change log knew a line the log lacks.
    pub const LOG_INCOMPLETE: Name = Name::new("scope.log_incomplete");
    /// A line of a change log is not what its id says.
    pub const LOG_LINE_ALTERED: Name = Name::new("scope.log_line_altered");
    /// Two values merged are of two rosters.
    pub const OTHER_ROSTER: Name = Name::new("scope.other_roster");
    pub const ROW_UNREADABLE: Name = Name::new("scope.row_unreadable");
    /// Some reader of the destination may not see some row shown.
    pub const AUDIENCE_WIDER: Name = Name::new("scope.audience_wider");
    pub const AUDIENCE_NO_VALUE: Name = Name::new("scope.audience.no_value");
    pub const AUDIENCE_PLACE: Name = Name::new("scope.audience.place");
    pub const AUDIENCE_WINDOW: Name = Name::new("scope.audience.window");
    pub const AUDIENCE_LEVEL: Name = Name::new("scope.audience.level");
    pub const ROUTE_OUTSIDE: Name = Name::new("scope.route.outside");
    pub const ROUTE_LEVEL: Name = Name::new("scope.route.level");
    pub const NOT_THE_OWNER: Name = Name::new("scope.not_the_owner");
    pub const NOT_NARROWER: Name = Name::new("scope.not_narrower");
    /// Someone who is not in a private thread and is no Owner gives "from now" only.
    pub const FULL_HISTORY_FROM_OUTSIDE: Name = Name::new("scope.full_history_from_outside");
    /// The person named was erased from the vault and is added to no roster again.
    pub const PERSON_ERASED: Name = Name::new("scope.person_erased");
    /// A line carried by a signed act names a mover the act's signer does not write for.
    pub const LINE_BY_ANOTHER: Name = Name::new("scope.line_by_another");
    /// A line says a person was erased from the vault, and no erasure of them came with the act.
    pub const ERASURE_UNPROVED: Name = Name::new("scope.erasure_unproved");
    /// A line does not name as known what the signed act that carries it was written after.
    pub const LINE_KNEW_OTHERWISE: Name = Name::new("scope.line_knew_otherwise");
    /// A private thread's place is inside its room's, so being in the room would show the thread.
    pub const THREAD_PLACE_IN_ROOM: Name = Name::new("scope.thread_place_in_room");
    /// A room is made at a place where another room stands: a place holds one room (q43).
    pub const PLACE_HAS_A_ROOM: Name = Name::new("scope.place_has_a_room");
    /// A text handed in as a mail address is none.
    pub const ADDRESS_NOT_MAIL: Name = Name::new("scope.address.not_mail");
    /// Neither the producing act nor the kind's declaration says where a new row sits.
    pub const PLACEMENT_UNPROVED: Name = Name::new("scope.placement.unproved");
    /// `scope.release` called on a derivative that does not match its declared sources/bound digest
    /// or attempts to leak unapproved personal source output into a mixed sink.
    pub const RELEASE_UNBOUND_DERIVATIVE: Name = Name::new("scope.release_unbound_derivative");
    /// Caller lacks authorization or consent to release into the target sink or under the active
    /// disclosure/audience clamp.
    pub const RELEASE_UNAUTHORIZED: Name = Name::new("scope.release_unauthorized");
    /// Invalid or unauthorized `scope.disclosure_profile` value or bound violation.
    pub const DISCLOSURE_PROFILE_INVALID: Name = Name::new("scope.disclosure_profile_invalid");
    /// Projected audience or subscription is stale after membership or Grant revocation.
    pub const AUDIENCE_REVOKED: Name = Name::new("scope.audience_revoked");
}

/// Every word of [`words`].
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        NOT_A_MEMBER,
        ROLE_LACKS_POWER,
        UNKNOWN_ROLE,
        ROLE_DECLARED_TWICE,
        AGENT_NEVER_JOINS_ALONE,
        NOT_THE_STARTER,
        LOG_INCOMPLETE,
        LOG_LINE_ALTERED,
        OTHER_ROSTER,
        ROW_UNREADABLE,
        AUDIENCE_WIDER,
        AUDIENCE_NO_VALUE,
        AUDIENCE_PLACE,
        AUDIENCE_WINDOW,
        AUDIENCE_LEVEL,
        ROUTE_OUTSIDE,
        ROUTE_LEVEL,
        NOT_THE_OWNER,
        NOT_NARROWER,
        FULL_HISTORY_FROM_OUTSIDE,
        PERSON_ERASED,
        LINE_BY_ANOTHER,
        ERASURE_UNPROVED,
        LINE_KNEW_OTHERWISE,
        THREAD_PLACE_IN_ROOM,
        PLACE_HAS_A_ROOM,
        ADDRESS_NOT_MAIL,
        PLACEMENT_UNPROVED,
        RELEASE_UNBOUND_DERIVATIVE,
        RELEASE_UNAUTHORIZED,
        DISCLOSURE_PROFILE_INVALID,
        AUDIENCE_REVOKED,
    ]
}

/// Core Setting keys declared under `scope.*` for P10 disclosure, contributor basis, and stranger wake policy.
pub const KEY_DISCLOSURE_PROFILE: Name = Name::new("scope.disclosure_profile");
pub const KEY_CONTRIBUTOR_BASIS: Name = Name::new("scope.contributor_basis");
pub const KEY_WAKE_STRANGER_MODE: Name = Name::new("scope.wake_stranger_mode");
/// Optional pack-supplied alias accepted when querying stranger mode through [`OpenPointRegistry`].
pub const ALIAS_WAKE_STRANGER_MODE: Name = Name::new("wake.stranger_mode");

/// Governed stranger wake mode read live from `scope.wake_stranger_mode` (seed default: `Hold`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WakeStrangerMode {
    #[default]
    Hold,
    Route,
    Notify,
}

impl WakeStrangerMode {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "hold" => Some(Self::Hold),
            "route" => Some(Self::Route),
            "notify" => Some(Self::Notify),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hold => "hold",
            Self::Route => "route",
            Self::Notify => "notify",
        }
    }
}

/// Open points served by [`OpenPointRegistry`] with area-filtered memberships and effective Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum OpenPoint {
    Checkin,
    MentionIntent,
    PhoneReach,
    WakeAdmit,
}

impl OpenPoint {
    pub const ALL: [OpenPoint; 4] = [
        OpenPoint::Checkin,
        OpenPoint::MentionIntent,
        OpenPoint::PhoneReach,
        OpenPoint::WakeAdmit,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Checkin => "checkin",
            Self::MentionIntent => "mention.intent",
            Self::PhoneReach => "direct.reach",
            Self::WakeAdmit => "wake.admit",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "checkin" => Some(Self::Checkin),
            "mention.intent" => Some(Self::MentionIntent),
            "direct.reach" => Some(Self::PhoneReach),
            "wake.admit" => Some(Self::WakeAdmit),
            _ => None,
        }
    }
}

/// Visibility of a circle's label when projecting area memberships to an open point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CircleLabelVisibility {
    /// Strictly private circle: label never leaves authorized inspect contexts.
    Private,
    /// Visible only to the subject or authorized inspect contexts.
    SelfBadge,
    /// Visible to active members of that circle or authorized inspect contexts.
    MemberList,
}

/// Raw effective membership entry prior to area filtering and private-label stripping.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaMembershipInput {
    pub circle_id: Id,
    pub area: Place,
    pub subject: Id,
    pub label: String,
    pub visibility: CircleLabelVisibility,
    pub active: bool,
}

/// Privacy-safe, area-filtered membership handed into an open point handler.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedMembership {
    pub circle_id: Id,
    pub area: Place,
    pub subject: Id,
    /// `Some(label)` only when the caller/context is authorized to see this circle's label;
    /// strictly `None` for unauthorized readers and strangers.
    pub label: Option<String>,
}

/// Gate-proved authorization for seeing circle labels inside an area context.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct AreaLabelAuth {
    pub viewer: Option<Id>,
    pub viewer_is_owner: bool,
    /// Proved circle inspection authority (`grant.circle.visibility` + `READ` in the area).
    pub may_identify_private: bool,
}

/// Filters `inputs` to active memberships covering `area` and strips private circle labels
/// outside authorized contexts.
pub fn filter_memberships_for_area(
    area: &Place,
    inputs: &[AreaMembershipInput],
    auth: AreaLabelAuth,
) -> Vec<ProjectedMembership> {
    inputs
        .iter()
        .filter(|m| m.active && area.is_inside(&m.area))
        .map(|m| {
            let show_label = match m.visibility {
                CircleLabelVisibility::Private => auth.may_identify_private,
                CircleLabelVisibility::SelfBadge => {
                    auth.may_identify_private || auth.viewer == Some(m.subject)
                }
                CircleLabelVisibility::MemberList => {
                    auth.may_identify_private
                        || auth.viewer.is_some_and(|v| {
                            inputs.iter().any(|other| {
                                other.active
                                    && other.circle_id == m.circle_id
                                    && other.subject == v
                            })
                        })
                }
            };
            ProjectedMembership {
                circle_id: m.circle_id,
                area: m.area,
                subject: m.subject,
                label: show_label.then(|| m.label.clone()),
            }
        })
        .collect()
}

/// Area-filtered inputs handed into an open point handler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenPointContext {
    pub point: OpenPoint,
    pub area: Place,
    pub actor: Option<Id>,
    pub is_stranger: bool,
    pub memberships: Vec<ProjectedMembership>,
    pub settings: std::collections::BTreeMap<Name, String>,
}

impl OpenPointContext {
    /// Reads `scope.wake_stranger_mode` live (accepting an optional pack-supplied `"wake.stranger_mode"`
    /// alias when the core key is absent); fails closed to [`WakeStrangerMode::Hold`].
    pub fn wake_stranger_mode(&self) -> WakeStrangerMode {
        self.settings
            .get(&KEY_WAKE_STRANGER_MODE)
            .or_else(|| self.settings.get(&ALIAS_WAKE_STRANGER_MODE))
            .and_then(|raw| WakeStrangerMode::parse(raw.as_str()))
            .unwrap_or(WakeStrangerMode::Hold)
    }
}

/// Outcome returned by an open point dispatch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenPointDecision {
    Checkin {
        effective_memberships: usize,
        require_ask: bool,
    },
    MentionIntent {
        admitted: bool,
        matched_circles: Vec<Id>,
    },
    PhoneReach {
        reachable: bool,
        reason: String,
    },
    WakeAdmit {
        mode: WakeStrangerMode,
        admitted: bool,
        routed: bool,
        notified: bool,
    },
}

/// Handler function for an [`OpenPoint`].
pub type OpenPointHandler = fn(&OpenPointContext) -> OpenPointDecision;

/// Registry dispatching `checkin`, `mention.intent`, `direct.reach`, and `wake.admit` with
/// area-filtered effective memberships, privacy-stripped circle labels, and live area Settings.
#[derive(Clone, Default)]
pub struct OpenPointRegistry {
    handlers: std::collections::BTreeMap<OpenPoint, OpenPointHandler>,
}

impl OpenPointRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, point: OpenPoint, handler: OpenPointHandler) -> &mut Self {
        self.handlers.insert(point, handler);
        self
    }

    pub fn supports(&self, point: OpenPoint) -> bool {
        OpenPoint::ALL.contains(&point)
    }

    /// Resolves `scope.wake_stranger_mode` (or optional `"wake.stranger_mode"` alias) live from
    /// effective area settings without consulting any role switch.
    pub fn resolve_stranger_mode(
        area_settings: &std::collections::BTreeMap<Name, String>,
    ) -> WakeStrangerMode {
        area_settings
            .get(&KEY_WAKE_STRANGER_MODE)
            .or_else(|| area_settings.get(&ALIAS_WAKE_STRANGER_MODE))
            .and_then(|raw| WakeStrangerMode::parse(raw.as_str()))
            .unwrap_or(WakeStrangerMode::Hold)
    }

    /// Builds an area-filtered, privacy-safe [`OpenPointContext`] and dispatches `point`.
    /// For strangers, private label inspection is unconditionally stripped.
    pub fn dispatch(
        &self,
        point: OpenPoint,
        area: Place,
        actor: Option<Id>,
        is_stranger: bool,
        raw_memberships: &[AreaMembershipInput],
        auth: AreaLabelAuth,
        area_settings: std::collections::BTreeMap<Name, String>,
    ) -> (OpenPointContext, OpenPointDecision) {
        let effective_auth = if is_stranger {
            AreaLabelAuth::default()
        } else {
            auth
        };
        let memberships = filter_memberships_for_area(&area, raw_memberships, effective_auth);
        let ctx = OpenPointContext {
            point,
            area,
            actor,
            is_stranger,
            memberships,
            settings: area_settings,
        };
        let decision = match self.handlers.get(&point) {
            Some(handler) => handler(&ctx),
            None => default_open_point_decision(&ctx),
        };
        (ctx, decision)
    }
}

fn default_open_point_decision(ctx: &OpenPointContext) -> OpenPointDecision {
    match ctx.point {
        OpenPoint::Checkin => {
            let member = ctx
                .actor
                .is_some_and(|a| ctx.memberships.iter().any(|m| m.subject == a));
            let require_ask = ctx.is_stranger || !member;
            OpenPointDecision::Checkin {
                effective_memberships: ctx.memberships.len(),
                require_ask,
            }
        }
        OpenPoint::MentionIntent => {
            let matched: Vec<Id> = match ctx.actor {
                Some(a) if !ctx.is_stranger => ctx
                    .memberships
                    .iter()
                    .filter(|m| m.subject == a)
                    .map(|m| m.circle_id)
                    .collect(),
                _ => Vec::new(),
            };
            OpenPointDecision::MentionIntent {
                admitted: !matched.is_empty(),
                matched_circles: matched,
            }
        }
        OpenPoint::PhoneReach => {
            let reachable = !ctx.is_stranger
                && ctx
                    .actor
                    .is_some_and(|a| ctx.memberships.iter().any(|m| m.subject == a));
            let reason = if reachable {
                "area membership permits reach".to_string()
            } else {
                "no active area membership permits reach".to_string()
            };
            OpenPointDecision::PhoneReach { reachable, reason }
        }
        OpenPoint::WakeAdmit => {
            let mode = ctx.wake_stranger_mode();
            if !ctx.is_stranger
                && ctx
                    .actor
                    .is_some_and(|a| ctx.memberships.iter().any(|m| m.subject == a))
            {
                OpenPointDecision::WakeAdmit {
                    mode,
                    admitted: true,
                    routed: false,
                    notified: false,
                }
            } else {
                match mode {
                    WakeStrangerMode::Hold => OpenPointDecision::WakeAdmit {
                        mode,
                        admitted: false,
                        routed: false,
                        notified: false,
                    },
                    WakeStrangerMode::Route => OpenPointDecision::WakeAdmit {
                        mode,
                        admitted: false,
                        routed: true,
                        notified: false,
                    },
                    WakeStrangerMode::Notify => OpenPointDecision::WakeAdmit {
                        mode,
                        admitted: false,
                        routed: false,
                        notified: true,
                    },
                }
            }
        }
    }
}

/// One row per room: its place, its roles and its change log ([`room::RoomRoster`]).
pub const TABLE_ROOM: Name = Name::new("scope.room");
/// One opaque project id per linked extra room, keyed by the room id.
pub const TABLE_ROOM_PROJECT: Name = Name::new("scope.room_project");
pub const KIND_ROOM_PROJECT: Name = Name::new("scope.room_project");
/// One row per private thread: its place, its starter and its change log ([`thread::PrivateThread`]).
pub const TABLE_THREAD: Name = Name::new("scope.thread");
/// The kind of a room's row in [`TABLE_ROOM`].
pub const KIND_ROOM_ROSTER: Name = Name::new("scope.room_roster");
/// The kind of a private thread's row in [`TABLE_THREAD`].
pub const KIND_THREAD_AUDIENCE: Name = Name::new("scope.thread_audience");
/// One row per contact given a scope ([`contact::ContactScope`]), keyed by the contact's id.
pub const TABLE_CONTACT: Name = Name::new("scope.contact");
/// One row per published release derivative bound by `scope.release`, keyed by `derivative_id`.
pub const TABLE_RELEASE: Name = Name::new("scope.release");
/// The kind of a published release row in [`TABLE_RELEASE`].
pub const KIND_RELEASE: Name = Name::new("scope.release");
pub use house_agents::{KIND_HOUSE_AGENTS, TABLE_HOUSE_AGENTS};

/// One kind of row Scope keeps, as the Gate declares it to the Store. Scope cannot name the Store's
/// `KindDecl`; each of these is `KindDecl::new(kind, table, Shape::Table)` with the travel said here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeKind {
    pub kind: Name,
    pub table: Name,
    /// `None`: the rows travel to every machine of the vault. A local projection instead
    /// travels in the signed act from which each machine builds it.
    pub stays_on_one_machine: Option<&'static str>,
}

/// All Scope tables registered by the Gate, including projections of signed acts.
pub fn kinds() -> Vec<ScopeKind> {
    let mut kinds = body_kinds();
    kinds.push(ScopeKind {
        kind: KIND_ROOM_PROJECT,
        table: TABLE_ROOM_PROJECT,
        stays_on_one_machine: None,
    });
    kinds.push(ScopeKind {
        kind: description::TABLE_DESCRIPTION,
        table: description::TABLE_DESCRIPTION,
        stays_on_one_machine: Some("each machine reads the description from the signed making"),
    });
    kinds.push(ScopeKind {
        kind: house_agents::KIND_HOUSE_AGENTS,
        table: house_agents::TABLE_HOUSE_AGENTS,
        stays_on_one_machine: Some(
            "each machine projects the live admitted agents for the house room from its own fold",
        ),
    });
    kinds
}

/// Scope's primary tables. The room projections are registered separately in `kinds`.
pub fn body_kinds() -> Vec<ScopeKind> {
    let kind = |kind, table| ScopeKind { kind, table, stays_on_one_machine: None };
    vec![
        kind(KIND_ROOM_ROSTER, TABLE_ROOM),
        kind(KIND_THREAD_AUDIENCE, TABLE_THREAD),
        kind(Name::new("scope.contact_scope"), TABLE_CONTACT),
        kind(KIND_RELEASE, TABLE_RELEASE),
    ]
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("Scope's row bodies hold ids, names, numbers and lists, which always encode")
}

fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8], what: &str) -> Result<T, core_base::register::Refusal> {
    postcard::from_bytes(bytes).map_err(|e| core_base::register::Refusal::new(words::ROW_UNREADABLE, format!("{what} could not be read: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::human;
    use core_base::fingerprint::Purpose;

    const P: Purpose = Purpose::new("test.scope");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    #[test]
    fn open_point_direct_reach_tag_round_trips() {
        assert_eq!(OpenPoint::PhoneReach.as_str(), "direct.reach");
        assert_eq!(OpenPoint::parse("direct.reach"), Some(OpenPoint::PhoneReach));
        assert_eq!(OpenPoint::parse("checkin"), Some(OpenPoint::Checkin));
        assert_eq!(OpenPoint::parse("mention.intent"), Some(OpenPoint::MentionIntent));
        assert_eq!(OpenPoint::parse("wake.admit"), Some(OpenPoint::WakeAdmit));
    }

    #[test]
    fn inside_outside_and_the_stricter_of_two() {
        let w = id("world");
        let whole = Place::whole_world(w);
        let proj = Place { project: Axis::One(id("p1")), ..whole };
        let facet = Place { facet: Axis::One(id("f1")), ..whole };
        let other_proj = Place { project: Axis::One(id("p2")), ..whole };
        assert_eq!(proj.relation(&whole), Relation::Inside);
        assert_eq!(whole.relation(&proj), Relation::Contains);
        assert_eq!(proj.relation(&proj), Relation::Same);
        assert_eq!(proj.relation(&facet), Relation::Apart);
        let both = proj.stricter(&facet).unwrap();
        assert!(both.is_inside(&proj) && both.is_inside(&facet));
        assert_eq!(proj.stricter(&other_proj), None);
        assert_eq!(whole.stricter(&Place::whole_world(id("other world"))), None);
    }

    use crate::log::History;
    use crate::roles::RoomRoles;
    use crate::room::{RoomRoster, RoomState};
    use crate::thread::{PrivateThread};

    fn room_place() -> Place {
        Place { relationship: Axis::One(id("room")), ..Place::whole_world(id("world")) }
    }
    fn a_room() -> RoomRoster {
        let r = RoomRoster::make(id("room"), room_place(), RoomRoles::shipped(), &human(id("first")), Moment(1)).unwrap().roster;
        r.add(&human(id("first")), id("second"), History::Full, None, Moment(2)).unwrap().roster
    }

    #[test]
    fn the_invariants_words_and_kinds_are_declared_once() {
        assert!(room::ROOM_LIFE.faults(INVARIANTS).is_empty());
        assert!(thread::THREAD_LIFE.faults(INVARIANTS).is_empty());
        let mut b = core_base::register::RegisterBuilder::new("word");
        for w in words() {
            b.declare(&Name::new("scope"), w, ()).unwrap();
        }
        let mut k = core_base::register::RegisterBuilder::new("kind");
        for d in kinds() {
            assert!(d.kind.is_under(&Name::new("scope")) && d.table.is_under(&Name::new("scope")));
            k.declare(&Name::new("scope"), d.kind, ()).unwrap();
        }
    }

    #[test]
    fn sp_2_being_added_to_a_room_widens_nothing_an_agent_may_read_elsewhere() {
        let w = id("world");
        let project = Place { project: Axis::One(id("p")), ..Place::whole_world(w) };
        let from_grants = vec![Sight { place: project, window: Window::ALWAYS, floor: level::PRIVATE }];
        let room = a_room();
        let before = ScopeValue { reader: id("agent"), at: Moment(9), sights: from_grants.clone() };
        let room = room.add(&human(id("first")), id("agent"), History::Full, None, Moment(5)).unwrap().roster;
        let mut sights = from_grants;
        sights.extend(room.sights_of(&id("agent")));
        let after = ScopeValue { reader: id("agent"), at: Moment(9), sights };
        let elsewhere = [
            Place::whole_world(w),
            project,
            Place { facet: Axis::One(id("f")), ..Place::whole_world(w) },
            Place { relationship: Axis::One(id("other room")), ..Place::whole_world(w) },
            Place::whole_world(id("other world")),
        ];
        for p in elsewhere {
            for level in 0..=level::RESTRICTED {
                assert_eq!(before.admits(&p, Moment(6), level), after.admits(&p, Moment(6), level), "{p:?} at {level}");
            }
        }
        assert!(after.admits(&room_place(), Moment(6), level::SENSITIVE), "the room's own rows are shown");
    }

    /// SP-3, and SC4: what a reader is shown of a room or a private thread is what was written
    /// inside their recorded window; after a removal the window is shut for good.
    #[test]
    fn sp_3_someone_removed_is_shown_nothing_written_after_the_removal() {
        let room = a_room().remove(&human(id("first")), id("second"), Moment(50)).unwrap().roster;
        let second = ScopeValue { reader: id("second"), at: Moment(70), sights: room.sights_of(&id("second")) };
        assert!(second.admits(&room_place(), Moment(40), level::UNSTAMPED), "what was written while in stays readable");
        assert!(!second.admits(&room_place(), Moment(50), level::PUBLIC));
        assert!(!second.admits(&room_place(), Moment(60), level::PUBLIC));
        assert!(room.roster().member(&id("second")).is_none());
        // The same for a private thread.
        let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let t = PrivateThread::start(id("thread"), id("room"), place, &human(id("first")), Moment(1)).unwrap().roster;
        let t = t.add(&human(id("first")), id("second"), History::Full, Moment(2)).unwrap().roster;
        let t = t.remove(&human(id("first")), id("second"), Moment(30)).unwrap().roster;
        let second = ScopeValue { reader: id("second"), at: Moment(40), sights: t.sights_of(&id("second")) };
        assert!(second.admits(&place, Moment(20), level::SENSITIVE) && !second.admits(&place, Moment(35), level::PUBLIC));
    }

    #[test]
    fn sp_4_a_remove_that_meets_an_add_made_without_knowing_of_it_wins_both_ways_round() {
        // Two machines hold the same room: first (owner) and second (admin, in).
        let base = a_room().set_role(&human(id("first")), id("second"), roles::ADMIN, Moment(3)).unwrap().roster;
        // Machine X: first removes second. Machine Y, not knowing of it: second adds third, then third adds fourth.
        let x = base.remove(&human(id("first")), id("second"), Moment(10)).unwrap().roster;
        let y = base.add(&human(id("second")), id("third"), History::Full, None, Moment(11)).unwrap().roster;
        let y = y.add(&human(id("third")), id("fourth"), History::Full, None, Moment(12)).unwrap().roster;
        // Machine X again, not knowing of Y: first adds third and later removes them.
        let x = x.add(&human(id("first")), id("third"), History::FromNow, None, Moment(13)).unwrap().roster;
        let x = x.remove(&human(id("first")), id("third"), Moment(14)).unwrap().roster;
        let xy = x.merge(&y).unwrap();
        let yx = y.merge(&x).unwrap();
        assert_eq!(xy, yx, "the merge is the same both ways round");
        assert_eq!(xy.state_of(&id("second")), RoomState::Out);
        // Y's add of third met X's remove of third, made without knowing of it: the remove wins, and the
        // add gives no window; X's own add of third was ended by that remove.
        assert_eq!(xy.state_of(&id("third")), RoomState::Out);
        let third = xy.sights_of(&id("third"));
        assert_eq!(third.len(), 1);
        assert_eq!(third[0].window, Window { from: Some(Moment(13)), until: Some(Moment(14)) });
        // The fourth's add met no remove of fourth, and still counts for nothing: third, who added fourth, did so
        // without knowing of their own removal (GR-3's second half, carried in `log.rs`).
        assert_eq!(xy.state_of(&id("fourth")), RoomState::NotIn);
        // An add made after the remove, knowing of it, counts.
        let again = xy.add(&human(id("first")), id("second"), History::FromNow, None, Moment(20)).unwrap().roster;
        assert_eq!(again.state_of(&id("second")), RoomState::In);
        assert_eq!(again.merge(&x).unwrap(), again, "an older copy merged in changes nothing");
        // Roles set at once on two machines: the stricter stands.
        let r1 = again.set_role(&human(id("first")), id("second"), roles::ADMIN, Moment(21)).unwrap().roster;
        let r2 = again.set_role(&human(id("first")), id("second"), roles::OWNER, Moment(21)).unwrap().roster;
        assert_eq!(r1.merge(&r2).unwrap().role_of(&id("second")), Some(roles::ADMIN));
        assert_eq!(r2.merge(&r1).unwrap().role_of(&id("second")), Some(roles::ADMIN));
    }

    /// GR-3's second half for a roster: what someone did without knowing they had been removed
    /// counts for nothing once the two machines meet, and neither does what was built on it;
    /// what they did before the removal, and what others did, stands.
    #[test]
    fn sp_4_a_move_made_without_knowing_of_the_movers_own_removal_counts_for_nothing_nor_what_hangs_on_it() {
        let base = a_room().set_role(&human(id("first")), id("second"), roles::ADMIN, Moment(3)).unwrap().roster;
        let base = base.add(&human(id("second")), id("early"), History::Full, None, Moment(4)).unwrap().roster;
        // Machine X: the room's owner removes the admin. Machine Y, not knowing of it: the admin
        // adds a guest, and the guest adds a friend. Nobody removes either of the two.
        let x = base.remove(&human(id("first")), id("second"), Moment(10)).unwrap().roster;
        let x = x.add(&human(id("first")), id("by the owner"), History::Full, None, Moment(11)).unwrap().roster;
        let y = base.add(&human(id("second")), id("guest"), History::Full, None, Moment(12)).unwrap().roster;
        let y = y.add(&human(id("guest")), id("friend"), History::Full, None, Moment(14)).unwrap().roster;
        let xy = x.merge(&y).unwrap();
        assert_eq!(xy, y.merge(&x).unwrap(), "the same both ways round");
        for (who, state) in [("second", RoomState::Out), ("guest", RoomState::NotIn), ("friend", RoomState::NotIn), ("early", RoomState::In), ("by the owner", RoomState::In), ("first", RoomState::In)] {
            assert_eq!(xy.state_of(&id(who)), state, "{who}");
        }
        assert!(xy.sights_of(&id("guest")).is_empty() && xy.sights_of(&id("friend")).is_empty(), "no window was ever given");
        // On machine Y alone, before the two meet, the moves counted: nothing was known of the removal.
        assert_eq!((y.state_of(&id("guest")), y.state_of(&id("friend"))), (RoomState::In, RoomState::In));
        // Someone the vault's Owner adds from outside the room has no add of their own to lean on, and stands.
        let z = xy.add_by(&human(id("the owner of the vault")), VaultStanding::Owner, id("friend"), History::FromNow, None, Moment(20)).unwrap().roster;
        assert_eq!(z.state_of(&id("friend")), RoomState::In);
    }

    // Guards SP-4: an add needing a promotion must fall with it when the logs meet.
    #[test]
    fn an_add_that_needed_a_promotion_falls_with_the_promotion_when_the_logs_meet() {
        let (maker, second, member) = (human(id("maker")), human(id("second owner")), human(id("member")));
        let base = RoomRoster::make(id("room"), room_place(), RoomRoles::shipped(), &maker, Moment(1)).unwrap().roster;
        let base = base.add(&maker, second.who, History::Full, Some(roles::OWNER), Moment(2)).unwrap().roster;
        let base = base.add(&maker, member.who, History::Full, None, Moment(3)).unwrap().roster;
        let x = base.remove(&maker, second.who, Moment(10)).unwrap().roster;
        let y = base.set_role(&second, member.who, roles::OWNER, Moment(12)).unwrap().roster;
        let y = y.add(&member, id("by the promotion"), History::Full, Some(roles::ADMIN), Moment(13)).unwrap().roster;
        let y = y.add(&member, id("by the member"), History::Full, None, Moment(14)).unwrap().roster;
        assert_eq!(y.state_of(&id("by the promotion")), RoomState::In, "counted alone, before the logs meet");
        let xy = x.merge(&y).unwrap();
        assert_eq!(xy.role_of(&member.who), Some(roles::MEMBER), "the promotion falls with its maker");
        assert_eq!(xy.state_of(&id("by the promotion")), RoomState::NotIn, "an add needing the promotion falls with it");
        assert_eq!(xy.state_of(&id("by the member")), RoomState::In, "a plain member add stands");
    }

    #[test]
    fn sc_5_an_erased_person_is_never_restored_by_a_late_add_both_ways_round() {
        let base = a_room();
        // Machine X: second is erased from the vault. Machine Y, not knowing of it: second leaves and first adds them again.
        let x = base.erase(id("second"), id("first"), Moment(10)).roster;
        let y = base.leave(&human(id("second")), Moment(9)).unwrap().roster;
        let y = y.add(&human(id("first")), id("second"), History::FromNow, None, Moment(11)).unwrap().roster;
        let xy = x.merge(&y).unwrap();
        assert_eq!(xy, y.merge(&x).unwrap(), "the merge is the same both ways round");
        assert_eq!(xy.state_of(&id("second")), RoomState::NotIn);
        assert!(xy.sights_of(&id("second")).is_empty() && xy.roster().member(&id("second")).is_none(), "no membership and no window of the past");
        assert_eq!(xy.add(&human(id("first")), id("second"), History::Full, None, Moment(20)).unwrap_err().word, words::PERSON_ERASED);
        assert_eq!(xy.state_of(&id("first")), RoomState::In, "nobody else is touched");
        assert_eq!(RoomRoster::from_bytes(&xy.to_bytes()).unwrap(), xy, "the line is kept in the room's own row");
        // The same in a private thread.
        let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let t = PrivateThread::start(id("thread"), id("room"), place, &human(id("first")), Moment(1)).unwrap().roster;
        let late = t.add(&human(id("first")), id("second"), History::Full, Moment(2)).unwrap().roster;
        let t = t.erase(id("second"), id("first"), Moment(3)).roster.merge(&late).unwrap();
        assert!(t.sights_of(&id("second")).is_empty());
        assert_eq!(t.add(&human(id("first")), id("second"), History::Full, Moment(4)).unwrap_err().word, words::PERSON_ERASED);
    }

    // Guards against a guest added under a fallen promotion still reading the room.
    #[test]
    fn sp_4_an_add_that_needed_a_promotion_falls_with_it() {
        let (maker, second, member) = (human(id("maker")), human(id("second")), human(id("member")));
        let base = RoomRoster::make(id("room"), room_place(), RoomRoles::shipped(), &maker, Moment(1)).unwrap().roster;
        let base = base.add(&maker, second.who, History::Full, Some(roles::OWNER), Moment(2)).unwrap().roster;
        let base = base.add(&maker, member.who, History::Full, None, Moment(3)).unwrap().roster;
        let x = base.remove(&maker, second.who, Moment(10)).unwrap().roster;
        let y = base.set_role(&second, member.who, roles::OWNER, Moment(11)).unwrap().roster;
        let y = y.add(&member, id("by the promotion"), History::Full, Some(roles::ADMIN), Moment(12)).unwrap().roster;
        let y = y.add(&member, id("by the member"), History::Full, None, Moment(13)).unwrap().roster;
        assert_eq!(y.state_of(&id("by the promotion")), RoomState::In, "the promotion carries it on its own machine");
        let xy = x.merge(&y).unwrap();
        assert_eq!(xy.role_of(&member.who), Some(roles::MEMBER), "the promotion by someone removed counts for nothing");
        assert_eq!(xy.state_of(&id("by the promotion")), RoomState::NotIn);
        assert_eq!(xy.state_of(&id("by the member")), RoomState::In, "an add needing no promotion stands");
    }
}

#[cfg(test)]
mod replay_properties {
    use crate::ancestry::{inside_along, meet_along};
    use crate::audience::Shown;
    use crate::log::History;
    use crate::reader::{Proved, reader_scope, resumed};
    use crate::roles::{ADMIN, MEMBER, OWNER, RoomRoles};
    use crate::room::{RoomRoster, RoomState};
    use crate::route::{Carry, Route};
    use crate::test_values::{band, human, id, place, shown, sight};
    use crate::{Axis, Moment, ParentChain, Place, Relation, ScopeValue, ScopeValueRules, Sight, Window, level, words};
    use core_base::fingerprint::Id;
    use core_base::register::Name;
    use proptest::collection::vec;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    fn axis_inside(a: &Axis, b: &Axis) -> bool {
        match (*a, *b) {
            (_, Axis::Whole) => true,
            (Axis::Whole, Axis::One(_)) => false,
            (Axis::One(x), Axis::One(y)) => x == y,
        }
    }

    fn place_inside(a: &Place, b: &Place) -> bool {
        a.world == b.world
            && axis_inside(&a.facet, &b.facet)
            && axis_inside(&a.relationship, &b.relationship)
            && axis_inside(&a.project, &b.project)
    }

    fn axis_meet(a: &Axis, b: &Axis) -> Option<Axis> {
        match (*a, *b) {
            (Axis::Whole, x) | (x, Axis::Whole) => Some(x),
            (Axis::One(x), Axis::One(y)) if x == y => Some(Axis::One(x)),
            _ => None,
        }
    }

    fn place_meet(a: &Place, b: &Place) -> Option<Place> {
        if a.world != b.world {
            return None;
        }
        Some(Place {
            world: a.world,
            facet: axis_meet(&a.facet, &b.facet)?,
            relationship: axis_meet(&a.relationship, &b.relationship)?,
            project: axis_meet(&a.project, &b.project)?,
        })
    }

    fn relation_of(a: &Place, b: &Place) -> Relation {
        match (place_inside(a, b), place_inside(b, a)) {
            (true, true) => Relation::Same,
            (true, false) => Relation::Inside,
            (false, true) => Relation::Contains,
            (false, false) => Relation::Apart,
        }
    }

    fn at_project(project: u8, facet: u8) -> Place {
        Place {
            project: Axis::One(id(&format!("proj{project}"))),
            facet: if facet == 0 { Axis::Whole } else { Axis::One(id(&format!("facet{facet}"))) },
            ..Place::whole_world(id("world"))
        }
    }

    fn proj_place() -> impl Strategy<Value = Place> {
        (0..6u8, 0..2u8).prop_map(|(p, f)| at_project(p, f))
    }

    proptest::proptest! {
        #![proptest_config(ProptestConfig {
            rng_seed: proptest::test_runner::RngSeed::Fixed(0x5343_2301),
            ..ProptestConfig::default()
        })]

        #[test]
        fn place_relation_and_meet_match_the_axis_oracle(a in place(), b in place(), c in place()) {
            prop_assert_eq!(a.is_inside(&b), place_inside(&a, &b));
            prop_assert_eq!(b.is_inside(&a), place_inside(&b, &a));
            prop_assert_eq!(a.relation(&b), relation_of(&a, &b));
            prop_assert_eq!(b.relation(&a), relation_of(&b, &a));
            prop_assert_eq!(a.stricter(&b), place_meet(&a, &b));
            prop_assert_eq!(a.stricter(&b), b.stricter(&a));
            prop_assert_eq!(a.stricter(&b).and_then(|m| m.stricter(&c)), b.stricter(&c).and_then(|m| a.stricter(&m)));
            prop_assert_eq!(a.stricter(&a), Some(a));
            if place_inside(&a, &b) && place_inside(&b, &c) {
                prop_assert!(a.is_inside(&c), "inside is not transitive");
            }
            if let Some(m) = a.stricter(&b) {
                prop_assert!(place_inside(&m, &a) && place_inside(&m, &b), "the meet is not inside both");
            }
            if place_inside(&c, &a) && place_inside(&c, &b) {
                prop_assert!(a.stricter(&b).is_some_and(|m| place_inside(&c, &m)), "a place inside both is outside their meet");
            }
        }

        #[test]
        fn ancestry_keeps_the_nearest_occurrence_in_any_order(
            extra in vec((1..=3u32, 1..6u8), 0..5),
            a in proj_place(),
            b in proj_place(),
        ) {
            let mut entries = vec![(0u32, at_project(0, 0))];
            entries.extend(extra.into_iter().map(|(d, p)| (d, at_project(p, 0))));
            let chain = ParentChain { ancestors: entries.clone() };
            let mut best: BTreeMap<Id, u32> = BTreeMap::new();
            for (d, p) in &entries {
                if let Axis::One(project) = p.project {
                    let seen = best.entry(project).or_insert(*d);
                    *seen = (*seen).min(*d);
                }
            }
            let mut want_projects: Vec<(u32, Id)> = best.into_iter().map(|(p, d)| (d, p)).collect();
            want_projects.sort();
            prop_assert_eq!(chain.projects(), want_projects);
            let mut sorted = entries.clone();
            sorted.sort();
            let mut want_nearest: Vec<Place> = Vec::new();
            for (_, p) in sorted {
                if !want_nearest.contains(&p) {
                    want_nearest.push(p);
                }
            }
            prop_assert_eq!(chain.nearest_first(), want_nearest);
            let reversed = ParentChain { ancestors: entries.iter().rev().copied().collect() };
            prop_assert_eq!(reversed.projects(), chain.projects());
            prop_assert_eq!(reversed.nearest_first(), chain.nearest_first());
            prop_assert_eq!(inside_along(&a, &b, &reversed), inside_along(&a, &b, &chain));
            prop_assert_eq!(meet_along(&a, &b, &reversed), meet_along(&a, &b, &chain));
            prop_assert_eq!(inside_along(&a, &b, &ParentChain::default()), a.is_inside(&b));
            prop_assert_eq!(meet_along(&a, &b, &ParentChain::default()), a.stricter(&b));
            prop_assert!(inside_along(&a, &a, &chain), "a place is inside itself along any chain");
            prop_assert_eq!(meet_along(&a, &b, &chain), meet_along(&b, &a, &chain));
            if let Some(m) = meet_along(&a, &b, &chain) {
                prop_assert!(inside_along(&m, &a, &chain) && inside_along(&m, &b, &chain), "the meet along the chain is outside a side");
            }
        }

        #[test]
        fn routes_partition_in_input_order_and_widen_monotonically(
            carries in vec((place(), band()), 0..4),
            extra in (place(), band()),
            rows in vec(shown(), 0..6),
        ) {
            let mk = |list: Vec<Carry>| Route { name: Name::new("route.test"), carries: list };
            let first = mk(carries.iter().map(|(bound, floor)| Carry { bound: *bound, floor: *floor }).collect());
            let mut wider_carries = first.carries.clone();
            wider_carries.push(Carry { bound: extra.0, floor: extra.1 });
            let wider = mk(wider_carries);
            let travels_on = |route: &Route, row: &Shown| {
                route.carries.iter().any(|c| row.place.is_inside(&c.bound) && row.level <= c.floor)
            };
            let empty = mk(vec![]);
            prop_assert!(empty.sort(&rows).travels.is_empty(), "an empty route let a row travel");
            prop_assert_eq!(empty.sort(&rows).withheld, rows.iter().map(|r| r.row).collect::<Vec<_>>());
            for route in [&first, &wider] {
                let sorted = route.sort(&rows);
                prop_assert_eq!(&sorted.travels, &rows.iter().filter(|r| travels_on(route, r)).map(|r| r.row).collect::<Vec<_>>());
                prop_assert_eq!(&sorted.withheld, &rows.iter().filter(|r| !travels_on(route, r)).map(|r| r.row).collect::<Vec<_>>());
                prop_assert_eq!(sorted.travels.len() + sorted.withheld.len(), rows.len());
            }
            for row in &rows {
                let inside_any = first.carries.iter().any(|c| row.place.is_inside(&c.bound));
                let verdict = first.check(&row.place, row.level);
                if !inside_any {
                    prop_assert_eq!(verdict.err().map(|r| r.word), Some(words::ROUTE_OUTSIDE));
                } else if travels_on(&first, row) {
                    prop_assert!(verdict.is_ok(), "a containing carry holds the row, yet it was refused");
                } else {
                    prop_assert_eq!(verdict.err().map(|r| r.word), Some(words::ROUTE_LEVEL));
                }
                if first.may_carry(&row.place, row.level) {
                    prop_assert!(wider.may_carry(&row.place, row.level), "widening a route refused a row it let travel");
                }
            }
        }

        #[test]
        fn room_moves_preserve_roles_and_history_windows(
            ops in vec((0..4u8, 0..3u8, any::<bool>(), 0..3u8), 1..=12),
        ) {
            let maker_id = id("maker");
            let maker = human(maker_id);
            let people: Vec<Id> = std::iter::once(maker_id)
                .chain((0..3u8).map(|n| id(&format!("p{n}"))))
                .chain(std::iter::once(id("never")))
                .collect();
            let room_id = id("room");
            let room_place = Place { relationship: Axis::One(id("room-place")), ..Place::whole_world(id("world")) };
            let mut room = RoomRoster::make(room_id, room_place, RoomRoles::shipped(), &maker, Moment(1)).unwrap().roster;
            let mut states = vec![RoomState::NotIn; people.len()];
            states[0] = RoomState::In;
            let mut model_roles: Vec<Option<Name>> = vec![None; people.len()];
            model_roles[0] = Some(OWNER.clone());
            // Keep the add moment separately: a full-history sight starts before its add.
            let mut model_windows: Vec<Vec<(Moment, Window)>> = vec![Vec::new(); people.len()];
            model_windows[0].push((Moment(1), Window::ALWAYS));
            let add_role = |sel_role: u8| match sel_role { 0 => None, 1 => Some(MEMBER.clone()), _ => Some(ADMIN.clone()) };
            let named_role = |sel_role: u8| match sel_role { 0 => MEMBER.clone(), 1 => ADMIN.clone(), _ => OWNER.clone() };
            for (step, (kind, sel_target, full, sel_role)) in ops.into_iter().enumerate() {
                let at = Moment(10 * (step as u64 + 1));
                let who_idx = 1 + sel_target as usize;
                let who = people[who_idx];
                let role_opt = add_role(sel_role);
                let set_role = named_role(sel_role);
                let before_len = room.log().len();
                let before_roster = room.roster();
                let predicted = match kind {
                    0 => states[who_idx] != RoomState::In,
                    _ => states[who_idx] == RoomState::In,
                };
                let outcome = match kind {
                    0 => room.add(&maker, who, if full { History::Full } else { History::FromNow }, role_opt.clone(), at).map(|c| c.roster),
                    1 => room.remove(&maker, who, at).map(|c| c.roster),
                    2 => room.leave(&human(who), at).map(|c| c.roster),
                    _ => room.set_role(&maker, who, set_role.clone(), at).map(|c| c.roster),
                };
                prop_assert_eq!(outcome.is_ok(), predicted);
                match outcome {
                    Ok(next) => {
                        room = next;
                        prop_assert_eq!(room.log().len(), before_len + 1);
                        match kind {
                            0 => {
                                states[who_idx] = RoomState::In;
                                model_roles[who_idx] = Some(role_opt.clone().unwrap_or_else(|| MEMBER.clone()));
                                model_windows[who_idx].push((at, Window { from: if full { None } else { Some(at) }, until: None }));
                            }
                            1 | 2 => {
                                states[who_idx] = RoomState::Out;
                                model_roles[who_idx] = None;
                                if let Some(open) = model_windows[who_idx].iter_mut().rev().find(|(_, w)| w.until.is_none()) {
                                    open.1.until = Some(at);
                                }
                            }
                            _ => model_roles[who_idx] = Some(set_role.clone()),
                        }
                    }
                    Err(_) => {
                        prop_assert_eq!(room.log().len(), before_len);
                        prop_assert_eq!(room.roster(), before_roster);
                    }
                }
                for (idx, person) in people.iter().enumerate() {
                    prop_assert_eq!(room.state_of(person), states[idx]);
                    prop_assert_eq!(room.role_of(person), model_roles[idx].clone());
                    let mut ordered = model_windows[idx].clone();
                    ordered.sort_by_key(|(add_at, w)| (w.from, *add_at));
                    let want_windows: Vec<Window> = ordered.iter().map(|(_, w)| *w).collect();
                    let got_sights = room.sights_of(person);
                    prop_assert!(got_sights.iter().all(|s| s.place == room_place && s.floor == level::RESTRICTED));
                    prop_assert_eq!(got_sights.iter().map(|s| s.window).collect::<Vec<_>>(), want_windows);
                    if states[idx] == RoomState::Out {
                        if let Some(until) = model_windows[idx].last().and_then(|(_, w)| w.until) {
                            let value = ScopeValue { reader: *person, at: Moment(9999), sights: got_sights.clone() };
                            prop_assert!(!value.admits(&room_place, until, level::PUBLIC), "someone out still sees rows written at their removal");
                        }
                    }
                }
                let got_members: BTreeMap<Id, (Window, Option<Name>)> =
                    room.roster().members.iter().map(|m| (m.who, (m.window, m.role.clone()))).collect();
                let mut want_members: BTreeMap<Id, (Window, Option<Name>)> = BTreeMap::new();
                for (idx, person) in people.iter().enumerate() {
                    if states[idx] == RoomState::In {
                        let current = model_windows[idx].iter().rev().find(|(_, w)| w.until.is_none()).map(|(_, w)| *w).unwrap();
                        want_members.insert(*person, (current, model_roles[idx].clone()));
                    }
                }
                prop_assert_eq!(room.roster().of, room_id);
                prop_assert_eq!(got_members, want_members);
            }
        }

        #[test]
        fn proved_sights_are_canonical_and_resumption_requires_the_same_reader(
            sights_a in vec(sight(), 0..4),
            sights_b in vec(sight(), 0..4),
            same_reader in any::<bool>(),
            row in shown(),
        ) {
            let canon = |sights: &[Sight]| reader_scope(id("canon"), Moment(50), Proved::Sights(sights));
            let value = canon(&sights_a);
            let mut reversed = sights_a.clone();
            reversed.reverse();
            prop_assert_eq!(&canon(&reversed), &value);
            if let Some(first) = sights_a.first() {
                let mut doubled = sights_a.clone();
                doubled.push(*first);
                prop_assert_eq!(&canon(&doubled), &value);
            }
            prop_assert!(value.sights.iter().all(|s| s.floor <= level::RESTRICTED));
            let raw = ScopeValue {
                reader: id("canon"),
                at: Moment(50),
                sights: sights_a.iter().map(|s| Sight { floor: s.floor.min(level::RESTRICTED), ..*s }).collect(),
            };
            prop_assert_eq!(value.admits(&row.place, row.written, row.level), raw.admits(&row.place, row.written, row.level));
            let saved_who = id("saved");
            let now_who = if same_reader { saved_who } else { id("now") };
            let saved = reader_scope(saved_who, Moment(50), Proved::Sights(&sights_a));
            let now = reader_scope(now_who, Moment(60), Proved::Sights(&sights_b));
            let lane = resumed(&saved, &now);
            prop_assert_eq!(lane.reader, now_who);
            prop_assert_eq!(lane.at, Moment(60));
            if same_reader {
                prop_assert_eq!(
                    lane.admits(&row.place, row.written, row.level),
                    saved.admits(&row.place, row.written, row.level) && now.admits(&row.place, row.written, row.level)
                );
            } else {
                prop_assert!(lane.sights.is_empty(), "another reader's saved lane resumed as something");
            }
        }
    }
}
