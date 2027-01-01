//! Only the Gate decides authority. Generate surfaces from its actual answers, not
//! from the installed packs' declarations or the powers the test asked to give.

use core_gate::core_body::part_a::pack;
use super::*;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use pack_code_mode::caller_surface::{
    CallerSurface, build_caller_surface_from_list_verbs, decode_list_verbs,
};
use proofs_host::{LetIn, done, refused};

fn list(vault: &mut Vault, caller: LetIn) -> Vec<u8> {
    let answer = vault.call_as(&caller.key, pack::LIST_VERBS, &pack::Nothing, home());
    done(answer, &pack::LIST_VERBS).0
}

fn surface(bytes: &[u8]) -> CallerSurface {
    let surface = build_caller_surface_from_list_verbs(bytes).unwrap();
    let catalogue: Vec<pack::VerbListed> = postcard::from_bytes(bytes).unwrap();
    let mirror = decode_list_verbs(bytes).unwrap();
    assert_eq!(mirror.len(), catalogue.len());
    for (listed, decoded) in catalogue.iter().zip(&mirror) {
        assert_eq!(decoded.name, listed.name);
        assert_eq!(
            decoded.opening,
            listed.opening.as_ref().map(|o| (o.key.clone(), o.opened))
        );
        assert_eq!(decoded.class, listed.class);
        assert_eq!(decoded.spends, listed.spends);
    }
    // Live `owner_open` keys are retired from `pack.list_verbs`; Grant act powers govern access.
    assert!(mirror.iter().all(|v| v.opening.is_none()));
    assert!(mirror.iter().any(|v| v.class.is_some()));
    assert!(mirror.iter().any(|v| v.class.is_none()));
    assert!(mirror.iter().any(|v| v.spends));
    assert!(mirror.iter().any(|v| !v.spends));
    let mut expected: Vec<_> = catalogue
        .into_iter()
        .filter(|v| v.granted && v.not_here.is_none())
        .map(|v| v.name)
        .collect();
    expected.sort();
    assert_eq!(surface.paths, expected);
    assert!(surface.paths.contains(&pack::LIST_VERBS));
    for name in &surface.paths {
        assert!(surface.js_globals.contains(&format!("\"{name}\"")));
    }
    surface
}

fn check_note(surface: &CallerSurface, name: Name, present: bool) {
    let leaf = name.as_str().rsplit('.').next().unwrap();
    assert_eq!(surface.paths.contains(&name), present);
    assert_eq!(surface.js_globals.contains(name.as_str()), present);
    assert_eq!(
        surface
            .declarations_dts
            .contains(&format!("function {leaf}(")),
        present
    );
}

#[test]
fn cm5_bind_and_defaults_setup_detail_default_is_empty_and_reserved_members_bind() {
    use core_pack_api::decls::setting::Value;
    use core_pack_api::{BodyForm, Declaration, VerbDecl, Version};
    use proofs_host::{Steered, Steps, calling_pack};

    let setup = pack_code_mode::declaration()
        .keys
        .into_iter()
        .find(|key| key.name == pack_code_mode::keys::SETUP_DETAIL)
        .unwrap();
    assert_eq!(setup.default, Value::Map(Default::default()));

    // The core supplies memory.delete. Install a one-verb fixture for the export listing.
    const EXPORT: Name = Name::new("artifacts.export");
    let mut artifacts = Declaration::new(Name::new("artifacts"), Version::new(0, 1, 0));
    artifacts.body = BodyForm::Compiled;
    artifacts.verbs.push(VerbDecl::read(
        EXPORT,
        Name::new("artifacts.form.version_asked"),
        Name::new("artifacts.form.uploaded"),
    ));
    let body = Steered::pinned(
        artifacts.pin(),
        calling_pack::calling_any([]).1,
        Steps::default(),
    );
    let mut vault = Vault::open(Build::default().with_pack(artifacts.clone(), body));
    vault.install(&artifacts);
    let caller = vault.let_in("surface-exports-0001", None);
    vault.give(
        Holder::person(caller.person),
        None,
        &[powers::READ, powers::DELETE, EXPORT],
        Reach::At(home()),
    );
    let surface = build_caller_surface_from_list_verbs(&list(&mut vault, caller)).unwrap();
    for name in [Name::new("memory.delete"), EXPORT] {
        assert!(surface.paths.contains(&name));
        assert!(surface.js_globals.contains(&format!("\"{name}\"")));
    }
}

#[test]
fn a_retained_name_gives_no_authority_after_the_write_grant_is_taken_back() {
    let (mut vault, _) = scripted();
    let caller = vault.let_in("surface-revoked-0001", None);
    let holder = Holder::person(caller.person);
    vault.give(holder, None, &[powers::READ, notes::FIND], Reach::At(home()));
    let write = vault.grant(holder, None, &[notes::PUT], Reach::At(home()));
    let retained = surface(&list(&mut vault, caller));
    check_note(&retained, notes::PUT, true);

    vault.take_back(write);
    let current = surface(&list(&mut vault, caller));
    check_note(&current, notes::PUT, false);
    check_note(&current, notes::FIND, true);

    let old = retained.paths.into_iter().find(|n| *n == notes::PUT).unwrap();
    let args = PutArgs {
        text: "no longer allowed".into(),
    };
    let attempt = vault.call_as(&caller.key, old, &args, home());
    assert_eq!(refused(attempt).word.as_str(), "grant.missing_power");
}
