//! The change log of a roster (step 3, 1.1): the lines of a room's member list and the add and
//! remove events of a private thread. Who is in, since when and until when is the fold of the log;
//! it is never stored beside it, so a merge cannot leave the two apart.
//!
//! Each line names the lines its machine had when it was written (`knew`: the heads of the log
//! there). That is how a merge tells "made without knowing of it" from "made after it".
//!
//! The fold, per person (SP-3, SP-4; in the manner of GR-3 and VA-11):
//! - an add counts only when every end (leave or remove) of that person the log holds was known to
//!   it, or knew of it: an end that neither knew nor was known by the add wins, and the add gives
//!   no window at all (SP-4);
//! - an add that counts gives a window from its moment ("from now") or from the start ("full
//!   history"), until the earliest end that knew of it (SP-3);
//! - the person is in when some counted add has no end;
//! - a use made without knowing of a take-back does not count once the two meet (GR-3's second
//!   half, carried for a roster): an add or a role set that stood on the mover's place in the
//!   roster ([`Basis::Roster`]) counts for nothing when the mover's own removal or erasure neither
//!   knew of the line nor was known to it, or when, over the lines before it that count, the mover
//!   is not in or holds no role that may write it (so what hangs on a fallen add or a fallen
//!   promotion falls with it). A line that stood on a standing outside the roster is not touched.

use crate::{Moment, Window, words};
use core_base::fingerprint::Id;
use core_base::typed_id;
use core_base::register::{Name, Refusal};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

typed_id!(
    /// The id of one line of a change log: the hash of the line, so two machines that write the
    /// same line write the same id and a replay changes nothing.
    pub ChangeId, "scope.change"
);

/// What the one who adds chooses (ARCH-0006a `#private-thread-audience`: "share full history" or
/// "from now on"; there is no "last N days").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum History {
    Full,
    FromNow,
}

/// A room's own status. It hides nothing and refuses nothing: an archived room is listed, read and
/// written as before. Of two set apart on two machines, the greater one stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoomStatus {
    Active,
    Archived,
}

/// What one line says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeWhat {
    Add { who: Id, history: History, role: Option<Name> },
    SetRole { who: Id, role: Name },
    Leave { who: Id },
    Remove { who: Id },
    /// The person was erased from the vault (SC5). It wins over every line of that person before it
    /// or made apart from it, on every machine. Only a line that knew it counts again: an add taken
    /// for a person People let back in (`Mover::let_back_in`), a membership from that add on.
    Erase { who: Id },
    /// The room itself is archived, or active again. It is about no person: the fold of the members
    /// passes it over, and [`ChangeLog::status`] reads it.
    SetStatus {
        room: Id,
        status: RoomStatus,
    },
}

impl ChangeWhat {
    /// Whom the line is about: a person, or for a status the room itself.
    pub fn who(&self) -> Id {
        match self {
            ChangeWhat::Add { who, .. }
            | ChangeWhat::SetRole { who, .. }
            | ChangeWhat::Leave { who }
            | ChangeWhat::Remove { who }
            | ChangeWhat::Erase { who }
            | ChangeWhat::SetStatus { room: who, .. } => *who,
        }
    }
    fn is_end(&self) -> bool {
        matches!(self, ChangeWhat::Leave { .. } | ChangeWhat::Remove { .. })
    }
    fn status(&self) -> Option<RoomStatus> {
        match self {
            ChangeWhat::SetStatus { status, .. } => Some(*status),
            _ => None,
        }
    }
}

/// What a line's mover stood on when the line was written. The fold takes a use back only from a
/// mover whose footing in this roster fell: a standing proved outside it does not fall with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Basis {
    /// The mover's own membership of this roster, and the role they hold in it.
    Roster,
    /// A standing proved outside this roster: the making of it, the vault's Owner or an Admin, the
    /// Setting that lets an agent join by itself, People's erasure.
    Outside,
}

/// What a kind of roster says of its roles (a room passes its roles; a thread has none).
pub trait RoleRules {
    /// Between two roles set at once on two machines, the one that stands.
    fn stricter_of(&self, a: &Name, b: &Name) -> Name;
    /// True when a member who holds `role` may write a line that says `what`.
    fn may_write(&self, role: Option<&Name>, what: &ChangeWhat) -> bool;
}

/// A roster without roles: whoever is in may write every line.
pub struct NoRoles;
impl RoleRules for NoRoles {
    fn stricter_of(&self, a: &Name, _: &Name) -> Name {
        a.clone()
    }
    fn may_write(&self, _: Option<&Name>, _: &ChangeWhat) -> bool {
        true
    }
}

/// One line of a change log. Fields are read through methods; a line is made only by
/// [`ChangeLog::write`], and a line read from bytes is checked by [`ChangeLog::check`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    id: ChangeId,
    /// The heads of the log on the machine that wrote it, sorted.
    knew: Vec<ChangeId>,
    /// On the recording clock of that machine.
    at: Moment,
    /// Who made the move.
    by: Id,
    /// What the mover stood on.
    on: Basis,
    what: ChangeWhat,
}

impl Change {
    pub fn id(&self) -> ChangeId {
        self.id
    }
    pub fn knew(&self) -> &[ChangeId] {
        &self.knew
    }
    pub fn at(&self) -> Moment {
        self.at
    }
    pub fn by(&self) -> Id {
        self.by
    }
    pub fn on(&self) -> Basis {
        self.on
    }
    pub fn what(&self) -> &ChangeWhat {
        &self.what
    }
}

fn line_id(of: &Id, c: &Change) -> ChangeId {
    let Change { knew, at, by, on, what, id: _ } = c;
    let knew_bytes = postcard::to_allocvec(knew).expect("a list of ids always encodes");
    let what_bytes = postcard::to_allocvec(what).expect("a line's content holds only ids and names, which always encode");
    ChangeId::of(&[&of.to_stored(), &knew_bytes, &at.0.to_le_bytes(), &by.to_stored(), &[*on as u8], &what_bytes])
}

/// What the fold says of one person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberFold {
    pub who: Id,
    /// True when some add of this person counts and has no end.
    pub is_in: bool,
    /// The windows of every add that counts, ended or not, in the order of their start.
    pub windows: Vec<Window>,
    /// The stretches this person was in, one per add that counts and in the same order as `windows`: from the add's
    /// moment until the earliest end that knew of it (a window says what they may SEE; a stretch, when they were in).
    pub stretches: Vec<Window>,
    /// The window of the membership now, when in. Two adds that count and have no end (made at
    /// once on two machines) give the stricter of their windows.
    pub current: Option<Window>,
    /// The role now, when in and when the log carries one.
    pub role: Option<Name>,
    /// Earliest explicit leave/remove moment after any erasure, when the log holds an end line.
    pub earliest_end: Option<Moment>,
}

/// The change log of one roster (a room or a private thread).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeLog {
    of: Id,
    lines: BTreeMap<ChangeId, Change>,
}

impl ChangeLog {
    pub fn new(of: Id) -> ChangeLog {
        ChangeLog { of, lines: BTreeMap::new() }
    }

    /// The room or thread this log is of.
    pub fn of(&self) -> Id {
        self.of
    }
    pub fn len(&self) -> usize {
        self.lines.len()
    }
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
    /// The lines, by id (the same order on every machine).
    pub fn lines(&self) -> impl Iterator<Item = &Change> {
        self.lines.values()
    }

    /// The lines no other line knew.
    pub fn heads(&self) -> Vec<ChangeId> {
        let known: BTreeSet<ChangeId> = self.lines.values().flat_map(|c| c.knew.iter().copied()).collect();
        self.lines.keys().filter(|id| !known.contains(id)).copied().collect()
    }

    /// The log with one more line, written after everything this log holds. Gives the line too.
    pub(crate) fn write(&self, at: Moment, by: Id, on: Basis, what: ChangeWhat) -> (ChangeLog, Change) {
        let mut line = Change { id: ChangeId::of(&[]), knew: self.heads(), at, by, on, what };
        line.id = line_id(&self.of, &line);
        let mut next = self.clone();
        next.lines.insert(line.id, line.clone());
        (next, line)
    }

    /// One line is what its id says (so it is a line of this roster), and every line it knew is here.
    fn check_line(&self, c: &Change) -> Result<(), Refusal> {
        if line_id(&self.of, c) != c.id {
            return Err(Refusal::new(words::LOG_LINE_ALTERED, format!("a line of the log of {} is not what its id says", self.of)));
        }
        match c.knew.iter().find(|k| !self.lines.contains_key(k)) {
            Some(missing) => Err(Refusal::new(words::LOG_INCOMPLETE, format!("a line of the log of {} knew the line {missing}, which the log lacks", self.of))),
            None => Ok(()),
        }
    }

    /// Checks a log read from bytes or from another machine: every line's id is its own hash, it
    /// is filed under that id, and every line it knew is in the log.
    pub fn check(&self) -> Result<(), Refusal> {
        for (key, c) in &self.lines {
            if *key != c.id {
                return Err(Refusal::new(words::LOG_LINE_ALTERED, format!("a line of the log of {} is filed under another id", self.of)));
            }
            self.check_line(c)?;
        }
        Ok(())
    }

    /// The merge of two machines' logs of one roster: every line of both, once (SP-4 is the fold's
    /// rule, so the merge is a union and gives the same log whichever way round it is taken).
    // CHOICE[C59]: a remove beats an add made without seeing it; someone removed sees nothing written afterwards.
    pub fn merge(&self, other: &ChangeLog) -> Result<ChangeLog, Refusal> {
        if self.of != other.of {
            return Err(Refusal::new(words::OTHER_ROSTER, format!("the logs of {} and {} are of two rosters", self.of, other.of)));
        }
        self.check()?;
        other.check()?;
        let mut lines = self.lines.clone();
        for (id, c) in &other.lines {
            lines.entry(*id).or_insert_with(|| c.clone());
        }
        Ok(ChangeLog { of: self.of, lines })
    }

    /// Takes one line that another machine wrote: the line is what its id says (so it is a line of
    /// this roster) and every line it knew is here. A line the log already holds changes nothing.
    pub fn take(&mut self, line: Change) -> Result<(), Refusal> {
        self.check_line(&line)?;
        self.lines.entry(line.id).or_insert(line);
        Ok(())
    }

    /// The log as the act that carried `line` was proved to know it: the lines `after` names (the
    /// lines of this roster carried by the acts that act was written after) and every line before
    /// them. A line's own word of what it knew is not taken for it: it must name exactly the heads
    /// of that log. So a line that leaves out a removal its writer had seen, or names a line its
    /// act was not written after, is refused; and so is a line whose act knew nothing of the roster.
    pub fn as_proved_for(&self, line: &Change, after: &[ChangeId]) -> Result<ChangeLog, Refusal> {
        let known = self.as_known_by(after);
        if known.is_empty() {
            return Err(Refusal::new(words::LOG_INCOMPLETE, format!("a line came for the log of {} in an act written after no act of that roster", self.of)));
        }
        if known.heads() != line.knew {
            return Err(Refusal::new(words::LINE_KNEW_OTHERWISE, format!("a line of the log of {} does not name as known what the act that carries it was written after", self.of)));
        }
        Ok(known)
    }

    /// The log as the machine that wrote a line knew it: the lines `knew` names and every line before them.
    pub fn as_known_by(&self, knew: &[ChangeId]) -> ChangeLog {
        let anc = self.ancestors();
        let mut keep: BTreeSet<ChangeId> = knew.iter().copied().collect();
        keep.extend(knew.iter().filter_map(|k| anc.get(k)).flatten().copied());
        ChangeLog { of: self.of, lines: self.lines.iter().filter(|(id, _)| keep.contains(id)).map(|(id, c)| (*id, c.clone())).collect() }
    }

    /// For every line, every line before it (the lines it knew, and theirs).
    fn ancestors(&self) -> BTreeMap<ChangeId, BTreeSet<ChangeId>> {
        let mut done: BTreeMap<ChangeId, BTreeSet<ChangeId>> = BTreeMap::new();
        // Ids are hashes over `knew`, so the lines cannot form a cycle: each pass finishes at least
        // one line whose known lines are finished, until none is left. A line that knew a line the
        // log lacks is finished with what is there (`check` refuses such a log).
        while done.len() < self.lines.len() {
            let before = done.len();
            for (id, c) in &self.lines {
                if done.contains_key(id) {
                    continue;
                }
                let present: Vec<&ChangeId> = c.knew.iter().filter(|k| self.lines.contains_key(k)).collect();
                if present.iter().all(|k| done.contains_key(k)) {
                    let mut set = BTreeSet::new();
                    for k in present {
                        set.insert(*k);
                        set.extend(done[k].iter().copied());
                    }
                    done.insert(*id, set);
                }
            }
            if done.len() == before {
                break;
            }
        }
        done
    }

    /// True when a line says `who` was erased from the vault.
    pub fn is_erased(&self, who: &Id) -> bool {
        self.lines.values().any(|c| matches!(&c.what, ChangeWhat::Erase { who: erased } if erased == who))
    }

    /// The fold of the log: every person it names and no line erased.
    pub fn fold(&self, roles: &dyn RoleRules) -> BTreeMap<Id, MemberFold> {
        self.judged(roles).0
    }

    /// The status the log gives its room; `None` when no line that counts ever set one. The last
    /// one set stands. Of two set apart the archive stands, until a restore that knew of it.
    pub fn status(&self, roles: &dyn RoleRules) -> Option<RoomStatus> {
        // Most rooms were never archived: nothing to judge.
        if self.lines.values().all(|c| c.what.status().is_none()) {
            return None;
        }
        self.judged(roles).1
    }

    /// The latest moment a line of this log was written at.
    pub(crate) fn last_at(&self) -> Moment {
        let at = self.lines.values().map(|c| c.at).max();
        at.unwrap_or(Moment(0))
    }

    /// The members and the status, from one judgement of which lines count.
    fn judged(&self, roles: &dyn RoleRules) -> (BTreeMap<Id, MemberFold>, Option<RoomStatus>) {
        let anc = self.ancestors();
        let before = |a: &ChangeId, b: &ChangeId| anc.get(b).is_some_and(|s| s.contains(a));
        let apart = |a: &ChangeId, b: &ChangeId| a != b && !before(a, b) && !before(b, a);
        let mut by_person: BTreeMap<Id, Vec<&Change>> = BTreeMap::new();
        for c in self.lines.values().filter(|c| c.what.status().is_none()) {
            by_person.entry(c.what.who()).or_default().push(c);
        }
        let of = |who: &Id| by_person.get(who).map(Vec::as_slice).unwrap_or_default();
        // What the lines about one person amount to, over the lines before `upto` (all of them for
        // `None`), given which adds and role sets count. A line erased: only the lines that knew every erasure of the
        // person count (an add for a person let back in, and what follows it); `None` when there is none.
        let member = |who: &Id, upto: Option<&ChangeId>, counts: &BTreeMap<ChangeId, bool>| -> Option<MemberFold> {
            let lines: Vec<&Change> = of(who).iter().copied().filter(|c| upto.is_none_or(|l| before(&c.id, l))).collect();
            let erasures: Vec<&Change> = lines.iter().copied().filter(|c| matches!(c.what, ChangeWhat::Erase { .. })).collect();
            let lines: Vec<&Change> = lines.into_iter().filter(|c| erasures.iter().all(|e| before(&e.id, &c.id))).collect();
            if !erasures.is_empty() && lines.is_empty() {
                return None;
            }
            let counted_line = |c: &Change| counts.get(&c.id).copied().unwrap_or(false);
            let ends: Vec<&Change> = lines.iter().copied().filter(|c| c.what.is_end()).collect();
            let mut counted: Vec<(&Change, Window)> = Vec::new();
            for a in lines.iter().copied().filter(|a| counted_line(a)) {
                let ChangeWhat::Add { history, .. } = &a.what else { continue };
                // SP-3: the window ends at the earliest end that knew of the add.
                let until = ends.iter().filter(|e| before(&a.id, &e.id)).map(|e| e.at).min();
                let from = match history {
                    History::Full => None,
                    History::FromNow => Some(a.at),
                };
                counted.push((a, Window { from, until }));
            }
            counted.sort_by_key(|(a, w)| (w.from, a.at, a.id));
            let live: Vec<&(&Change, Window)> = counted.iter().filter(|(_, w)| w.until.is_none()).collect();
            // Open windows meet in the latest start (`None`, the full history, is the earliest).
            let current = (!live.is_empty()).then(|| Window { from: live.iter().map(|(_, w)| w.from).max().flatten(), until: None });
            // The roles set after a live add, not overtaken by a later one; else the adds' own.
            let sets: Vec<&Change> = lines
                .iter()
                .copied()
                .filter(|c| matches!(c.what, ChangeWhat::SetRole { .. }) && counted_line(c))
                .filter(|c| live.iter().any(|(a, _)| before(&a.id, &c.id)))
                .collect();
            let mut pick: Vec<Name> = sets
                .iter()
                .filter(|s| !sets.iter().any(|t| before(&s.id, &t.id)))
                .filter_map(|s| match &s.what {
                    ChangeWhat::SetRole { role, .. } => Some(role.clone()),
                    _ => None,
                })
                .collect();
            if pick.is_empty() {
                pick = live
                    .iter()
                    .filter_map(|(a, _)| match &a.what {
                        ChangeWhat::Add { role, .. } => role.clone(),
                        _ => None,
                    })
                    .collect();
            }
            Some(MemberFold {
                who: *who,
                is_in: !live.is_empty(),
                windows: counted.iter().map(|(_, w)| *w).collect(),
                stretches: counted.iter().map(|(a, w)| Window { from: Some(a.at), until: w.until }).collect(),
                current,
                role: pick.into_iter().reduce(|x, y| roles.stricter_of(&x, &y)),
                earliest_end: ends.iter().map(|e| e.at).min(),
            })
        };
        // Which adds, role sets and statuses count, from the earliest line on (a line has more
        // lines before it than any line it knew). A use that stood on the roster counts only while
        // its footing survives: the mover was not removed or erased without the line knowing of it,
        // and over the lines before it THAT COUNT the mover is in, with a role that may write it.
        // So an add that needed a promotion falls with the promotion. A leave and a remove always
        // count (a take-back wins), and so does a line that stood on a standing outside the roster.
        let mut in_order: Vec<&Change> = self.lines.values().collect();
        in_order.sort_by_key(|c| (anc.get(&c.id).map_or(0, BTreeSet::len), c.id));
        let mut counts: BTreeMap<ChangeId, bool> = BTreeMap::new();
        for line in in_order {
            let is_add = matches!(line.what, ChangeWhat::Add { .. });
            let is_set = matches!(
                line.what,
                ChangeWhat::SetRole { .. } | ChangeWhat::SetStatus { .. }
            );
            let footing_fell = (is_add || is_set) && line.on == Basis::Roster && {
                let taken_back = of(&line.by).iter().any(|e| matches!(e.what, ChangeWhat::Remove { .. } | ChangeWhat::Erase { .. }) && apart(&e.id, &line.id));
                taken_back || !member(&line.by, Some(&line.id), &counts).is_some_and(|m| m.is_in && roles.may_write(m.role.as_ref(), &line.what))
            };
            // SP-4: an end made without knowing of this add, and not known to it, wins.
            let met_an_end = is_add && of(&line.what.who()).iter().any(|e| e.what.is_end() && apart(&e.id, &line.id));
            counts.insert(line.id, !footing_fell && !met_an_end);
        }
        let members = by_person
            .keys()
            .filter_map(|who| member(who, None, &counts).map(|m| (*who, m)))
            .collect();
        let set: Vec<(&ChangeId, RoomStatus)> = self
            .lines
            .values()
            .filter(|c| counts[&c.id])
            .filter_map(|c| c.what.status().map(|status| (&c.id, status)))
            .collect();
        let status = set
            .iter()
            .filter(|(id, _)| !set.iter().any(|(later, _)| before(id, later)))
            .map(|(_, status)| *status)
            .max();
        (members, status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;

    const P: Purpose = Purpose::new("test.scope.log");

    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    fn add(who: Id, history: History) -> ChangeWhat {
        ChangeWhat::Add { who, history, role: None }
    }

    #[test]
    fn a_log_checks_its_lines_and_a_replay_changes_nothing() {
        let (first, second) = (id("first"), id("second"));
        let log = ChangeLog::new(id("room"));
        let (log, line) = log.write(Moment(1), first, Basis::Outside, add(first, History::Full));
        let (log2, _) = log.write(Moment(2), first, Basis::Roster, add(second, History::FromNow));
        assert!(log2.check().is_ok());
        assert_eq!(log2.heads().len(), 1);
        assert_eq!(log2.merge(&log2).unwrap(), log2, "a replay of the same lines changes nothing");
        assert_eq!(log2.merge(&log).unwrap(), log2);
        // A line whose content was changed after it was written is refused.
        let mut bad = log2.clone();
        let l = bad.lines.get_mut(&line.id).unwrap();
        l.at = Moment(0);
        assert_eq!(bad.check().unwrap_err().word, words::LOG_LINE_ALTERED);
        // A line that knew a line the log lacks is refused.
        let mut cut = log2.clone();
        cut.lines.remove(&line.id);
        assert_eq!(cut.check().unwrap_err().word, words::LOG_INCOMPLETE);
        assert_eq!(log.merge(&ChangeLog::new(id("other"))).unwrap_err().word, words::OTHER_ROSTER);
    }
}
