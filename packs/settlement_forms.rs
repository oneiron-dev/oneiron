// The two packs publish separate Rust types for the same postcard bytes.
// Including the definitions inside each forms module keeps both type paths.
/// The round's input: the candidates, every one inside the call's place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettleAsked {
    pub candidates: Vec<Candidate>,
}

/// The round's answer: the round's row (none when nothing landed) and one line per candidate, in input order. Ids,
/// counts and states; never a word of a claim or of a source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    pub round: Option<RowKey>,
    pub items: Vec<ItemSettled>,
}

/// What became of the candidate at `candidate` (its index in the input).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemSettled {
    pub candidate: u32,
    pub outcome: ItemOutcome,
}

/// What the vault now believes because of one candidate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemOutcome {
    /// It stood against no head: a new claim.
    NewClaim { claim: RowKey },
    /// Equal to the head: one evidence edge more; the head keeps its author and value.
    Supported { head: RowKey },
    /// Equal to the head from a source the head already counts: nothing more.
    CountedBefore { head: RowKey },
    /// A single-valued head replaced by a candidate from a source trusted at least as much.
    Replaced { head: RowKey, by: RowKey },
    /// The head stays believed while the replacement waits for approval.
    Proposed { head: RowKey, proposed: RowKey },
    /// It disagrees with a head or with another candidate and no rule decides: a marker, every member kept.
    ConflictOpen { marker: RowKey },
    /// Held and named; its span stays owed.
    Held { why: HeldWhy },
    /// Refused alone and named; the other candidates of the round are not touched by it.
    Refused { why: RefusedWhy },
}

/// Why a candidate was held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeldWhy {
    /// Fewer distinct sources than `consolidate.min_sources`.
    BelowMinSources,
    /// Younger than `consolidate.soak_ms`.
    Soaking,
    /// An observed preference below `consolidate.observed.min_observations` or `.min_sessions`.
    ObservedBelowBar,
    /// Its evidence is a tool's output or an import: it waits for a person at every lane (old admission's rule).
    TaintedEvidence,
}

/// Why a candidate was refused alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefusedWhy {
    /// The caller is not shown the pinned source or the text row (one answer for "not there" and "not shown").
    SourceNotShown,
    /// The pinned source or a cited row is not at the version named (`consolidate.source_moved`).
    SourceMoved,
    /// A quote is not at its span, or not exactly once in its passage (`consolidate.quote_not_found`).
    QuoteNotFound,
    /// The subject is words only: no entity stands for it yet.
    SubjectNotAnEntity,
    /// No predicate, or no value.
    Unstated,
    /// Evidence from a tool, an import or unknown ancestry would replace or widen what a person stated.
    TaintedEvidence,
    /// It depends on a candidate of the same round that was refused.
    DependsOnRefused,
    /// The candidate names a place other than the round's one place (the call's), or its text row or a cited row
    /// stands at another place than the one it names (`consolidate.not_one_place`).
    NotOnePlace,
}
