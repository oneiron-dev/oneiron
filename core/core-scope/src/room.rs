//! The roster of a room (step 3, 1.1, rows 1 to 3; step 2, 3.12): its member list as the fold of
//! its change log, the roles inside it, and the place its own rows are written at.
//!
//! A row body (table [`crate::TABLE_ROOM`]) and pure moves: each move takes the roster as it is
//! and gives the roster after it plus the one line it adds. The Gate writes them.
//! A project's home room is not kept here: its people are the project's, and the Gate hands
//! Project's roster to the audience rule (step 2, 3.12).
// OPEN[S1-Q1]: under B (all of talk in the core) this roster stays as it is; under A how talk behaves (mentions, hosts, claims) is the talk pack's, which asks for these moves.
// CHOICE[C10]: Scope keeps room and private thread rosters; the four ways of recording who is in a place stay.

use crate::log::{
    Basis, Change, ChangeId, ChangeLog, ChangeWhat, History, MemberFold, RoleRules, RoomStatus,
};
use crate::roles::{Power, RoomRoles};
use crate::{Actor, ActorKind, Member, Place, Roster, Sight, VaultStanding, level, words};
use crate::{Moment, decode, encode};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Life, Name, Refusal, Row};
use core_rows::store::{RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The committed association of an extra room. It grants no reach in either direction.
pub fn linked_project(view: &dyn View, room: Id) -> Option<Id> {
    view.get(&RowKey::by_id(crate::TABLE_ROOM_PROJECT, room))?.read()
}

/// The states of one person in one room (step 3, 1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomState {
    /// Never added.
    NotIn,
    In,
    /// Added once, then left or removed. What they wrote stays.
    Out,
}

/// The moves of step 3's room rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomMove {
    Add,
    SetRole,
    Leave,
    Remove,
}

pub static ROOM_LIFE: Life<RoomState, RoomMove> = Life {
    of: "Scope, step 3 1.1 (the room)",
    rows: &[
        Row { from: RoomState::NotIn, by: RoomMove::Add, to: RoomState::In, keeps: &["SP-2", "SP-4"] },
        Row { from: RoomState::In, by: RoomMove::SetRole, to: RoomState::In, keeps: &["SP-2"] },
        Row { from: RoomState::In, by: RoomMove::Leave, to: RoomState::Out, keeps: &["SP-3", "SP-4"] },
        Row { from: RoomState::In, by: RoomMove::Remove, to: RoomState::Out, keeps: &["SP-3", "SP-4"] },
        // TRIAL[scope-2]: the room's table has no move out of "out"; read as the thread's row says ("never added, or out"), so someone who left may be added again.
        Row { from: RoomState::Out, by: RoomMove::Add, to: RoomState::In, keeps: &["SP-2", "SP-4"] },
    ],
};

/// The Setting that lets an agent join a room by itself (design chapter 8, the roster's table: "By
/// default an agent joins only by a mention or a task; a Setting lets it join by itself"). The
/// Gate declares it in Setting's catalogue and hands its value in; Scope reads no Setting.
pub const SETTING_AGENT_JOINS_BY_ITSELF: Name = Name::new("scope.room.agent_joins_by_itself");

/// An erased person is added to no roster again, unless People let them back in (`let_back_in`, handed in by the Gate).
pub(crate) fn refuse_erased(log: &ChangeLog, who: &Id, let_back_in: bool) -> Result<(), Refusal> {
    match log.is_erased(who) && !let_back_in {
        true => Err(Refusal::new(words::PERSON_ERASED, format!("{who} was erased from the vault and is added to no roster until People lets them back in"))),
        false => Ok(()),
    }
}

/// A roster after a move, and the one line the move added to its log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed<T> {
    pub roster: T,
    pub line: Change,
}

/// Why a room roster move was refused: either the mover lacks authority on this room
/// (`require_powers`), or an independent rule refused the move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomMoveRefusal {
    Authority(Refusal),
    Other(Refusal),
}

impl RoomMoveRefusal {
    pub fn into_refusal(self) -> Refusal {
        match self {
            Self::Authority(r) | Self::Other(r) => r,
        }
    }
}

const PURPOSE_ROOM: Purpose = Purpose::new("scope.room.id");

/// The stored roster of one room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomRoster {
    room: Id,
    /// The place the room's own rows are written at, given when the room is made.
    // TRIAL[scope-1]: no axis of a place names a room; the room's place is handed in when it is made and must be no wider than the room.
    place: Place,
    roles: RoomRoles,
    log: ChangeLog,
    /// The id of the call that made the room, when its making named one ([`Self::make_seeded`]).
    seed: Option<Id>,
}

/// The fingerprint of a making: its parts, and the seed of the call that made it when it named
/// one. A making that names no seed keeps the id it had without one.
pub(crate) fn making_id(purpose: Purpose, parts: &[&[u8]], seed: Option<&Id>) -> Id {
    let seed = seed.map(Id::to_stored);
    let mut all = parts.to_vec();
    all.extend(seed.iter().map(|s| &s[..]));
    Id::of(purpose, &all)
}

impl RoomRoster {
    /// A new room: its maker is its first member, with the first role of `roles`, and sees its
    /// whole history.
    // TRIAL[scope-3]: step 3's table has no row for making a room; the maker's add is written as the first add, by the maker, in an act of its own kind that the roster is bound to.
    // OPEN[C-01]: when a project carries a default world, the world of a room's place comes from its project; until then the Gate hands the place in.
    pub fn make(room: Id, place: Place, roles: RoomRoles, maker: &Actor, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        roles.check()?;
        let empty = RoomRoster { room, place, roles, log: ChangeLog::new(room), seed: None };
        ROOM_LIFE.go(RoomState::NotIn, RoomMove::Add, RoomState::In)?;
        let role = empty.roles.first().cloned();
        let (log, line) = empty.log.write(at, maker.who, Basis::Outside, ChangeWhat::Add { who: maker.who, history: History::Full, role });
        Ok(Changed { roster: RoomRoster { log, ..empty }, line })
    }

    /// The id of the room `maker` makes at `place` with `roles` at `at`: the fingerprint of its
    /// making. So one id is one making: two acts that make the same id carry the same room, and
    /// neither the order they arrive in nor a second maker chooses its place or its roles.
    pub fn id_of(place: &Place, roles: &RoomRoles, maker: &Id, at: Moment) -> Id {
        Self::id_seeded(place, roles, maker, at, None)
    }

    fn id_seeded(place: &Place, roles: &RoomRoles, maker: &Id, at: Moment, seed: Option<&Id>) -> Id {
        making_id(PURPOSE_ROOM, &[&encode(place), &encode(roles), &maker.to_stored(), &at.0.to_le_bytes()], seed)
    }

    /// [`Self::make`] of the room whose id its making gives ([`Self::id_of`]), with no seed.
    pub fn make_at(place: Place, roles: RoomRoles, maker: &Actor, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        Self::make_seeded(place, roles, maker, at, None)
    }

    /// [`Self::make`] of the room whose id is the fingerprint of its making and of `seed`: the
    /// call a body makes, with the id of its call (known before any act is signed) as the seed,
    /// and the one the fold of `scope.room.made` judges a room by. One maker's two makings at one
    /// place with one role table in one moment are two rooms when their calls differ, and the
    /// same call made again is the same room.
    pub fn make_seeded(place: Place, roles: RoomRoles, maker: &Actor, at: Moment, seed: Option<Id>) -> Result<Changed<RoomRoster>, Refusal> {
        let made = Self::make(Self::id_seeded(&place, &roles, &maker.who, at, seed.as_ref()), place, roles, maker, at)?;
        Ok(Changed { roster: RoomRoster { seed, ..made.roster }, line: made.line })
    }

    pub fn room(&self) -> Id {
        self.room
    }
    pub fn seed(&self) -> Option<Id> {
        self.seed
    }
    pub fn place(&self) -> &Place {
        &self.place
    }
    pub fn roles(&self) -> &RoomRoles {
        &self.roles
    }
    pub fn log(&self) -> &ChangeLog {
        &self.log
    }
    /// The earliest moment recorded in this room's roster log (its creation time).
    pub fn made_at(&self) -> Option<Moment> {
        self.log.lines().map(Change::at).min()
    }

    pub(crate) fn fold(&self) -> BTreeMap<Id, MemberFold> {
        self.log.fold(&self.roles)
    }

    fn state_in(fold: &BTreeMap<Id, MemberFold>, who: &Id) -> RoomState {
        match fold.get(who) {
            None => RoomState::NotIn,
            Some(f) if f.is_in => RoomState::In,
            Some(f) if !f.windows.is_empty() || f.earliest_end.is_some() => RoomState::Out,
            Some(_) => RoomState::NotIn,
        }
    }

    fn state_in_with_implicit(
        &self,
        fold: &BTreeMap<Id, MemberFold>,
        who: &Id,
        implicit_member: bool,
    ) -> RoomState {
        match fold.get(who) {
            Some(f) if f.is_in => RoomState::In,
            Some(f) if !f.windows.is_empty() || f.earliest_end.is_some() => RoomState::Out,
            _ if implicit_member && !self.log.is_erased(who) => RoomState::In,
            _ => RoomState::NotIn,
        }
    }

    pub fn state_of(&self, who: &Id) -> RoomState {
        Self::state_in(&self.fold(), who)
    }

    /// State of `who` in this room, treating `who` as implicitly in when `implicit_member` is true
    /// (live admitted agent on the house room) unless the room log has explicitly removed, left,
    /// or erased `who`.
    pub fn state_of_with_implicit(&self, who: &Id, implicit_member: bool) -> RoomState {
        self.state_in_with_implicit(&self.fold(), who, implicit_member)
    }

    /// The role of a member now.
    pub fn role_of(&self, who: &Id) -> Option<Name> {
        self.fold().get(who).filter(|f| f.is_in).and_then(|f| f.role.clone())
    }

    /// The vault's Owner is the implicit owner of every room: in it or not, an Owner of the vault
    /// holds every power there. Anyone else moves by the role they hold in the room. Gives what
    /// the mover stands on: the Owner on their standing in the vault, in the room or not.
    fn require_powers(&self, fold: &BTreeMap<Id, MemberFold>, actor: &Actor, standing: VaultStanding, what: &ChangeWhat) -> Result<Basis, Refusal> {
        if standing == VaultStanding::Owner {
            return Ok(Basis::Outside);
        }
        let Some(f) = fold.get(&actor.who).filter(|f| f.is_in) else {
            return Err(Refusal::new(words::NOT_A_MEMBER, format!("{} is not in the room {}", actor.who, self.room)));
        };
        if let Some(power) = powers_for(&self.roles, what).iter().find(|power| !self.roles.allows(f.role.as_ref(), **power)) {
            return Err(Refusal::new(
                words::ROLE_LACKS_POWER,
                format!("the role of {} in the room {} does not allow {power:?}", actor.who, self.room),
            ));
        }
        Ok(Basis::Roster)
    }

    /// Adds `who`, by a member whose role allows it. An agent is added by a mention or by a task
    /// given to it there; it never joins on its own (ARCH-0006a `#rooms-threads`, item 6). Naming a
    /// role other than the one given on add needs the power to set roles.
    pub fn add(&self, actor: &Actor, who: Id, history: History, role: Option<Name>, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        self.add_by(actor, VaultStanding::Other, who, history, role, at)
    }

    /// [`Self::add`] by a mover whose standing in the vault the Gate proved.
    pub fn add_by(&self, actor: &Actor, standing: VaultStanding, who: Id, history: History, role: Option<Name>, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        self.add_judged(actor, standing, who, history, role, at, false)
    }

    /// [`Self::add_by`] of a person this room's log holds erased and whom People let back in, as the act knew it: the
    /// Gate calls it only on People's answer (`erased_before` says no after a put-out). It adds as any add does, under
    /// the same powers and roles; it can NOT bring back a window from before the erasure, nor add anyone People still
    /// holds out.
    pub fn add_let_back_in(&self, actor: &Actor, standing: VaultStanding, who: Id, history: History, role: Option<Name>, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        self.add_judged(actor, standing, who, history, role, at, true)
    }

    /// [`Self::add_by`] distinguishing a mover-authority refusal from every other refusal.
    pub fn add_by_checked(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        who: Id,
        history: History,
        role: Option<Name>,
        at: Moment,
    ) -> Result<Changed<RoomRoster>, RoomMoveRefusal> {
        self.add_judged_checked(actor, standing, who, history, role, at, false)
    }

    /// [`Self::add_let_back_in`] distinguishing a mover-authority refusal from every other refusal.
    pub fn add_let_back_in_checked(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        who: Id,
        history: History,
        role: Option<Name>,
        at: Moment,
    ) -> Result<Changed<RoomRoster>, RoomMoveRefusal> {
        self.add_judged_checked(actor, standing, who, history, role, at, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_judged(&self, actor: &Actor, standing: VaultStanding, who: Id, history: History, role: Option<Name>, at: Moment, let_back_in: bool) -> Result<Changed<RoomRoster>, Refusal> {
        self.add_judged_checked(actor, standing, who, history, role, at, let_back_in)
            .map_err(RoomMoveRefusal::into_refusal)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_judged_checked(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        who: Id,
        history: History,
        role: Option<Name>,
        at: Moment,
        let_back_in: bool,
    ) -> Result<Changed<RoomRoster>, RoomMoveRefusal> {
        if actor.who == who && actor.kind == ActorKind::Agent {
            return Err(RoomMoveRefusal::Other(self.joins_only_when_added(&who)));
        }
        let fold = self.fold();
        let role = role.unwrap_or_else(|| self.roles.on_add().clone());
        let what = ChangeWhat::Add { who, history, role: Some(role.clone()) };
        let on = self
            .require_powers(&fold, actor, standing, &what)
            .map_err(RoomMoveRefusal::Authority)?;
        refuse_erased(&self.log, &who, let_back_in).map_err(RoomMoveRefusal::Other)?;
        if self.roles.get(&role).is_none() {
            return Err(RoomMoveRefusal::Other(Refusal::new(
                words::UNKNOWN_ROLE,
                format!("the room {} declares no role {role}", self.room),
            )));
        }
        ROOM_LIFE
            .go(Self::state_in(&fold, &who), RoomMove::Add, RoomState::In)
            .map_err(RoomMoveRefusal::Other)?;
        Ok(self.with(at, actor.who, on, what))
    }

    fn joins_only_when_added(&self, agent: &Id) -> Refusal {
        Refusal::new(
            words::AGENT_NEVER_JOINS_ALONE,
            format!("the agent {agent} joins the room {} only by a mention or a task; the Setting {SETTING_AGENT_JOINS_BY_ITSELF} lets an agent join by itself", self.room),
        )
    }

    /// An agent joins by itself: only while [`SETTING_AGENT_JOINS_BY_ITSELF`] is on (`setting_is_on`
    /// is its value, handed in). It needs no role to do so, joins from now and gets the role given
    /// on add; the rest of an add holds (an erased person stays out, the table decides the move).
    pub fn join_by_itself(&self, agent: &Actor, setting_is_on: bool, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        if agent.kind != ActorKind::Agent {
            return Err(Refusal::new(words::NOT_A_MEMBER, format!("{} is not in the room {}; a person is in a room when someone there adds them", agent.who, self.room)));
        }
        if !setting_is_on {
            return Err(self.joins_only_when_added(&agent.who));
        }
        refuse_erased(&self.log, &agent.who, false)?;
        ROOM_LIFE.go(self.state_of(&agent.who), RoomMove::Add, RoomState::In)?;
        Ok(self.with(at, agent.who, Basis::Outside, ChangeWhat::Add { who: agent.who, history: History::FromNow, role: Some(self.roles.on_add().clone()) }))
    }

    /// Sets the role of a member, by a member whose role allows it.
    pub fn set_role(&self, actor: &Actor, who: Id, role: Name, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        self.set_role_by(actor, VaultStanding::Other, who, role, at)
    }

    /// [`Self::set_role`] by a mover whose standing in the vault the Gate proved.
    pub fn set_role_by(&self, actor: &Actor, standing: VaultStanding, who: Id, role: Name, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        self.set_role_by_checked(actor, standing, who, role, at)
            .map_err(RoomMoveRefusal::into_refusal)
    }

    /// [`Self::set_role_by`] distinguishing a mover-authority refusal from every other refusal.
    pub fn set_role_by_checked(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        who: Id,
        role: Name,
        at: Moment,
    ) -> Result<Changed<RoomRoster>, RoomMoveRefusal> {
        let fold = self.fold();
        let what = ChangeWhat::SetRole { who, role: role.clone() };
        let on = self
            .require_powers(&fold, actor, standing, &what)
            .map_err(RoomMoveRefusal::Authority)?;
        if self.roles.get(&role).is_none() {
            return Err(RoomMoveRefusal::Other(Refusal::new(
                words::UNKNOWN_ROLE,
                format!("the room {} declares no role {role}", self.room),
            )));
        }
        ROOM_LIFE
            .go(Self::state_in(&fold, &who), RoomMove::SetRole, RoomState::In)
            .map_err(RoomMoveRefusal::Other)?;
        Ok(self.with(at, actor.who, on, what))
    }

    /// The member leaves. What they wrote stays.
    pub fn leave(&self, actor: &Actor, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        self.leave_with_implicit(actor, false, at)
    }

    /// [`Self::leave`] when `actor` may be an implicit house-room member (`implicit_member`).
    pub fn leave_with_implicit(
        &self,
        actor: &Actor,
        implicit_member: bool,
        at: Moment,
    ) -> Result<Changed<RoomRoster>, Refusal> {
        let fold = self.fold();
        let state = self.state_in_with_implicit(&fold, &actor.who, implicit_member);
        ROOM_LIFE.go(state, RoomMove::Leave, RoomState::Out)?;
        let on = if Self::state_in(&fold, &actor.who) == RoomState::In {
            Basis::Roster
        } else {
            Basis::Outside
        };
        Ok(self.with(at, actor.who, on, ChangeWhat::Leave { who: actor.who }))
    }

    /// Removes a member, by a member whose role allows it. From `at` on the removed member is
    /// shown nothing written there (SP-3).
    pub fn remove(&self, actor: &Actor, who: Id, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        self.remove_by(actor, VaultStanding::Other, who, at)
    }

    /// [`Self::remove`] by a mover whose standing in the vault the Gate proved.
    pub fn remove_by(&self, actor: &Actor, standing: VaultStanding, who: Id, at: Moment) -> Result<Changed<RoomRoster>, Refusal> {
        self.remove_by_checked(actor, standing, who, at)
            .map_err(RoomMoveRefusal::into_refusal)
    }

    /// [`Self::remove_by`] when `who` may be an implicit house-room member (`implicit_member`).
    pub fn remove_by_with_implicit(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        who: Id,
        implicit_member: bool,
        at: Moment,
    ) -> Result<Changed<RoomRoster>, Refusal> {
        self.remove_by_checked_with_implicit(actor, standing, who, implicit_member, at)
            .map_err(RoomMoveRefusal::into_refusal)
    }

    /// [`Self::remove_by`] distinguishing a mover-authority refusal from every other refusal.
    pub fn remove_by_checked(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        who: Id,
        at: Moment,
    ) -> Result<Changed<RoomRoster>, RoomMoveRefusal> {
        self.remove_by_checked_with_implicit(actor, standing, who, false, at)
    }

    /// [`Self::remove_by_checked`] when `who` may be an implicit house-room member (`implicit_member`).
    pub fn remove_by_checked_with_implicit(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        who: Id,
        implicit_member: bool,
        at: Moment,
    ) -> Result<Changed<RoomRoster>, RoomMoveRefusal> {
        let fold = self.fold();
        let on = self
            .require_powers(&fold, actor, standing, &ChangeWhat::Remove { who })
            .map_err(RoomMoveRefusal::Authority)?;
        let state = self.state_in_with_implicit(&fold, &who, implicit_member);
        ROOM_LIFE
            .go(state, RoomMove::Remove, RoomState::Out)
            .map_err(RoomMoveRefusal::Other)?;
        Ok(self.with(at, actor.who, on, ChangeWhat::Remove { who }))
    }

    /// The status the room's log gives it; `None` for a room that was never archived, which is
    /// active.
    pub fn status(&self) -> Option<RoomStatus> {
        self.log.status(&self.roles)
    }

    /// Archives the room or makes it active again, by whoever may set its roles. It changes the
    /// status alone: nobody's membership, and nothing a member may see or do there. `None` when the
    /// room has that status already: there is no line to add.
    ///
    /// The line takes the moment of the last line it knew, not one of its own. The key on a
    /// member's own device signs the line in a later telling of the call, and it must still be the
    /// same line then. When it was signed is said by the act that carries it.
    pub fn set_status_by(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        status: RoomStatus,
    ) -> Result<Option<Changed<RoomRoster>>, Refusal> {
        let what = ChangeWhat::SetStatus {
            room: self.room,
            status,
        };
        let on = self.require_powers(&self.fold(), actor, standing, &what)?;
        let now = self.status().unwrap_or(RoomStatus::Active);
        let at = self.log.last_at();
        Ok((now != status).then(|| self.with(at, actor.who, on, what)))
    }

    /// Writes that `who` was erased from the vault: out of the room on every machine, with every
    /// window of theirs, and no add brings them back, however late it arrives (SC5). People judges
    /// the erasure; the Gate writes this line in the same commit, by the one who erased.
    // TRIAL[scope-11]: step 3's table 1.1 has no row for a person erased from the vault; written as a line of the log that passes no row of the table and that no later move undoes.
    pub fn erase(&self, who: Id, by: Id, at: Moment) -> Changed<RoomRoster> {
        self.with(at, by, Basis::Outside, ChangeWhat::Erase { who })
    }

    /// The room as an act knew it: the lines `after` names and every line before them.
    pub fn as_known_by(&self, after: &[ChangeId]) -> RoomRoster {
        RoomRoster { log: self.log.as_known_by(after), ..self.clone() }
    }

    /// Takes a line another machine wrote, judged again as that machine judged it: the move is
    /// made anew on the roster as the line's act was proved to know it (`after`: the lines carried
    /// by the acts it was written after; the line's own word of what it knew must agree), by the
    /// mover as the Gate proved them, and must give the very line that came. An erasure is People's
    /// judgement: it is taken for the person the Gate hands in as erased, and for nobody else.
    pub fn take_line(&self, line: &Change, after: &[ChangeId], mover: &crate::acts::Mover<'_>) -> Result<RoomRoster, Refusal> {
        let mut log = self.log.clone();
        log.take(line.clone())?;
        let known = RoomRoster { log: self.log.as_proved_for(line, after)?, ..self.clone() };
        let actor = Actor { who: mover.who, kind: mover.kind };
        let again = match line.what() {
            ChangeWhat::Add { who, .. } if *who == mover.who && mover.kind == ActorKind::Agent => known.join_by_itself(&actor, mover.agent_joins_by_itself, line.at())?,
            ChangeWhat::Add { who, history, role } => known.add_judged(&actor, mover.standing, *who, *history, role.clone(), line.at(), mover.let_back_in == Some(*who))?,
            ChangeWhat::SetRole { who, role } => known.set_role_by(&actor, mover.standing, *who, role.clone(), line.at())?,
            ChangeWhat::Leave { .. } => known.leave_with_implicit(&actor, mover.implicit_member == Some(actor.who), line.at())?,
            ChangeWhat::Remove { who } => known.remove_by_with_implicit(&actor, mover.standing, *who, mover.implicit_member == Some(*who), line.at())?,
            ChangeWhat::SetStatus { status, .. } => known
                .set_status_by(&actor, mover.standing, *status)?
                .ok_or_else(|| {
                    Refusal::new(
                        words::LOG_LINE_ALTERED,
                        format!(
                            "a line sets a status the room {} already had when it was written",
                            self.room
                        ),
                    )
                })?,
            ChangeWhat::Erase { who } => {
                crate::acts::erasure_proved(mover, who)?;
                known.erase(*who, mover.who, line.at())
            }
        };
        crate::acts::same_line(&again.line, line)?;
        Ok(RoomRoster { log, ..self.clone() })
    }

    fn with(&self, at: Moment, by: Id, on: Basis, what: ChangeWhat) -> Changed<RoomRoster> {
        let (log, line) = self.log.write(at, by, on, what);
        Changed { roster: RoomRoster { log, ..self.clone() }, line }
    }

    /// Who is in the room now, each with the window of their membership and their role: the value
    /// the audience rule and Check-in's ladder are handed (step 2, 4.1).
    pub fn roster(&self) -> Roster {
        self.roster_with_implicit(&[])
    }

    /// [`Self::roster`], also including each id in `implicit_agents` that has not been explicitly
    /// removed, left, or erased from this room.
    pub fn roster_with_implicit(&self, implicit_agents: &[Id]) -> Roster {
        let fold = self.fold();
        let mut by_who: BTreeMap<Id, Member> = fold
            .values()
            .filter(|f| f.is_in)
            .map(|f| {
                (
                    f.who,
                    Member {
                        who: f.who,
                        window: f.current.unwrap_or_default(),
                        role: f.role.clone(),
                    },
                )
            })
            .collect();
        for &who in implicit_agents {
            if by_who.contains_key(&who) {
                continue;
            }
            if self.state_in_with_implicit(&fold, &who, true) == RoomState::In {
                by_who.insert(
                    who,
                    Member {
                        who,
                        window: crate::Window::ALWAYS,
                        role: Some(self.roles.on_add().clone()),
                    },
                );
            }
        }
        Roster {
            of: self.room,
            members: by_who.into_values().collect(),
        }
    }

    /// What membership lets `who` see: the room's place, in each window of their membership,
    /// ended ones too (SP-3: what was written before a removal stays readable, nothing after it).
    /// The Gate adds these to the reader's scope value. Nothing outside the room's place (SP-2).
    pub fn sights_of(&self, who: &Id) -> Vec<Sight> {
        self.sights_of_with_implicit(who, false)
    }

    /// [`Self::sights_of`], treating `who` as an implicit house-room member when `implicit_member`
    /// is true (live admitted agent on the house room).
    pub fn sights_of_with_implicit(&self, who: &Id, implicit_member: bool) -> Vec<Sight> {
        let fold = self.fold();
        let sight = |window| Sight {
            place: self.place,
            window,
            floor: level::RESTRICTED,
        };
        match fold.get(who) {
            Some(f) if !f.windows.is_empty() => f.windows.iter().copied().map(sight).collect(),
            Some(f) if implicit_member && f.earliest_end.is_some() => {
                vec![sight(crate::Window {
                    from: None,
                    until: f.earliest_end,
                })]
            }
            Some(_) | None if implicit_member && !self.log.is_erased(who) => {
                vec![sight(crate::Window::ALWAYS)]
            }
            _ => Vec::new(),
        }
    }

    /// The merge of two machines' copies of one room's roster (SP-4).
    pub fn merge(&self, other: &RoomRoster) -> Result<RoomRoster, Refusal> {
        if self.room != other.room || self.place != other.place || self.roles != other.roles || self.seed != other.seed {
            return Err(Refusal::new(words::OTHER_ROSTER, format!("two copies of the room {} differ in more than their logs", self.room)));
        }
        Ok(RoomRoster { log: self.log.merge(&other.log)?, ..self.clone() })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        encode(self)
    }

    /// Reads a stored roster and checks its log.
    pub fn from_bytes(bytes: &[u8]) -> Result<RoomRoster, Refusal> {
        let r: RoomRoster = decode(bytes, "a room's roster")?;
        r.roles.check()?;
        r.log.check()?;
        if r.log.of() != r.room {
            return Err(Refusal::new(words::OTHER_ROSTER, "a room's roster holds the log of another roster"));
        }
        Ok(r)
    }
}

/// The powers a line asks of its mover's role: the one list for a move when it is written and for
/// the fold when it reads the line again. Naming a role other than the one given on add asks for
/// the power to set roles too.
fn powers_for(roles: &RoomRoles, what: &ChangeWhat) -> &'static [Power] {
    match what {
        ChangeWhat::Add { role, .. } if role.as_ref() == Some(roles.on_add()) => &[Power::Add],
        ChangeWhat::Add { .. } => &[Power::Add, Power::SetRole],
        ChangeWhat::SetRole { .. } | ChangeWhat::SetStatus { .. } => &[Power::SetRole],
        ChangeWhat::Remove { .. } => &[Power::Remove],
        ChangeWhat::Leave { .. } | ChangeWhat::Erase { .. } => &[],
    }
}

/// A room's roles, as the fold of its log reads them.
impl RoleRules for RoomRoles {
    fn stricter_of(&self, a: &Name, b: &Name) -> Name {
        self.stricter_role(a, b)
    }
    fn may_write(&self, role: Option<&Name>, what: &ChangeWhat) -> bool {
        powers_for(self, what).iter().all(|power| self.allows(role, *power))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::human;
    use crate::roles::{ADMIN, MEMBER, OWNER};
    use crate::{Axis, Window};
    use core_base::fingerprint::Purpose;
    use core_base::register::WORD_NO_SUCH_MOVE;

    const P: Purpose = Purpose::new("test.scope.room");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    fn agent(s: &str) -> Actor {
        Actor { who: id(s), kind: ActorKind::Agent }
    }
    fn room() -> RoomRoster {
        let place = Place { relationship: Axis::One(id("room")), ..Place::whole_world(id("world")) };
        RoomRoster::make(id("room"), place, RoomRoles::shipped(), &human(id("first")), Moment(1)).unwrap().roster
    }

    #[test]
    fn the_room_table_has_no_fault() {
        assert!(ROOM_LIFE.faults(crate::INVARIANTS).is_empty());
        assert!(ROOM_LIFE.allows(RoomState::Out, RoomMove::Add));
        assert!(!ROOM_LIFE.allows(RoomState::NotIn, RoomMove::Remove));
    }

    #[test]
    fn members_move_as_their_role_allows() {
        let r = room();
        assert_eq!(r.role_of(&id("first")), Some(OWNER));
        let r = r.add(&human(id("first")), id("second"), History::FromNow, None, Moment(5)).unwrap().roster;
        assert_eq!(r.role_of(&id("second")), Some(MEMBER));
        // A member may add; a member may not remove nor give a role.
        let r = r.add(&human(id("second")), id("third"), History::Full, None, Moment(6)).unwrap().roster;
        assert_eq!(r.remove(&human(id("second")), id("third"), Moment(7)).unwrap_err().word, words::ROLE_LACKS_POWER);
        assert_eq!(r.add(&human(id("second")), id("fourth"), History::Full, Some(ADMIN), Moment(7)).unwrap_err().word, words::ROLE_LACKS_POWER);
        assert_eq!(r.set_role(&human(id("second")), id("third"), ADMIN, Moment(7)).unwrap_err().word, words::ROLE_LACKS_POWER);
        // Someone outside the room has no role at all.
        assert_eq!(r.add(&human(id("outsider")), id("newcomer"), History::Full, None, Moment(7)).unwrap_err().word, words::NOT_A_MEMBER);
        // The owner sets roles; an undeclared role is refused.
        let r = r.set_role(&human(id("first")), id("second"), ADMIN, Moment(8)).unwrap().roster;
        assert_eq!(r.role_of(&id("second")), Some(ADMIN));
        assert_eq!(r.set_role(&human(id("first")), id("second"), Name::new("x.guest"), Moment(8)).unwrap_err().word, words::UNKNOWN_ROLE);
        let r = r.remove(&human(id("second")), id("third"), Moment(9)).unwrap().roster;
        assert_eq!(r.state_of(&id("third")), RoomState::Out);
        // A move that is not a row of the table is refused by the table.
        assert_eq!(r.remove(&human(id("first")), id("third"), Moment(10)).unwrap_err().word, WORD_NO_SUCH_MOVE);
        assert_eq!(r.add(&human(id("first")), id("second"), History::Full, None, Moment(10)).unwrap_err().word, WORD_NO_SUCH_MOVE);
        let r = r.leave(&human(id("second")), Moment(11)).unwrap().roster;
        assert_eq!(r.state_of(&id("second")), RoomState::Out);
        assert_eq!(r.leave(&human(id("second")), Moment(12)).unwrap_err().word, WORD_NO_SUCH_MOVE);
        // Someone who left may be added again.
        let r = r.add(&human(id("first")), id("second"), History::FromNow, None, Moment(13)).unwrap().roster;
        assert_eq!(r.state_of(&id("second")), RoomState::In);
        let names: Vec<Id> = r.roster().members.iter().map(|m| m.who).collect();
        assert!(names.contains(&id("first")) && names.contains(&id("second")) && !names.contains(&id("third")));
        assert_eq!(RoomRoster::from_bytes(&r.to_bytes()).unwrap(), r);
        assert_eq!(RoomRoster::from_bytes(b"not a roster").unwrap_err().word, words::ROW_UNREADABLE);
    }

    /// "The vault's Owner is the implicit owner of every room": from outside the room the Owner
    /// adds, gives a role and removes; an Admin of the vault, and anyone else, moves by their role
    /// in the room only.
    #[test]
    fn the_owner_of_the_vault_holds_every_power_in_a_room_they_are_not_in() {
        use VaultStanding::{Admin, Other, Owner};
        let r = room();
        let outside = human(id("the owner of the vault"));
        assert_eq!(r.state_of(&outside.who), RoomState::NotIn);
        for standing in [Admin, Other] {
            assert_eq!(r.add_by(&outside, standing, id("guest"), History::Full, None, Moment(2)).unwrap_err().word, words::NOT_A_MEMBER);
            assert_eq!(r.remove_by(&outside, standing, id("first"), Moment(2)).unwrap_err().word, words::NOT_A_MEMBER);
        }
        let r = r.add_by(&outside, Owner, id("guest"), History::Full, Some(ADMIN), Moment(2)).unwrap().roster;
        let r = r.set_role_by(&outside, Owner, id("guest"), MEMBER, Moment(3)).unwrap().roster;
        assert_eq!(r.role_of(&id("guest")), Some(MEMBER));
        // A member's own standing as an Owner of the vault lifts the limit of their role in the room.
        assert_eq!(r.remove_by(&human(id("guest")), Other, id("first"), Moment(4)).unwrap_err().word, words::ROLE_LACKS_POWER);
        let r = r.remove_by(&outside, Owner, id("first"), Moment(4)).unwrap().roster;
        assert_eq!((r.state_of(&id("first")), r.state_of(&outside.who)), (RoomState::Out, RoomState::NotIn), "the Owner moved the room and is still not in it");
        // The table still holds: nobody removes someone who is not in.
        assert_eq!(r.remove_by(&outside, Owner, id("first"), Moment(5)).unwrap_err().word, WORD_NO_SUCH_MOVE);
        // And an agent that is no person's Owner standing still never joins on its own.
        assert_eq!(r.add_by(&agent("helper"), Other, id("helper"), History::FromNow, None, Moment(6)).unwrap_err().word, words::AGENT_NEVER_JOINS_ALONE);
    }

    /// Design chapter 8, the roster's table: "By default an agent joins only by a mention or a
    /// task; a Setting lets it join by itself." The refusal names that Setting.
    #[test]
    fn an_agent_joins_by_itself_only_while_the_setting_lets_it() {
        let r = room();
        for refused in [r.join_by_itself(&agent("helper"), false, Moment(2)), r.add(&agent("helper"), id("helper"), History::Full, None, Moment(2))] {
            let refused = refused.unwrap_err();
            assert_eq!(refused.word, words::AGENT_NEVER_JOINS_ALONE);
            assert!(refused.why.contains(SETTING_AGENT_JOINS_BY_ITSELF.as_str()), "the refusal names the Setting that lets it through");
        }
        let joined = r.join_by_itself(&agent("helper"), true, Moment(3)).unwrap().roster;
        assert_eq!((joined.state_of(&id("helper")), joined.role_of(&id("helper"))), (RoomState::In, Some(MEMBER)));
        assert_eq!(joined.sights_of(&id("helper"))[0].window, Window { from: Some(Moment(3)), until: None }, "from now, never the history");
        // The Setting is about agents: a person is in a room when someone there adds them.
        assert_eq!(r.join_by_itself(&human(id("passer-by")), true, Moment(3)).unwrap_err().word, words::NOT_A_MEMBER);
        // An erased agent stays out, and joining twice is no move of the table.
        assert_eq!(r.erase(id("helper"), id("first"), Moment(4)).roster.join_by_itself(&agent("helper"), true, Moment(5)).unwrap_err().word, words::PERSON_ERASED);
        assert_eq!(joined.join_by_itself(&agent("helper"), true, Moment(6)).unwrap_err().word, WORD_NO_SUCH_MOVE);
    }

    #[test]
    fn checked_moves_separate_mover_authority_from_other_refusals() {
        use VaultStanding::Other;
        let first = human(id("first"));
        let member = human(id("member"));
        let outsider = human(id("outsider"));
        let r = room()
            .add_by(&first, Other, member.who, History::FromNow, None, Moment(2))
            .unwrap()
            .roster;
        let erased = r.erase(id("erased"), first.who, Moment(3)).roster;

        assert!(matches!(
            r.add_by_checked(&outsider, Other, id("new"), History::FromNow, None, Moment(4)),
            Err(RoomMoveRefusal::Authority(ref e)) if e.word == words::NOT_A_MEMBER
        ));
        assert!(matches!(
            r.add_by_checked(&member, Other, id("new"), History::FromNow, Some(ADMIN), Moment(4)),
            Err(RoomMoveRefusal::Authority(ref e)) if e.word == words::ROLE_LACKS_POWER
        ));
        assert!(matches!(
            r.set_role_by_checked(&member, Other, first.who, ADMIN, Moment(4)),
            Err(RoomMoveRefusal::Authority(ref e)) if e.word == words::ROLE_LACKS_POWER
        ));
        assert!(matches!(
            r.remove_by_checked(&member, Other, first.who, Moment(4)),
            Err(RoomMoveRefusal::Authority(ref e)) if e.word == words::ROLE_LACKS_POWER
        ));
        let ghost = Name::new("scope.role.ghost");
        assert!(matches!(
            r.add_by_checked(
                &agent("helper"),
                Other,
                id("helper"),
                History::FromNow,
                None,
                Moment(4),
            ),
            Err(RoomMoveRefusal::Other(ref e)) if e.word == words::AGENT_NEVER_JOINS_ALONE
        ));
        assert!(matches!(
            erased.add_by_checked(&first, Other, id("erased"), History::FromNow, None, Moment(4)),
            Err(RoomMoveRefusal::Other(ref e)) if e.word == words::PERSON_ERASED
        ));
        assert!(
            erased
                .add_let_back_in_checked(
                    &first,
                    Other,
                    id("erased"),
                    History::FromNow,
                    None,
                    Moment(4),
                )
                .is_ok()
        );
        assert!(matches!(
            r.add_by_checked(
                &first,
                Other,
                id("new"),
                History::FromNow,
                Some(ghost.clone()),
                Moment(4),
            ),
            Err(RoomMoveRefusal::Other(ref e)) if e.word == words::UNKNOWN_ROLE
        ));
        assert!(matches!(
            r.set_role_by_checked(&first, Other, member.who, ghost, Moment(4)),
            Err(RoomMoveRefusal::Other(ref e)) if e.word == words::UNKNOWN_ROLE
        ));
        assert!(matches!(
            r.remove_by_checked(&first, Other, id("absent"), Moment(4)),
            Err(RoomMoveRefusal::Other(ref e)) if e.word == WORD_NO_SUCH_MOVE
        ));
    }

    #[test]
    fn implicit_house_room_membership_respects_explicit_removal_readd_and_erasure() {
        use VaultStanding::Owner;
        let owner = human(id("owner"));
        let agent_a = id("agent-a");
        let agent_b = id("agent-b");
        let r = RoomRoster::make(
            id("house"),
            Place::whole_world(id("house-world")),
            RoomRoles::shipped(),
            &owner,
            Moment(1),
        )
        .unwrap()
        .roster;

        // Implicit agent A is on the roster and has full sight without an explicit Add.
        assert_eq!(r.state_of(&agent_a), RoomState::NotIn);
        assert_eq!(r.state_of_with_implicit(&agent_a, true), RoomState::In);
        assert!(r.roster_with_implicit(&[agent_a]).member(&agent_a).is_some());
        assert_eq!(
            r.sights_of_with_implicit(&agent_a, true)[0].window,
            Window::ALWAYS
        );
        let seen = r
            .read_by_with_implicit(&owner.who, Owner, &Window::ALWAYS, &[agent_a])
            .expect("owner reads roster");
        assert!(seen.iter().any(|m| m.who == agent_a && m.in_now));

        // Explicit remove of implicit agent A succeeds, moves A to Out, and persists when agent B joins.
        let removed = r
            .remove_by_with_implicit(&owner, Owner, agent_a, true, Moment(10))
            .expect("owner removes implicit agent A");
        let r_out = removed.roster;
        assert_eq!(r_out.state_of_with_implicit(&agent_a, true), RoomState::Out);
        assert_eq!(r_out.state_of_with_implicit(&agent_b, true), RoomState::In);
        assert!(
            r_out
                .roster_with_implicit(&[agent_a, agent_b])
                .member(&agent_a)
                .is_none()
        );
        assert!(
            r_out
                .roster_with_implicit(&[agent_a, agent_b])
                .member(&agent_b)
                .is_some()
        );
        assert_eq!(
            r_out.sights_of_with_implicit(&agent_a, true)[0].window,
            Window {
                from: None,
                until: Some(Moment(10)),
            }
        );
        // Removing A a second time is refused; take_line accepts the removal only with implicit_member.
        assert_eq!(
            r_out
                .remove_by_with_implicit(&owner, Owner, agent_a, true, Moment(11))
                .unwrap_err()
                .word,
            WORD_NO_SUCH_MOVE
        );
        let first_line = r.log().heads();
        let mover_ok = crate::acts::Mover {
            standing: Owner,
            implicit_member: Some(agent_a),
            ..crate::test_values::person(owner.who)
        };
        let mover_no = crate::acts::Mover {
            standing: Owner,
            ..crate::test_values::person(owner.who)
        };
        assert_eq!(
            r.take_line(&removed.line, &first_line, &mover_ok).unwrap(),
            r_out
        );
        assert_eq!(
            r.take_line(&removed.line, &first_line, &mover_no)
                .unwrap_err()
                .word,
            WORD_NO_SUCH_MOVE
        );

        // SP-4: a concurrent Add made without seeing the Remove loses to the Remove.
        let concurrent_add = r
            .add_by(&owner, Owner, agent_a, History::Full, None, Moment(12))
            .unwrap()
            .roster;
        let merged = r_out.merge(&concurrent_add).unwrap();
        assert_eq!(merged.state_of_with_implicit(&agent_a, true), RoomState::Out);

        // An explicit re-add after the Remove brings A back in.
        let readded = r_out
            .add_by(&owner, Owner, agent_a, History::Full, None, Moment(20))
            .unwrap()
            .roster;
        assert_eq!(readded.state_of_with_implicit(&agent_a, true), RoomState::In);

        // An erased agent stays out even when passed as implicit_member.
        let erased = r.erase(agent_a, owner.who, Moment(30)).roster;
        assert_eq!(erased.state_of_with_implicit(&agent_a, true), RoomState::NotIn);
        assert!(erased.sights_of_with_implicit(&agent_a, true).is_empty());
    }
}
