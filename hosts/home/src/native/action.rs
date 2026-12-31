//! One proposed action for the phase the host has already chosen.
use host_native_tools::FileChange;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Claim,
    Plan,
    Edit,
    Check,
    HandIn,
    End,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Action {
    Claim {},
    Plan {
        text: String,
    },
    Edit {
        #[serde(default)]
        path: Option<String>,
        before: String,
        after: String,
        #[serde(default)]
        more: bool,
    },
    CreateFile {
        path: String,
        content: String,
        #[serde(default)]
        more: bool,
    },
    DeleteFile {
        path: String,
        #[serde(default)]
        more: bool,
    },
    EditBatch {
        changes: Vec<FileChange>,
        #[serde(default)]
        more: bool,
    },
    Check {},
    HandIn {
        text: String,
    },
    Say {
        text: String,
    },
    #[serde(rename = "web.search")]
    WebSearch {
        query: String,
        results: Option<u32>,
    },
    #[serde(rename = "web.fetch")]
    WebFetch {
        address: String,
    },
    End {
        text: String,
    },
}

pub(crate) fn decode(phase: Phase, input: &str) -> Option<Action> {
    // Serde also accepts sequences for tagged enums. Only allow the object form.
    if !input.trim_start().starts_with('{') {
        return None;
    }
    // Decode directly: a JSON value map would collapse duplicate keys.
    let action = serde_json::from_str(input).ok()?;
    match (phase, &action) {
        (_, Action::Say { .. } | Action::WebSearch { .. } | Action::WebFetch { .. })
        | (Phase::Claim, Action::Claim {})
        | (Phase::Plan, Action::Plan { .. })
        | (Phase::Edit, Action::Edit { .. })
        | (Phase::Edit, Action::CreateFile { .. })
        | (Phase::Edit, Action::DeleteFile { .. })
        | (Phase::Edit, Action::EditBatch { .. })
        | (Phase::Check, Action::Check {})
        | (Phase::HandIn, Action::HandIn { .. })
        | (Phase::End, Action::End { .. }) => Some(action),
        _ => None,
    }
}
