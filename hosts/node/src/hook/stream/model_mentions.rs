//! One reference of an opening as the model view shows it.

use super::Display;
use std::collections::{BTreeMap, BTreeSet};

impl Display {
    /// The thing `id` in a prose slot: `Name (short)` where this opening first uses its name, the
    /// bare short after that. `aliases` gives the short the door showed for a full id, `labels` the
    /// name this seat, channel and line may show; `seen` holds the ids this opening has named. All
    /// three are keyed by the full id.
    ///
    /// A thing with no short keeps its full id: it is never cut to look like one. A thing with no
    /// name is shown bare and is not named by that, so `seen` stays as it was.
    pub fn model_mention(
        id: &str,
        aliases: &BTreeMap<String, String>,
        labels: &BTreeMap<String, String>,
        seen: &mut BTreeSet<String>,
    ) -> String {
        let short = aliases
            .get(id)
            .filter(|short| !short.is_empty())
            .map_or(id, String::as_str);
        match labels.get(id).filter(|name| !name.trim().is_empty()) {
            Some(name) if seen.insert(id.to_owned()) => format!("{name} ({short})"),
            _ => short.to_owned(),
        }
    }
}
