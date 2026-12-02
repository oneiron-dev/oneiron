// PORTED FROM crates/oneiron/src/dreamer_consolidation/call_labels.rs @ fc850abbb26
//! Call-local labels (FIX 7506): what one model call shows in place of every id. The pack owns every key. A
//! call's prompt names each listed entity, claim, turn, note, conversation or other source by a short label
//! (`P1`, `C1`, `T1`, `N1`, `V1`, `S1`), numbered from 1 per prefix in the order the call renders them, and its
//! reply's labels are read back through the SAME map, built from the call's inputs before they rendered. A label
//! is never a durable id, never allocated beyond its call, and never confers a read: it names only what its call
//! showed.
//!
//! A reply declares a new person as `new:P1`, a namespace of its own, apart from the listed `P1`.
//!
//! An extraction call lists the relationships a candidate may hold within as `R1`, `R2` (FIX 7575, from
//! `call_labels/relationships.rs`); a candidate's `rel` names one by that label and reads back to its key.
//!
//! A decision read (FIX 7506 P2) names its questions `Q1`, `Q2`, and shows a choice's options as its call
//! registered them; the read answers the canonical option at the same index.
//!
//! The map is generic over the key it labels (`Id`): the spine names the row key it shows.

use std::collections::BTreeMap;
use std::fmt;

/// How a reply names a person it declares.
const NEW_PERSON: &str = "new:";

/// What a label names, by its one-letter prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LabelKind {
    /// `P`: a listed entity, a person, an organisation or a place.
    Entity,
    /// `C`: a listed claim.
    Claim,
    /// `T`: a turn.
    Turn,
    /// `N`: a note.
    Note,
    /// `V`: the conversation.
    Conversation,
    /// `S`: another source, such as the message a sieve span indexes.
    Source,
    /// `R`: a relationship a listed claim or the branch holds within.
    Relationship,
    /// `Q`: a decision read's question. Only that read names one back ([`CallLabelMap::question_for_label`]);
    /// a reply's own label never parses as a question.
    Question,
}

impl LabelKind {
    /// The kind's one prefix letter.
    #[must_use]
    pub const fn prefix(self) -> char {
        match self {
            Self::Entity => 'P',
            Self::Claim => 'C',
            Self::Turn => 'T',
            Self::Note => 'N',
            Self::Conversation => 'V',
            Self::Source => 'S',
            Self::Relationship => 'R',
            Self::Question => 'Q',
        }
    }

    /// The kind a reply's prefix letter names; `Q` is none.
    const fn of(prefix: u8) -> Option<Self> {
        match prefix {
            b'P' => Some(Self::Entity),
            b'C' => Some(Self::Claim),
            b'T' => Some(Self::Turn),
            b'N' => Some(Self::Note),
            b'V' => Some(Self::Conversation),
            b'S' => Some(Self::Source),
            b'R' => Some(Self::Relationship),
            _ => None,
        }
    }
}

/// One label as a call writes it: a prefix letter, then its number from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CallLabel {
    kind: LabelKind,
    number: usize,
}

impl CallLabel {
    /// `text` as a label: one prefix letter, then a number from 1 in plain decimal (no sign, no leading zero).
    /// Whitespace around it is ignored; anything else is no label.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::parse_exact(text.trim())
    }

    fn parse_exact(text: &str) -> Option<Self> {
        let (&prefix, digits) = text.as_bytes().split_first()?;
        Self::numbered(LabelKind::of(prefix)?, digits)
    }

    /// `text`, exactly, as a label of `kind`.
    #[must_use]
    pub fn parse_kind(text: &str, kind: LabelKind) -> Option<Self> {
        let (&prefix, digits) = text.as_bytes().split_first()?;
        if char::from(prefix) != kind.prefix() {
            return None;
        }
        Self::numbered(kind, digits)
    }

    /// A number past `usize` is no label: `parse` refuses it.
    fn numbered(kind: LabelKind, digits: &[u8]) -> Option<Self> {
        if digits.first().is_none_or(|digit| *digit == b'0')
            || !digits.iter().all(u8::is_ascii_digit)
        {
            return None;
        }
        let number = std::str::from_utf8(digits).ok()?.parse().ok()?;
        Some(Self { kind, number })
    }

    /// What the label names.
    #[must_use]
    pub const fn kind(self) -> LabelKind {
        self.kind
    }

    /// Its number, from 1.
    #[must_use]
    pub const fn number(self) -> usize {
        self.number
    }
}

impl fmt::Display for CallLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.kind.prefix(), self.number)
    }
}

/// A claim's subject as a reply names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubjectLabel {
    /// A label its call listed.
    Listed(CallLabel),
    /// `new:P<n>`: the person the reply itself declares as its `n`th.
    NewPerson(usize),
}

impl SubjectLabel {
    /// `text` as a subject, or `None` when it is neither a label nor a person declaration's.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match new_person(text) {
            Some(number) => Some(Self::NewPerson(number)),
            None => CallLabel::parse(text).map(Self::Listed),
        }
    }
}

/// `text` as a person declaration's id, `new:P<n>`: its `n`.
#[must_use]
pub fn new_person(text: &str) -> Option<usize> {
    let label = CallLabel::parse_exact(text.trim().strip_prefix(NEW_PERSON)?)?;
    (label.kind == LabelKind::Entity).then_some(label.number)
}

/// One call's labels, both ways. Built per call from its inputs and never shared with another call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallLabelMap<Id: Ord + Clone> {
    /// Each kind's keys in the order their labels were assigned: the key at index `i` is labelled `i + 1`.
    ids: BTreeMap<LabelKind, Vec<Id>>,
    /// Each labelled key's number, by kind.
    numbers: BTreeMap<(LabelKind, Id), usize>,
    /// Each choice question's options as its call shows them, by index.
    choices: BTreeMap<Id, Vec<String>>,
}

impl<Id: Ord + Clone> Default for CallLabelMap<Id> {
    fn default() -> Self {
        Self {
            ids: BTreeMap::new(),
            numbers: BTreeMap::new(),
            choices: BTreeMap::new(),
        }
    }
}

impl<Id: Ord + Clone> CallLabelMap<Id> {
    /// `id`'s label of `kind`, assigned now when it has none: the next number of that kind, so labels follow
    /// the order the call renders.
    pub fn assign(&mut self, kind: LabelKind, id: Id) -> CallLabel {
        if let Some(number) = self.numbers.get(&(kind, id.clone())) {
            return CallLabel {
                kind,
                number: *number,
            };
        }
        let ids = self.ids.entry(kind).or_default();
        ids.push(id.clone());
        let number = ids.len();
        self.numbers.insert((kind, id), number);
        CallLabel { kind, number }
    }

    /// `id`'s label of `kind`, when the call labelled it so.
    #[must_use]
    pub fn label(&self, kind: LabelKind, id: &Id) -> Option<CallLabel> {
        self.numbers
            .get(&(kind, id.clone()))
            .map(|number| CallLabel {
                kind,
                number: *number,
            })
    }

    /// Each key this call labelled as `kind`, with its label, in label order.
    pub fn labelled(&self, kind: LabelKind) -> impl Iterator<Item = (CallLabel, &Id)> {
        self.ids
            .get(&kind)
            .into_iter()
            .flatten()
            .enumerate()
            .map(move |(index, id)| {
                (
                    CallLabel {
                        kind,
                        number: index + 1,
                    },
                    id,
                )
            })
    }

    /// This call's label table: each kind's prefix letter with its keys in label order, the key at index `i`
    /// being labelled `i + 1`. Shown choice options are not part of it: only a decision read shows them.
    #[must_use]
    pub fn table(&self) -> BTreeMap<String, Vec<Id>> {
        self.ids
            .iter()
            .map(|(kind, ids)| (kind.prefix().to_string(), ids.clone()))
            .collect()
    }

    /// The map of a recorded label table ([`Self::table`]), so a saved reply reads back through the labels its
    /// own call showed. `None` for a table no call assigns: a prefix that names no label kind (a question's `Q`
    /// too), or one row listed twice under one kind.
    #[must_use]
    pub fn from_table(table: &BTreeMap<String, Vec<Id>>) -> Option<Self> {
        let mut map = Self::default();
        for (prefix, ids) in table {
            let [prefix] = prefix.as_bytes() else {
                return None;
            };
            let kind = LabelKind::of(*prefix)?;
            for (index, id) in ids.iter().enumerate() {
                if map.assign(kind, id.clone()).number != index + 1 {
                    return None;
                }
            }
        }
        Some(map)
    }

    /// Every row this call labelled, its questions aside: each key its rendered input names (FIX 6998).
    pub fn rows(&self) -> impl Iterator<Item = &Id> {
        self.ids
            .iter()
            .filter(|(kind, _)| **kind != LabelKind::Question)
            .flat_map(|(_, ids)| ids.iter())
    }

    /// The key `label` names in this call, when it names one.
    #[must_use]
    pub fn resolve(&self, label: CallLabel) -> Option<&Id> {
        self.ids.get(&label.kind)?.get(label.number.checked_sub(1)?)
    }

    /// The key `text` names as a label of `kind` in this call. A candidate's `rel` reads through this with
    /// [`LabelKind::Relationship`] (FIX 7575); any other value is no relationship label and is read as before.
    #[must_use]
    pub fn resolve_as(&self, kind: LabelKind, text: &str) -> Option<&Id> {
        CallLabel::parse(text)
            .filter(|label| label.kind == kind)
            .and_then(|label| self.resolve(label))
    }

    /// The source a reply's `label` names: a turn, note or other source label of this call. The caller then
    /// looks up what the call showed of it, and binds the quote there (`quote_binding::bind_quote`).
    #[must_use]
    pub fn named_source(&self, label: &str) -> Option<&Id> {
        let label = CallLabel::parse(label)?;
        if !matches!(
            label.kind,
            LabelKind::Turn | LabelKind::Note | LabelKind::Source
        ) {
            return None;
        }
        self.resolve(label)
    }

    /// Registers how the call shows `question`'s choice options: `shown[i]` in place of its option at index `i`.
    pub fn show_choices(&mut self, question: Id, shown: Vec<String>) {
        self.choices.insert(question, shown);
    }

    /// A decision read's question by its `Q` label.
    #[must_use]
    pub fn question_label(&self, question: &Id) -> Option<String> {
        self.label(LabelKind::Question, question)
            .map(|label| label.to_string())
    }

    /// Exact: a reply key reads back only as the label the request wrote.
    #[must_use]
    pub fn question_for_label(&self, label: &str) -> Option<&Id> {
        CallLabel::parse_kind(label, LabelKind::Question).and_then(|label| self.resolve(label))
    }

    /// The option a decision read's call showed at `index` for `question`.
    #[must_use]
    pub fn choice_option(&self, question: &Id, index: usize) -> Option<&str> {
        self.choices.get(question)?.get(index).map(String::as_str)
    }

    /// One `relationship <label>` line for each of `rels`, once each, in order, labelled as they render
    /// (FIX 7575, from `call_labels/relationships.rs`).
    pub fn relationship_lines(&mut self, rels: impl IntoIterator<Item = Id>) -> String {
        let mut seen = std::collections::BTreeSet::new();
        let mut out = String::new();
        for rel in rels {
            if seen.insert(rel.clone()) {
                let label = self.assign(LabelKind::Relationship, rel);
                out.push_str("relationship ");
                out.push_str(&label.to_string());
                out.push('\n');
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_is_a_prefix_and_a_plain_number_from_one() {
        let label = CallLabel::parse("  T12 ").expect("a label");
        assert_eq!(
            (label.kind(), label.number(), label.to_string()),
            (LabelKind::Turn, 12, "T12".to_owned())
        );
        for refused in [
            "T0",
            "T01",
            "T",
            "T+1",
            "T-1",
            "t1",
            "X1",
            "Q1",
            "T1x",
            "",
            "T99999999999999999999999",
        ] {
            assert_eq!(CallLabel::parse(refused), None, "{refused}");
        }
        assert_eq!(
            CallLabel::parse_kind("Q3", LabelKind::Question).map(CallLabel::number),
            Some(3)
        );
        assert_eq!(
            CallLabel::parse_kind(" Q3", LabelKind::Question),
            None,
            "exact: no whitespace"
        );
    }

    #[test]
    fn a_declared_person_is_its_own_namespace_apart_from_a_listed_p() {
        assert_eq!(
            SubjectLabel::parse("new:P2"),
            Some(SubjectLabel::NewPerson(2))
        );
        assert_eq!(
            SubjectLabel::parse(" P2"),
            CallLabel::parse("P2").map(SubjectLabel::Listed)
        );
        assert_eq!(new_person("new:C2"), None);
        assert_eq!(new_person("new:P0"), None);
        assert_eq!(SubjectLabel::parse("new:"), None);
    }

    /// FIX 7506: labels follow render order per kind; a label names only what its call showed.
    #[test]
    fn labels_number_in_render_order_and_read_back_only_what_the_call_showed() {
        let mut map = CallLabelMap::default();
        assert_eq!(map.assign(LabelKind::Turn, "row-b").to_string(), "T1");
        assert_eq!(map.assign(LabelKind::Turn, "row-a").to_string(), "T2");
        assert_eq!(
            map.assign(LabelKind::Turn, "row-b").to_string(),
            "T1",
            "a second render keeps its label"
        );
        assert_eq!(
            map.assign(LabelKind::Entity, "row-b").to_string(),
            "P1",
            "kinds number apart"
        );
        assert_eq!(map.resolve(CallLabel::parse("T2").unwrap()), Some(&"row-a"));
        assert_eq!(map.resolve(CallLabel::parse("T3").unwrap()), None);
        assert_eq!(map.resolve_as(LabelKind::Entity, "T1"), None);
        assert_eq!(map.named_source("T1"), Some(&"row-b"));
        assert_eq!(
            map.named_source("P1"),
            None,
            "an entity is no source a quote binds to"
        );
        assert_eq!(
            map.labelled(LabelKind::Turn)
                .map(|(l, id)| (l.to_string(), *id))
                .collect::<Vec<_>>(),
            vec![("T1".to_owned(), "row-b"), ("T2".to_owned(), "row-a")]
        );
    }

    /// FIX 6998: the rows a call names are every labelled key, its questions aside.
    #[test]
    fn the_rows_of_a_call_leave_its_questions_out_and_its_table_reads_back() {
        let mut map = CallLabelMap::default();
        map.assign(LabelKind::Claim, "claim-1");
        map.assign(LabelKind::Question, "question-1");
        assert_eq!(map.rows().copied().collect::<Vec<_>>(), vec!["claim-1"]);
        assert_eq!(
            CallLabelMap::from_table(&map.table()),
            None,
            "a question's table is no reply's table"
        );
        let mut plain = CallLabelMap::default();
        plain.assign(LabelKind::Turn, "turn-1");
        plain.assign(LabelKind::Note, "note-1");
        assert_eq!(CallLabelMap::from_table(&plain.table()), Some(plain));
        let twice = BTreeMap::from([("T".to_owned(), vec!["turn-1", "turn-1"])]);
        assert_eq!(
            CallLabelMap::from_table(&twice),
            None,
            "one row listed twice under one kind"
        );
        let long = BTreeMap::from([("TT".to_owned(), vec!["turn-1"])]);
        assert_eq!(CallLabelMap::from_table(&long), None);
    }

    /// FIX 7506 P2 and FIX 7575: questions read back exactly; options as shown; relationships once each.
    #[test]
    fn a_decision_reads_its_question_exactly_and_relationships_are_listed_once() {
        let mut map = CallLabelMap::default();
        map.assign(LabelKind::Question, "question-1");
        map.show_choices("question-1", vec!["C1".to_owned(), "C2".to_owned()]);
        assert_eq!(map.question_label(&"question-1").as_deref(), Some("Q1"));
        assert_eq!(map.question_for_label("Q1"), Some(&"question-1"));
        assert_eq!(map.question_for_label("Q1 "), None);
        assert_eq!(map.choice_option(&"question-1", 1), Some("C2"));
        assert_eq!(map.choice_option(&"question-1", 2), None);
        let lines = map.relationship_lines(["rel-b", "rel-a", "rel-b"]);
        assert_eq!(lines, "relationship R1\nrelationship R2\n");
        assert_eq!(
            map.resolve_as(LabelKind::Relationship, "R2"),
            Some(&"rel-a")
        );
        assert_eq!(
            map.resolve_as(LabelKind::Relationship, "0123abcd"),
            None,
            "an unlisted rel is read as before"
        );
    }
}
