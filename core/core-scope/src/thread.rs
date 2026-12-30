//! The audience of a private thread (step 3, 1.1, rows 4 and 5): add and remove events on the
//! thread, kept as a change log like a room's, with no roles.
//!
//! A private thread names a narrower audience than its room ("the exception to read following the
//! room", ARCH-0006a `#private-thread-audience`), so its rows sit at a place of their own, apart
//! from the room's: a member of the room who is not in the thread holds no sight of it.

use crate::log::{Basis, ChangeId, ChangeLog, ChangeWhat, History, MemberFold, NoRoles};
use crate::room::{Changed, RoomRoster, RoomState};
use crate::{Actor, Member, Moment, Place, Roster, Sight, VaultStanding, decode, encode, level, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Life, Refusal, Row};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The states of one person in one private thread (step 3, 1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadState {
    /// Never added.
    NotIn,
    In,
    /// Added once, then removed or left.
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadMove {
    Add,
    Remove,
    Leave,
}

pub static THREAD_LIFE: Life<ThreadState, ThreadMove> = Life {
    of: "Scope, step 3 1.1 (the private thread)",
    rows: &[
        // Row 4: "not in the private thread (never added, or out)".
        Row { from: ThreadState::NotIn, by: ThreadMove::Add, to: ThreadState::In, keeps: &["SP-2", "SP-4"] },
        Row { from: ThreadState::Out, by: ThreadMove::Add, to: ThreadState::In, keeps: &["SP-2", "SP-4"] },
        // Row 5: "remove; leave".
        Row { from: ThreadState::In, by: ThreadMove::Remove, to: ThreadState::Out, keeps: &["SP-3", "SP-4"] },
        Row { from: ThreadState::In, by: ThreadMove::Leave, to: ThreadState::Out, keeps: &["SP-3", "SP-4"] },
    ],
};

/// The five facts of a private thread that the vault's Owner and Admins see from outside it: its
/// id, who started it, when, when its audience last changed, and how many are in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadFacts {
    pub thread: Id,
    pub starter: Id,
    pub started: Moment,
    pub changed: Moment,
    pub members: usize,
}

/// Why a private thread move was refused: either the mover lacks authority on the room or thread
/// (`start_seeded` membership check or `footing`), or an independent rule refused the move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadMoveRefusal {
    Authority(Refusal),
    Other(Refusal),
}

impl ThreadMoveRefusal {
    pub fn into_refusal(self) -> Refusal {
        match self {
            Self::Authority(r) | Self::Other(r) => r,
        }
    }
}

const PURPOSE_THREAD: Purpose = Purpose::new("scope.thread.id");

/// One thing being in a private thread lets a member see, with the id of the thread beside the
/// place. A place has four axes and none names a thread: two threads of one room may sit at one
/// place with different audiences, so a place never says whose audience a reader is judged by.
/// The sight is given out only for the thread it names ([`ThreadSight::in_thread`]).
// OPEN[scope-thread-of-a-row]: a row carries a place and no thread, so the design has no sentence for which private thread a row at a shared place was written in; until a row names its thread, the Gate can keep two threads apart by the call's destination only, and someone in both carries one thread's rows into the other through their own sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadSight {
    thread: Id,
    sight: Sight,
}

impl ThreadSight {
    pub fn thread(&self) -> Id {
        self.thread
    }

    /// The sight, for a read or a showing in the thread `thread`; nothing in any other thread,
    /// whatever place that one sits at.
    pub fn in_thread(&self, thread: &Id) -> Option<Sight> {
        (self.thread == *thread).then_some(self.sight)
    }
}

/// What `who` may see in the thread `thread`, from the sights of every thread they are in
/// ([`PrivateThread::thread_sights_of`]): only the sights that name that thread.
pub fn sights_in_thread(of_every_thread: &[ThreadSight], thread: &Id) -> Vec<Sight> {
    of_every_thread.iter().filter_map(|s| s.in_thread(thread)).collect()
}

const PURPOSE_THREADS_AT_ONE_PLACE: Purpose = Purpose::new("scope.threads.at_one_place");

/// What being in private threads lets `who` see, from every private thread of the vault, each kept by its own id.
/// A row carries a place and no thread, so a row at a place where several threads sit may be a row of any of them:
/// there `who` is shown only the moments that EVERY one of those threads shows them, and nothing when they are out
/// of one. So nobody reads a row of a thread they are not a party of through another thread at the same place. A
/// thread alone at its place gives its own sights unchanged.
pub fn sights_of_every_thread(threads: &[PrivateThread], who: &Id) -> Vec<Sight> {
    use crate::stricter::Meet;
    let of_every_thread: Vec<ThreadSight> = threads.iter().flat_map(|t| t.thread_sights_of(who)).collect();
    let mut out = Vec::new();
    for thread in threads {
        let mut sights = sights_in_thread(&of_every_thread, &thread.thread);
        for other in threads
            .iter()
            .filter(|o| o.thread != thread.thread && o.place.stricter(&thread.place).is_some())
        {
            let theirs = sights_in_thread(&of_every_thread, &other.thread);
            sights = sights.iter().flat_map(|a| theirs.iter().filter_map(move |b| a.meet(b))).collect();
        }
        out.extend(sights);
    }
    out
}

/// The roster a showing at `place` is judged by, among `threads`: the roster of the one private thread that sits
/// there, under that thread's id. Where several threads sit at the place the showing may be in any of them, so it
/// is judged by everyone who is in any of them (a reader more only narrows), under an id that is no thread's.
/// `None`: no private thread sits at the place.
pub fn destination_at(threads: &[PrivateThread], place: &Place) -> Option<Roster> {
    let mut there = threads.iter().filter(|t| t.place == *place);
    let mut roster = there.next()?.roster();
    for other in there {
        roster.of = Id::of(PURPOSE_THREADS_AT_ONE_PLACE, &[&encode(place)]);
        for member in other.roster().members {
            if roster.member(&member.who).is_none() {
                roster.members.push(member);
            }
        }
    }
    Some(roster)
}

/// The stored audience of one private thread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivateThread {
    thread: Id,
    /// The room the thread hangs in.
    room: Id,
    /// The place the thread's rows are written at, apart from the room's (TRIAL[scope-1]).
    place: Place,
    starter: Id,
    log: ChangeLog,
    /// The id of the call that started the thread, when its start named one ([`Self::start_seeded`]).
    seed: Option<Id>,
}

impl PrivateThread {
    /// A new private thread; its starter is in it and sees its whole history.
    pub fn start(thread: Id, room: Id, place: Place, starter: &Actor, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        THREAD_LIFE.go(ThreadState::NotIn, ThreadMove::Add, ThreadState::In)?;
        let empty = PrivateThread { thread, room, place, starter: starter.who, log: ChangeLog::new(thread), seed: None };
        let (log, line) = empty.log.write(at, starter.who, Basis::Outside, ChangeWhat::Add { who: starter.who, history: History::Full, role: None });
        Ok(Changed { roster: PrivateThread { log, ..empty }, line })
    }

    /// The id of the thread `starter` starts in `room` at `place` at `at`: the fingerprint of its
    /// start, as [`RoomRoster::id_of`] is a room's.
    pub fn id_of(room: &Id, place: &Place, starter: &Id, at: Moment) -> Id {
        Self::id_seeded(room, place, starter, at, None)
    }

    fn id_seeded(room: &Id, place: &Place, starter: &Id, at: Moment, seed: Option<&Id>) -> Id {
        crate::room::making_id(PURPOSE_THREAD, &[&room.to_stored(), &encode(place), &starter.to_stored(), &at.0.to_le_bytes()], seed)
    }

    /// [`Self::start_seeded`] with no seed.
    pub fn start_in(room: &RoomRoster, place: Place, starter: &Actor, standing: VaultStanding, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        Self::start_seeded(room, place, starter, standing, at, None)
    }

    /// [`Self::start_in`] distinguishing a mover-authority refusal from every other refusal.
    pub fn start_in_checked(
        room: &RoomRoster,
        place: Place,
        starter: &Actor,
        standing: VaultStanding,
        at: Moment,
    ) -> Result<Changed<PrivateThread>, ThreadMoveRefusal> {
        Self::start_seeded_checked_with_implicit(room, place, starter, standing, false, at, None)
    }

    pub fn start_in_checked_with_implicit(
        room: &RoomRoster,
        place: Place,
        starter: &Actor,
        standing: VaultStanding,
        implicit_member: bool,
        at: Moment,
    ) -> Result<Changed<PrivateThread>, ThreadMoveRefusal> {
        Self::start_seeded_checked_with_implicit(room, place, starter, standing, implicit_member, at, None)
    }

    /// [`Self::start`], checked, of the thread whose id is the fingerprint of its start and of
    /// `seed` (the id of the body's call, as for [`RoomRoster::make_seeded`]): the call a body
    /// makes, and the one the fold of `scope.thread.started` judges a start by. `room` is
    /// the room as the starter's act knew it. For every starter the room is known there (the
    /// vault's Owner too); the starter is in it, or is the vault's Owner; and the thread's place
    /// is one made for it, which shares no row with the room's: a place inside the room's would
    /// show the thread to the room, and a place that covers the room's would show the room's rows
    /// to someone in the thread who is not in the room.
    pub fn start_seeded(room: &RoomRoster, place: Place, starter: &Actor, standing: VaultStanding, at: Moment, seed: Option<Id>) -> Result<Changed<PrivateThread>, Refusal> {
        Self::start_seeded_with_implicit(room, place, starter, standing, false, at, seed)
    }

    pub fn start_seeded_with_implicit(
        room: &RoomRoster,
        place: Place,
        starter: &Actor,
        standing: VaultStanding,
        implicit_member: bool,
        at: Moment,
        seed: Option<Id>,
    ) -> Result<Changed<PrivateThread>, Refusal> {
        Self::start_seeded_checked_with_implicit(room, place, starter, standing, implicit_member, at, seed)
            .map_err(ThreadMoveRefusal::into_refusal)
    }

    /// [`Self::start_seeded`] distinguishing a mover-authority refusal from every other refusal.
    pub fn start_seeded_checked(
        room: &RoomRoster,
        place: Place,
        starter: &Actor,
        standing: VaultStanding,
        at: Moment,
        seed: Option<Id>,
    ) -> Result<Changed<PrivateThread>, ThreadMoveRefusal> {
        Self::start_seeded_checked_with_implicit(room, place, starter, standing, false, at, seed)
    }

    pub fn start_seeded_checked_with_implicit(
        room: &RoomRoster,
        place: Place,
        starter: &Actor,
        standing: VaultStanding,
        implicit_member: bool,
        at: Moment,
        seed: Option<Id>,
    ) -> Result<Changed<PrivateThread>, ThreadMoveRefusal> {
        if room.log().is_empty() {
            return Err(ThreadMoveRefusal::Other(Refusal::new(
                words::LOG_INCOMPLETE,
                format!(
                    "a thread is started in the room {}, which the start was written after no act of",
                    room.room()
                ),
            )));
        }
        if standing != VaultStanding::Owner
            && room.state_of_with_implicit(&starter.who, implicit_member) != RoomState::In
        {
            return Err(ThreadMoveRefusal::Authority(Refusal::new(
                words::NOT_A_MEMBER,
                format!(
                    "{} is not in the room {} and starts no thread there",
                    starter.who,
                    room.room()
                ),
            )));
        }
        if place.stricter(room.place()).is_some() {
            return Err(ThreadMoveRefusal::Other(Refusal::new(
                words::THREAD_PLACE_IN_ROOM,
                format!(
                    "the place of a thread shares rows with the place of its room {}",
                    room.room()
                ),
            )));
        }
        let thread_id = Self::id_seeded(&room.room(), &place, &starter.who, at, seed.as_ref());
        let started = Self::start(thread_id, room.room(), place, starter, at)
            .map_err(ThreadMoveRefusal::Other)?;
        Ok(Changed { roster: PrivateThread { seed, ..started.roster }, line: started.line })
    }

    pub fn thread(&self) -> Id {
        self.thread
    }
    pub fn room(&self) -> Id {
        self.room
    }
    /// Where the thread's rows are written. Never a key to find a thread by: two threads may sit
    /// at one place ([`Self::of_thread`] reads a thread by its id).
    pub fn place(&self) -> &Place {
        &self.place
    }
    pub fn starter(&self) -> Id {
        self.starter
    }
    pub fn seed(&self) -> Option<Id> {
        self.seed
    }
    pub fn log(&self) -> &ChangeLog {
        &self.log
    }

    pub(crate) fn fold(&self) -> BTreeMap<Id, MemberFold> {
        self.log.fold(&NoRoles)
    }

    pub fn state_of(&self, who: &Id) -> ThreadState {
        match self.fold().get(who) {
            None => ThreadState::NotIn,
            Some(f) if f.is_in => ThreadState::In,
            Some(f) if f.windows.is_empty() => ThreadState::NotIn,
            Some(_) => ThreadState::Out,
        }
    }

    // TRIAL[join-scope-4]: the starter-only rule of step 3, kept under the old signatures of `add` and `remove` until the Gate's body hands in the mover's standing; the design's rule is `add_by` and `remove_by`.
    fn require_starter(&self, actor: &Actor) -> Result<(), Refusal> {
        if actor.who != self.starter {
            return Err(Refusal::new(words::NOT_THE_STARTER, format!("only the starter of the thread {} adds and removes", self.thread)));
        }
        Ok(())
    }

    /// Who may add and remove (design, "Private threads and who sees them"): anyone in the thread,
    /// and the vault's Owner or an Admin. Gives what the mover stands on. The Owner always stands
    /// on their standing in the vault; so does an Admin, in the thread or not, for everything an
    /// Admin may do from outside it (so the same move does not fall with the Admin's place in the
    /// thread on one machine and stand on another). Handing on the full history needs a place in
    /// the thread: what an Admin may not read themselves they cannot hand on.
    fn footing(&self, actor: &Actor, standing: VaultStanding, hands_on_history: bool) -> Result<Basis, Refusal> {
        let is_in = self.state_of(&actor.who) == ThreadState::In;
        match (standing, is_in) {
            (VaultStanding::Owner, _) => Ok(Basis::Outside),
            (VaultStanding::Admin, _) if !hands_on_history => Ok(Basis::Outside),
            (_, true) => Ok(Basis::Roster),
            (VaultStanding::Admin, false) => Err(Refusal::new(words::FULL_HISTORY_FROM_OUTSIDE, format!("{} is not in the thread {} and gives no history of it", actor.who, self.thread))),
            (VaultStanding::Other, false) => Err(Refusal::new(words::NOT_A_MEMBER, format!("{} is not in the thread {} and is no Owner or Admin of the vault", actor.who, self.thread))),
        }
    }

    fn basis(&self, on_the_roster: bool) -> Basis {
        match on_the_roster {
            true => Basis::Roster,
            false => Basis::Outside,
        }
    }

    /// Adds `who`, at any time, with the history the adder picks. An Admin who is not in the thread
    /// gives "from now" only. The Owner gives either.
    pub fn add_by(&self, actor: &Actor, standing: VaultStanding, who: Id, history: History, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        self.add_by_checked(actor, standing, who, history, at)
            .map_err(ThreadMoveRefusal::into_refusal)
    }

    /// [`Self::add_by`] distinguishing a mover-authority refusal from every other refusal.
    pub fn add_by_checked(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        who: Id,
        history: History,
        at: Moment,
    ) -> Result<Changed<PrivateThread>, ThreadMoveRefusal> {
        let on = self
            .footing(actor, standing, history == History::Full)
            .map_err(ThreadMoveRefusal::Authority)?;
        self.added(actor.who, on, who, history, at, false)
            .map_err(ThreadMoveRefusal::Other)
    }

    /// [`Self::add_by`] of a person this thread's log holds erased and whom People let back in, as the act knew it
    /// (as [`crate::room::RoomRoster::add_let_back_in`]): the Gate calls it only on People's answer. It can NOT bring
    /// back a window from before the erasure, nor add anyone People still holds out.
    pub fn add_let_back_in(&self, actor: &Actor, standing: VaultStanding, who: Id, history: History, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        self.add_let_back_in_checked(actor, standing, who, history, at)
            .map_err(ThreadMoveRefusal::into_refusal)
    }

    /// [`Self::add_let_back_in`] distinguishing a mover-authority refusal from every other refusal.
    pub fn add_let_back_in_checked(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        who: Id,
        history: History,
        at: Moment,
    ) -> Result<Changed<PrivateThread>, ThreadMoveRefusal> {
        let on = self
            .footing(actor, standing, history == History::Full)
            .map_err(ThreadMoveRefusal::Authority)?;
        self.added(actor.who, on, who, history, at, true)
            .map_err(ThreadMoveRefusal::Other)
    }

    /// Removes `who`: access ends from that moment (SP-3).
    pub fn remove_by(&self, actor: &Actor, standing: VaultStanding, who: Id, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        self.remove_by_checked(actor, standing, who, at)
            .map_err(ThreadMoveRefusal::into_refusal)
    }

    /// [`Self::remove_by`] distinguishing a mover-authority refusal from every other refusal.
    pub fn remove_by_checked(
        &self,
        actor: &Actor,
        standing: VaultStanding,
        who: Id,
        at: Moment,
    ) -> Result<Changed<PrivateThread>, ThreadMoveRefusal> {
        let on = self
            .footing(actor, standing, false)
            .map_err(ThreadMoveRefusal::Authority)?;
        self.removed(actor.who, on, who, at)
            .map_err(ThreadMoveRefusal::Other)
    }

    /// Adds `who`, by the thread's starter (the old signature; see [`Self::add_by`]).
    pub fn add(&self, actor: &Actor, who: Id, history: History, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        self.require_starter(actor)?;
        self.added(actor.who, self.basis(self.state_of(&actor.who) == ThreadState::In), who, history, at, false)
    }

    /// Removes `who`, by the starter (the old signature; see [`Self::remove_by`]).
    pub fn remove(&self, actor: &Actor, who: Id, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        self.require_starter(actor)?;
        self.removed(actor.who, self.basis(self.state_of(&actor.who) == ThreadState::In), who, at)
    }

    fn added(&self, by: Id, on: Basis, who: Id, history: History, at: Moment, let_back_in: bool) -> Result<Changed<PrivateThread>, Refusal> {
        crate::room::refuse_erased(&self.log, &who, let_back_in)?;
        THREAD_LIFE.go(self.state_of(&who), ThreadMove::Add, ThreadState::In)?;
        Ok(self.with(at, by, on, ChangeWhat::Add { who, history, role: None }))
    }

    fn removed(&self, by: Id, on: Basis, who: Id, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        THREAD_LIFE.go(self.state_of(&who), ThreadMove::Remove, ThreadState::Out)?;
        Ok(self.with(at, by, on, ChangeWhat::Remove { who }))
    }

    /// What the vault's Owner and Admins see of a private thread: that it exists, and five facts
    /// about it, never its talk (design chapter 6, "The releases: a closed list"). `None` for
    /// anyone else: a member reads the roster, and to everyone else the thread is absent.
    pub fn facts(&self, standing: VaultStanding) -> Option<ThreadFacts> {
        if standing == VaultStanding::Other {
            return None;
        }
        let moments = || self.log.lines().map(|line| line.at());
        // The start is the moment of the thread's first line: the starter's own add, which knew no
        // line. A later line carries its own machine's clock and may read earlier; it moves nothing.
        let first_lines = self.log.lines().filter(|line| line.knew().is_empty() && line.by() == self.starter);
        Some(ThreadFacts {
            thread: self.thread,
            starter: self.starter,
            started: first_lines.map(|line| line.at()).min()?,
            changed: moments().max()?,
            members: self.roster().members.len(),
        })
    }

    /// The member leaves.
    pub fn leave(&self, actor: &Actor, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        THREAD_LIFE.go(self.state_of(&actor.who), ThreadMove::Leave, ThreadState::Out)?;
        Ok(self.with(at, actor.who, Basis::Roster, ChangeWhat::Leave { who: actor.who }))
    }

    /// Writes that `who` was erased from the vault (SC5), as [`crate::room::RoomRoster::erase`] does.
    pub fn erase(&self, who: Id, by: Id, at: Moment) -> Changed<PrivateThread> {
        self.with(at, by, Basis::Outside, ChangeWhat::Erase { who })
    }

    /// Takes a line another machine wrote, judged again as [`crate::room::RoomRoster::take_line`] does.
    pub fn take_line(&self, line: &crate::log::Change, after: &[ChangeId], mover: &crate::acts::Mover<'_>) -> Result<PrivateThread, Refusal> {
        let mut log = self.log.clone();
        log.take(line.clone())?;
        let known = PrivateThread { log: self.log.as_proved_for(line, after)?, ..self.clone() };
        let actor = Actor { who: mover.who, kind: mover.kind };
        let again = match line.what() {
            ChangeWhat::Add { who, history, .. } if mover.let_back_in == Some(*who) => known.add_let_back_in(&actor, mover.standing, *who, *history, line.at())?,
            ChangeWhat::Add { who, history, .. } => known.add_by(&actor, mover.standing, *who, *history, line.at())?,
            ChangeWhat::Leave { .. } => known.leave(&actor, line.at())?,
            ChangeWhat::Remove { who } => known.remove_by(&actor, mover.standing, *who, line.at())?,
            ChangeWhat::Erase { who } => {
                crate::acts::erasure_proved(mover, who)?;
                known.erase(*who, mover.who, line.at())
            }
            other @ (ChangeWhat::SetRole { .. } | ChangeWhat::SetStatus { .. }) => {
                return Err(crate::acts::no_such_line(other));
            }
        };
        crate::acts::same_line(&again.line, line)?;
        Ok(PrivateThread { log, ..self.clone() })
    }

    fn with(&self, at: Moment, by: Id, on: Basis, what: ChangeWhat) -> Changed<PrivateThread> {
        let (log, line) = self.log.write(at, by, on, what);
        Changed { roster: PrivateThread { log, ..self.clone() }, line }
    }

    /// Who is in the thread now.
    pub fn roster(&self) -> Roster {
        let members = self
            .fold()
            .into_values()
            .filter(|f| f.is_in)
            .map(|f| Member { who: f.who, window: f.current.unwrap_or_default(), role: None })
            .collect();
        Roster { of: self.thread, members }
    }

    /// What being in the thread lets `who` see: the thread's place, in each window (SP-3), each
    /// with the thread's id beside it. The call a reader's scope is made from.
    pub fn thread_sights_of(&self, who: &Id) -> Vec<ThreadSight> {
        let sight = |w: &crate::Window| ThreadSight { thread: self.thread, sight: Sight { place: self.place, window: *w, floor: level::RESTRICTED } };
        self.fold().get(who).map(|f| f.windows.iter().map(sight).collect()).unwrap_or_default()
    }

    /// A reader of this one roster only. For more than one thread keep
    /// [`Self::thread_sights_of`] until the destination is known, or meet
    /// their windows with [`sights_of_every_thread`] for a place-only read.
    pub fn sights_of(&self, who: &Id) -> Vec<Sight> {
        self.thread_sights_of(who).into_iter().map(|s| s.sight).collect()
    }

    /// The merge of two machines' copies of one thread's audience (SP-4).
    pub fn merge(&self, other: &PrivateThread) -> Result<PrivateThread, Refusal> {
        if self.thread != other.thread || self.room != other.room || self.place != other.place || self.starter != other.starter || self.seed != other.seed {
            return Err(Refusal::new(words::OTHER_ROSTER, format!("two copies of the thread {} differ in more than their logs", self.thread)));
        }
        Ok(PrivateThread { log: self.log.merge(&other.log)?, ..self.clone() })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        encode(self)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<PrivateThread, Refusal> {
        let t: PrivateThread = decode(bytes, "a private thread's audience")?;
        t.log.check()?;
        if t.log.of() != t.thread {
            return Err(Refusal::new(words::OTHER_ROSTER, "a thread's audience holds the log of another roster"));
        }
        Ok(t)
    }

    /// The audience of the thread `thread`, from the stored row its id is the key of. This is how
    /// a thread's roster is found: by the thread's id, never by a place (two threads may share
    /// one). A row that holds another thread's audience is refused.
    pub fn of_thread(thread: &Id, bytes: &[u8]) -> Result<PrivateThread, Refusal> {
        let t = Self::from_bytes(bytes)?;
        match t.thread == *thread {
            true => Ok(t),
            false => Err(Refusal::new(words::OTHER_ROSTER, format!("the row read for the thread {thread} holds the audience of another thread"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::human;
    use crate::{Axis, Window};
    use core_base::register::WORD_NO_SUCH_MOVE;

    const P: Purpose = Purpose::new("test.scope.thread");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    /// Design, "Private threads and who sees them": anyone in the thread or the Owner or an Admin
    /// adds and removes at any time; the Owner and Admins see five facts of it and not its talk.
    #[test]
    fn anyone_in_the_thread_the_owner_or_an_admin_adds_and_removes_and_from_outside_five_facts_show() {
        use VaultStanding::{Admin, Other, Owner};
        let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let t = PrivateThread::start(id("thread"), id("room"), place, &human(id("first")), Moment(1)).unwrap().roster;
        let t = t.add_by(&human(id("first")), Other, id("second"), History::Full, Moment(2)).unwrap().roster;
        // The second is in the thread and did not start it.
        let t = t.add_by(&human(id("second")), Other, id("third"), History::Full, Moment(3)).unwrap().roster;
        // Someone outside with no standing in the vault changes nothing and is told nothing of it.
        assert_eq!(t.add_by(&human(id("fourth")), Other, id("fourth"), History::FromNow, Moment(4)).unwrap_err().word, words::NOT_A_MEMBER);
        assert_eq!(t.remove_by(&human(id("fourth")), Other, id("second"), Moment(4)).unwrap_err().word, words::NOT_A_MEMBER);
        assert_eq!(t.facts(Other), None);
        // An Admin from outside walks in from now, and hands on no history; the Owner may.
        assert_eq!(t.add_by(&human(id("outsider")), Admin, id("outsider"), History::Full, Moment(5)).unwrap_err().word, words::FULL_HISTORY_FROM_OUTSIDE);
        let t = t.add_by(&human(id("outsider")), Admin, id("outsider"), History::FromNow, Moment(5)).unwrap().roster;
        assert_eq!(t.sights_of(&id("outsider"))[0].window, Window { from: Some(Moment(5)), until: None });
        let t = t.add_by(&human(id("owner")), Owner, id("newcomer"), History::Full, Moment(6)).unwrap().roster;
        assert_eq!(t.sights_of(&id("newcomer"))[0].window, Window::ALWAYS);
        let t = t.remove_by(&human(id("owner")), Owner, id("second"), Moment(7)).unwrap().roster;
        assert_eq!(t.state_of(&id("second")), ThreadState::Out);
        let facts = ThreadFacts { thread: id("thread"), starter: id("first"), started: Moment(1), changed: Moment(7), members: 4 };
        assert_eq!((t.facts(Admin), t.facts(Owner)), (Some(facts), Some(facts)));
        // A later line from a machine whose clock reads earlier does not move the day it started.
        let t = t.add_by(&human(id("owner")), Owner, id("latecomer"), History::FromNow, Moment(0)).unwrap().roster;
        assert_eq!(t.facts(Owner).unwrap().started, Moment(1));
        // An Admin stands on their standing in the vault for what an Admin may do from outside the
        // thread, in it or not; handing on the full history stands on their place in the thread.
        let by_the_admin = |history| t.add_by(&human(id("outsider")), Admin, id("one more"), history, Moment(8)).unwrap().line.on();
        assert_eq!((by_the_admin(History::FromNow), by_the_admin(History::Full)), (Basis::Outside, Basis::Roster));
    }

    /// A thread's place is one made for it: it shares no row with its room's, so being in the
    /// room shows nothing of the thread and being in the thread shows nothing of the room. And
    /// the room is known to every starter, the vault's Owner too.
    #[test]
    fn a_thread_is_started_in_a_room_its_starter_knows_at_a_place_that_shares_nothing_with_the_rooms() {
        use VaultStanding::{Other, Owner};
        let world = Place::whole_world(id("world"));
        let room_place = Place { relationship: Axis::One(id("the room's place")), ..world };
        let room = RoomRoster::make_at(room_place, crate::roles::RoomRoles::shipped(), &human(id("first")), Moment(1)).unwrap().roster;
        let start = |place, starter: &str, standing| PrivateThread::start_in(&room, place, &human(id(starter)), standing, Moment(2)).map(|t| t.roster);
        let word = |r: Result<PrivateThread, Refusal>| r.unwrap_err().word;
        assert_eq!(word(start(room_place, "first", Other)), words::THREAD_PLACE_IN_ROOM);
        assert_eq!(word(start(Place { facet: Axis::One(id("a facet")), ..room_place }, "first", Other)), words::THREAD_PLACE_IN_ROOM, "inside the room's");
        assert_eq!(word(start(world, "first", Owner)), words::THREAD_PLACE_IN_ROOM, "a place that covers the room's");
        assert_eq!(word(start(Place { facet: Axis::One(id("a facet")), ..world }, "first", Other)), words::THREAD_PLACE_IN_ROOM, "a place that crosses the room's");
        let own = Place { relationship: Axis::One(id("the thread's place")), ..world };
        assert_eq!(word(start(own, "outsider", Other)), words::NOT_A_MEMBER);
        let thread = start(own, "first", Other).unwrap();
        assert_eq!((thread.room(), thread.thread()), (room.room(), PrivateThread::id_of(&room.room(), &own, &id("first"), Moment(2))));
        assert_eq!(start(own, "outsider", Owner).unwrap().starter(), id("outsider"), "the vault's Owner starts one without being in the room");
        // The room as the start's act knew it holds no line: nobody starts a thread there.
        let unknown = room.as_known_by(&[]);
        assert_eq!(PrivateThread::start_in(&unknown, own, &human(id("first")), Owner, Moment(2)).unwrap_err().word, words::LOG_INCOMPLETE);
    }

    #[test]
    fn the_starter_adds_and_removes_and_a_member_leaves() {
        let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let t = PrivateThread::start(id("thread"), id("room"), place, &human(id("first")), Moment(1)).unwrap().roster;
        let t = t.add(&human(id("first")), id("second"), History::FromNow, Moment(5)).unwrap().roster;
        assert_eq!(t.add(&human(id("second")), id("third"), History::Full, Moment(6)).unwrap_err().word, words::NOT_THE_STARTER);
        assert_eq!(t.remove(&human(id("second")), id("first"), Moment(6)).unwrap_err().word, words::NOT_THE_STARTER);
        assert_eq!(t.add(&human(id("first")), id("second"), History::Full, Moment(6)).unwrap_err().word, WORD_NO_SUCH_MOVE);
        let t = t.add(&human(id("first")), id("third"), History::Full, Moment(6)).unwrap().roster;
        assert_eq!(t.roster().member(&id("third")).unwrap().window, Window::ALWAYS);
        assert_eq!(t.roster().member(&id("second")).unwrap().window, Window { from: Some(Moment(5)), until: None });
        let t = t.leave(&human(id("third")), Moment(7)).unwrap().roster;
        assert_eq!(t.state_of(&id("third")), ThreadState::Out);
        let t = t.remove(&human(id("first")), id("second"), Moment(8)).unwrap().roster;
        assert_eq!(t.state_of(&id("second")), ThreadState::Out);
        let t = t.add(&human(id("first")), id("second"), History::FromNow, Moment(9)).unwrap().roster;
        assert_eq!(t.state_of(&id("second")), ThreadState::In);
        assert_eq!(t.state_of(&id("fourth")), ThreadState::NotIn);
        assert_eq!(PrivateThread::from_bytes(&t.to_bytes()).unwrap(), t);
    }

    #[test]
    fn checked_moves_separate_mover_authority_from_other_refusals() {
        use VaultStanding::{Admin, Other, Owner};
        let world = Place::whole_world(id("world"));
        let room_place = Place { relationship: Axis::One(id("checked-room")), ..world };
        let own = Place { relationship: Axis::One(id("checked-thread")), ..world };
        let first = human(id("first"));
        let outsider = human(id("outsider"));
        let admin = human(id("admin"));
        let roles = crate::roles::RoomRoles::shipped();
        let room = RoomRoster::make_at(room_place, roles, &first, Moment(1))
            .unwrap()
            .roster;

        let empty = room.as_known_by(&[]);
        assert!(matches!(
            PrivateThread::start_in_checked(&empty, own, &outsider, Other, Moment(2)),
            Err(ThreadMoveRefusal::Other(ref e)) if e.word == words::LOG_INCOMPLETE
        ));
        assert!(matches!(
            PrivateThread::start_in_checked(&room, own, &outsider, Other, Moment(2)),
            Err(ThreadMoveRefusal::Authority(ref e)) if e.word == words::NOT_A_MEMBER
        ));
        assert!(matches!(
            PrivateThread::start_in_checked(&room, room_place, &first, Other, Moment(2)),
            Err(ThreadMoveRefusal::Other(ref e)) if e.word == words::THREAD_PLACE_IN_ROOM
        ));

        let t = PrivateThread::start_in_checked(&room, own, &first, Other, Moment(2))
            .unwrap()
            .roster;
        let erased = t.erase(id("erased"), first.who, Moment(3)).roster;

        assert!(matches!(
            t.add_by_checked(&outsider, Other, id("guest"), History::FromNow, Moment(4)),
            Err(ThreadMoveRefusal::Authority(ref e)) if e.word == words::NOT_A_MEMBER
        ));
        assert!(matches!(
            t.add_by_checked(&admin, Admin, id("guest"), History::Full, Moment(4)),
            Err(ThreadMoveRefusal::Authority(ref e)) if e.word == words::FULL_HISTORY_FROM_OUTSIDE
        ));
        assert!(matches!(
            t.remove_by_checked(&outsider, Other, first.who, Moment(4)),
            Err(ThreadMoveRefusal::Authority(ref e)) if e.word == words::NOT_A_MEMBER
        ));
        assert!(matches!(
            erased.add_by_checked(&first, Other, id("erased"), History::FromNow, Moment(4)),
            Err(ThreadMoveRefusal::Other(ref e)) if e.word == words::PERSON_ERASED
        ));
        assert!(
            erased
                .add_let_back_in_checked(&first, Other, id("erased"), History::FromNow, Moment(4))
                .is_ok()
        );
        assert!(matches!(
            t.add_by_checked(&first, Other, first.who, History::FromNow, Moment(4)),
            Err(ThreadMoveRefusal::Other(ref e)) if e.word == WORD_NO_SUCH_MOVE
        ));
        assert!(matches!(
            t.remove_by_checked(&admin, Admin, id("absent"), Moment(4)),
            Err(ThreadMoveRefusal::Other(ref e)) if e.word == WORD_NO_SUCH_MOVE
        ));
        assert!(t.add_by_checked(&admin, Admin, id("guest"), History::FromNow, Moment(4)).is_ok());
        assert!(t.add_by_checked(&outsider, Owner, id("guest"), History::Full, Moment(4)).is_ok());
    }
}
