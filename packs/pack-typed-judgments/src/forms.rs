//! The pack's input and output forms (postcard, fields in the order written), and the stored form of `judge.fit`.

use crate::values::Rung;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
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

/// How an answer was returned (old `DecisionRoute`, the people's routes dropped).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AnswerRoute {
    /// The first answer stood.
    Direct { rung: Rung },
    /// The answer of the one step up stood.
    SteppedUp { rung: Rung },
    /// The step up did not finish; the first answer stood.
    StepUnfinished { rung: Rung },
    /// A wide choice answered by a tournament.
    Selection { rung: Rung },
    /// The rule rung answered.
    Rule,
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

// The labelled answer as `standq.labels` of the pack `standing-questions` answers it: its `LabelRow`, field for field,
// byte for byte (compared with that pack's own form by `tests/typed_judgments/real_standing_questions.rs`).
/// One labelled answer as the fit reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabelledAnswer {
    pub question: String,
    pub version: u32,
    /// The answer's row (the case the split joins on); never stored in a fit.
    pub answer: Id,
    /// The fact that labelled it; the answer itself when labelled by silence.
    pub fact: Id,
    /// The label: the answer held (or, for yes/no, the outcome was yes).
    pub label: bool,
    /// The label's weight in thousandths.
    pub weight_permille: u16,
    /// The raw chance the answer was given at, in thousandths, and how it was returned.
    pub chance_permille: u16,
    pub route: AnswerRoute,
    pub model: Id,
    pub policy: u32,
    /// The answer as given (yes/no: P(yes) is the chance; any other answer: the chance it holds).
    pub yes_no: Option<bool>,
}

/// `standq.labels`' request (`LabelsAsked` of `standing-questions`, byte for byte): the fit asks every question the
/// job may read, page by page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LabelsAsked {
    pub question: Option<String>,
    pub version: Option<u32>,
    /// The `next` of the page before; `None` for the first page.
    pub after: Option<Vec<u8>>,
}

/// `standq.labels`' answer (`LabelsShown` of `standing-questions`, byte for byte): each label row with the place it
/// sits at (`PlacedLabel`, a two-field struct, encodes as this pair), `None` for a row that did not read as its form;
/// `next` is the cursor of the page after, `None` at the end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabelsShown {
    pub labels: Vec<(Place, Option<LabelledAnswer>)>,
    pub next: Option<Vec<u8>>,
}
