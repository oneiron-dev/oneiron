//! The audience rule (DESIGN.md 3.11 "The audience of an act"; step 2, seam 4, mend 1; SP-1).
//!
//! Showing something to people is judged against the people who will see it: the members of the
//! destination's own roster now, and the contacts the act's input names (the Gate finds who is at
//! an address from Memory's rows; a pack cannot hand in that answer). Each reader comes with a
//! scope value. Every row shown, and every source its words came from, must be admitted by every
//! reader; else the act is refused, naming readers and rows by id only, never their content.
//!
//! Nothing is stored: the rule is a function of the roster and the values at the moment of the act
//! (SP-1). The verdict, when yes, is bound to the write: [`AudienceBound`] names the destination,
//! its readers and every row and source, and the Gate commits it with the write, so a line an agent
//! read in a private thread cannot be carried into a wider room later by the same write (A18).
// CHOICE[C11]: who may read a derived row is Memory's; Scope is handed the rows and their sources and only compares.
// TRIAL[scope-6]: a reader added "from now" is refused older rows of the same place; the accepted page lets one who knew something tell a newcomer (ARCH-0006a #agent-room-history).

use crate::{Moment, Place, Roster, ScopeValue, ScopeValueRules, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use std::collections::BTreeSet;

/// One row to be shown, or one source of its words: where it sits, when it was written, and its
/// sensitivity band (a row carries its own; [`crate::level::UNSTAMPED`] when it has no stamp).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub row: Id,
    pub place: Place,
    pub written: Moment,
    pub level: u8,
}

/// Why one reader may not be shown one row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unseeable {
    /// The Gate handed no scope value for this reader.
    NoValue,
    /// No sight of the reader holds the row's place.
    Place,
    /// A sight holds the place, but not the moment the row was written.
    Window,
    /// A sight holds the place and the moment, but not the row's band.
    Level,
}

impl Unseeable {
    pub fn word(&self) -> Name {
        match self {
            Unseeable::NoValue => words::AUDIENCE_NO_VALUE,
            Unseeable::Place => words::AUDIENCE_PLACE,
            Unseeable::Window => words::AUDIENCE_WINDOW,
            Unseeable::Level => words::AUDIENCE_LEVEL,
        }
    }
}

/// One reader who may not see one row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unseen {
    pub reader: Id,
    pub row: Id,
    pub why: Unseeable,
}

/// The refusal of the audience rule: every pair of reader and row that fails, by id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudienceRefused {
    pub destination: Id,
    pub unseen: Vec<Unseen>,
}

impl AudienceRefused {
    pub fn refusal(&self) -> Refusal {
        let readers: BTreeSet<Id> = self.unseen.iter().map(|u| u.reader).collect();
        let rows: BTreeSet<Id> = self.unseen.iter().map(|u| u.row).collect();
        let pairs: Vec<String> = self.unseen.iter().map(|u| format!("{} may not see {} ({})", u.reader, u.row, u.why.word())).collect();
        Refusal::new(
            words::AUDIENCE_WIDER,
            format!(
                "{} readers of {} may not see {} of the rows shown: {}",
                readers.len(),
                self.destination,
                rows.len(),
                pairs.join("; ")
            ),
        )
    }
}

impl From<AudienceRefused> for Refusal {
    fn from(a: AudienceRefused) -> Refusal {
        a.refusal()
    }
}

/// The yes of the audience rule, bound to the write that lands with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudienceBound {
    pub destination: Id,
    pub at: Moment,
    /// Every reader judged, sorted.
    pub readers: Vec<Id>,
    /// Every row and source judged, sorted.
    pub rows: Vec<Id>,
}

fn why_not(value: &ScopeValue, row: &Shown) -> Option<Unseeable> {
    if value.admits(&row.place, row.written, row.level) {
        return None;
    }
    let at_place: Vec<_> = value.sights.iter().filter(|s| row.place.is_inside(&s.place)).collect();
    if at_place.is_empty() {
        return Some(Unseeable::Place);
    }
    if !at_place.iter().any(|s| s.window.contains(row.written)) {
        return Some(Unseeable::Window);
    }
    Some(Unseeable::Level)
}

/// Judges whether `rows` (the rows to show and every source of their words) may be shown at the
/// destination whose roster is `destination`, at `at`. The readers are the roster's members whose
/// membership is open at `at`, and the `contacts` the act's input names (with them anyone present
/// who is not on the roster: nobody the answer reaches is left out of the check, SC6). `values` holds the scope
/// value of each reader; a value for anyone who is not a reader is not read, so it can neither
/// widen nor narrow the answer. A reader without a value is shown nothing.
pub fn judge_audience(
    rows: &[Shown],
    destination: &Roster,
    contacts: &[Id],
    values: &[ScopeValue],
    at: Moment,
) -> Result<AudienceBound, AudienceRefused> {
    let readers = readers_of(destination, contacts, at);
    let mut unseen = Vec::new();
    for reader in &readers {
        let value = values.iter().find(|v| &v.reader == reader);
        for row in rows {
            let why = match value {
                None => Some(Unseeable::NoValue),
                Some(v) => why_not(v, row),
            };
            if let Some(why) = why {
                unseen.push(Unseen { reader: *reader, row: row.row, why });
            }
        }
    }
    if !unseen.is_empty() {
        return Err(AudienceRefused { destination: destination.of, unseen });
    }
    let rows: BTreeSet<Id> = rows.iter().map(|r| r.row).collect();
    Ok(AudienceBound { destination: destination.of, at, readers: readers.into_iter().collect(), rows: rows.into_iter().collect() })
}

/// The readers of an act shown at `destination` at `at`: the roster's members whose membership is
/// open then, and the contacts the act's input names.
fn readers_of(destination: &Roster, contacts: &[Id], at: Moment) -> BTreeSet<Id> {
    destination.members.iter().filter(|m| m.window.contains(at)).map(|m| m.who).chain(contacts.iter().copied()).collect()
}

/// What may be shown at the destination, as one scope (SP-1, SC1, SC6): the caller's scope met with
/// the scope of every reader there, worked out from the roster at each call. It admits a row exactly
/// when the caller may read it and [`judge_audience`] would let it be shown, so a body that reads
/// through it finds nothing it could not show. No reader is left out of the meet: one the Gate
/// handed no value for sees nothing, and then nothing may be shown. (What a turn may draw on while
/// the Owner is present is [`crate::disclosure::Clamp`].)
pub fn audience_scope(caller: &ScopeValue, destination: &Roster, contacts: &[Id], values: &[ScopeValue], at: Moment) -> ScopeValue {
    let others: Vec<ScopeValue> = readers_of(destination, contacts, at)
        .into_iter()
        .map(|reader| values.iter().find(|v| v.reader == reader).cloned().unwrap_or_else(|| ScopeValue::nothing(reader, at)))
        .collect();
    crate::reader::met_into_one(caller, &others)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::History;
    use crate::roles::RoomRoles;
    use crate::room::RoomRoster;
    use crate::thread::PrivateThread;
    use crate::{Actor, ActorKind, Axis, Sight, Window, level};
    use core_base::fingerprint::Purpose;

    const P: Purpose = Purpose::new("test.scope.audience");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    fn human(s: &str) -> Actor {
        Actor { who: id(s), kind: ActorKind::Human }
    }
    fn world() -> Place {
        Place::whole_world(id("world"))
    }
    fn room_place() -> Place {
        Place { relationship: Axis::One(id("room")), ..world() }
    }
    fn thread_place() -> Place {
        Place { relationship: Axis::One(id("thread")), ..world() }
    }
    /// The owner sees the whole world at every band (the Gate makes this from the owner's Grant).
    fn owner_value(at: Moment) -> ScopeValue {
        ScopeValue { reader: id("owner"), at, sights: vec![Sight { place: world(), window: Window::ALWAYS, floor: u8::MAX }] }
    }
    fn value_from(who: &str, at: Moment, sights: Vec<Sight>) -> ScopeValue {
        ScopeValue { reader: id(who), at, sights }
    }

    #[test]
    fn an_agent_that_reads_a_private_line_cannot_carry_it_into_a_wider_room() {
        // The room: owner, agent, second. The private thread: owner and agent.
        let room = RoomRoster::make(id("room"), room_place(), RoomRoles::shipped(), &human("owner"), Moment(1)).unwrap().roster;
        let room = room.add(&human("owner"), id("agent"), History::Full, None, Moment(2)).unwrap().roster;
        let room = room.add(&human("owner"), id("second"), History::Full, None, Moment(3)).unwrap().roster;
        let thread = PrivateThread::start(id("thread"), id("room"), thread_place(), &human("owner"), Moment(4)).unwrap().roster;
        let thread = thread.add(&human("owner"), id("agent"), History::Full, Moment(5)).unwrap().roster;
        let at = Moment(20);
        let value = |who: &str| {
            let mut s = room.sights_of(&id(who));
            s.extend(thread.sights_of(&id(who)));
            value_from(who, at, s)
        };
        let values = vec![owner_value(at), value("agent"), value("second")];
        let line = Shown { row: id("private line"), place: thread_place(), written: Moment(10), level: level::UNSTAMPED };
        let reply = Shown { row: id("reply"), place: room_place(), written: at, level: level::UNSTAMPED };
        // Into the thread: every reader there may see it.
        let ok = judge_audience(&[reply, line], &thread.roster(), &[], &values, at).unwrap();
        assert_eq!(ok.readers, {
            let mut v = vec![id("owner"), id("agent")];
            v.sort();
            v
        });
        // Into the room: second is on the room's roster and holds no sight of the thread.
        let err = judge_audience(&[reply, line], &room.roster(), &[], &values, at).unwrap_err();
        assert_eq!(err.unseen, vec![Unseen { reader: id("second"), row: id("private line"), why: Unseeable::Place }]);
        let r = err.refusal();
        assert_eq!(r.word, words::AUDIENCE_WIDER);
        assert!(r.why.contains(&id("second").to_string()) && !r.why.contains("private line"), "ids only, never content");
        // The reply alone may be shown in the room.
        assert!(judge_audience(&[reply], &room.roster(), &[], &values, at).is_ok());
    }

    #[test]
    fn a_contact_named_by_the_input_is_a_reader_and_an_unknown_one_sees_only_what_is_public() {
        let mail = crate::Roster { of: id("mail to hana"), members: vec![] };
        let at = Moment(30);
        let hana = crate::contact::contact_scope_value(id("hana"), None, at, &[world()]);
        let public = Shown { row: id("public row"), place: room_place(), written: Moment(1), level: level::PUBLIC };
        let sensitive = Shown { row: id("sensitive row"), place: room_place(), written: Moment(1), level: level::SENSITIVE };
        assert!(judge_audience(&[public], &mail, &[id("hana")], &[hana.clone()], at).is_ok());
        let err = judge_audience(&[public, sensitive], &mail, &[id("hana")], &[hana], at).unwrap_err();
        assert_eq!(err.unseen, vec![Unseen { reader: id("hana"), row: id("sensitive row"), why: Unseeable::Level }]);
        // A reader with no value is shown nothing; a value for someone who is not a reader is not read.
        let err = judge_audience(&[public], &mail, &[id("dora")], &[owner_value(at)], at).unwrap_err();
        assert_eq!(err.unseen[0].why, Unseeable::NoValue);
        assert!(judge_audience(&[sensitive], &mail, &[], &[ScopeValue::nothing(id("x"), at)], at).is_ok());
    }

    #[test]
    fn sp_1_what_a_room_may_show_is_worked_out_from_its_roster_at_each_read() {
        let room = RoomRoster::make(id("room"), room_place(), RoomRoles::shipped(), &human("owner"), Moment(1)).unwrap().roster;
        let room = room.add(&human("owner"), id("guest"), History::Full, None, Moment(2)).unwrap().roster;
        let at = Moment(10);
        let guest = value_from("guest", at, room.sights_of(&id("guest")));
        let values = vec![owner_value(at), guest];
        let elsewhere = Shown { row: id("vault row"), place: Place { project: Axis::One(id("p")), ..world() }, written: Moment(5), level: 1 };
        assert!(judge_audience(&[elsewhere], &room.roster(), &[], &values, at).is_err(), "the guest is on the roster");
        // The same question after the guest is removed: the answer follows the roster, nothing was kept.
        let room = room.remove(&human("owner"), id("guest"), Moment(11)).unwrap().roster;
        assert!(judge_audience(&[elsewhere], &room.roster(), &[], &values, Moment(12)).is_ok());
    }

    /// The cases of the old room ceiling that are not a member's: the vault's Owner reading a
    /// private thread from outside it is bounded by its own scope and by every member's, and by its
    /// own alone when nobody is in the thread now; the room's members are never brought in.
    #[test]
    fn an_owner_reading_a_private_thread_from_outside_meets_its_members_and_stands_alone_when_it_is_empty() {
        use crate::reader::{Proved, reader_scope};
        let at = Moment(20);
        let owner = reader_scope(id("owner of the vault"), at, Proved::Owner { worlds: &[id("world")] });
        let thread = PrivateThread::start(id("thread"), id("room"), thread_place(), &human("starter"), Moment(4)).unwrap().roster;
        let starter = reader_scope(id("starter"), at, Proved::Sights(&thread.sights_of(&id("starter"))));
        let in_thread = (thread_place(), Moment(10), level::SENSITIVE);
        let in_room = (room_place(), Moment(10), level::SENSITIVE);
        let admits = |v: &ScopeValue, (place, written, band): (Place, Moment, u8)| v.admits(&place, written, band);
        let with_members = audience_scope(&owner, &thread.roster(), &[], std::slice::from_ref(&starter), at);
        assert!(admits(&with_members, in_thread) && !admits(&with_members, in_room), "what the thread's member may not read is not read into the thread");
        assert!(!admits(&audience_scope(&owner, &thread.roster(), &[], &[], at), in_thread), "a member the Gate handed no value for is not dropped from the check");
        let empty = thread.leave(&human("starter"), Moment(15)).unwrap().roster;
        let alone = audience_scope(&owner, &empty.roster(), &[], &[], at);
        assert!(admits(&alone, in_thread) && admits(&alone, in_room), "nobody is in it: the Owner's own scope bounds the read");
    }

    #[test]
    fn a_reader_added_from_now_is_refused_what_was_written_before() {
        let room = RoomRoster::make(id("room"), room_place(), RoomRoles::shipped(), &human("owner"), Moment(1)).unwrap().roster;
        let room = room.add(&human("owner"), id("late"), History::FromNow, None, Moment(50)).unwrap().roster;
        let at = Moment(60);
        let values = vec![owner_value(at), value_from("late", at, room.sights_of(&id("late")))];
        let old = Shown { row: id("old message"), place: room_place(), written: Moment(40), level: level::UNSTAMPED };
        let err = judge_audience(&[old], &room.roster(), &[], &values, at).unwrap_err();
        assert_eq!(err.unseen[0].why, Unseeable::Window);
    }
}
