//! The declaration, file validation and wire ceilings.

use crate::*;
use core_pack::{CORE, put_together, validate};
use core_pack_api::{CompiledBody, Declaration, Version};

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let decl = declaration();
    validate(&decl).expect("the lens pack's declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERRORS {
        assert!(decl.words.error_words.contains(word));
    }
}

#[test]
fn the_key_that_names_the_filler_of_lens_live_is_risky_and_a_member_and_a_delegate_hold_no_withdrawal() {
    use core_pack_api::decls::grant::roles;
    use core_pack_api::decls::setting::SetBy;
    let decl = declaration();
    for risky in [keys::LIVE_FILLER, keys::REFUSE_ADDRESSES_IN_LEAVES] {
        assert_eq!(decl.keys.iter().find(|key| key.name == risky).map(|key| key.set_by), Some(SetBy::Risky), "{risky}");
    }
    let holds = |role: &core_pack_api::base::register::Name, verb: &core_pack_api::base::register::Name| decl.words.role_presets.iter().find(|preset| &preset.role == role).is_some_and(|preset| preset.powers.contains(verb));
    assert!(holds(&roles::ADMIN, &verbs::WITHDRAW));
    for role in [roles::MEMBER, roles::DELEGATE] {
        assert!(!holds(&role, &verbs::WITHDRAW), "a withdrawal has no way back by a verb: not in the preset");
        for verb in [verbs::RENDER, verbs::PROPOSE, verbs::CARD_EMIT, verbs::CARD_READ] {
            assert!(holds(&role, &verb), "the brief's read, propose and card stay: {verb}");
        }
    }
    assert_eq!(decl.words.receipt_words, words::RECEIPTS);
}

#[test]
fn the_pack_goes_into_a_build_beside_the_core_with_no_change_to_it() {
    let mut core = Declaration::new(CORE, Version::new(0, 0, 1));
    core.kinds = core_memory::kinds();
    let tables = put_together(&core, &[declaration()]).expect("the pack fits a build of the core");
    assert_eq!(tables.verbs_of(&PACK).count(), declaration().verbs.len());
    assert_eq!(tables.kinds.owner_of(&kinds::LENS), Some(&PACK));
    let holds = |verb: &core_pack_api::base::register::Name| tables.verbs.get(verb).expect("declared").holds_on_silence;
    assert!(!holds(&verbs::RENDER), "a read is never asked");
    assert!(!holds(&verbs::PROPOSE), "a proposal is undone by a withdrawal");
}

#[test]
fn lens_slots_shares_lens_lists_power_and_declares_its_page_setting() {
    use core_pack_api::decls::grant::roles;
    use core_pack_api::decls::setting::{CompareRule, Value};
    use core_pack_api::{Access, Callers, PlaceFrom};

    let decl = declaration();
    let list = decl.verbs.iter().find(|v| v.name == verbs::LIST).expect("lens.list");
    let slots = decl.verbs.iter().find(|v| v.name == verbs::SLOTS).expect("lens.slots");
    assert_eq!(slots.power, verbs::LIST);
    assert_eq!(slots.power, list.power);
    assert_eq!(slots.access, Access::Read);
    assert_eq!(slots.place, PlaceFrom::Call);
    assert_eq!(slots.callers, Callers::HoldersOfPower);
    assert!(slots.effects.is_empty());
    for role in [roles::ADMIN, roles::MEMBER, roles::DELEGATE] {
        let preset = decl.words.role_presets.iter().find(|p| p.role == role).expect("preset");
        assert!(preset.powers.contains(&verbs::LIST), "{role} holds lens.list");
        assert!(!preset.powers.contains(&verbs::SLOTS), "lens.slots introduces no new power");
    }
    let key = decl
        .keys
        .iter()
        .find(|k| k.name == keys::SLOTS_PAGE_MAX)
        .expect("lens.slots.page_max");
    assert_eq!(key.default, Value::Int(200));
    assert_eq!(key.strictest, Value::Int(0));
    assert_eq!(key.rule, CompareRule::SmallerIsStricter);
}

mod bounds {
    use crate::wire::bounds::{NEWTYPE_STATE_PATH, NEWTYPE_TEXT, NEWTYPE_TOKEN, STATE_PATH_PREFIX_BYTES, WireBounds, check_wire_bounds};
    use proptest::prelude::*;
    use serde::{Serialize, Serializer};

    /// A part as the wire serializes it: a newtype struct of a known name around its text.
    struct Part(&'static str, String);

    impl Serialize for Part {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_newtype_struct(self.0, &self.1)
        }
    }

    #[derive(Serialize)]
    struct Nested {
        plain: String,
        parts: Vec<Option<Part>>,
        pair: (u8, Part),
    }

    fn nested(name: &'static str, len: usize) -> Nested {
        Nested { plain: "x".repeat(1_000_000), parts: vec![None, Some(Part(name, "a".repeat(len)))], pair: (1, Part(name, String::new())) }
    }

    proptest! {
        /// A text, a token and a `$state` path are within their bound exactly up to it, wherever they sit in a
        /// value; a plain string of any length is no bounded part.
        #[test]
        fn a_part_is_within_its_bound_exactly_up_to_it(text_max in 0usize..300, token_max in 0usize..300, len in 0usize..320) {
            let bounds = WireBounds { text_max, token_max, prop_expression_depth: 8 };
            prop_assert_eq!(check_wire_bounds(&nested(NEWTYPE_TEXT, len), &bounds).is_ok(), len <= text_max);
            prop_assert_eq!(check_wire_bounds(&nested(NEWTYPE_TOKEN, len), &bounds).is_ok(), len <= token_max);
            prop_assert_eq!(check_wire_bounds(&nested(NEWTYPE_STATE_PATH, len), &bounds).is_ok(), len <= token_max + STATE_PATH_PREFIX_BYTES);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The check of a lens file: pure, a file and the bounds in.

pub(crate) mod file {
    use crate::{body, keys, verbs};
    use crate::forms::Checked;
    use core_pack_api::base::register::Refusal;
    use core_pack_api::decls::setting::Value;
    use proofs_host::{decode, log_place};
    use proofs_host::models::{BodyAlone, call_of_a_person, encode};
    use serde_json::json;
    use crate::forms::{LensFile, ReadDecl, ReadRole, Slot};
    use crate::wire::atom::{LensAtom, LensNode, LensText, LensTextSpan, SectionAtom, TextBlockAtom};
    use crate::wire::bounds::WireBounds;
    use crate::wire::generated_ui::GeneratedLens;
    use crate::wire::wire_ids::{LensAtomId, LensHandleName, LensHandleRef, LensHandleRole};
    use crate::{PACK, words};
    use core_pack_api::base::register::Name;
    use proptest::prelude::*;

    fn text(words: &str) -> LensText {
        LensText::new(words).expect("a text")
    }

    pub(crate) fn leaf(id: &str, words: &str, handle: Option<&str>) -> LensNode {
        let mut node = LensNode::with_fallback_text(LensAtomId::new(id).expect("an id"), LensAtom::TextBlock(TextBlockAtom { spans: vec![LensTextSpan::Literal(text(words))] }), text("words"));
        node.bindings = handle.map(|name| LensHandleRef { name: LensHandleName::new(name).expect("a handle"), role: LensHandleRole::EntitySet }).into_iter().collect();
        node
    }

    pub(crate) fn file(children: Vec<LensNode>, reads: &[&str]) -> LensFile {
        let mut root = LensNode::with_fallback_text(LensAtomId::new("root").expect("an id"), LensAtom::DossierSection(SectionAtom { title: text("title"), lines: Vec::new() }), text("title"));
        root.children = children;
        let tree = serde_json::to_string(&GeneratedLens::new(root).expect("a tree")).expect("plain data");
        let read = |handle: &&str| ReadDecl { handle: handle.to_string(), role: ReadRole::EntitySet, verb: Name::new("memory.read_by_kind"), args: Vec::new(), place_in_frame: false };
        LensFile { slot: Slot { pack: PACK, view: "view".into() }, tree, reads: reads.iter().map(read).collect(), actions: Vec::new(), intent: String::new() }
    }

    fn check(file: &LensFile, guard: bool, depth: usize) -> Result<Checked, Refusal> {
        let settings = [
            (keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(guard)),
            (keys::TEXT_MAX, Value::Int(16384)),
            (keys::TOKEN_MAX, Value::Int(128)),
            (keys::PROP_EXPRESSION_DEPTH, Value::Int(depth as i64)),
        ];
        let cx = call_of_a_person(log_place(), 2, settings.into());
        let lens = body();
        let call = BodyAlone::new(&lens, cx, Default::default(), []);
        let answer = call.call(&verbs::CHECK, encode(file))?;
        Ok(decode(&answer.output))
    }

    fn at_bound(file: &LensFile, guard: bool) -> Result<Checked, Refusal> {
        check(file, guard, WireBounds::TODAY.prop_expression_depth)
    }

    // Bad atom shapes must reach the check verb before a typed decoder sees them.
    fn with_atom(kind: &str, props: serde_json::Value) -> LensFile {
        let mut one = file(vec![leaf("a", "x", None)], &[]);
        let atom = json!({"kind":"text_block","props":{"spans":[{"type":"literal","value":"x"}]}});
        let raw = json!({"kind":kind,"props":props});
        assert!(one.tree.contains(&atom.to_string()));
        one.tree = one.tree.replace(&atom.to_string(), &raw.to_string());
        one
    }

    #[test]
    fn an_expression_nested_deeper_than_the_setting_is_refused_at_the_door() {
        let card = |depth| {
            let value = (0..depth).fold(
                json!(1),
                |item, _| json!({"$cond":true,"$then":item,"$else":0}),
            );
            with_atom(
                "component",
                json!({"catalog":"my_app","name":"chart","props":{"value":value}}),
            )
        };
        at_bound(&card(2), true).unwrap();
        let deep = card(20);
        let refusal = at_bound(&deep, true).unwrap_err();
        assert_eq!(refusal.word, words::OVER_BOUND);
        assert!(
            refusal.why.contains("lens.prop_expression_depth"),
            "{}",
            refusal.why
        );
        check(&deep, true, WireBounds::CEILING.prop_expression_depth).unwrap();
    }

    #[test]
    fn a_media_atom_holds_a_handle_of_the_vault_and_no_address_even_with_the_guard_off() {
        let url = "https://example.org/a.png";
        let media = |handle: &str| json!({"handle": handle,"alt":"a picture"});
        let mut extra = media("photo-1");
        extra["url"] = json!(url);
        for (props, off, on) in [
            (media("photo-1"), None, None),
            (
                media(url),
                Some(words::TREE_REFUSED),
                Some(words::ADDRESS_IN_LEAF),
            ),
            (
                extra,
                Some(words::TREE_REFUSED),
                Some(words::ADDRESS_IN_LEAF),
            ),
            (media("www.example.org"), None, Some(words::ADDRESS_IN_LEAF)),
        ] {
            let file = with_atom("media", props);
            for (guard, expected) in [(false, off), (true, on)] {
                assert_eq!(
                    at_bound(&file, guard).err().map(|e| e.word),
                    expected,
                    "{guard}: {}",
                    file.tree
                );
            }
        }
    }

    #[test]
    fn todays_bound_refuses_a_view_a_read_handle_and_an_action_command_of_129_bytes() {
        use crate::forms::ActionDecl;
        let long = |bytes: usize| "a".repeat(bytes);
        let plain = || file(vec![leaf("a", "words", None)], &[]);
        let action = |command: String| ActionDecl {
            command,
            verb: Name::new("notes.archive"),
            input: Vec::new(),
        };
        let cases: [fn(&mut LensFile, String); 3] = [
            |file, token| file.slot.view = token,
            |file, token| file.reads[0].handle = token,
            |file, token| file.actions[0].command = token,
        ];
        for set in cases {
            let with = |bytes: usize| {
                let mut file = file(vec![leaf("a", "words", None)], &["notes"]);
                file.actions = vec![action("go".into())];
                set(&mut file, long(bytes));
                file
            };
            assert!(at_bound(&with(128), true).is_ok());
            let refusal = at_bound(&with(129), true)
                .err()
                .expect("a token of 129 bytes");
            assert_eq!(refusal.word, words::OVER_BOUND);
            assert!(refusal.why.contains("lens.token_max"), "{}", refusal.why);
        }
        assert!(at_bound(&plain(), true).is_ok());
    }

    fn literal(text: &str) -> LensFile {
        file(vec![leaf("a", text, None)], &[])
    }

    fn refused_address(address: &str) -> Refusal {
        let input = literal(address);
        let error = at_bound(&input, true).unwrap_err();
        assert_eq!(error.word, words::ADDRESS_IN_LEAF, "{address:?}");
        at_bound(&input, false).unwrap();
        error
    }

    #[test]
    fn the_guard_refuses_a_numbered_host_with_a_path_or_a_port_localhost_with_a_path_and_a_mark_behind_a_control_character()
     {
        for address in [
            "169.254.169.254/latest/meta-data",
            "ask 10.0.0.1:8080/x",
            "10.0.0.1:8080",
            "see localhost/x",
            "9gag.example:80",
            "\u{1}javascript:alert(1)",
            "x \u{1f}file:/etc/hosts",
            "\u{2}//host.example/x",
            "<scr\u{3}ipt>",
        ] {
            refused_address(address);
        }
        for plain in [
            "version 1.2.3.4 of it",
            "the gateway is 10.0.0.1",
            "at 12:30",
            "see note.txt: it says so",
            "localhost is this machine",
        ] {
            at_bound(&literal(plain), true).unwrap();
        }
    }

    #[test]
    fn the_guard_refuses_a_listed_mark_split_by_a_tab_a_line_feed_or_a_carriage_return_and_two_plain_lines_stay_plain()
     {
        for (address, mark, word) in [
            ("javascript\t:alert(1)", "javascript:", "javascript:alert"),
            ("data\n:text/html,x", "data:", "data:text/html"),
            ("mailto\r:a@b.example", "mailto:", "mailto:a@b.example"),
            (
                "Jav\tascript\r\n:alert(1)",
                "javascript:",
                "javascript:alert",
            ),
            ("see /\n/host.example/x", "//", "//host.example/x"),
        ] {
            let refusal = refused_address(address);
            assert!(
                refusal
                    .why
                    .contains(&format!("holds `{mark}` in the word `{word}`:")),
                "{}",
                refusal.why
            );
            assert!(
                refusal.why.contains("lens.refuse_addresses_in_leaves"),
                "{}",
                refusal.why
            );
        }
        for plain in [
            "Summary:\nrevenue is up",
            "Revenue\tQ3:\r\n12 rows",
            "we meet\n12:30 at the gate",
            "thanks\n:D",
            "the metadata\n:3 rows",
            "a/\nb and/\tor",
        ] {
            at_bound(&literal(plain), true).unwrap();
        }
        for listed in ["Data:\nrevenue", "Data: 3 rows"] {
            let refusal = refused_address(listed);
            assert!(
                refusal.why.contains("holds `data:` in the word `data:`:"),
                "{}",
                refusal.why
            );
        }
    }

    proptest! {
        #[test]
        fn a_word_shaped_as_a_scheme_and_what_it_names_is_refused_in_every_form(
            before in "[a-z ]{0,8}",
            end in prop::sample::select(vec![" ", ">", ")", "]", "(", "=", "\"", ";"]),
            scheme in "[a-z][a-z0-9+.-]{0,6}",
            slashes in prop::sample::select(vec!["", "/", "//", "\\", "\\\\"]),
            rest in "[a-z0-9]{1,8}",
        ) {
            refused_address(&format!("{before}{end}{scheme}:{slashes}{rest}"));
        }

        #[test]
        fn the_fingerprint_of_the_reads_does_not_change_with_the_layout(
            leaves in 1usize..6, words in "[a-z ]{0,24}",
        ) {
            let fingerprint = |n,reads:&[&str]| {
                let children = (0..n).map(|i| {
                    leaf(&format!("leaf{i}"), &words, (i == 0).then_some("notes"))
                }).collect();
                at_bound(&file(children, reads), true).unwrap().fingerprint
            };
            let one = fingerprint(1,&["notes"]);
            prop_assert_eq!(one, fingerprint(leaves,&["notes"]));
            prop_assert_ne!(one, fingerprint(leaves,&["notes","other"]));
        }

        #[test]
        fn a_standalone_theme_token_passes_and_any_malformed_or_embedded_form_is_refused(
            first in "[a-zA-Z0-9]",
            rest in "[a-zA-Z0-9_.-]{0,63}",
            lead in prop::sample::select(vec!['.', '_', '-']),
            bad_ch in prop::sample::select(vec![
                '/', '\\', ':', '@', '?', '#', ' ', '\t', '\n', '\r',
            ]),
            bad_prefix in prop::sample::select(vec!["TOKEN", "Token", "toKen"]),
            prose in "[a-z]{1,8}",
            extra in "[a-zA-Z0-9]{1,16}",
        ) {
            let role = format!("{first}{rest}");
            let token = format!("token:{role}");
            if role.contains("..") {
                refused_address(&token);
            } else {
                at_bound(&literal(&token),true).unwrap();
            }
            for bad in [
                format!("token:{lead}{rest}"),
                format!("token:{first}{bad_ch}{rest}"),
                format!("{bad_prefix}:{role}"),
                format!("{prose} {token}"),
                format!("{token} {prose}"),
                format!("token:{}{extra}", "a".repeat(64)),
            ] {
                refused_address(&bad);
            }
        }
    }
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.8.0 bbcfcea0a4cb56f13fb1b104da67c0fd8d1f60ccfdec0fb20e847fe7ed034890");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod limits {
    use crate::keys;
    use crate::wire::bounds::LensLimits;
    use crate::wire::generated_ui::*;
    use GeneratedUiJsonPatchOperation as Op;
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::setting::Value as Setting;
    use serde_json::{Value, json};

    fn boundary(key: Name, seed: usize, check: impl Fn(LensLimits, usize) -> Result<(), String>) {
        let declaration = crate::declaration();
        let declared = declaration.keys.iter().find(|k| k.name == key).unwrap();
        assert_eq!(declared.default, Setting::Int(seed as i64));
        let resolved = |value| LensLimits::resolve(&[(key.clone(), value)].into());
        check(LensLimits::SEED, seed - 1).unwrap();
        let refusal = check(LensLimits::SEED, seed + 1).unwrap_err();
        assert!(refusal.contains(key.as_str()), "{refusal}");
        check(resolved(Setting::Int(seed as i64 + 1)), seed + 1).unwrap();
        check(resolved(Setting::Absent), seed + 1).unwrap();
        assert!(
            check(resolved(Setting::Int(1)), seed - 1)
                .unwrap_err()
                .contains(key.as_str())
        );
    }

    #[test]
    fn resolved_settings_allow_one_extra_only_while_the_ceiling_is_raised() {
        use core_pack_api::base::register::Refusal;
        type Check = fn(&LensLimits, usize, usize) -> std::result::Result<(), Refusal>;
        for (check, first, second) in [
            (
                LensLimits::card as Check,
                (keys::CARD_ROWS_MAX, 4096),
                (keys::CARD_BYTES_MAX, 67_108_864),
            ),
            (
                LensLimits::file,
                (keys::FILE_BYTES_MAX, 8_388_608),
                (keys::FILE_READS_MAX, 4096),
            ),
            (
                LensLimits::surface,
                (keys::SURFACE_PRIMITIVES_MAX, 256),
                (keys::SURFACE_COMPONENTS_MAX, 1024),
            ),
        ] {
            boundary(first.0, first.1, |p, n| check(&p, n, 0).map_err(|e| e.why));
            boundary(second.0, second.1, |p, n| {
                check(&p, 0, n).map_err(|e| e.why)
            });
        }
        boundary(keys::STREAM_TEXT_BYTES_MAX, 4_194_304, |p, n| {
            GeneratedUiStream::with_limits(p)
                .push_json(&"x".repeat(n))
                .map_err(|e| e.to_string())
        });
        boundary(keys::PATCH_OPS_MAX, 4096, |p, n| {
            let ops = vec![
                Op::Test {
                    path: String::new(),
                    value: Value::Null
                };
                n
            ];
            apply_json_patch_with_limits(&mut Value::Null, &ops, &p).map_err(|e| e.to_string())
        });
        boundary(keys::PATCH_COPIED_VALUES_MAX, 1_048_576, |p, n| {
            let mut doc = json!({"items":vec![0;1023]});
            let mut ops = vec![
                Op::Copy {
                    from: "/items".into(),
                    path: "/copy".into()
                };
                n / 1024
            ];
            ops.extend(vec![
                Op::Copy {
                    from: "/items/0".into(),
                    path: "/one".into()
                };
                n % 1024
            ]);
            let result = apply_json_patch_with_limits(&mut doc, &ops, &p);
            if result.is_err() {
                assert!(doc.get("copy").is_none());
            }
            result.map_err(|e| e.to_string())
        });
        boundary(keys::DRAWING_NODES_MAX, 4096, |p, n| {
            let svg = format!("<svg>{}</svg>", "<g/>".repeat(n - 1));
            lower_svg_to_drawing(&svg, "Groups", &p)
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        boundary(keys::DRAWING_PATH_BYTES_MAX, 1_048_576, |p, n| {
            let svg = format!("<svg><path d='M0 0{}'/></svg>", " ".repeat(n - 4));
            lower_svg_to_drawing(&svg, "Path", &p)
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        boundary(keys::DRAWING_FILTERS_MAX, 64, |p, n| {
            let svg = format!("<svg>{}</svg>", "<filter/>".repeat(n));
            lower_svg_to_drawing(&svg, "Layers", &p)
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        boundary(keys::EXPRESSION_WORK_MAX, 10_000, |p, n| {
            let component: GeneratedUiComponentAtom = serde_json::from_value(json!({
                "catalog":"app", "name":"Counter",
                "props":{"total":{"$computed":"sum","args":{"of":vec![1;n-4]}}}
            }))
            .unwrap();
            p.check(&component).map_err(|e| e.to_string())
        });
    }
}
