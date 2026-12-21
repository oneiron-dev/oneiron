//! Only the Gate decides authority. Generate surfaces from its actual answers, not
//! from the installed packs' declarations or the powers the test asked to give.

use core_gate::core_body::{part_a::pack, part_b::grant};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::rows::scope::Place;
use pack_code_mode::caller_surface::{
    CallerSurface, CatalogVerb, SurfaceError, build_caller_surface,
    build_caller_surface_from_list_verbs, decode_list_verbs,
};
use proofs_host::{Build, LetIn, Vault, done, refused};
use proofs_test_client::forms::{PutArgs, names};
use proofs_test_client::verbs as notes;

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("codemode.caller_surface"), &[b"home"]))
}

fn vault() -> Vault {
    let notes = proofs_test_client::declaration();
    let build = Build::default().with_pack(notes.clone(), proofs_test_client::body());
    let mut vault = Vault::open(build);
    vault.install(&notes);
    vault
}

fn reader(vault: &mut Vault, label: &str) -> LetIn {
    let caller = vault.let_in(label, None);
    vault.give(
        Holder::person(caller.person),
        None,
        &[powers::READ, notes::FIND],
        Reach::At(home()),
    );
    caller
}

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
    assert!(mirror.iter().any(|v| v.opening.is_some()));
    assert!(mirror.iter().any(|v| v.opening.is_none()));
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
fn different_grants_give_different_surfaces_from_the_same_gate() {
    let mut vault = vault();
    let first = reader(&mut vault, "surface-reader-0001");
    let second = reader(&mut vault, "surface-writer-0002");
    vault.give(
        Holder::person(second.person),
        None,
        &[notes::PUT],
        Reach::At(home()),
    );
    let read = surface(&list(&mut vault, first));
    let bytes = list(&mut vault, second);
    let write = surface(&bytes);
    check_note(&read, notes::FIND, true);
    check_note(&write, notes::FIND, true);
    check_note(&read, notes::PUT, false);
    check_note(&write, notes::PUT, true);
    check_note(&write, notes::ARCHIVE, false);

    let mut verbs = decode_list_verbs(&bytes).unwrap();
    let put = verbs.iter().find(|v| v.name == notes::PUT).unwrap();
    assert_eq!(put.owner, proofs_test_client::PACK);
    assert_eq!(put.input, names::PUT_ARGS);
    assert_eq!(put.output, names::PUT_OUTPUT);
    assert_eq!(put.power, notes::PUT);
    assert_eq!(put.effects, [proofs_test_client::EFFECT_NOTE_ROWS]);
    assert!(put.writes && put.granted && put.not_here.is_none());
    verbs.reverse();
    assert_eq!(build_caller_surface(&verbs).unwrap(), write);
    verbs.extend_from_within(..);
    assert_eq!(build_caller_surface(&verbs).unwrap(), write);
}

#[test]
fn a_granted_verb_without_a_body_is_listed_but_not_exposed() {
    let mut vault = vault();
    let caller = reader(&mut vault, "surface-away-0001");
    vault.build = Build::default();
    vault.reopen();
    let bytes = list(&mut vault, caller);
    let verbs: Vec<CatalogVerb> = postcard::from_bytes(&bytes).unwrap();
    let find = verbs.iter().find(|v| v.name == notes::FIND).unwrap();
    assert!(find.granted && find.not_here.is_some());
    let here = surface(&bytes);
    check_note(&here, notes::FIND, false);
    assert!(!here.declarations_dts.contains("namespace notes"));
}

#[test]
fn a_retained_name_gives_no_authority_after_the_write_grant_is_taken_back() {
    let mut vault = vault();
    let caller = reader(&mut vault, "surface-revoked-0001");
    let holder = Holder::person(caller.person);
    vault.give(holder, None, &[notes::PUT], Reach::At(home()));
    let retained = surface(&list(&mut vault, caller));
    check_note(&retained, notes::PUT, true);

    let place = core_vault::log::log_place();
    let shown: grant::Shown = vault.owner(grant::SHOW, &(), place);
    let (write, _) = shown
        .grants
        .iter()
        .find(|(g, _)| g.holder == holder && g.powers.contains(&notes::PUT))
        .unwrap();
    // The postcard input of grant.take_back is a single field: the Grant id.
    let taken = vault.owner_answer(grant::TAKE_BACK, &write.id, place);
    vault.done_or_confirmed(taken, &grant::TAKE_BACK);
    let current = surface(&list(&mut vault, caller));
    check_note(&current, notes::PUT, false);
    check_note(&current, notes::FIND, true);

    let old = retained
        .paths
        .into_iter()
        .find(|n| *n == notes::PUT)
        .unwrap();
    let args = PutArgs {
        text: "no longer allowed".into(),
    };
    let attempt = vault.call_as(&caller.key, old, &args, home());
    assert_eq!(refused(attempt).word.as_str(), "grant.missing_power");
}

#[test]
fn nested_paths_are_ambient_and_bad_segments_or_namespace_conflicts_fail() {
    let mut vault = vault();
    let caller = reader(&mut vault, "surface-nested-0001");
    let verbs = decode_list_verbs(&list(&mut vault, caller)).unwrap();
    let find = verbs.into_iter().find(|v| v.name == notes::FIND).unwrap();
    let one = build_caller_surface(std::slice::from_ref(&find)).unwrap();
    let dts = one
        .declarations_dts
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(
        dts,
        "declare namespace notes { namespace note { function find(input: unknown): Promise<unknown>; } }"
    );
    assert_eq!(one.js_globals.matches("Object.freeze").count(), 2);
    assert!(
        one.js_globals
            .contains("async (input) => globalThis.__callVerb(\"notes.note.find\", input)")
    );

    let mut parent = find.clone();
    parent.name = Name::new("notes.note");
    assert_eq!(
        build_caller_surface(&[find.clone(), parent]),
        Err(SurfaceError::NamespaceCollision(Name::new("notes.note")))
    );
    for bad in ["notes.bad-name.open", "notes.note.1st", "notes.class.open"] {
        let invalid = CatalogVerb {
            name: Name::new(bad),
            ..find.clone()
        };
        assert!(matches!(
            build_caller_surface(&[invalid]),
            Err(SurfaceError::InvalidIdentifier(_))
        ));
    }
}
