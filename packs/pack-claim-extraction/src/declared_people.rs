// PORTED FROM crates/oneiron/src/dreamer_consolidation/extracted_people.rs @ fc850abbb26
//! People a reply declares (FIX 7506; #8770 of `memory-consolidation`), from `extracted_people.rs` (lines 33 to
//! 142 and 236 to 301) and `extracted_people/bindings.rs` (lines 165 to 298). A reply declares a person it names
//! as `new:P<n>`, never with an id. Each declaration binds once per reply, before any candidate is read, to the
//! sources its call showed; every candidate naming that label reads that one binding. A declaration that cannot
//! bind (a name with no letter, a source label the call did not show) binds nothing, and a candidate naming it is
//! skipped as `PersonBindingUnavailable`. The old code derived the person's id here; now the person is a
//! candidate's subject and Memory mints it, so a binding hands on what the old derivation read: the normalized
//! name, the anchor (the smallest source) and the byte range of the name's first exact occurrence in it.

use std::collections::BTreeMap;

use crate::call_labels::{CallLabelMap, new_person};
use crate::screen_score::SpeakerRole;

/// The most people one reply's declarations are read for, and the most evidence labels one declaration's are:
/// a ceiling on what the outside writes, set far above a reply's size. A declaration past it binds nothing.
pub const DECLARED_PEOPLE_MAX: usize = 4096;

/// One person as the reply declares it: its `new:P<n>` id, its name as written and its evidence labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredPerson {
    pub id: String,
    pub name: String,
    pub evidence_labels: Vec<String>,
}

/// A declared person bound to the sources its call showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundPerson<Id> {
    /// The name as the reply wrote it, trimmed.
    pub name: String,
    /// The name normalized by [`normalize_name_span`].
    pub normalized: String,
    /// The sources its declaration names, in key order, each once; the first is the anchor.
    pub sources: Vec<Id>,
    /// The byte range of the name's first exact occurrence in the text the call showed of the anchor.
    pub anchor_range: Option<(usize, usize)>,
}

/// Every person one reply declares, by its `new:P<n>` number; `None` for a declaration that bound nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonBindings<Id> {
    declared: BTreeMap<usize, Option<BoundPerson<Id>>>,
}

impl<Id> PersonBindings<Id> {
    /// The person a candidate naming `new:P<number>` takes; `None` (`PersonBindingUnavailable`) when the reply
    /// declared no such person or its declaration bound nothing.
    #[must_use]
    pub fn subject(&self, number: usize) -> Option<&BoundPerson<Id>> {
        self.declared.get(&number)?.as_ref()
    }

    /// The people bound, in declaration-number order.
    pub fn bound(&self) -> impl Iterator<Item = &BoundPerson<Id>> {
        self.declared.values().flatten()
    }
}

/// Binds each of `persons` through its call's `labels` and the text the call showed of each source (`shown`; a
/// source shown with no text is `""`). A label declared twice binds by its first declaration; a later one is not
/// read.
#[must_use]
pub fn bind_people<Id: Ord + Clone>(
    persons: &[DeclaredPerson],
    labels: &CallLabelMap<Id>,
    shown: &BTreeMap<Id, String>,
) -> PersonBindings<Id> {
    let mut declared = BTreeMap::new();
    for person in persons.iter().take(DECLARED_PEOPLE_MAX) {
        let Some(number) = new_person(&person.id) else {
            continue;
        };
        declared
            .entry(number)
            .or_insert_with(|| bind_one(person, labels, shown));
    }
    PersonBindings { declared }
}

fn bind_one<Id: Ord + Clone>(
    person: &DeclaredPerson,
    labels: &CallLabelMap<Id>,
    shown: &BTreeMap<Id, String>,
) -> Option<BoundPerson<Id>> {
    let name = person.name.trim();
    let normalized = normalize_name_span(name);
    if name.is_empty() || !normalized.chars().any(char::is_alphabetic) {
        return None;
    }
    if person.evidence_labels.len() > DECLARED_PEOPLE_MAX {
        return None;
    }
    let mut named = Vec::with_capacity(person.evidence_labels.len());
    for label in &person.evidence_labels {
        let source = labels.named_source(label)?;
        let text = shown.get(source)?;
        named.push((source.clone(), text));
    }
    named.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    named.dedup_by(|a, b| a.0 == b.0);
    let (_, anchor_text) = named.first()?;
    let anchor_range = anchor_text
        .find(name)
        .map(|start| (start, start + name.len()));
    Some(BoundPerson {
        name: name.to_owned(),
        normalized,
        sources: named.into_iter().map(|(id, _)| id).collect(),
        anchor_range,
    })
}

/// One source of a bound person as the spine read it at writing time: whether it is a live turn the reading was
/// served, who spoke it, and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedTurn<'t> {
    pub served_live_turn: bool,
    pub role: SpeakerRole,
    pub text: Option<&'t str>,
}

/// #8770: a person is written only when EVERY source is a live turn the reading was served, spoken by a speaker
/// `speakers` admits (the Setting `extract.speakers`), and at least one of them names the person by its whole
/// name. A source missing from `served` (the spine could not read it) makes the person inadmissible.
#[must_use]
pub fn person_is_evidenced<Id: Ord>(
    person: &BoundPerson<Id>,
    served: &BTreeMap<Id, ServedTurn<'_>>,
    speakers: &[SpeakerRole],
) -> bool {
    if person.name.is_empty() || !person.normalized.chars().any(char::is_alphabetic) {
        return false;
    }
    let mut mentioned = false;
    for source in &person.sources {
        let Some(turn) = served.get(source) else {
            return false;
        };
        if !turn.served_live_turn || !speakers.contains(&turn.role) {
            return false;
        }
        mentioned |= turn
            .text
            .is_some_and(|text| has_name_span(text, &person.normalized));
    }
    mentioned
}

/// Normalize spelling and whitespace, but never strip punctuation or accents: separate words must not collapse
/// into evidence for a different name. NFKC, then case folding, then each whitespace run as one space.
#[must_use]
pub fn normalize_name_span(text: &str) -> String {
    let normalized = icu_normalizer::ComposingNormalizer::new_nfkc().normalize(text);
    icu_casemap::CaseMapper::new()
        .fold_string(&normalized)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether `text`, normalized, holds `normalized_name` between two name boundaries.
#[must_use]
pub fn has_name_span(text: &str, normalized_name: &str) -> bool {
    if normalized_name.is_empty() {
        return false;
    }
    let text = normalize_name_span(text);
    text.match_indices(normalized_name).any(|(start, span)| {
        text[..start]
            .chars()
            .next_back()
            .is_none_or(name_span_boundary)
            && text[start + span.len()..]
                .chars()
                .next()
                .is_none_or(name_span_boundary)
    })
}

/// Fail closed on unknown separators, combining marks, identifiers, and name continuations such as apostrophes or
/// hyphens (Ann is not Ann-Marie).
fn name_span_boundary(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '.' | ','
                | '!'
                | '?'
                | ';'
                | ':'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '"'
                | '\u{201c}'
                | '\u{201d}'
                | '\u{ab}'
                | '\u{bb}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call_labels::LabelKind;

    fn person(id: &str, name: &str, labels: &[&str]) -> DeclaredPerson {
        DeclaredPerson {
            id: id.to_owned(),
            name: name.to_owned(),
            evidence_labels: labels.iter().map(|l| (*l).to_owned()).collect(),
        }
    }

    fn call() -> (CallLabelMap<&'static str>, BTreeMap<&'static str, String>) {
        let mut labels = CallLabelMap::default();
        labels.assign(LabelKind::Turn, "turn-b");
        labels.assign(LabelKind::Turn, "turn-a");
        labels.assign(LabelKind::Entity, "entity-1");
        let shown = BTreeMap::from([
            ("turn-a", "Lunch with Ann Example on Friday.".to_owned()),
            ("turn-b", "She said Ann would come.".to_owned()),
        ]);
        (labels, shown)
    }

    /// FIX 7506: a declaration binds to the shown sources, sorted and once each, anchored on the smallest.
    #[test]
    fn a_declared_person_binds_to_the_sources_its_call_showed_anchored_on_the_smallest() {
        let (labels, shown) = call();
        let people = bind_people(
            &[person("new:P1", " Ann Example ", &["T1", "T2", "T2"])],
            &labels,
            &shown,
        );
        let bound = people.subject(1).expect("bound");
        assert_eq!(bound.sources, vec!["turn-a", "turn-b"]);
        assert_eq!(bound.name, "Ann Example");
        assert_eq!(bound.normalized, "ann example");
        assert_eq!(bound.anchor_range, Some((11, 22)));
        assert_eq!(people.bound().count(), 1);
    }

    /// FIX 7506: what cannot bind binds nothing; a label declared twice binds by its first declaration.
    #[test]
    fn a_declaration_that_cannot_bind_binds_nothing_and_the_first_of_two_wins() {
        let (labels, shown) = call();
        let people = bind_people(
            &[
                person("new:P1", "Ann", &["T1"]),
                person("new:P1", "Someone Else", &["T2"]),
                person("new:P2", "Ann", &["P1"]),
                person("new:P3", "1984", &["T1"]),
                person("new:P4", "Ann", &["T9"]),
                person("new:P5", "Ann", &[]),
                person("P6", "Ann", &["T1"]),
            ],
            &labels,
            &shown,
        );
        assert_eq!(people.subject(1).map(|p| p.name.as_str()), Some("Ann"));
        for unavailable in 2..=6 {
            assert!(people.subject(unavailable).is_none(), "new:P{unavailable}");
        }
    }

    /// #8770: every source a served live turn of an admitted speaker, and one of them naming the whole name.
    #[test]
    fn a_person_is_evidenced_only_by_served_turns_of_admitted_speakers_that_name_it() {
        let (labels, shown) = call();
        let people = bind_people(&[person("new:P1", "Ann", &["T1", "T2"])], &labels, &shown);
        let bound = people.subject(1).expect("bound");
        let speakers = [
            SpeakerRole::User,
            SpeakerRole::Assistant,
            SpeakerRole::Counterparty,
        ];
        let served = |role: SpeakerRole, live: bool| -> BTreeMap<&str, ServedTurn<'_>> {
            shown
                .iter()
                .map(|(id, text)| {
                    (
                        *id,
                        ServedTurn {
                            served_live_turn: live,
                            role,
                            text: Some(text.as_str()),
                        },
                    )
                })
                .collect()
        };
        assert!(person_is_evidenced(
            bound,
            &served(SpeakerRole::User, true),
            &speakers
        ));
        assert!(!person_is_evidenced(
            bound,
            &served(SpeakerRole::Tool, true),
            &speakers
        ));
        assert!(!person_is_evidenced(
            bound,
            &served(SpeakerRole::User, false),
            &speakers
        ));
        assert!(!person_is_evidenced(bound, &BTreeMap::new(), &speakers));
        assert!(!person_is_evidenced(
            bound,
            &served(SpeakerRole::Counterparty, true),
            &[SpeakerRole::User]
        ));
        let mut one_missing = served(SpeakerRole::User, true);
        one_missing.remove("turn-b");
        assert!(
            !person_is_evidenced(bound, &one_missing, &speakers),
            "every source, not one"
        );
        let silent: BTreeMap<&str, ServedTurn<'_>> = bound
            .sources
            .iter()
            .map(|id| {
                (
                    *id,
                    ServedTurn {
                        served_live_turn: true,
                        role: SpeakerRole::User,
                        text: Some("nobody"),
                    },
                )
            })
            .collect();
        assert!(!person_is_evidenced(bound, &silent, &speakers));
    }

    /// Ann is not Ann-Marie nor Ann's; width and case fold, accents and punctuation stay.
    #[test]
    fn a_name_span_needs_a_boundary_on_both_sides_and_keeps_accents() {
        assert_eq!(
            normalize_name_span("  \u{ff21}nn \t EXAMPLE "),
            "ann example"
        );
        assert!(has_name_span("Met ANN today.", "ann"));
        assert!(has_name_span("\u{201c}Ann\u{201d}", "ann"));
        assert!(!has_name_span("Met Ann-Marie today.", "ann"));
        assert!(!has_name_span("Ann's car", "ann"));
        assert!(!has_name_span("Joanna", "ann"));
        assert!(!has_name_span("Ren\u{e9}e", "renee"));
        assert!(!has_name_span("anything", ""));
    }
}
