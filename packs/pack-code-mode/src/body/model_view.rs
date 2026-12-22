//! Which ids a run's guest is shown. The choice belongs to the run: its record keeps it and a resume reads it
//! back. The guest's fence hears of it from the generated calls alone; no byte of the caller's says it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IdView {
    Whole,
    Model,
}

impl IdView {
    /// The choice of a call: `ExecuteInput::model_ids`.
    pub(super) fn asked(model_ids: bool) -> Self {
        if model_ids { Self::Model } else { Self::Whole }
    }

    /// What the run's record keeps. A whole view keeps nothing, as every run before the choice does.
    pub(super) fn kept(self) -> Option<&'static str> {
        (self == Self::Model).then_some("true")
    }

    /// The view a record's field says, `""` when it has none; `None` for a text no run was written with.
    pub(super) fn read(kept: &str) -> Option<Self> {
        match kept {
            "" => Some(Self::Whole),
            "true" => Some(Self::Model),
            _ => None,
        }
    }

    /// What a generated call hands `__callVerb` after the verb and its input.
    pub(crate) fn argument(self) -> &'static str {
        match self {
            Self::Whole => "",
            Self::Model => r#", "model""#,
        }
    }
}
