//! The declaration and the pure parts, on their own. Each property is a rule of an old file the port keeps.

use crate::evidence::{Decision, Definition, cut_why, decide, fingerprint, hidden_undecides};
use crate::filter::{self, Comparison, Evidence, Filter, Hidden, MAX_DEPTH, RANKED_OPERATORS, Refused, TEXT_BYTES_CEILING};
use crate::forms::{Matcher, QueryState, QueryView};
use crate::{body, declaration, kinds};
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("savedquery.unit_test");

/// The default of `savedquery.filter.text_max_bytes` (old `MAX_TEXT_BYTES`).
const TEXT_MAX: usize = crate::declaration::FILTER_TEXT_MAX_BYTES as usize;

fn parse(text: &str) -> Result<Filter, Refused> {
    filter::parse(text, TEXT_MAX)
}

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let d = declaration();
    core_pack::validate(&d).expect("the saved-query pack's declaration validates");
    assert_eq!(body().pin(), d.pin());
    assert_eq!(declaration().pin(), d.pin(), "the pin is stable");
    // CHOICE[SQ-2]: changes travel, verdicts do not.
    let travels = |name: Name| d.kinds.iter().find(|k| k.name == name).expect("declared").travels();
    assert!(!travels(kinds::VERDICT) && travels(kinds::CHANGE));
}

/// Sentence 9, its second half, ON THE DECLARATION ONLY (what is declared, not what is reached through the host): a
/// secret leaving, data with no copy and the owner locked out are not reached. No key is risky (ruling (a)), no
/// effect is guarded, the pack asks for no read of its own, and no write is one way but the archive (a verdict is
/// remade from evidence).
#[test]
fn s9_a_secret_leaving_data_with_no_copy_and_the_owner_locked_out_are_not_reached() {
    use core_pack_api::Undo;
    use core_pack_api::decls::setting::SetBy;
    let d = declaration();
    assert!(d.keys.iter().all(|key| !matches!(key.set_by, SetBy::Risky)), "no key is risky");
    assert!(d.effects.iter().all(|effect| !effect.guarded), "no effect is guarded");
    assert_eq!(d.grant_asked.powers.iter().cloned().collect::<Vec<_>>(), vec![crate::verbs::SWEEP], "the pack's own Grant names its sweep alone");
    let one_way: Vec<_> = d.verbs.iter().filter(|v| matches!(&v.access, core_pack_api::Access::Write { undo: Undo::OneWay, .. })).map(|v| v.name.clone()).collect();
    assert_eq!(one_way, vec![crate::verbs::ARCHIVE]);
}

fn field(name: &str, cmp: &str, value: &str) -> String {
    format!(r#"{{"op":"field","name":"{name}","cmp":"{cmp}","value":"{value}"}}"#)
}

proptest! {
    /// Old filter.rs lines 22 to 35 (SQ-I2): every ranked operator is refused by name, alone or nested at any depth.
    #[test]
    fn a_ranked_operator_is_refused_by_name_at_any_depth(which in 0..RANKED_OPERATORS.len(), depth in 0usize..6) {
        let op = RANKED_OPERATORS[which];
        let mut text = format!(r#"{{"op":"{op}","k":3}}"#);
        for _ in 0..depth {
            text = format!(r#"{{"op":"all","terms":[{},{text}]}}"#, field("city", "exists", ""));
        }
        prop_assert!(matches!(parse(&text), Err(Refused::Ranked(_))));
        // A claim predicate spelt as a ranked operator is refused the same way (old `validate_per_entity_decidable`).
        let predicate = format!(r#"{{"op":"claim","predicate":"{op}","cmp":"exists"}}"#);
        prop_assert!(matches!(parse(&predicate), Err(Refused::Ranked(_))));
    }

    /// Old `witnessed`: a hidden dependency makes an unwitnessed term undecided, never false; a witnessed one holds.
    #[test]
    fn a_hidden_claim_makes_an_unwitnessed_term_undecided_and_a_negation_never_passes_on_it(seen in any::<bool>()) {
        let term = Filter::Claim { predicate: "tier".into(), cmp: Comparison::Eq, value: "gold".into() };
        let claims = if seen { vec![("tier".to_string(), "gold".to_string())] } else { Vec::new() };
        let evidence = Evidence { claims, ..Evidence::default() };
        let hidden = Hidden { claims: true, ..Hidden::default() };
        let plain = filter::evaluate(&term, &evidence, &hidden);
        prop_assert_eq!(plain, if seen { Some(true) } else { None });
        prop_assert_eq!(filter::evaluate(&Filter::Not(Box::new(term)), &evidence, &hidden), plain.map(|v| !v));
    }

    /// Old NotEq: "no live value equals". Two values, one equal: not both Eq and NotEq; a hidden value can only make
    /// NotEq false, so with one hidden and none equal it is undecided.
    #[test]
    fn not_eq_is_no_live_value_equals(other in "[a-z]{1,6}") {
        prop_assume!(other != "gold");
        let values = vec![("tier".to_string(), "gold".to_string()), ("tier".to_string(), other.clone())];
        let evidence = Evidence { claims: values, ..Evidence::default() };
        let term = |cmp| Filter::Claim { predicate: "tier".into(), cmp, value: "gold".into() };
        prop_assert_eq!(filter::evaluate(&term(Comparison::Eq), &evidence, &Hidden::default()), Some(true));
        prop_assert_eq!(filter::evaluate(&term(Comparison::NotEq), &evidence, &Hidden::default()), Some(false));
        let none_equal = Evidence { claims: vec![("tier".to_string(), other)], ..Evidence::default() };
        prop_assert_eq!(filter::evaluate(&term(Comparison::NotEq), &none_equal, &Hidden { claims: true, ..Hidden::default() }), None);
    }

    /// Old `validate_bounded_text`: a name over 512 bytes, empty, or with a control character is refused. The 512
    /// are the Setting's default: its refusal names the Setting, a larger value of it lets the text through, and
    /// over the ceiling in code no value does (the refusal names the ceiling).
    #[test]
    fn a_name_out_of_bounds_is_refused(extra in 1usize..64) {
        let long = field(&"a".repeat(TEXT_MAX + extra), "exists", "");
        let Err(Refused::Unreadable(why)) = parse(&long) else { panic!("a name over the Setting is refused") };
        prop_assert!(why.contains("savedquery.filter.text_max_bytes"), "{}", why);
        prop_assert!(filter::parse(&long, TEXT_MAX + extra).is_ok(), "the Setting lets it through");
        prop_assert!(parse(&field(&"a".repeat(TEXT_MAX), "exists", "")).is_ok());
        let over = field("city", "eq", &"a".repeat(TEXT_BYTES_CEILING + extra));
        let Err(Refused::Unreadable(why)) = filter::parse(&over, usize::MAX) else { panic!("an operand over the ceiling is refused") };
        prop_assert!(why.contains("TEXT_BYTES_CEILING"), "{}", why);
    }

    /// Old filter.rs lines 347 and 364: an operand that is absent matched no text. A comparison with no value is
    /// refused (read as the empty text, `contains` would admit every entity that has the field); `exists` needs none.
    #[test]
    fn a_comparison_without_a_value_is_refused_and_exists_needs_none(which in 0usize..8, null in any::<bool>(), claim in any::<bool>()) {
        let cmp = ["exists", "eq", "not_eq", "lt", "lte", "gt", "gte", "contains"][which];
        let (op, name_key) = if claim { ("claim", "predicate") } else { ("field", "name") };
        let value = if null { r#","value":null"# } else { "" };
        let parsed = parse(&format!(r#"{{"op":"{op}","{name_key}":"city","cmp":"{cmp}"{value}}}"#));
        if cmp == "exists" {
            prop_assert!(parsed.is_ok());
        } else {
            prop_assert!(matches!(parsed, Err(Refused::Unreadable(_))), "{:?}", parsed);
            prop_assert!(parse(&format!(r#"{{"op":"{op}","{name_key}":"city","cmp":"{cmp}","value":""}}"#)).is_ok(), "an empty text that is written is a value");
        }
    }

    /// Numbers compare as numbers; a value or an operand that is no number satisfies no order (old `as_f64`).
    #[test]
    fn an_order_compares_numbers_only(value in -1000i64..1000, bound in -1000i64..1000) {
        let evidence = Evidence { fields: vec![("age".into(), value.to_string()), ("age".into(), "n/a".into())], ..Evidence::default() };
        let term = |cmp, b: String| Filter::Field { name: "age".into(), cmp, value: b };
        prop_assert_eq!(filter::evaluate(&term(Comparison::Lt, bound.to_string()), &evidence, &Hidden::default()), Some(value < bound));
        prop_assert_eq!(filter::evaluate(&term(Comparison::Gte, bound.to_string()), &evidence, &Hidden::default()), Some(value >= bound));
        prop_assert_eq!(filter::evaluate(&term(Comparison::Gt, "many".into()), &evidence, &Hidden::default()), Some(false));
    }

    /// A longer "why" is cut, not refused, on a character boundary.
    #[test]
    fn a_why_is_cut_on_a_character_boundary(text in "\\PC{0,80}", max in 0usize..64) {
        let cut = cut_why(&text, max);
        prop_assert!(cut.len() <= max && text.starts_with(&cut));
    }
}

#[test]
fn a_filter_deeper_than_its_ceiling_is_refused() {
    let mut text = field("city", "exists", "");
    for _ in 0..=MAX_DEPTH {
        text = format!(r#"{{"op":"not","term":{text}}}"#);
    }
    assert!(matches!(parse(&text), Err(Refused::Unreadable(_))));
}

fn definition(filter_text: &str) -> Definition {
    Definition::read(
        QueryView {
        query: Id::of(TEST, &[b"query"]),
        owner: Id::of(TEST, &[b"owner"]),
        label: "q".into(),
        entity_kind: Name::new("memory.contact"),
        filter: filter_text.into(),
        matcher: Matcher::Hard { expression: field("city", "exists", "") },
        version: 1,
        seen_version: 0,
        state: QueryState::Active,
        },
        TEXT_MAX,
    )
    .expect("a filter of the grammar")
}

#[test]
fn a_hidden_dependency_fails_closed_before_a_kept_verdict_and_a_failing_filter_spends_no_judge() {
    let d = definition(r#"{"op":"not","term":{"op":"claim","predicate":"blocked","cmp":"exists"}}"#);
    let hidden = Hidden { claims: true, ..Hidden::default() };
    assert!(hidden_undecides(&d, &Evidence::default(), &hidden), "SQ-I4: undecided before the kept verdict is looked at");
    assert_eq!(decide(&d, &Evidence::default(), &hidden), Decision::Undecided(crate::evidence::WHY_DEPENDENCY_UNREADABLE));
    let mut judged = definition(&field("city", "eq", "Berlin"));
    judged.view.matcher = Matcher::Judge { rubric: "is a good fit".into(), rubric_version: "1".into() };
    judged.matcher = None;
    let lyon = Evidence { fields: vec![("city".into(), "Lyon".into())], ..Evidence::default() };
    assert_eq!(decide(&judged, &lyon, &Hidden::default()), Decision::Decided { matched: false, why: crate::evidence::WHY_FILTER_NO });
    let berlin = Evidence { fields: vec![("city".into(), "Berlin".into())], ..Evidence::default() };
    assert_eq!(decide(&judged, &berlin, &Hidden::default()), Decision::Judge, "the judge is reached only from the filter's yes");
}

#[test]
fn the_fingerprint_moves_with_the_version_the_scope_and_the_evidence_it_reads_only() {
    let d = definition(&field("city", "eq", "Berlin"));
    let place = Place::whole_world(Id::of(TEST, &[b"w"]));
    let other_place = Place::whole_world(Id::of(TEST, &[b"w2"]));
    let entity = Id::of(TEST, &[b"e"]);
    let ev = |city: &str| Evidence { fields: vec![("city".into(), city.into())], ..Evidence::default() };
    let base = fingerprint(&d, &place, entity, &place, 0, &ev("Berlin"), &[]);
    assert_eq!(base, fingerprint(&d, &place, entity, &place, 0, &ev("Berlin"), &[]), "the same rows give the same fingerprint");
    assert_ne!(base, fingerprint(&d, &place, entity, &place, 0, &ev("Lyon"), &[]));
    assert_ne!(base, fingerprint(&d, &other_place, entity, &place, 0, &ev("Berlin"), &[]), "a change of reach moves it");
    let mut v2 = definition(&field("city", "eq", "Berlin"));
    v2.view.version = 2;
    assert_ne!(base, fingerprint(&v2, &place, entity, &place, 0, &ev("Berlin"), &[]), "a new version moves it");
    let row_at = |n: u8, level: u8, at: Place| (core_pack_api::rows::store::RowKey::new(core_pack_api::rows::memory::TABLE_CLAIM, vec![n]), level, at);
    let row = |n: u8, level: u8| row_at(n, level, place);
    let from_one_row = fingerprint(&d, &place, entity, &place, 0, &ev("Berlin"), &[row(1, 0)]);
    assert_ne!(base, from_one_row, "the rows the evidence was read from are part of it");
    assert_ne!(from_one_row, fingerprint(&d, &place, entity, &place, 0, &ev("Berlin"), &[row(2, 0)]), "the same value read from another row is new evidence");
    assert_ne!(from_one_row, fingerprint(&d, &place, entity, &place, 0, &ev("Berlin"), &[row(1, 1)]), "a row whose level moved is new evidence");
    assert_ne!(from_one_row, fingerprint(&d, &place, entity, &place, 0, &ev("Berlin"), &[row_at(1, 0, other_place)]), "a row whose place moved is new evidence");
    assert_ne!(base, fingerprint(&d, &place, entity, &place, 1, &ev("Berlin"), &[]), "an entity whose level moved is new evidence");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 2dab2e5a0feae3117c4dc774eeede1cd16d13a8e46093b426a7a1c704664159f");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
