use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::scope::Place;
use pack_themes::{forms::*, verbs::*, words};
use proofs_host::{Build, Vault, decode, done, refused};
use std::collections::BTreeMap;

pub fn id(tag: &str) -> Id {
    Id::of(Purpose::new("themes.tests"), &[tag.as_bytes()])
}

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub fn elsewhere() -> Place {
    Place::whole_world(id("elsewhere"))
}

pub fn vault() -> Vault {
    let decl = pack_themes::declaration();
    let mut vault = Vault::open(Build::default().with_pack(decl.clone(), pack_themes::body()));
    vault.install(&decl);
    vault
}

fn look(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|&(k, v)| (k.into(), v.into())).collect()
}

fn spec(name: &str, pairs: &[(&str, &str)], style: Option<&str>) -> RegisterArgs {
    RegisterArgs {
        name: name.into(),
        look: look(pairs),
        style: style.map(str::to_owned),
    }
}

pub fn register(v: &mut Vault, name: &str, pairs: &[(&str, &str)], style: Option<&str>) -> Id {
    let out: RegisterOutput = v.owner(REGISTER, &spec(name, pairs, style), home());
    out.theme
}

pub fn wear(v: &mut Vault, verb: Name, theme: Id) {
    let out: WearOutput = v.owner(verb, &ThemeRefArgs { theme }, home());
    assert_eq!(out.theme, theme);
}

pub fn take_off(v: &mut Vault, verb: Name, theme: Id) -> bool {
    let args = TakeOffArgs { theme: Some(theme) };
    let out: TakeOffOutput = v.owner(verb, &args, home());
    assert_eq!(out.theme, args.theme);
    out.taken_off
}

pub fn worn(v: &mut Vault) -> WornOutput {
    v.owner(WORN, &EmptyArgs {}, home())
}

fn list(v: &mut Vault) -> Vec<ThemeRow> {
    v.owner::<_, ListOutput>(LIST, &EmptyArgs {}, home()).themes
}

#[test]
fn personal_look_overrides_the_place_and_stock_resets_it() {
    let mut v = vault();
    let initial = worn(&mut v);
    let stock = stock_theme_id();
    assert_eq!(
        initial.layers,
        [WornLayer {
            theme: stock_theme_row(),
            place: None,
            person: None
        }]
    );
    assert_eq!(initial.place, Some(home()));
    assert_eq!(initial.person, Some(v.owner_person().0));
    assert!(initial.look.is_empty() && initial.faces.is_empty() && initial.spares.is_empty());
    assert_eq!(list(&mut v), [stock_theme_row()]);

    let palette = [("canvas", "#0b1020"), ("ink", "#eef2f7"), ("radius", "8px")];
    let ocean = register(&mut v, " Ocean ", &palette, Some(" deep blue sea "));
    let moss = register(
        &mut v,
        "Moss",
        &[("canvas", "#132018"), ("accent", "#6ec48c")],
        Some(" "),
    );
    let themes = list(&mut v);
    let names: Vec<_> = themes.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["default", "Ocean", "Moss"]);
    assert_eq!(themes[1].style.as_deref(), Some("deep blue sea"));
    assert_eq!(themes[2].style, None);
    wear(&mut v, PLACE_WEAR, ocean);
    let base = worn(&mut v);
    assert_eq!(base.layers.len(), 2);
    assert_eq!(base.layers[0], initial.layers[0]);
    let layer = &base.layers[1];
    assert_eq!(
        (layer.theme.theme, layer.place, layer.person),
        (ocean, Some(home()), None)
    );
    assert_eq!(base.look, look(&palette));
    v.reopen();
    assert_eq!(list(&mut v), themes);
    assert_eq!(worn(&mut v), base);

    wear(&mut v, WEAR, moss);
    let personal = worn(&mut v);
    assert_eq!(personal.layers.len(), 3);
    assert_eq!(personal.layers[2].theme.theme, moss);
    assert_eq!(personal.layers[2].person, initial.person);
    assert_eq!(
        personal.look,
        look(&[
            ("accent", "#6ec48c"),
            ("canvas", "#132018"),
            ("ink", "#eef2f7"),
            ("radius", "8px")
        ])
    );
    assert!(!take_off(&mut v, TAKE_OFF, ocean));
    assert_eq!(worn(&mut v), personal);

    wear(&mut v, WEAR, stock);
    let reset = worn(&mut v);
    assert_eq!(reset.layers.len(), 3);
    assert!(reset.layers[2].theme.stock && reset.look.is_empty());
    assert!(take_off(&mut v, TAKE_OFF, stock));
    assert_eq!(worn(&mut v), base);
    assert!(take_off(&mut v, PLACE_TAKE_OFF, ocean));
    assert_eq!(worn(&mut v), initial);
}

#[test]
fn withdrawal_hides_the_layer_until_restore() {
    let mut v = vault();
    let stock = ThemeRefArgs {
        theme: stock_theme_id(),
    };
    assert_eq!(
        refused(v.owner_answer(WITHDRAW, &stock, home())).word,
        words::STOCK_LOCKED
    );
    assert!(
        !v.owner::<_, RestoreOutput>(RESTORE, &stock, home())
            .restored
    );
    let theme = register(&mut v, "Ocean", &[("canvas", "#0b1020")], None);
    let args = ThemeRefArgs { theme };
    let initial = worn(&mut v);
    wear(&mut v, PLACE_WEAR, theme);
    let before = (list(&mut v), worn(&mut v));
    for _ in 0..2 {
        assert!(
            v.owner::<_, WithdrawOutput>(WITHDRAW, &args, home())
                .withdrawn
        );
    }
    assert_eq!(list(&mut v), [stock_theme_row()]);
    assert_eq!(worn(&mut v), initial);
    assert_eq!(
        refused(v.owner_answer(WEAR, &args, home())).word,
        words::THEME_WITHDRAWN
    );
    assert!(
        v.owner::<_, ReadOutput>(READ, &args, home())
            .theme
            .withdrawn
    );
    for expected in [true, false] {
        assert_eq!(
            v.owner::<_, RestoreOutput>(RESTORE, &args, home()).restored,
            expected
        );
    }
    assert_eq!((list(&mut v), worn(&mut v)), before);
}

#[test]
fn member_isolation_personal_preferences_and_cross_place_boundaries() {
    let mut v = vault();
    let alice = v.let_in("Alice", Some(home()));
    let bob = v.let_in("Bob", Some(elsewhere()));
    let theme = register(&mut v, "House", &[("canvas", "#101820")], None);
    let house = ThemeRefArgs { theme };
    wear(&mut v, PLACE_WEAR, theme);
    let owner = worn(&mut v);
    refused(v.call_as(&alice.key, PLACE_WEAR, &house, home()));
    refused(v.call_as(&alice.key, PLACE_TAKE_OFF, &TakeOffArgs::default(), home()));

    let args = spec("Meadow", &[("accent", "#34c759")], None);
    let RegisterOutput { theme } = v.done_by(Some(alice.key), REGISTER, &args, home());
    let meadow = ThemeRefArgs { theme };
    let _: WearOutput = v.done_by(Some(alice.key), WEAR, &meadow, home());
    let personal: WornOutput = v.done_by(Some(alice.key), WORN, &EmptyArgs {}, home());
    assert_eq!(personal.layers.len(), 3);
    assert_eq!(personal.layers[2].person, Some(alice.person.0));
    assert_eq!(personal.look["accent"], "#34c759");
    assert_eq!(owner.layers.len(), 2);
    assert!(!owner.look.contains_key("accent"));
    assert_eq!(worn(&mut v), owner);

    let add = AvatarAddArgs {
        theme,
        who: Some(alice.person.0),
        face: Some(Face::Index(1)),
        label: None,
    };
    let AvatarAddOutput { avatar } = v.owner(AVATAR_ADD, &add, home());
    let pick = AvatarPickArgs {
        theme,
        who: alice.person.0,
        avatar,
    };
    let _: AvatarPickOutput = v.done_by(Some(alice.key), AVATAR_PICK, &pick, home());

    v.give(
        Holder::person(alice.person),
        None,
        &[PLACE_WEAR],
        Reach::At(home()),
    );
    let _: WearOutput = v.done_by(Some(alice.key), PLACE_WEAR, &meadow, home());
    assert_eq!(worn(&mut v).layers[1].theme.theme, theme);

    refused(v.call_as(&bob.key, LIST, &EmptyArgs {}, home()));
    let listed: ListOutput = v.done_by(Some(bob.key), LIST, &EmptyArgs {}, elsewhere());
    assert_eq!(listed.themes, [stock_theme_row()]);
    let isolated: WornOutput = v.done_by(Some(bob.key), WORN, &EmptyArgs {}, elsewhere());
    assert_eq!(isolated.layers.len(), 1);
    assert!(isolated.look.is_empty());
    for verb in [READ, WITHDRAW, RESTORE] {
        let refusal = refused(v.call_as(&bob.key, verb, &house, elsewhere()));
        assert_eq!(refusal.word, words::NO_SUCH_THEME);
    }
}

#[test]
fn invalid_inputs_and_capabilities() {
    let mut v = vault();
    for (name, fields, word) in [
        ("   ", &[][..], words::BAD_NAME),
        ("default", &[], words::BAD_NAME),
        (
            "Injected",
            &[("canvas", "url(https://example.com/a)")],
            words::BAD_LOOK,
        ),
    ] {
        let args = spec(name, fields, None);
        assert_eq!(refused(v.owner_answer(REGISTER, &args, home())).word, word);
    }
    let missing = ThemeRefArgs {
        theme: id("missing"),
    };
    assert_eq!(
        refused(v.owner_answer(WEAR, &missing, home())).word,
        words::NO_SUCH_THEME
    );
    for verb in [CAN_PAINT, CAN_DRAFT] {
        let out: AbleOutput = v.owner(verb, &EmptyArgs {}, home());
        assert!(!out.able && out.offers.is_empty() && out.unable.is_empty());
    }
}

#[test]
fn write_answers_never_carry_user_content_words() {
    let mut v = vault();
    let name = "DistinctiveThemeNameXYZ";
    let style = "DistinctiveStyleNotesXYZ";
    let label = "DistinctiveAvatarLabelXYZ";
    let args = spec(name, &[("canvas", "#123456")], Some(style));
    let (reg, _) = done(v.owner_answer(REGISTER, &args, home()), &REGISTER);
    let RegisterOutput { theme } = decode(&reg);
    let add = AvatarAddArgs {
        theme,
        who: None,
        face: Some(Face::Index(1)),
        label: Some(label.into()),
    };
    let (avatar, _) = done(v.owner_answer(AVATAR_ADD, &add, home()), &AVATAR_ADD);
    for bytes in [reg, avatar] {
        for text in [name, style, label, "#123456"] {
            assert!(
                !bytes
                    .windows(text.len())
                    .any(|part| part == text.as_bytes())
            );
        }
    }
}
