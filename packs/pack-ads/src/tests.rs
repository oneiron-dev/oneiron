//! The declaration's own checks and the pure forms, with properties: it validates with no body, its pin is
//! stable, each file is declared at its path and pinned by its bytes, and no writer can store a creative that reads
//! as nothing.

use crate::forms::{Creative, CreativeState, creative_fields, result_fields};
use crate::{FILES, PACK, SKILLS, declaration, kinds};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_RECORD};
use core_pack_api::rows::store::Shape;
use proptest::prelude::*;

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
    assert!(d.kinds.iter().all(|k| k.erased_with == [KIND_LINEAGE, KIND_ARCHIVE_MARK]), "each goes with its lineage and archive mark alike");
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

/// ADS-I1, a check of the forms only (the rows: the gate's sentence 4): each result keeps its five definitions as
/// fields of its own, and no field or kind of this pack is named for a total.
#[test]
fn each_result_keeps_its_own_definitions_and_no_field_or_read_holds_a_total() {
    let d = declaration();
    assert!(d.verbs.is_empty(), "no read of this pack exists to give a total");
    for definition in result_fields::DEFINITIONS {
        assert!(result_fields::ALL.contains(&definition), "{definition} is a field of every result");
    }
    let every_field = result_fields::ALL.iter().chain(&creative_fields::ALL);
    for field in every_field {
        assert!(!["total", "sum", "all_platforms"].iter().any(|t| field.contains(t)), "{field} holds no total");
    }
    assert!(d.kinds.iter().all(|k| !k.name.as_str().contains("total")), "no kind holds a total");
}

/// The rule for believing a result (ADS-RESULT-WRITER), in the same words in every text that states it, and no
/// text that promises more: Memory stores a writer's class (`Human`, `Agent`, `Outside`, `Core` or `Machine`), and
/// no class says "a pack" or "the platform's connector".
#[test]
fn the_rule_for_believing_a_result_stands_in_the_same_words_in_every_text_and_none_promises_more() {
    const RULE: &str = "The comparison leaves out a result whose stored writer is `Human` or `Agent`; among the others today's store cannot tell the platform's connector from another pack or a machine: that guard is the core's writer admission for a kind (G139), and until it lands a result is believed no further than its writer's class goes.";
    let words = |text: &str| text.replace("//!", " ").replace("///", " ").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let skill = FILES.iter().find(|(path, _)| *path == "skills/ads-comparison/SKILL.md").expect("the skill is shipped").1;
    let texts = [
        ("definitions/kinds.md", crate::DEFINITIONS_TEXT),
        ("skills/ads-comparison/SKILL.md", skill),
        ("PACK.md", crate::PACK_TEXT),
        ("NOTES.md", include_bytes!("../NOTES.md")),
        ("src/forms.rs", include_bytes!("forms.rs")),
        ("src/lib.rs", include_bytes!("lib.rs")),
    ];
    for (path, bytes) in texts {
        let text = words(std::str::from_utf8(bytes).expect("UTF-8"));
        assert!(text.contains(&words(RULE)), "{path} states the rule in its words");
        for promise in ["a pack acting as itself", "writer is the connector", "writer` is the connector", "writer is the platform's connector", "writer` is a pack"] {
            assert!(!text.contains(promise), "{path} promises more than the store holds: {promise:?}");
        }
    }
}

/// A platform as hostile as it comes, or one a connector would write.
fn platform() -> impl Strategy<Value = String> {
    prop_oneof![any::<String>(), "[a-z][a-z0-9 _-]{0,20}"]
}

/// A brief as hostile as it comes, or a hex id, or none.
fn brief() -> impl Strategy<Value = String> {
    prop_oneof![any::<String>(), "[0-9a-fA-F]{63,65}", "[0-9a-f]{64}", Just(String::new())]
}

proptest! {
    /// No writer can store a creative that reads as nothing: over hostile input, the constructor gives a creative
    /// exactly when its value reads back as the same creative, and refuses exactly a platform empty or of two lines
    /// and a brief neither empty nor 64 lower-case hex digits. The hook is any text, newlines too.
    #[test]
    fn a_creative_is_made_only_when_its_value_reads_back_as_written(state in 0usize..4, platform in platform(), brief in brief(), hook in any::<String>()) {
        let state = CreativeState::ALL[state];
        let readable = !platform.is_empty() && !platform.contains('\n') && (brief.is_empty() || (brief.len() == 64 && brief.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))));
        match Creative::new(state, &platform, &brief, &hook) {
            Some(creative) => {
                prop_assert!(readable, "made from {platform:?} {brief:?}");
                prop_assert_eq!((creative.state(), creative.platform(), creative.brief(), creative.hook()), (state, &platform[..], &brief[..], &hook[..]), "it holds what it was made from");
                prop_assert_eq!(Creative::of_value(&creative.to_value()), Some(creative));
            }
            None => prop_assert!(!readable, "refused {platform:?} {brief:?}"),
        }
    }

    /// A value out of the form is no creative: a field missing or renamed, a state not one of the four.
    #[test]
    fn a_value_out_of_the_form_is_no_creative(line in 0usize..4, word in "[a-z]{1,8}") {
        let good = Creative::new(CreativeState::Draft, "stand-in-platform", "", "a hook").expect("readable").to_value();
        let mut lines: Vec<String> = good.lines().map(String::from).collect();
        lines[line] = format!("{word}x: {}", lines[line].split_once(": ").map(|(_, v)| v).unwrap_or(""));
        prop_assert_eq!(Creative::of_value(&lines.join("\n")), None);
        let state = format!("state: {word}z\nplatform: p\nbrief: \nhook: h");
        prop_assert_eq!(Creative::of_value(&state), None);
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 5a6e0ac1e29a6d919b514b4a35bba24c9c6d56595d60b272738231467a97bbe3");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
