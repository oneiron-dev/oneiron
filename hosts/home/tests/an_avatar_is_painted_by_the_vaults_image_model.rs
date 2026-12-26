//! End-to-end Gate tests for `an-avatar-is-painted-by-the-vaults-image-model` (with theme draft
//! folded in): `themes.paint`, `themes.can_paint`, `themes.draft`, and `themes.can_draft`.
//!
//! No outside call is made in any test: an in-process `model.slot` stand-in filler captures every
//! `SlotRequest` and answers scripted `SlotAnswer` values through the real Gate, `pack-themes`,
//! `pack-artifacts`, and `pack-model-routing` on `proofs_host::Vault`.

use core_line::{Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach, powers, roles};
use core_pack_api::decls::setting::{SettingPlace, Value as SettingValue};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Change, Op, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_artifacts::forms::{BytesRead, FileSeen, ListAsked, ReadAsked, Upload, Uploaded};
use pack_artifacts::verbs as artifact_verbs;
use pack_model_routing::UNIT_MICRO_USD;
use pack_model_routing::forms::{
    CacheWindows, CallKind, Finish, ImageContent, Locality, Model, ModelHere, Offer, PaidBy, Part,
    PassedOver, Prices, Provider, Role, RowsChanged, SlotAnswer, SlotDescribed, SlotRequest,
    Terminal, Unable, names as model_form,
};
use pack_model_routing::words as model_words;
use pack_model_routing::{keys as model_keys, port as model_port, verbs as model_verbs};
use pack_themes::forms::{
    CanServe, DraftArgs, DraftKey, Face, FaceSeen, Nothing, PaintArgs, Painted, RegisterArgs,
    ThemeDraft, ThemeList, ThemeRef, ThemeSeen, Worn,
};
use pack_themes::{
    keys as theme_keys, kinds as theme_kinds, verbs as theme_verbs, words as theme_words,
};
use proofs_host::{Build, KeyHandle, Vault, log_place, refused};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

const STAND_IN_PACK: Name = Name::new("themes_slot_stand_in");
const STAND_IN_DESCRIBE: Name = Name::new("themes_slot_stand_in.describe");
const STAND_IN_SERVE: Name = Name::new("themes_slot_stand_in.serve");
const STAND_IN_EFFECT: Name = Name::new("themes_slot_stand_in.served");
const STAND_IN_UNREADABLE: Name = Name::new("themes_slot_stand_in.unreadable");

const IMAGE_MODEL_WIRE: &str = "stand-in-image";
const TEXT_MODEL_WIRE: &str = "stand-in-text";
const IMAGE_OFFER: &str = "offer-image-free";
const TEXT_OFFER: &str = "offer-text-free";
const PAID_IMAGE_OFFER: &str = "offer-image-paid";
const PAID_TEXT_OFFER: &str = "offer-text-paid";

const PNG_PAINTED: &[u8] = b"\x89PNG\r\n\x1a\npainted-avatar-bytes-v1";
const PNG_REF: &[u8] = b"\x89PNG\r\n\x1a\nreference-portrait-public";
const PNG_SECRET: &[u8] = b"\x89PNG\r\n\x1a\nreference-portrait-held-only-wren";

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn b64_decode(text: &str) -> Vec<u8> {
    fn val(b: u8) -> u32 {
        match b {
            b'A'..=b'Z' => u32::from(b - b'A'),
            b'a'..=b'z' => u32::from(b - b'a' + 26),
            b'0'..=b'9' => u32::from(b - b'0' + 52),
            b'+' => 62,
            b'/' => 63,
            other => panic!("invalid base64 byte: {other}"),
        }
    }
    let raw = text.as_bytes();
    assert_eq!(raw.len() % 4, 0, "base64 length multiple of 4");
    let mut out = Vec::with_capacity(raw.len() / 4 * 3);
    for chunk in raw.chunks_exact(4) {
        let n = (val(chunk[0]) << 18)
            | (val(chunk[1]) << 12)
            | (if chunk[2] == b'=' { 0 } else { val(chunk[2]) } << 6)
            | (if chunk[3] == b'=' { 0 } else { val(chunk[3]) });
        out.push(((n >> 16) & 0xff) as u8);
        if chunk[2] != b'=' {
            out.push(((n >> 8) & 0xff) as u8);
        }
        if chunk[3] != b'=' {
            out.push((n & 0xff) as u8);
        }
    }
    out
}

#[derive(Default)]
struct StandInState {
    models: Vec<ModelHere>,
    replies: VecDeque<SlotAnswer>,
    heard: Vec<SlotRequest>,
}

/// Stand-in filler of `model.slot` for both `CallKind::Image` and `CallKind::Generate`.
#[derive(Clone, Default)]
struct StandInSlot(Arc<Mutex<StandInState>>);

impl StandInSlot {
    fn with_models(models: Vec<ModelHere>) -> Self {
        Self(Arc::new(Mutex::new(StandInState {
            models,
            replies: VecDeque::new(),
            heard: Vec::new(),
        })))
    }

    fn push_reply(&self, answer: SlotAnswer) {
        self.0.lock().expect("slot lock").replies.push_back(answer);
    }

    fn push_image(&self, media_type: &str, bytes: &[u8]) {
        self.push_reply(SlotAnswer::Served {
            parts: vec![Part::Image {
                media_type: media_type.to_owned(),
                image: ImageContent::Base64 {
                    data: b64_encode(bytes),
                },
            }],
            terminal: Terminal {
                finish: Finish::Stop,
                usage: None,
                model_answered: Some(IMAGE_MODEL_WIRE.to_owned()),
                partial: None,
            },
        });
    }

    fn push_text(&self, text: &str, finish: Finish) {
        self.push_reply(SlotAnswer::Served {
            parts: vec![Part::Text {
                text: text.to_owned(),
                signature: None,
            }],
            terminal: Terminal {
                finish,
                usage: None,
                model_answered: Some(TEXT_MODEL_WIRE.to_owned()),
                partial: None,
            },
        });
    }

    fn heard(&self) -> Vec<SlotRequest> {
        self.0.lock().expect("slot lock").heard.clone()
    }

    fn declaration() -> Declaration {
        let mut d = Declaration::new(STAND_IN_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: STAND_IN_EFFECT,
            guarded: false,
        }];
        let describe = VerbDecl::read(
            STAND_IN_DESCRIBE,
            model_form::NOTHING,
            model_form::SLOT_DESCRIBED,
        )
        .filling(model_port::SLOT, model_port::DESCRIBE);
        let mut serve = VerbDecl::write(
            STAND_IN_SERVE,
            model_form::SLOT_REQUEST,
            model_form::SLOT_ANSWER,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[STAND_IN_EFFECT],
        )
        .filling(model_port::SLOT, model_port::SERVE);
        serve.answer_not_kept = true;
        d.verbs = vec![describe, serve];
        d.ports_filled = vec![model_port::SLOT];
        d.grant_asked.powers = [STAND_IN_DESCRIBE, STAND_IN_SERVE].into_iter().collect();
        d.words.error_words = vec![STAND_IN_UNREADABLE];
        d
    }
}

struct StandInBody {
    declaration: Declaration,
    slot: StandInSlot,
}

impl CompiledBody for StandInBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = |_| {
            Refusal::new(
                STAND_IN_UNREADABLE,
                "stand-in request did not decode as model.slot form",
            )
        };
        let args = postcard::from_bytes::<ActInput>(input).map_err(bad)?.args;
        let output = if *name == STAND_IN_DESCRIBE {
            let models = self.slot.0.lock().expect("slot lock").models.clone();
            postcard::to_allocvec(&SlotDescribed {
                models,
                serve_keeps_no_answer: true,
            })
        } else {
            let req: SlotRequest = postcard::from_bytes(&args).map_err(bad)?;
            let mut state = self.slot.0.lock().expect("slot lock");
            state.heard.push(req);
            let answer = state
                .replies
                .pop_front()
                .expect("test scripted a reply for every sent slot request");
            postcard::to_allocvec(&answer)
        };
        Ok(Answer {
            output: output.expect("slot answer encodes"),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn world(tag: &str) -> Place {
    Place::whole_world(Id::of(
        Purpose::new("themes.paint.tests"),
        &[tag.as_bytes()],
    ))
}

fn open_vault() -> (Vault, StandInSlot) {
    let slot = StandInSlot::with_models(vec![
        ModelHere {
            model: IMAGE_MODEL_WIRE.to_owned(),
            ready: true,
            kinds: vec![CallKind::Image],
        },
        ModelHere {
            model: TEXT_MODEL_WIRE.to_owned(),
            ready: true,
            kinds: vec![CallKind::Generate],
        },
    ]);
    let stand_in_decl = StandInSlot::declaration();
    let build = Build::default()
        .with_pack(pack_themes::declaration(), pack_themes::body())
        .with_pack(pack_artifacts::declaration(), pack_artifacts::body())
        .with_pack(
            pack_model_routing::declaration(),
            pack_model_routing::body(),
        )
        .with_pack(
            stand_in_decl.clone(),
            StandInBody {
                declaration: stand_in_decl.clone(),
                slot: slot.clone(),
            },
        );
    let mut vault = Vault::open(build);
    vault.install(&pack_themes::declaration());
    vault.install(&pack_artifacts::declaration());
    vault.install(&pack_model_routing::declaration());
    vault.install(&stand_in_decl);
    (vault, slot)
}

fn register_catalogue(vault: &mut Vault, place: Place) {
    let provider = Provider {
        name: "standin".to_owned(),
        filler: STAND_IN_PACK,
        locality: Locality::OnDevice,
        host: None,
        base_path: String::new(),
        login: None,
        codecs: BTreeMap::from([
            (CallKind::Image, "standin.image".to_owned()),
            (CallKind::Generate, "standin.text".to_owned()),
        ]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let image_model = Model {
        id: "family/painter".to_owned(),
        kinds: vec![CallKind::Image],
        takes_images: true,
        takes_audio: false,
        context_tokens: 8_192,
        max_output_tokens: 0,
        prices: Prices {
            image: 40_000,
            ..Prices::default()
        },
        descriptions: ["stand-in image".into(), "".into(), "".into(), "".into()],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let text_model = Model {
        id: "family/drafter".to_owned(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 32_768,
        max_output_tokens: 4_096,
        prices: Prices {
            input: 1_000,
            output: 2_000,
            ..Prices::default()
        },
        descriptions: ["stand-in text".into(), "".into(), "".into(), "".into()],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offers = [
        Offer {
            name: IMAGE_OFFER.to_owned(),
            model: image_model.id.clone(),
            provider: provider.name.clone(),
            wire_model: IMAGE_MODEL_WIRE.to_owned(),
            kinds: vec![CallKind::Image],
            paid: PaidBy::Free,
        },
        Offer {
            name: TEXT_OFFER.to_owned(),
            model: text_model.id.clone(),
            provider: provider.name.clone(),
            wire_model: TEXT_MODEL_WIRE.to_owned(),
            kinds: vec![CallKind::Generate],
            paid: PaidBy::Free,
        },
        Offer {
            name: PAID_IMAGE_OFFER.to_owned(),
            model: image_model.id.clone(),
            provider: provider.name.clone(),
            wire_model: IMAGE_MODEL_WIRE.to_owned(),
            kinds: vec![CallKind::Image],
            paid: PaidBy::Use,
        },
        Offer {
            name: PAID_TEXT_OFFER.to_owned(),
            model: text_model.id.clone(),
            provider: provider.name.clone(),
            wire_model: TEXT_MODEL_WIRE.to_owned(),
            kinds: vec![CallKind::Generate],
            paid: PaidBy::Use,
        },
    ];
    let _: RowsChanged = vault.owner(model_verbs::PROVIDER_PUT, &provider, place);
    let _: RowsChanged = vault.owner(model_verbs::MODEL_PUT, &image_model, place);
    let _: RowsChanged = vault.owner(model_verbs::MODEL_PUT, &text_model, place);
    for offer in offers {
        let _: RowsChanged = vault.owner(model_verbs::OFFER_PUT, &offer, place);
    }
    let _: RowsChanged = vault.owner(model_verbs::HERE_REPORT, &(), place);
}

fn bind_roles(vault: &mut Vault, bindings: &[(&str, &[&str])]) {
    let map: BTreeMap<String, SettingValue> = bindings
        .iter()
        .map(|(role, offers)| {
            let list = offers
                .iter()
                .map(|o| SettingValue::Text((*o).to_owned()))
                .collect();
            ((*role).to_owned(), SettingValue::List(list))
        })
        .collect();
    vault.put_setting(model_keys::ROLES, SettingValue::Map(map));
}

fn register_theme(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    place: Place,
    name: &str,
    style: &str,
    look: &[(&str, &str)],
) -> ThemeRef {
    let args = RegisterArgs {
        name: name.to_owned(),
        look: look
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        style: style.to_owned(),
    };
    vault.done_by(who, theme_verbs::REGISTER, &args, place)
}

fn upload_png(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    place: Place,
    name: &str,
    bytes: &[u8],
) -> Uploaded {
    let req = Upload {
        file: None,
        name: name.to_owned(),
        media_type: "image/png".to_owned(),
        bytes: bytes.to_vec(),
        fork_from: None,
        made_from: None,
    };
    vault.done_by(who, artifact_verbs::UPLOAD, &req, place)
}

fn list_files(vault: &mut Vault, who: Option<KeyHandle>, place: Place) -> Vec<FileSeen> {
    let req = ListAsked {
        after: None,
        count: 64,
    };
    vault.done_by(who, artifact_verbs::LIST, &req, place)
}

fn stamp_readers_on_keys(vault: &mut Vault, keys: &[RowKey], readers: Readers) {
    vault.close();
    {
        let (store, mut writer) = vault.machine.closed_store_with_writer();
        let snap = store.snapshot();
        let ops: Vec<Op> = keys
            .iter()
            .map(|key| {
                let row = snap.get(key).expect("row stands before reader stamp");
                Op::Put {
                    key: key.clone(),
                    row: Row {
                        readers: Some(readers.clone()),
                        ..row
                    },
                }
            })
            .collect();
        writer
            .apply(Change {
                expects: Vec::new(),
                ops,
            })
            .expect("readers stamped");
    }
    vault.reopen();
}

#[test]
fn an_image_offer_that_serves_paints_one_avatar_the_worn_read_hands() {
    let (mut vault, slot) = open_vault();
    let home = log_place();
    register_catalogue(&mut vault, home);
    bind_roles(&mut vault, &[("image", &[IMAGE_OFFER])]);
    let wren = vault.let_in("wren", Some(home));

    let theme = register_theme(
        &mut vault,
        Some(wren.key),
        home,
        "slate",
        "dry chalk on dark slate",
        &[("bg", "#1c2026")],
    );
    let _: ThemeRef = vault.owner(theme_verbs::PLACE_WEAR, &theme, home);

    // 1. themes.can_paint reports able and sends nothing.
    let can: CanServe = vault.done_by(Some(wren.key), theme_verbs::CAN_PAINT, &Nothing {}, home);
    assert!(can.able);
    assert_eq!(can.offers, vec![IMAGE_OFFER.to_owned()]);
    assert!(can.unable.is_empty());
    assert!(can.word.is_none());
    assert!(slot.heard().is_empty(), "can_paint must send nothing");

    // 2. Raise/set paint deadline Setting to verify deadline comes from Setting, not fixed code.
    vault.put_setting_at(
        theme_keys::PAINT_DEADLINE_SECS,
        SettingPlace::Vault,
        SettingValue::Int(45),
    );
    slot.push_image("image/png", PNG_PAINTED);
    let before_ms = vault.now();

    let painted: Painted = vault.done_by(
        Some(wren.key),
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(wren.person.0),
            words: "a fox wearing a wool scarf".to_owned(),
            from: None,
            label: "chalk fox".to_owned(),
        },
        home,
    );
    let FaceSeen::File {
        file,
        version,
        place: face_place,
    } = painted.face
    else {
        panic!("expected FaceSeen::File, got {:?}", painted.face);
    };
    assert_eq!(version, 1);
    assert_eq!(face_place, home);
    assert_eq!(painted.served.offer, IMAGE_OFFER);
    assert_eq!(painted.served.model, "family/painter");
    assert_eq!(painted.served.cost, None);

    // 3. Exactly one SlotRequest went out with style then words verbatim, and deadline = +45s.
    let heard = slot.heard();
    assert_eq!(heard.len(), 1);
    let req = &heard[0];
    assert_eq!(req.kind, CallKind::Image);
    assert_eq!(req.messages.len(), 1);
    assert_eq!(req.messages[0].role, Role::User);
    assert_eq!(
        req.messages[0].parts,
        vec![
            Part::Text {
                text: "dry chalk on dark slate".to_owned(),
                signature: None,
            },
            Part::Text {
                text: "a fox wearing a wool scarf".to_owned(),
                signature: None,
            },
        ]
    );
    let deadline = req.deadline.expect("deadline comes from Setting");
    assert!(
        deadline.0 >= before_ms + 45_000 && deadline.0 <= vault.now() + 45_000,
        "deadline {deadline:?} must match Setting 45s from bind moment"
    );

    // 4. Exactly one file kept with the painted bytes, and themes.worn hands that avatar.
    let files = list_files(&mut vault, Some(wren.key), home);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file, file);
    let read_back: BytesRead = vault.done_by(
        Some(wren.key),
        artifact_verbs::READ,
        &ReadAsked {
            artifact: RowKey::by_id(TABLE_ENTITY, file),
            version: Some(version),
            from: 0,
            len: None,
        },
        home,
    );
    assert_eq!(read_back.bytes, PNG_PAINTED);
    assert_eq!(read_back.media_type, "image/png");

    let worn: Worn = vault.done_by(Some(wren.key), theme_verbs::WORN, &Nothing {}, home);
    let shown = worn
        .faces
        .iter()
        .find(|f| f.who == wren.person.0)
        .expect("themes.worn hands painted avatar");
    assert_eq!(shown.avatar, painted.avatar);
    assert_eq!(shown.theme, theme.theme);
    assert_eq!(shown.face, painted.face);
    assert_eq!(shown.label, "chalk fox");

    // 5. A URL-only answer is never fetched and leaves no extra file or avatar (Losses P1 & P3).
    slot.push_reply(SlotAnswer::Served {
        parts: vec![Part::Image {
            media_type: "image/png".to_owned(),
            image: ImageContent::Url {
                url: "https://example.invalid/not-fetched.png".to_owned(),
            },
        }],
        terminal: Terminal {
            finish: Finish::Stop,
            usage: None,
            model_answered: None,
            partial: None,
        },
    });
    let url_refused = vault.call_as(
        &wren.key,
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(wren.person.0),
            words: "url reply".to_owned(),
            from: None,
            label: "url".to_owned(),
        },
        home,
    );
    assert_eq!(refused(url_refused).word, theme_words::PAINT_UNREADABLE);
    assert_eq!(list_files(&mut vault, Some(wren.key), home).len(), 1);
    let seen: ThemeSeen = vault.done_by(Some(wren.key), theme_verbs::READ, &theme, home);
    assert_eq!(seen.avatars.len(), 1);
}

#[test]
fn with_no_image_offer_can_paint_says_why_and_paint_writes_nothing() {
    let (mut vault, slot) = open_vault();
    let home = log_place();
    let wren = vault.let_in("wren", Some(home));
    let theme = register_theme(
        &mut vault,
        Some(wren.key),
        home,
        "paper",
        "warm ink",
        &[("bg", "#fff")],
    );

    // 1. Default vault: no image role bound at all.
    let can: CanServe = vault.done_by(Some(wren.key), theme_verbs::CAN_PAINT, &Nothing {}, home);
    assert!(!can.able);
    assert!(can.offers.is_empty());
    assert_eq!(can.word, Some(model_words::NO_OFFER));
    assert!(can.why.as_deref().is_some_and(|w| !w.is_empty()));
    assert!(slot.heard().is_empty());

    let paint_ans = vault.call_as(
        &wren.key,
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(wren.person.0),
            words: "a heron".to_owned(),
            from: None,
            label: "heron".to_owned(),
        },
        home,
    );
    assert_eq!(refused(paint_ans).word, model_words::NO_OFFER);
    assert!(slot.heard().is_empty());
    assert!(list_files(&mut vault, Some(wren.key), home).is_empty());
    let seen: ThemeSeen = vault.done_by(Some(wren.key), theme_verbs::READ, &theme, home);
    assert!(seen.avatars.is_empty());

    // 2. Role bound only to a text offer: can_paint reports Unable::KindNotServed, paint refuses.
    register_catalogue(&mut vault, home);
    bind_roles(&mut vault, &[("image", &[TEXT_OFFER])]);
    let can2: CanServe = vault.done_by(Some(wren.key), theme_verbs::CAN_PAINT, &Nothing {}, home);
    assert!(!can2.able);
    assert!(can2.offers.is_empty());
    assert_eq!(
        can2.unable,
        vec![PassedOver {
            offer: TEXT_OFFER.to_owned(),
            why: Unable::KindNotServed,
        }]
    );
    let paint_ans2 = vault.call_as(
        &wren.key,
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(wren.person.0),
            words: "a heron".to_owned(),
            from: None,
            label: "heron".to_owned(),
        },
        home,
    );
    assert_eq!(refused(paint_ans2).word, model_words::NO_OFFER);
    assert!(slot.heard().is_empty());
    assert!(list_files(&mut vault, Some(wren.key), home).is_empty());
    let seen2: ThemeSeen = vault.done_by(Some(wren.key), theme_verbs::READ, &theme, home);
    assert!(seen2.avatars.is_empty());
}

#[test]
fn a_reference_picture_goes_out_only_when_the_caller_may_read_it() {
    let (mut vault, slot) = open_vault();
    let home = log_place();
    register_catalogue(&mut vault, home);
    bind_roles(&mut vault, &[("image", &[IMAGE_OFFER])]);

    let wren = vault.let_in("wren", Some(home));
    let finch = vault.let_in("finch", Some(home));
    // A member with paint + model + upload powers, but WITHOUT artifacts.read.
    let no_read = vault.let_in("no_read", None);
    vault.give(
        Holder::person(no_read.person),
        None,
        &[
            powers::READ,
            theme_verbs::PAINT,
            theme_verbs::READ,
            model_verbs::BIND,
            model_verbs::IMAGE,
            model_verbs::ATTEMPT_FREE,
            artifact_verbs::UPLOAD,
        ],
        Reach::At(home),
    );

    let theme = register_theme(
        &mut vault,
        Some(finch.key),
        home,
        "harbour",
        "watercolour",
        &[("ink", "navy")],
    );

    // Public reference picture readable by wren and finch, plus a held picture readable only by wren.
    let public_pic = upload_png(&mut vault, Some(wren.key), home, "public.png", PNG_REF);
    let secret_pic = upload_png(&mut vault, Some(wren.key), home, "secret.png", PNG_SECRET);
    let secret_file_key = RowKey::by_id(TABLE_ENTITY, secret_pic.file);
    let secret_ver_key = RowKey::new(
        Name::new("artifacts.version"),
        [
            secret_pic.file.to_stored().as_slice(),
            b"/v/",
            &secret_pic.version.to_be_bytes(),
        ]
        .concat(),
    );
    stamp_readers_on_keys(
        &mut vault,
        &[secret_file_key, secret_ver_key],
        Readers::named([wren.person.0]),
    );

    // 1. Readable reference: stand-in receives the exact reference bytes.
    slot.push_image("image/png", PNG_PAINTED);
    let painted: Painted = vault.done_by(
        Some(wren.key),
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(wren.person.0),
            words: "add rainhat".to_owned(),
            from: Some(Face::File {
                file: public_pic.file,
                version: public_pic.version,
            }),
            label: "rainhat".to_owned(),
        },
        home,
    );
    assert!(matches!(painted.face, FaceSeen::File { .. }));
    let heard = slot.heard();
    assert_eq!(heard.len(), 1);
    let img_parts: Vec<(&str, Vec<u8>)> = heard[0].messages[0]
        .parts
        .iter()
        .filter_map(|p| match p {
            Part::Image {
                media_type,
                image: ImageContent::Base64 { data },
            } => Some((media_type.as_str(), b64_decode(data))),
            _ => None,
        })
        .collect();
    assert_eq!(img_parts, vec![("image/png", PNG_REF.to_vec())]);

    // 2. Unreadable held reference (finch cannot read wren's held file): refused, nothing sent.
    let finch_refused = vault.call_as(
        &finch.key,
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(finch.person.0),
            words: "steal portrait".to_owned(),
            from: Some(Face::File {
                file: secret_pic.file,
                version: secret_pic.version,
            }),
            label: "stolen".to_owned(),
        },
        home,
    );
    assert_eq!(refused(finch_refused).word, theme_words::NO_SUCH_PICTURE);
    assert_eq!(
        slot.heard().len(),
        1,
        "nothing sent for unreadable held file"
    );

    // 3. Caller lacking artifacts.read power: refused by the judge's rule, nothing sent.
    let no_read_refused = vault.call_as(
        &no_read.key,
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(no_read.person.0),
            words: "no read power".to_owned(),
            from: Some(Face::File {
                file: public_pic.file,
                version: public_pic.version,
            }),
            label: "nope".to_owned(),
        },
        home,
    );
    assert_eq!(refused(no_read_refused).word, theme_words::NO_SUCH_PICTURE);
    assert_eq!(
        slot.heard().len(),
        1,
        "nothing sent when caller lacks artifacts.read"
    );

    // 4. Bare number face in `from` sends no reference image.
    slot.push_image("image/png", PNG_PAINTED);
    let _: Painted = vault.done_by(
        Some(wren.key),
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(wren.person.0),
            words: "from number".to_owned(),
            from: Some(Face::Number(7)),
            label: "num".to_owned(),
        },
        home,
    );
    let heard2 = slot.heard();
    assert_eq!(heard2.len(), 2);
    assert!(
        !heard2[1].messages[0]
            .parts
            .iter()
            .any(|p| matches!(p, Part::Image { .. }))
    );
}

#[test]
fn a_caller_who_may_not_add_for_who_is_refused_before_anything_is_sent() {
    let (mut vault, slot) = open_vault();
    let home = log_place();
    register_catalogue(&mut vault, home);
    bind_roles(&mut vault, &[("image", &[IMAGE_OFFER])]);

    let wren = vault.let_in("wren", Some(home));
    let finch = vault.let_in("finch", Some(home));
    let theme = register_theme(
        &mut vault,
        Some(wren.key),
        home,
        "orchard",
        "oil pastel",
        &[("ink", "plum")],
    );

    // Finch (regular member, not maker/admin/owner) cannot paint for wren or for a spare.
    let for_other = vault.call_as(
        &finch.key,
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(wren.person.0),
            words: "portrait for wren".to_owned(),
            from: None,
            label: "unauthorized".to_owned(),
        },
        home,
    );
    assert_eq!(refused(for_other).word, theme_words::NOT_YOURS);

    let for_spare = vault.call_as(
        &finch.key,
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: None,
            words: "spare sailor".to_owned(),
            from: None,
            label: "spare".to_owned(),
        },
        home,
    );
    assert_eq!(refused(for_spare).word, theme_words::NOT_YOURS);

    let unknown = Id::of(Purpose::new("themes.paint.tests"), &[b"nobody"]);
    let for_missing = vault.call_as(
        &wren.key,
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(unknown),
            words: "ghost".to_owned(),
            from: None,
            label: "ghost".to_owned(),
        },
        home,
    );
    assert_eq!(refused(for_missing).word, theme_words::NO_SUCH_PERSON);

    // Loss P4 + P3: zero requests sent, zero files uploaded, zero avatars written.
    assert!(slot.heard().is_empty());
    assert!(list_files(&mut vault, Some(wren.key), home).is_empty());
    let seen: ThemeSeen = vault.done_by(Some(wren.key), theme_verbs::READ, &theme, home);
    assert!(seen.avatars.is_empty());
}

#[test]
fn an_offer_paid_by_use_is_refused_today_and_nothing_is_sent() {
    let (mut vault, slot) = open_vault();
    let home = log_place();
    register_catalogue(&mut vault, home);
    bind_roles(
        &mut vault,
        &[("image", &[PAID_IMAGE_OFFER]), ("chat", &[PAID_TEXT_OFFER])],
    );

    let wren = vault.let_in("wren", Some(home));
    // Even with an open credit line, the paid path is closed today (Losses P2 and D3).
    vault.open_line(
        wren.person,
        Unit::new(UnitClass::Credit, UNIT_MICRO_USD),
        home,
    );
    let theme = register_theme(
        &mut vault,
        Some(wren.key),
        home,
        "paid-check",
        "ink wash",
        &[("bg", "#000")],
    );

    let can_paint: CanServe =
        vault.done_by(Some(wren.key), theme_verbs::CAN_PAINT, &Nothing {}, home);
    assert!(!can_paint.able);
    assert!(can_paint.offers.is_empty());
    assert_eq!(
        can_paint.unable,
        vec![PassedOver {
            offer: PAID_IMAGE_OFFER.to_owned(),
            why: Unable::PaidNotCarried,
        }]
    );

    let paint_ans = vault.call_as(
        &wren.key,
        theme_verbs::PAINT,
        &PaintArgs {
            theme: theme.theme,
            who: Some(wren.person.0),
            words: "a paid otter".to_owned(),
            from: None,
            label: "otter".to_owned(),
        },
        home,
    );
    let paint_ref = refused(paint_ans);
    assert_eq!(paint_ref.word, model_words::NO_OFFER);
    assert!(
        paint_ref.why.contains("PaidNotCarried"),
        "{}",
        paint_ref.why
    );

    let can_draft: CanServe =
        vault.done_by(Some(wren.key), theme_verbs::CAN_DRAFT, &Nothing {}, home);
    assert!(!can_draft.able);
    assert_eq!(
        can_draft.unable,
        vec![PassedOver {
            offer: PAID_TEXT_OFFER.to_owned(),
            why: Unable::PaidNotCarried,
        }]
    );

    let draft_ans = vault.call_as(
        &wren.key,
        theme_verbs::DRAFT,
        &DraftArgs {
            words: "sunset".to_owned(),
            keys: vec![DraftKey {
                key: "bg".to_owned(),
                about: "background".to_owned(),
            }],
            from: None,
        },
        home,
    );
    let draft_ref = refused(draft_ans);
    assert_eq!(draft_ref.word, model_words::NO_OFFER);
    assert!(
        draft_ref.why.contains("PaidNotCarried"),
        "{}",
        draft_ref.why
    );

    assert!(slot.heard().is_empty());
    assert!(list_files(&mut vault, Some(wren.key), home).is_empty());
    let seen: ThemeSeen = vault.done_by(Some(wren.key), theme_verbs::READ, &theme, home);
    assert!(seen.avatars.is_empty());
}

#[test]
fn a_draft_from_words_and_three_keys_holds_only_those_keys_and_changes_no_row() {
    let (mut vault, slot) = open_vault();
    let home = log_place();
    register_catalogue(&mut vault, home);
    bind_roles(&mut vault, &[("chat", &[TEXT_OFFER])]);
    let wren = vault.let_in("wren", Some(home));

    let base_theme = register_theme(
        &mut vault,
        Some(wren.key),
        home,
        "secret-base-name-must-not-leave",
        "linen watercolour",
        &[("bg", "#f5f0e6")],
    );

    let can: CanServe = vault.done_by(Some(wren.key), theme_verbs::CAN_DRAFT, &Nothing {}, home);
    assert!(can.able);
    assert_eq!(can.offers, vec![TEXT_OFFER.to_owned()]);
    assert!(slot.heard().is_empty());

    let theme_tables = [
        TABLE_ENTITY,
        theme_kinds::SHEET,
        theme_kinds::LAYER,
        theme_kinds::AVATAR,
        theme_kinds::PICK,
        Name::new("artifacts.version"),
        Name::new("artifacts.numbering"),
    ];
    let snapshot_rows = |v: &mut Vault| -> Vec<(RowKey, Vec<u8>)> {
        v.rows_and_reopen()
            .into_iter()
            .filter(|(k, _)| theme_tables.contains(&k.table))
            .map(|(k, r)| (k, r.body))
            .collect()
    };
    let rows_before = snapshot_rows(&mut vault);
    let list_before: ThemeList =
        vault.done_by(Some(wren.key), theme_verbs::LIST, &Nothing {}, home);
    let worn_before: Worn = vault.done_by(Some(wren.key), theme_verbs::WORN, &Nothing {}, home);

    let keys = vec![
        DraftKey {
            key: "bg".to_owned(),
            about: "page background".to_owned(),
        },
        DraftKey {
            key: "fg".to_owned(),
            about: "primary ink".to_owned(),
        },
        DraftKey {
            key: "accent".to_owned(),
            about: "highlight".to_owned(),
        },
    ];
    slot.push_text(
        &json!({
            "name": "Warm Study",
            "look": {
                "bg": "#faf6ee",
                "fg": "#241e18",
                "accent": "#b55239",
                "invented_shadow": "#000000",
                "invented_font": "serif"
            },
            "style": "warm charcoal sketch"
        })
        .to_string(),
        Finish::Stop,
    );

    let draft: ThemeDraft = vault.done_by(
        Some(wren.key),
        theme_verbs::DRAFT,
        &DraftArgs {
            words: "a warm morning study".to_owned(),
            keys: keys.clone(),
            from: None,
        },
        home,
    );
    assert_eq!(draft.name, "Warm Study");
    assert_eq!(draft.style, "warm charcoal sketch");
    assert_eq!(
        draft.look,
        BTreeMap::from([
            ("accent".to_owned(), "#b55239".to_owned()),
            ("bg".to_owned(), "#faf6ee".to_owned()),
            ("fg".to_owned(), "#241e18".to_owned()),
        ])
    );

    // Verify request shape: system instruction + user JSON with only words & keys, schema set.
    let heard = slot.heard();
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].kind, CallKind::Generate);
    assert!(heard[0].schema.is_some());
    assert!(heard[0].deadline.is_some());
    assert_eq!(heard[0].messages.len(), 2);
    assert_eq!(heard[0].messages[0].role, Role::System);
    assert_eq!(heard[0].messages[1].role, Role::User);
    let Part::Text { text: user_raw, .. } = &heard[0].messages[1].parts[0] else {
        panic!("expected user text part");
    };
    let user_json: Value = serde_json::from_str(user_raw).expect("user json");
    let user_obj = user_json.as_object().expect("json object");
    assert_eq!(user_obj.len(), 2);
    assert_eq!(user_obj["words"], "a warm morning study");
    assert_eq!(user_obj["keys"].as_array().unwrap().len(), 3);

    // Drafting from a readable theme sends ONLY its look and style (Loss D2), never its name/id.
    slot.push_text(
        &json!({
            "name": "Linen Dusk",
            "look": { "bg": "#1f1d1a", "extra": "dropped" },
            "style": "evening gouache"
        })
        .to_string(),
        Finish::Stop,
    );
    let draft2: ThemeDraft = vault.done_by(
        Some(wren.key),
        theme_verbs::DRAFT,
        &DraftArgs {
            words: "make it darker".to_owned(),
            keys,
            from: Some(base_theme.theme),
        },
        home,
    );
    assert_eq!(
        draft2.look,
        BTreeMap::from([("bg".to_owned(), "#1f1d1a".to_owned())])
    );
    let heard2 = slot.heard();
    assert_eq!(heard2.len(), 2);
    let Part::Text {
        text: user_raw2, ..
    } = &heard2[1].messages[1].parts[0]
    else {
        panic!("expected user text part");
    };
    assert!(!user_raw2.contains("secret-base-name-must-not-leave"));
    let user_json2: Value = serde_json::from_str(user_raw2).expect("user json");
    assert_eq!(
        user_json2["from"],
        json!({"look": {"bg": "#f5f0e6"}, "style": "linen watercolour"})
    );

    // Loss D1 / D-2: zero theme, list, avatar, or file rows changed or created.
    assert_eq!(snapshot_rows(&mut vault), rows_before);
    let list_after: ThemeList = vault.done_by(Some(wren.key), theme_verbs::LIST, &Nothing {}, home);
    let worn_after: Worn = vault.done_by(Some(wren.key), theme_verbs::WORN, &Nothing {}, home);
    assert_eq!(list_after, list_before);
    assert_eq!(worn_after, worn_before);
    assert!(list_files(&mut vault, Some(wren.key), home).is_empty());
}

#[test]
fn a_draft_from_a_theme_the_caller_may_not_read_is_refused_as_a_missing_one_and_sends_nothing() {
    let (mut vault, slot) = open_vault();
    let home = log_place();
    let hidden_world = world("private-atelier");
    register_catalogue(&mut vault, home);
    bind_roles(&mut vault, &[("chat", &[TEXT_OFFER])]);

    let wren = vault.let_in("wren", None);
    vault.give(
        Holder::person(wren.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(hidden_world),
    );
    let finch = vault.let_in("finch", Some(home));

    // Theme in another world that finch has no reach to.
    let hidden_theme = register_theme(
        &mut vault,
        Some(wren.key),
        hidden_world,
        "hidden",
        "secret brushstrokes",
        &[("bg", "#123456")],
    );
    let missing_id = Id::of(Purpose::new("themes.paint.tests"), &[b"missing-theme"]);

    for target in [hidden_theme.theme, missing_id] {
        let ans = vault.call_as(
            &finch.key,
            theme_verbs::DRAFT,
            &DraftArgs {
                words: "copy that".to_owned(),
                keys: vec![DraftKey {
                    key: "bg".to_owned(),
                    about: "background".to_owned(),
                }],
                from: Some(target),
            },
            home,
        );
        assert_eq!(refused(ans).word, theme_words::NO_SUCH_THEME);
    }
    assert!(slot.heard().is_empty(), "nothing sent for unreadable theme");
}

#[test]
fn with_no_text_offer_can_draft_says_why_and_draft_is_refused_by_the_routing_word() {
    let (mut vault, slot) = open_vault();
    let home = log_place();
    let wren = vault.let_in("wren", Some(home));

    // 1. Default vault: no text role bound at all.
    let can: CanServe = vault.done_by(Some(wren.key), theme_verbs::CAN_DRAFT, &Nothing {}, home);
    assert!(!can.able);
    assert!(can.offers.is_empty());
    assert_eq!(can.word, Some(model_words::NO_OFFER));
    assert!(can.why.as_deref().is_some_and(|w| !w.is_empty()));
    assert!(slot.heard().is_empty());

    let draft_ans = vault.call_as(
        &wren.key,
        theme_verbs::DRAFT,
        &DraftArgs {
            words: "coastal mist".to_owned(),
            keys: vec![DraftKey {
                key: "bg".to_owned(),
                about: "background".to_owned(),
            }],
            from: None,
        },
        home,
    );
    assert_eq!(refused(draft_ans).word, model_words::NO_OFFER);
    assert!(slot.heard().is_empty());

    // 2. Role bound only to an image offer: can_draft reports KindNotServed, draft refuses.
    register_catalogue(&mut vault, home);
    bind_roles(&mut vault, &[("chat", &[IMAGE_OFFER])]);
    let can2: CanServe = vault.done_by(Some(wren.key), theme_verbs::CAN_DRAFT, &Nothing {}, home);
    assert!(!can2.able);
    assert_eq!(
        can2.unable,
        vec![PassedOver {
            offer: IMAGE_OFFER.to_owned(),
            why: Unable::KindNotServed,
        }]
    );
    let draft_ans2 = vault.call_as(
        &wren.key,
        theme_verbs::DRAFT,
        &DraftArgs {
            words: "coastal mist".to_owned(),
            keys: vec![DraftKey {
                key: "bg".to_owned(),
                about: "background".to_owned(),
            }],
            from: None,
        },
        home,
    );
    assert_eq!(refused(draft_ans2).word, model_words::NO_OFFER);
    assert!(slot.heard().is_empty());
}

#[test]
fn an_answer_that_is_not_the_form_is_told_by_the_packs_word_and_nothing_is_kept() {
    let (mut vault, slot) = open_vault();
    let home = log_place();
    register_catalogue(&mut vault, home);
    bind_roles(&mut vault, &[("chat", &[TEXT_OFFER])]);
    let wren = vault.let_in("wren", Some(home));

    let list_before: ThemeList =
        vault.done_by(Some(wren.key), theme_verbs::LIST, &Nothing {}, home);

    let keys = vec![DraftKey {
        key: "bg".to_owned(),
        about: "background".to_owned(),
    }];
    let bad_replies = [
        ("Here is a nice blue theme for you.", Finish::Stop),
        (r#"{"name":"Missing Look And Style"}"#, Finish::Stop),
        (
            r##"{"name":"Cut Off","look":{"bg":"#001"},"style":"ink"}"##,
            Finish::Length,
        ),
    ];
    for (reply, finish) in bad_replies {
        slot.push_text(reply, finish);
        let ans = vault.call_as(
            &wren.key,
            theme_verbs::DRAFT,
            &DraftArgs {
                words: "stormy sea".to_owned(),
                keys: keys.clone(),
                from: None,
            },
            home,
        );
        assert_eq!(
            refused(ans).word,
            theme_words::DRAFT_UNREADABLE,
            "reply {reply:?} must be refused with themes.draft_unreadable"
        );
    }

    let list_after: ThemeList = vault.done_by(Some(wren.key), theme_verbs::LIST, &Nothing {}, home);
    assert_eq!(list_after, list_before);
    assert!(list_files(&mut vault, Some(wren.key), home).is_empty());
}

#[test]
fn paint_refuses_multibyte_utf8_media_type_without_panicking() {
    let (mut vault, slot) = open_vault();
    let home = log_place();
    register_catalogue(&mut vault, home);
    bind_roles(&mut vault, &[("image", &[IMAGE_OFFER])]);
    let wren = vault.let_in("wren", Some(home));

    let theme = register_theme(
        &mut vault,
        Some(wren.key),
        home,
        "slate",
        "dry chalk on dark slate",
        &[("bg", "#1c2026")],
    );

    // (i) Reference artifact uploaded with multi-byte UTF-8 media types straddling byte 6
    //     must be refused cleanly with themes.no_such_picture before any model call.
    for (idx, bad_mime) in ["imageé/png", "🎨🎨png"].iter().enumerate() {
        let bad_ref: Uploaded = vault.done_by(
            Some(wren.key),
            artifact_verbs::UPLOAD,
            &Upload {
                file: None,
                name: format!("bad-ref-{idx}.bin"),
                media_type: (*bad_mime).to_owned(),
                bytes: PNG_REF.to_vec(),
                fork_from: None,
                made_from: None,
            },
            home,
        );
        let ans = vault.call_as(
            &wren.key,
            theme_verbs::PAINT,
            &PaintArgs {
                theme: theme.theme,
                who: Some(wren.person.0),
                words: "a fox".to_owned(),
                from: Some(Face::File {
                    file: bad_ref.file,
                    version: bad_ref.version,
                }),
                label: "bad ref".to_owned(),
            },
            home,
        );
        assert_eq!(
            refused(ans).word,
            theme_words::NO_SUCH_PICTURE,
            "reference media_type {bad_mime:?} must refuse with themes.no_such_picture"
        );
    }
    assert!(
        slot.heard().is_empty(),
        "invalid reference media_type must refuse before calling the image model"
    );
    let files_after_refs = list_files(&mut vault, Some(wren.key), home);
    assert_eq!(files_after_refs.len(), 2);

    // (ii) Image model answer returning Part::Image with multi-byte UTF-8 media types straddling
    //      byte 6 must be refused cleanly with themes.paint_unreadable, writing no avatar row.
    for bad_mime in ["imageé/png", "🎨🎨png"] {
        slot.push_image(bad_mime, PNG_PAINTED);
        let ans = vault.call_as(
            &wren.key,
            theme_verbs::PAINT,
            &PaintArgs {
                theme: theme.theme,
                who: Some(wren.person.0),
                words: "a fox".to_owned(),
                from: None,
                label: "bad answer".to_owned(),
            },
            home,
        );
        assert_eq!(
            refused(ans).word,
            theme_words::PAINT_UNREADABLE,
            "model media_type {bad_mime:?} must refuse with themes.paint_unreadable"
        );
    }
    assert_eq!(slot.heard().len(), 2);
    assert_eq!(
        list_files(&mut vault, Some(wren.key), home),
        files_after_refs,
        "refused paint must not upload a painted artifact"
    );
    let seen: ThemeSeen = vault.done_by(Some(wren.key), theme_verbs::READ, &theme, home);
    assert!(
        seen.avatars.is_empty(),
        "refused paint must write no avatar row"
    );
}
