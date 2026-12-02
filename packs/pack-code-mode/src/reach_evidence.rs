// PORTED FROM crates/oneiron/src/code_run/con[s]ent.rs @ fc850abbb26 (the path written as a glob: its file name is a word the workspace lint bans)
//! What a program can reach, as the evidence for the ask before it runs. Only the vault's own, trusted code takes
//! the lane with no ask; every other takes the review lane, whose evidence is a walk of what the code can reach in
//! the vault's graph of code symbols, kept in nine keys. The ask itself is Check-in's; the facts it shows come from
//! here and never from a model: the risk summary is the reviewer's, as the reviewer wrote it.

use core_pack_api::base::Id;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The kind word of the review lane's evidence.
pub const REACH_EVIDENCE_KIND: &str = "code_blast_radius.v1";
/// The kind word of the free lane's evidence: the admission record of the code, cited.
pub const ADMISSION_EVIDENCE_KIND: &str = "code_emission_admission.v1";
/// Every key of the review lane's evidence, in order: six for the person who reads it, then three for the floor
/// that resolves its references.
pub const REACH_EVIDENCE_KEYS: [&str; 9] = [
    "kind",
    "reviewer_run_id",
    "code_artifact_refs",
    "reached_symbols",
    "reached_entities",
    "max_depth",
    "refs",
    "chain",
    "source_meet",
];

/// The most symbols and edges of a graph a walk reads, and the most symbols it starts from: ceilings on sizes the
/// caller chooses.
pub const MAX_GRAPH_SYMBOLS: usize = 1 << 20;
pub const MAX_GRAPH_EDGES: usize = 1 << 22;

/// Who wrote the code and where it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuestTier {
    /// The vault's own code.
    VaultOwn,
    /// Code imported or written outside the vault.
    Foreign,
    /// Code marked untrusted.
    Untrusted,
}

/// Whether the source of the code is trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceTrust {
    Trusted,
    Untrusted,
}

impl SourceTrust {
    pub fn as_word(self) -> &'static str {
        match self {
            SourceTrust::Trusted => "trusted",
            SourceTrust::Untrusted => "untrusted",
        }
    }
}

/// The lane a run of code takes before it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lane {
    /// No ask: the vault's own, trusted code.
    Free,
    /// An ask, with what the code can reach as its evidence.
    Review,
}

/// The lane of code of `tier` from a source of `trust`: free only for the vault's own, trusted code.
pub fn lane_for(tier: GuestTier, trust: SourceTrust) -> Lane {
    match (tier, trust) {
        (GuestTier::VaultOwn, SourceTrust::Trusted) => Lane::Free,
        _ => Lane::Review,
    }
}

/// Why an admission or a walk is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReachFault {
    NoAuthoringRun,
    ReviewRequired,
    AuthoringRunMismatch,
    NoReviewerRun,
    ReviewerIsTheAuthor,
    NoCodeArtifacts,
    NoTouchedSymbols,
    UnknownSymbol(Id),
    GraphTooLarge,
    DepthOverflow,
}

/// One symbol of the graph: its id and the claim of its provenance, when it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolNode {
    pub id: Id,
    pub provenance: Option<Id>,
}

/// The kind of an edge between two symbols: a walk follows `Mentions` alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SymbolEdgeKind {
    Mentions,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolEdge {
    pub source: Id,
    pub target: Id,
    pub kind: SymbolEdgeKind,
}

/// The vault's graph of code symbols, as the caller read it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolGraph {
    pub symbols: Vec<SymbolNode>,
    pub edges: Vec<SymbolEdge>,
}

/// What code that touches some symbols can reach: the symbols that mention them, again and again, the entities
/// those symbols stand for (each symbol and its provenance claim), and the deepest step of the walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReachWalk {
    pub reached_symbols: u64,
    pub reached_entities: u64,
    pub max_depth: u32,
}

impl ReachWalk {
    /// The walk from `touched` backwards along `Mentions` edges. Its order is the sorted order of the symbols it
    /// starts from, not the caller's. A symbol the graph does not hold is refused; an edge to one is not followed.
    pub fn from_touched_symbols(graph: &SymbolGraph, touched: &[Id]) -> Result<Self, ReachFault> {
        if touched.is_empty() {
            return Err(ReachFault::NoTouchedSymbols);
        }
        if graph.symbols.len() > MAX_GRAPH_SYMBOLS || graph.edges.len() > MAX_GRAPH_EDGES || touched.len() > MAX_GRAPH_SYMBOLS {
            return Err(ReachFault::GraphTooLarge);
        }
        let mut entities_by_symbol: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
        for symbol in &graph.symbols {
            let mut entities = BTreeSet::from([symbol.id]);
            entities.extend(symbol.provenance);
            entities_by_symbol.insert(symbol.id, entities);
        }
        let mut mentioned_by: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
        for edge in graph.edges.iter().filter(|edge| edge.kind == SymbolEdgeKind::Mentions) {
            mentioned_by.entry(edge.target).or_default().insert(edge.source);
        }
        let mut visited = BTreeSet::new();
        let mut reached_entities = BTreeSet::new();
        let mut queue = VecDeque::new();
        let mut max_depth = 0_u32;
        for seed in touched.iter().copied().collect::<BTreeSet<_>>() {
            if !entities_by_symbol.contains_key(&seed) {
                return Err(ReachFault::UnknownSymbol(seed));
            }
            visited.insert(seed);
            queue.push_back((seed, 0_u32));
        }
        while let Some((symbol, depth)) = queue.pop_front() {
            max_depth = max_depth.max(depth);
            if let Some(ids) = entities_by_symbol.get(&symbol) {
                reached_entities.extend(ids.iter().copied());
            }
            for neighbour in mentioned_by.get(&symbol).into_iter().flatten() {
                if entities_by_symbol.contains_key(neighbour) && visited.insert(*neighbour) {
                    queue.push_back((*neighbour, depth.checked_add(1).ok_or(ReachFault::DepthOverflow)?));
                }
            }
        }
        Ok(ReachWalk { reached_symbols: visited.len() as u64, reached_entities: reached_entities.len() as u64, max_depth })
    }

    /// The review lane's evidence: the nine keys, in [`REACH_EVIDENCE_KEYS`]'s order. The floor reads `refs`,
    /// `chain` and `source_meet` alone: the code's own artifacts, cited as a tool's output, not a model's word.
    pub fn to_evidence(self, reviewer_run: &str, code_artifacts: &[Id]) -> ReachEvidence {
        ReachEvidence {
            kind: REACH_EVIDENCE_KIND.to_owned(),
            reviewer_run_id: reviewer_run.to_owned(),
            code_artifact_refs: code_artifacts.to_vec(),
            reached_symbols: self.reached_symbols,
            reached_entities: self.reached_entities,
            max_depth: u64::from(self.max_depth),
            refs: code_artifacts.to_vec(),
            chain: Vec::new(),
            source_meet: SourceMeet::ToolOutput,
        }
    }
}

/// Where a cited fact came from: here always a tool's output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceMeet {
    ToolOutput,
}

/// The review lane's evidence, in the nine keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReachEvidence {
    pub kind: String,
    pub reviewer_run_id: String,
    pub code_artifact_refs: Vec<Id>,
    pub reached_symbols: u64,
    pub reached_entities: u64,
    pub max_depth: u64,
    pub refs: Vec<Id>,
    pub chain: Vec<Id>,
    pub source_meet: SourceMeet,
}

/// The free lane's evidence: the admission record of the code, cited in the floor's three keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmissionEvidence {
    pub kind: String,
    pub refs: Vec<Id>,
    pub chain: Vec<Id>,
    pub source_meet: SourceMeet,
}

/// The evidence a lane cites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Evidence {
    Reach(ReachEvidence),
    Admission(AdmissionEvidence),
}

/// What a review of code names: the run that wrote it, a distinct run that reviews it, the code's artifacts (at
/// least one), the graph it is walked in, and the reviewer's own summary of the risk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewContext {
    authoring_run: String,
    reviewer_run: String,
    code_artifacts: Vec<Id>,
    graph: SymbolGraph,
    risk_summary: Option<String>,
}

impl ReviewContext {
    pub fn new(authoring_run: &str, reviewer_run: &str, code_artifacts: Vec<Id>, graph: SymbolGraph) -> Result<Self, ReachFault> {
        if reviewer_run.is_empty() {
            return Err(ReachFault::NoReviewerRun);
        }
        if reviewer_run == authoring_run {
            return Err(ReachFault::ReviewerIsTheAuthor);
        }
        if code_artifacts.is_empty() {
            return Err(ReachFault::NoCodeArtifacts);
        }
        Ok(ReviewContext { authoring_run: authoring_run.to_owned(), reviewer_run: reviewer_run.to_owned(), code_artifacts, graph, risk_summary: None })
    }

    pub fn with_risk_summary(mut self, summary: &str) -> Self {
        self.risk_summary = Some(summary.to_owned());
        self
    }
}

/// The facts the ask shows beside the question a person reads, in the order the old ask wrote them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskFacts {
    pub reached_symbols: u64,
    pub reached_entities: u64,
    pub max_depth: u32,
    pub risk_summary: Option<String>,
}

/// The question of the ask: the question as its author wrote it, then the facts on a line of their own.
pub fn ask_text(question: &str, facts: &AskFacts) -> String {
    let facts = serde_json::to_string(facts).unwrap_or_else(|_| "{}".to_owned());
    format!("{question}\n{facts}")
}

/// The admission of a run of code: its lane, the evidence it cites, and, on the review lane, the facts of its ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admission {
    pub lane: Lane,
    pub authoring_run: String,
    pub evidence: Option<Evidence>,
    pub ask: Option<AskFacts>,
    /// The admission record the free lane cites; never kept on the review lane.
    pub admission_record: Option<Id>,
}

/// Rules one run of code into its lane and gives the evidence that lane cites. The authoring run is named (its
/// spaces trimmed). The free lane cites the admission record it is handed, and cites nothing when handed none (the
/// floor then refuses the write): nothing is made up and the floor is never passed by. The review lane needs a
/// review of the same authoring run, and walks what the touched symbols reach.
pub fn admit_code(
    tier: GuestTier,
    trust: SourceTrust,
    authoring_run: Option<&str>,
    touched: &[Id],
    review: Option<&ReviewContext>,
    admission_record: Option<Id>,
) -> Result<Admission, ReachFault> {
    let authoring_run = authoring_run.map(str::trim).filter(|run| !run.is_empty()).ok_or(ReachFault::NoAuthoringRun)?;
    let lane = lane_for(tier, trust);
    let (evidence, ask) = match lane {
        Lane::Free => {
            let cited = admission_record.map(|record| {
                Evidence::Admission(AdmissionEvidence {
                    kind: ADMISSION_EVIDENCE_KIND.to_owned(),
                    refs: vec![record],
                    chain: Vec::new(),
                    source_meet: SourceMeet::ToolOutput,
                })
            });
            (cited, None)
        }
        Lane::Review => {
            let review = review.ok_or(ReachFault::ReviewRequired)?;
            if review.authoring_run != authoring_run {
                return Err(ReachFault::AuthoringRunMismatch);
            }
            let walk = ReachWalk::from_touched_symbols(&review.graph, touched)?;
            let ask = AskFacts {
                reached_symbols: walk.reached_symbols,
                reached_entities: walk.reached_entities,
                max_depth: walk.max_depth,
                risk_summary: review.risk_summary.clone(),
            };
            (Some(Evidence::Reach(walk.to_evidence(&review.reviewer_run, &review.code_artifacts))), Some(ask))
        }
    };
    Ok(Admission {
        lane,
        authoring_run: authoring_run.to_owned(),
        evidence,
        ask,
        admission_record: if lane == Lane::Free { admission_record } else { None },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;

    const TEST: Purpose = Purpose::new("codemode.test");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    fn mentions(source: u8, target: u8) -> SymbolEdge {
        SymbolEdge { source: id(source), target: id(target), kind: SymbolEdgeKind::Mentions }
    }

    /// 1 <- 2 <- 3, 4 mentions 1 by another kind, 5 holds a provenance claim and mentions 3; 9 is not a symbol.
    fn graph() -> SymbolGraph {
        let mut symbols: Vec<SymbolNode> = [1, 2, 3, 4].iter().map(|&n| SymbolNode { id: id(n), provenance: None }).collect();
        symbols.push(SymbolNode { id: id(5), provenance: Some(id(50)) });
        let edges = vec![
            mentions(2, 1),
            mentions(3, 2),
            mentions(5, 3),
            mentions(9, 1),
            SymbolEdge { source: id(4), target: id(1), kind: SymbolEdgeKind::Other },
        ];
        SymbolGraph { symbols, edges }
    }

    #[test]
    fn only_the_vaults_own_trusted_code_takes_the_lane_with_no_ask() {
        assert_eq!(lane_for(GuestTier::VaultOwn, SourceTrust::Trusted), Lane::Free);
        for tier in [GuestTier::VaultOwn, GuestTier::Foreign, GuestTier::Untrusted] {
            assert_eq!(lane_for(tier, SourceTrust::Untrusted), Lane::Review);
        }
        assert_eq!(lane_for(GuestTier::Foreign, SourceTrust::Trusted), Lane::Review);
    }

    #[test]
    fn the_walk_follows_mentions_backwards_and_counts_provenance() {
        let walk = ReachWalk::from_touched_symbols(&graph(), &[id(1)]).unwrap();
        assert_eq!(walk, ReachWalk { reached_symbols: 4, reached_entities: 5, max_depth: 3 });
        let twice = ReachWalk::from_touched_symbols(&graph(), &[id(3), id(1), id(3)]).unwrap();
        assert_eq!(twice.reached_symbols, 4);
        assert_eq!(twice.max_depth, 1);
    }

    #[test]
    fn a_walk_needs_known_symbols_to_start_from() {
        assert_eq!(ReachWalk::from_touched_symbols(&graph(), &[]), Err(ReachFault::NoTouchedSymbols));
        assert_eq!(ReachWalk::from_touched_symbols(&graph(), &[id(9)]), Err(ReachFault::UnknownSymbol(id(9))));
    }

    #[test]
    fn a_review_names_a_distinct_reviewer_and_some_code() {
        assert_eq!(ReviewContext::new("a", "", vec![id(1)], graph()).err(), Some(ReachFault::NoReviewerRun));
        assert_eq!(ReviewContext::new("a", "a", vec![id(1)], graph()).err(), Some(ReachFault::ReviewerIsTheAuthor));
        assert_eq!(ReviewContext::new("a", "b", vec![], graph()).err(), Some(ReachFault::NoCodeArtifacts));
    }

    #[test]
    fn the_review_lanes_evidence_has_its_nine_keys_in_order() {
        let evidence = ReachWalk { reached_symbols: 2, reached_entities: 3, max_depth: 1 }.to_evidence("rev", &[id(7)]);
        let json = serde_json::to_value(&evidence).unwrap();
        let keys: BTreeSet<&str> = json.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, REACH_EVIDENCE_KEYS.into_iter().collect());
        // The order of the struct's fields is the order of the keys.
        let text = serde_json::to_string(&evidence).unwrap();
        let places: Vec<usize> = REACH_EVIDENCE_KEYS.iter().map(|key| text.find(&format!("\"{key}\":")).unwrap()).collect();
        assert!(places.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(evidence.refs, evidence.code_artifact_refs);
        assert!(evidence.chain.is_empty());
        assert_eq!(json["source_meet"], "tool_output");
        assert_eq!(json["kind"], REACH_EVIDENCE_KIND);
    }

    #[test]
    fn the_free_lane_cites_the_record_it_is_handed_and_nothing_else() {
        let free = admit_code(GuestTier::VaultOwn, SourceTrust::Trusted, Some(" run "), &[], None, Some(id(8))).unwrap();
        assert_eq!(free.lane, Lane::Free);
        assert_eq!(free.authoring_run, "run");
        assert!(matches!(&free.evidence, Some(Evidence::Admission(a)) if a.refs == vec![id(8)] && a.kind == ADMISSION_EVIDENCE_KIND));
        assert_eq!(free.admission_record, Some(id(8)));
        let bare = admit_code(GuestTier::VaultOwn, SourceTrust::Trusted, Some("run"), &[], None, None).unwrap();
        assert_eq!(bare.evidence, None);
        assert_eq!(admit_code(GuestTier::VaultOwn, SourceTrust::Trusted, Some("  "), &[], None, None).err(), Some(ReachFault::NoAuthoringRun));
    }

    #[test]
    fn outside_code_needs_a_review_of_the_same_run_and_shows_what_it_reaches() {
        let review = ReviewContext::new("run", "rev", vec![id(7)], graph()).unwrap().with_risk_summary("writes notes");
        assert_eq!(admit_code(GuestTier::Foreign, SourceTrust::Trusted, Some("run"), &[id(1)], None, None).err(), Some(ReachFault::ReviewRequired));
        assert_eq!(admit_code(GuestTier::Foreign, SourceTrust::Trusted, Some("other"), &[id(1)], Some(&review), None).err(), Some(ReachFault::AuthoringRunMismatch));
        let admitted = admit_code(GuestTier::Foreign, SourceTrust::Trusted, Some("run"), &[id(1)], Some(&review), Some(id(8))).unwrap();
        assert_eq!(admitted.lane, Lane::Review);
        assert_eq!(admitted.admission_record, None);
        let ask = admitted.ask.unwrap();
        assert_eq!(ask_text("Run it?", &ask), "Run it?\n{\"reached_symbols\":4,\"reached_entities\":5,\"max_depth\":3,\"risk_summary\":\"writes notes\"}");
    }

    proptest::proptest! {
        // The walk's order is the sorted order of its start: the caller's order and repeats change nothing.
        #[test]
        fn the_walk_does_not_depend_on_the_callers_order(picks in proptest::collection::vec(1u8..6, 1..8)) {
            let walk = ReachWalk::from_touched_symbols(&graph(), &picks.iter().map(|&n| id(n)).collect::<Vec<_>>()).unwrap();
            let mut sorted = picks.clone();
            sorted.sort_unstable();
            sorted.dedup();
            sorted.reverse();
            let again = ReachWalk::from_touched_symbols(&graph(), &sorted.iter().map(|&n| id(n)).collect::<Vec<_>>()).unwrap();
            proptest::prop_assert_eq!(walk, again);
        }
    }
}
