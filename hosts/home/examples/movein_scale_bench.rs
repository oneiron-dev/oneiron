//! A large multi-project vault in this process, and the reads its item lists make, timed.
//! Build and run it only as a release build:
//!
//! ```text
//! cargo build --release --locked -p host-home --example movein_scale_bench
//! target/release/examples/movein_scale_bench [--scale 1.0] [--json out.json]
//! ```
//!
//! The fill, at `--scale 1.0`: 10 projects (one under the root, three under it, six under those), 4 writers beside the
//! Owner, 6,296 `notes.note` rows (each edited twice), 3,843 `notes.private_note` rows (1,000 the Owner's, the rest the
//! writers'), 45,867 `memory.record` rows and enough reads after them that the vault holds about 206,000 receipts.
//! Every answer is also reduced to a fingerprint of what it lists (titles, moments, kinds, verbs; never an id a key
//! made at random), so a run before a change and one after it can be compared answer by answer.

use core_gate::core_body::part_a::memory::{KindSelection, PUT_RECORD, PutRecordInput, READ_BY_KIND, SeenRow};
use core_gate::core_body::part_b::vault::{RECEIPTS, ReceiptsCountedPage, ReceiptsFilterAsk, ReceiptsOrder};
use core_gate::kinds::TABLE_RECEIPT;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::decls::grant::Holder;
use pack_notes::forms::{CreateArgs, Created, EditArgs, Edited, ListArgs, ListOrder, NoteSeen, Overrides};
use pack_notes::note_kinds::Level;
use pack_notes::verbs as notes_verbs;
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::time::Instant;

const BASE_TIME_MS: u64 = 1_790_000_000_000;

struct Options {
    scale: f64,
    json: Option<String>,
    samples: usize,
}

fn options() -> Options {
    let mut options = Options { scale: 1.0, json: None, samples: 40 };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--scale" => options.scale = args.next().and_then(|v| v.parse().ok()).expect("--scale <number>"),
            "--json" => options.json = args.next(),
            "--samples" => options.samples = args.next().and_then(|v| v.parse().ok()).expect("--samples <count>"),
            other => panic!("unknown argument {other}"),
        }
    }
    options
}

fn scaled(n: usize, scale: f64) -> usize {
    ((n as f64) * scale).round().max(1.0) as usize
}

/// Text of a note: 500 to 3,000 bytes, made from its number alone.
fn note_text(i: usize, edit: usize) -> String {
    const WORDS: &[&str] = &[
        "quorum", "levain", "mainsail", "saxifrage", "scherzo", "celadon", "headway", "inverter", "hairspring",
        "phi", "brood", "hydrophone", "mortise", "indigo", "perturbation", "oolong", "acidity", "baseline", "aquifer",
        "striation", "ledger", "harbour", "lantern", "meadow", "furnace", "cipher", "orchard", "granite",
    ];
    let target = 500 + (i * 7919) % 2_500;
    let mut text = format!("# Note {i} revision {edit}\n\n");
    let mut k = i;
    while text.len() < target {
        k = k.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        text.push_str(WORDS[(k >> 33) as usize % WORDS.len()]);
        text.push(if (k >> 20) % 11 == 0 { '\n' } else { ' ' });
    }
    text
}

/// The frame of a call: `memory.put_record` names the place in its frame, every other verb here acts at the call's place.
fn frame<A: Serialize>(verb: &Name, args: &A, place: Place) -> ActInput {
    let named = (verb.as_str() == "memory.put_record").then_some(place);
    ActInput { place: named, args: postcard::to_allocvec(args).expect("args encode"), ..ActInput::default() }
}

fn as_owner<A: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: &Name, args: &A, place: Place) -> O {
    decode(&done(vault.call(None, verb.clone(), frame(verb, args, place), place), verb).0)
}

fn as_person<A: Serialize, O: DeserializeOwned>(vault: &mut Vault, who: &LetIn, verb: &Name, args: &A, place: Place) -> O {
    decode(&done(vault.call_as(&who.key, verb.clone(), args, place), verb).0)
}

fn fingerprint(parts: impl IntoIterator<Item = String>) -> String {
    let parts: Vec<String> = parts.into_iter().collect();
    let joined = parts.join("\n");
    Id::of(Purpose::new("bench.answer"), &[joined.as_bytes()]).to_hex()[..16].to_string()
}

fn notes_fingerprint(seen: &[NoteSeen]) -> String {
    fingerprint(seen.iter().map(|n| {
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}",
            n.title,
            n.kind,
            n.written.0,
            n.edited.0,
            n.version.is_some(),
            n.pin.is_some(),
            n.approved,
            n.tags.join(",")
        )
    }))
}

fn rows_fingerprint(rows: &[SeenRow]) -> String {
    // A project's card holds signatures by keys made at random: its length is no part of the answer's fingerprint.
    fingerprint(rows.iter().map(|r| format!("{}|{}", r.row.kind.as_str(), r.row.stamp.when.0)))
}

fn receipts_fingerprint(page: &ReceiptsCountedPage) -> String {
    // Sorted: receipts of one moment are ordered by their ids, which keys made at random give.
    let mut parts: Vec<String> =
        page.receipts.iter().map(|r| format!("{}|{:?}|{:?}|{}", r.verb.as_str(), r.did, r.end, r.at.0)).collect();
    parts.sort();
    parts.push(format!("next={} upkeep={:?}", page.next.is_some(), page.upkeep));
    fingerprint(parts)
}

#[derive(Serialize)]
struct Measured {
    name: String,
    samples: usize,
    p50_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    max_ms: f64,
    rows_read_each: u64,
    listed: usize,
    answer: String,
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    let at = ((q * sorted.len() as f64).ceil() as usize).saturating_sub(1).min(sorted.len() - 1);
    sorted[at]
}

/// Runs `ask` `samples` times (after one warm run) and keeps the times, the rows read by the last run, and its
/// answer's fingerprint. A read slower than 4 s a sample stops after five samples: the baseline's slowest lists.
fn measure(name: &str, samples: usize, mut ask: impl FnMut() -> (usize, String)) -> Measured {
    let (_, _) = ask();
    // BENCH_PROFILE_READ=<part of a name>: that read runs again and again for BENCH_PROFILE_SECONDS (30) before it is
    // timed, for a sampler of the process's stacks to watch.
    if std::env::var("BENCH_PROFILE_READ").is_ok_and(|part| name.contains(part.as_str())) {
        let seconds: f64 = std::env::var("BENCH_PROFILE_SECONDS").ok().and_then(|v| v.parse().ok()).unwrap_or(30.0);
        allow_any_tracer();
        println!("profiling {name} for {seconds} s (pid {})", std::process::id());
        let started = Instant::now();
        while started.elapsed().as_secs_f64() < seconds {
            let _ = ask();
        }
    }
    let mut times = Vec::with_capacity(samples);
    let mut rows_read_each = 0;
    let mut last = (0, String::new());
    let all = Instant::now();
    for taken in 0..samples {
        if taken >= 5 && all.elapsed().as_secs_f64() > 20.0 {
            break;
        }
        let before = proofs_host::rows_read();
        let started = Instant::now();
        last = ask();
        times.push(started.elapsed().as_secs_f64() * 1_000.0);
        rows_read_each = proofs_host::rows_read() - before;
    }
    times.sort_by(f64::total_cmp);
    let measured = Measured {
        name: name.to_string(),
        samples: times.len(),
        p50_ms: quantile(&times, 0.50),
        p95_ms: quantile(&times, 0.95),
        p99_ms: quantile(&times, 0.99),
        max_ms: *times.last().unwrap(),
        rows_read_each,
        listed: last.0,
        answer: last.1,
    };
    println!(
        "| {:<58} | {:>9.3} | {:>9.3} | {:>9.3} | {:>9} | {:>5} | {} |",
        measured.name, measured.p50_ms, measured.p95_ms, measured.p99_ms, measured.rows_read_each, measured.listed, measured.answer
    );
    measured
}

#[derive(Serialize)]
struct Report {
    scale: f64,
    fill_seconds: f64,
    counts: BTreeMap<String, usize>,
    reads: Vec<Measured>,
    idle_tick: BTreeMap<String, f64>,
    reopen_seconds: f64,
    writes: Vec<Measured>,
}

fn main() {
    let options = options();
    let scale = options.scale;
    let samples = options.samples;
    let build = Build::default().with_pack(pack_notes::declaration(), pack_notes::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_notes::declaration());
    vault.never_ask_for_reversible_work();
    let world = Id::of(Purpose::new("bench.movein_scale"), &[b"world"]);
    let world_place = Place::whole_world(world);
    let fill_started = Instant::now();
    let mut clock = BASE_TIME_MS;
    let mut step = |vault: &mut Vault| {
        clock += 1_000;
        vault.machine.at(clock);
    };

    // Ten projects: one under the root, three under it, six under those.
    step(&mut vault);
    let top = vault.start_project("bench-top", world);
    let mut mids = Vec::new();
    for m in 0..3 {
        step(&mut vault);
        mids.push(vault.start_child_project(&format!("bench-mid-{m}"), top, world));
    }
    let mut leaves = Vec::new();
    for l in 0..6 {
        step(&mut vault);
        leaves.push(vault.start_child_project(&format!("bench-leaf-{l}"), mids[l % 3], world));
    }
    let places: Vec<Place> =
        std::iter::once(world_place).chain(std::iter::once(top)).chain(mids.iter().copied()).chain(leaves.iter().copied()).collect();
    println!("projects started in {:.1} s", fill_started.elapsed().as_secs_f64());

    // Four writers beside the Owner, each a member over the whole world.
    let writers: Vec<LetIn> = (0..4).map(|w| vault.let_in(&format!("bench-writer-{w}"), Some(world_place))).collect();

    // Notes: public ones spread over the places (World 40 %, the rest over the projects), each edited twice.
    let public = scaled(6_296, scale);
    let private_owner = scaled(1_000, scale);
    let private_writers = scaled(2_843, scale);
    let records = scaled(45_867, scale);
    let mut created: Vec<(Id, Place, usize)> = Vec::with_capacity(public);
    let kinds = ["observation", "research", "handoff", "reflection", "scratchpad"];
    for i in 0..public {
        step(&mut vault);
        let place = if i % 5 < 2 { world_place } else { places[1 + i % (places.len() - 1)] };
        let mut tags = vec![format!("topic-{}", i % 23)];
        if i % 31 == 0 {
            tags.push("start-map".to_string());
        }
        let about = if i % 13 == 0 { vec![Id::of(Purpose::new("bench.about"), &[&[(i % 50) as u8]])] } else { Vec::new() };
        let args = CreateArgs {
            kind: kinds[i % kinds.len()].to_string(),
            title: format!("public note {i}"),
            text: note_text(i, 0),
            tags,
            about,
            overrides: Overrides::default(),
            source: Source::Observed,
            written_from: Vec::new(),
            origin: None,
        };
        let made: Created = as_owner(&mut vault, &notes_verbs::CREATE, &args, place);
        created.push((made.note, place, i));
    }
    println!("{public} public notes in {:.1} s", fill_started.elapsed().as_secs_f64());
    for edit in 1..=2 {
        for (note, place, i) in &created {
            step(&mut vault);
            let _: Edited = as_owner(&mut vault, &notes_verbs::EDIT, &EditArgs { note: *note, text: note_text(*i, edit) }, *place);
        }
    }
    println!("{} edits in {:.1} s", 2 * public, fill_started.elapsed().as_secs_f64());
    // Notes kept up to date by agents (hand-overs, maps of starts, research logs): a long text that grows by a
    // paragraph at each of twenty edits, as the move-in vault's busiest notes do. Every 21st public note is one.
    let heavy: Vec<(Id, Place, usize)> = created.iter().copied().filter(|(_, _, i)| i % 21 == 0).collect();
    for edit in 0..20 {
        for (note, place, i) in &heavy {
            step(&mut vault);
            let mut text = note_text(*i, 2);
            for paragraph in 0..=edit {
                text.push_str(&format!("\n\n## Update {paragraph}\n"));
                text.push_str(&note_text(*i * 31 + paragraph, paragraph)[..400]);
            }
            let _: Edited = as_owner(&mut vault, &notes_verbs::EDIT, &EditArgs { note: *note, text }, *place);
        }
    }
    println!("{} heavy notes edited twenty times in {:.1} s", heavy.len(), fill_started.elapsed().as_secs_f64());
    let private = |i: usize| CreateArgs {
        kind: "diary".to_string(),
        title: format!("private note {i}"),
        text: note_text(i + 100_000, 0),
        tags: vec![format!("mood-{}", i % 7)],
        about: Vec::new(),
        overrides: Overrides { level: Some(Level::WriterOnly), ..Overrides::default() },
        source: Source::Observed,
        written_from: Vec::new(),
        origin: None,
    };
    for i in 0..private_owner {
        step(&mut vault);
        let place = places[i % places.len()];
        let _: Created = as_owner(&mut vault, &notes_verbs::CREATE, &private(i), place);
    }
    for i in 0..private_writers {
        step(&mut vault);
        let place = places[i % places.len()];
        let writer = &writers[i % writers.len()];
        let _: Created = as_person(&mut vault, writer, &notes_verbs::CREATE, &private(private_owner + i), place);
    }
    println!("{} private notes in {:.1} s", private_owner + private_writers, fill_started.elapsed().as_secs_f64());

    // Records.
    for i in 0..records {
        step(&mut vault);
        let mut fields = BTreeMap::new();
        fields.insert("speaker".into(), if i % 2 == 0 { "user" } else { "assistant" }.into());
        let input = PutRecordInput {
            kind: KIND_RECORD,
            text: format!("record {i}: {}", &note_text(i + 200_000, 0)[..300]),
            fields,
            source: Source::Observed,
            level: 0,
            written_from: Vec::new(),
            origin: format!("bench/{i}").into_bytes(),
            occurred: None,
        };
        let _: RowKey = as_owner(&mut vault, &PUT_RECORD, &input, places[i % places.len()]);
    }
    println!("{records} records in {:.1} s", fill_started.elapsed().as_secs_f64());

    // Receipts up to the size of the move-in vault. A plain read leaves none, so the rest are calls a long-running vault
    // keeps receipts of without rows of note: three in four refused at their frame (a receipt, no act), one in four a short
    // record (an act). The newest receipts are then mostly ones that changed nothing, as the move-in vault's upkeep are.
    let receipts_now = |vault: &mut Vault| vault.host().gate().store_snapshot().scan(&TABLE_RECEIPT, &[]).len();
    let want_receipts = scaled(206_193, scale);
    let mut have = receipts_now(&mut vault);
    let mut filler = 0usize;
    while have < want_receipts {
        let lot = (want_receipts - have).min(10_000);
        for _ in 0..lot {
            step(&mut vault);
            filler += 1;
            if filler % 4 == 0 {
                let input = PutRecordInput {
                    kind: KIND_RECORD,
                    text: format!("upkeep {filler}"),
                    fields: BTreeMap::new(),
                    source: Source::Observed,
                    level: 0,
                    written_from: Vec::new(),
                    origin: format!("bench/upkeep/{filler}").into_bytes(),
                    occurred: None,
                };
                let _: RowKey = as_owner(&mut vault, &PUT_RECORD, &input, world_place);
            } else {
                let refused = ActInput { place: Some(world_place), args: Vec::new(), ..ActInput::default() };
                let _ = vault.call(None, notes_verbs::LIST, refused, world_place);
            }
        }
        let now = receipts_now(&mut vault);
        if now == have {
            println!("the calls write no receipt: the vault stays at {have} receipts");
            break;
        }
        have = now;
    }
    println!("{have} receipts in {:.1} s", fill_started.elapsed().as_secs_f64());
    let fill_seconds = fill_started.elapsed().as_secs_f64();
    let mut counts = BTreeMap::new();
    {
        let snap = vault.host().gate().store_snapshot();
        counts.insert("receipts".to_string(), snap.scan(&TABLE_RECEIPT, &[]).len());
        let entities = snap.scan(&core_pack_api::rows::memory::TABLE_ENTITY, &[]);
        counts.insert("entities".to_string(), entities.len());
        counts.insert("notes.note".to_string(), entities.iter().filter(|(_, r)| r.kind.as_str() == "notes.note").count());
        counts.insert(
            "notes.private_note".to_string(),
            entities.iter().filter(|(_, r)| r.kind.as_str() == "notes.private_note").count(),
        );
        counts.insert("memory.record".to_string(), snap.scan(&core_pack_api::rows::memory::TABLE_RECORD, &[]).len());
        counts.insert("memory.document".to_string(), snap.scan(&core_pack_api::rows::words::TABLE_DOCUMENT, &[]).len());
    }
    println!("filled in {fill_seconds:.1} s: {counts:?}");

    println!("| {:<58} | {:>9} | {:>9} | {:>9} | {:>9} | {:>5} | answer |", "read", "p50 ms", "p95 ms", "p99 ms", "rows read", "items");
    println!("|{}|", "-".repeat(130));
    let mut reads = Vec::new();
    let list = |count: Option<u32>, order: ListOrder| ListArgs {
        kind: None,
        tag: None,
        about: None,
        count,
        order: Some(order),
        since: None,
        approved_only: false,
        include_above: false,
        exclude_writer_only: None,
    };
    let leaf = leaves[0];
    let notes_read = |vault: &mut Vault, name: &str, who: Option<&LetIn>, args: ListArgs, place: Place| {
        measure(name, samples, || {
            let seen: Vec<NoteSeen> = match who {
                None => as_owner(vault, &notes_verbs::LIST, &args, place),
                Some(who) => as_person(vault, who, &notes_verbs::LIST, &args, place),
            };
            (seen.len(), notes_fingerprint(&seen))
        })
    };
    reads.push(notes_read(&mut vault, "notes.list count=60 edited, Owner, World", None, list(Some(60), ListOrder::Edited), world_place));
    reads.push(notes_read(&mut vault, "notes.list count=60 written, Owner, World", None, list(Some(60), ListOrder::Written), world_place));
    reads.push(notes_read(&mut vault, "notes.list count=60 edited, Owner, project (top)", None, list(Some(60), ListOrder::Edited), top));
    reads.push(notes_read(&mut vault, "notes.list count=60 edited, writer, World", Some(&writers[0]), list(Some(60), ListOrder::Edited), world_place));
    reads.push(notes_read(&mut vault, "notes.list count=60 edited, writer, project (top)", Some(&writers[1]), list(Some(60), ListOrder::Edited), top));
    reads.push(notes_read(&mut vault, "notes.list count=None edited, Owner, World", None, list(None, ListOrder::Edited), world_place));
    reads.push(notes_read(
        &mut vault,
        "notes.list count=60 edited include_above, Owner, leaf",
        None,
        ListArgs { include_above: true, ..list(Some(60), ListOrder::Edited) },
        leaf,
    ));
    reads.push(notes_read(
        &mut vault,
        "notes.list about=X, Owner, World",
        None,
        ListArgs { about: Some(Id::of(Purpose::new("bench.about"), &[&[7u8]])), ..list(Some(60), ListOrder::Edited) },
        world_place,
    ));
    reads.push(notes_read(
        &mut vault,
        "notes.list tag=topic-3 count=60, Owner, World",
        None,
        ListArgs { tag: Some("topic-3".into()), ..list(Some(60), ListOrder::Edited) },
        world_place,
    ));
    reads.push(notes_read(
        &mut vault,
        "notes.list approved_only count=60, Owner, World",
        None,
        ListArgs { approved_only: true, ..list(Some(60), ListOrder::Edited) },
        world_place,
    ));

    let by_kind = |vault: &mut Vault, name: &str, kind: &str| {
        let ask = KindSelection { kind: Name::parse(kind).expect("a kind name"), limit: 0 };
        measure(name, samples, || {
            let rows: Vec<SeenRow> = as_owner(vault, &READ_BY_KIND, &ask, world_place);
            (rows.len(), rows_fingerprint(&rows))
        })
    };
    reads.push(by_kind(&mut vault, "memory.read_by_kind project.project limit=0", "project.project"));
    reads.push(by_kind(&mut vault, "memory.read_by_kind people.person limit=0", "people.person"));
    let record_ask = KindSelection { kind: KIND_RECORD, limit: 50 };
    reads.push(measure("memory.read_by_kind memory.record limit=50", samples, || {
        let rows: Vec<SeenRow> = as_owner(&mut vault, &READ_BY_KIND, &record_ask, world_place);
        (rows.len(), rows_fingerprint(&rows))
    }));

    let owner = vault.owner_person();
    let receipts_ask = |size: usize| ReceiptsFilterAsk {
        from: Moment(0),
        to: Moment(u64::MAX - 1),
        after: None,
        under: None,
        order: ReceiptsOrder::Newest,
        size: Some(size),
        acts_only: None,
        actor: None,
        non_applied: None,
    };
    let log = proofs_host::log_place();
    let receipts_read = |vault: &mut Vault, name: &str, ask: ReceiptsFilterAsk| {
        measure(name, samples, || {
            let page: ReceiptsCountedPage = as_owner(vault, &RECEIPTS, &ask, log);
            (page.receipts.len(), receipts_fingerprint(&page))
        })
    };
    reads.push(receipts_read(&mut vault, "vault.receipts newest size=50", receipts_ask(50)));
    reads.push(receipts_read(&mut vault, "vault.receipts newest size=500", receipts_ask(500)));
    reads.push(receipts_read(&mut vault, "vault.receipts oldest size=50", ReceiptsFilterAsk { order: ReceiptsOrder::Oldest, ..receipts_ask(50) }));
    reads.push(receipts_read(&mut vault, "vault.receipts newest size=50 acts_only", ReceiptsFilterAsk { acts_only: Some(true), ..receipts_ask(50) }));
    reads.push(receipts_read(&mut vault, "vault.receipts newest size=50 non_applied", ReceiptsFilterAsk { non_applied: Some(true), ..receipts_ask(50) }));
    reads.push(receipts_read(
        &mut vault,
        "vault.receipts newest size=50 actor=writer",
        ReceiptsFilterAsk { actor: Some(Holder::person(writers[0].person)), ..receipts_ask(50) },
    ));
    reads.push(receipts_read(
        &mut vault,
        "vault.receipts newest size=50 acts_only actor=Owner",
        ReceiptsFilterAsk { acts_only: Some(true), actor: Some(Holder::person(owner)), ..receipts_ask(50) },
    ));

    // The tick of a vault with nothing to do: what an idle `oneiron run` pays at each wake.
    let mut idle_tick = BTreeMap::new();
    {
        for _ in 0..5 {
            vault.tick_after(1_000);
        }
        if std::env::var("BENCH_PROFILE_READ").is_ok_and(|part| part == "idle tick") {
            allow_any_tracer();
            println!("profiling idle tick for 40 s (pid {})", std::process::id());
            let started = Instant::now();
            while started.elapsed().as_secs_f64() < 40.0 {
                vault.tick_after(50);
            }
        }
        // The work a fill leaves (an image of the store, the index's upkeep) is done first: the ticks are then those of
        // a vault with nothing to do, as an `oneiron run` between two clicks.
        let settle = Instant::now();
        let mut settled = 0;
        while settle.elapsed().as_secs_f64() < 20.0 {
            vault.tick_after(50);
            settled += 1;
        }
        idle_tick.insert("settle_ticks".to_string(), settled as f64);
        let ticks = 200;
        let cpu = cpu_ms();
        let started = Instant::now();
        for _ in 0..ticks {
            vault.tick_after(50);
        }
        let wall = started.elapsed().as_secs_f64() * 1_000.0;
        let used = cpu_ms() - cpu;
        idle_tick.insert("ticks".to_string(), ticks as f64);
        idle_tick.insert("wall_ms_each".to_string(), wall / ticks as f64);
        idle_tick.insert("cpu_ms_each".to_string(), used / ticks as f64);
        println!("idle tick: {:.3} ms wall, {:.3} ms CPU each over {ticks} ticks", wall / ticks as f64, used / ticks as f64);
    }

    // Writes on the full vault.
    let mut writes = Vec::new();
    let mut n = 0usize;
    writes.push(measure("notes.create on the full vault", samples, || {
        n += 1;
        step(&mut vault);
        let args = CreateArgs {
            kind: "observation".to_string(),
            title: format!("late note {n}"),
            text: note_text(900_000 + n, 0),
            tags: vec!["late".into()],
            about: Vec::new(),
            overrides: Overrides::default(),
            source: Source::Observed,
            written_from: Vec::new(),
            origin: None,
        };
        let made: Created = as_owner(&mut vault, &notes_verbs::CREATE, &args, world_place);
        created.push((made.note, world_place, 900_000 + n));
        (1, String::new())
    }));
    let mut e = 0usize;
    writes.push(measure("notes.edit on the full vault", samples, || {
        e += 1;
        step(&mut vault);
        let (note, place, i) = created[e * 37 % created.len()];
        let _: Edited = as_owner(&mut vault, &notes_verbs::EDIT, &EditArgs { note, text: note_text(i, 10 + e) }, place);
        (1, String::new())
    }));
    let mut r = 0usize;
    writes.push(measure("memory.put_record on the full vault", samples, || {
        r += 1;
        step(&mut vault);
        let input = PutRecordInput {
            kind: KIND_RECORD,
            text: format!("late record {r}"),
            fields: BTreeMap::new(),
            source: Source::Observed,
            level: 0,
            written_from: Vec::new(),
            origin: format!("bench/late/{r}").into_bytes(),
            occurred: None,
        };
        let _: RowKey = as_owner(&mut vault, &PUT_RECORD, &input, world_place);
        (1, String::new())
    }));

    let reopen_started = Instant::now();
    vault.reopen();
    let reopen_seconds = reopen_started.elapsed().as_secs_f64();
    println!("reopen of the full vault: {reopen_seconds:.2} s");
    let after_reopen = notes_read(&mut vault, "notes.list count=60 edited, Owner, World (after reopen)", None, list(Some(60), ListOrder::Edited), world_place);
    reads.push(after_reopen);

    let report = Report { scale, fill_seconds, counts, reads, idle_tick, reopen_seconds, writes };
    if let Some(path) = options.json {
        std::fs::write(&path, serde_json::to_string_pretty(&report).expect("report encodes")).expect("report written");
        println!("wrote {path}");
    }
}

/// Lets a sampler that is not this process's parent read its stacks (Yama's ptrace scope 1): `PR_SET_PTRACER_ANY`.
fn allow_any_tracer() {
    unsafe extern "C" {
        fn prctl(option: i32, arg2: u64, arg3: u64, arg4: u64, arg5: u64) -> i32;
    }
    const PR_SET_PTRACER: i32 = 0x5961_6d61;
    // SAFETY: prctl with PR_SET_PTRACER reads no memory of ours; -1 is PR_SET_PTRACER_ANY.
    unsafe {
        prctl(PR_SET_PTRACER, u64::MAX, 0, 0, 0);
    }
}

/// CPU time this process used, in milliseconds (user and system).
fn cpu_ms() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let after = stat.rsplit_once(')').map(|(_, rest)| rest).unwrap_or("");
    let fields: Vec<&str> = after.split_whitespace().collect();
    let ticks = |i: usize| fields.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    // Fields after the name: state is 0, utime is 11, stime is 12.
    (ticks(11) + ticks(12)) * 1_000.0 / 100.0
}
