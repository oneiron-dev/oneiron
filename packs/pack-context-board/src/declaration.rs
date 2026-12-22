//! The declaration of the context board: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, effects, keys, kinds, port, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, PortDecl, PortOperation, Reach, RolePreset, ShownTo, Undo, VerbDecl, Version};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 7, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's total cap of a frame, in tokens.
pub const BUDGET_TOTAL_TOKENS: i64 = 1200;

/// Today's number of rows a fold line names beside one count.
pub const FOLD_ATTENTION_ROWS: i64 = 3;

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // Frames and pins go with their sources. Personal rows also go with the reader,
    // and shared pins with the room.
    let shown_to_readers_of_sources = |kind: Name| {
        KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources)
    };
    let person = [Name::new("people.person")];
    d.kinds = vec![
        shown_to_readers_of_sources(kinds::FRAME).goes_with(&person),
        KindDecl::new(kinds::LAYOUT, kinds::LAYOUT, Shape::Table).goes_with(&person),
        shown_to_readers_of_sources(kinds::PIN).goes_with(&person),
        shown_to_readers_of_sources(kinds::ROOM_PIN).goes_with(&[Name::new("scope.room_roster")]),
        KindDecl::new(kinds::ROOM_PIN_POLICY, kinds::ROOM_PIN_POLICY, Shape::Table)
            .goes_with(&[Name::new("scope.room_roster")]),
    ];
    d.effects = [effects::FRAME_ROWS, effects::LAYOUT_ROWS, effects::PIN_ROWS].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.ports_offered = vec![PortDecl::new(port::SECTION, form::SECTION_REQUEST, form::SECTION_ANSWER).with(PortOperation::new(port::FILL, Reach::Inside, form::SECTION_REQUEST, form::SECTION_ANSWER))];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.words.receipt_words = vec![words::NONE];
    d.words.error_words = words::ERRORS.to_vec();
    // A member holds every verb but the fold, which only the pack that folds the log calls under its own Grant.
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: d.verbs.iter().map(|verb| verb.name.clone()).filter(|name| name != &verbs::FRAME_FOLD).collect() }];
    // The Grant it asks for itself: the core's read power. A filler's entry reads under the stricter of every
    // holder on the way, and the board is one of them: without this its fillers are shown no row of Memory's.
    d.grant_asked.powers = [core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    let frame_rows = [effects::FRAME_ROWS];
    let pin_rows = [effects::PIN_ROWS];
    // A build answers the frame's text: content, so its answer is not kept; a repeat reads the kept frame row.
    // It also makes the reader's waiting layout edits the layout in force, at the first build of a next turn. Its
    // undo is the drop of its frame: the row goes, and the edits that build applied wait again.
    let mut build = VerbDecl::write(verbs::FRAME_BUILD, form::BUILD_ARGS, form::FRAME, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::FRAME_DROP }, &[effects::FRAME_ROWS, effects::LAYOUT_ROWS]).calling(port::SECTION, port::FILL);
    build.answer_not_kept = true;
    // A turn that is spoken shows its frame to an audience: the caller names the people and contacts in the frame of
    // the call, and the Gate narrows what the build reads to what every one of them may see.
    let spoken = ShownTo::Input { people: true, contacts: true };
    build.shows_to = spoken;
    let mut peek = VerbDecl::read(verbs::FRAME_PEEK, form::BUILD_ARGS, form::FRAME).calling(port::SECTION, port::FILL);
    peek.shows_to = spoken;
    vec![
        build,
        peek,
        VerbDecl::read(verbs::FRAME_READ, form::FRAME_REF, form::FRAME),
        VerbDecl::write(verbs::FRAME_FOLD, form::FOLD_ARGS, form::FOLDED, classes::REVERSIBLE_WORK, Undo::OneWay, &frame_rows),
        VerbDecl::write(verbs::FRAME_DROP, form::FRAME_REF, form::DROPPED, classes::REVERSIBLE_WORK, Undo::OneWay, &[effects::FRAME_ROWS, effects::LAYOUT_ROWS]),
        VerbDecl::read(verbs::EXPAND, form::EXPAND_ARGS, form::EXPANDED),
        VerbDecl::write(verbs::LAYOUT_SET, form::LAYOUT_EDITS, form::LAYOUT_STAGED, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::LAYOUT_SET }, &[effects::LAYOUT_ROWS]),
        VerbDecl::write(verbs::PIN_PUT, form::PIN_ARGS, form::PINNED, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::PIN_DROP }, &pin_rows),
        VerbDecl::write(verbs::PIN_DROP, form::PIN_REF, form::PINNED, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::PIN_PUT }, &pin_rows),
        VerbDecl::write(
            verbs::ROOM_PIN_PUT,
            form::ROOM_PIN_PUT_ARGS,
            form::ROOM_PIN,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::ROOM_PIN_DROP,
            },
            &pin_rows,
        ),
        VerbDecl::write(
            verbs::ROOM_PIN_DROP,
            form::ROOM_PIN_DROP_ARGS,
            form::ROOM_PIN_DROPPED,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::ROOM_PIN_PUT,
            },
            &pin_rows,
        ),
        VerbDecl::read(verbs::ROOM_PIN_READ, form::ROOM_PIN_READ_ARGS, form::ROOM_PINS),
        VerbDecl::write(
            verbs::ROOM_PIN_POLICY_SET,
            form::ROOM_PIN_POLICY_SET_ARGS,
            form::ROOM_PIN_POLICY,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::ROOM_PIN_POLICY_SET,
            },
            &pin_rows,
        ),
        VerbDecl::read(
            verbs::ROOM_PIN_POLICY_READ,
            form::ROOM_PIN_POLICY_READ_ARGS,
            form::ROOM_PIN_POLICY,
        ),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let people_places = [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person];
    let map = |pairs: &[(&str, i64)]| Value::Map(pairs.iter().map(|(key, value)| ((*key).to_owned(), Value::Int(*value))).collect::<BTreeMap<_, _>>());
    // The words-only profile when Recall is not installed. Values have the same
    // units as Recall's list depth, half-lives (days) and weights (thousandths).
    let ranking = Value::Map(BTreeMap::from([
        ("anomalous_repeat_run".into(), Value::Int(32)),
        ("recall.fusion.list_depth".into(), Value::Int(80)),
        (
            "recall.decay.half_life".into(),
            map(&[
                ("default", 28),
                ("memory.claim", 28),
                ("memory.contact", 365),
                ("talk.turn", 28),
                ("talk.message", 28),
            ]),
        ),
        (
            "recall.blend.w".into(),
            map(&[
                ("relevance", 500),
                ("recency", 175),
                ("salience", 150),
                ("confidence", 100),
                ("gravity", 75),
            ]),
        ),
    ]));
    let smaller = |name, default, strictest| {
        KeyDecl::new(
            name,
            Value::Int(default),
            Value::Int(strictest),
            CompareRule::SmallerIsStricter,
        )
        .at(&people_places)
    };
    let none = || Value::Map(BTreeMap::new());
    let order = Value::List(crate::frame::COLLAPSE_ORDER.iter().map(|rank| Value::Text(rank.as_str().to_owned())).collect());
    vec![
        KeyDecl::new(
            keys::RECALL_PUSH_FLOOR,
            Value::Int(250),
            Value::Int(1000),
            CompareRule::LargerIsStricter,
        )
        .at(&people_places),
        smaller(keys::START_COUNT, 3, 0),
        smaller(keys::START_BYTES, 327680, 1),
        smaller(keys::START_DEADLINE_MS, 10000, 1),
        smaller(keys::START_RANK_MS, 250, 1),
        KeyDecl::new(
            keys::START_JUDGE,
            Value::Text("off".into()),
            Value::Text("off".into()),
            CompareRule::NotComparable,
        )
        .risky(),
        KeyDecl::new(keys::START_FIT, none(), none(), CompareRule::NotComparable).at(&people_places),
        KeyDecl::new(
            keys::START_LABELS_MIN,
            Value::Int(100),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .at(&people_places),
        KeyDecl::new(
            keys::START_RANKING,
            ranking.clone(),
            ranking,
            CompareRule::NotComparable,
        )
        .at(&people_places),
        KeyDecl::new(keys::BUDGET_TOTAL, Value::Int(BUDGET_TOTAL_TOKENS), Value::Int(BUDGET_TOTAL_TOKENS), CompareRule::SmallerIsStricter).at(&people_places),
        KeyDecl::new(keys::BUDGET_SECTION, none(), none(), CompareRule::NotComparable).at(&people_places),
        KeyDecl::new(keys::ROWS_SECTION, map(&[("worlds", 16), ("inbox", 16), ("tasks", 100)]), map(&[("worlds", 16), ("inbox", 16), ("tasks", 100)]), CompareRule::NotComparable).at(&people_places),
        KeyDecl::new(keys::COLLAPSE_ORDER, order.clone(), order, CompareRule::NotComparable),
        KeyDecl::new(keys::LAYOUT_DEFAULT, none(), none(), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Project]),
        KeyDecl::new(keys::LAYOUT_OVERRIDE, none(), none(), CompareRule::NotComparable).at(&people_places),
        KeyDecl::new(keys::FOLD_ATTENTION_ROWS, Value::Int(FOLD_ATTENTION_ROWS), Value::Int(FOLD_ATTENTION_ROWS), CompareRule::NotComparable),
        // RISKY: outside text steering an agent. True is the stricter value.
        KeyDecl::new(keys::OUTSIDE_TEXT_FENCED_AS_DATA, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).risky(),
    ]
}
