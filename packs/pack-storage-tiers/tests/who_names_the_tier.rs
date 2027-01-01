mod common;

use common::*;
use core_gate::tier_of::{LastUse, Use};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::RowKey;
use core_pack_api::runner::IMPORT_NOT_NAMED;
use core_pack_api::tier_of::{Asked, Pair, Space, Spot, Thing};
use pack_storage_tiers::forms::{
    Freed, Move, Pin, PinDropped, PinOn, PinPut, PinShown, Pins, PinsAsked, Preview, PreviewAsked,
    Rule,
};
use pack_storage_tiers::tiers::{COLD, COOL, HOT, PLAIN, Tier, Tiers, WARM, zstd};
use pack_storage_tiers::{keys, verbs, words};
use proofs_host::tier_of::{Recorder, stand_in};
use proofs_host::{Build, Vault, log_place, refused};

fn vault() -> Vault {
    let mut v = storage(Build::default());
    v.never_ask_for_reversible_work();
    v
}

fn world(name: &str) -> Id {
    Id::of(Purpose::new("storage.test_world"), &[name.as_bytes()])
}

fn in_world(name: &str) -> Place {
    Place::whole_world(world(name))
}

fn project(name: &str) -> Id {
    Id::of(Purpose::new("storage.test_project"), &[name.as_bytes()])
}

fn in_project(world: &str, name: &str) -> Place {
    Place {
        project: Axis::One(project(name)),
        ..in_world(world)
    }
}

fn page(things: impl Into<Vec<Thing>>) -> Asked {
    Asked {
        things: things.into(),
        spaces: spaces((1024 * MIB, MIB), (1024 * 1024 * MIB, MIB)),
    }
}

fn spaces(memory: (u64, u64), folder: (u64, u64)) -> Vec<Space> {
    let space = |spot, (size, fill)| Space { spot, size, fill };
    vec![space(Spot::Memory, memory), space(Spot::Folder, folder)]
}

fn file(name: &str, age: u64, tier: &str, place: Place) -> Thing {
    Thing {
        file: true,
        ..stand_in("notes.file", name, 8 * MIB, age, at(tier), place)
    }
}

fn cache(kind: &str, name: &str, mib: u64, days: u64) -> Thing {
    let kept = Tiers::shipped().pairs(HOT, true);
    Thing {
        made_from_rows: true,
        ..stand_in(kind, name, mib * MIB, days, kept, in_world("home"))
    }
}

fn told(v: &mut Vault, page: &Asked) -> Vec<(RowKey, Vec<Pair>)> {
    let mut mover = Recorder::default();
    let count = v.ask_tier_of(page, &mut mover).expect("store.tier_of");
    assert_eq!(count, mover.told.len());
    mover.told
}

fn expect(v: &mut Vault, page: &Asked, decisions: &[(usize, &str)]) {
    let expected: Vec<_> = decisions
        .iter()
        .map(|&(i, tier)| {
            let thing = &page.things[i];
            (
                thing.key.clone(),
                Tiers::shipped().pairs(tier, thing.made_from_rows),
            )
        })
        .collect();
    assert_eq!(told(v, page), expected);
}

fn preview(v: &mut Vault, page: &Asked, policy: Option<&str>, pins: Option<Vec<Pin>>) -> Preview {
    let args = PreviewAsked {
        page: page.clone(),
        policy: policy.map(str::to_owned),
        pins,
    };
    v.owner(verbs::PREVIEW, &args, log_place())
}

fn pins(v: &mut Vault) -> Vec<PinShown> {
    let shown: Pins = v.owner(verbs::PINS, &PinsAsked {}, log_place());
    shown.pins
}

fn fixed(on: PinOn, tier: &str) -> Pin {
    Pin {
        on,
        rule: Rule::At(tier.into()),
    }
}

#[test]
fn the_shipped_policy_names_cool_for_large_and_long_things_unused_past_cool_after_days() {
    let mut v = vault();
    let home = in_world("home");
    let page = page([
        file("film", 91, WARM, home),
        stand_in("notes.record", "long", 64 * KIB, 120, at(HOT), home),
        file("fresh", 89, WARM, home),
        stand_in("notes.record", "short", KIB, 400, at(WARM), home),
        file("cooled", 1000, COOL, home),
    ]);
    expect(&mut v, &page, &[(0, COOL), (1, COOL)]);
    v.put_setting(keys::COOL_AFTER_DAYS, Value::Int(60));
    expect(&mut v, &page, &[(0, COOL), (1, COOL), (2, COOL)]);
}

#[test]
fn a_pin_wins_over_the_policy_and_the_narrower_pin_over_the_wider() {
    let mut v = vault();
    let garden = in_project("home", "garden");
    let away = in_world("away");
    let small = |name, place| Thing {
        bytes: KIB,
        ..file(name, 200, WARM, place)
    };
    let page = page([
        file("project", 200, WARM, garden),
        file("pinned", 200, WARM, garden),
        file("world", 200, COOL, in_world("home")),
        file("away", 200, WARM, away),
        small("small", garden),
        small("small_pinned", away),
    ]);
    expect(&mut v, &page, &[(0, COOL), (1, COOL), (3, COOL)]);
    let notes = PinOn::Kind(Name::new("notes"));
    let at_one = |i: usize| PinOn::Thing(page.things[i].key.clone());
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
    pin(&mut v, at_one(1), Rule::Never(COLD.into()));
    pin(&mut v, at_one(5), Rule::At(COOL.into()));
    expect(
        &mut v,
        &page,
        &[(0, COLD), (1, COOL), (2, WARM), (3, HOT), (5, COOL)],
    );
    let replaced = pin(&mut v, notes, Rule::AtLeast(WARM.into())).replaced;
    assert_eq!(replaced, Some(Rule::At(HOT.into())));
    expect(&mut v, &page, &[(0, COLD), (1, COOL), (2, WARM), (5, COOL)]);
    assert_eq!(pins(&mut v).iter().filter(|p| !p.shipped).count(), 5);
}

#[test]
fn a_custom_tier_only_applies_while_installed() {
    let mut v = vault();
    let mut archive = file("archive", 10, WARM, in_world("home"));
    archive.bytes = 64 * MIB;
    let mut page = page([archive]);
    let glacier = Tier {
        name: "glacier".into(),
        pairs: vec![Pair {
            packing: zstd(22, 4 * MIB, true),
            spot: Spot::Folder,
        }],
    };
    let put = fixed(PinOn::Kind(Name::new("notes.file")), &glacier.name);
    let answer = v.owner_answer(verbs::PIN_PUT, &put, log_place());
    assert_eq!(refused(answer).word, words::NO_SUCH_TIER);
    let mut tiers = Tiers::shipped();
    tiers.list.push(glacier.clone());
    v.put_setting(keys::TIERS, tiers.to_value());
    pin(&mut v, put.on, put.rule);
    let key = page.things[0].key.clone();
    assert_eq!(told(&mut v, &page), [(key.clone(), glacier.pairs.clone())]);
    page.things[0].kept = glacier.pairs;
    expect(&mut v, &page, &[]);
    let dry = preview(
        &mut v,
        &page,
        Some("finish(JSON.stringify([[0,'cool']]))"),
        Some(vec![]),
    );
    assert_eq!(dry.moves[0].from.as_deref(), Some("glacier"));
    v.put_setting(keys::TIERS, Tiers::shipped().to_value());
    let fallback = Move {
        key,
        from: None,
        to: WARM.into(),
        pairs: at(WARM),
    };
    assert_eq!(preview(&mut v, &page, None, None).moves, [fallback]);
    expect(&mut v, &page, &[(0, WARM)]);
}

fn rejected(v: &mut Vault, page: &Asked) -> (Refusal, Name) {
    let mut mover = Recorder::default();
    let refusal = v.ask_tier_of(page, &mut mover).expect_err("invalid policy");
    assert_eq!(refusal.word, words::POLICY_FAILED);
    assert!(mover.told.is_empty());
    let dry = preview(v, page, None, None);
    assert!(dry.moves.is_empty() && dry.frees.is_empty());
    (
        refusal,
        dry.failed.expect("preview reports the policy failure"),
    )
}

#[test]
fn a_policy_that_fails_or_never_ends_names_nothing_and_the_mover_is_told_nothing() {
    let mut v = vault();
    let home = in_world("home");
    let page = page([file("fresh", 1, WARM, home), file("old", 200, WARM, home)]);
    expect(&mut v, &page, &[(1, COOL)]);
    let cold = "finish(JSON.stringify([[0, 'cold']]))";
    policy(&mut v, cold, log_place());
    expect(&mut v, &page, &[(0, COLD)]);
    let dry = preview(&mut v, &page, None, None);
    assert_eq!(dry.failed, None);
    assert_eq!(dry.moves.len(), 1);
    let first = page.things[0].key.clone();
    assert_eq!(
        (&dry.moves[0].key, dry.moves[0].to.as_str()),
        (&first, COLD)
    );
    policy(&mut v, "finish(JSON.stringify([[0,'hot']]))", home);
    expect(&mut v, &page, &[(0, HOT)]);
    pin(&mut v, PinOn::Thing(first), Rule::At(COLD.into()));
    for program in [
        "throw new Error('no tier today');",
        "while (true) {}",
        "finish('cool, please');",
        "const never = 1;",
        "Just a plain note about the orchard.",
        "",
    ] {
        policy(&mut v, program, log_place());
        rejected(&mut v, &page);
    }
    let missing = Id::of(Purpose::new("storage.test_missing_policy"), &[b"none"]);
    for value in [cold.to_owned(), missing.to_hex()] {
        v.put_setting(keys::POLICY, Value::Text(value));
        rejected(&mut v, &page);
    }
    v.put_setting(keys::POLICY, Value::Text(String::new()));
    expect(&mut v, &page, &[(0, COLD), (1, COOL)]);
}

#[test]
fn a_policy_that_calls_a_verb_that_writes_names_nothing_and_no_row_is_written() {
    let mut v = vault();
    let page = page([file("film", 200, WARM, in_world("home"))]);
    expect(&mut v, &page, &[(0, COOL)]);
    let program = format!(
        "try {{ await globalThis.__callVerb('{}', {{ on: {{ Kind: 'notes.file' }}, rule: {{ At: '{COLD}' }} }}); }} catch (e) {{}}\nfinish(JSON.stringify([[0, '{COLD}']]));",
        verbs::PIN_PUT
    );
    policy(&mut v, &program, log_place());
    let rows = |v: &mut Vault| {
        v.host()
            .gate()
            .store_snapshot()
            .raw_rows()
            .filter(|(key, _)| {
                !["gate.", "vault."]
                    .iter()
                    .any(|p| key.table.as_str().starts_with(p))
            })
            .map(|(key, row)| (key.clone(), row.clone()))
            .collect::<Vec<_>>()
    };
    let before = (pins(&mut v), rows(&mut v));
    let (refusal, failed) = rejected(&mut v, &page);
    assert!(refusal.why.contains(IMPORT_NOT_NAMED.as_str()));
    assert_eq!(failed, IMPORT_NOT_NAMED);
    assert_eq!((pins(&mut v), rows(&mut v)), before);
}

#[test]
fn previews_report_departing_bytes_without_writing_pins() {
    let mut v = vault();
    let home = in_world("home");
    let page = page([
        file("film", 200, HOT, home),
        Thing {
            bytes: 2 * MIB,
            ..file("scan", 100, WARM, home)
        },
        stand_in("notes.record", "today", 64 * KIB, 0, at(HOT), home),
    ]);
    let movement = |i: usize, from: &str, to: &str| Move {
        key: page.things[i].key.clone(),
        from: Some(from.into()),
        to: to.into(),
        pairs: at(to),
    };
    let freed = |bytes| Freed {
        spot: Spot::Memory,
        bytes,
    };
    let dry = preview(&mut v, &page, None, None);
    assert_eq!(dry.moves, [movement(0, HOT, COOL), movement(1, WARM, COOL)]);
    assert_eq!(dry.frees, [freed(8 * MIB)]);
    assert_eq!(dry.failed, None);
    let override_pin = fixed(PinOn::Thing(page.things[0].key.clone()), COLD);
    let dry = preview(&mut v, &page, None, Some(vec![override_pin]));
    assert_eq!(dry.moves[0], movement(0, HOT, COLD));
    let dry = preview(
        &mut v,
        &page,
        Some("finish(JSON.stringify([[2,'warm']]))"),
        Some(vec![]),
    );
    assert_eq!(dry.moves, [movement(2, HOT, WARM)]);
    assert_eq!(dry.frees, [freed(64 * KIB)]);
    assert!(pins(&mut v).iter().all(|shown| shown.shipped));
    expect(&mut v, &page, &[(0, COOL), (1, COOL)]);
}

#[test]
fn with_every_shipped_pin_taken_out_no_answer_changes() {
    let mut v = vault();
    let home = in_world("home");
    let quick = |kind, name, kib| stand_in(kind, name, kib * KIB, 0, at(HOT), home);
    let old = page([stand_in("grant.grant", "old", 6 * KIB, 200, at(HOT), home)]);
    expect(&mut v, &old, &[]);
    let page = Asked {
        things: vec![
            quick("grant.grant", "grant", 6),
            quick("people.person_admitted", "person", 5),
            quick("setting.value", "setting", 8),
            cache("memory.index.words.posting", "words", 2, 0),
            Thing {
                bytes: 4 * MIB,
                ..file("film", 200, HOT, home)
            },
            cache("notes.cache", "cache", 1, 10),
        ],
        spaces: spaces((10 * MIB, 17 * MIB / 2), (1024 * MIB, MIB)),
    };
    let check = |v: &mut Vault| expect(v, &page, &[(4, COOL), (5, WARM)]);
    check(&mut v);
    let dry = preview(&mut v, &page, None, None);
    let shipped = pins(&mut v);
    assert_eq!(shipped.len(), 4);
    for shown in shipped {
        assert!(shown.shipped);
        let drop: PinDropped = v.owner(verbs::PIN_DROP, &shown.pin.on, log_place());
        assert!(drop.shipped);
        assert_eq!(drop.was, shown.pin.rule);
    }
    assert!(pins(&mut v).is_empty());
    check(&mut v);
    assert_eq!(preview(&mut v, &page, None, None), dry);
    expect(&mut v, &old, &[(0, COOL)]);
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
    let probe = "const asked = JSON.parse(input);
        const seen = asked.spaces.map((s) => `${s.place} ${s.size} ${s.fill}`).join(', ');
        const sizes = 'memory 10485760 7340032, folder 1073741824 3145728';
        finish(JSON.stringify(seen === sizes ? [[0, 'warm']] : []));";
    let dry = preview(&mut v, &page(7 * MIB), Some(probe), Some(Vec::new()));
    assert_eq!(dry.moves.len(), 1, "{dry:?}");

    assert!(told(&mut v, &page(8 * MIB - 1)).is_empty());
    let near = page(8 * MIB);
    assert_eq!(
        told(&mut v, &near),
        [(near.things[0].key.clone(), at(WARM))]
    );
    v.put_setting(keys::EARLY_SHARE, Value::Int(90));
    assert!(told(&mut v, &near).is_empty());
}

#[test]
fn a_full_place_lets_go_of_caches_first_and_stops_before_the_word_index() {
    let home = in_world("home");
    let full = Asked {
        things: vec![
            stand_in("notes.record", "oldest", 3 * MIB, 30, at(HOT), home),
            cache("notes.cache", "newer", 2, 1),
            cache("notes.cache", "older", 1, 5),
            cache("memory.index.words.posting", "words", 4, 60),
        ],
        spaces: spaces((10 * MIB, 10 * MIB), (1024 * MIB, MIB)),
    };
    let mut v = vault();
    expect(&mut v, &full, &[(1, WARM), (2, WARM)]);
    v.put_setting(keys::EARLY_SHARE, Value::Int(30));
    expect(&mut v, &full, &[(0, WARM), (1, WARM), (2, WARM)]);

    let mut v = vault();
    let mut tiers = Tiers::shipped();
    tiers.list.retain(|tier| tier.name != WARM);
    assert_eq!(tiers.order(), [HOT, WARM, COOL, COLD]);
    assert_eq!(
        [HOT, WARM, COOL, COLD, "unknown"].map(|t| tiers.rank(t)),
        [0, 1, 2, 3, 1]
    );
    assert_eq!(
        pack_storage_tiers::pins::apply(&Rule::Never(COOL.into()), COOL, &tiers),
        HOT
    );
    v.put_setting(keys::TIERS, tiers.to_value());
    expect(&mut v, &full, &[(1, WARM), (2, WARM)]);
    pin(
        &mut v,
        PinOn::Kind(Name::new("notes.file")),
        Rule::AtLeast(COOL.into()),
    );
    let fresh = file("fresh", 10, WARM, home);
    let files = Asked {
        things: vec![
            fresh.clone(),
            file("old", 200, WARM, home),
            Thing {
                bytes: 3 * MIB,
                ..file("evicted", 10, HOT, home)
            },
        ],
        spaces: full.spaces,
    };
    expect(&mut v, &files, &[(1, COOL), (2, WARM)]);
    tiers.list.retain(|tier| tier.name != HOT);
    assert_eq!(tiers.order(), [WARM, COOL, COLD]);
    assert!(tiers.rank(WARM) < tiers.rank(COOL));
    v.put_setting(keys::TIERS, tiers.to_value());
    expect(&mut v, &page([fresh]), &[]);
    let empty = Tiers { list: vec![] };
    assert_eq!(empty.order(), [WARM]);
    assert_eq!(empty.rank(WARM), 0);
}

#[test]
fn where_asks_no_second_copy_of_a_file_made_from_rows() {
    let mut v = vault();
    let home = in_world("home");
    let plain = file("plain", 0, WARM, home);
    let made = Thing {
        made_from_rows: true,
        kept: Tiers::shipped().pairs(WARM, true),
        ..file("made", 0, WARM, home)
    };
    let (a, b) = (plain.key.clone(), made.key.clone());
    let page = page([plain, made]);
    let files = PinOn::Kind(Name::new("notes.file"));
    pin(&mut v, files.clone(), Rule::At(HOT.into()));
    let memory = Pair {
        packing: PLAIN,
        spot: Spot::Memory,
    };
    assert_eq!(
        told(&mut v, &page),
        [(a.clone(), at(HOT)), (b.clone(), vec![memory])]
    );
    let folder = |packing| Pair {
        packing,
        spot: Spot::Folder,
    };
    let two = vec![folder(zstd(9, MIB, false)), folder(zstd(19, MIB, true))];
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
        [(a, two.clone()), (b, two[..1].to_vec())]
    );
}

#[test]
fn last_use_is_written_in_batches_and_a_walk_does_not_count() {
    let [a, b, c] = [b'a', b'b', b'c'].map(|k| RowKey::new(Name::new("notes.record"), vec![k]));
    let mut last = LastUse::new(3);
    for by in [Use::Walk, Use::Mover, Use::Check] {
        assert_eq!(last.used(&a, by, Moment(5)), None);
    }
    assert_eq!(last.waiting(&a), None);
    for (key, by, time) in [
        (&a, Use::Act, 10),
        (&a, Use::Act, 30),
        (&b, Use::Act, 20),
        (&a, Use::Walk, 40),
        (&a, Use::Act, 25),
    ] {
        assert_eq!(last.used(key, by, Moment(time)), None);
    }
    assert_eq!(last.waiting(&a), Some(Moment(30)));
    let written = last.used(&c, Use::Act, Moment(50));
    assert_eq!(
        written,
        Some(vec![
            (a.clone(), Moment(30)),
            (b.clone(), Moment(20)),
            (c, Moment(50))
        ])
    );
    assert_eq!(last.waiting(&a), None);
    assert_eq!(last.used(&b, Use::Act, Moment(60)), None);
    assert_eq!(last.take(), vec![(b, Moment(60))]);
}

#[test]
fn a_pin_put_at_one_world_never_moves_a_thing_of_another_world_or_of_the_vault() {
    let mut v = vault();
    let a = in_world("a");
    let alice = v.let_in("alice", Some(a));
    v.give(
        Holder::person(alice.person),
        None,
        &[verbs::PIN_PUT],
        Reach::At(a),
    );
    let page = page([
        file("in_a", 1, WARM, a),
        file("in_b", 1, WARM, in_project("b", "secret")),
        file("vault", 1, WARM, log_place()),
        file("in_c", 1, WARM, in_world("c")),
    ]);
    let b = PinOn::World(world("b"));
    refused(v.call_as(
        &alice.key,
        verbs::PIN_PUT,
        &fixed(b.clone(), COLD),
        in_world("b"),
    ));
    for on in [
        b,
        PinOn::Project(project("secret")),
        PinOn::Thing(page.things[1].key.clone()),
        PinOn::Kind(Name::new("notes")),
    ] {
        let _: PinPut = v.done_by(Some(alice.key), verbs::PIN_PUT, &fixed(on, COLD), a);
    }
    expect(&mut v, &page, &[(0, COLD)]);
}

#[test]
fn a_drop_at_one_world_leaves_the_shipped_and_the_vaults_pins_in_force_elsewhere() {
    let mut v = vault();
    let a = in_world("a");
    let notes = PinOn::Kind(Name::new("notes"));
    let grants = PinOn::Kind(Name::new("grant"));
    pin(&mut v, notes.clone(), Rule::At(HOT.into()));
    let alice = v.let_in("alice", Some(a));
    v.give(
        Holder::person(alice.person),
        None,
        &[verbs::PIN_PUT, verbs::PIN_DROP],
        Reach::At(a),
    );
    let missing = |v: &mut Vault, on: &PinOn| {
        let answer = v.call_as(&alice.key, verbs::PIN_DROP, on, a);
        assert_eq!(refused(answer).word, words::NO_PIN);
    };
    missing(&mut v, &grants);
    missing(&mut v, &notes);
    let _: PinPut = v.done_by(
        Some(alice.key),
        verbs::PIN_PUT,
        &fixed(notes.clone(), COLD),
        a,
    );
    let drop: PinDropped = v.done_by(Some(alice.key), verbs::PIN_DROP, &notes, a);
    assert!(!drop.shipped);
    assert_eq!(drop.was, Rule::At(COLD.into()));
    missing(&mut v, &notes);
    let mut things = vec![];
    for (name, place) in [("b", in_world("b")), ("vault", log_place()), ("a", a)] {
        things.push(stand_in("grant.grant", name, 6 * KIB, 200, at(HOT), place));
        things.push(file(name, 200, HOT, place));
    }
    expect(&mut v, &page(things), &[]);
    let shown = pins(&mut v);
    for (on, shipped) in [(grants, true), (notes, false)] {
        assert!(shown.contains(&PinShown {
            pin: fixed(on, HOT),
            shipped
        }));
    }
}

#[test]
fn pins_and_preview_at_a_world_show_the_pins_the_core_uses_there_the_vaults_among_them() {
    let mut v = vault();
    let (a, b) = (in_world("a"), in_world("b"));
    let notes = PinOn::Kind(Name::new("notes"));
    let photos = PinOn::Kind(Name::new("photos"));
    let videos = PinOn::Kind(Name::new("videos"));
    let on_b = PinOn::World(world("b"));
    pin(&mut v, notes.clone(), Rule::At(HOT.into()));
    pin(&mut v, on_b.clone(), Rule::At(COLD.into()));
    for (place, on) in [(a, photos.clone()), (b, videos.clone())] {
        let _: PinPut = v.owner(verbs::PIN_PUT, &fixed(on, COLD), place);
    }
    let member = v.let_in("member_a", Some(a));
    let shown = |v: &mut Vault| {
        let answer: Pins = v.done_by(Some(member.key), verbs::PINS, &PinsAsked {}, a);
        assert_eq!(answer.pins.iter().filter(|s| s.shipped).count(), 4);
        answer
            .pins
            .into_iter()
            .filter(|s| !s.shipped)
            .map(|s| s.pin)
            .collect::<Vec<_>>()
    };
    let visible = shown(&mut v);
    assert_eq!(visible.len(), 2);
    assert!(visible.contains(&fixed(notes.clone(), HOT)));
    assert!(visible.contains(&fixed(photos.clone(), COLD)));
    let at_vault = pins(&mut v);
    for on in [photos, videos, on_b] {
        assert!(at_vault.iter().any(|s| s.pin.on == on));
    }
    let kind_file = |kind, name, days| Thing {
        file: true,
        ..stand_in(kind, name, 8 * MIB, days, at(WARM), a)
    };
    let page = page([
        stand_in("grant.grant", "g", 6 * KIB, 200, at(HOT), a),
        file("n", 200, HOT, a),
        kind_file("photos.file", "p", 1),
        kind_file("videos.file", "vid", 1),
        kind_file("other.file", "old", 200),
    ]);
    let check = |v: &mut Vault| {
        let asked = PreviewAsked {
            page: page.clone(),
            policy: None,
            pins: None,
        };
        let dry: Preview = v.done_by(Some(member.key), verbs::PREVIEW, &asked, a);
        assert_eq!(dry.failed, None);
        let pairs: Vec<_> = dry.moves.into_iter().map(|m| (m.key, m.pairs)).collect();
        assert_eq!(pairs, told(v, &page));
    };
    expect(&mut v, &page, &[(2, COLD), (4, COOL)]);
    check(&mut v);
    let local = fixed(notes, COLD);
    let _: PinPut = v.owner(verbs::PIN_PUT, &local, a);
    let visible = shown(&mut v);
    assert_eq!(visible.len(), 2);
    assert!(visible.contains(&local));
    expect(&mut v, &page, &[(1, COLD), (2, COLD), (4, COOL)]);
    check(&mut v);
}

#[test]
fn preview_checks_overflow_for_each_spot_separately() {
    let mut v = vault();
    let place = in_world("home");
    let folder = Tiers::shipped().pairs(WARM, true);
    let mut page = page([
        stand_in("notes.record", "a", u64::MAX - 1, 0, at(HOT), place),
        stand_in("notes.record", "b", 1, 0, at(HOT), place),
        Thing {
            made_from_rows: true,
            ..stand_in("notes.record", "c", 5, 0, folder, place)
        },
    ]);
    let pins: Vec<_> = page
        .things
        .iter()
        .zip([WARM, WARM, HOT])
        .map(|(t, tier)| fixed(PinOn::Thing(t.key.clone()), tier))
        .collect();
    let empty = "finish(JSON.stringify([]))";
    let dry = preview(&mut v, &page, Some(empty), Some(pins.clone()));
    assert_eq!(dry.frees.len(), 2);
    for (spot, bytes) in [(Spot::Memory, u64::MAX), (Spot::Folder, 5)] {
        assert!(dry.frees.contains(&Freed { spot, bytes }));
    }
    page.things[0].bytes = u64::MAX;
    let args = PreviewAsked {
        page,
        policy: Some(empty.into()),
        pins: Some(pins),
    };
    let err = refused(v.owner_answer(verbs::PREVIEW, &args, log_place()));
    assert_eq!(err.word, words::INPUT_UNREADABLE);
    assert!(err.why.contains("departing bytes at memory"));
}

#[test]
fn overrides_skip_unchanged_and_small_bodies_in_page_order() {
    let mut v = vault();
    let row = |name, size, kept| stand_in("notes.record", name, size, 0, kept, in_world("home"));
    let stray = vec![Pair {
        packing: PLAIN,
        spot: Spot::Memory,
    }];
    let page = page([
        row("a", 10000, at(HOT)),
        row("b", 10000, at(WARM)),
        row("c", 10000, at(HOT)),
        row("d", 10000, stray),
        row("e", 1, at(HOT)),
    ]);
    policy(
        &mut v,
        "finish(JSON.stringify([[0,'warm'],[1,'warm'],[4,'cold']]))",
        log_place(),
    );
    let dry = preview(&mut v, &page, None, None);
    let expected = [(0, Some(HOT)), (3, None)].map(|(i, from)| Move {
        key: page.things[i].key.clone(),
        from: from.map(str::to_owned),
        to: WARM.into(),
        pairs: at(WARM),
    });
    assert_eq!(dry.moves, expected);
    expect(&mut v, &page, &[(0, WARM), (3, WARM)]);
}
