//! A pack's role presets join the role table in force (`core_pack_api::RolePreset`: "these powers of its own join
//! the role's row"), through the real Gate on a rooted vault. A member is a person the Owner gave the role `member`
//! and no power by name; the pack is installed by the Owner and brought into force by the tick, nothing by hand.

use super::*;
use crate::tick::TickBudget;
use core_pack_api::RolePreset;

const PACK: Name = Name::new("presetcase");
const COUNT: Name = Name::new("presetcase.count");
const OTHER: Name = Name::new("presetcase.other");
const INSTALL: Name = Name::new("pack.install");

/// A pack with two read verbs; its preset gives the role `member` the first.
fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let read = |name: Name| VerbDecl::read(name, Name::new("presetcase.nothing"), Name::new("presetcase.number"));
    d.verbs = vec![read(COUNT), read(OTHER)];
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![COUNT] }];
    d
}

struct Body(Declaration);

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Ok(Answer { output: postcard::to_allocvec(&7u32).expect("a number encodes"), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn refusal(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("the act was not refused: {other:?}"),
    }
}

/// The promise: a member calls a verb of an installed pack that its preset names, holding no Grant that names the
/// verb. The doors around it: the same call is refused before the pack is in force and after it is switched off;
/// a verb of the same pack that the preset does not name stays refused for a missing power; and the Setting itself
/// is not changed by the install.
#[test]
fn a_member_calls_the_verb_a_packs_preset_names_while_the_pack_is_in_force_and_only_then() {
    let mut b = open_with(vec![declaration()], vec![Arc::new(Body(declaration()))]);
    let (member, key) = b.person("Member", 2_000);
    b.give("the member's role", Holder::person(member), Some(roles::MEMBER), &[], 2_100);
    let count = |b: &mut Bench, name: &str, verb: Name, ms: u64| b.call(key, name, verb, &(), home(), ms);

    assert_eq!(word(count(&mut b, "before the install", COUNT, 2_200)), crate::words::NO_SUCH_VERB, "the pack is not in force yet");
    // The doors before the verdict need code held: the Owner turns Pack's hold on (it is off by default).
    done(b.call(b.owner, "hold code until tested", Name::new("setting.set"), &core_decls::setting::SlotValue { key: core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Bool(true) }, vault(), 2_900));
    done(b.call_raw(b.owner, "install", INSTALL, declaration().encode(), vault(), 3_000));
    assert!(b.gate.verbs.role_presets().is_empty(), "a candidate adds nothing: {:?}", b.gate.verbs.role_presets());
    for ms in [3_100, 3_200] {
        let report = b.gate.tick(at(ms), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    assert_eq!(b.gate.verbs.role_presets(), &[(roles::MEMBER, [COUNT].into())].into(), "in force: the preset joins");
    assert_eq!(done_as::<u32>(count(&mut b, "in force", COUNT, 3_300)), 7, "the preset's power joined the member's row");
    assert_eq!(word(count(&mut b, "not named", OTHER, 3_400)), core_grant::words::MISSING_POWER, "a verb the preset does not name is not joined");
    assert_eq!(b.gate.folded.role_value(), &core_grant::default_role_table(), "the Setting is what it was");

    done(b.call(b.owner, "switch off", Name::new("pack.switch_off"), &PACK, vault(), 3_500));
    assert_eq!(word(count(&mut b, "switched off", COUNT, 3_600)), crate::words::NO_SUCH_VERB, "its verbs do not run");
    assert!(b.gate.verbs.role_presets().is_empty(), "the preset went with the pack: {:?}", b.gate.verbs.role_presets());
}

/// The door: a preset that names another pack's verb is refused at the install, and the refusal names the power.
#[test]
fn a_preset_that_names_another_packs_verb_is_refused_at_the_install() {
    let mut b = open_with(vec![notes()], vec![Arc::new(NotesBody)]);
    let mut d = declaration();
    d.words.role_presets[0].powers = vec![NOTES_COUNT];
    let refused = refusal(b.call_raw(b.owner, "install", INSTALL, d.encode(), vault(), 2_000));
    assert_eq!(refused.word, core_pack::words::NOT_UNDER_OWN_NAME);
    assert!(refused.why.contains(NOTES_COUNT.as_str()), "{}", refused.why);
}

/// The door of a preset is a power's door, at the judgement: a pack whose guarded verb declares the power of an
/// unguarded sibling that the preset names. The install is taken (two verbs under one power is a declaration a
/// pack may make) and the power does not join: the member is refused BOTH verbs for the missing power, and a Grant
/// of the Owner's that names the power is the way to either.
#[test]
fn a_guarded_verb_under_the_power_a_preset_names_keeps_that_power_from_the_member() {
    const SEND: Name = Name::new("presetcase.send");
    const LEAVES: Name = Name::new("presetcase.leaves");
    let mut d = declaration();
    d.effects = vec![core_pack_api::EffectDecl { name: LEAVES, guarded: true }];
    let send = VerbDecl::write(SEND, Name::new("presetcase.nothing"), Name::new("presetcase.number"), core_checkin::classes::OUTBOUND_SEND, core_pack_api::Undo::OneWay, &[LEAVES]);
    d.verbs.push(VerbDecl { power: COUNT, ..send });
    let mut b = open_with(vec![d.clone()], vec![Arc::new(Body(d.clone()))]);
    let (member, key) = b.person("Member", 2_000);
    b.give("the member's role", Holder::person(member), Some(roles::MEMBER), &[], 2_100);
    done(b.call_raw(b.owner, "install", INSTALL, d.encode(), vault(), 3_000));
    for ms in [3_100, 3_200] {
        let report = b.gate.tick(at(ms), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    assert!(b.gate.verbs.role_presets().is_empty(), "a power a guarded verb is under joins no row: {:?}", b.gate.verbs.role_presets());
    for (name, verb) in [("the read", COUNT), ("the guarded send", SEND)] {
        assert_eq!(word(b.call(key, name, verb, &(), home(), 3_300)), core_grant::words::MISSING_POWER, "{name}");
    }
}
