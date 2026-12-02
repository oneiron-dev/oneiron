//! `plan.shape`: the ranked shapes for a need, solo first, through the ported planner. The candidates are the
//! solo seats and the five shipped pattern skills, each at its line's prior where the line names the need's type.
//! What finished teams showed is not read yet (the record of an outcome is another pack's), so no candidate has
//! runs of its own; a pattern skill the pack `skills` admits is not read either.

use super::{Act, done, refuse};
use crate::forms::{ShapeArgs, ShapeSeen, Shapes};
use crate::learned_rates::{ReadNumbers, measured_rate};
use crate::patterns::shipped_candidates;
use crate::planner::{AvailableModel, PlanBudget, PlannerEvidence, PlannerThresholds, planned_rung, top_shapes};
use crate::spawn_need::SpawnNeed;
use crate::spend::ExpectedSpend;
use crate::{keys, purposes, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;

/// The shipped prior of a seat with no record: one half, worth two runs (the old estimate's `Prior::shipped`).
const SHIPPED_PRIOR: ReadNumbers = ReadNumbers { mean: 0.5, runs: 0.0, prior_weight_runs: 2.0, own: false };

impl Act<'_> {
    pub fn shape(&self, args: ShapeArgs) -> Result<Answer, Refusal> {
        // The old planner card's door: more models than the bound are refused, never cut.
        self.fits("the models of one ask", args.models.len(), &keys::SHAPE_MODELS_MAX)?;
        let need = SpawnNeed::new(args.need, args.type_node);
        let unfit = |refusal: crate::spawn_need::PlanRefusal| refuse(words::INPUT_UNREADABLE, format!("the need is refused by the planner: {}", refusal.reason()));
        need.validate().map_err(unfit)?;
        let mut models = args.models;
        models.sort();
        models.dedup();
        let evidence = PlannerEvidence {
            solo: models.iter().map(|model| (model.clone(), measured_rate(SHIPPED_PRIOR))).collect(),
            models: models.iter().map(|model| AvailableModel { model: model.clone(), agent_def: String::new(), expected: ExpectedSpend::prior() }).collect(),
            patterns: shipped_candidates(&need.type_node, &models, self.setting(&keys::SHAPE_PRIOR_MEAN), self.setting(&keys::SHAPE_PRIOR_RUNS), measured_rate(SHIPPED_PRIOR)),
            budget: PlanBudget::UNMETERED,
        };
        let digest = |bytes: &[u8]| Id::of(purposes::SHAPE, &[bytes]).to_hex();
        let count = if args.count == 0 { usize::MAX } else { usize::try_from(args.count).unwrap_or(usize::MAX) };
        let quotes = top_shapes(&need, &evidence, count, &digest).map_err(unfit)?;
        let thresholds = PlannerThresholds::from_settings(self.setting(&keys::SOLO_FLOOR), self.setting(&keys::SOLO_MARGIN), self.setting(&keys::BIG_PLAN_WIDTH));
        let rung = planned_rung(&need, &quotes, thresholds).as_str().to_owned();
        let per_mille = |rate: f64| (rate.clamp(0.0, 1.0) * 1000.0).round() as u32;
        let shapes = quotes.into_iter().map(|quote| ShapeSeen { shape: quote.shape.token(), pattern: quote.shape.pattern.as_str().to_owned(), width: quote.shape.width, model: quote.model, score: per_mille(quote.expected_success_rate), runs: quote.own_runs.max(0.0).round() as u32 }).collect();
        done(&Shapes { shapes, rung }, Batch::new())
    }
}
