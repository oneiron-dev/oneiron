//! Ten thousand long turns of a working conversation, some 2,100 characters each, and forty questions about them: the
//! fill and the asks that the home's bars at ten thousand turns are measured on. [`Home::put_long_turns`] puts turns in
//! a vault the program serves, as the Owner's `memory.put_record` in the home's world, a hundred to a line of the door.
//! `hosts/home/tests/word_search_10k_latency.rs`, which puts them in a vault of its own process, keeps the same words
//! in a copy of its own.
//!
//! ```text
//! let mut home = Home::with(&["recall"]);
//! home.put_long_turns(0..TURNS);
//! let asked = json!({"question": questions()[0], "kinds": [], "seeds": [], "effort": "call"});
//! let reply = home.owner("recall.ask", asked);
//! ```

use crate::program::{Home, shown};
use serde_json::{Value, json};
use std::ops::Range;

/// The turns of the fill.
pub const TURNS: usize = 10_000;

/// How many turns one line of the door carries.
const A_LINE: usize = 100;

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

/// The turn `index`: some 2,100 characters on three of the topics, in a project and with an anchor of its own.
pub fn turn(index: usize) -> String {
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

/// Twenty questions that name a topic, a project and an anchor, then twenty in the words of one topic each.
pub fn questions() -> Vec<String> {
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

impl Home {
    /// The turns `turns` of the fill, put by the Owner in the home's world with `memory.put_record`, a hundred to a
    /// line of the door, each said by the user or by the assistant in turn. Each is done, or the test fails with the
    /// door's words.
    pub fn put_long_turns(&self, turns: Range<usize>) {
        let turns: Vec<usize> = turns.collect();
        for line in turns.chunks(A_LINE) {
            let put = |n: &usize| {
                let speaker = if n % 2 == 0 { "user" } else { "assistant" };
                let fields = json!({"speaker": speaker, "turn": n.to_string()});
                let origin = format!("turn/{n}").into_bytes();
                let args = json!({
                    "kind": "memory.record", "text": turn(*n), "fields": fields,
                    "source": "Observed", "level": 0, "written_from": [], "origin": origin,
                });
                json!({"verb": "memory.put_record", "place": self.place, "args": args})
            };
            let calls: Vec<Value> = line.iter().map(put).collect();
            let answer = self.ask("calls", json!({ "calls": calls }));
            let done = |put: &Value| put["result"]["answer"] == "done";
            let answers = answer["result"]["answers"].as_array();
            let all = answers.is_some_and(|all| all.len() == line.len() && all.iter().all(done));
            assert!(all, "{}", shown(&answer));
        }
    }
}
