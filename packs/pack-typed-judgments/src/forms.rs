//! The pack's input and output forms (postcard, fields in the order written), and the stored form of `judge.fit`. A
//! labelled answer and the read `standq.labels` that serves them are in the crate `forms-typed-judgments`, which
//! `standing-questions` names too.

use crate::values::Rung;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
pub use forms_typed_judgments::{
    AnswerRoute, LabelledAnswer, LabelsAsked, LabelsShown, PlacedLabel,
};
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    /// `()`: no bytes.
    pub const NOTHING: Name = Name::new("judge.form.nothing");
    pub const RUNGS_SEATED: Name = Name::new("judge.form.rungs_seated");
    pub const FIT_ASKED: Name = Name::new("judge.form.fit_asked");
    pub const FITS_SHOWN: Name = Name::new("judge.form.fits_shown");
    pub const FITS_RUN: Name = Name::new("judge.form.fits_run");
    /// The stored form of a `judge.fit` row.
    pub const FIT_ROW: Name = Name::new("judge.form.fit_row");
}

/// `judge.rungs` answers the rungs tried at the call's place, in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RungsSeated {
    pub rungs: Vec<RungSeated>,
}

/// One rung of the list: its name, the role of `model.roles` it calls under (none for the rule rung), and whether an
/// offer is bound for it here (`model.offers` answers one able offer). A rung with no offer bound is skipped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RungSeated {
    pub rung: Rung,
    pub role: Option<String>,
    pub seated: bool,
}

/// `judge.fit.read`: the question by its name, and a version (none: every version).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FitAsked {
    pub question: String,
    pub version: Option<u32>,
}

/// What `judge.fit.read` answers: the fits the reader may see, in key order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FitsShown {
    pub fits: Vec<FitRow>,
}

/// What `judge.fit.run` answers: rows written, rows removed, and label rows that did not read as their form (counts
/// only). While `unreadable` is not 0 the fits of the places those rows sit at are kept as they were.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FitsRun {
    pub written: u32,
    pub removed: u32,
    pub unreadable: u32,
}

/// The key of a fit: what its pairs share (old `RouteGroupKey`). The model is the digest of the pins that measured
/// the chances (`Id::of` of their names); the policy is the revision of the bands and thresholds in force.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FitKey {
    pub question: String,
    pub version: u32,
    pub route: AnswerRoute,
    pub model: Id,
    pub policy: u32,
}

/// One knot of a fitted map: a raw chance beside the chance the map fits it to (old `MapKnot`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Knot {
    pub raw: f64,
    pub fitted: f64,
}

/// Binary calibration of one half (old `CalibrationMetrics`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measures {
    pub brier_score: f64,
    pub calibration_error: f64,
}

/// What a fitted map accepts on the check half at one cut (old `AcceptanceAtCut`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AcceptanceAtCut {
    pub cut: f64,
    pub raw: f64,
    pub accepted: u32,
    pub coverage: f64,
    pub accepted_error: Option<f64>,
}

/// A row of `judge.fit`: NUMBERS ONLY. The old map kept the fit half's pairs by id; this row keeps their count, so no
/// key of a labelled row, no label's text and no answer's words stay in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FitRow {
    pub key: FitKey,
    pub knots: Vec<Knot>,
    pub fit_pairs: u32,
    pub check_pairs: u32,
    pub raw: Option<Measures>,
    pub fitted: Option<Measures>,
    pub acceptance: Vec<AcceptanceAtCut>,
    /// When the job made it (`cx.at`).
    pub made_at: Moment,
}
