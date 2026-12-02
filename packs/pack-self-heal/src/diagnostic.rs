// PORTED FROM crates/oneiron-store/src/diagnostic_record/event.rs @ fc850abbb26
// Also: crates/oneiron/src/self_heal/detector_runner.rs, crates/oneiron-store/src/diagnostic_record/address.rs, and the
// checks of crates/oneiron/src/store/diagnostic_record/diagnostic_codec.rs and invariant_canonical.rs.
//! The diagnostic: one typed finding about the vault's own working. It holds typed values and no words of the vault
//! (the owner's ruling of 14 Oct 2026): what it is about is named by its evidence ids. Its id is made from the
//! detector and its canonical body, so the same finding is the same row. A working set out of its pinned order is
//! refused, never sorted again.

use core_pack_api::base::fingerprint::{Fingerprinter, Id, Purpose};
use serde::{Deserialize, Serialize};

/// The purpose a diagnostic's id is made under.
pub const DIAGNOSTIC_ID_PURPOSE: Purpose = Purpose::new("heal.diagnostic");
/// Longest run or checkpoint coordinate (the old `MAX_REF_LEN`).
pub const MAX_REF_LEN: usize = 256;
/// Longest detector id or observation kind (the old `MAX_TOKEN_LEN`).
pub const MAX_TOKEN_LEN: usize = 64;
/// Deepest nesting inside `expected`, `actual` or `delta` (the old `MAX_INVARIANT_DEPTH`).
pub const MAX_INVARIANT_DEPTH: usize = 8;
/// Most nodes in one `expected`, `actual` or `delta` (the old `MAX_INVARIANT_NODES`).
pub const MAX_INVARIANT_NODES: usize = 256;
/// Widest list inside `expected`, `actual` or `delta` (the old `MAX_INVARIANT_WIDTH`).
pub const MAX_INVARIANT_WIDTH: usize = 64;
/// Ceiling in code on the evidence ids of one finding (new: the old body had none; a caller chooses the count).
pub const MAX_EVIDENCE_REFS: usize = 65_536;

/// Why a value was refused: the old file's reason, word for word where it had one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused(pub &'static str);

macro_rules! closed_words {
    ($(#[$m:meta])* $name:ident { $($variant:ident = $word:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($variant),+ }
        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
            /// The wire spelling.
            pub const fn word(self) -> &'static str { match self { $($name::$variant => $word),+ } }
            /// The value a wire spelling names; anything outside the closed set is `None`.
            pub fn from_word(word: &str) -> Option<$name> { Self::ALL.iter().copied().find(|v| v.word() == word) }
        }
    };
}

closed_words!(
    /// The closed list of classes of a diagnostic. The first four name failures of a build and test loop; the
    /// rest failures of a live vault.
    DiagnosticClass {
        TestFailure = "test_failure",
        BeamEvalRegression = "beam_eval_regression",
        BuildFailure = "build_failure",
        SchemaMigrationFailure = "schema_migration_failure",
        DreamerRunDegenerate = "dreamer_run_degenerate",
        SuspiciousWake = "suspicious_wake",
        McpActionRejected = "mcp_action_rejected",
        AskRefused = "ask_refused",
        RetrievalMiss = "retrieval_miss",
        ConsolidationError = "consolidation_error",
        ChainVerifyFailure = "chain_verify_failure",
        SyncReplayDivergence = "sync_replay_divergence",
        SilentConversationDegradation = "silent_conversation_degradation",
        AgentHealth = "agent_health",
        AgentBlocked = "agent_blocked",
        DurableWriteFailure = "durable_write_failure",
    }
);

closed_words!(
    /// What an agent-health finding saw. A finding of class `agent_health` names exactly one; every other none.
    AgentHealthSignal {
        Loop = "loop",
        FailedCheckRepeat = "failed_check_repeat",
        CostSpike = "cost_spike",
        LongWait = "long_wait",
        Silent = "silent",
        DuplicateWork = "duplicate_work",
        UnsupportedDone = "unsupported_done",
        Misalignment = "misalignment",
    }
);

closed_words!(
    /// Which read-only source the observation was drawn from.
    SourceKind {
        Receipt = "receipt",
        RetrievalTelemetry = "retrieval_telemetry",
        DreamerEventDag = "dreamer_event_dag",
        SelfReport = "self_report",
    }
);

closed_words!(
    /// How loudly the finding asks to be looked at.
    Criticality { Normal = "normal", Critical = "critical" }
);

closed_words!(
    /// Who owns the failure, in the Gate's words for an actor (the old `DIAGNOSTIC_ACTOR_CLASSES`).
    ActorClass { Agent = "agent", Human = "human", System = "system" }
);

/// An invariant input: numbers, booleans, nil and lists of those; never text. A whole number that fits `u64` is
/// spelled `Count`; `Negative` holds only numbers below zero (the old integer normalisation). Its decode refuses a
/// list deeper than [`MAX_INVARIANT_DEPTH`] or wider than [`MAX_INVARIANT_WIDTH`] while it reads, so a caller's bytes
/// cannot nest the decoder deeper than that ([`check_invariant`] then checks the rest).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Invariant {
    Nil,
    Bool(bool),
    Count(u64),
    Negative(i64),
    Float(f64),
    List(Vec<Invariant>),
}

const INVARIANT_VARIANTS: &[&str] = &["Nil", "Bool", "Count", "Negative", "Float", "List"];

impl<'de> Deserialize<'de> for Invariant {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Invariant, D::Error> {
        serde::de::DeserializeSeed::deserialize(InvariantAt(0), from)
    }
}

/// The decode of one invariant at a depth.
struct InvariantAt(usize);

impl<'de> serde::de::DeserializeSeed<'de> for InvariantAt {
    type Value = Invariant;
    fn deserialize<D: serde::Deserializer<'de>>(self, from: D) -> Result<Invariant, D::Error> {
        if self.0 > MAX_INVARIANT_DEPTH {
            return Err(serde::de::Error::custom("invariant value nests too deeply"));
        }
        from.deserialize_enum("Invariant", INVARIANT_VARIANTS, self)
    }
}

/// The variant's index, read from a binary form's number or a text form's name.
struct VariantIndex(u64);

impl<'de> Deserialize<'de> for VariantIndex {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<VariantIndex, D::Error> {
        struct Read;
        impl serde::de::Visitor<'_> for Read {
            type Value = VariantIndex;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a variant of an invariant")
            }
            fn visit_u64<E: serde::de::Error>(self, index: u64) -> Result<VariantIndex, E> {
                Ok(VariantIndex(index))
            }
            fn visit_str<E: serde::de::Error>(self, name: &str) -> Result<VariantIndex, E> {
                let index = INVARIANT_VARIANTS.iter().position(|v| *v == name);
                index
                    .map(|i| VariantIndex(i as u64))
                    .ok_or_else(|| E::unknown_variant(name, INVARIANT_VARIANTS))
            }
        }
        from.deserialize_identifier(Read)
    }
}

impl<'de> serde::de::Visitor<'de> for InvariantAt {
    type Value = Invariant;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an invariant: nil, a flag, a number or a list of them")
    }
    fn visit_enum<A: serde::de::EnumAccess<'de>>(self, data: A) -> Result<Invariant, A::Error> {
        use serde::de::VariantAccess;
        let (VariantIndex(index), value) = data.variant::<VariantIndex>()?;
        match index {
            0 => value.unit_variant().map(|()| Invariant::Nil),
            1 => value.newtype_variant().map(Invariant::Bool),
            2 => value.newtype_variant().map(Invariant::Count),
            3 => value.newtype_variant().map(Invariant::Negative),
            4 => value.newtype_variant().map(Invariant::Float),
            5 => value.newtype_variant_seed(ListAt(self.0 + 1)),
            _ => Err(serde::de::Error::custom("unknown variant of an invariant")),
        }
    }
}

/// The decode of a list whose items sit at a depth.
struct ListAt(usize);

impl<'de> serde::de::DeserializeSeed<'de> for ListAt {
    type Value = Invariant;
    fn deserialize<D: serde::Deserializer<'de>>(self, from: D) -> Result<Invariant, D::Error> {
        from.deserialize_seq(self)
    }
}

impl<'de> serde::de::Visitor<'de> for ListAt {
    type Value = Invariant;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a list of invariants")
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut items: A) -> Result<Invariant, A::Error> {
        let mut out = Vec::new();
        while let Some(item) = items.next_element_seed(InvariantAt(self.0))? {
            if out.len() == MAX_INVARIANT_WIDTH {
                return Err(serde::de::Error::custom("invariant array is too wide"));
            }
            out.push(item);
        }
        Ok(Invariant::List(out))
    }
}

impl Invariant {
    /// A signed whole number in its one canonical spelling.
    pub fn int(value: i64) -> Invariant {
        u64::try_from(value).map_or(Invariant::Negative(value), Invariant::Count)
    }
}

/// Checks one invariant input against the old grammar and its three ceilings.
pub fn check_invariant(value: &Invariant) -> Result<(), Refused> {
    let mut nodes = 0usize;
    check_invariant_node(value, 0, &mut nodes)
}

fn check_invariant_node(value: &Invariant, depth: usize, nodes: &mut usize) -> Result<(), Refused> {
    *nodes += 1;
    if *nodes > MAX_INVARIANT_NODES {
        return Err(Refused("invariant value has too many nodes"));
    }
    if depth > MAX_INVARIANT_DEPTH {
        return Err(Refused("invariant value nests too deeply"));
    }
    match value {
        Invariant::Negative(n) if *n >= 0 => Err(Refused("invariant value is not canonical")),
        Invariant::Float(f) if !f.is_finite() => Err(Refused("invariant float must be finite")),
        Invariant::List(items) if items.len() > MAX_INVARIANT_WIDTH => {
            Err(Refused("invariant array is too wide"))
        }
        Invariant::List(items) => items
            .iter()
            .try_for_each(|item| check_invariant_node(item, depth + 1, nodes)),
        _ => Ok(()),
    }
}

/// Where to stand to see the failure again: the hash of the bytes the verdict was computed over, and optional
/// coordinates into the run that produced them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplayCoordinate {
    pub content_hash: [u8; 32],
    pub run_ref: Option<String>,
    pub checkpoint_ref: Option<String>,
}

/// One typed finding, as a detector drafts it. Every field but the optional coordinates is required.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticDraft {
    /// The detector's id; it must be the id of the detector that drafted it.
    pub detector: String,
    pub class: DiagnosticClass,
    /// Present exactly when the class is `agent_health`.
    pub signal: Option<AgentHealthSignal>,
    pub actor_class: ActorClass,
    pub actor: Option<Id>,
    pub source: SourceKind,
    pub criticality: Criticality,
    pub expected: Invariant,
    pub actual: Invariant,
    pub delta: Invariant,
    pub replay: ReplayCoordinate,
    /// Canonical: strictly ascending, no repeat (see [`canonical_draft`]).
    pub evidence: Vec<Id>,
    pub valid_from: u64,
    /// Strictly after `valid_from`; `None` is "still valid".
    pub valid_to: Option<u64>,
}

/// A detector id or an observation kind: 1 to 64 bytes of `a-z`, `0-9`, `_`, `.`.
pub fn check_token(token: &str, reason: &'static str) -> Result<(), Refused> {
    let fits = !token.is_empty() && token.len() <= MAX_TOKEN_LEN;
    if fits
        && token
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
    {
        Ok(())
    } else {
        Err(Refused(reason))
    }
}

/// A run or checkpoint coordinate is an id, never prose (the owner's ruling of 14 Oct 2026, fix 6): 1 to 256
/// bytes of ASCII letters, digits and `.` `_` `-` `:` `/` `@`.
pub fn check_ref(text: &str) -> Result<(), Refused> {
    if text.is_empty() || text.len() > MAX_REF_LEN {
        return Err(Refused("replay ref is empty or too long"));
    }
    if !text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':' | b'/' | b'@'))
    {
        return Err(Refused("replay ref is not an id"));
    }
    Ok(())
}

/// Checks a draft in the old encoder's order and gives its canonical form (evidence sorted, repeats dropped).
pub fn canonical_draft(mut draft: DiagnosticDraft) -> Result<DiagnosticDraft, Refused> {
    check_token(&draft.detector, "detector id is not a bounded token")?;
    if draft.valid_to.is_some_and(|end| end <= draft.valid_from) {
        return Err(Refused("valid_to must follow valid_from"));
    }
    if (draft.class == DiagnosticClass::AgentHealth) != draft.signal.is_some() {
        return Err(Refused("a signal rides exactly the agent-health class"));
    }
    for coordinate in [&draft.replay.run_ref, &draft.replay.checkpoint_ref]
        .into_iter()
        .flatten()
    {
        check_ref(coordinate)?;
    }
    for value in [&draft.expected, &draft.actual, &draft.delta] {
        check_invariant(value)?;
    }
    if draft.evidence.len() > MAX_EVIDENCE_REFS {
        return Err(Refused("evidence_refs exceed the ceiling of 65,536"));
    }
    draft.evidence.sort_unstable();
    draft.evidence.dedup();
    Ok(draft)
}

/// The id of a canonical draft: the detector and the canonical body, framed under [`DIAGNOSTIC_ID_PURPOSE`].
pub fn diagnostic_id(canonical: &DiagnosticDraft) -> Result<Id, Refused> {
    let mut id = Fingerprinter::new(DIAGNOSTIC_ID_PURPOSE);
    id.part(canonical.detector.as_bytes());
    id.record(canonical)
        .map_err(|_| Refused("diagnostic body encode failed"))?;
    Ok(id.finish())
}

/// One observation a detector reads: which source row, of what kind, when, and the hash of its bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    pub source: Id,
    pub kind: String,
    pub observed_at: u64,
    pub payload_digest: [u8; 32],
}

impl Observation {
    /// The pinned order: `(observed_at, source, payload_digest)` ascending.
    pub fn order_key(&self) -> (u64, Id, [u8; 32]) {
        (self.observed_at, self.source, self.payload_digest)
    }
}

/// The caller's side of the pinned order: sort by [`Observation::order_key`] and drop repeats (the old `run`).
pub fn pin_order(mut observations: Vec<Observation>) -> Vec<Observation> {
    observations.sort_by_key(Observation::order_key);
    observations.dedup();
    observations
}

/// The detector's side: every kind is a token and the order is pinned. CHECKED, never imposed.
pub fn check_working_set(observations: &[Observation]) -> Result<(), Refused> {
    for observation in observations {
        check_token(&observation.kind, "observation kind is not a token")?;
    }
    if observations
        .windows(2)
        .all(|pair| pair[0].order_key() < pair[1].order_key())
    {
        Ok(())
    } else {
        Err(Refused("working set order is not pinned"))
    }
}

/// A rule that reads a pinned working set and drafts findings. It never sorts the set again.
pub trait Detector {
    fn detector_id(&self) -> &str;
    fn detect(&self, observations: &[Observation]) -> Vec<DiagnosticDraft>;
}

/// Runs `detectors` over a pinned working set: each draft is checked and made canonical, keyed by its id, sorted
/// by that id and deduplicated. Refused before anything is answered when the set is out of order, a detector id
/// is not a token, a draft names another detector, or two different bodies come to one id.
pub fn run_detectors(
    observations: &[Observation],
    detectors: &[&dyn Detector],
) -> Result<Vec<(Id, DiagnosticDraft)>, Refused> {
    check_working_set(observations)?;
    let mut staged = Vec::new();
    for detector in detectors {
        let detector_id = detector.detector_id();
        check_token(detector_id, "detector id is not a bounded token")?;
        for draft in detector.detect(observations) {
            if draft.detector != detector_id {
                return Err(Refused("draft detector identity mismatch"));
            }
            let canonical = canonical_draft(draft)?;
            staged.push((diagnostic_id(&canonical)?, canonical));
        }
    }
    staged.sort_by(|left, right| left.0.cmp(&right.0));
    let mut out: Vec<(Id, DiagnosticDraft)> = Vec::with_capacity(staged.len());
    for (id, draft) in staged {
        match out.last() {
            Some((last, kept)) if *last == id && *kept == draft => {}
            // One id with different bodies is a broken address, not a duplicate: refused, never one dropped.
            Some((last, _)) if *last == id => return Err(Refused("diagnostic event id collision")),
            _ => out.push((id, draft)),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const P: Purpose = Purpose::new("heal.test.source");

    pub(crate) fn source(n: u64) -> Id {
        Id::of(P, &[&n.to_le_bytes()])
    }

    pub(crate) fn draft(detector: &str) -> DiagnosticDraft {
        DiagnosticDraft {
            detector: detector.into(),
            class: DiagnosticClass::RetrievalMiss,
            signal: None,
            actor_class: ActorClass::System,
            actor: None,
            source: SourceKind::Receipt,
            criticality: Criticality::Normal,
            expected: Invariant::Count(1),
            actual: Invariant::Count(0),
            delta: Invariant::int(-1),
            replay: ReplayCoordinate {
                content_hash: [7; 32],
                run_ref: None,
                checkpoint_ref: None,
            },
            evidence: vec![source(2), source(1), source(2)],
            valid_from: 10,
            valid_to: None,
        }
    }

    fn observation(at: u64, n: u64) -> Observation {
        Observation {
            source: source(n),
            kind: "retrieval_miss".into(),
            observed_at: at,
            payload_digest: [n as u8; 32],
        }
    }

    struct Fixed(&'static str, Vec<DiagnosticDraft>);
    impl Detector for Fixed {
        fn detector_id(&self) -> &str {
            self.0
        }
        fn detect(&self, _: &[Observation]) -> Vec<DiagnosticDraft> {
            self.1.clone()
        }
    }

    #[test]
    fn every_closed_word_reads_back_and_a_stranger_does_not() {
        for class in DiagnosticClass::ALL {
            assert_eq!(DiagnosticClass::from_word(class.word()), Some(*class));
        }
        assert_eq!(DiagnosticClass::ALL.len(), 16);
        assert_eq!(AgentHealthSignal::ALL.len(), 8);
        assert_eq!(
            SourceKind::from_word("self_report"),
            Some(SourceKind::SelfReport)
        );
        assert_eq!(ActorClass::from_word("robot"), None);
        assert_eq!(Criticality::from_word("Critical"), None);
    }

    #[test]
    fn a_coordinate_with_a_sentence_in_it_is_refused_fix_6() {
        let mut d = draft("retrieval.miss.v1");
        d.replay.run_ref = Some("the search found nothing".into());
        assert_eq!(
            canonical_draft(d.clone()),
            Err(Refused("replay ref is not an id"))
        );
        d.replay.run_ref = Some("x".repeat(MAX_REF_LEN + 1));
        assert_eq!(
            canonical_draft(d.clone()),
            Err(Refused("replay ref is empty or too long"))
        );
        d.replay.run_ref = Some(source(1).to_hex());
        assert!(canonical_draft(d).is_ok());
    }

    #[test]
    fn the_old_encoders_refusals_hold() {
        let mut d = draft("Retrieval");
        assert_eq!(
            canonical_draft(d.clone()),
            Err(Refused("detector id is not a bounded token"))
        );
        d.detector = "retrieval.miss.v1".into();
        d.valid_to = Some(10);
        assert_eq!(
            canonical_draft(d.clone()),
            Err(Refused("valid_to must follow valid_from"))
        );
        d.valid_to = Some(11);
        d.class = DiagnosticClass::AgentHealth;
        assert_eq!(
            canonical_draft(d.clone()),
            Err(Refused("a signal rides exactly the agent-health class"))
        );
        d.signal = Some(AgentHealthSignal::Loop);
        assert!(canonical_draft(d.clone()).is_ok());
        d.class = DiagnosticClass::RetrievalMiss;
        assert_eq!(
            canonical_draft(d),
            Err(Refused("a signal rides exactly the agent-health class"))
        );
    }

    #[test]
    fn an_invariant_past_a_ceiling_or_off_its_grammar_is_refused() {
        let mut deep = Invariant::Nil;
        for _ in 0..=MAX_INVARIANT_DEPTH {
            deep = Invariant::List(vec![deep]);
        }
        assert_eq!(
            check_invariant(&deep),
            Err(Refused("invariant value nests too deeply"))
        );
        let wide = Invariant::List(vec![Invariant::Nil; MAX_INVARIANT_WIDTH + 1]);
        assert_eq!(
            check_invariant(&wide),
            Err(Refused("invariant array is too wide"))
        );
        let many = Invariant::List(vec![Invariant::List(vec![Invariant::Nil; 60]); 5]);
        assert_eq!(
            check_invariant(&many),
            Err(Refused("invariant value has too many nodes"))
        );
        assert_eq!(
            check_invariant(&Invariant::Float(f64::NAN)),
            Err(Refused("invariant float must be finite"))
        );
        assert_eq!(
            check_invariant(&Invariant::Negative(3)),
            Err(Refused("invariant value is not canonical"))
        );
        assert_eq!(Invariant::int(3), Invariant::Count(3));
    }

    #[test]
    fn an_invariant_from_a_callers_bytes_cannot_nest_the_decoder_past_its_ceiling() {
        let value = Invariant::List(vec![
            Invariant::Nil,
            Invariant::Bool(true),
            Invariant::int(-3),
            Invariant::Float(0.5),
        ]);
        let bytes = postcard::to_allocvec(&value).unwrap();
        assert_eq!(postcard::from_bytes::<Invariant>(&bytes).unwrap(), value);
        // One hundred thousand lists, each holding the next: refused at depth 9, long before the stack is at risk.
        let mut deep = Vec::new();
        for _ in 0..100_000 {
            deep.extend([5u8, 1u8]);
        }
        deep.push(0);
        assert!(postcard::from_bytes::<Invariant>(&deep).is_err());
        let mut ok = Invariant::Nil;
        for _ in 0..MAX_INVARIANT_DEPTH {
            ok = Invariant::List(vec![ok]);
        }
        assert_eq!(
            postcard::from_bytes::<Invariant>(&postcard::to_allocvec(&ok).unwrap()).unwrap(),
            ok
        );
        let one_deeper = Invariant::List(vec![ok]);
        assert!(
            postcard::from_bytes::<Invariant>(&postcard::to_allocvec(&one_deeper).unwrap())
                .is_err()
        );
        let wide = Invariant::List(vec![Invariant::Nil; MAX_INVARIANT_WIDTH + 1]);
        assert!(postcard::from_bytes::<Invariant>(&postcard::to_allocvec(&wide).unwrap()).is_err());
    }

    #[test]
    fn a_working_set_out_of_its_pinned_order_is_refused_not_sorted() {
        let set = vec![observation(5, 1), observation(4, 2)];
        let d = Fixed("retrieval.miss.v1", vec![]);
        assert_eq!(
            run_detectors(&set, &[&d]),
            Err(Refused("working set order is not pinned"))
        );
        let repeated = vec![observation(4, 1), observation(4, 1)];
        assert_eq!(
            check_working_set(&repeated),
            Err(Refused("working set order is not pinned"))
        );
        assert!(check_working_set(&pin_order(set)).is_ok());
    }

    #[test]
    fn a_draft_that_names_another_detector_is_refused() {
        let d = Fixed("retrieval.miss.v1", vec![draft("ask.storm.v1")]);
        assert_eq!(
            run_detectors(&[], &[&d]),
            Err(Refused("draft detector identity mismatch"))
        );
    }

    #[test]
    fn the_same_finding_twice_is_one_row_with_one_id() {
        let a = Fixed(
            "retrieval.miss.v1",
            vec![draft("retrieval.miss.v1"), draft("retrieval.miss.v1")],
        );
        let out = run_detectors(&[], &[&a, &a]).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1.evidence, {
            let mut e = vec![source(1), source(2)];
            e.sort();
            e
        });
        let mut other = draft("retrieval.miss.v1");
        other.valid_from = 11;
        let b = Fixed("retrieval.miss.v1", vec![other, draft("retrieval.miss.v1")]);
        let two = run_detectors(&[], &[&b]).unwrap();
        assert_eq!(two.len(), 2);
        assert!(two[0].0 < two[1].0);
    }

    proptest! {
        #[test]
        fn the_id_follows_the_canonical_body_not_the_order_of_evidence(seed in 0u64..1_000, from in 0u64..1_000_000) {
            let mut a = draft("retrieval.miss.v1");
            a.valid_from = from;
            a.evidence = vec![source(seed), source(seed + 1)];
            let mut b = a.clone();
            b.evidence.reverse();
            let ia = diagnostic_id(&canonical_draft(a.clone()).unwrap()).unwrap();
            let ib = diagnostic_id(&canonical_draft(b).unwrap()).unwrap();
            prop_assert_eq!(ia, ib);
            a.detector = "retrieval.miss.v2".into();
            prop_assert_ne!(ia, diagnostic_id(&canonical_draft(a).unwrap()).unwrap());
        }
    }
}
