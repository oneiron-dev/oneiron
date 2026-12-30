#![forbid(unsafe_code)]
//! Opt-in, stateless readers of the recall ARM forms.

mod corpus;
mod dfr;
mod embedding;
mod graph;
mod lemma;
mod partitions;
mod search;
mod sessions;
mod subword;
mod temporal;
mod terms;
#[cfg(test)]
mod tests;

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::roles::{DELEGATE, MEMBER, STEWARD};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, FileDecl,
    HookOutcome, HookPoint, Pin, PlaceFrom, RolePreset, ShownTo, VerbDecl, VerbMark, Version,
};
pub use dfr::DfrRareAnchorIndex;
use forms_recall_ranking::{ArmAsked, ArmFinds, names};
pub use graph::{MemoryGraph, TemporalPolarity, detect_temporal_polarity, run_gar_corpus_graph};
pub use lemma::{LemmaSpanIndex, run_directive_rule_arm};
pub use partitions::{PartitionedGraphVault, RowAccessMeta, ScopePartitionKey, ViewerSight};
pub use sessions::{SessionExchangeIndex, SpeakerRole};
pub use subword::{SubwordMorphIndex, run_rm3_lexical_round2};
pub use temporal::run_temporal_strata_ppr;

pub const PACK: Name = Name::new("recall_graph");
pub const VERSION: Version = Version::new(0, 1, 0);
pub const INPUT_REFUSED: Name = Name::new("recall_graph.input_refused");
const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub mod arms {
    use super::Name;
    pub const GRAPH_PPR: Name = Name::new("recall_graph.arm.graph_ppr");
    pub const GRAPH_PPR_DISCOVER: Name = Name::new("recall_graph.arm.graph_ppr_discover");
    pub const TEMPORAL_PHASE_PPR: Name = Name::new("recall_graph.arm.temporal_phase_ppr");
    pub const TEMPORAL_STRATA_PPR: Name = Name::new("recall_graph.arm.temporal_strata_ppr");
    pub const GRAPH_HEAT: Name = Name::new("recall_graph.arm.graph_heat");
    pub const EXACT_LEMMA_FUZZY: Name = Name::new("recall_graph.arm.exact_lemma_fuzzy");
    pub const SPAN_PROXIMITY: Name = Name::new("recall_graph.arm.span_proximity");
    pub const DIRECTIVE_RULE: Name = Name::new("recall_graph.arm.directive_rule");
    pub const SUBWORD_NGRAM_BM25: Name = Name::new("recall_graph.arm.subword_ngram_bm25");
    pub const DFR_RARE_ANCHOR: Name = Name::new("recall_graph.arm.dfr_rare_anchor");
    pub const RM3_LEXICAL_R2: Name = Name::new("recall_graph.arm.rm3_lexical_r2");
    pub const GAR_CORPUS_GRAPH: Name = Name::new("recall_graph.arm.gar_corpus_graph");
    pub const EXCHANGE_SESSION_PPR: Name = Name::new("recall_graph.arm.exchange_session_ppr");
    pub const ALL: [Name; 13] = [
        GRAPH_PPR,
        GRAPH_PPR_DISCOVER,
        TEMPORAL_PHASE_PPR,
        TEMPORAL_STRATA_PPR,
        GRAPH_HEAT,
        EXACT_LEMMA_FUZZY,
        SPAN_PROXIMITY,
        DIRECTIVE_RULE,
        SUBWORD_NGRAM_BM25,
        DFR_RARE_ANCHOR,
        RM3_LEXICAL_R2,
        GAR_CORPUS_GRAPH,
        EXCHANGE_SESSION_PPR,
    ];
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.verbs = arms::ALL
        .map(|verb| VerbDecl {
            place: PlaceFrom::Input,
            shows_to: ShownTo::Input {
                people: true,
                contacts: true,
            },
            answer_not_kept: true,
            ..VerbDecl::read(verb, names::ARM_ASKED, names::ARM_ROWS)
        })
        .into();
    d.verb_marks = arms::ALL
        .map(|verb| (verb, VerbMark::RequiresReadSight))
        .into();
    d.words.role_presets = [MEMBER, STEWARD, DELEGATE]
        .map(|role| RolePreset {
            role,
            powers: arms::ALL.into(),
        })
        .into();
    d.words.error_words = vec![INPUT_REFUSED];
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<ArmAsked>(names::ARM_ASKED);
    w.form::<ArmFinds>(names::ARM_ROWS);
}

/// No stored corpus, derived operators, or reader state survives a call.
pub struct GraphBody;

pub fn body() -> GraphBody {
    GraphBody
}

fn refused() -> Refusal {
    Refusal::new(
        INPUT_REFUSED,
        "expected a graph arm and its recall input".to_owned(),
    )
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Ok(value),
        _ => Err(refused()),
    }
}

impl CompiledBody for GraphBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = decode(input)?;
        if !arms::ALL.contains(name)
            || frame.place.is_none()
            || frame.amount.is_some()
            || frame.payer.is_some()
            || !frame.recipients.is_empty()
        {
            return Err(refused());
        }
        let asked: ArmAsked = decode(&frame.args)?;
        core.reads_end_by(None);
        let found = corpus::read(name, view, core, &asked);
        Ok(Answer {
            output: postcard::to_allocvec(&found).map_err(|_| refused())?,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(refused())
    }
}
