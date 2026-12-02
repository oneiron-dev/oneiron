// PORTED FROM crates/oneiron/src/dreamer_consolidation/relation_extraction.rs @ fc850abbb26
//! Candidates from saved relation tags, with no model (lines 269 to 455 of the old file). A relation files a
//! candidate when the relation table maps its label and its head mention links exactly one entity the call lists
//! (its subject, by that label), or is a person the save only minted, named by its own words (declared as a new
//! person, as a model declares one). Its predicate is the table's, its value the tail span's words as written, and
//! its evidence the turn byte range of the two spans in the call's own cited text: each span's message offsets move
//! through that text's layout and must hold the same bytes there, never found by a search. Anything else files
//! nothing and is counted. With no model nothing is made up: a slice the table does not cover keeps the model.

use std::collections::BTreeMap;

use crate::call_labels::{CallLabel, CallLabelMap, LabelKind};
use crate::declared_people::DeclaredPerson;

/// One saved relation of a turn's tag set: its label and the indexes of its head and tail mentions.
// NAMES[tagging]: the saved observation's form is `tagging`'s; built against its brief until its names land.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedRelation {
    pub label: String,
    pub head: usize,
    pub tail: usize,
    pub confidence: f64,
}

/// One saved mention: the message it sits in, its byte range there, the entities its link names, and whether it
/// is a person the save only minted that its own words name (no pronoun, speaker or antecedent link). The spine
/// reads `minted_person_by_own_words` from the row; it is false for any other mention.
// NAMES[tagging]
#[derive(Debug, Clone, PartialEq)]
pub struct SavedMention<Id> {
    pub message: Id,
    pub start: usize,
    pub end: usize,
    pub linked: Vec<Id>,
    pub minted_person_by_own_words: bool,
}

/// One turn's tags as the call cited it: the turn's label, its relations and mentions, the text of each message
/// the mentions sit in, the turn's cited text, and each message's offset in it.
pub struct CitedTurnTags<'t, Id> {
    pub label: CallLabel,
    pub relations: &'t [SavedRelation],
    pub mentions: &'t [SavedMention<Id>],
    pub message_texts: &'t BTreeMap<Id, String>,
    pub cited_text: &'t str,
    pub message_offsets: &'t BTreeMap<Id, usize>,
}

/// A candidate filed from a relation: its subject's label (`P<n>` or `new:P<n>`), the table's predicate, the tail's
/// words, the relation's confidence, and its evidence ranges in the turn's cited text.
#[derive(Debug, Clone, PartialEq)]
pub struct RelationCandidate {
    pub subject: String,
    pub predicate: String,
    pub value: String,
    pub confidence: f64,
    pub evidence: Vec<(usize, usize)>,
}

/// What the relations filed, and what each relation that filed nothing was.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelationCounts {
    pub filed: usize,
    /// A label the table does not map.
    pub unmapped: usize,
    /// A head naming no one listed entity and no minted person.
    pub no_subject: usize,
    /// A span whose words do not sit verbatim in the cited turn text.
    pub unplaced: usize,
}

/// The candidates and declared people a covered slice's relations build, turn by turn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RelationReply {
    pub candidates: Vec<RelationCandidate>,
    /// Each new person, by its name, once: its declaration.
    pub persons: BTreeMap<String, DeclaredPerson>,
    pub counts: RelationCounts,
}

/// A span's place in its turn's cited text, and the words there.
struct Place {
    start: usize,
    end: usize,
    words: String,
}

impl RelationReply {
    /// One candidate for each relation of `turn` that files, under the relation `table` (label to predicate).
    pub fn add_turn<Id: Ord + Clone>(
        &mut self,
        labels: &CallLabelMap<Id>,
        table: &BTreeMap<String, String>,
        turn: &CitedTurnTags<'_, Id>,
    ) {
        for relation in turn.relations {
            let Some(predicate) = table.get(&relation.label) else {
                self.counts.unmapped += 1;
                continue;
            };
            let (Some(head), Some(tail)) = (
                turn.mentions.get(relation.head),
                turn.mentions.get(relation.tail),
            ) else {
                self.counts.unplaced += 1;
                continue;
            };
            let (Some(head_place), Some(tail_place)) = (place(turn, head), place(turn, tail))
            else {
                self.counts.unplaced += 1;
                continue;
            };
            let Some(subject) = self.subject(labels, turn.label, head, &head_place.words) else {
                self.counts.no_subject += 1;
                continue;
            };
            let evidence = if head.message == tail.message {
                vec![(
                    head_place.start.min(tail_place.start),
                    head_place.end.max(tail_place.end),
                )]
            } else {
                vec![
                    (head_place.start, head_place.end),
                    (tail_place.start, tail_place.end),
                ]
            };
            self.candidates.push(RelationCandidate {
                subject,
                predicate: predicate.clone(),
                value: tail_place.words,
                confidence: relation.confidence,
                evidence,
            });
            self.counts.filed += 1;
        }
    }

    /// The subject for a relation whose head is `head`: the label of the one entity its link names, when the call
    /// lists it; else, for a person the save only minted and its own words name, a person the reply declares under
    /// that name, sourced to the turn `label`.
    fn subject<Id: Ord + Clone>(
        &mut self,
        labels: &CallLabelMap<Id>,
        label: CallLabel,
        head: &SavedMention<Id>,
        words: &str,
    ) -> Option<String> {
        let [entity] = head.linked.as_slice() else {
            return None;
        };
        if let Some(listed) = labels.label(LabelKind::Entity, entity) {
            return Some(listed.to_string());
        }
        if !head.minted_person_by_own_words {
            return None;
        }
        let number = self.persons.len() + 1;
        let declared = self
            .persons
            .entry(words.to_owned())
            .or_insert_with(|| DeclaredPerson {
                id: format!("new:P{number}"),
                name: words.to_owned(),
                evidence_labels: vec![label.to_string()],
            });
        Some(declared.id.clone())
    }
}

/// Where `mention`'s words sit in the turn's cited text: its message's offset there plus the span's own, holding
/// the bytes the tagger read at those offsets. `None` when the cited text does not project the message, or holds
/// other bytes there, or the span is empty.
fn place<Id: Ord>(turn: &CitedTurnTags<'_, Id>, mention: &SavedMention<Id>) -> Option<Place> {
    let words = turn
        .message_texts
        .get(&mention.message)?
        .get(mention.start..mention.end)?;
    let offset = turn.message_offsets.get(&mention.message)?;
    let (start, end) = (
        offset.checked_add(mention.start)?,
        offset.checked_add(mention.end)?,
    );
    if words.is_empty() || turn.cited_text.get(start..end) != Some(words) {
        return None;
    }
    Some(Place {
        start,
        end,
        words: words.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mention(
        message: &'static str,
        start: usize,
        end: usize,
        linked: &[&'static str],
        minted: bool,
    ) -> SavedMention<&'static str> {
        SavedMention {
            message,
            start,
            end,
            linked: linked.to_vec(),
            minted_person_by_own_words: minted,
        }
    }

    fn relation(label: &str, head: usize, tail: usize) -> SavedRelation {
        SavedRelation {
            label: label.to_owned(),
            head,
            tail,
            confidence: 0.8,
        }
    }

    /// The table maps, the listed entity is the subject, the tail's words the value, the range bound by offsets.
    #[test]
    fn a_mapped_relation_files_a_candidate_bound_by_offsets_never_by_search() {
        let mut labels = CallLabelMap::default();
        let turn_label = labels.assign(LabelKind::Turn, "turn-1");
        labels.assign(LabelKind::Entity, "entity-kai");
        let message_texts = BTreeMap::from([("message-1", "Kai works at Examplesoft.".to_owned())]);
        let cited = "[user] Kai works at Examplesoft.";
        let offsets = BTreeMap::from([("message-1", 7)]);
        let mentions = [
            mention("message-1", 0, 3, &["entity-kai"], false),
            mention("message-1", 13, 24, &["entity-org"], false),
            mention("message-1", 0, 3, &["entity-kai", "entity-other"], false),
            mention("message-1", 0, 3, &["entity-unlisted"], true),
            mention("message-1", 0, 3, &["entity-unlisted"], false),
        ];
        let relations = [
            relation("works_at", 0, 1),
            relation("unknown", 0, 1),
            relation("works_at", 0, 9),
            relation("works_at", 2, 1),
            relation("works_at", 3, 1),
            relation("works_at", 3, 1),
            relation("works_at", 4, 1),
        ];
        let table = BTreeMap::from([("works_at".to_owned(), "person.works_at".to_owned())]);
        let turn = CitedTurnTags {
            label: turn_label,
            relations: &relations,
            mentions: &mentions,
            message_texts: &message_texts,
            cited_text: cited,
            message_offsets: &offsets,
        };
        let mut reply = RelationReply::default();
        reply.add_turn(&labels, &table, &turn);
        assert_eq!(
            reply.counts,
            RelationCounts {
                filed: 3,
                unmapped: 1,
                no_subject: 2,
                unplaced: 1
            }
        );
        let first = &reply.candidates[0];
        assert_eq!(
            (
                first.subject.as_str(),
                first.predicate.as_str(),
                first.value.as_str()
            ),
            ("P1", "person.works_at", "Examplesoft")
        );
        assert_eq!(first.evidence, vec![(7, 31)]);
        assert_eq!(&cited[7..31], "Kai works at Examplesoft");
        assert_eq!(reply.candidates[1].subject, "new:P1");
        assert_eq!(
            reply.candidates[2].subject, "new:P1",
            "one name declares one person"
        );
        assert_eq!(reply.persons["Kai"].evidence_labels, vec!["T1".to_owned()]);
    }

    /// A span whose bytes differ at its offset in the cited text is unplaced: no search finds it elsewhere.
    #[test]
    fn a_span_whose_bytes_moved_in_the_cited_text_files_nothing() {
        let mut labels = CallLabelMap::default();
        let turn_label = labels.assign(LabelKind::Turn, "turn-1");
        labels.assign(LabelKind::Entity, "entity-kai");
        let message_texts = BTreeMap::from([
            ("message-1", "Kai works at Examplesoft.".to_owned()),
            ("message-2", "Kai".to_owned()),
        ]);
        let offsets = BTreeMap::from([("message-1", 8)]);
        let mentions = [
            mention("message-1", 0, 3, &["entity-kai"], false),
            mention("message-1", 13, 24, &[], false),
            mention("message-2", 0, 3, &[], false),
        ];
        let relations = [relation("works_at", 0, 1), relation("works_at", 0, 2)];
        let table = BTreeMap::from([("works_at".to_owned(), "person.works_at".to_owned())]);
        let turn = CitedTurnTags {
            label: turn_label,
            relations: &relations,
            mentions: &mentions,
            message_texts: &message_texts,
            cited_text: "[user] Kai works at Examplesoft.",
            message_offsets: &offsets,
        };
        let mut reply = RelationReply::default();
        reply.add_turn(&labels, &table, &turn);
        assert_eq!(
            reply.counts,
            RelationCounts {
                filed: 0,
                unmapped: 0,
                no_subject: 0,
                unplaced: 2
            }
        );
        assert!(reply.candidates.is_empty());
    }
}
