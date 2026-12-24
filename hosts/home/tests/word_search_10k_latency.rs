//! Design 10:41 Row 2 proof:
//! - (a) At 10,000 long (~2,100-char) `memory.put_record` turns in `--release`, `memory.search`
//!   (limit 10, one table) and `recall.ask` (effort `call`) each answer at p95 under 100 ms and
//!   never marked `Partial`. Only a release build judges these times: a debug build runs the same
//!   fill, searches and asks and checks every answer, but judges neither p95 nor recall's deadline,
//!   and reports a `Partial` from that deadline instead of failing on it.
//! - (c) No shared count row is written (`TABLE_COUNT` stays empty, gate-j7c-1).
//! - End-to-end Fault A (`prefers.tea` found by `"tea"`) and Fault B (a note created via
//!   `notes.create` is served with its body text, not its title alone, with passage + expand for
//!   long notes).

use core_gate::core_body::part_a::memory::{
    PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput, SEARCH, STATE_CLAIM, SearchHit,
    SearchQuery, StateClaimInput,
};
use core_gate::types::CallAnswer;
use core_memory::contact::KIND_CONTACT;
use core_memory::index::TABLE_COUNT;
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{
    EntityId, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD,
};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{RowKey, View};
use pack_notes::forms::{CreateArgs, Created, FindArgs, NoteFound, Overrides};
use pack_notes::verbs as notes_verbs;
use pack_recall_ranking::forms::{AskArgs, Mark, Reply, ServedText, Step, StepArgs};
use pack_recall_ranking::verbs as recall_verbs;
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::time::Instant;

const TURNS: usize = 10_000;
const BASE_TIME_MS: u64 = 1_790_000_000_000;

const TOPICS: &[(&str, &str)] = &[
    (
        "consensus",
        "In the distributed consensus protocol review we compared raft log compaction, quorum \
         leases, leader election jitter, and snapshot streaming across regional replicas to keep \
         write amplification predictable under bursty traffic.",
    ),
    (
        "sourdough",
        "The bakery sourdough fermentation schedule balances levain hydration, cold retard \
         duration, stone deck steam injection, and heritage rye flour ratios so the open crumb \
         and blistered crust come out consistent every morning.",
    ),
    (
        "sailing",
        "During the coastal sailing passage we logged tidal currents around the headland, reefed \
         the mainsail before the afternoon squall, checked compass bearings against the channel \
         buoys, and anchored safely behind the granite breakwater.",
    ),
    (
        "botany",
        "Field botany notes from the alpine meadow catalogued saxifrage rosettes, early gentian \
         blooms, lichen colonization on weathered slate, and snowmelt drainage corridors that \
         shape root depth across the upper timberline.",
    ),
    (
        "quartet",
        "At string quartet rehearsal we reworked cello phrasing in the scherzo, balanced viola \
         harmonics against the second violin counterpoint, adjusted bow speed through the \
         diminuendo, and aligned tempo rubato entering the coda.",
    ),
    (
        "ceramics",
        "Our ceramic studio glaze test fired stoneware bowls in reduction to cone ten, tracking \
         iron celadon pooling, wood ash drip lines, kiln damper oxygen curves, and clay body \
         shrinkage rates across three shelf zones.",
    ),
    (
        "transit",
        "The urban transit timetable audit examined tram headway bunching, signal priority loops \
         at river crossings, depot turnaround buffers, and platform boarding bottlenecks during \
         rainy weekday commuter peaks.",
    ),
    (
        "microgrid",
        "Solar microgrid telemetry recorded inverter curtailment thresholds, lithium iron \
         phosphate battery cycling efficiency, afternoon cloud transient ramps, and transformer \
         load balancing across the community feeder lines.",
    ),
    (
        "horology",
        "Antique horology bench notes documented balance staff pivots, blued steel hairspring \
         concentricity, ruby pallet stone lubrication, mainspring torque curves, and positional \
         timing drift across dial-up and crown-down orientations.",
    ),
    (
        "compilers",
        "The compiler optimization pass simplified SSA phi nodes, eliminated redundant bounds \
         checks inside tight vector loops, coalesced register spill slots, and verified \
         deterministic code generation across target backends.",
    ),
    (
        "apiary",
        "Spring apiary inspections verified brood comb symmetry, pollen store diversity from \
         clover and linden blossoms, screened bottom board ventilation, swarm cell placement, \
         and steady nectar flow entering the upper honey supers.",
    ),
    (
        "acoustics",
        "Marine acoustics hydrophone arrays measured low-frequency shipping lane noise, snapping \
         shrimp reef choruses, thermocline refraction layers, and seasonal humpback vocalization \
         bands along the continental shelf canyon.",
    ),
    (
        "carpentry",
        "Timber framing workshop drawings specified white oak mortise and tenon joinery, \
         drawbored locust pegs, knee brace geometry, sill beam flashing details, and seasonal \
         moisture movement allowances for the barn ridge.",
    ),
    (
        "dyeing",
        "Natural textile dyeing experiments compared indigo vat reduction alkalinity, madder \
         root alum mordant temperatures, weld yellow overdye baths, and linen scouring steps \
         needed for washfast archival color depth.",
    ),
    (
        "orbits",
        "Orbital mechanics trajectory planning modeled lunar transfer burns, solar radiation \
         pressure perturbations, star tracker occultation windows, reaction wheel desaturation \
         pulses, and ground station downlink elevation masks.",
    ),
    (
        "roasting",
        "Traditional oolong charcoal roasting logs tracked bamboo basket turnover intervals, \
         leaf stem moisture evaporation, floral aroma development, resting weeks in sealed \
         clay jars, and final gongfu infusion clarity.",
    ),
    (
        "archives",
        "Archive preservation assessments checked rag paper acidity, relative humidity swings \
         in basement vaults, microclimate silica gel trays, linen binding hinge repairs, and \
         multispectral imaging calibration targets.",
    ),
    (
        "typography",
        "Editorial typography grids tuned baseline rhythm, optical margin alignment, serif \
         counter ink traps for uncoated stock, footnote column proportions, and tabular numeral \
         spacing across dense financial appendix tables.",
    ),
    (
        "hydrology",
        "Watershed hydrology sensors logged aquifer recharge after autumn storms, weir discharge \
         coefficients, riparian sediment transport, culvert backwater profiles, and nitrate \
         runoff dilution along the lower valley.",
    ),
    (
        "metallurgy",
        "Metallurgical failure analysis inspected fatigue striation spacing on turbine shafts, \
         martensitic grain boundary carbides, salt spray pitting depth, ultrasonic weld scans, \
         and shot peening compressive stress layers.",
    ),
];

const FRAMING: &[&str] = &[
    "During the afternoon working session we reviewed our previous engineering notes and checked \
     what changed since last week's conversation across the project team.",
    "I wanted to capture the exact reasoning behind each trade-off we discussed so that future \
     follow-up questions can trace how the decision evolved step by step.",
    "After comparing the field measurements with our baseline spreadsheet we noted several edge \
     cases that still need careful verification before the upcoming milestone.",
    "Please keep this context alongside the earlier summaries because the same design constraints \
     reappear whenever we revisit reliability, latency, and long-term maintenance.",
];

fn place_of(label: &str) -> Place {
    Place::whole_world(Id::of(
        Purpose::new("test.word_search_10k_latency"),
        &[label.as_bytes()],
    ))
}

fn open_vault() -> Vault {
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(
            pack_recall_ranking::declaration(),
            pack_recall_ranking::body(),
        );
    let mut vault = Vault::open(build);
    vault.install(&pack_notes::declaration());
    vault.install(&pack_recall_ranking::declaration());
    vault
}

fn owner_call<A: Serialize, O: DeserializeOwned>(
    vault: &mut Vault,
    verb: Name,
    args: &A,
    place: Place,
) -> O {
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).expect("args encode"),
        ..ActInput::default()
    };
    decode(&done(vault.call(None, verb.clone(), frame, place), &verb).0)
}

fn build_turn(index: usize) -> String {
    let mut text = String::with_capacity(2_200);
    let t0 = TOPICS[index % TOPICS.len()];
    let t1 = TOPICS[(index * 7 + 3) % TOPICS.len()];
    let t2 = TOPICS[(index * 13 + 5) % TOPICS.len()];
    let f0 = FRAMING[index % FRAMING.len()];
    let f1 = FRAMING[(index + 1) % FRAMING.len()];
    let f2 = FRAMING[(index + 2) % FRAMING.len()];
    let f3 = FRAMING[(index + 3) % FRAMING.len()];
    let cohort = index % 500;
    let project_tag = format!("project-{:03}", index % 40);
    let rare_tag = format!("anchor-{:03}", cohort);

    text.push_str(&format!(
        "Turn {index} in {project_tag} ({rare_tag}) covering {}, {}, and {}. ",
        t0.0, t1.0, t2.0
    ));
    text.push_str(f0);
    text.push(' ');
    text.push_str(t0.1);
    text.push(' ');
    text.push_str(f1);
    text.push(' ');
    text.push_str(t1.1);
    text.push(' ');
    text.push_str(f2);
    text.push(' ');
    text.push_str(t2.1);
    text.push(' ');
    text.push_str(f3);
    text.push(' ');
    text.push_str(t0.1);
    text.push(' ');
    text.push_str(&format!(
        "Follow-up action items for {project_tag} remain tied to {rare_tag} with checkpoint \
         cadence {} and review owner group {}. ",
        index % 12 + 1,
        index % 8 + 1
    ));
    text.push_str(t1.1);
    text.push(' ');
    text.push_str(f0);
    text
}

fn build_questions() -> Vec<String> {
    let mut qs = Vec::with_capacity(40);
    for i in 0..20 {
        let (name, _) = TOPICS[i];
        qs.push(format!(
            "How did our earlier {name} review and field measurements influence the design \
             trade-offs we made in project-{:03} around anchor-{:03}?",
            i,
            i * 11
        ));
    }
    let extra = [
        "What did we discuss about raft log compaction and quorum leases for regional replicas?",
        "Can you summarize the sourdough levain hydration and stone deck steam injection notes?",
        "When did we reef the mainsail around the granite breakwater during the coastal passage?",
        "Which alpine meadow saxifrage rosettes and gentian blooms were recorded near timberline?",
        "How did we adjust cello phrasing and viola harmonics during string quartet rehearsal?",
        "What iron celadon pooling and kiln damper oxygen curves appeared in cone ten firing?",
        "Where did tram headway bunching and signal priority loops cause boarding bottlenecks?",
        "How did inverter curtailment thresholds affect battery cycling on the community feeder?",
        "What balance staff pivots and hairspring timing drift showed up on the horology bench?",
        "Which SSA phi nodes and redundant bounds checks were removed in the compiler pass?",
        "How did brood comb symmetry and clover nectar flow look during spring apiary checks?",
        "What low-frequency shipping lane noise did marine acoustics hydrophone arrays measure?",
        "Which white oak mortise and tenon joinery details were drawn for the timber frame?",
        "How did indigo vat alkalinity compare against madder root alum mordant temperatures?",
        "What lunar transfer burns and star tracker occultation windows guided orbital planning?",
        "How long did oolong charcoal roasting rest in sealed clay jars before gongfu infusion?",
        "Which rag paper acidity and relative humidity swings were logged in basement vaults?",
        "How did editorial typography grids tune optical margin alignment and ink traps?",
        "What aquifer recharge and weir discharge coefficients followed the autumn storms?",
        "Where did fatigue striation spacing and grain boundary carbides appear on turbine shafts?",
    ];
    qs.extend(extra.into_iter().map(str::to_string));
    qs
}

fn p50_p95_max(samples: &[f64]) -> (f64, f64, f64) {
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p50 = sorted[sorted.len() / 2];
    let p95_idx = ((0.95 * sorted.len() as f64).ceil() as usize).saturating_sub(1);
    let p95 = sorted[p95_idx.min(sorted.len() - 1)];
    let max = *sorted.last().expect("non-empty");
    (p50, p95, max)
}

#[test]
fn ten_thousand_long_turns_search_and_recall_answer_under_100_ms_with_no_shared_count_row() {
    let mut vault = open_vault();
    let home = place_of("home-10k");

    let mut total_chars = 0usize;
    let fill_started = Instant::now();
    for i in 0..TURNS {
        vault.machine.at(BASE_TIME_MS + (i as u64) * 60_000);
        let text = build_turn(i);
        total_chars += text.len();
        let mut fields = BTreeMap::new();
        fields.insert(
            "speaker".into(),
            if i % 2 == 0 { "user" } else { "assistant" }.into(),
        );
        fields.insert("turn".into(), i.to_string());
        let input = PutRecordInput {
            kind: KIND_RECORD,
            text,
            fields,
            source: Source::Observed,
            level: 0,
            written_from: Vec::new(),
            origin: format!("turn/{i}").into_bytes(),
            occurred: None,
        };
        let _: RowKey = owner_call(&mut vault, PUT_RECORD, &input, home);
    }
    let avg_chars = total_chars / TURNS;
    assert!(
        (2_000..=2_300).contains(&avg_chars),
        "expected ~2,100-char turns, got average {avg_chars} chars"
    );
    println!(
        "filled {TURNS} turns (avg {avg_chars} chars) in {:.2} s",
        fill_started.elapsed().as_secs_f64()
    );

    // Bar (c): no shared count row is written (gate-j7c-1), and all 10,000 turns stand.
    {
        let snap = vault.host().gate().store_snapshot();
        assert_eq!(snap.scan(&TABLE_RECORD, &[]).len(), TURNS);
        assert!(
            snap.scan(&TABLE_COUNT, &[]).is_empty(),
            "no shared count row may be written (gate-j7c-1)"
        );
    }

    let questions = build_questions();
    // The 100 ms bars and recall's deadline are release bars (head comment): a debug build runs
    // every search and ask and checks every answer, but its times say nothing of them.
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };

    // Bar (a), part 1: memory.search (limit 10, one table) p95 < 100 ms.
    let mut search_ms = Vec::with_capacity(questions.len());
    for q in &questions {
        let query = SearchQuery {
            words: Some(q.clone()),
            vector: None,
            tables: vec![TABLE_RECORD],
            limit: 10,
            inside: Vec::new(),
        };
        let t = Instant::now();
        let hits: Vec<SearchHit> = vault.owner(SEARCH, &query, home);
        search_ms.push(t.elapsed().as_secs_f64() * 1_000.0);
        assert!(
            !hits.is_empty() && hits.len() <= 10,
            "memory.search must return 1..=10 hits for `{q}`"
        );
    }
    let (s50, s95, smax) = p50_p95_max(&search_ms);
    println!(
        "memory.search (10k turns, limit 10, one table, {build}): p50={s50:.2} ms, p95={s95:.2} ms, max={smax:.2} ms over {} queries",
        search_ms.len()
    );
    assert!(
        cfg!(debug_assertions) || s95 < 100.0,
        "memory.search p95 {s95:.2} ms missed 100 ms bar"
    );

    // Bar (a), part 2: recall.ask (effort `call`) p95 < 100 ms, none marked Partial.
    let mut recall_ms = Vec::with_capacity(questions.len());
    let mut marks = Vec::with_capacity(questions.len());
    for q in &questions {
        let ask = AskArgs {
            question: q.clone(),
            effort: Some("call".into()),
            ..AskArgs::default()
        };
        let t = Instant::now();
        let reply: Reply = owner_call(&mut vault, recall_verbs::ASK, &ask, home);
        recall_ms.push(t.elapsed().as_secs_f64() * 1_000.0);
        marks.push(reply.mark);
        assert!(
            cfg!(debug_assertions) || reply.mark != Mark::Partial,
            "recall.ask (effort call) must not be marked Partial for `{q}`: {:?}",
            reply.why
        );
        assert!(
            !reply.rows.is_empty(),
            "recall.ask (effort call) must return rows for `{q}`"
        );
    }
    let (r50, r95, rmax) = p50_p95_max(&recall_ms);
    println!(
        "recall.ask (10k turns, effort call, {build}): p50={r50:.2} ms, p95={r95:.2} ms, max={rmax:.2} ms over {} queries",
        recall_ms.len()
    );
    let (first_ms, first_mark) = (recall_ms[0], marks[0]);
    println!(
        "recall.ask (effort call, {build}): the first ask of this test took {first_ms:.2} ms, marked {first_mark:?}"
    );
    if cfg!(debug_assertions) {
        let partial = marks.iter().filter(|m| **m == Mark::Partial).count();
        println!(
            "recall.ask (effort call, debug): {partial} of {} asks marked Partial, reported, not asserted: only a release build judges recall's deadline",
            marks.len()
        );
    }
    assert!(
        cfg!(debug_assertions) || r95 < 100.0,
        "recall.ask (effort call) p95 {r95:.2} ms missed 100 ms bar"
    );
}

#[test]
fn note_created_via_notes_create_and_dotted_predicate_claim_are_found_and_served_with_body() {
    let mut vault = open_vault();
    let home = place_of("home-faults");
    let elsewhere = place_of("elsewhere-faults");
    vault.machine.at(BASE_TIME_MS);

    // Fault B: note created via `notes.create` must be served with its body text, not title alone.
    let short_body = "We decided to switch to high mountain jasmine oolong.";
    let created: Created = vault.owner(
        notes_verbs::CREATE,
        &CreateArgs {
            kind: "observation".into(),
            title: "Morning brew".into(),
            text: short_body.into(),
            tags: Vec::new(),
            about: Vec::new(),
            overrides: Overrides::default(),
            source: Source::UserStated,
            written_from: Vec::new(),
            origin: Some(b"note/morning-brew".to_vec()),
        },
        home,
    );
    let note_key = RowKey::by_id(TABLE_ENTITY, created.note);

    let mem_hits: Vec<SearchHit> = vault.owner(
        SEARCH,
        &SearchQuery {
            words: Some("oolong".into()),
            vector: None,
            tables: vec![TABLE_ENTITY],
            limit: 10,
            inside: Vec::new(),
        },
        home,
    );
    assert!(
        mem_hits.iter().any(|h| h.key == note_key),
        "memory.search must find note by body word"
    );

    let found_notes: Vec<NoteFound> = vault.owner(
        notes_verbs::FIND,
        &FindArgs {
            words: "oolong".into(),
            kind: None,
            count: Some(10),
        },
        home,
    );
    assert_eq!(found_notes.len(), 1);
    assert!(
        found_notes[0].excerpt.contains("oolong"),
        "notes.find must serve body excerpt: {:?}",
        found_notes[0].excerpt
    );

    let recall_note: Reply = owner_call(
        &mut vault,
        recall_verbs::ASK,
        &AskArgs {
            question: "oolong".into(),
            effort: Some("call".into()),
            ..AskArgs::default()
        },
        home,
    );
    let served_note = recall_note
        .rows
        .iter()
        .find(|row| row.key == note_key)
        .expect("recall.ask must find the note");
    assert_eq!(
        served_note.text,
        format!("Morning brew\n{short_body}"),
        "recall.ask must serve the note's title and body, not title alone"
    );

    // Long note: passage contains body match, and Step::Expand opens full title + body.
    let filler = " Water stood in the lower field and nothing was sown there.".repeat(45);
    let long_body = format!("{filler} We spotted the verdigris lantern at low tide.{filler}");
    let long_created: Created = vault.owner(
        notes_verbs::CREATE,
        &CreateArgs {
            kind: "observation".into(),
            title: "Harbour survey".into(),
            text: long_body.clone(),
            tags: Vec::new(),
            about: Vec::new(),
            overrides: Overrides::default(),
            source: Source::UserStated,
            written_from: Vec::new(),
            origin: Some(b"note/harbour-survey".to_vec()),
        },
        home,
    );
    let long_key = RowKey::by_id(TABLE_ENTITY, long_created.note);
    let long_reply: Reply = owner_call(
        &mut vault,
        recall_verbs::ASK,
        &AskArgs {
            question: "verdigris lantern".into(),
            effort: Some("call".into()),
            ..AskArgs::default()
        },
        home,
    );
    let pos = long_reply
        .rows
        .iter()
        .position(|row| row.key == long_key)
        .expect("long note must be served");
    assert!(
        long_reply.rows[pos].text.contains("verdigris lantern"),
        "long note passage must contain body match: {}",
        long_reply.rows[pos].text
    );
    let ServedText::Passage { whole } = &long_reply
        .served_as
        .as_ref()
        .expect("long note is served as passage")
        .texts[pos]
    else {
        panic!("expected Passage for long note");
    };
    let expanded: Reply = owner_call(
        &mut vault,
        recall_verbs::STEP,
        &StepArgs {
            handle: None,
            step: Step::Expand {
                reference: whole.clone(),
            },
        },
        home,
    );
    assert_eq!(expanded.rows.len(), 1);
    assert_eq!(
        expanded.rows[0].text,
        format!("Harbour survey\n{long_body}"),
        "Step::Expand must open the full note title and body"
    );

    // Scoping: a member of another world sees neither note nor its body via recall or Expand.
    let outsider = vault.let_in("outsider", Some(elsewhere));
    let out_frame = ActInput {
        place: Some(elsewhere),
        args: postcard::to_allocvec(&StepArgs {
            handle: None,
            step: Step::Expand {
                reference: whole.clone(),
            },
        })
        .expect("step encodes"),
        ..ActInput::default()
    };
    let out_reply: Reply =
        match vault.call(Some(outsider.key), recall_verbs::STEP, out_frame, elsewhere) {
            CallAnswer::Done { output, .. } => decode(&output),
            other => panic!("expected Done for outsider expand, got {other:?}"),
        };
    assert!(
        out_reply.rows.is_empty(),
        "outsider must not read note body via Expand: {out_reply:?}"
    );

    // Fault A end-to-end: a claim with predicate `prefers.tea` is found by searching `"tea"`.
    let person_key: RowKey = owner_call(
        &mut vault,
        PUT_ENTITY,
        &PutEntityInput {
            kind: KIND_CONTACT,
            origin: b"person/ann-tea".to_vec(),
            label: "Ann".into(),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            written_from: Vec::new(),
        },
        home,
    );
    let person_id = Id::from_stored(&person_key.key).expect("entity id");
    let claim_key: RowKey = owner_call(
        &mut vault,
        STATE_CLAIM,
        &StateClaimInput {
            kind: KIND_CLAIM,
            subject: EntityId(person_id),
            predicate: Name::new("prefers.tea"),
            value: "sencha".into(),
            holds: Window::ALWAYS,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: b"claim/prefers-tea".to_vec(),
        },
        home,
    );
    let claim_hits: Vec<SearchHit> = vault.owner(
        SEARCH,
        &SearchQuery {
            words: Some("tea".into()),
            vector: None,
            tables: vec![TABLE_CLAIM],
            limit: 10,
            inside: Vec::new(),
        },
        home,
    );
    assert_eq!(
        claim_hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
        vec![&claim_key],
        "memory.search for `tea` must find claim with predicate `prefers.tea`"
    );
    let recall_claim: Reply = owner_call(
        &mut vault,
        recall_verbs::ASK,
        &AskArgs {
            question: "tea".into(),
            kinds: vec![KIND_CLAIM],
            effort: Some("call".into()),
            ..AskArgs::default()
        },
        home,
    );
    assert_eq!(recall_claim.rows.len(), 1);
    assert_eq!(recall_claim.rows[0].key, claim_key);
    assert_eq!(recall_claim.rows[0].text, "prefers.tea sencha");
}
