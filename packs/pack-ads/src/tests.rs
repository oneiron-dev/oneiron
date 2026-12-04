//! The declaration's own checks and the pure forms, with properties: it validates with no body, its pin is
//! stable, each file is declared at its path and pinned by its bytes, and the forms keep ADS-I1 and ADS-4.


use crate::forms::{Creative, CreativeState, Definitions, creative_fields, reference_fields, result_fields, total_allowed};
use crate::{FILES, PACK, SKILLS, declaration, kinds};
use core_pack_api::rows::memory::{TABLE_CLAIM, TABLE_RECORD};
use core_pack_api::rows::store::Shape;
use proptest::prelude::*;
use std::collections::BTreeMap;

#[test]
fn the_declaration_validates_with_no_body_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(core_pack::validate(&d), Ok(()));
    assert_eq!(d.content_hash(), declaration().content_hash());
    assert_eq!((d.name, d.body), (PACK, core_pack_api::BodyForm::None));
}

#[test]
fn it_declares_three_kinds_of_memorys_in_their_shapes_and_tables() {
    let d = declaration();
    let shapes: Vec<_> = d.kinds.iter().map(|k| (k.name.clone(), k.table.clone(), k.shape)).collect();
    assert_eq!(
        shapes,
        [(kinds::CREATIVE, TABLE_CLAIM, Shape::Claim), (kinds::RESULT, TABLE_RECORD, Shape::Record), (kinds::REFERENCE, TABLE_RECORD, Shape::Record)]
    );
    let creative = &d.kinds[0];
    assert!(creative.indexed.graph && !creative.indexed.words && !creative.indexed.vector, "a creative is found by its subject");
    assert!(d.kinds[1..].iter().all(|k| k.indexed == Default::default()), "results and references are indexed nowhere");
}

#[test]
fn each_file_is_declared_at_its_path_and_each_skill_names_itself() {
    let d = declaration();
    assert_eq!(d.files.len(), FILES.len(), "PACK.md, the rules, the definitions and five skills, no other file");
    for (path, bytes) in FILES {
        assert!(d.files.iter().any(|f| f.path == path && *f == core_pack_api::FileDecl::of(path, bytes)), "{path} is pinned by its bytes");
        assert!(std::str::from_utf8(bytes).is_ok(), "{path} is UTF-8");
    }
    for (name, (path, bytes)) in SKILLS.iter().zip(&FILES[3..]) {
        assert_eq!(*path, format!("skills/{name}/SKILL.md"));
        let text = std::str::from_utf8(bytes).expect("UTF-8");
        assert!(text.starts_with(&format!("---\nname: {name}\ndescription: ")), "{name}: the field name is the folder's name");
    }
}

/// What `skills` will read once G14 hands it these files: each shipped skill reads in exactly the form its reader
/// takes (`pack_skills::skill_file::read_skill_file`), under its folder's name, with a description a run is shown.
#[test]
fn each_skill_file_reads_in_the_form_skills_reads_under_its_folders_name() {
    for (name, (_, bytes)) in SKILLS.iter().zip(&FILES[3..]) {
        let read = pack_skills::skill_file::read_skill_file(std::str::from_utf8(bytes).expect("UTF-8")).unwrap_or_else(|f| panic!("{name}: {f:?}"));
        assert_eq!((read.name.as_str(), read.version.as_deref()), (*name, Some("0.1.0")));
        assert!(!read.description.is_empty() && read.call.is_none(), "{name}");
    }
}

/// ADS-I1, the part the declaration carries: each result keeps its five definitions as fields of its own; no field,
/// kind or read of this pack holds a total (the pack declares no verb, so no read at all).
#[test]
fn each_result_keeps_its_own_definitions_and_no_field_or_read_holds_a_total() {
    let d = declaration();
    assert!(d.verbs.is_empty(), "no read of this pack exists to give a total");
    for definition in result_fields::DEFINITIONS {
        assert!(result_fields::ALL.contains(&definition), "{definition} is a field of every result");
    }
    let every_field = result_fields::ALL.iter().chain(&reference_fields::ALL).chain(&creative_fields::ALL);
    for field in every_field {
        assert!(!["total", "sum", "all_platforms"].iter().any(|t| field.contains(t)), "{field} holds no total");
    }
    assert!(d.kinds.iter().all(|k| !k.name.as_str().contains("total")), "no kind holds a total");
}

/// `// CHOICE[ADS-4]`: a reference holds no number about how the ad performed.
#[test]
fn a_reference_holds_no_number_of_how_the_ad_performed() {
    assert!(reference_fields::ALL.iter().all(|f| !result_fields::NUMBERS.contains(f)));
}

fn result(defs: &[&str; 5]) -> BTreeMap<String, String> {
    result_fields::DEFINITIONS.iter().zip(defs).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

proptest! {
    /// A creative's value reads back as it was written, for any hook (newlines too) and any one-line platform.
    #[test]
    fn a_creative_value_reads_back_as_written(state in 0usize..4, platform in "[a-z][a-z0-9 _-]{0,20}", brief in prop::option::of("[0-9a-f]{64}"), hook in any::<String>()) {
        let creative = Creative { state: CreativeState::ALL[state], platform, brief: brief.unwrap_or_default(), hook };
        prop_assert_eq!(Creative::of_value(&creative.to_value()), Some(creative));
    }

    /// A value out of the form is no creative: a field missing or renamed, a state not one of the four.
    #[test]
    fn a_value_out_of_the_form_is_no_creative(line in 0usize..4, word in "[a-z]{1,8}") {
        let good = Creative { state: CreativeState::Draft, platform: "stand-in-platform".into(), brief: String::new(), hook: "a hook".into() }.to_value();
        let mut lines: Vec<String> = good.lines().map(String::from).collect();
        lines[line] = format!("{word}x: {}", lines[line].split_once(": ").map(|(_, v)| v).unwrap_or(""));
        prop_assert_eq!(Creative::of_value(&lines.join("\n")), None);
        let state = format!("state: {word}z\nplatform: p\nbrief: \nhook: h");
        prop_assert_eq!(Creative::of_value(&state), None);
    }

    /// ADS-I1: a total is allowed only when every result carries all five definitions and they all match; one
    /// definition that differs, or one missing, forbids it, whatever the platforms.
    #[test]
    fn a_total_is_allowed_only_where_every_definition_matches(defs in prop::array::uniform5("[a-z0-9]{1,6}"), at in 0usize..5, other in "[A-Z]{1,6}", platforms in prop::collection::vec("[a-z]{1,8}", 1..4)) {
        let defs: [&str; 5] = [&defs[0], &defs[1], &defs[2], &defs[3], &defs[4]];
        let alike: Vec<_> = platforms.iter().map(|p| { let mut r = result(&defs); r.insert(result_fields::PLATFORM.into(), p.clone()); r }).collect();
        prop_assert!(total_allowed(&alike), "matching definitions on any platforms may be added up");
        let mut unlike = alike.clone();
        unlike.push(result(&defs).into_iter().map(|(k, v)| if k == result_fields::DEFINITIONS[at] { (k, other.clone()) } else { (k, v) }).collect());
        prop_assert!(!total_allowed(&unlike), "one definition that differs forbids the total");
        let mut missing = alike;
        missing.push(result(&defs).into_iter().filter(|(k, _)| k != result_fields::DEFINITIONS[at]).collect());
        prop_assert!(!total_allowed(&missing), "a result without one definition forbids the total");
        prop_assert!(Definitions::of(&missing[missing.len() - 1]).is_none());
    }

    /// Data is not proof: `approved` is believed only from a claim a person wrote; every other state from any writer.
    #[test]
    fn approved_is_believed_only_from_a_person(state in 0usize..4, by_a_person in any::<bool>()) {
        let creative = Creative { state: CreativeState::ALL[state], platform: "p".into(), brief: String::new(), hook: String::new() };
        prop_assert_eq!(creative.state_is_believed_from(by_a_person), by_a_person || creative.state != CreativeState::Approved);
    }
}

#[test]
fn no_total_over_no_results_and_none_over_an_empty_definition() {
    assert!(!total_allowed(&[]));
    let empty_currency = result(&["purchase", "7d", "click", "", "UTC"]);
    assert!(!total_allowed(&[empty_currency.clone(), empty_currency]), "two empty currencies are not one currency");
}
