//! The audience of a private thread (step 3, 1.1, rows 4 and 5): add and remove events on the
//! thread, kept as a change log like a room's, with no roles.
//!
//! A private thread names a narrower audience than its room ("the exception to read following the
//! room", ARCH-0006a `#private-thread-audience`), so its rows sit at a place of their own, apart
//! from the room's: a member of the room who is not in the thread holds no sight of it.

use crate::log::{ChangeLog, ChangeWhat, History, MemberFold};
use crate::room::Changed;
use crate::{Actor, Member, Moment, Place, Roster, Sight, decode, encode, level, words};
use core_base::fingerprint::Id;
use core_base::register::{Life, Name, Refusal, Row};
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
}

fn no_roles(a: &Name, _: &Name) -> Name {
    a.clone()
}

impl PrivateThread {
    /// A new private thread; its starter is in it and sees its whole history.
    pub fn start(thread: Id, room: Id, place: Place, starter: &Actor, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        THREAD_LIFE.go(ThreadState::NotIn, ThreadMove::Add, ThreadState::In)?;
        let empty = PrivateThread { thread, room, place, starter: starter.who, log: ChangeLog::new(thread) };
        let (log, line) = empty.log.write(at, starter.who, ChangeWhat::Add { who: starter.who, history: History::Full, role: None });
        Ok(Changed { roster: PrivateThread { log, ..empty }, line })
    }

    pub fn thread(&self) -> Id {
        self.thread
    }
    pub fn room(&self) -> Id {
        self.room
    }
    pub fn place(&self) -> &Place {
        &self.place
    }
    pub fn starter(&self) -> Id {
        self.starter
    }
    pub fn log(&self) -> &ChangeLog {
        &self.log
    }

    fn fold(&self) -> BTreeMap<Id, MemberFold> {
        self.log.fold(&no_roles)
    }

    pub fn state_of(&self, who: &Id) -> ThreadState {
        match self.fold().get(who) {
            None => ThreadState::NotIn,
            Some(f) if f.is_in => ThreadState::In,
            Some(f) if f.windows.is_empty() => ThreadState::NotIn,
            Some(_) => ThreadState::Out,
        }
    }

    // TRIAL[scope-4]: step 3 lets only the thread's starter add and remove; the accepted page says "Anyone in the thread, and the vault's owner or admin" may. Built as step 3.
    fn require_starter(&self, actor: &Actor) -> Result<(), Refusal> {
        if actor.who != self.starter {
            return Err(Refusal::new(words::NOT_THE_STARTER, format!("only the starter of the thread {} adds and removes", self.thread)));
        }
        Ok(())
    }

    /// Adds `who`, by the thread's starter, at any time, with the history the starter picks.
    pub fn add(&self, actor: &Actor, who: Id, history: History, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        self.require_starter(actor)?;
        crate::room::refuse_erased(&self.log, &who)?;
        THREAD_LIFE.go(self.state_of(&who), ThreadMove::Add, ThreadState::In)?;
        Ok(self.with(at, actor.who, ChangeWhat::Add { who, history, role: None }))
    }

    /// Removes `who`, by the starter: access ends from that moment (SP-3).
    pub fn remove(&self, actor: &Actor, who: Id, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        self.require_starter(actor)?;
        THREAD_LIFE.go(self.state_of(&who), ThreadMove::Remove, ThreadState::Out)?;
        Ok(self.with(at, actor.who, ChangeWhat::Remove { who }))
    }

    /// The member leaves.
    pub fn leave(&self, actor: &Actor, at: Moment) -> Result<Changed<PrivateThread>, Refusal> {
        THREAD_LIFE.go(self.state_of(&actor.who), ThreadMove::Leave, ThreadState::Out)?;
        Ok(self.with(at, actor.who, ChangeWhat::Leave { who: actor.who }))
    }

    /// Writes that `who` was erased from the vault (SC5), as [`crate::room::RoomRoster::erase`] does.
    pub fn erase(&self, who: Id, by: Id, at: Moment) -> Changed<PrivateThread> {
        self.with(at, by, ChangeWhat::Erase { who })
    }

    fn with(&self, at: Moment, by: Id, what: ChangeWhat) -> Changed<PrivateThread> {
        let (log, line) = self.log.write(at, by, what);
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

    /// What being in the thread lets `who` see: the thread's place, in each window (SP-3).
    pub fn sights_of(&self, who: &Id) -> Vec<Sight> {
        self.fold()
            .get(who)
            .map(|f| f.windows.iter().map(|w| Sight { place: self.place, window: *w, floor: level::RESTRICTED }).collect())
            .unwrap_or_default()
    }

    /// The merge of two machines' copies of one thread's audience (SP-4).
    pub fn merge(&self, other: &PrivateThread) -> Result<PrivateThread, Refusal> {
        if self.thread != other.thread || self.room != other.room || self.place != other.place || self.starter != other.starter {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActorKind, Axis, Window};
    use core_base::fingerprint::Purpose;
    use core_base::register::WORD_NO_SUCH_MOVE;

    const P: Purpose = Purpose::new("test.scope.thread");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    fn human(s: &str) -> Actor {
        Actor { who: id(s), kind: ActorKind::Human }
    }

    #[test]
    fn the_thread_table_has_no_fault() {
        assert!(THREAD_LIFE.faults(crate::INVARIANTS).is_empty());
    }

    #[test]
    fn the_starter_adds_and_removes_and_a_member_leaves() {
        let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let t = PrivateThread::start(id("thread"), id("room"), place, &human("ann"), Moment(1)).unwrap().roster;
        let t = t.add(&human("ann"), id("bob"), History::FromNow, Moment(5)).unwrap().roster;
        assert_eq!(t.add(&human("bob"), id("cat"), History::Full, Moment(6)).unwrap_err().word, words::NOT_THE_STARTER);
        assert_eq!(t.remove(&human("bob"), id("ann"), Moment(6)).unwrap_err().word, words::NOT_THE_STARTER);
        assert_eq!(t.add(&human("ann"), id("bob"), History::Full, Moment(6)).unwrap_err().word, WORD_NO_SUCH_MOVE);
        let t = t.add(&human("ann"), id("cat"), History::Full, Moment(6)).unwrap().roster;
        assert_eq!(t.roster().member(&id("cat")).unwrap().window, Window::ALWAYS);
        assert_eq!(t.roster().member(&id("bob")).unwrap().window, Window { from: Some(Moment(5)), until: None });
        let t = t.leave(&human("cat"), Moment(7)).unwrap().roster;
        assert_eq!(t.state_of(&id("cat")), ThreadState::Out);
        let t = t.remove(&human("ann"), id("bob"), Moment(8)).unwrap().roster;
        assert_eq!(t.state_of(&id("bob")), ThreadState::Out);
        let t = t.add(&human("ann"), id("bob"), History::FromNow, Moment(9)).unwrap().roster;
        assert_eq!(t.state_of(&id("bob")), ThreadState::In);
        assert_eq!(t.state_of(&id("dan")), ThreadState::NotIn);
        assert_eq!(PrivateThread::from_bytes(&t.to_bytes()).unwrap(), t);
    }
}
