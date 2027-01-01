use crate::gate::{home, id};
use core_pack_api::{CompiledBody, HookPoint, Phase, base::register::Name};
use host_node::forms::Forms;
use pack_themes::{body, check::*, declaration, forms::*, verbs::*, words};
use proofs_host::models::{Rows, call_of_a_person};
use proptest::prelude::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const FRAGMENTS: &[&str] = &["url(", "var(", "attr(", "env(", ";", "{", "}", "<", "\\"];

#[test]
fn unknown_hooks_report_the_name() {
    let cx = call_of_a_person(home(), 1, Default::default());
    let point = HookPoint {
        verb: REGISTER,
        phase: Phase::Before,
        args: vec![],
        result: None,
    };
    let err = body()
        .hook(&Name::new("themes.unknown"), &cx, &Rows::default(), &point)
        .unwrap_err();
    assert_eq!(err.word, words::NO_SUCH_ENTRY);
    assert_eq!(err.why, "the themes pack declares no hook themes.unknown");
}

#[test]
fn names_tokens_and_css_boundaries() {
    use ThemeFault::*;
    for blank in ["", "   \t\n "] {
        assert_eq!(check_name(blank), Err(EmptyName));
        assert_eq!(check_look_value(blank), Err(EmptyLookValue));
    }
    for reserved in ["default", "  default  "] {
        assert_eq!(check_name(reserved), Err(ReservedStockName));
    }
    assert_eq!(check_name(" Night Cabin ").unwrap(), "Night Cabin");
    assert_eq!(normalize_label(None), "");
    assert_eq!(normalize_style(Some(" ".into())), None);
    for keyword in [
        "inherit",
        "initial",
        "unset",
        "revert",
        "revert-layer",
        "currentcolor",
    ] {
        for token in [keyword.to_owned(), keyword.to_ascii_uppercase()] {
            assert_eq!(check_look_value(&token), Err(WideCssKeyword), "{token}");
        }
    }
    for part in FRAGMENTS {
        for token in [part.to_string(), part.to_ascii_uppercase()] {
            let input = format!("#112233{token}x");
            assert_eq!(check_look_value(&input), Err(ForbiddenLookToken), "{input}");
        }
    }
    let exact = "é".repeat(50);
    assert_eq!(check_look_value(&exact), Ok(exact.clone()));
    assert_eq!(check_look_value(&(exact + "a")), Err(LookValueTooLong));
    for key in [
        "",
        ".canvas",
        "canvas.",
        "canvas..day",
        "canvas;x",
        "canvas key",
    ] {
        let field = BTreeMap::from([(key.into(), "#fff".into())]);
        let expected = if key.is_empty() {
            EmptyLookKey
        } else {
            BadLookKey
        };
        assert_eq!(check_look(&field), Err(expected), "{key}");
    }
    for (key, value) in [
        ("canvas.day", "#faf8f4"),
        ("canvas.night", "oklch(0.18 0.02 260)"),
        ("ink", "rgb(20 24 31 / 0.92)"),
        ("radius", "8px"),
    ] {
        let field = BTreeMap::from([(key.into(), format!(" {value} "))]);
        assert_eq!(check_look(&field).unwrap()[key], value);
    }
}

#[test]
fn corners_accept_only_short_decimals_and_optional_px() {
    for (raw, expected) in [
        ("0", "0px"),
        ("0px", "0px"),
        ("8", "8px"),
        (" 12.5px ", "12.5px"),
        ("16", "16px"),
        ("16px", "16px"),
        ("00.00px", "0px"),
    ] {
        assert_eq!(corner_value(raw).as_deref(), Some(expected), "{raw}");
    }
    for raw in [
        "-1", "-1px", "16.1", "17px", "100px", "8rem", "", "px", "8.", ".5", "8 px", "1.2.3", "1e1",
    ] {
        assert_eq!(corner_value(raw), None, "{raw}");
    }
}

proptest! {
    #[test]
    fn hex_colours_round_trip(rgb in any::<[u8;3]>()) {
        let [r,g,b]=rgb;
        let color=format!("#{r:02x}{g:02x}{b:02x}");
        prop_assert_eq!(check_look_value(&format!(" {color} ")),Ok(color));
    }

    #[test]
    fn no_surrounding_text_makes_a_forbidden_fragment_safe(
        prefix in "[a-z0-9# ]{0,10}",
        part in prop::sample::select(FRAGMENTS),
        suffix in "[a-z0-9 ]{0,10}",
    ) {
        let input = format!("{prefix}{part}{suffix}");
        prop_assert!(check_look_value(&input).is_err());
    }

    #[test]
    fn integer_corners_have_one_spelling_in_range(px in 0u32..=32) {
        let expected=(px<=16).then(||format!("{px}px"));
        for input in [px.to_string(),format!("{px}px")] {
            prop_assert_eq!(corner_value(&input),expected.clone());
        }
    }
}

#[test]
fn client_payloads_cross_the_json_door_as_the_declared_bytes() {
    let core = core_gate::tables::core_decl().unwrap();
    let door = Forms::of(&core, &[declaration()], &[pack_themes::forms]);
    let schema = door.schema(&names::AVATAR_ADD_ARGS).unwrap();
    let face = &schema["properties"]["face"]["anyOf"][0];
    assert_eq!(face["type"], Value::Null);
    let description = face["description"].as_str().unwrap();
    for part in ["face number", "\"file\"", "\"version\"", "\"place\""] {
        assert!(description.contains(part), "{description}");
    }
    let read = |verb, payload: Value| door.args(&verb, &payload.to_string(), None).unwrap();
    let theme = id("theme");
    let who = id("member");
    let avatar = id("avatar");
    let file = id("file");
    let place = home();
    let empty: EmptyArgs = serde_json::from_str("{}").unwrap();
    let reg = RegisterArgs {
        name: "Cabin".into(),
        look: [("canvas".into(), "#111".into())].into(),
        style: None,
    };
    let calls = [
        (WORN, json!({}), postcard::to_allocvec(&empty)),
        (
            REGISTER,
            json!({"name":"Cabin","look":{"canvas":"#111"}}),
            postcard::to_allocvec(&reg),
        ),
        (
            WEAR,
            json!({"theme":theme}),
            postcard::to_allocvec(&ThemeRefArgs { theme }),
        ),
        (
            TAKE_OFF,
            json!({"theme":theme}),
            postcard::to_allocvec(&TakeOffArgs { theme: Some(theme) }),
        ),
        (
            AVATAR_PICK,
            json!({"theme":theme,"who":who,"avatar":avatar}),
            postcard::to_allocvec(&AvatarPickArgs { theme, who, avatar }),
        ),
        (
            AVATAR_REMOVE,
            json!({"avatar":avatar}),
            postcard::to_allocvec(&AvatarRemoveArgs { avatar }),
        ),
    ];
    for (verb, payload, bytes) in calls {
        assert_eq!(read(verb, payload), Ok(bytes.unwrap()));
    }
    let picture = |place| {
        Face::File(FileFace {
            file,
            version: 2,
            place,
        })
    };
    for (input, face) in [
        (json!(3), Face::Index(3)),
        (json!({"file":file,"version":2}), picture(None)),
        (
            json!({"file":file,"version":2,"place":place}),
            picture(Some(place)),
        ),
    ] {
        let args = AvatarAddArgs {
            theme,
            who: None,
            face: Some(face),
            label: None,
        };
        let payload = json!({"theme":theme,"face":input});
        assert_eq!(
            read(AVATAR_ADD, payload),
            Ok(postcard::to_allocvec(&args).unwrap())
        );
    }
    let named = json!({"theme":theme,"who":who,"face":{"file":file,"version":2},"label":"owl"});
    let args = AvatarAddArgs {
        theme,
        who: Some(who),
        face: Some(picture(None)),
        label: Some("owl".into()),
    };
    assert_eq!(
        read(AVATAR_ADD, named),
        Ok(postcard::to_allocvec(&args).unwrap())
    );
    let typo = json!({"theme":theme,"face":{"file":file,"version":2,"plase":place}});
    assert!(read(AVATAR_ADD, typo).is_err());
}
