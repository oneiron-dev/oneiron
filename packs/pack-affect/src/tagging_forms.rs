//! The forms of `tagging`'s read `tag.read`, from the crate of the forms that pack publishes. Only `tag.read` is
//! called, with its place in the frame, and nothing of its answer is stored by this pack: only its mood and its
//! moment are read.

pub use forms_tag::{
    Antecedent, ContextLink, Envelope, Freshness, MadeBy, Mention, Mood, MoodPart, Observation,
    ReadArgs, ReadOutput, Reading, Relation, SpeakerLink, SpeakerTarget, TurnObserved, Vad,
};

/// The one reading of a turn's mood and whether it is stale: the whole turn's (stale when carried from the earlier
/// observation), else the mean of its windows; `None` when the tagger read no mood, and when a window's mood is
/// off the page's scale (the mean clamps: an infinite part would read as a reading in range).
pub fn mood_reading(mood: &Mood) -> Option<(Vad, bool)> {
    match mood.whole {
        Some(vad) => Some((vad, mood.carried)),
        None if mood
            .parts
            .iter()
            .any(|p| crate::sums::out_of_range(&p.vad).is_some()) =>
        {
            None
        }
        None => crate::sums::mean(&mood.parts.iter().map(|p| p.vad).collect::<Vec<_>>())
            .map(|vad| (vad, false)),
    }
}
