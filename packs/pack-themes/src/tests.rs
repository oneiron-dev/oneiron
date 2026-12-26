//! The two laws of this pack that are reckoned and not stored, over generated values: whose lists a place wears, and
//! what its layers look like together. And the pin of its declaration.

use crate::body::{LayerCast, folded, resolve_cast};
use crate::forms::{AvatarSeen, FaceSeen, Look};
use crate::rows::{containing, vault_place};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Axis, Place};
use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use std::collections::BTreeMap;

/// One of a few ids, so that generated places often contain one another.
fn id() -> impl Strategy<Value = Id> {
    (0..2u8).prop_map(|n| Id::of(Purpose::new("themes.tests"), &[&[n]]))
}

/// A place in one of a few worlds, the vault's own among them.
fn place() -> impl Strategy<Value = Place> {
    let world = prop_oneof![Just(vault_place().world), id()];
    let axis = || prop_oneof![Just(Axis::Whole), id().prop_map(Axis::One)];
    let axes = (world, axis(), axis(), axis());
    axes.prop_map(|(world, facet, relationship, project)| Place {
        world,
        facet,
        relationship,
        project,
    })
}

fn look() -> impl Strategy<Value = Look> {
    btree_map("[a-c]", "[x-z]", 0..3)
}

proptest! {
    /// The lists worn at a place are those of the places that contain it and of no other: the vault's own first, its
    /// own last, and none before one that it is inside of.
    #[test]
    fn a_place_wears_the_lists_of_what_contains_it_the_widest_first(asked in place(), other in place()) {
        let places = containing(&asked);
        let contains = other == vault_place() || asked.is_inside(&other);
        prop_assert_eq!(places.contains(&other), contains);
        prop_assert_eq!((places.first(), places.last()), (Some(&vault_place()), Some(&asked)));
        for (n, wide) in places.iter().enumerate() {
            prop_assert!(!places[n + 1..].iter().any(|narrow| wide.is_inside(narrow)));
        }
    }

    /// Each key of the look is the value of the top-most layer that names it, and no other key is there.
    #[test]
    fn a_key_of_the_look_is_the_top_most_layers_that_names_it(layers in vec(look(), 0..5)) {
        let whole = folded(layers.iter());
        for key in ["a", "b", "c"] {
            let top = layers.iter().rev().find_map(|look| look.get(key));
            prop_assert_eq!(whole.get(key), top);
        }
    }

    /// In one theme a person's shown avatar is their standing pick, else the last-added readable
    /// avatar; across layers the top-most layer with a readable avatar for that person wins;
    /// spares come whole from the top-most layer that has any readable spare.
    #[test]
    fn shown_avatar_and_spares_follow_pick_last_added_and_top_most_layer(
        spec in vec(
            (
                vec((prop_oneof![Just(None), (0..3u8).prop_map(Some)], 0..10u32), 0..5),
                vec((0..3u8, 0..6usize), 0..3),
            ),
            0..4,
        )
    ) {
        let make_id = |tag: u8, n: u8| Id::of(Purpose::new("themes.tests"), &[&[tag, n]]);
        let mut next_avatar: u8 = 0;
        let mut layers_avatars: Vec<Vec<AvatarSeen>> = Vec::new();
        let mut layers_picks: Vec<BTreeMap<Id, Vec<Id>>> = Vec::new();
        for (layer_idx, (entries, picks)) in spec.into_iter().enumerate() {
            let theme = make_id(1, layer_idx as u8);
            let mut avatars = Vec::new();
            for (who_opt, face_num) in entries {
                let avatar = make_id(2, next_avatar);
                next_avatar = next_avatar.wrapping_add(1);
                avatars.push(AvatarSeen {
                    avatar,
                    theme,
                    who: who_opt.map(|w| make_id(3, w)),
                    face: FaceSeen::Number(face_num),
                    label: format!("av-{next_avatar}"),
                });
            }
            let mut pick_map: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
            for (who_idx, av_idx) in picks {
                let who = make_id(3, who_idx);
                let target = avatars
                    .get(av_idx)
                    .map(|a| a.avatar)
                    .unwrap_or_else(|| make_id(9, av_idx as u8));
                pick_map.entry(who).or_default().push(target);
            }
            layers_avatars.push(avatars);
            layers_picks.push(pick_map);
        }
        let casts: Vec<LayerCast<'_>> = layers_avatars
            .iter()
            .zip(&layers_picks)
            .map(|(avatars, picks)| LayerCast { avatars, picks })
            .collect();
        let (faces, spares) = resolve_cast(&casts);

        // Reference specification for every person 0..3.
        for who_idx in 0..3u8 {
            let who = make_id(3, who_idx);
            let expected = casts.iter().rev().find_map(|layer| {
                let mine: Vec<&AvatarSeen> = layer
                    .avatars
                    .iter()
                    .filter(|a| a.who == Some(who))
                    .collect();
                if mine.is_empty() {
                    return None;
                }
                let picked = layer.picks.get(&who).and_then(|prefs| {
                    prefs
                        .iter()
                        .find_map(|id| mine.iter().copied().find(|a| a.avatar == *id))
                });
                picked.or_else(|| mine.last().copied())
            });
            let got = faces.iter().find(|f| f.who == who);
            match (got, expected) {
                (Some(got), Some(exp)) => {
                    prop_assert_eq!(
                        (got.avatar, got.theme, got.face),
                        (exp.avatar, exp.theme, exp.face)
                    );
                }
                (None, None) => {}
                other => prop_assert!(false, "mismatch for person {who_idx}: {other:?}"),
            }
        }
        // Reference specification for spares: top-most layer that has at least one spare.
        let expected_spares: Vec<AvatarSeen> = casts
            .iter()
            .rev()
            .find_map(|layer| {
                let s: Vec<AvatarSeen> = layer
                    .avatars
                    .iter()
                    .filter(|a| a.who.is_none())
                    .cloned()
                    .collect();
                (!s.is_empty()).then_some(s)
            })
            .unwrap_or_default();
        prop_assert_eq!(spares, expected_spares);
    }
}

proptest! {
    /// `parse_draft_reply` keeps only keys from the caller's handed list with their exact values,
    /// drops every key the model invented, and refuses non-Stop or malformed replies with
    /// `themes.draft_unreadable`.
    #[test]
    fn draft_reply_keeps_only_handed_keys_and_drops_invented_ones(
        name in "[A-Za-z0-9 ]{0,24}",
        style in "[A-Za-z0-9 ,.-]{0,32}",
        handed in vec(("[a-z]{1,6}", "[a-z0-9#]{1,8}"), 0..5),
        invented in vec(("inv_[a-z]{1,6}", "[a-z0-9#]{1,8}"), 1..4),
    ) {
        use crate::forms::DraftKey;
        use crate::model_calls::parse_draft_reply;
        use crate::words;
        use forms_model_call::{CallAnswered, Finish, Locality, Part, ServedBy};
        use serde_json::{Map, Value, json};

        let keys: Vec<DraftKey> = handed
            .iter()
            .map(|(k, _)| DraftKey {
                key: k.clone(),
                about: "host key".to_owned(),
            })
            .collect();
        let mut expected_look = BTreeMap::new();
        let mut raw_look = Map::new();
        for (k, v) in &handed {
            expected_look.insert(k.clone(), v.clone());
            raw_look.insert(k.clone(), Value::String(v.clone()));
        }
        for (k, v) in &invented {
            raw_look.insert(k.clone(), Value::String(v.clone()));
        }
        let body = json!({
            "name": name,
            "look": Value::Object(raw_look),
            "style": style,
        })
        .to_string();
        let served = ServedBy {
            offer: "offer-text".to_owned(),
            model: "family/text".to_owned(),
            locality: Locality::OnDevice,
            passed_over: Vec::new(),
            cost: None,
            attempt: Id::of(Purpose::new("themes.tests"), &[b"attempt"]),
            model_answered: None,
        };
        let answered = CallAnswered {
            parts: vec![Part::Text {
                text: body.clone(),
                signature: None,
            }],
            finish: Finish::Stop,
            usage: None,
            served: served.clone(),
            partial: None,
        };
        let draft = parse_draft_reply(&answered, &keys).expect("valid draft parses");
        prop_assert_eq!(draft.name, name);
        prop_assert_eq!(draft.style, style);
        prop_assert_eq!(&draft.look, &expected_look);
        for (k, _) in &invented {
            prop_assert!(!draft.look.contains_key(k));
        }

        let truncated = CallAnswered {
            finish: Finish::Length,
            ..answered.clone()
        };
        let err = parse_draft_reply(&truncated, &keys).unwrap_err();
        prop_assert_eq!(err.word, words::DRAFT_UNREADABLE);

        let not_json = CallAnswered {
            parts: vec![Part::Text {
                text: "not json".to_owned(),
                signature: None,
            }],
            ..answered
        };
        let err = parse_draft_reply(&not_json, &keys).unwrap_err();
        prop_assert_eq!(err.word, words::DRAFT_UNREADABLE);
    }

    /// `extract_painted_image` recovers exact bytes from one inline base64 image part and refuses
    /// URL-only answers, multiple images, empty bytes, and non-image media types with
    /// `themes.paint_unreadable`.
    #[test]
    fn painted_image_extracts_exact_inline_bytes_and_refuses_url_or_multiple(
        bytes in vec(any::<u8>(), 1..128),
        mime in prop_oneof![
            Just("image/png"),
            Just("image/jpeg"),
            Just("image/webp"),
            Just("IMAGE/PNG; charset=binary"),
        ],
    ) {
        use crate::model_calls::extract_painted_image;
        use crate::words;
        use base64::Engine as _;
        use base64::engine::general_purpose::STANDARD;
        use forms_model_call::{CallAnswered, Finish, ImageContent, Locality, Part, ServedBy};

        let encoded = STANDARD.encode(&bytes);
        let served = ServedBy {
            offer: "offer-img".to_owned(),
            model: "family/img".to_owned(),
            locality: Locality::OnDevice,
            passed_over: Vec::new(),
            cost: None,
            attempt: Id::of(Purpose::new("themes.tests"), &[b"attempt"]),
            model_answered: None,
        };
        let one_inline = Part::Image {
            media_type: mime.to_owned(),
            image: ImageContent::Base64 { data: encoded },
        };
        let answered = CallAnswered {
            parts: vec![one_inline.clone()],
            finish: Finish::Stop,
            usage: None,
            served: served.clone(),
            partial: None,
        };
        let (out_mime, out_bytes) =
            extract_painted_image(&answered).expect("single inline image extracts");
        prop_assert_eq!(out_bytes, bytes);
        prop_assert!(out_mime.starts_with("image/"));

        let url_only = CallAnswered {
            parts: vec![Part::Image {
                media_type: "image/png".to_owned(),
                image: ImageContent::Url {
                    url: "https://example.invalid/avatar.png".to_owned(),
                },
            }],
            ..answered.clone()
        };
        prop_assert_eq!(
            extract_painted_image(&url_only).unwrap_err().word,
            words::PAINT_UNREADABLE
        );

        let two_images = CallAnswered {
            parts: vec![one_inline.clone(), one_inline],
            ..answered.clone()
        };
        prop_assert_eq!(
            extract_painted_image(&two_images).unwrap_err().word,
            words::PAINT_UNREADABLE
        );

        let non_image = CallAnswered {
            parts: vec![Part::Image {
                media_type: "text/plain".to_owned(),
                image: ImageContent::Base64 {
                    data: "aGVsbG8=".to_owned(),
                },
            }],
            ..answered
        };
        prop_assert_eq!(
            extract_painted_image(&non_image).unwrap_err().word,
            words::PAINT_UNREADABLE
        );
    }

    /// `normalized_image_media_type` never panics on arbitrary UTF-8 (including multi-byte
    /// characters straddling byte 6), returns `None` for non-ASCII or invalid inputs, and
    /// `extract_painted_image` refuses multi-byte straddlers with `themes.paint_unreadable`.
    #[test]
    fn normalized_image_media_type_never_panics_on_arbitrary_utf8(raw in any::<String>()) {
        use crate::model_calls::{extract_painted_image, normalized_image_media_type};
        use crate::words;
        use forms_model_call::{CallAnswered, Finish, ImageContent, Locality, Part, ServedBy};

        let base = raw.split(';').next().unwrap_or("").trim();
        let chars: Vec<char> = base.chars().collect();
        let expected = (chars.len() > 6
            && chars.len() <= 64
            && chars.iter().all(char::is_ascii)
            && chars[..6]
                .iter()
                .map(char::to_ascii_lowercase)
                .eq("image/".chars())
            && chars[6..]
                .iter()
                .all(|&c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '+')))
        .then(|| base.to_ascii_lowercase());

        let got = normalized_image_media_type(&raw);
        prop_assert_eq!(&got, &expected);
        if !base.is_ascii() {
            prop_assert!(got.is_none());
        }

        let served = ServedBy {
            offer: "offer-img".to_owned(),
            model: "family/img".to_owned(),
            locality: Locality::OnDevice,
            passed_over: Vec::new(),
            cost: None,
            attempt: Id::of(Purpose::new("themes.tests"), &[b"attempt"]),
            model_answered: None,
        };
        if got.is_none() {
            let answered = CallAnswered {
                parts: vec![Part::Image {
                    media_type: raw,
                    image: ImageContent::Base64 {
                        data: "aGVsbG8=".to_owned(),
                    },
                }],
                finish: Finish::Stop,
                usage: None,
                served: served.clone(),
                partial: None,
            };
            prop_assert_eq!(
                extract_painted_image(&answered).unwrap_err().word,
                words::PAINT_UNREADABLE
            );
        }
        for straddler in ["imageé/png", "🎨🎨png"] {
            prop_assert!(normalized_image_media_type(straddler).is_none());
            let answered = CallAnswered {
                parts: vec![Part::Image {
                    media_type: straddler.to_owned(),
                    image: ImageContent::Base64 {
                        data: "aGVsbG8=".to_owned(),
                    },
                }],
                finish: Finish::Stop,
                usage: None,
                served: served.clone(),
                partial: None,
            };
            prop_assert_eq!(
                extract_painted_image(&answered).unwrap_err().word,
                words::PAINT_UNREADABLE
            );
        }
    }
}

#[test]
fn bind_prompt_and_draft_request_helpers_hold_their_shapes() {
    use crate::forms::DraftKey;
    use crate::model_calls::{
        draft_request_json, normalized_image_media_type, paint_prompt_parts, painted_file_name,
        parse_bind,
    };
    use crate::words;
    use forms_model_call::{Bind, ImageContent, Part};

    assert_eq!(parse_bind("image").unwrap(), Bind::Role("image".to_owned()));
    assert_eq!(
        parse_bind("role:painter").unwrap(),
        Bind::Role("painter".to_owned())
    );
    assert_eq!(
        parse_bind("purpose:chat").unwrap(),
        Bind::Purpose("chat".to_owned())
    );
    assert_eq!(parse_bind("").unwrap_err().word, words::INPUT_UNREADABLE);
    assert_eq!(
        parse_bind("other:x").unwrap_err().word,
        words::INPUT_UNREADABLE
    );

    let parts = paint_prompt_parts(
        "  in chalk  ",
        "  a fox  ",
        Some(("image/png".to_owned(), vec![1, 2, 3])),
    )
    .expect("prompt parts");
    assert_eq!(
        parts,
        vec![
            Part::Text {
                text: "  in chalk  ".to_owned(),
                signature: None,
            },
            Part::Text {
                text: "  a fox  ".to_owned(),
                signature: None,
            },
            Part::Image {
                media_type: "image/png".to_owned(),
                image: ImageContent::Base64 {
                    data: "AQID".to_owned(),
                },
            },
        ]
    );
    assert_eq!(
        paint_prompt_parts("   ", "", None).unwrap_err().word,
        words::INPUT_UNREADABLE
    );

    assert_eq!(
        normalized_image_media_type("IMAGE/PNG; charset=binary").as_deref(),
        Some("image/png")
    );
    assert!(normalized_image_media_type("application/pdf").is_none());
    assert_eq!(
        painted_file_name("Chalk Fox!", "image/webp"),
        "chalk-fox.webp"
    );
    assert_eq!(painted_file_name("", "image/png"), "avatar.png");

    let keys = vec![DraftKey {
        key: "bg".to_owned(),
        about: "background".to_owned(),
    }];
    let look = BTreeMap::from([("bg".to_owned(), "#111".to_owned())]);
    let raw = draft_request_json("warm study", &keys, Some((&look, "chalk")));
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid json");
    let obj = parsed.as_object().expect("json object");
    assert_eq!(obj.len(), 3);
    assert_eq!(obj["words"], "warm study");
    assert_eq!(
        obj["from"],
        serde_json::json!({"look": {"bg": "#111"}, "style": "chalk"})
    );
}

/// The declaration under its VERSION, on one line (row pack-declaration-pin, q56): see `packs/declaration_pin.rs`.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.5.0 ad4d0bcfda172d50255c089037ad1ff8272d4b05d0bd9012ac25ec75adb6c8d8",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
