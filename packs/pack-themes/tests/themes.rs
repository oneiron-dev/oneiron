//! Themes in a real, rooted vault through the Gate: who may change one, who dresses a place, where one is found, how
//! large it may be, and what an erase reaches. How layers lie over each other is asked at the door an app stands at
//! (`hosts/home/tests/a_vault_registers_themes_and_wears_them_in_layers.rs`).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_themes::forms::{
    AvatarAddArgs, AvatarPickArgs, AvatarRef, Face, Nothing, RegisterArgs, ReviseArgs, ThemeList,
    ThemeRef, ThemeSeen, Worn,
};
use pack_themes::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, KeyHandle, Vault, log_place, refused};

/// The word of a call whose caller holds no power for it: the Gate's, before any body runs.
const NO_POWER: Name = Name::new("grant.missing_power");

/// The program with this pack linked.
fn with_themes() -> Build {
    Build::default().with_pack(declaration(), body())
}

fn vault() -> Vault {
    let mut vault = Vault::open(with_themes());
    vault.install(&declaration());
    vault
}

/// A World beside the vault's own place.
fn garden() -> Place {
    Place::whole_world(Id::of(Purpose::new("themes.tests"), &[b"garden"]))
}

fn theme(name: &str, (key, value): (&str, &str), style: &str) -> RegisterArgs {
    RegisterArgs {
        name: name.to_owned(),
        look: [(key.to_owned(), value.to_owned())].into(),
        style: style.to_owned(),
    }
}

/// A theme of this name registered at `place`, by the Owner (`None`) or a person on the device.
fn register(vault: &mut Vault, who: Option<KeyHandle>, place: Place, name: &str) -> ThemeRef {
    let theme = theme(name, ("ink", "plum"), "in chalk");
    vault.done_by(who, verbs::REGISTER, &theme, place)
}

/// A revision that says nothing yet.
fn revision(of: ThemeRef) -> ReviseArgs {
    ReviseArgs {
        theme: of.theme,
        name: None,
        look: None,
        style: None,
    }
}

fn names(themes: &[ThemeSeen]) -> Vec<&str> {
    themes.iter().map(|theme| theme.name.as_str()).collect()
}

/// The themes the Owner sees at `place`, the lowest first.
fn worn(vault: &mut Vault, place: Place) -> Vec<ThemeSeen> {
    let worn: Worn = vault.owner(verbs::WORN, &Nothing {}, place);
    worn.layers.into_iter().map(|layer| layer.theme).collect()
}

/// A theme is its maker's to change, an Admin's and the Owner's, and a place is dressed for everybody by the last two.
/// A member and a person's agent register themes of their own and wear them.
#[test]
fn a_theme_is_changed_by_its_maker_an_admin_and_the_owner_and_a_place_dressed_by_the_last_two() {
    let (mut vault, place) = (vault(), garden());
    let maker = vault.let_in("maker", Some(place)).key;
    let member = vault.let_in("member", Some(place)).key;
    let admin = vault.let_in("admin", None);
    let agent = vault.let_in_agent("agent", None);
    vault.name_agent(agent.person);
    for (person, role) in [
        (admin.person, roles::ADMIN),
        (agent.person, roles::DELEGATE),
    ] {
        let reach = Reach::At(place);
        vault.give(Holder::person(person), Some(role), &[], reach);
    }
    let theme = register(&mut vault, Some(maker), place, "harbour");
    let new_style = ReviseArgs {
        style: Some("in ink".to_owned()),
        ..revision(theme)
    };

    for who in [Some(maker), Some(admin.key), None] {
        let _: ThemeRef = vault.done_by(who, verbs::REVISE, &new_style, place);
        for verb in [verbs::WITHDRAW, verbs::RESTORE] {
            let _: ThemeRef = vault.done_by(who, verb, &theme, place);
        }
    }
    for who in [Some(admin.key), None] {
        for verb in [verbs::PLACE_WEAR, verbs::PLACE_TAKE_OFF] {
            let _: ThemeRef = vault.done_by(who, verb, &theme, place);
        }
    }
    for who in [member, agent.key] {
        let revised = vault.call_as(&who, verbs::REVISE, &new_style, place);
        assert_eq!(refused(revised).word, words::NOT_YOURS);
        for (verb, word) in [
            (verbs::WITHDRAW, words::NOT_YOURS),
            (verbs::RESTORE, words::NOT_YOURS),
            (verbs::PLACE_WEAR, NO_POWER),
            (verbs::PLACE_TAKE_OFF, NO_POWER),
        ] {
            let answer = vault.call_as(&who, verb, &theme, place);
            assert_eq!(refused(answer).word, word);
        }
        let own = register(&mut vault, Some(who), place, "orchard");
        for verb in [verbs::WEAR, verbs::TAKE_OFF] {
            let _: ThemeRef = vault.done_by(Some(who), verb, &own, place);
        }
        let seen: ThemeSeen = vault.done_by(Some(who), verbs::READ, &own, place);
        let list: ThemeList = vault.done_by(Some(who), verbs::LIST, &Nothing {}, place);
        assert!(list.themes.contains(&seen), "{list:?}");
    }
}

/// The pack ships four stock themes (`default`, `Tea paper`, `Harbour night`, `Winter`); `default` is empty, each is
/// worn as any other, and not even the Owner changes any stock theme's name, look or style.
#[test]
fn the_stock_theme_is_empty_and_worn_and_changed_by_nobody() {
    let (mut vault, place) = (vault(), garden());
    let shipped: ThemeList = vault.owner(verbs::LIST, &Nothing {}, place);
    assert_eq!(
        names(&shipped.themes),
        ["default", "Tea paper", "Harbour night", "Winter"]
    );
    assert!(
        shipped
            .themes
            .iter()
            .all(|theme| theme.stock && theme.avatars.is_empty())
    );
    let default = &shipped.themes[0];
    assert!(default.look.is_empty() && default.style.is_empty());

    let stock = ThemeRef {
        theme: default.theme,
    };
    let _: ThemeRef = vault.owner(verbs::PLACE_WEAR, &stock, place);
    let twice = [default.clone(), default.clone()];
    assert_eq!(worn(&mut vault, place), twice, "under the lists and on one");
    for shipped_theme in &shipped.themes {
        let target = ThemeRef {
            theme: shipped_theme.theme,
        };
        let refusals = [
            vault.owner_answer(verbs::REVISE, &revision(target), place),
            vault.owner_answer(verbs::WITHDRAW, &target, place),
            vault.owner_answer(verbs::RESTORE, &target, place),
        ];
        for answer in refusals {
            assert_eq!(refused(answer).word, words::IS_STOCK);
        }
    }
}

/// A theme is listed and worn at its place and at every place inside it, and nowhere wider. It is changed at its own
/// place alone. A withdrawn one is listed apart, and a list takes it for the day it is restored.
#[test]
fn a_theme_is_found_at_its_place_and_inside_it_and_changed_at_its_place_alone() {
    let mut vault = vault();
    let shed = vault.start_project("shed", garden().world);
    let places = [log_place(), garden(), shed];
    let [harbour, orchard, cellar] = [
        (log_place(), "harbour"),
        (garden(), "orchard"),
        (shed, "cellar"),
    ]
    .map(|(place, name)| register(&mut vault, None, place, name));
    let listed = places.map(|place| {
        let list: ThemeList = vault.owner(verbs::LIST, &Nothing {}, place);
        list.themes
    });
    assert_eq!(
        names(&listed[0]),
        ["default", "Tea paper", "Harbour night", "Winter", "harbour"]
    );
    assert_eq!(
        names(&listed[1]),
        [
            "default",
            "Tea paper",
            "Harbour night",
            "Winter",
            "harbour",
            "orchard"
        ]
    );
    assert_eq!(
        names(&listed[2]),
        [
            "default",
            "Tea paper",
            "Harbour night",
            "Winter",
            "harbour",
            "orchard",
            "cellar"
        ]
    );

    let _: ThemeRef = vault.owner(verbs::WEAR, &harbour, shed);
    let at_a_wider_place = vault.owner_answer(verbs::WEAR, &cellar, garden());
    assert_eq!(refused(at_a_wider_place).word, words::NO_SUCH_THEME);
    for elsewhere in [log_place(), shed] {
        let answer = vault.owner_answer(verbs::WITHDRAW, &orchard, elsewhere);
        assert_eq!(refused(answer).word, words::AT_ANOTHER_PLACE);
    }

    let _: ThemeRef = vault.owner(verbs::WITHDRAW, &orchard, garden());
    let list: ThemeList = vault.owner(verbs::LIST, &Nothing {}, shed);
    assert_eq!(
        names(&list.themes),
        [
            "default",
            "Tea paper",
            "Harbour night",
            "Winter",
            "harbour",
            "cellar"
        ]
    );
    assert_eq!(names(&list.withdrawn), ["orchard"]);

    let _: ThemeRef = vault.owner(verbs::WEAR, &orchard, shed);
    assert_eq!(names(&worn(&mut vault, shed)), ["default", "harbour"]);
    let _: ThemeRef = vault.owner(verbs::RESTORE, &orchard, garden());
    let restored = worn(&mut vault, shed);
    assert_eq!(names(&restored), ["default", "harbour", "orchard"]);
}

/// The three sizes of a theme are Settings: a large one is taken as they ship, and once they are small one byte too
/// many is refused, of a new theme and of a revision.
#[test]
fn a_theme_is_as_large_as_its_settings_take() {
    let (mut vault, place) = (vault(), garden());
    let large = theme(
        &"n".repeat(256),
        ("ink", &"x".repeat(60_000)),
        &"s".repeat(16_000),
    );
    let _: ThemeRef = vault.owner(verbs::REGISTER, &large, place);

    for key in [
        keys::NAME_MAX_BYTES,
        keys::LOOK_MAX_BYTES,
        keys::STYLE_MAX_BYTES,
    ] {
        vault.put_setting(key, Value::Int(7));
    }
    let fits = theme("harbour", ("ink", "plum"), "inkwash");
    let registered: ThemeRef = vault.owner(verbs::REGISTER, &fits, place);
    let one_too_many = [
        theme("harbours", ("ink", "plum"), "inkwash"),
        theme("harbour", ("ink", "plums"), "inkwash"),
        theme("harbour", ("ink", "plum"), "inkwashy"),
    ];
    for larger in one_too_many {
        let new = vault.owner_answer(verbs::REGISTER, &larger, place);
        assert_eq!(refused(new).word, words::TOO_LARGE);
        let revised = ReviseArgs {
            theme: registered.theme,
            name: Some(larger.name),
            look: Some(larger.look),
            style: Some(larger.style),
        };
        let revised = vault.owner_answer(verbs::REVISE, &revised, place);
        assert_eq!(refused(revised).word, words::TOO_LARGE);
    }
}

/// How many sheets and how many layers stand. An erased row keeps its key and holds nothing.
fn standing(vault: &mut Vault) -> [usize; 2] {
    let rows = vault.rows_and_reopen();
    [kinds::SHEET, kinds::LAYER].map(|table| {
        let of_it = rows.iter().filter(|(key, _)| key.table == table);
        of_it.filter(|(_, row)| !row.body.is_empty()).count()
    })
}

/// A program that does not link this pack, as every older one, opens the vault with the rows in it. An erase of a theme
/// takes its words and every list's layer of it there, and an erase of a person that person's own layers: no body of
/// this pack runs. The pack, linked again, reads what is left.
#[test]
fn an_erase_of_a_theme_or_a_person_reaches_every_row_in_a_program_without_this_pack() {
    let (mut vault, place) = (vault(), garden());
    let wren = vault.let_in("wren", Some(place));
    let words: [&[u8]; 3] = [b"heronry", b"zincwhite", b"riverfog"];
    let heronry = theme("heronry", ("paper", "zincwhite"), "riverfog");
    let heronry: ThemeRef = vault.owner(verbs::REGISTER, &heronry, place);
    let orchard = register(&mut vault, None, place, "orchard");
    for theme in [&heronry, &orchard] {
        let _: ThemeRef = vault.owner(verbs::PLACE_WEAR, theme, place);
        let _: ThemeRef = vault.done_by(Some(wren.key), verbs::WEAR, theme, place);
    }
    for word in words {
        assert_ne!(vault.tables_holding(word), Vec::<String>::new());
    }

    vault.build = Build::default();
    vault.reopen();
    assert_eq!(standing(&mut vault), [2, 4]);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, heronry.theme), place);
    assert_eq!(standing(&mut vault), [1, 2]);
    vault.erase(
        &RowKey::by_id(TABLE_ENTITY, wren.person.into()),
        log_place(),
    );
    assert_eq!(standing(&mut vault), [1, 1]);
    for word in words {
        assert_eq!(vault.tables_holding(word), Vec::<String>::new());
    }

    vault.build = with_themes();
    vault.reopen();
    assert_eq!(names(&worn(&mut vault, place)), ["default", "orchard"]);
}

/// How many avatars and picks stand (non-empty body after any erase).
fn standing_cast(vault: &mut Vault) -> [usize; 2] {
    let rows = vault.rows_and_reopen();
    [kinds::AVATAR, kinds::PICK].map(|table| {
        let of_it = rows.iter().filter(|(key, _)| key.table == table);
        of_it.filter(|(_, row)| !row.body.is_empty()).count()
    })
}

/// Erasing a theme takes every avatar (personal and spare) and pick of it, and erasing a person takes that person's
/// avatars and picks, even in a program without `pack-themes` linked. An avatar's label is bounded by `label_max_bytes`.
#[test]
fn an_erase_of_a_theme_or_a_person_takes_avatars_and_picks_in_a_program_without_this_pack() {
    let (mut vault, place) = (vault(), garden());
    let wren = vault.let_in("wren", Some(place));
    let finch = vault.let_in("finch", Some(place));
    let heronry = register(&mut vault, None, place, "heronry");
    let orchard = register(&mut vault, None, place, "orchard");

    // Bound check on avatar label via themes.label_max_bytes.
    vault.put_setting(keys::LABEL_MAX_BYTES, Value::Int(5));
    let too_long = vault.call_as(
        &wren.key,
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: heronry.theme,
            who: Some(wren.person.0),
            face: Face::Number(1),
            label: "toolong".to_owned(),
        },
        place,
    );
    assert_eq!(refused(too_long).word, words::TOO_LARGE);
    vault.put_setting(keys::LABEL_MAX_BYTES, Value::Int(64));

    let wren_heronry: AvatarRef = vault.done_by(
        Some(wren.key),
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: heronry.theme,
            who: Some(wren.person.0),
            face: Face::Number(2),
            label: "heronhat".to_owned(),
        },
        place,
    );
    let _spare_heronry: AvatarRef = vault.done_by(
        None,
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: heronry.theme,
            who: None,
            face: Face::Number(9),
            label: "heronspare".to_owned(),
        },
        place,
    );
    let _: AvatarPickArgs = vault.done_by(
        Some(wren.key),
        verbs::AVATAR_PICK,
        &AvatarPickArgs {
            theme: heronry.theme,
            who: wren.person.0,
            avatar: Some(wren_heronry.avatar),
        },
        place,
    );

    let wren_orchard: AvatarRef = vault.done_by(
        Some(wren.key),
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: orchard.theme,
            who: Some(wren.person.0),
            face: Face::Number(3),
            label: "wrenorchard".to_owned(),
        },
        place,
    );
    let _: AvatarPickArgs = vault.done_by(
        Some(wren.key),
        verbs::AVATAR_PICK,
        &AvatarPickArgs {
            theme: orchard.theme,
            who: wren.person.0,
            avatar: Some(wren_orchard.avatar),
        },
        place,
    );
    let _finch_orchard: AvatarRef = vault.done_by(
        Some(finch.key),
        verbs::AVATAR_ADD,
        &AvatarAddArgs {
            theme: orchard.theme,
            who: Some(finch.person.0),
            face: Face::Number(4),
            label: "finchorchard".to_owned(),
        },
        place,
    );

    vault.build = Build::default();
    vault.reopen();
    // 4 avatars (wren/heronry, spare/heronry, wren/orchard, finch/orchard), 2 picks.
    assert_eq!(standing_cast(&mut vault), [4, 2]);
    // Erasing heronry takes both its avatars (including the spare) and wren's pick in heronry.
    vault.erase(&RowKey::by_id(TABLE_ENTITY, heronry.theme), place);
    assert_eq!(standing_cast(&mut vault), [2, 1]);
    assert_eq!(vault.tables_holding(b"heronhat"), Vec::<String>::new());
    assert_eq!(vault.tables_holding(b"heronspare"), Vec::<String>::new());
    vault.reopen();
    // Erasing wren takes wren's avatar and pick in orchard, leaving finch's avatar intact.
    vault.erase(
        &RowKey::by_id(TABLE_ENTITY, wren.person.into()),
        log_place(),
    );
    assert_eq!(standing_cast(&mut vault), [1, 0]);
    assert_eq!(vault.tables_holding(b"wrenorchard"), Vec::<String>::new());
    assert_ne!(vault.tables_holding(b"finchorchard"), Vec::<String>::new());
}
