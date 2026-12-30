//! Pure unit tests, property tests, declaration checks, and JSON/postcard wire-contract tests.

use crate::check::{
    FORBIDDEN_LOOK_PARTS, MAX_LOOK_VALUE_BYTES, ThemeFault, WIDE_CSS_KEYWORDS, check_look,
    check_look_value, check_name, corner_value, fold_look, normalize_label, normalize_style,
};
use crate::forms::{
    AbleOutput, Avatar, AvatarAddArgs, AvatarPickArgs, AvatarRemoveArgs, EmptyArgs, Face, FileFace,
    ListOutput, ReadOutput, RegisterArgs, STOCK_THEME_NAME, TakeOffArgs, ThemeRefArgs, ThemeRow,
    UnableOffer, WornFace, WornLayer, WornOutput, WornSpare, stock_theme_id, stock_theme_row,
};
use crate::{body, declaration, kinds, verbs, words};
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::scope::Place;
use proptest::prelude::*;
use std::collections::BTreeMap;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 768c5814776b77c01cb36c4366f521805ed8b9166e0d92060922d7e9a3e37a5d",
    );
}

fn id(tag: &[u8]) -> Id {
    Id::of(Purpose::new("themes.unit.tests"), &[tag])
}

#[test]
fn the_declaration_validates_its_pin_is_stable_and_declares_all_15_verbs() {
    let decl = declaration();
    core_pack::validate(&decl).expect("the themes pack's declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(
        declaration().pin(),
        decl.pin(),
        "the same declaration gives the same pin"
    );

    let verb_names: Vec<&str> = decl.verbs.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(
        verb_names,
        vec![
            "themes.worn",
            "themes.list",
            "themes.register",
            "themes.wear",
            "themes.take_off",
            "themes.place.wear",
            "themes.place.take_off",
            "themes.withdraw",
            "themes.restore",
            "themes.read",
            "themes.avatar.add",
            "themes.avatar.remove",
            "themes.avatar.pick",
            "themes.can_paint",
            "themes.can_draft",
        ]
    );

    let kind_names: Vec<Name> = decl.kinds.iter().map(|k| k.name.clone()).collect();
    assert_eq!(
        kind_names,
        vec![
            kinds::THEME,
            kinds::PLACE_WORN,
            kinds::PERSON_WORN,
            kinds::AVATAR,
            kinds::PICK,
        ]
    );

    // Place-level theme writes stay out of the default member preset.
    let member = decl
        .words
        .role_presets
        .iter()
        .find(|preset| preset.role == roles::MEMBER)
        .expect("member role preset");
    assert!(!member.powers.contains(&verbs::PLACE_WEAR));
    assert!(!member.powers.contains(&verbs::PLACE_TAKE_OFF));
    assert!(member.powers.contains(&verbs::WORN));
    assert!(member.powers.contains(&verbs::WEAR));
    assert!(member.powers.contains(&verbs::AVATAR_PICK));
}

#[test]
fn themes_body_unknown_hook_returns_no_such_entry() {
    use core_pack_api::{HookPoint, Phase};
    use proofs_host::models::{Rows, call_of_a_person};

    let cx = call_of_a_person(core_vault::log::log_place(), 1, Default::default());
    let point = HookPoint {
        verb: verbs::REGISTER,
        phase: Phase::Before,
        args: Vec::new(),
        result: None,
    };
    let hook = Name::new("themes.unknown");
    let refusal = body()
        .hook(&hook, &cx, &Rows::default(), &point)
        .unwrap_err();
    assert_eq!(refusal.word, words::NO_SUCH_ENTRY);
    assert_eq!(
        refusal.why,
        "the themes pack declares no hook themes.unknown"
    );
}

#[test]
fn check_name_rejects_empty_and_reserved_stock_name() {
    assert_eq!(check_name(""), Err(ThemeFault::EmptyName));
    assert_eq!(check_name("   \t\n "), Err(ThemeFault::EmptyName));
    assert_eq!(
        check_name(STOCK_THEME_NAME),
        Err(ThemeFault::ReservedStockName)
    );
    assert_eq!(
        check_name("  default  "),
        Err(ThemeFault::ReservedStockName)
    );
    assert_eq!(check_name("  Night Cabin  "), Ok("Night Cabin".to_string()));
}

#[test]
fn check_look_rejects_all_forbidden_tokens_wide_keywords_and_bad_keys() {
    for part in FORBIDDEN_LOOK_PARTS {
        let val = format!("#112233{part}x");
        assert_eq!(
            check_look_value(&val),
            Err(ThemeFault::ForbiddenLookToken),
            "must reject {part}"
        );
        let upper = format!("#112233{}x", part.to_ascii_uppercase());
        assert_eq!(
            check_look_value(&upper),
            Err(ThemeFault::ForbiddenLookToken),
            "must reject uppercase {part}"
        );
    }

    for kw in WIDE_CSS_KEYWORDS {
        assert_eq!(
            check_look_value(kw),
            Err(ThemeFault::WideCssKeyword),
            "must reject {kw}"
        );
        assert_eq!(
            check_look_value(&kw.to_ascii_uppercase()),
            Err(ThemeFault::WideCssKeyword),
            "must reject uppercase {kw}"
        );
    }

    assert_eq!(check_look_value(""), Err(ThemeFault::EmptyLookValue));
    assert_eq!(check_look_value("   "), Err(ThemeFault::EmptyLookValue));
    let exact_100 = "a".repeat(MAX_LOOK_VALUE_BYTES);
    assert_eq!(check_look_value(&exact_100), Ok(exact_100));
    let over_100 = "a".repeat(MAX_LOOK_VALUE_BYTES + 1);
    assert_eq!(
        check_look_value(&over_100),
        Err(ThemeFault::LookValueTooLong)
    );

    // Empty look map is valid (avatar-only themes).
    assert_eq!(check_look(&BTreeMap::new()), Ok(BTreeMap::new()));

    // Valid keys and values normalize cleanly.
    let valid = BTreeMap::from([
        ("canvas.day".to_string(), "  #faf8f4  ".to_string()),
        (
            "canvas.night".to_string(),
            "oklch(0.18 0.02 260)".to_string(),
        ),
        ("ink".to_string(), "rgb(20 24 31 / 0.92)".to_string()),
        ("radius".to_string(), "8px".to_string()),
    ]);
    let clean = check_look(&valid).expect("valid look");
    assert_eq!(clean["canvas.day"], "#faf8f4");

    // Bad keys are refused.
    for bad_key in [
        "",
        ".canvas",
        "canvas.",
        "canvas..day",
        "canvas;x",
        "canvas key",
    ] {
        let map = BTreeMap::from([(bad_key.to_string(), "#fff".to_string())]);
        assert!(check_look(&map).is_err(), "bad key {bad_key:?} must fail");
    }
}

#[test]
fn corner_value_matches_themes_ts_rules() {
    assert_eq!(corner_value("0"), Some("0px".to_string()));
    assert_eq!(corner_value("0px"), Some("0px".to_string()));
    assert_eq!(corner_value("8"), Some("8px".to_string()));
    assert_eq!(corner_value(" 12.5px "), Some("12.5px".to_string()));
    assert_eq!(corner_value("16"), Some("16px".to_string()));
    assert_eq!(corner_value("16px"), Some("16px".to_string()));

    for bad in [
        "-1", "-1px", "16.1", "17px", "100px", "8rem", "", "px", "8.", ".5", "8 px",
    ] {
        assert_eq!(corner_value(bad), None, "must reject {bad:?}");
    }
}

#[test]
fn normalize_helpers_trim_cleanly() {
    assert_eq!(normalize_style(None), None);
    assert_eq!(normalize_style(Some("   ".to_string())), None);
    assert_eq!(
        normalize_style(Some("  warm watercolor  ".to_string())),
        Some("warm watercolor".to_string())
    );
    assert_eq!(normalize_label(None), "");
    assert_eq!(
        normalize_label(Some("  moss owl  ".to_string())),
        "moss owl"
    );
}

#[test]
fn fold_look_merges_bottom_first_and_resets_on_stock_layer() {
    let place = Place::whole_world(id(b"place"));
    let person = id(b"alice");
    let ocean = ThemeRow {
        theme: id(b"ocean"),
        name: "Ocean".to_string(),
        look: BTreeMap::from([
            ("canvas".to_string(), "#0b1020".to_string()),
            ("ink".to_string(), "#eef2f7".to_string()),
        ]),
        style: None,
        stock: false,
        maker: Some(person),
        withdrawn: false,
    };
    let moss = ThemeRow {
        theme: id(b"moss"),
        name: "Moss".to_string(),
        look: BTreeMap::from([
            ("canvas".to_string(), "#132018".to_string()),
            ("accent".to_string(), "#6ec48c".to_string()),
        ]),
        style: None,
        stock: false,
        maker: Some(person),
        withdrawn: false,
    };

    let stacked = vec![
        WornLayer {
            theme: stock_theme_row(),
            place: None,
            person: None,
        },
        WornLayer {
            theme: ocean.clone(),
            place: Some(place),
            person: None,
        },
        WornLayer {
            theme: moss,
            place: Some(place),
            person: Some(person),
        },
    ];
    assert_eq!(
        fold_look(&stacked),
        BTreeMap::from([
            ("accent".to_string(), "#6ec48c".to_string()),
            ("canvas".to_string(), "#132018".to_string()),
            ("ink".to_string(), "#eef2f7".to_string()),
        ])
    );

    // Explicitly wearing stock on top of a place theme resets the folded look to empty.
    let reset = vec![
        WornLayer {
            theme: stock_theme_row(),
            place: None,
            person: None,
        },
        WornLayer {
            theme: ocean,
            place: Some(place),
            person: None,
        },
        WornLayer {
            theme: stock_theme_row(),
            place: Some(place),
            person: Some(person),
        },
    ];
    assert!(fold_look(&reset).is_empty());
}

#[test]
fn json_wire_shapes_match_theme_names_themes_ts_and_theme_faces_ts() {
    let place = Place::whole_world(id(b"vault"));
    let person = id(b"member");
    let theme_id = id(b"custom");
    let av_id = id(b"av1");
    let spare_id = id(b"sp1");
    let file_id = id(b"file1");

    // 1. WornOutput exact field names.
    let worn = WornOutput {
        layers: vec![WornLayer {
            theme: stock_theme_row(),
            place: None,
            person: None,
        }],
        look: BTreeMap::from([("canvas".to_string(), "#101820".to_string())]),
        faces: vec![WornFace {
            who: person,
            avatar: av_id,
            face: Face::File(FileFace {
                file: file_id,
                version: 2,
                place: Some(place),
            }),
            theme: theme_id,
        }],
        spares: vec![WornSpare {
            avatar: spare_id,
            face: Face::Index(3),
            theme: theme_id,
        }],
        place: Some(place),
        person: Some(person),
    };
    let worn_json = serde_json::to_value(&worn).expect("worn json");
    assert!(worn_json["layers"].is_array());
    assert_eq!(worn_json["layers"][0]["theme"]["name"], "default");
    assert_eq!(worn_json["layers"][0]["theme"]["stock"], true);
    assert_eq!(worn_json["layers"][0]["person"], serde_json::Value::Null);
    assert_eq!(worn_json["look"]["canvas"], "#101820");
    assert_eq!(worn_json["faces"][0]["face"]["version"], 2);
    assert!(!worn_json["faces"][0]["face"]["place"].is_null());
    assert_eq!(worn_json["spares"][0]["face"], 3);

    // 2. ListOutput, ReadOutput, AbleOutput exact field names.
    let list_json = serde_json::to_value(ListOutput {
        themes: vec![stock_theme_row()],
    })
    .expect("list json");
    assert_eq!(list_json["themes"][0]["withdrawn"], false);

    let read_json = serde_json::to_value(ReadOutput {
        theme: stock_theme_row(),
        avatars: vec![Avatar {
            avatar: av_id,
            theme: stock_theme_id(),
            who: Some(person),
            face: Face::Index(1),
            label: "cat".to_string(),
        }],
    })
    .expect("read json");
    assert_eq!(read_json["theme"]["name"], "default");
    assert_eq!(read_json["avatars"][0]["label"], "cat");
    assert_eq!(read_json["avatars"][0]["face"], 1);

    let able_json = serde_json::to_value(AbleOutput {
        able: false,
        offers: Vec::new(),
        unable: vec![UnableOffer {
            offer: "paint".to_string(),
            why: "no offer".to_string(),
        }],
    })
    .expect("able json");
    assert_eq!(able_json["able"], false);
    assert_eq!(able_json["unable"][0]["offer"], "paint");
    assert_eq!(able_json["unable"][0]["why"], "no offer");

    // 3. Exact TypeScript client argument payloads decode cleanly.
    let _: EmptyArgs = serde_json::from_str("{}").expect("empty args");
    let reg: RegisterArgs =
        serde_json::from_str(r##"{"name":"Cabin","look":{"canvas":"#111"}}"##).expect("register");
    assert_eq!(reg.style, None);
    let tid_str = serde_json::to_string(&theme_id).expect("id");
    let pid_str = serde_json::to_string(&person).expect("id");
    let aid_str = serde_json::to_string(&av_id).expect("id");
    let fid_str = serde_json::to_string(&file_id).expect("id");
    let _: ThemeRefArgs =
        serde_json::from_str(&format!(r#"{{"theme":{tid_str}}}"#)).expect("theme ref");
    let _: TakeOffArgs =
        serde_json::from_str(&format!(r#"{{"theme":{tid_str}}}"#)).expect("take off");
    let add_pic: AvatarAddArgs = serde_json::from_str(&format!(
        r#"{{"theme":{tid_str},"who":{pid_str},"face":{{"file":{fid_str},"version":1}},"label":"owl"}}"#
    ))
    .expect("avatar add pic");
    assert_eq!(
        add_pic.face,
        Some(Face::File(FileFace {
            file: file_id,
            version: 1,
            place: None,
        }))
    );
    let _: AvatarRemoveArgs =
        serde_json::from_str(&format!(r#"{{"avatar":{aid_str}}}"#)).expect("avatar remove");
    let _: AvatarPickArgs = serde_json::from_str(&format!(
        r#"{{"theme":{tid_str},"who":{pid_str},"avatar":{aid_str}}}"#
    ))
    .expect("avatar pick");
}

/// The door shows a caller both faces, and reads each to the bytes the pack is sent.
#[test]
fn the_door_offers_a_face_by_number_and_by_picture_and_reads_both() {
    use crate::forms::names::AVATAR_ADD_ARGS;
    use host_node::forms::Forms;

    let core = core_gate::tables::core_decl().expect("the core's declaration");
    let door = Forms::of(&core, &[declaration()], &[crate::forms]);

    let schema = door.schema(&AVATAR_ADD_ARGS).expect("a walked form");
    let face = &schema["properties"]["face"]["anyOf"][0];
    assert_eq!(
        face["type"],
        serde_json::Value::Null,
        "not a number alone: {face}"
    );
    let says = face["description"].as_str().expect("what a face is");
    for part in ["face number", "\"file\"", "\"version\"", "\"place\""] {
        assert!(says.contains(part), "{part} is not said: {says}");
    }

    let (theme, file, place) = (id(b"theme"), id(b"file"), Place::whole_world(id(b"world")));
    let picture = |place| {
        Face::File(FileFace {
            file,
            version: 2,
            place,
        })
    };
    let read = |face: serde_json::Value| {
        let call = serde_json::json!({"theme": theme, "face": face}).to_string();
        door.args(&verbs::AVATAR_ADD, &call, None)
            .expect("a verb of this door")
    };
    for (sent, face) in [
        (serde_json::json!(3), Face::Index(3)),
        (
            serde_json::json!({"file": file, "version": 2}),
            picture(None),
        ),
        (
            serde_json::json!({"file": file, "version": 2, "place": place}),
            picture(Some(place)),
        ),
    ] {
        let args = AvatarAddArgs {
            theme,
            who: None,
            face: Some(face),
            label: None,
        };
        let bytes = postcard::to_allocvec(&args).expect("plain data");
        assert_eq!(read(sent.clone()), Ok(bytes), "{sent}");
    }
    let misspelt = read(serde_json::json!({"file": file, "version": 2, "plase": place}));
    assert!(
        misspelt.is_err(),
        "a field no face has is refused, not dropped"
    );
}

proptest! {
    #[test]
    fn hex_colours_always_pass_check_look_value(r in 0u8..=255, g in 0u8..=255, b in 0u8..=255) {
        let hex = format!("  #{r:02x}{g:02x}{b:02x}  ");
        let checked = check_look_value(&hex);
        prop_assert_eq!(checked, Ok(format!("#{r:02x}{g:02x}{b:02x}")));
    }

    #[test]
    fn any_value_with_a_forbidden_fragment_is_rejected(
        prefix in "[a-z0-9# ]{0,10}",
        part_idx in 0usize..9,
        suffix in "[a-z0-9 ]{0,10}",
    ) {
        let part = FORBIDDEN_LOOK_PARTS[part_idx];
        let val = format!("{prefix}{part}{suffix}");
        prop_assert!(check_look_value(&val).is_err());
    }

    #[test]
    fn integer_corners_within_range_normalize_and_above_16_reject(px in 0u32..=32) {
        let raw = format!("{px}px");
        if px <= 16 {
            prop_assert_eq!(corner_value(&raw), Some(format!("{px}px")));
            prop_assert_eq!(corner_value(&px.to_string()), Some(format!("{px}px")));
        } else {
            prop_assert_eq!(corner_value(&raw), None);
        }
    }
}
