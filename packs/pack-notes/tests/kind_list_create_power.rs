//! Listing the kinds available to a note writer needs no separate grant.

mod laboratory;

use core_grant::words::MISSING_POWER;
use core_pack_api::decls::grant::{Holder, Reach, powers, roles};
use laboratory::{Notes, kind};
use pack_notes::forms::{KindNamed, KindSeen, Nothing};
use pack_notes::note_kinds::{Level, SHIPPED_KINDS};
use pack_notes::verbs;

#[test]
fn grant_with_only_notes_create_can_call_kind_list_and_kinds() {
    let mut n = Notes::open();
    let _: KindNamed = n.call(None, verbs::KIND_REGISTER, &kind("brief", Level::Vault));
    let member = n.v.let_in("Bea", None);
    n.v.give(
        Holder::person(member.person),
        None,
        &[verbs::CREATE, powers::READ],
        Reach::At(n.at),
    );

    assert_eq!(SHIPPED_KINDS.len(), 7);
    for verb in [verbs::KIND_LIST, verbs::KINDS] {
        let kinds: Vec<KindSeen> = n.call(Some(member), verb, &Nothing {});
        assert_eq!(kinds.len(), SHIPPED_KINDS.len() + 1);
        for (name, _) in SHIPPED_KINDS {
            assert!(kinds.iter().any(|k| k.shipped && k.kind == name), "{name}");
        }
        assert!(kinds.iter().any(|k| !k.shipped && k.kind == "brief"));
    }
}

#[test]
fn grant_without_notes_create_is_refused_kind_list_and_kinds() {
    let mut n = Notes::open();
    let member = n.v.let_in("Bea", None);
    n.v.give(
        Holder::person(member.person),
        None,
        &[verbs::LIST, powers::READ],
        Reach::At(n.at),
    );

    for verb in [verbs::KIND_LIST, verbs::KINDS] {
        assert_eq!(n.no(Some(member), verb, &Nothing {}), MISSING_POWER);
    }
}

#[test]
fn declaration_validates_and_role_presets_admit_kind_list() {
    let decl = pack_notes::declaration();
    core_pack::validate(&decl).unwrap();
    for verb in [verbs::KIND_LIST, verbs::KINDS] {
        let found = decl.verbs.iter().find(|v| v.name == verb).unwrap();
        assert_eq!(found.power, verbs::CREATE, "{verb}");
    }
    for role in [roles::MEMBER, roles::DELEGATE, roles::ADMIN] {
        let preset = decl
            .words
            .role_presets
            .iter()
            .find(|preset| preset.role == role)
            .unwrap();
        assert!(preset.powers.contains(&verbs::CREATE), "{role}");
        assert!(!preset.powers.contains(&verbs::KIND_LIST), "{role}");
        for power in &preset.powers {
            assert!(
                decl.verbs.iter().any(|v| &v.power == power),
                "{role} dangling preset power {power}"
            );
        }
    }
}
