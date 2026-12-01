//! The rule of a class of capsule (the encryption switch's design, version 2: part 5 "The rule", part 7 "The
//! catalogue, our marks, and what counts in his vault", part 14 "What the Owner sees"; the switch's piece 4).
//!
//! A rule is a short sentence about counts, kinds and families that a list of parts either meets or fails:
//! "at least 1 classical and at least 2 post-quantum from 2 different families". It names no algorithm. Here are
//! its grammar ([`Rule`], [`Line`]), its one stored form ([`Rule::to_value`], read by [`Rule::read`]), the check
//! of a list against it ([`Rule::meets`]), the comparison of two rules ([`Rule::compare`]) and what a list
//! stands on ([`stands_on`]).
//!
//! All of it is pure functions over the facts of the crypto leaf's catalogue (id, kind, family, group), handed
//! in as values ([`catalogue_facts`] gives the build's). This module holds no secret byte and no key, opens
//! nothing, and reaches no Setting and no Gate: the policy that carries a rule is the switch's piece 5. Whatever
//! cannot be read is [`Unreadable`] and is never guessed: a caller that gets it seals to no public key.

use core_base::register::Name;
use core_decls::setting::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub use leaf_crypto::{AlgorithmFacts, AlgorithmId, Family, Group, PartKind};

/// The version of the grammar this build reads and writes. A rule of another version is [`Unreadable`].
pub const GRAMMAR_V1: i64 = 1;

/// The default list the build declares, for every class: today's two parts, which meet [`Rule::default_of_the_build`].
/// The leaf names the pair, once; this is that item under the name the policy reads it by.
pub const DEFAULT_LIST: [AlgorithmId; 2] = leaf_crypto::KEM_X25519_MLKEM1024_V1_PARTS;

const GRAMMAR: &str = "grammar";
const LINES: &str = "lines";
const KIND: &str = "kind";
const AT_LEAST: &str = "at_least";
const OF_FAMILY: &str = "of_family";
const OF_GROUP: &str = "of_group";
const FROM: &str = "from";
const DIFFERENT: &str = "different";

/// The three kinds of grammar version 1. A fourth kind is a new version of the grammar, never a longer list here.
const KINDS: [PartKind; 3] = [PartKind::Classical, PartKind::PostQuantum, PartKind::SharedSecret];

/// The facts of every row of the build's catalogue: what the functions of this module take as `catalogue`.
pub fn catalogue_facts() -> Vec<AlgorithmFacts> {
    leaf_crypto::catalogue().iter().map(|row| row.facts).collect()
}

/// Why a rule or a list is not read. It stops the work: nothing is guessed in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// The rule is written in a grammar version this build does not know.
    GrammarVersion(i64),
    /// The rule names a family or a group that no algorithm of the catalogue has.
    UnknownName(Name),
    /// The list names an algorithm the catalogue does not have.
    UnknownAlgorithm(AlgorithmId),
    /// The list names one algorithm twice.
    RepeatedAlgorithm(AlgorithmId),
    /// The policy names a payload cipher this build does not have.
    UnknownCipher(u16),
    /// The value is not the one way a rule of this grammar is written, or says what the grammar cannot.
    Shape(String),
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unreadable::GrammarVersion(v) => write!(f, "rule: grammar version {v} is not read by this build"),
            Unreadable::UnknownName(name) => write!(f, "rule: no algorithm of this build's catalogue has the family or group {name}"),
            Unreadable::UnknownAlgorithm(id) => write!(f, "list: this build's catalogue has no algorithm {:#06x}", id.0),
            Unreadable::RepeatedAlgorithm(id) => write!(f, "list: the algorithm {:#06x} is named twice", id.0),
            Unreadable::UnknownCipher(id) => write!(f, "policy: this build has no payload cipher {id:#06x}"),
            Unreadable::Shape(why) => write!(f, "rule: {why}"),
        }
    }
}

impl std::error::Error for Unreadable {}

pub(crate) fn shape(why: impl Into<String>) -> Unreadable {
    Unreadable::Shape(why.into())
}

/// Reads a list as it is written: every algorithm one of the catalogue's, none twice, in rising order of id (the
/// one order the leaf's parser takes). Nothing is allocated here, and the walk ends at the first fault, so a list
/// that passes is no longer than the catalogue.
pub(crate) fn check_list(list: &[AlgorithmId], catalogue: &[AlgorithmFacts]) -> Result<(), Unreadable> {
    check_ids(list.iter().copied(), catalogue)
}

/// THE ONE CHECK of a list of algorithm ids, typed ([`check_list`]) or as a policy stores them: on the borrowed
/// ids, with one priority of faults at each place (an id of no row of the catalogue, an algorithm named twice,
/// then the rising order). Nothing is allocated, and the walk ends at the first fault.
pub(crate) fn check_ids(ids: impl Iterator<Item = AlgorithmId> + Clone, catalogue: &[AlgorithmFacts]) -> Result<(), Unreadable> {
    let mut before: Option<AlgorithmId> = None;
    for (at, id) in ids.clone().enumerate() {
        if !catalogue.iter().any(|facts| facts.id == id) {
            return Err(Unreadable::UnknownAlgorithm(id));
        }
        if ids.clone().take(at).any(|earlier| earlier == id) {
            return Err(Unreadable::RepeatedAlgorithm(id));
        }
        if let Some(before) = before.filter(|before| *before > id) {
            return Err(shape(format!("a list names its algorithms in rising order of id; {:#06x} stands after {:#06x}", id.0, before.0)));
        }
        before = Some(id);
    }
    Ok(())
}

/// The parts of `list` that count: each one's facts, without the algorithms counted as nothing. A list that
/// names an algorithm the catalogue does not have, one algorithm twice, or its algorithms in another order than
/// rising is unreadable, and is found so before anything is allocated for it.
fn counted<'c>(list: &[AlgorithmId], counted_as_nothing: &[AlgorithmId], catalogue: &'c [AlgorithmFacts]) -> Result<Vec<&'c AlgorithmFacts>, Unreadable> {
    check_list(list, catalogue)?;
    Ok(catalogue.iter().filter(|facts| list.contains(&facts.id) && !counted_as_nothing.contains(&facts.id)).collect())
}

/// The level at which a line asks its parts to differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Families,
    Groups,
}

impl Level {
    /// The grammar's word for the level, as stored and as shown.
    pub const fn name(self) -> &'static str {
        match self {
            Level::Families => "families",
            Level::Groups => "groups",
        }
    }
}

/// The one family or the one group a line narrows its parts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Family(Family),
    Group(Group),
}

impl Of {
    /// The stored name of the family or the group.
    pub const fn name(self) -> &'static str {
        match self {
            Of::Family(family) => family.name(),
            Of::Group(group) => group.name(),
        }
    }

    fn takes(self, part: &AlgorithmFacts) -> bool {
        match self {
            Of::Family(family) => part.family == family,
            Of::Group(group) => part.group() == group,
        }
    }
}

/// "from M different families (or groups)".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Differ {
    pub count: u8,
    pub level: Level,
}

/// One line of a rule: `"at least" N kind [ "of" name ] [ "from" M "different" level ]`, N from 1 to 4, M from 2
/// to N. It cannot name an algorithm, forbid a part, or state a strength, a date or a recipient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: PartKind,
    pub count: u8,
    pub of: Option<Of>,
    pub differ: Option<Differ>,
}

impl Line {
    /// "at least `count` `kind`".
    pub const fn at_least(count: u8, kind: PartKind) -> Line {
        Line { kind, count, of: None, differ: None }
    }

    /// The same line, narrowed to one family or one group.
    pub const fn of(self, of: Of) -> Line {
        Line { of: Some(of), ..self }
    }

    /// The same line, asking for `count` different families or groups.
    pub const fn from_different(self, count: u8, level: Level) -> Line {
        Line { differ: Some(Differ { count, level }), ..self }
    }

    /// What the grammar cannot say is refused; so is a family or a group that no algorithm of the catalogue has.
    fn check(&self, catalogue: &[AlgorithmFacts]) -> Result<(), Unreadable> {
        if !(1..=4).contains(&self.count) {
            return Err(shape(format!("a line asks for 1 to 4 parts, not {}", self.count)));
        }
        if let Some(differ) = self.differ
            && !(2..=self.count).contains(&differ.count)
        {
            return Err(shape(format!("a line asking for {} parts asks for 2 to {} different, not {}", self.count, self.count, differ.count)));
        }
        match self.of {
            Some(of) if !catalogue.iter().any(|part| of.takes(part)) => Err(Unreadable::UnknownName(Name::new(of.name()))),
            _ => Ok(()),
        }
    }

    /// The design's steps 2 and 3 of the check: keep the parts of the line's kind and name; the line holds if
    /// enough are left and they differ as asked.
    fn holds(&self, parts: &[&AlgorithmFacts]) -> bool {
        let kept = parts.iter().filter(|part| part.kind == self.kind && self.of.is_none_or(|of| of.takes(part)));
        kept.clone().count() >= usize::from(self.count)
            && self.differ.is_none_or(|differ| {
                let different = match differ.level {
                    Level::Families => kept.map(|part| part.family).collect::<BTreeSet<Family>>().len(),
                    Level::Groups => kept.map(|part| part.group()).collect::<BTreeSet<Group>>().len(),
                };
                different >= usize::from(differ.count)
            })
    }

    /// True only when every list that makes `self` hold makes `other` hold: the same kind, a count at least as
    /// high, the same name or a narrower one (no name is the widest), a demand for difference at least as
    /// strong. Different groups are different families, because a family is in one group; different families
    /// are NOT different groups.
    fn covers(&self, other: &Line) -> bool {
        self.kind == other.kind
            && self.count >= other.count
            && match (self.of, other.of) {
                (_, None) => true,
                (Some(Of::Family(family)), Some(Of::Group(group))) => family.group() == group,
                (mine, theirs) => mine == theirs,
            }
            && match (self.differ, other.differ) {
                (_, None) => true,
                (None, Some(_)) => false,
                (Some(mine), Some(theirs)) => mine.count >= theirs.count && (mine.level == Level::Groups || theirs.level == Level::Families),
            }
    }

    fn to_value(self) -> Value {
        let name = |name: &'static str| Value::Name(Name::new(name));
        let mut map = BTreeMap::from([(KIND.to_string(), name(self.kind.name())), (AT_LEAST.to_string(), Value::Int(self.count.into()))]);
        if let Some(of) = self.of {
            let entry = if matches!(of, Of::Family(_)) { OF_FAMILY } else { OF_GROUP };
            map.insert(entry.to_string(), name(of.name()));
        }
        if let Some(differ) = self.differ {
            map.insert(FROM.to_string(), Value::Int(differ.count.into()));
            map.insert(DIFFERENT.to_string(), name(differ.level.name()));
        }
        Value::Map(map)
    }

    /// Reads one line. A name is found among the families and groups of the catalogue's algorithms, nowhere else.
    fn read(value: &Value, catalogue: &[AlgorithmFacts]) -> Result<Line, Unreadable> {
        let map = entries(value, &[KIND, AT_LEAST, OF_FAMILY, OF_GROUP, FROM, DIFFERENT], "a line")?;
        let name = |entry: &str| map.get(entry).map(|v| v.as_name().ok_or_else(|| shape(format!("a line's {entry} is a name")))).transpose();
        let count = |entry: &str| {
            map.get(entry).map(|v| v.as_int().and_then(|n| u8::try_from(n).ok()).ok_or_else(|| shape(format!("a line's {entry} is a small whole number")))).transpose()
        };
        let kind = name(KIND)?.and_then(|stored| KINDS.into_iter().find(|kind| kind.name() == stored.as_str())).ok_or_else(|| shape("a line states one of the three kinds"))?;
        let at_least = count(AT_LEAST)?.ok_or_else(|| shape("a line states its count"))?;
        let known = |stored: &Name, of: &dyn Fn(&AlgorithmFacts) -> Of| {
            catalogue.iter().map(of).find(|of| of.name() == stored.as_str()).ok_or_else(|| Unreadable::UnknownName(stored.clone()))
        };
        let of = match (name(OF_FAMILY)?, name(OF_GROUP)?) {
            (None, None) => None,
            (Some(family), None) => Some(known(family, &|part| Of::Family(part.family))?),
            (None, Some(group)) => Some(known(group, &|part| Of::Group(part.group()))?),
            (Some(_), Some(_)) => return Err(shape("a line names one family or one group, not both")),
        };
        let differ = match (count(FROM)?, name(DIFFERENT)?) {
            (None, None) => None,
            (Some(count), Some(stored)) => {
                let level = [Level::Families, Level::Groups].into_iter().find(|level| level.name() == stored.as_str());
                Some(Differ { count, level: level.ok_or_else(|| shape("a line's parts differ by families or by groups"))? })
            }
            _ => return Err(shape("a line states how many differ and at which level, or neither")),
        };
        Ok(Line { kind, count: at_least, of, differ })
    }
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "at least {} {}", self.count, self.kind.name())?;
        if let Some(of) = self.of {
            write!(f, " of {}", of.name())?;
        }
        match self.differ {
            Some(differ) => write!(f, " from {} different {}", differ.count, differ.level.name()),
            None => Ok(()),
        }
    }
}

/// The map of `value`, when it holds no entry but the `known` ones.
pub(crate) fn entries<'v>(value: &'v Value, known: &[&str], what: &str) -> Result<&'v BTreeMap<String, Value>, Unreadable> {
    let map = value.as_map().ok_or_else(|| shape(format!("{what} is a map")))?;
    match map.keys().find(|entry| !known.contains(&entry.as_str())) {
        Some(unknown) => Err(shape(format!("{what} has no entry {unknown:?}"))),
        None => Ok(map),
    }
}

/// How one rule stands to another. The comparison is safe and not complete: it may answer
/// [`Strictness::CannotCompare`] where a longer argument could decide, and it never calls a looser rule stricter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strictness {
    /// Every list that meets this rule meets the other one (the two may be the same rule).
    AtLeastAsStrict,
    /// Not shown to be at least as strict, while the other rule is at least as strict as this one.
    Looser,
    /// Neither was shown.
    CannotCompare,
}

impl Strictness {
    /// The answer from the two directions: whether this side was shown at least as strict as the other, and
    /// the other as this one. Two whole policies are ordered by it too, each direction holding in every class.
    pub const fn of(at_least_as_strict: bool, other_at_least_as_strict: bool) -> Strictness {
        match (at_least_as_strict, other_at_least_as_strict) {
            (true, _) => Strictness::AtLeastAsStrict,
            (false, true) => Strictness::Looser,
            (false, false) => Strictness::CannotCompare,
        }
    }
}

/// A rule: 1 to 4 lines joined by "and"; every line must hold. Its lines are kept in the order of their stored
/// values with no line twice, so one rule is one value and one run of stored bytes in every build. Two rules
/// have no order but [`Rule::compare`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    lines: Vec<Line>,
}

impl Rule {
    /// A rule of these lines, in any order. Refuses what the grammar cannot say (no line or more than four, a
    /// count outside 1 to 4, "different" outside 2 to the count) and a family or a group that no algorithm of
    /// the catalogue has.
    pub fn new(mut lines: Vec<Line>, catalogue: &[AlgorithmFacts]) -> Result<Rule, Unreadable> {
        // Counted as handed in: a line said twice is one line of the rule, and five lines are five.
        if !(1..=4).contains(&lines.len()) {
            return Err(shape(format!("a rule has 1 to 4 lines, not {}", lines.len())));
        }
        lines.sort_by_cached_key(|line| line.to_value());
        lines.dedup();
        lines.iter().try_for_each(|line| line.check(catalogue))?;
        Ok(Rule { lines })
    }

    /// The default rule the build declares, for every class: at least 1 classical and at least 1 post-quantum.
    pub fn default_of_the_build() -> Rule {
        Rule { lines: vec![Line::at_least(1, PartKind::Classical), Line::at_least(1, PartKind::PostQuantum)] }
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// The stored form of the rule, as an entry of the policy's value: a map of the grammar's version and the
    /// lines, each a map of `kind`, `at_least` and, where the line has them, `of_family` or `of_group`, and
    /// `from` with `different`.
    pub fn to_value(&self) -> Value {
        Value::Map(BTreeMap::from([
            (GRAMMAR.to_string(), Value::Int(GRAMMAR_V1)),
            (LINES.to_string(), Value::List(self.lines.iter().map(|line| line.to_value()).collect())),
        ]))
    }

    /// Reads a rule back from its value. The grammar's version is read first: under a version this build does
    /// not know, nothing else is looked at. Then only the one way [`Rule::to_value`] writes a rule is taken: no
    /// other entry, the lines in their one order, every name one of the catalogue's.
    pub fn read(value: &Value, catalogue: &[AlgorithmFacts]) -> Result<Rule, Unreadable> {
        let stored = Rule::check(value, catalogue)?;
        Rule::new(stored.iter().map(|line| Line::read(line, catalogue)).collect::<Result<Vec<Line>, Unreadable>>()?, catalogue)
    }

    /// The verdict of [`Rule::read`] on the borrowed value, with no rule built: each line is read and judged
    /// alone and dropped, so no vector of lines exists while the value around the rule may still be refused.
    /// Gives the stored lines it judged.
    pub(crate) fn check<'v>(value: &'v Value, catalogue: &[AlgorithmFacts]) -> Result<&'v [Value], Unreadable> {
        let map = value.as_map().ok_or_else(|| shape("a rule is a map"))?;
        match map.get(GRAMMAR).map(Value::as_int) {
            Some(Some(GRAMMAR_V1)) => {}
            Some(Some(other)) => return Err(Unreadable::GrammarVersion(other)),
            _ => return Err(shape("a rule states its grammar version as a whole number")),
        }
        let map = entries(value, &[GRAMMAR, LINES], "a rule")?;
        let stored = map.get(LINES).and_then(Value::as_list).ok_or_else(|| shape("a rule holds a list of lines"))?;
        if !(1..=4).contains(&stored.len()) {
            return Err(shape(format!("a rule has 1 to 4 lines, not {}", stored.len())));
        }
        if !stored.windows(2).all(|pair| pair[0] < pair[1]) {
            return Err(shape("the lines of a stored rule stand in their one order, none twice"));
        }
        stored.iter().try_for_each(|line| Line::read(line, catalogue)?.check(catalogue))?;
        Ok(stored)
    }

    /// Does this list meet the rule, given what is counted as nothing? Strike from the list every part whose
    /// algorithm is counted as nothing; every line must then hold. It needs no secret and opens nothing, and its
    /// inputs are the same on every machine. An algorithm counted as nothing that the list does not name
    /// changes nothing.
    pub fn meets(&self, list: &[AlgorithmId], counted_as_nothing: &[AlgorithmId], catalogue: &[AlgorithmFacts]) -> Result<bool, Unreadable> {
        let parts = counted(list, counted_as_nothing, catalogue)?;
        Ok(self.lines.iter().all(|line| line.holds(&parts)))
    }

    /// True only when every list that meets `self` meets `other`: every line of `other` is covered by a line of
    /// `self`. The order of two whole policies is built from this, class by class ([`Strictness::of`]).
    pub fn at_least_as_strict_as(&self, other: &Rule) -> bool {
        other.lines.iter().all(|theirs| self.lines.iter().any(|mine| mine.covers(theirs)))
    }

    /// How `self` stands to `other`: for a change, `new.compare(&old)`.
    pub fn compare(&self, other: &Rule) -> Strictness {
        Strictness::of(self.at_least_as_strict_as(other), other.at_least_as_strict_as(self))
    }
}

/// The rule in the grammar's own words.
impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (at, line) in self.lines.iter().enumerate() {
            write!(f, "{}{line}", if at == 0 { "" } else { " and " })?;
        }
        Ok(())
    }
}

/// What a list stands on: the families that would ALL have to fall before a capsule of this list opens to
/// someone else. Worked out from the list, never written by hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandsOn {
    /// The families of the list's counted parts, each with the kind of the parts that rest on it.
    pub all: Vec<(PartKind, Family)>,
    /// The same without the classical parts: what is left against a quantum computer.
    pub against_a_quantum_computer: Vec<(PartKind, Family)>,
}

/// What `list` stands on, without the algorithms counted as nothing.
pub fn stands_on(list: &[AlgorithmId], counted_as_nothing: &[AlgorithmId], catalogue: &[AlgorithmFacts]) -> Result<StandsOn, Unreadable> {
    let all: BTreeSet<(PartKind, Family)> = counted(list, counted_as_nothing, catalogue)?.into_iter().map(|part| (part.kind, part.family)).collect();
    Ok(StandsOn { against_a_quantum_computer: all.iter().filter(|(kind, _)| *kind != PartKind::Classical).copied().collect(), all: all.into_iter().collect() })
}

fn listed(names: &[&str]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
    }
}

/// "unless a, b and c all fall and s is taken.", or "nothing." where no family is left.
fn write_footing(f: &mut fmt::Formatter<'_>, footing: &[(PartKind, Family)]) -> fmt::Result {
    let names = |shared: bool| footing.iter().filter(|(kind, _)| (*kind == PartKind::SharedSecret) == shared).map(|(_, family)| family.name()).collect::<Vec<&str>>();
    let (fall, taken) = (names(false), names(true));
    let fall_words = match fall.len() {
        0 => None,
        1 => Some(format!("{} falls", listed(&fall))),
        2 => Some(format!("{} both fall", listed(&fall))),
        _ => Some(format!("{} all fall", listed(&fall))),
    };
    let taken_words = (!taken.is_empty()).then(|| format!("{} {} taken", listed(&taken), if taken.len() == 1 { "is" } else { "are" }));
    match (fall_words, taken_words) {
        (None, None) => write!(f, "nothing."),
        (Some(only), None) | (None, Some(only)) => write!(f, "unless {only}."),
        (Some(fall), Some(taken)) => write!(f, "unless {fall} and {taken}."),
    }
}

/// The "stands on" line, in the catalogue's own names of the families and groups: what would all have to fall,
/// the same against a quantum computer, then one sentence for each group that holds several of those families.
impl fmt::Display for StandsOn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.all.is_empty() {
            write!(f, "Nothing keeps it closed.")?;
        } else {
            write!(f, "Stays closed ")?;
            write_footing(f, &self.all)?;
        }
        write!(f, " Against a quantum computer: ")?;
        write_footing(f, &self.against_a_quantum_computer)?;
        let public_key = self.against_a_quantum_computer.iter().filter(|(kind, _)| *kind != PartKind::SharedSecret);
        for group in public_key.clone().map(|(_, family)| family.group()).collect::<BTreeSet<Group>>() {
            let together: Vec<&str> = public_key.clone().filter(|(_, family)| family.group() == group).map(|(_, family)| family.name()).collect();
            if together.len() > 1 {
                let (all, group) = (if together.len() == 2 { "both" } else { "all" }, group.name());
                write!(f, " {} are {all} {group}: one advance on all {group} would take them together.", listed(&together))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
