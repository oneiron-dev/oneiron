//! Who names the tier of a thing (objective 52, the first half): the core asks its port `store.tier_of` of a page of
//! stand-in things (kind, bytes, age, time since last use, World, project, tier; places with size and fill), the pack
//! `storage` answers by its policy, JavaScript run through Code Mode's `codemode.view`, and by its pins, and a
//! stand-in mover records what the core told it. Nothing moves.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::tier_of::{LastUse, Use};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_pack_api::rows::store::RowKey;
use core_pack_api::runner::IMPORT_NOT_NAMED;
use core_pack_api::tier_of::{Asked, Pair, Space, Spot, Thing};
use pack_storage_tiers::forms::{
    Freed, Move, Pin, PinDropped, PinOn, PinPut, PinShown, Pins, PinsAsked, Preview, PreviewAsked,
    Rule,
};
use pack_storage_tiers::pins as tier_pins;
use pack_storage_tiers::tiers::{COLD, COOL, HOT, PLAIN, Tier, Tiers, WARM, zstd};
use pack_storage_tiers::{keys, verbs, words};
use proofs_host::tier_of::{Recorder, stand_in};
use proofs_host::{Build, Vault, decode, done, log_place, refused};
use std::collections::BTreeMap;

/// The fuel of one step of a guest: QuickJS starts in under a million units, and a policy over a page of these tests
/// ends in a few million more. A program that never ends is stopped here.
const FUEL: u64 = 100_000_000;
const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

/// A vault with Code Mode and its JavaScript, and the pack, installed; reversible work asks nobody.
fn vault() -> Vault {
    let (code_mode, storage) = (
        pack_code_mode::declaration(),
        pack_storage_tiers::declaration(),
    );
    let build = Build::default()
        .with_pack(code_mode.clone(), pack_code_mode::body())
        .with_pack(storage.clone(), pack_storage_tiers::body())
        .with_javascript(FUEL);
    let mut v = Vault::open(build);
    v.install(&code_mode);
    v.install(&storage);
    v.never_ask_for_reversible_work();
    v
}

/// The pairs a thing at `tier` is kept at, as the shipped tiers say.
fn at(tier: &str) -> Vec<Pair> {
    Tiers::shipped().pairs(tier, false)
}

/// The same, for a thing made from rows.
fn made(tier: &str) -> Vec<Pair> {
    Tiers::shipped().pairs(tier, true)
}

fn world(name: &str) -> Id {
    Id::of(Purpose::new("storage.test_world"), &[name.as_bytes()])
}

fn project(name: &str) -> Id {
    Id::of(Purpose::new("storage.test_project"), &[name.as_bytes()])
}

fn in_world(name: &str) -> Place {
    Place::whole_world(world(name))
}

fn in_project(world: &str, name: &str) -> Place {
    Place {
        project: Axis::One(project(name)),
        ..in_world(world)
    }
}

/// Memory and the folder, each with its size and fill.
fn spaces(memory: (u64, u64), folder: (u64, u64)) -> Vec<Space> {
    let space = |spot, (size, fill)| Space { spot, size, fill };
    vec![space(Spot::Memory, memory), space(Spot::Folder, folder)]
}

/// Room to spare in both.
fn roomy() -> Vec<Space> {
    spaces((1024 * MIB, MIB), (1024 * 1024 * MIB, MIB))
}

fn file(thing: Thing) -> Thing {
    Thing {
        file: true,
        ..thing
    }
}

fn cache(thing: Thing) -> Thing {
    Thing {
        made_from_rows: true,
        ..thing
    }
}

/// What the core told the stand-in mover when it asked its port of `page`.
fn told(v: &mut Vault, page: &Asked) -> Vec<(RowKey, Vec<Pair>)> {
    let mut mover = Recorder::default();
    let count = v
        .ask_tier_of(page, &mut mover)
        .expect("the core asks its port");
    assert_eq!(count, mover.told.len());
    mover.told
}

fn pin(v: &mut Vault, on: PinOn, rule: Rule) -> PinPut {
    v.owner(verbs::PIN_PUT, &Pin { on, rule }, log_place())
}

fn preview(v: &mut Vault, page: &Asked, policy: Option<&str>, pins: Option<Vec<Pin>>) -> Preview {
    let asked = PreviewAsked {
        page: page.clone(),
        policy: policy.map(str::to_owned),
        pins,
    };
    v.owner(verbs::PREVIEW, &asked, log_place())
}

fn pins(v: &mut Vault) -> Pins {
    v.owner(verbs::PINS, &PinsAsked {}, log_place())
}

/// Keeps `text` as a `memory.record` at `place`, as a board block's program is kept, and returns its record id.
fn keep_policy(v: &mut Vault, text: &str, place: Place) -> Id {
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.to_owned(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: Vec::new(),
        occurred: None,
    };
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&put).expect("put record encodes"),
        ..ActInput::default()
    };
    let (bytes, _) = done(v.owner_frame(PUT_RECORD, frame, place), &PUT_RECORD);
    let key: RowKey = decode(&bytes);
    Id::from_stored(&key.key).expect("a record's key is its id")
}

#[test]
fn the_shipped_policy_names_cool_for_large_and_long_things_unused_past_cool_after_days() {
    let mut v = vault();
    let home = in_world("home");
    let page = Asked {
        things: vec![
            file(stand_in("notes.file", "film", 8 * MIB, 91, at(WARM), home)),
            stand_in("notes.record", "long", 64 * KIB, 120, at(HOT), home),
            file(stand_in("notes.file", "fresh", 8 * MIB, 89, at(WARM), home)),
            stand_in("notes.record", "short", KIB, 400, at(WARM), home),
            file(stand_in(
                "notes.file",
                "cooled",
                8 * MIB,
                1000,
                at(COOL),
                home,
            )),
        ],
        spaces: roomy(),
    };
    let key = |n: usize| page.things[n].key.clone();
    // A large file and a long body unused past 90 days go cool; one used 89 days ago, a short body and a file at cool
    // stay: nothing goes cold.
    assert_eq!(
        told(&mut v, &page),
        [(key(0), at(COOL)), (key(1), at(COOL))]
    );

    // The days are the Setting's.
    v.put_setting(keys::COOL_AFTER_DAYS, Value::Int(60));
    let now = told(&mut v, &page);
    assert_eq!(
        now,
        [(key(0), at(COOL)), (key(1), at(COOL)), (key(2), at(COOL))]
    );
}

#[test]
fn a_pin_wins_over_the_policy_and_the_narrower_pin_over_the_wider() {
    let mut v = vault();
    let unused = |name, place, kept| file(stand_in("notes.file", name, 8 * MIB, 200, kept, place));
    let garden = in_project("home", "garden");
    let page = Asked {
        things: vec![
            unused("in_the_project", garden, at(WARM)),
            unused("pinned_itself", garden, at(WARM)),
            unused("in_the_world", in_world("home"), at(COOL)),
            unused("elsewhere", in_world("away"), at(WARM)),
            Thing {
                bytes: KIB,
                ..unused("small", garden, at(WARM))
            },
            Thing {
                bytes: KIB,
                ..unused("small_pinned", in_world("away"), at(WARM))
            },
        ],
        spaces: roomy(),
    };
    let key = |n: usize| page.things[n].key.clone();
    // The policy alone: each large one goes cool, the one at cool stays, and the small ones are below its reach.
    assert_eq!(
        told(&mut v, &page),
        [(key(0), at(COOL)), (key(1), at(COOL)), (key(3), at(COOL))]
    );

    let notes = PinOn::Kind(Name::new("notes"));
    assert_eq!(
        pin(&mut v, notes.clone(), Rule::At(HOT.into())).replaced,
        None
    );
    pin(&mut v, PinOn::World(world("home")), Rule::At(WARM.into()));
    pin(
        &mut v,
        PinOn::Project(project("garden")),
        Rule::At(COLD.into()),
    );
    pin(&mut v, PinOn::Thing(key(1)), Rule::Never(COLD.into()));
    pin(&mut v, PinOn::Thing(key(5)), Rule::At(COOL.into()));
    assert_eq!(
        told(&mut v, &page),
        [
            // The project's pin over the World's, the kind's and the policy's cool: cold, on a person's act.
            (key(0), at(COLD)),
            // Its own pin over the project's: never cold, so the policy's cool.
            (key(1), at(COOL)),
            // The World's over the kind's: out of cool, to warm.
            (key(2), at(WARM)),
            // The kind's over the policy's cool.
            (key(3), at(HOT)),
            // A pin on one thing reaches below the smallest bytes; one on a category does not (the fifth stays).
            (key(5), at(COOL)),
        ]
    );

    // At least warm: the readier of the pin's warm and the policy's cool is warm, where the fourth is kept already, so
    // it is told nothing; the others are told as before.
    let replaced = pin(&mut v, notes, Rule::AtLeast(WARM.into())).replaced;
    assert_eq!(replaced, Some(Rule::At(HOT.into())));
    assert_eq!(
        told(&mut v, &page),
        [
            (key(0), at(COLD)),
            (key(1), at(COOL)),
            (key(2), at(WARM)),
            (key(5), at(COOL)),
        ]
    );
    let put = pins(&mut v)
        .pins
        .iter()
        .filter(|shown| !shown.shipped)
        .count();
    assert_eq!(put, 5);
}

#[test]
fn a_tier_of_the_owners_own_name_works_with_no_change_of_code() {
    let mut v = vault();
    let glacier = Tier {
        name: "glacier".into(),
        pairs: vec![Pair {
            packing: zstd(22, 4 * MIB, true),
            spot: Spot::Folder,
        }],
    };
    let archive = |kept| {
        file(stand_in(
            "notes.file",
            "archive",
            64 * MIB,
            10,
            kept,
            in_world("home"),
        ))
    };
    let notes = PinOn::Kind(Name::new("notes.file"));
    let to_glacier = Pin {
        on: notes.clone(),
        rule: Rule::At(glacier.name.clone()),
    };
    // No such name yet: the pin is refused.
    let answer = v.owner_answer(verbs::PIN_PUT, &to_glacier, log_place());
    assert_eq!(refused(answer).word, words::NO_SUCH_TIER);

    // The Owner adds a name to the Setting, with a list of its own.
    let mut tiers = Tiers::shipped();
    tiers.list.push(glacier.clone());
    v.put_setting(keys::TIERS, tiers.to_value());
    pin(&mut v, notes, to_glacier.rule.clone());
    let page = Asked {
        things: vec![archive(at(WARM))],
        spaces: roomy(),
    };
    assert_eq!(
        told(&mut v, &page),
        [(page.things[0].key.clone(), glacier.pairs.clone())]
    );

    // Kept there, it stays, and is said to be at it.
    let kept = Asked {
        things: vec![archive(glacier.pairs.clone())],
        spaces: roomy(),
    };
    assert!(told(&mut v, &kept).is_empty());
    let dry = preview(
        &mut v,
        &kept,
        Some("finish(JSON.stringify([[0, 'cool']]))"),
        Some(Vec::new()),
    );
    assert_eq!(dry.moves[0].from.as_deref(), Some("glacier"));

    // The name taken out of the Setting: its things go back to warm, the pin on it with them.
    v.put_setting(keys::TIERS, Tiers::shipped().to_value());
    let back = Move {
        key: kept.things[0].key.clone(),
        from: None,
        to: WARM.into(),
        pairs: at(WARM),
    };
    assert_eq!(preview(&mut v, &kept, None, None).moves, [back]);
    assert_eq!(
        told(&mut v, &kept),
        [(kept.things[0].key.clone(), at(WARM))]
    );
}

#[test]
fn a_policy_that_fails_or_never_ends_names_nothing_and_the_mover_is_told_nothing() {
    let mut v = vault();
    let page = Asked {
        things: vec![file(stand_in(
            "notes.file",
            "film",
            8 * MIB,
            200,
            at(WARM),
            in_world("home"),
        ))],
        spaces: roomy(),
    };
    assert_eq!(
        told(&mut v, &page).len(),
        1,
        "the shipped policy names cool for it"
    );
    // A pin stands on it too: it moves no more than the policy when the policy names nothing.
    pin(
        &mut v,
        PinOn::Thing(page.things[0].key.clone()),
        Rule::At(HOT.into()),
    );
    let policies = [
        "throw new Error('no tier today');",
        "while (true) {}",
        "finish('cool, please');",
        "const never = 1;",
    ];
    for policy in policies {
        let record = keep_policy(&mut v, policy, log_place());
        v.put_setting(keys::POLICY, Value::Text(record.to_hex()));
        let mut mover = Recorder::default();
        let refusal = v.ask_tier_of(&page, &mut mover).expect_err(policy);
        assert_eq!(refusal.word, words::POLICY_FAILED, "{policy}: {refusal:?}");
        assert!(mover.told.is_empty(), "{policy}");
        let dry = preview(&mut v, &page, None, None);
        assert!(
            dry.moves.is_empty() && dry.frees.is_empty(),
            "{policy}: {dry:?}"
        );
        assert!(dry.failed.is_some(), "{policy}");
    }
}

#[test]
fn a_policy_that_calls_a_verb_that_writes_names_nothing_and_no_row_is_written() {
    let mut v = vault();
    let page = Asked {
        things: vec![file(stand_in(
            "notes.file",
            "film",
            8 * MIB,
            200,
            at(WARM),
            in_world("home"),
        ))],
        spaces: roomy(),
    };
    assert_eq!(
        told(&mut v, &page).len(),
        1,
        "the shipped policy names cool for it"
    );
    // It pins every file cold with the pack's own verb that writes, then names cold for the film itself; a policy
    // that catches what its call threw goes on to its answer.
    let policy = format!(
        "try {{ await globalThis.__callVerb('{}', {{ on: {{ Kind: 'notes.file' }}, rule: {{ At: '{COLD}' }} }}); }} catch (e) {{}}\nfinish(JSON.stringify([[0, '{COLD}']]));",
        verbs::PIN_PUT
    );
    let record = keep_policy(&mut v, &policy, log_place());
    v.put_setting(keys::POLICY, Value::Text(record.to_hex()));
    // Every row but the Gate's and the log's own records of the acts.
    let rows = |v: &mut Vault| {
        let snapshot = v.host().gate().store_snapshot();
        let of_acts = |key: &RowKey| {
            ["gate.", "vault."]
                .iter()
                .any(|t| key.table.as_str().starts_with(t))
        };
        let kept = snapshot.raw_rows().filter(|(key, _)| !of_acts(key));
        kept.map(|(key, row)| (key.clone(), row.clone()))
            .collect::<Vec<_>>()
    };
    let (pinned, before) = (pins(&mut v), rows(&mut v));

    // Its call is refused: the program is stopped at it, and the policy names nothing.
    let mut mover = Recorder::default();
    let refusal = v
        .ask_tier_of(&page, &mut mover)
        .expect_err("the policy names nothing");
    assert_eq!(refusal.word, words::POLICY_FAILED);
    assert!(
        refusal.why.contains(IMPORT_NOT_NAMED.as_str()),
        "{refusal:?}"
    );
    assert!(mover.told.is_empty());
    let dry = preview(&mut v, &page, None, None);
    assert_eq!(dry.failed, Some(IMPORT_NOT_NAMED));
    assert!(dry.moves.is_empty() && dry.frees.is_empty(), "{dry:?}");

    assert_eq!(pins(&mut v), pinned);
    let after = rows(&mut v);
    let changed: Vec<_> = after
        .iter()
        .filter(|row| !before.contains(row))
        .map(|(key, _)| key)
        .collect();
    assert_eq!(after.len(), before.len(), "{changed:?}");
    assert!(changed.is_empty(), "no row is written: {changed:?}");
}

#[test]
fn the_dry_verb_moves_nothing_and_tells_what_would_move_and_the_bytes_it_frees() {
    let mut v = vault();
    let home = in_world("home");
    let page = Asked {
        things: vec![
            file(stand_in("notes.file", "film", 8 * MIB, 200, at(HOT), home)),
            file(stand_in("notes.file", "scan", 2 * MIB, 100, at(WARM), home)),
            stand_in("notes.record", "today", 64 * KIB, 0, at(HOT), home),
        ],
        spaces: roomy(),
    };
    let key = |n: usize| page.things[n].key.clone();
    let to = |n: usize, from: &str, to: &str| Move {
        key: key(n),
        from: Some(from.into()),
        to: to.into(),
        pairs: at(to),
    };
    // The film leaves memory for cool, the scan is packed again in the folder: only the film's copy frees bytes.
    let dry = preview(&mut v, &page, None, None);
    assert_eq!(dry.moves, [to(0, HOT, COOL), to(1, WARM, COOL)]);
    assert_eq!(
        dry.frees,
        [Freed {
            spot: Spot::Memory,
            bytes: 8 * MIB
        }]
    );
    assert_eq!(dry.failed, None);

    // Any pin, dry.
    let cold = vec![Pin {
        on: PinOn::Thing(key(0)),
        rule: Rule::At(COLD.into()),
    }];
    assert_eq!(
        preview(&mut v, &page, None, Some(cold)).moves[0],
        to(0, HOT, COLD)
    );
    // Any policy, dry: one that lets go of the record frees its bytes of memory.
    let dry = preview(
        &mut v,
        &page,
        Some("finish(JSON.stringify([[2, 'warm']]))"),
        Some(Vec::new()),
    );
    assert_eq!(dry.moves, [to(2, HOT, WARM)]);
    assert_eq!(
        dry.frees,
        [Freed {
            spot: Spot::Memory,
            bytes: 64 * KIB
        }]
    );

    // Nothing moved and nothing stands: the pins are the shipped ones, and the core is told what the first dry run said.
    assert!(pins(&mut v).pins.iter().all(|shown| shown.shipped));
    assert_eq!(
        told(&mut v, &page),
        [(key(0), at(COOL)), (key(1), at(COOL))]
    );
}

#[test]
fn with_every_shipped_pin_taken_out_no_answer_changes() {
    let mut v = vault();
    let home = in_world("home");
    let quick = |kind, name, bytes| stand_in(kind, name, bytes, 0, at(HOT), home);
    let page = Asked {
        things: vec![
            quick("grant.grant", "a_grant", 6 * KIB),
            quick("people.person_admitted", "a_person", 5 * KIB),
            quick("setting.value", "a_setting", 8 * KIB),
            cache(stand_in(
                "memory.index.words.posting",
                "the_words",
                2 * MIB,
                0,
                made(HOT),
                home,
            )),
            file(stand_in("notes.file", "film", 4 * MIB, 200, at(HOT), home)),
            cache(stand_in("notes.cache", "a_cache", MIB, 10, made(HOT), home)),
        ],
        // Memory near its end: the policy lets go there too.
        spaces: spaces((10 * MIB, 17 * MIB / 2), (1024 * MIB, MIB)),
    };
    let key = |n: usize| page.things[n].key.clone();
    let before = told(&mut v, &page);
    assert_eq!(before, [(key(4), at(COOL)), (key(5), made(WARM))]);
    let dry = preview(&mut v, &page, None, None);

    let shipped = pins(&mut v).pins;
    assert_eq!(shipped.len(), 4);
    for shown in shipped {
        assert!(shown.shipped);
        let dropped: PinDropped = v.owner(verbs::PIN_DROP, &shown.pin.on, log_place());
        assert_eq!(
            dropped,
            PinDropped {
                was: shown.pin.rule,
                shipped: true
            }
        );
    }
    assert!(pins(&mut v).pins.is_empty());
    assert_eq!(told(&mut v, &page), before);
    assert_eq!(preview(&mut v, &page, None, None), dry);
}

#[test]
fn the_policy_is_handed_each_places_size_and_fill_and_runs_early_near_the_end() {
    let mut v = vault();
    let home = in_world("home");
    let page = |fill| Asked {
        things: vec![
            stand_in("notes.record", "older", MIB, 3, at(HOT), home),
            stand_in("notes.record", "newer", 2 * MIB, 1, at(HOT), home),
        ],
        spaces: spaces((10 * MIB, fill), (1024 * MIB, 3 * MIB)),
    };
    // Each place's size and fill, as a program is handed them.
    let probe = "const asked = JSON.parse(input);
        const seen = asked.spaces.map((s) => `${s.place} ${s.size} ${s.fill}`).join(', ');
        const sizes = 'memory 10485760 7340032, folder 1073741824 3145728';
        finish(JSON.stringify(seen === sizes ? [[0, 'warm']] : []));";
    let dry = preview(&mut v, &page(7 * MIB), Some(probe), Some(Vec::new()));
    assert_eq!(dry.moves.len(), 1, "{dry:?}");

    // The shipped policy: under 80 percent of the size it lets go of nothing.
    assert!(told(&mut v, &page(8 * MIB - 1)).is_empty());
    // At 80 percent, before the place is full, it lets go of the longest unused until the fill is under it again.
    let near = page(8 * MIB);
    assert_eq!(
        told(&mut v, &near),
        [(near.things[0].key.clone(), at(WARM))]
    );
    // The share is the Setting's.
    v.put_setting(keys::EARLY_SHARE, Value::Int(90));
    assert!(told(&mut v, &near).is_empty());
}

#[test]
fn a_full_place_lets_go_of_caches_first_and_stops_before_the_word_index() {
    let mut v = vault();
    let home = in_world("home");
    let page = Asked {
        things: vec![
            stand_in("notes.record", "unused_longest", 3 * MIB, 30, at(HOT), home),
            cache(stand_in(
                "notes.cache",
                "cache_newer",
                2 * MIB,
                1,
                made(HOT),
                home,
            )),
            cache(stand_in(
                "notes.cache",
                "cache_older",
                MIB,
                5,
                made(HOT),
                home,
            )),
            cache(stand_in(
                "memory.index.words.posting",
                "the_words",
                4 * MIB,
                60,
                made(HOT),
                home,
            )),
        ],
        spaces: spaces((10 * MIB, 10 * MIB), (1024 * MIB, MIB)),
    };
    let key = |n: usize| page.things[n].key.clone();
    // Full: the caches go first, though another thing was unused longer, and after them the fill is under the share.
    assert_eq!(
        told(&mut v, &page),
        [(key(1), made(WARM)), (key(2), made(WARM))]
    );
    // At a share of 30 percent the place is still near its end after the caches: then the rest, and never the word index.
    v.put_setting(keys::EARLY_SHARE, Value::Int(30));
    let more = told(&mut v, &page);
    assert_eq!(
        more,
        [
            (key(0), at(WARM)),
            (key(1), made(WARM)),
            (key(2), made(WARM))
        ]
    );
}

#[test]
fn where_asks_no_second_copy_of_a_file_made_from_rows() {
    let mut v = vault();
    let home = in_world("home");
    let page = Asked {
        things: vec![
            file(stand_in("notes.file", "plain", 8 * MIB, 0, at(WARM), home)),
            cache(file(stand_in(
                "notes.file",
                "made",
                8 * MIB,
                0,
                made(WARM),
                home,
            ))),
        ],
        spaces: roomy(),
    };
    let key = |n: usize| page.things[n].key.clone();
    let files = PinOn::Kind(Name::new("notes.file"));
    // Hot: memory over warm's copy in the folder; a file made from rows is kept in memory alone.
    pin(&mut v, files.clone(), Rule::At(HOT.into()));
    let memory = Pair {
        packing: PLAIN,
        spot: Spot::Memory,
    };
    assert_eq!(
        told(&mut v, &page),
        [(key(0), at(HOT)), (key(1), vec![memory])]
    );

    // A tier of two copies: a file made from rows is kept at the first alone.
    let two = vec![
        Pair {
            packing: zstd(9, MIB, false),
            spot: Spot::Folder,
        },
        Pair {
            packing: zstd(19, MIB, true),
            spot: Spot::Folder,
        },
    ];
    let mut tiers = Tiers::shipped();
    tiers.list.insert(
        2,
        Tier {
            name: "mirrored".into(),
            pairs: two.clone(),
        },
    );
    v.put_setting(keys::TIERS, tiers.to_value());
    pin(&mut v, files, Rule::At("mirrored".into()));
    assert_eq!(
        told(&mut v, &page),
        [(key(0), two.clone()), (key(1), two[..1].to_vec())]
    );
}

#[test]
fn last_use_is_written_in_batches_and_a_walk_does_not_count() {
    let thing = |name: &str| RowKey::new(Name::new("notes.record"), name.as_bytes().to_vec());
    let (a, b, c) = (thing("a"), thing("b"), thing("c"));
    let mut last = LastUse::new(3);
    // A pass over the whole vault, the mover and a check are no use.
    for by in [Use::Walk, Use::Mover, Use::Check] {
        assert_eq!(last.used(&a, by, Moment(5)), None);
    }
    assert_eq!(last.waiting(&a), None);
    // An act's use is held in memory, its last one kept, and nothing is written one by one.
    assert_eq!(last.used(&a, Use::Act, Moment(10)), None);
    assert_eq!(last.used(&a, Use::Act, Moment(30)), None);
    assert_eq!(last.used(&b, Use::Act, Moment(20)), None);
    assert_eq!(last.used(&a, Use::Walk, Moment(40)), None);
    assert_eq!(last.used(&a, Use::Act, Moment(25)), None);
    assert_eq!(last.waiting(&a), Some(Moment(30)));
    // The batch is written whole once it is full, and memory keeps none of it.
    let batch = last.used(&c, Use::Act, Moment(50));
    let written = vec![
        (a.clone(), Moment(30)),
        (b.clone(), Moment(20)),
        (c, Moment(50)),
    ];
    assert_eq!(batch, Some(written));
    assert_eq!(last.waiting(&a), None);
    // What waits as the vault closes is written then, in one batch.
    assert_eq!(last.used(&b, Use::Act, Moment(60)), None);
    assert_eq!(last.take(), vec![(b, Moment(60))]);
}

#[test]
fn a_pin_put_at_one_world_never_moves_a_thing_of_another_world_or_of_the_vault() {
    let mut v = vault();
    let world_a = in_world("a");
    let world_b = in_world("b");
    let project_b = in_project("b", "secret");
    let alice = v.let_in("alice", Some(world_a));
    v.give(
        Holder::person(alice.person),
        None,
        &[verbs::PIN_PUT],
        Reach::At(world_a),
    );

    let page = Asked {
        things: vec![
            file(stand_in(
                "notes.file",
                "in_a",
                8 * MIB,
                1,
                at(WARM),
                world_a,
            )),
            file(stand_in(
                "notes.file",
                "in_b",
                8 * MIB,
                1,
                at(WARM),
                project_b,
            )),
            file(stand_in(
                "notes.file",
                "at_vault",
                8 * MIB,
                1,
                at(WARM),
                log_place(),
            )),
            file(stand_in(
                "notes.file",
                "in_c",
                8 * MIB,
                1,
                at(WARM),
                in_world("c"),
            )),
        ],
        spaces: roomy(),
    };
    let key = |n: usize| page.things[n].key.clone();

    // Alice holds no Grant at World B.
    let at_b = Pin {
        on: PinOn::World(world("b")),
        rule: Rule::At(COLD.into()),
    };
    refused(v.call_as(&alice.key, verbs::PIN_PUT, &at_b, world_b));

    // At World A, Alice puts pins on World B, on a project in B, on a thing in B, and on Kind("notes").
    // Because each pin carries its keeping place into the match, none of them reaches outside World A.
    for on in [
        PinOn::World(world("b")),
        PinOn::Project(project("secret")),
        PinOn::Thing(key(1)),
        PinOn::Kind(Name::new("notes")),
    ] {
        let _: PinPut = v.done_by(
            Some(alice.key),
            verbs::PIN_PUT,
            &Pin {
                on,
                rule: Rule::At(COLD.into()),
            },
            world_a,
        );
    }

    // Only the note inside World A moves to cold; World B's, the vault's and World C's are untouched.
    assert_eq!(told(&mut v, &page), [(key(0), at(COLD))]);
}

#[test]
fn a_drop_at_one_world_leaves_the_shipped_and_the_vaults_pins_in_force_elsewhere() {
    let mut v = vault();
    let world_a = in_world("a");
    let world_b = in_world("b");
    let notes = PinOn::Kind(Name::new("notes"));
    let grants = PinOn::Kind(Name::new("grant"));
    pin(&mut v, notes.clone(), Rule::At(HOT.into()));

    let alice = v.let_in("alice", Some(world_a));
    v.give(
        Holder::person(alice.person),
        None,
        &[verbs::PIN_PUT, verbs::PIN_DROP],
        Reach::At(world_a),
    );

    // Dropping a shipped pin or a vault-place pin from World A is refused: a drop at a narrower place
    // never takes out a wider place's pin.
    assert_eq!(
        refused(v.call_as(&alice.key, verbs::PIN_DROP, &grants, world_a)).word,
        words::NO_PIN
    );
    assert_eq!(
        refused(v.call_as(&alice.key, verbs::PIN_DROP, &notes, world_a)).word,
        words::NO_PIN
    );

    // A pin Alice puts at World A can be dropped at World A, without disturbing the vault's pin.
    let _: PinPut = v.done_by(
        Some(alice.key),
        verbs::PIN_PUT,
        &Pin {
            on: notes.clone(),
            rule: Rule::At(COLD.into()),
        },
        world_a,
    );
    let dropped: PinDropped = v.done_by(Some(alice.key), verbs::PIN_DROP, &notes, world_a);
    assert_eq!(
        dropped,
        PinDropped {
            was: Rule::At(COLD.into()),
            shipped: false
        }
    );
    assert_eq!(
        refused(v.call_as(&alice.key, verbs::PIN_DROP, &notes, world_a)).word,
        words::NO_PIN
    );

    // Both the shipped `grant` pin and the vault's `notes` pin remain in force at World B, the vault, and World A.
    let page = Asked {
        things: vec![
            stand_in("grant.grant", "grant_b", 6 * KIB, 200, at(HOT), world_b),
            stand_in(
                "grant.grant",
                "grant_vault",
                6 * KIB,
                200,
                at(HOT),
                log_place(),
            ),
            stand_in("grant.grant", "grant_a", 6 * KIB, 200, at(HOT), world_a),
            file(stand_in(
                "notes.file",
                "note_b",
                8 * MIB,
                200,
                at(HOT),
                world_b,
            )),
            file(stand_in(
                "notes.file",
                "note_vault",
                8 * MIB,
                200,
                at(HOT),
                log_place(),
            )),
            file(stand_in(
                "notes.file",
                "note_a",
                8 * MIB,
                200,
                at(HOT),
                world_a,
            )),
        ],
        spaces: roomy(),
    };
    assert!(told(&mut v, &page).is_empty());

    let at_vault = pins(&mut v).pins;
    assert!(at_vault.contains(&PinShown {
        pin: Pin {
            on: grants.clone(),
            rule: Rule::At(HOT.into()),
        },
        shipped: true,
    }));
    assert!(at_vault.contains(&PinShown {
        pin: Pin {
            on: notes.clone(),
            rule: Rule::At(HOT.into()),
        },
        shipped: false,
    }));
}

#[test]
fn pins_and_preview_at_a_world_show_the_pins_the_core_uses_there_the_vaults_among_them() {
    let mut v = vault();
    let world_a = in_world("a");
    let world_b = in_world("b");
    let notes = PinOn::Kind(Name::new("notes"));
    let photos = PinOn::Kind(Name::new("photos"));
    let videos = PinOn::Kind(Name::new("videos"));
    let on_b = PinOn::World(world("b"));

    // Vault pins: `notes` everywhere, `World(b)` for B alone.
    pin(&mut v, notes.clone(), Rule::At(HOT.into()));
    pin(&mut v, on_b.clone(), Rule::At(COLD.into()));
    // World-specific pins: `photos` at A, `videos` at B.
    let _: PinPut = v.owner(
        verbs::PIN_PUT,
        &Pin {
            on: photos.clone(),
            rule: Rule::At(COLD.into()),
        },
        world_a,
    );
    let _: PinPut = v.owner(
        verbs::PIN_PUT,
        &Pin {
            on: videos.clone(),
            rule: Rule::At(COLD.into()),
        },
        world_b,
    );

    let member = v.let_in("member_a", Some(world_a));
    let shown_a: Pins = v.done_by(Some(member.key), verbs::PINS, &PinsAsked {}, world_a);
    // At World A: all 4 shipped pins, the vault's `notes` pin, and World A's `photos` pin;
    // neither World B's `videos` pin nor the vault's `World(b)` pin.
    assert_eq!(shown_a.pins.iter().filter(|s| s.shipped).count(), 4);
    assert!(shown_a.pins.contains(&PinShown {
        pin: Pin {
            on: notes.clone(),
            rule: Rule::At(HOT.into()),
        },
        shipped: false,
    }));
    assert!(shown_a.pins.contains(&PinShown {
        pin: Pin {
            on: photos.clone(),
            rule: Rule::At(COLD.into()),
        },
        shipped: false,
    }));
    assert!(!shown_a.pins.iter().any(|s| s.pin.on == videos));
    assert!(!shown_a.pins.iter().any(|s| s.pin.on == on_b));

    // At the vault's place, the World-A pin is seen too.
    let shown_vault = pins(&mut v).pins;
    assert!(shown_vault.iter().any(|s| s.pin.on == photos));
    assert!(shown_vault.iter().any(|s| s.pin.on == videos));

    let page = Asked {
        things: vec![
            stand_in("grant.grant", "g", 6 * KIB, 200, at(HOT), world_a),
            file(stand_in("notes.file", "n", 8 * MIB, 200, at(HOT), world_a)),
            file(stand_in("photos.file", "p", 8 * MIB, 1, at(WARM), world_a)),
            file(stand_in(
                "videos.file",
                "vid",
                8 * MIB,
                1,
                at(WARM),
                world_a,
            )),
            file(stand_in(
                "other.file",
                "old",
                8 * MIB,
                200,
                at(WARM),
                world_a,
            )),
        ],
        spaces: roomy(),
    };
    let key = |n: usize| page.things[n].key.clone();
    let dry_a: Preview = v.done_by(
        Some(member.key),
        verbs::PREVIEW,
        &PreviewAsked {
            page: page.clone(),
            policy: None,
            pins: None,
        },
        world_a,
    );
    assert_eq!(dry_a.failed, None);
    let preview_pairs: Vec<(RowKey, Vec<Pair>)> = dry_a
        .moves
        .iter()
        .map(|m| (m.key.clone(), m.pairs.clone()))
        .collect();
    let core_told = told(&mut v, &page);
    assert_eq!(core_told, [(key(2), at(COLD)), (key(4), at(COOL))]);
    assert_eq!(preview_pairs, core_told);

    // A World-A pin on the same subject shadows the vault's pin in `storage.pins` and `storage.preview` at World A.
    let _: PinPut = v.owner(
        verbs::PIN_PUT,
        &Pin {
            on: notes.clone(),
            rule: Rule::At(COLD.into()),
        },
        world_a,
    );
    let shown_a2: Pins = v.done_by(Some(member.key), verbs::PINS, &PinsAsked {}, world_a);
    let notes_at_a: Vec<&PinShown> = shown_a2.pins.iter().filter(|s| s.pin.on == notes).collect();
    assert_eq!(
        notes_at_a,
        [&PinShown {
            pin: Pin {
                on: notes,
                rule: Rule::At(COLD.into()),
            },
            shipped: false,
        }]
    );
    let dry_a2: Preview = v.done_by(
        Some(member.key),
        verbs::PREVIEW,
        &PreviewAsked {
            page: page.clone(),
            policy: None,
            pins: None,
        },
        world_a,
    );
    let preview_pairs2: Vec<(RowKey, Vec<Pair>)> = dry_a2
        .moves
        .iter()
        .map(|m| (m.key.clone(), m.pairs.clone()))
        .collect();
    assert_eq!(preview_pairs2, told(&mut v, &page));
}

#[test]
fn with_warm_taken_out_of_the_tiers_a_full_memory_still_lets_go_of_caches_first_and_at_least_never_packs_harder()
 {
    let mut v = vault();
    let home = in_world("home");

    // Take `warm` out of `storage.tiers`: `[hot, cool, cold]`.
    let mut without_warm = Tiers::shipped();
    without_warm.list.retain(|tier| tier.name != WARM);
    assert_eq!(without_warm.order(), [HOT, WARM, COOL, COLD]);
    assert_eq!(without_warm.rank(HOT), 0);
    assert_eq!(without_warm.rank(WARM), 1);
    assert_eq!(without_warm.rank(COOL), 2);
    assert_eq!(without_warm.rank(COLD), 3);
    assert_eq!(without_warm.rank("unknown"), 1);
    // `Never("cool")` with `warm` removed picks the tier beside `cool` in `storage.tiers` (`hot`), never `cool`.
    assert_eq!(
        tier_pins::apply(&Rule::Never(COOL.into()), COOL, &without_warm),
        HOT
    );
    // Also check lists without memory tiers and an empty list.
    let mut folder_only = without_warm.clone();
    folder_only.list.retain(|tier| tier.name != HOT);
    assert_eq!(folder_only.order(), [WARM, COOL, COLD]);
    assert!(folder_only.rank(WARM) < folder_only.rank(COOL));
    let empty = Tiers { list: Vec::new() };
    assert_eq!(empty.order(), [WARM]);
    assert_eq!(empty.rank(WARM), 0);

    v.put_setting(keys::TIERS, without_warm.to_value());

    // 1. With memory full, caches are still let go first (to the stand-in `warm`), before older non-cache things,
    //    and never the word index.
    let full = Asked {
        things: vec![
            stand_in("notes.record", "unused_longest", 3 * MIB, 30, at(HOT), home),
            cache(stand_in(
                "notes.cache",
                "cache_newer",
                2 * MIB,
                1,
                made(HOT),
                home,
            )),
            cache(stand_in(
                "notes.cache",
                "cache_older",
                MIB,
                5,
                made(HOT),
                home,
            )),
            cache(stand_in(
                "memory.index.words.posting",
                "the_words",
                4 * MIB,
                60,
                made(HOT),
                home,
            )),
        ],
        spaces: spaces((10 * MIB, 10 * MIB), (1024 * MIB, MIB)),
    };
    let key = |n: usize| full.things[n].key.clone();
    assert_eq!(
        told(&mut v, &full),
        [(key(1), made(WARM)), (key(2), made(WARM))]
    );

    // 2. "At least cool" never packs a warm-based thing harder (stays at stand-in `warm`, never `cool`).
    pin(
        &mut v,
        PinOn::Kind(Name::new("notes.file")),
        Rule::AtLeast(COOL.into()),
    );
    let page = Asked {
        things: vec![
            file(stand_in(
                "notes.file",
                "fresh_warm",
                8 * MIB,
                10,
                at(WARM),
                home,
            )),
            file(stand_in(
                "notes.file",
                "old_warm",
                8 * MIB,
                200,
                at(WARM),
                home,
            )),
            file(stand_in(
                "notes.file",
                "evicted_hot",
                3 * MIB,
                10,
                at(HOT),
                home,
            )),
        ],
        spaces: spaces((10 * MIB, 10 * MIB), (1024 * MIB, MIB)),
    };
    // `fresh_warm` stays at stand-in warm (not told to move to cool); `old_warm` cools past 90 days;
    // `evicted_hot` leaves full memory to stand-in warm (not packed harder to cool by `AtLeast("cool")`).
    assert_eq!(
        told(&mut v, &page),
        [
            (page.things[1].key.clone(), at(COOL)),
            (page.things[2].key.clone(), at(WARM)),
        ]
    );

    // 3. Even with both `hot` and `warm` removed (`[cool, cold]`), `AtLeast("cool")` still leaves warm at warm.
    v.put_setting(keys::TIERS, folder_only.to_value());
    let warm_only = Asked {
        things: vec![file(stand_in(
            "notes.file",
            "fresh_warm",
            8 * MIB,
            10,
            at(WARM),
            home,
        ))],
        spaces: roomy(),
    };
    assert!(told(&mut v, &warm_only).is_empty());
}

#[test]
fn a_shipped_pin_keeps_a_small_old_grant_hot() {
    let mut v = vault();
    let home = in_world("home");
    let grant = stand_in("grant.grant", "a_grant", 6 * KIB, 200, at(HOT), home);
    let page = Asked {
        things: vec![grant.clone()],
        spaces: roomy(),
    };

    // With the shipped pins in force, the 6 KiB grant unused for 200 days stays hot.
    assert!(told(&mut v, &page).is_empty());

    // With the shipped pins taken out, the shipped policy moves it to cool.
    for shown in pins(&mut v).pins {
        assert!(shown.shipped);
        let _: PinDropped = v.owner(verbs::PIN_DROP, &shown.pin.on, log_place());
    }
    assert!(pins(&mut v).pins.is_empty());
    assert_eq!(told(&mut v, &page), [(grant.key, at(COOL))]);
}

#[test]
fn the_policy_setting_names_a_kept_program_and_a_name_with_no_program_moves_nothing() {
    let mut v = vault();
    let home = in_world("home");
    let page = Asked {
        things: vec![
            file(stand_in("notes.file", "fresh", 8 * MIB, 1, at(WARM), home)),
            file(stand_in("notes.file", "old", 8 * MIB, 200, at(WARM), home)),
        ],
        spaces: roomy(),
    };
    let key = |n: usize| page.things[n].key.clone();

    // Empty `storage.policy` runs the shipped policy: only the old file goes cool.
    assert_eq!(told(&mut v, &page), [(key(1), at(COOL))]);

    // A policy kept in a `memory.record` at the vault place and named by its hex id runs as the policy in force.
    let to_cold = keep_policy(&mut v, "finish(JSON.stringify([[0, 'cold']]))", log_place());
    v.put_setting(keys::POLICY, Value::Text(to_cold.to_hex()));
    assert_eq!(told(&mut v, &page), [(key(0), at(COLD))]);
    let dry = preview(&mut v, &page, None, None);
    assert_eq!(dry.failed, None);
    assert_eq!(dry.moves.len(), 1);
    assert_eq!(
        (dry.moves[0].key.clone(), dry.moves[0].to.as_str()),
        (key(0), COLD)
    );

    // A policy kept in a `memory.record` in a World also runs when named by its hex id.
    let to_hot = keep_policy(&mut v, "finish(JSON.stringify([[0, 'hot']]))", home);
    v.put_setting(keys::POLICY, Value::Text(to_hot.to_hex()));
    assert_eq!(told(&mut v, &page), [(key(0), at(HOT))]);

    // Even with a pin on `fresh`, a bad name or a record that is no program gives `storage.policy_failed`
    // and tells the mover nothing.
    pin(&mut v, PinOn::Thing(key(0)), Rule::At(COLD.into()));
    let missing = Id::of(Purpose::new("storage.test_missing_policy"), &[b"none"]).to_hex();
    let prose = keep_policy(&mut v, "Just a plain note about the orchard.", log_place()).to_hex();
    let empty_record = keep_policy(&mut v, "", log_place()).to_hex();
    let bad_values = [
        // Code text put directly in the Setting (not a record id).
        (
            "inline_code",
            "finish(JSON.stringify([[0, 'cold']]))".to_owned(),
        ),
        // A valid hex id that reads no record.
        ("missing_id", missing),
        // A kept record whose text is not a program.
        ("prose_record", prose),
        // A kept record with empty text.
        ("empty_record", empty_record),
    ];
    for (label, value) in bad_values {
        v.put_setting(keys::POLICY, Value::Text(value));
        let mut mover = Recorder::default();
        let refusal = v.ask_tier_of(&page, &mut mover).expect_err(label);
        assert_eq!(refusal.word, words::POLICY_FAILED, "{label}: {refusal:?}");
        assert!(mover.told.is_empty(), "{label}");
        let dry = preview(&mut v, &page, None, None);
        assert!(
            dry.moves.is_empty() && dry.frees.is_empty(),
            "{label}: {dry:?}"
        );
        assert!(dry.failed.is_some(), "{label}");
    }

    // Setting `storage.policy` back to empty restores the shipped policy.
    v.put_setting(keys::POLICY, Value::Text(String::new()));
    assert_eq!(
        told(&mut v, &page),
        [(key(0), at(COLD)), (key(1), at(COOL))]
    );
}
