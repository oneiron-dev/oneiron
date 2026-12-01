//! The promises of the rule (the encryption switch's piece 4), by brute force over every list of the catalogue's
//! rows and of two parts that are no row (a Goppa code, a shared secret): with them every kind, six families and
//! four groups are met, as in the table of the design's part 7.

use super::*;
use leaf_crypto::{CombinerKey, PartSizes, SuiteId};

const X25519: AlgorithmId = AlgorithmId::X25519;
const ML_KEM: AlgorithmId = AlgorithmId::ML_KEM_1024;
const FRODO: AlgorithmId = AlgorithmId::FRODO_KEM_1344_AES;
const HQC: AlgorithmId = AlgorithmId::HQC_5;
const GOPPA: AlgorithmId = AlgorithmId(0x03f0);
const PAIRING: AlgorithmId = AlgorithmId(0x03f1);

/// The build's rows, then the two parts that are no row.
fn parts() -> Vec<AlgorithmFacts> {
    let no_row = |id, name, kind, family| AlgorithmFacts { id, name, kind, family, sizes: PartSizes { public_key: 0, secret_key: 0, encapsulation: 0, shared_secret: 32 }, combiner_key: CombinerKey::Whole };
    let mut parts = catalogue_facts();
    parts.push(no_row(GOPPA, "test-goppa-code", PartKind::PostQuantum, Family::GoppaCode));
    parts.push(no_row(PAIRING, "test-shared-secret", PartKind::SharedSecret, Family::SharedSecret));
    parts
}

/// Every line the grammar can say over these parts: 3 kinds, counts 1 to 4, no name or one family or group, and
/// every "from M different".
fn every_line(parts: &[AlgorithmFacts]) -> Vec<Line> {
    let mut names: Vec<Of> = Vec::new();
    for of in parts.iter().flat_map(|part| [Of::Family(part.family), Of::Group(part.group())]) {
        if !names.contains(&of) {
            names.push(of);
        }
    }
    let mut lines = Vec::new();
    for kind in KINDS {
        for count in 1..=4 {
            for of in std::iter::once(None).chain(names.iter().copied().map(Some)) {
                let line = Line { kind, count, of, differ: None };
                lines.push(line);
                for different in 2..=count {
                    lines.extend([line.from_different(different, Level::Families), line.from_different(different, Level::Groups)]);
                }
            }
        }
    }
    lines
}

/// Rules of one and of two lines over a few lines that meet each other often: lattices, their two families,
/// codes, and the bare kinds.
fn small_rules(parts: &[AlgorithmFacts]) -> Vec<Rule> {
    let post_quantum = |count| Line::at_least(count, PartKind::PostQuantum);
    let mut lines = vec![Line::at_least(1, PartKind::Classical), Line::at_least(2, PartKind::Classical), Line::at_least(1, PartKind::SharedSecret)];
    for of in [None, Some(Of::Family(Family::ModuleLattice)), Some(Of::Family(Family::PlainLattice)), Some(Of::Group(Group::Lattices)), Some(Of::Group(Group::Codes))] {
        for line in [post_quantum(1), post_quantum(2), post_quantum(2).from_different(2, Level::Families), post_quantum(2).from_different(2, Level::Groups), post_quantum(3).from_different(2, Level::Groups)] {
            lines.push(Line { of, ..line });
        }
    }
    let mut rules = Vec::new();
    for (at, first) in lines.iter().enumerate() {
        rules.push(Rule::new(vec![*first], parts).unwrap());
        rules.extend(lines[at + 1..].iter().map(|second| Rule::new(vec![*first, *second], parts).unwrap()));
    }
    rules
}

/// The list that names the parts whose bit is set in `mask`.
fn list_of(mask: usize, parts: &[AlgorithmFacts]) -> Vec<AlgorithmId> {
    parts.iter().enumerate().filter(|(bit, _)| mask >> bit & 1 == 1).map(|(_, part)| part.id).collect()
}

/// Which lists meet the rule, nothing counted as nothing: bit `mask` is set when `list_of(mask)` meets it.
fn lists_that_meet(rule: &Rule, parts: &[AlgorithmFacts]) -> u64 {
    (0..1usize << parts.len()).filter(|mask| rule.meets(&list_of(*mask, parts), &[], parts).unwrap()).fold(0, |met, mask| met | 1 << mask)
}

fn rule(lines: &[Line]) -> Rule {
    Rule::new(lines.to_vec(), &parts()).unwrap()
}

const TWO_FAMILIES: Line = Line::at_least(2, PartKind::PostQuantum).from_different(2, Level::Families);
const TWO_GROUPS: Line = Line::at_least(2, PartKind::PostQuantum).from_different(2, Level::Groups);
const ONE_CLASSICAL: Line = Line::at_least(1, PartKind::Classical);

/// The default of the build is today's: the list a capsule of the numbered exchange is read as, which meets the
/// default rule. X25519 alone fails that rule and meets "at least 1 classical", which is looser.
#[test]
fn todays_list_meets_the_default_rule_and_x25519_alone_fails_it() {
    let (build, default) = (catalogue_facts(), Rule::default_of_the_build());
    assert_eq!(leaf_crypto::parts_of(SuiteId::KEM_X25519_MLKEM1024_V1).unwrap(), DEFAULT_LIST);
    assert_eq!(default.to_string(), "at least 1 classical and at least 1 post-quantum");
    assert_eq!(Rule::new(vec![Line::at_least(1, PartKind::PostQuantum), ONE_CLASSICAL, ONE_CLASSICAL], &build), Ok(default.clone()), "one rule is one value, in any order of its lines");
    assert_eq!(default.meets(&DEFAULT_LIST, &[], &build), Ok(true));
    assert_eq!(default.meets(&[X25519], &[], &build), Ok(false));
    let classical_only = Rule::new(vec![ONE_CLASSICAL], &build).unwrap();
    assert_eq!(classical_only.meets(&[X25519], &[], &build), Ok(true));
    assert_eq!(classical_only.compare(&default), Strictness::Looser);
    assert_eq!(default.compare(&classical_only), Strictness::AtLeastAsStrict);
    assert_eq!(default.compare(&default), Strictness::AtLeastAsStrict);
    // The drill's step 7: with ML-KEM counted as nothing today's list fails, and a list with HQC meets the rule,
    // though ML-KEM still stands in it.
    assert_eq!(default.meets(&DEFAULT_LIST, &[ML_KEM], &build), Ok(false));
    assert_eq!(default.meets(&[X25519, ML_KEM, HQC], &[ML_KEM], &build), Ok(true));
    let no_ring = rule(&[ONE_CLASSICAL, Line::at_least(1, PartKind::PostQuantum).of(Of::Family(Family::PlainLattice)), TWO_FAMILIES]);
    assert_eq!(no_ring.to_string(), "at least 1 classical and at least 1 post-quantum of plain-lattice and at least 2 post-quantum from 2 different families");
    assert_eq!(no_ring.meets(&[X25519, ML_KEM, HQC], &[], &build), Ok(false));
    assert_eq!(no_ring.meets(&[X25519, ML_KEM, FRODO], &[], &build), Ok(true));
}

/// Every line says "at least": one more part never turns "meets" into "fails", whatever is counted as nothing.
/// And counting an algorithm as nothing is the same as striking its part from the list.
#[test]
fn adding_a_part_never_turns_meets_into_fails() {
    let parts = parts();
    let lists: Vec<Vec<AlgorithmId>> = (0..1usize << parts.len()).map(|mask| list_of(mask, &parts)).collect();
    let rules = every_line(&parts).into_iter().map(|line| Rule::new(vec![line], &parts).unwrap()).chain(small_rules(&parts));
    let (mut met, mut failed) = (0u64, 0u64);
    for rule in rules {
        let meets_bare = lists_that_meet(&rule, &parts);
        for nothing in 0..lists.len() {
            for list in 0..lists.len() {
                let meets = rule.meets(&lists[list], &lists[nothing], &parts).unwrap();
                assert_eq!(meets, meets_bare >> (list & !nothing) & 1 == 1, "{rule}: list {list:#b}, counted as nothing {nothing:#b}");
                if meets {
                    met += 1;
                    for more in (0..parts.len()).filter(|bit| list >> bit & 1 == 0) {
                        assert!(meets_bare >> ((list | 1 << more) & !nothing) & 1 == 1, "{rule}: list {list:#b} meets it, and with part {more} fails");
                    }
                } else {
                    failed += 1;
                }
            }
        }
    }
    assert!(met > 0 && failed > 0, "both answers were met: {met} and {failed}");
}

/// "At least as strict" is said only where every list that meets the one rule meets the other; "looser" only
/// where the other rule is at least as strict. Checked against every list, for every pair of one-line rules and
/// every pair of the small rules.
#[test]
fn the_comparer_never_calls_a_looser_rule_stricter() {
    let parts = parts();
    let one_line: Vec<Rule> = every_line(&parts).into_iter().map(|line| Rule::new(vec![line], &parts).unwrap()).collect();
    let (mut stricter, mut looser, mut neither) = (0u64, 0u64, 0u64);
    for rules in [one_line, small_rules(&parts)] {
        let meet: Vec<u64> = rules.iter().map(|rule| lists_that_meet(rule, &parts)).collect();
        for (a, rule_a) in rules.iter().enumerate() {
            for (b, rule_b) in rules.iter().enumerate() {
                match rule_a.compare(rule_b) {
                    Strictness::AtLeastAsStrict => {
                        assert_eq!(meet[a] & !meet[b], 0, "\"{rule_a}\" was called at least as strict as \"{rule_b}\", and a list meets it and fails the other");
                        stricter += 1;
                    }
                    Strictness::Looser => {
                        assert_eq!(meet[b] & !meet[a], 0, "\"{rule_a}\" was called looser than \"{rule_b}\", and a list meets the other and fails it");
                        assert!(!rule_a.at_least_as_strict_as(rule_b) && rule_b.at_least_as_strict_as(rule_a));
                        looser += 1;
                    }
                    Strictness::CannotCompare => neither += 1,
                }
            }
        }
    }
    assert!(stricter > 0 && looser > 0 && neither > 0, "every answer was met: {stricter}, {looser}, {neither}");
}

/// Two families do not make two groups: a line that asks for different families never covers one that asks for
/// different groups, and the list of two kinds of lattice shows why.
#[test]
fn the_comparer_never_says_that_two_families_cover_two_groups() {
    let parts = parts();
    let (families, groups) = (rule(&[ONE_CLASSICAL, TWO_FAMILIES]), rule(&[ONE_CLASSICAL, TWO_GROUPS]));
    assert_eq!(families.compare(&groups), Strictness::Looser);
    assert_eq!(groups.compare(&families), Strictness::AtLeastAsStrict);
    let two_lattices = [X25519, ML_KEM, FRODO];
    assert_eq!(families.meets(&two_lattices, &[], &parts), Ok(true));
    assert_eq!(groups.meets(&two_lattices, &[], &parts), Ok(false));
    assert_eq!(groups.meets(&[X25519, ML_KEM, HQC], &[], &parts), Ok(true));
    let lines = every_line(&parts);
    let asks_groups = |line: &Line| line.differ.is_some_and(|differ| differ.level == Level::Groups);
    let mut pairs = 0u64;
    for by_groups in lines.iter().filter(|line| asks_groups(line)) {
        for other in lines.iter().filter(|line| !asks_groups(line)) {
            assert!(!rule(&[*other]).at_least_as_strict_as(&rule(&[*by_groups])), "\"{other}\" was said to cover \"{by_groups}\"");
            pairs += 1;
        }
    }
    assert!(pairs > 0);
}

/// A rule in a grammar version this build does not know, or one that names a family or a group no algorithm of
/// the catalogue has, is unreadable: from its value and from its stored bytes.
#[test]
fn a_rule_in_an_unknown_grammar_version_or_with_an_unknown_name_is_unreadable() {
    let (build, parts) = (catalogue_facts(), parts());
    let with = |value: &Value, entry: &str, to: Value| {
        let mut map = value.as_map().unwrap().clone();
        map.insert(entry.to_string(), to);
        Value::Map(map)
    };
    let default = Rule::default_of_the_build().to_value();
    let later = with(&default, GRAMMAR, Value::Int(2));
    assert_eq!(Rule::read(&later, &build), Err(Unreadable::GrammarVersion(2)));
    assert_eq!(Rule::read(&with(&later, "or", Value::Bool(true)), &build), Err(Unreadable::GrammarVersion(2)), "under an unknown version nothing else is read");
    assert_eq!(Rule::read(&with(&default, GRAMMAR, Value::Int(0)), &build), Err(Unreadable::GrammarVersion(0)));

    // A family and a group that only a part outside the build's catalogue has.
    let goppa = Line::at_least(1, PartKind::PostQuantum).of(Of::Family(Family::GoppaCode));
    let shared = Line::at_least(1, PartKind::SharedSecret).of(Of::Group(Group::SharedSecrets));
    for (line, name) in [(goppa, "goppa-code"), (shared, "shared-secrets")] {
        let written = Rule::new(vec![line], &parts).unwrap();
        assert_eq!(Rule::read(&written.to_value(), &parts), Ok(written.clone()));
        assert_eq!(Rule::read(&written.to_value(), &build), Err(Unreadable::UnknownName(Name::new(name))));
        assert_eq!(Rule::new(vec![line], &build), Err(Unreadable::UnknownName(Name::new(name))));
    }
    // A name that is no family at all, and a family's name where a group is asked.
    let line = |entry: &str, name: &'static str| with(&Line::at_least(1, PartKind::PostQuantum).to_value(), entry, Value::Name(Name::new(name)));
    let of_lines = |line: Value| with(&default, LINES, Value::List(vec![line]));
    assert_eq!(Rule::read(&of_lines(line(OF_FAMILY, "isogenies")), &parts), Err(Unreadable::UnknownName(Name::new("isogenies"))));
    assert_eq!(Rule::read(&of_lines(line(OF_GROUP, "module-lattice")), &parts), Err(Unreadable::UnknownName(Name::new("module-lattice"))));
    assert_eq!(Rule::read(&of_lines(line(OF_FAMILY, "lattices")), &parts), Err(Unreadable::UnknownName(Name::new("lattices"))));
    assert!(Rule::read(&of_lines(line(OF_GROUP, "lattices")), &parts).is_ok());
}

/// Only the one way a rule is written is read: every rule reads back as itself from its value and its bytes, and
/// a value that says more, less or the same in another way is refused.
#[test]
fn a_stored_rule_reads_back_as_itself_and_no_other_writing_of_it_is_read() {
    let parts = parts();
    let four_lines = rule(&[ONE_CLASSICAL, TWO_GROUPS, Line::at_least(1, PartKind::SharedSecret), Line::at_least(1, PartKind::PostQuantum).of(Of::Group(Group::Codes))]);
    for written in every_line(&parts).into_iter().map(|line| rule(&[line])).chain([four_lines.clone(), Rule::default_of_the_build()]) {
        assert_eq!(Rule::read(&written.to_value(), &parts), Ok(written.clone()), "{written}");
    }
    let refused = |value: Value, why: &str| assert!(matches!(Rule::read(&value, &parts), Err(Unreadable::Shape(_))), "read although {why}");
    let with = |value: &Value, entry: &str, to: Option<Value>| {
        let mut map = value.as_map().unwrap().clone();
        match to {
            Some(to) => map.insert(entry.to_string(), to),
            None => map.remove(entry),
        };
        Value::Map(map)
    };
    let lines = |lines: Vec<Value>| with(&four_lines.to_value(), LINES, Some(Value::List(lines)));
    let stored: Vec<Value> = four_lines.to_value().as_map().unwrap()[LINES].as_list().unwrap().to_vec();
    let by_groups = TWO_GROUPS.to_value();
    assert_eq!(Rule::read(&lines(stored.clone()), &parts), Ok(four_lines.clone()));
    assert!(stored.is_sorted(), "the one order of a rule's lines is the order of their stored values, the same in every build");
    refused(lines(stored.iter().rev().cloned().collect()), "its lines stand in another order");
    refused(lines(vec![stored[0].clone(), stored[0].clone()]), "a line stands twice");
    refused(lines(vec![]), "it has no line");
    let mut five: Vec<Value> = every_line(&parts)[..5].iter().map(|line| line.to_value()).collect();
    five.sort();
    assert!(Rule::read(&lines(five[..4].to_vec()), &parts).is_ok(), "four lines in their order are read");
    refused(lines(five), "it has five lines");
    refused(with(&four_lines.to_value(), "or", Some(Value::List(vec![]))), "the rule has an entry the grammar does not have");
    refused(with(&four_lines.to_value(), GRAMMAR, None), "it states no grammar version");
    refused(with(&four_lines.to_value(), GRAMMAR, Some(Value::Text("1".into()))), "its grammar version is a text");
    refused(Value::List(stored.clone()), "it is no map");
    refused(lines(vec![with(&by_groups, "not_of", Some(Value::Name(Name::new("lattices"))))]), "a line forbids a part");
    refused(lines(vec![with(&by_groups, KIND, Some(Value::Name(Name::new("hybrid"))))]), "a line states an unknown kind");
    refused(lines(vec![with(&by_groups, KIND, None)]), "a line states no kind");
    refused(lines(vec![with(&by_groups, AT_LEAST, None)]), "a line states no count");
    for count in [0, 1, 5, 256, -1] {
        let line = with(&by_groups, AT_LEAST, Some(Value::Int(count)));
        refused(lines(vec![line]), "a count is outside 1 to 4, or below what must differ");
    }
    for different in [0, 1, 3] {
        refused(lines(vec![with(&by_groups, FROM, Some(Value::Int(different)))]), "what must differ is outside 2 to the count");
    }
    refused(lines(vec![with(&by_groups, FROM, None)]), "a line states a level and not how many differ");
    refused(lines(vec![with(&by_groups, DIFFERENT, None)]), "a line states how many differ and no level");
    refused(lines(vec![with(&by_groups, DIFFERENT, Some(Value::Name(Name::new("algorithms"))))]), "a line states an unknown level");
    let both = with(&with(&by_groups, OF_FAMILY, Some(Value::Name(Name::new("module-lattice")))), OF_GROUP, Some(Value::Name(Name::new("lattices"))));
    refused(lines(vec![both]), "a line names a family and a group");
    assert!(matches!(Rule::new(vec![], &parts), Err(Unreadable::Shape(_))));
    assert!(matches!(Rule::new(vec![ONE_CLASSICAL; 5], &parts), Err(Unreadable::Shape(_))), "five copies of one line are five lines");
    assert!(matches!(Rule::new(vec![Line::at_least(2, PartKind::Classical).from_different(3, Level::Families)], &parts), Err(Unreadable::Shape(_))));
}

/// A list that names an algorithm the catalogue does not have, or one algorithm twice, is unreadable: the same
/// part twice is never two parts. An unknown algorithm among those counted as nothing changes nothing.
#[test]
fn a_list_with_an_unknown_or_a_repeated_algorithm_is_unreadable() {
    let build = catalogue_facts();
    let two_classical = Rule::new(vec![Line::at_least(2, PartKind::Classical)], &build).unwrap();
    assert_eq!(two_classical.meets(&[X25519, X25519], &[], &build), Err(Unreadable::RepeatedAlgorithm(X25519)));
    assert_eq!(two_classical.meets(&[X25519, GOPPA], &[], &build), Err(Unreadable::UnknownAlgorithm(GOPPA)));
    assert_eq!(two_classical.meets(&[GOPPA], &[GOPPA], &build), Err(Unreadable::UnknownAlgorithm(GOPPA)), "a part counted as nothing is still read");
    assert_eq!(stands_on(&[X25519, ML_KEM, ML_KEM], &[], &build), Err(Unreadable::RepeatedAlgorithm(ML_KEM)));
    assert_eq!(stands_on(&[PAIRING], &[], &build), Err(Unreadable::UnknownAlgorithm(PAIRING)));
    assert_eq!(Rule::default_of_the_build().meets(&DEFAULT_LIST, &[GOPPA], &build), Ok(true));
    // A list is written in rising order of id, the one order the leaf's parser takes; another order is not read.
    assert!(matches!(Rule::default_of_the_build().meets(&[ML_KEM, X25519], &[], &build), Err(Unreadable::Shape(_))));
    assert!(matches!(stands_on(&[ML_KEM, X25519], &[], &build), Err(Unreadable::Shape(_))));
    // The first fault ends the reading, however long the list: nothing is set aside for a list that is refused.
    let mut long = vec![GOPPA];
    long.resize(1 << 20, X25519);
    assert_eq!(two_classical.meets(&long, &[], &build), Err(Unreadable::UnknownAlgorithm(GOPPA)));
    long[0] = X25519;
    assert_eq!(two_classical.meets(&long, &[], &build), Err(Unreadable::RepeatedAlgorithm(X25519)));
}

/// Families are counted, never algorithms: two parts of one family are one family, and three families in two
/// groups are two groups. The fixture has two ids in one family and three groups within one kind.
#[test]
fn two_parts_of_one_family_are_one_family_and_three_groups_are_met_only_by_three() {
    let no_row = |id, name, family| AlgorithmFacts { id: AlgorithmId(id), name, kind: PartKind::PostQuantum, family, sizes: PartSizes { public_key: 0, secret_key: 0, encapsulation: 0, shared_secret: 32 }, combiner_key: CombinerKey::Whole };
    let mut parts = catalogue_facts();
    let (second_module, curve) = (AlgorithmId(0x03f2), AlgorithmId(0x03f3));
    parts.push(no_row(second_module.0, "test-second-module-lattice", Family::ModuleLattice));
    parts.push(no_row(curve.0, "test-post-quantum-curve", Family::EllipticCurve));
    let line = |count, different, level| Rule::new(vec![Line::at_least(count, PartKind::PostQuantum).from_different(different, level)], &parts).unwrap();
    let two = Rule::new(vec![Line::at_least(2, PartKind::PostQuantum)], &parts).unwrap();
    let same_family = [ML_KEM, second_module];
    assert_eq!(two.meets(&same_family, &[], &parts), Ok(true));
    assert_eq!(line(2, 2, Level::Families).meets(&same_family, &[], &parts), Ok(false), "two algorithms of one family are one family");
    assert_eq!(line(3, 2, Level::Families).meets(&[ML_KEM, FRODO, second_module], &[], &parts), Ok(true));
    assert_eq!(line(3, 3, Level::Families).meets(&[ML_KEM, FRODO, second_module], &[], &parts), Ok(false));
    assert_eq!(stands_on(&same_family, &[], &parts).unwrap().all.len(), 1);
    // Three groups within the kind: lattices, codes, curves.
    assert_eq!(line(3, 3, Level::Groups).meets(&[ML_KEM, HQC, curve], &[], &parts), Ok(true));
    assert_eq!(line(3, 3, Level::Groups).meets(&[ML_KEM, FRODO, HQC], &[], &parts), Ok(false), "three families in two groups");
    assert_eq!(line(3, 3, Level::Families).meets(&[ML_KEM, FRODO, HQC], &[], &parts), Ok(true));
    assert_eq!(line(4, 3, Level::Groups).meets(&[ML_KEM, FRODO, HQC, second_module], &[], &parts), Ok(false), "four algorithms in two groups");
    // Over every list of these six parts: one more part never fails a list that met, for every line that asks for difference.
    for (count, different) in [(2, 2), (3, 2), (3, 3), (4, 2), (4, 3), (4, 4)] {
        for level in [Level::Families, Level::Groups] {
            let rule = line(count, different, level);
            for mask in 0..1usize << parts.len() {
                let met = rule.meets(&list_of(mask, &parts), &[], &parts).unwrap();
                let families: BTreeSet<Family> = parts.iter().enumerate().filter(|(bit, part)| mask >> bit & 1 == 1 && part.kind == PartKind::PostQuantum).map(|(_, part)| part.family).collect();
                let groups: BTreeSet<Group> = families.iter().map(|family| family.group()).collect();
                let post_quantum = parts.iter().enumerate().filter(|(bit, part)| mask >> bit & 1 == 1 && part.kind == PartKind::PostQuantum).count();
                let differ = if level == Level::Families { families.len() } else { groups.len() };
                assert_eq!(met, post_quantum >= count as usize && differ >= different as usize, "{rule} over {mask:06b}");
            }
        }
    }
}

/// The "stands on" line is worked out from the list, without the algorithms counted as nothing: the families
/// that would all have to fall, then the same without the classical parts.
#[test]
fn what_a_list_stands_on_is_worked_out_from_its_counted_parts() {
    let parts = parts();
    let line = |list: &[AlgorithmId], counted_as_nothing: &[AlgorithmId]| stands_on(list, counted_as_nothing, &parts).unwrap().to_string();
    let today = stands_on(&DEFAULT_LIST, &[], &parts).unwrap();
    assert_eq!(today.all, [(PartKind::Classical, Family::EllipticCurve), (PartKind::PostQuantum, Family::ModuleLattice)]);
    assert_eq!(today.against_a_quantum_computer, [(PartKind::PostQuantum, Family::ModuleLattice)]);
    assert_eq!(today.to_string(), "Stays closed unless elliptic-curve and module-lattice both fall. Against a quantum computer: unless module-lattice falls.");
    assert_eq!(line(&[X25519], &[]), "Stays closed unless elliptic-curve falls. Against a quantum computer: nothing.");
    assert_eq!(line(&DEFAULT_LIST, &[ML_KEM]), line(&[X25519], &[]), "an algorithm counted as nothing carries nothing");
    assert_eq!(line(&[X25519], &[X25519]), "Nothing keeps it closed. Against a quantum computer: nothing.");
    assert_eq!(
        line(&[X25519, ML_KEM, FRODO], &[]),
        "Stays closed unless elliptic-curve, module-lattice and plain-lattice all fall. Against a quantum computer: unless module-lattice and plain-lattice both fall. \
         module-lattice and plain-lattice are both lattices: one advance on all lattices would take them together."
    );
    assert_eq!(
        line(&[X25519, ML_KEM, HQC], &[]),
        "Stays closed unless elliptic-curve, module-lattice and quasi-cyclic-code all fall. Against a quantum computer: unless module-lattice and quasi-cyclic-code both fall."
    );
    assert_eq!(
        line(&[X25519, ML_KEM, PAIRING], &[]),
        "Stays closed unless elliptic-curve and module-lattice both fall and shared-secret is taken. Against a quantum computer: unless module-lattice falls and shared-secret is taken."
    );
    assert_eq!(line(&[PAIRING], &[]), "Stays closed unless shared-secret is taken. Against a quantum computer: unless shared-secret is taken.");
}
