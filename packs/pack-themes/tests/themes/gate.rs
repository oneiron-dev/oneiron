//! Core theme lifecycle, layered folding, withdrawal/restoration, reopen persistence,
//! capability checks, and cross-place/member isolation through the real Gate.

use core_gate::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::scope::Place;
use core_secret::KeyHandle;
use pack_themes::forms::{
    AbleOutput, AvatarAddArgs, EmptyArgs, ListOutput, ReadOutput, RegisterArgs, RegisterOutput,
    RestoreOutput, TakeOffArgs, TakeOffOutput, ThemeRefArgs, WearOutput, WithdrawOutput,
    WornOutput, stock_theme_id,
};
use pack_themes::{verbs, words};
use proofs_host::{Build, Vault, done, refused};
use std::collections::BTreeMap;

pub(crate) fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("themes.tests"), &[b"home"]))
}

pub(crate) fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("themes.tests"), &[b"elsewhere"]))
}

pub(crate) fn vault() -> Vault {
    let decl = pack_themes::declaration();
    let mut vault = Vault::open(Build::default().with_pack(decl.clone(), pack_themes::body()));
    vault.install(&decl);
    vault
}

pub(crate) fn call_as<T: serde::Serialize>(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    verb: Name,
    args: &T,
    place: Place,
) -> CallAnswer {
    vault.call(
        who,
        verb,
        ActInput {
            args: postcard::to_allocvec(args).expect("plain data"),
            ..ActInput::default()
        },
        place,
    )
}

pub(crate) fn register(
    vault: &mut Vault,
    name: &str,
    look: &[(&str, &str)],
    style: Option<&str>,
    place: Place,
) -> Id {
    let out: RegisterOutput = vault.owner(
        verbs::REGISTER,
        &RegisterArgs {
            name: name.to_string(),
            look: look
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
            style: style.map(str::to_string),
        },
        place,
    );
    out.theme
}

#[test]
fn fresh_vault_wears_stock_default_and_lists_it() {
    let mut vault = vault();

    let worn: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn.layers.len(), 1);
    assert_eq!(worn.layers[0].theme.theme, stock_theme_id());
    assert_eq!(worn.layers[0].theme.name, "default");
    assert!(worn.layers[0].theme.stock);
    assert_eq!(worn.layers[0].place, None);
    assert_eq!(worn.layers[0].person, None);
    assert!(worn.look.is_empty());
    assert!(worn.faces.is_empty());
    assert!(worn.spares.is_empty());
    assert_eq!(worn.place, Some(home()));
    assert!(worn.person.is_some());

    let listed: ListOutput = vault.owner(verbs::LIST, &EmptyArgs {}, home());
    assert_eq!(listed.themes.len(), 1);
    assert_eq!(listed.themes[0].theme, stock_theme_id());
    assert!(listed.themes[0].stock);
}

#[test]
fn register_list_place_wear_person_wear_fold_and_take_off() {
    let mut vault = vault();

    let ocean = register(
        &mut vault,
        "Ocean",
        &[("canvas", "#0b1020"), ("ink", "#eef2f7"), ("radius", "8px")],
        Some("deep blue sea"),
        home(),
    );
    let moss = register(
        &mut vault,
        "Moss",
        &[("canvas", "#132018"), ("accent", "#6ec48c")],
        None,
        home(),
    );

    let listed: ListOutput = vault.owner(verbs::LIST, &EmptyArgs {}, home());
    let names: Vec<&str> = listed.themes.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["default", "Ocean", "Moss"]);
    assert_eq!(listed.themes[1].style.as_deref(), Some("deep blue sea"));
    assert_eq!(listed.themes[2].style, None);

    // Place wears Ocean.
    let pw: WearOutput = vault.owner(verbs::PLACE_WEAR, &ThemeRefArgs { theme: ocean }, home());
    assert_eq!(pw.theme, ocean);

    let worn: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn.layers.len(), 2);
    assert_eq!(worn.layers[0].theme.theme, stock_theme_id());
    assert_eq!(worn.layers[1].theme.theme, ocean);
    assert_eq!(worn.layers[1].place, Some(home()));
    assert_eq!(worn.layers[1].person, None);
    assert_eq!(worn.look["canvas"], "#0b1020");
    assert_eq!(worn.look["ink"], "#eef2f7");
    assert_eq!(worn.look["radius"], "8px");

    // Person wears Moss on top of Ocean: Moss overrides `canvas` and adds `accent`, inherits `ink` & `radius`.
    let w: WearOutput = vault.owner(verbs::WEAR, &ThemeRefArgs { theme: moss }, home());
    assert_eq!(w.theme, moss);

    let worn: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn.layers.len(), 3);
    assert_eq!(worn.layers[2].theme.theme, moss);
    assert!(worn.layers[2].person.is_some());
    assert_eq!(
        worn.look,
        BTreeMap::from([
            ("accent".to_string(), "#6ec48c".to_string()),
            ("canvas".to_string(), "#132018".to_string()),
            ("ink".to_string(), "#eef2f7".to_string()),
            ("radius".to_string(), "8px".to_string()),
        ])
    );

    // Taking off a non-worn theme is a safe no-op.
    let noop: TakeOffOutput =
        vault.owner(verbs::TAKE_OFF, &TakeOffArgs { theme: Some(ocean) }, home());
    assert!(!noop.taken_off);

    // Explicitly wearing stock personally resets folded look to stock empty.
    let _: WearOutput = vault.owner(
        verbs::WEAR,
        &ThemeRefArgs {
            theme: stock_theme_id(),
        },
        home(),
    );
    let reset: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(reset.layers.len(), 3);
    assert!(reset.layers[2].theme.stock);
    assert!(reset.look.is_empty());

    // Taking off personal layer reveals Ocean again.
    let off: TakeOffOutput = vault.owner(
        verbs::TAKE_OFF,
        &TakeOffArgs {
            theme: Some(stock_theme_id()),
        },
        home(),
    );
    assert!(off.taken_off);
    let after_person_off: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(after_person_off.layers.len(), 2);
    assert_eq!(after_person_off.look["canvas"], "#0b1020");

    // Taking off place layer returns to stock default.
    let place_off: TakeOffOutput = vault.owner(
        verbs::PLACE_TAKE_OFF,
        &TakeOffArgs { theme: Some(ocean) },
        home(),
    );
    assert!(place_off.taken_off);
    let after_place_off: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(after_place_off.layers.len(), 1);
    assert!(after_place_off.look.is_empty());
}

#[test]
fn withdraw_and_restore_toggle_visibility_and_lock_stock_theme() {
    let mut vault = vault();

    // Stock theme cannot be withdrawn.
    let err = refused(vault.owner_answer(
        verbs::WITHDRAW,
        &ThemeRefArgs {
            theme: stock_theme_id(),
        },
        home(),
    ));
    assert_eq!(err.word, words::STOCK_LOCKED);

    let ocean = register(&mut vault, "Ocean", &[("canvas", "#0b1020")], None, home());
    let _: WearOutput = vault.owner(verbs::PLACE_WEAR, &ThemeRefArgs { theme: ocean }, home());

    // Withdraw Ocean: hidden from list and worn layers, cannot be worn anew, still readable with withdrawn=true.
    let wd: WithdrawOutput = vault.owner(verbs::WITHDRAW, &ThemeRefArgs { theme: ocean }, home());
    assert!(wd.withdrawn);

    let listed: ListOutput = vault.owner(verbs::LIST, &EmptyArgs {}, home());
    assert_eq!(
        listed.themes.len(),
        1,
        "withdrawn theme is excluded from themes.list"
    );

    let worn: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(
        worn.layers.len(),
        1,
        "withdrawn theme is skipped in themes.worn"
    );
    assert!(worn.look.is_empty());

    let wear_err = refused(vault.owner_answer(verbs::WEAR, &ThemeRefArgs { theme: ocean }, home()));
    assert_eq!(wear_err.word, words::THEME_WITHDRAWN);

    let read_wd: ReadOutput = vault.owner(verbs::READ, &ThemeRefArgs { theme: ocean }, home());
    assert!(read_wd.theme.withdrawn);

    // Restore Ocean: reappears in list and active worn layers automatically.
    let rs: RestoreOutput = vault.owner(verbs::RESTORE, &ThemeRefArgs { theme: ocean }, home());
    assert!(rs.restored);
    let rs_again: RestoreOutput =
        vault.owner(verbs::RESTORE, &ThemeRefArgs { theme: ocean }, home());
    assert!(!rs_again.restored, "second restore is idempotent");

    let listed_after: ListOutput = vault.owner(verbs::LIST, &EmptyArgs {}, home());
    assert_eq!(listed_after.themes.len(), 2);
    let worn_after: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn_after.layers.len(), 2);
    assert_eq!(worn_after.look["canvas"], "#0b1020");
}

#[test]
fn close_and_reopen_preserves_themes_and_worn_layers() {
    let mut vault = vault();
    let cabin = register(
        &mut vault,
        "Cabin",
        &[("canvas", "#1c1613"), ("ink", "#f4ede4")],
        Some("warm wood"),
        home(),
    );
    let _: WearOutput = vault.owner(verbs::PLACE_WEAR, &ThemeRefArgs { theme: cabin }, home());

    vault.reopen();

    let listed: ListOutput = vault.owner(verbs::LIST, &EmptyArgs {}, home());
    assert_eq!(listed.themes.len(), 2);
    assert_eq!(listed.themes[1].name, "Cabin");
    assert_eq!(listed.themes[1].style.as_deref(), Some("warm wood"));

    let worn: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(worn.layers.len(), 2);
    assert_eq!(worn.layers[1].theme.theme, cabin);
    assert_eq!(worn.look["canvas"], "#1c1613");
}

#[test]
fn member_isolation_personal_preferences_and_cross_place_boundaries() {
    let mut vault = vault();
    let alice = vault.let_in("Alice", Some(home()));
    let bob = vault.let_in("Bob", Some(elsewhere()));

    let house = register(&mut vault, "House", &[("canvas", "#101820")], None, home());
    let _: WearOutput = vault.owner(verbs::PLACE_WEAR, &ThemeRefArgs { theme: house }, home());

    // Alice (member at home) cannot set place-wide theme without a grant.
    refused(call_as(
        &mut vault,
        Some(alice.key),
        verbs::PLACE_WEAR,
        &ThemeRefArgs { theme: house },
        home(),
    ));

    // Alice CAN register and personally wear her own theme without affecting Owner's worn layers.
    let alice_reg: RegisterOutput = vault.done_by(
        Some(alice.key),
        verbs::REGISTER,
        &RegisterArgs {
            name: "Alice Meadow".to_string(),
            look: BTreeMap::from([("accent".to_string(), "#34c759".to_string())]),
            style: None,
        },
        home(),
    );
    let _: WearOutput = vault.done_by(
        Some(alice.key),
        verbs::WEAR,
        &ThemeRefArgs {
            theme: alice_reg.theme,
        },
        home(),
    );
    let alice_worn: WornOutput = vault.done_by(Some(alice.key), verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(alice_worn.layers.len(), 3);
    assert_eq!(alice_worn.layers[2].person, Some(alice.person.0));
    assert_eq!(alice_worn.look["accent"], "#34c759");

    let owner_worn: WornOutput = vault.owner(verbs::WORN, &EmptyArgs {}, home());
    assert_eq!(
        owner_worn.layers.len(),
        2,
        "Alice's personal wear does not affect Owner"
    );
    assert!(!owner_worn.look.contains_key("accent"));

    // Once Owner explicitly grants `themes.place.wear`, Alice can switch the place theme.
    vault.give(
        Holder::person(alice.person),
        None,
        &[verbs::PLACE_WEAR],
        Reach::At(home()),
    );
    let _: WearOutput = vault.done_by(
        Some(alice.key),
        verbs::PLACE_WEAR,
        &ThemeRefArgs {
            theme: alice_reg.theme,
        },
        home(),
    );

    // Bob (member at elsewhere) cannot call at home, and at elsewhere sees NOTHING from home.
    refused(call_as(
        &mut vault,
        Some(bob.key),
        verbs::LIST,
        &EmptyArgs {},
        home(),
    ));
    let bob_list: ListOutput =
        vault.done_by(Some(bob.key), verbs::LIST, &EmptyArgs {}, elsewhere());
    assert_eq!(bob_list.themes.len(), 1);
    assert_eq!(bob_list.themes[0].theme, stock_theme_id());

    let bob_worn: WornOutput =
        vault.done_by(Some(bob.key), verbs::WORN, &EmptyArgs {}, elsewhere());
    assert_eq!(bob_worn.layers.len(), 1);
    assert!(bob_worn.look.is_empty());

    let bob_read = refused(call_as(
        &mut vault,
        Some(bob.key),
        verbs::READ,
        &ThemeRefArgs { theme: house },
        elsewhere(),
    ));
    assert_eq!(bob_read.word, words::NO_SUCH_THEME);

    let bob_withdraw = refused(call_as(
        &mut vault,
        Some(bob.key),
        verbs::WITHDRAW,
        &ThemeRefArgs { theme: house },
        elsewhere(),
    ));
    assert_eq!(bob_withdraw.word, words::NO_SUCH_THEME);
}

#[test]
fn invalid_inputs_and_capability_reads_behave_cleanly() {
    let mut vault = vault();

    let empty_name = refused(vault.owner_answer(
        verbs::REGISTER,
        &RegisterArgs {
            name: "   ".to_string(),
            look: BTreeMap::new(),
            style: None,
        },
        home(),
    ));
    assert_eq!(empty_name.word, words::BAD_NAME);

    let stock_collision = refused(vault.owner_answer(
        verbs::REGISTER,
        &RegisterArgs {
            name: "default".to_string(),
            look: BTreeMap::new(),
            style: None,
        },
        home(),
    ));
    assert_eq!(stock_collision.word, words::BAD_NAME);

    let bad_look = refused(vault.owner_answer(
        verbs::REGISTER,
        &RegisterArgs {
            name: "Injected".to_string(),
            look: BTreeMap::from([(
                "canvas".to_string(),
                "url(https://example.com/a)".to_string(),
            )]),
            style: None,
        },
        home(),
    ));
    assert_eq!(bad_look.word, words::BAD_LOOK);

    let missing = Id::of(Purpose::new("themes.tests"), &[b"does-not-exist"]);
    let missing_err =
        refused(vault.owner_answer(verbs::WEAR, &ThemeRefArgs { theme: missing }, home()));
    assert_eq!(missing_err.word, words::NO_SUCH_THEME);

    let can_paint: AbleOutput = vault.owner(verbs::CAN_PAINT, &EmptyArgs {}, home());
    assert_eq!(can_paint, AbleOutput::default());
    assert!(!can_paint.able);

    let can_draft: AbleOutput = vault.owner(verbs::CAN_DRAFT, &EmptyArgs {}, home());
    assert_eq!(can_draft, AbleOutput::default());
    assert!(!can_draft.able);
}

#[test]
fn write_answers_never_carry_user_content_words() {
    let mut vault = vault();
    let secret_name = "DistinctiveThemeNameXYZ";
    let secret_style = "DistinctiveStyleNotesXYZ";
    let secret_label = "DistinctiveAvatarLabelXYZ";

    let reg_answer = vault.owner_answer(
        verbs::REGISTER,
        &RegisterArgs {
            name: secret_name.to_string(),
            look: BTreeMap::from([("canvas".to_string(), "#123456".to_string())]),
            style: Some(secret_style.to_string()),
        },
        home(),
    );
    let (reg_bytes, _) = done(reg_answer, &verbs::REGISTER);
    assert!(
        !reg_bytes
            .windows(secret_name.len())
            .any(|w| w == secret_name.as_bytes())
    );
    assert!(
        !reg_bytes
            .windows(secret_style.len())
            .any(|w| w == secret_style.as_bytes())
    );
    let reg_out: RegisterOutput = proofs_host::decode(&reg_bytes);

    let add_answer = vault.owner_answer(
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: reg_out.theme,
            who: None,
            face: Some(pack_themes::forms::Face::Index(1)),
            label: Some(secret_label.to_string()),
        },
        home(),
    );
    let (add_bytes, _) = done(add_answer, &verbs::AVATAR_ADD);
    assert!(
        !add_bytes
            .windows(secret_label.len())
            .any(|w| w == secret_label.as_bytes())
    );
}
