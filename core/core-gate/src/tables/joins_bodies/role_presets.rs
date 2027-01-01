use super::*;
use crate::tick::TickBudget;
use core_pack_api::RolePreset;

const PACK: Name = Name::new("presetcase");
const COUNT: Name = Name::new("presetcase.count");
const OTHER: Name = Name::new("presetcase.other");
use core_pack::verbs::{INSTALL, SWITCH_OFF};

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let read = |name: Name| {
        VerbDecl::read(
            name,
            Name::new("presetcase.nothing"),
            Name::new("presetcase.number"),
        )
    };
    d.verbs = vec![read(COUNT), read(OTHER)];
    d.words.role_presets = vec![RolePreset {
        role: roles::MEMBER,
        powers: vec![COUNT],
    }];
    d
}

#[test]
fn a_member_calls_the_verb_a_packs_preset_names_while_the_pack_is_in_force_and_only_then() {
    let decl = declaration();
    let body = verbs(decl.pin(), |_| {
        Ok(Answer {
            output: postcard::to_allocvec(&7u32).unwrap(),
            ..Answer::default()
        })
    });
    let mut b = open_with(vec![decl], vec![Arc::new(body)]);
    let (member, key) = b.person("Member");
    b.give(member, Some(roles::MEMBER), &[]);
    let count =
        |b: &mut Bench, name: &str, verb: Name, ms: u64| b.call(key, name, verb, &(), home(), ms);

    assert_eq!(
        word(count(&mut b, "before the install", COUNT, 2_200)),
        crate::words::NO_SUCH_VERB,
        "the pack is not in force yet"
    );

    done(b.call(
        b.owner,
        "hold code until tested",
        crate::core_body::part_a::setting::SET,
        &core_decls::setting::SlotValue {
            key: core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS,
            place: core_setting::SettingPlace::Vault,
            value: core_decls::setting::Value::Bool(true),
        },
        vault(),
        2_900,
    ));
    done(b.call_raw(
        b.owner,
        "install",
        INSTALL,
        declaration().encode(),
        vault(),
        3_000,
    ));
    assert!(
        b.gate.verbs.role_presets().is_empty(),
        "a candidate adds nothing: {:?}",
        b.gate.verbs.role_presets()
    );
    for ms in [3_100, 3_200] {
        let report = b.gate.tick(at(ms), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    assert_eq!(
        b.gate.verbs.role_presets(),
        &[(roles::MEMBER, [COUNT].into())].into(),
        "in force: the preset joins"
    );
    assert_eq!(
        done_as::<u32>(count(&mut b, "in force", COUNT, 3_300)),
        7,
        "the preset's power joined the member's row"
    );
    assert_eq!(
        word(count(&mut b, "not named", OTHER, 3_400)),
        core_grant::words::MISSING_POWER,
        "a verb the preset does not name is not joined"
    );
    assert_eq!(
        b.gate.folded.role_value(),
        &core_grant::default_role_table(),
        "the Setting is what it was"
    );

    done(b.call(b.owner, "switch off", SWITCH_OFF, &PACK, vault(), 3_500));
    assert_eq!(
        word(count(&mut b, "switched off", COUNT, 3_600)),
        crate::words::NO_SUCH_VERB,
        "its verbs do not run"
    );
    assert!(
        b.gate.verbs.role_presets().is_empty(),
        "the preset went with the pack: {:?}",
        b.gate.verbs.role_presets()
    );
}

#[test]
fn a_preset_that_names_another_packs_verb_is_refused_at_the_install() {
    let mut b = notes_vault();
    let mut d = declaration();
    d.words.role_presets[0].powers = vec![NOTES_COUNT];
    let answer = b.call_raw(b.owner, "install", INSTALL, d.encode(), vault(), 2_000);
    let CallAnswer::Refused {
        refusal: refused, ..
    } = answer
    else {
        panic!("expected refusal: {answer:?}")
    };
    assert_eq!(refused.word, core_pack::words::NOT_UNDER_OWN_NAME);
    assert!(
        refused.why.contains(NOTES_COUNT.as_str()),
        "{}",
        refused.why
    );
}
