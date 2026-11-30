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
//!   half, carried for a roster): an add or a role set by a mover whose own removal or erasure
//!   neither knew of the line nor was known to it counts for nothing, and neither does a move by
//!   someone whose every add known to that move counts for nothing.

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

/// What one line says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeWhat {
    Add { who: Id, history: History, role: Option<Name> },
    SetRole { who: Id, role: Name },
    Leave { who: Id },
    Remove { who: Id },
    /// The person was erased from the vault (SC5). It wins over every add of that person, known to
    /// it or not, before it or after: the fold then says nothing of them, on every machine.
    Erase { who: Id },
}

impl ChangeWhat {
    pub fn who(&self) -> Id {
        match self {
            ChangeWhat::Add { who, .. }
            | ChangeWhat::SetRole { who, .. }
            | ChangeWhat::Leave { who }
            | ChangeWhat::Remove { who }
            | ChangeWhat::Erase { who } => *who,
        }
    }
    fn is_end(&self) -> bool {
        matches!(self, ChangeWhat::Leave { .. } | ChangeWhat::Remove { .. })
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
    pub fn what(&self) -> &ChangeWhat {
        &self.what
    }
}

fn line_id(of: &Id, knew: &[ChangeId], at: Moment, by: &Id, what: &ChangeWhat) -> ChangeId {
    let knew_bytes = postcard::to_allocvec(knew).expect("a list of ids always encodes");
    let what_bytes = postcard::to_allocvec(what).expect("a line's content holds only ids and names, which always encode");
    ChangeId::of(&[&of.to_stored(), &knew_bytes, &at.0.to_le_bytes(), &by.to_stored(), &what_bytes])
}

/// What the fold says of one person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberFold {
    pub who: Id,
    /// True when some add of this person counts and has no end.
    pub is_in: bool,
    /// The windows of every add that counts, ended or not, in the order of their start.
    pub windows: Vec<Window>,
    /// The window of the membership now, when in. Two adds that count and have no end (made at
    /// once on two machines) give the stricter of their windows.
    pub current: Option<Window>,
    /// The role now, when in and when the log carries one.
    pub role: Option<Name>,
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
    pub(crate) fn write(&self, at: Moment, by: Id, what: ChangeWhat) -> (ChangeLog, Change) {
        let knew = self.heads();
        let id = line_id(&self.of, &knew, at, &by, &what);
        let line = Change { id, knew, at, by, what };
        let mut next = self.clone();
        next.lines.insert(id, line.clone());
        (next, line)
    }

    /// Checks a log read from bytes or from another machine: every line's id is its own hash, it
    /// is filed under that id, and every line it knew is in the log.
    pub fn check(&self) -> Result<(), Refusal> {
        for (key, c) in &self.lines {
            if *key != c.id || line_id(&self.of, &c.knew, c.at, &c.by, &c.what) != c.id {
                return Err(Refusal::new(words::LOG_LINE_ALTERED, format!("a line of the log of {} is not what its id says", self.of)));
            }
            if let Some(missing) = c.knew.iter().find(|k| !self.lines.contains_key(k)) {
                return Err(Refusal::new(
                    words::LOG_INCOMPLETE,
                    format!("a line of the log of {} knew the line {missing}, which the log lacks", self.of),
                ));
            }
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
        if line_id(&self.of, &line.knew, line.at, &line.by, &line.what) != line.id {
            return Err(Refusal::new(words::LOG_LINE_ALTERED, format!("a line for the log of {} is not what its id says", self.of)));
        }
        if let Some(missing) = line.knew.iter().find(|k| !self.lines.contains_key(k)) {
            return Err(Refusal::new(words::LOG_INCOMPLETE, format!("a line for the log of {} knew the line {missing}, which the log lacks", self.of)));
        }
        self.lines.entry(line.id).or_insert(line);
        Ok(())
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

    /// The fold of the log: every person it names and no line erased. `stricter_role` decides between two roles set
    /// at once on two machines (a room passes its roles' order; a thread has no roles).
    pub fn fold(&self, stricter_role: &dyn Fn(&Name, &Name) -> Name) -> BTreeMap<Id, MemberFold> {
        let anc = self.ancestors();
        let before = |a: &ChangeId, b: &ChangeId| anc.get(b).is_some_and(|s| s.contains(a));
        let apart = |a: &ChangeId, b: &ChangeId| a != b && !before(a, b) && !before(b, a);
        let mut by_person: BTreeMap<Id, Vec<&Change>> = BTreeMap::new();
        for c in self.lines.values() {
            by_person.entry(c.what.who()).or_default().push(c);
        }
        // Which adds count and which movers' lines count, worked out from the earliest line on (a
        // line has more lines before it than any line it knew). A mover with no add before the
        // line moved on a standing the Gate proved outside this roster (its maker, the vault's Owner).
        let mut in_order: Vec<&Change> = self.lines.values().collect();
        in_order.sort_by_key(|c| (anc.get(&c.id).map_or(0, BTreeSet::len), c.id));
        let (mut add_counts, mut mover_counts): (BTreeMap<ChangeId, bool>, BTreeMap<ChangeId, bool>) = Default::default();
        for line in in_order {
            let of = |who: &Id| by_person.get(who).map(Vec::as_slice).unwrap_or_default();
            let taken_back = of(&line.by).iter().any(|e| matches!(e.what, ChangeWhat::Remove { .. } | ChangeWhat::Erase { .. }) && apart(&e.id, &line.id));
            let mut own_adds = of(&line.by).iter().filter(|a| matches!(a.what, ChangeWhat::Add { .. }) && before(&a.id, &line.id)).peekable();
            let stands = own_adds.peek().is_none() || own_adds.any(|a| add_counts.get(&a.id).copied().unwrap_or(false));
            mover_counts.insert(line.id, !taken_back && stands);
            if matches!(line.what, ChangeWhat::Add { .. }) {
                // SP-4: an end made without knowing of this add, and not known to it, wins.
                let met_an_end = of(&line.what.who()).iter().any(|e| e.what.is_end() && apart(&e.id, &line.id));
                add_counts.insert(line.id, !taken_back && stands && !met_an_end);
            }
        }
        let counts = |of: &BTreeMap<ChangeId, bool>, line: &Change| of.get(&line.id).copied().unwrap_or(false);
        let mut out = BTreeMap::new();
        for (who, lines) in by_person {
            if lines.iter().any(|c| matches!(c.what, ChangeWhat::Erase { .. })) {
                continue;
            }
            let ends: Vec<&Change> = lines.iter().copied().filter(|c| c.what.is_end()).collect();
            let mut counted: Vec<(&Change, Window)> = Vec::new();
            for a in lines.iter().copied() {
                let ChangeWhat::Add { history, .. } = &a.what else { continue };
                if !counts(&add_counts, a) {
                    continue;
                }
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
            let current = (!live.is_empty())
                .then(|| Window { from: live.iter().map(|(_, w)| w.from).max().flatten(), until: None });
            let role = if live.is_empty() {
                None
            } else {
                // The roles set after a live add, not overtaken by a later one; else the adds' own.
                let sets: Vec<&Change> = lines
                    .iter()
                    .copied()
                    .filter(|c| matches!(c.what, ChangeWhat::SetRole { .. }) && counts(&mover_counts, c))
                    .filter(|c| live.iter().any(|(a, _)| before(&a.id, &c.id)))
                    .collect();
                let newest: Vec<Name> = sets
                    .iter()
                    .filter(|s| !sets.iter().any(|t| before(&s.id, &t.id)))
                    .filter_map(|s| match &s.what {
                        ChangeWhat::SetRole { role, .. } => Some(role.clone()),
                        _ => None,
                    })
                    .collect();
                let from_adds: Vec<Name> = live
                    .iter()
                    .filter_map(|(a, _)| match &a.what {
                        ChangeWhat::Add { role, .. } => role.clone(),
                        _ => None,
                    })
                    .collect();
                let pick = if newest.is_empty() { from_adds } else { newest };
                pick.into_iter().reduce(|x, y| stricter_role(&x, &y))
            };
            out.insert(
                who,
                MemberFold {
                    who,
                    is_in: !live.is_empty(),
                    windows: counted.iter().map(|(_, w)| *w).collect(),
                    current,
                    role,
                },
            );
        }
        out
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
    fn no_roles(a: &Name, _: &Name) -> Name {
        a.clone()
    }
    fn add(who: Id, history: History) -> ChangeWhat {
        ChangeWhat::Add { who, history, role: None }
    }

    #[test]
    fn a_log_checks_its_lines_and_a_replay_changes_nothing() {
        let (ann, bob) = (id("ann"), id("bob"));
        let log = ChangeLog::new(id("room"));
        let (log, line) = log.write(Moment(1), ann, add(ann, History::Full));
        let (log2, _) = log.write(Moment(2), ann, add(bob, History::FromNow));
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

    #[test]
    fn the_fold_gives_windows_and_the_current_membership() {
        let (ann, bob) = (id("ann"), id("bob"));
        let log = ChangeLog::new(id("room"));
        let (log, _) = log.write(Moment(1), ann, add(ann, History::Full));
        let (log, _) = log.write(Moment(10), ann, add(bob, History::FromNow));
        let (log, _) = log.write(Moment(20), ann, ChangeWhat::Remove { who: bob });
        let (log, _) = log.write(Moment(30), ann, add(bob, History::FromNow));
        let f = log.fold(&no_roles);
        assert!(f[&ann].is_in);
        assert_eq!(f[&ann].current, Some(Window::ALWAYS));
        let b = &f[&bob];
        assert!(b.is_in);
        assert_eq!(
            b.windows,
            vec![
                Window { from: Some(Moment(10)), until: Some(Moment(20)) },
                Window { from: Some(Moment(30)), until: None }
            ]
        );
        assert_eq!(b.current, Some(Window { from: Some(Moment(30)), until: None }));
    }
}
