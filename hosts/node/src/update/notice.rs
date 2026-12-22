//! Update notices: rendering and reporting already-completed updater outcomes and matching
//! release metadata. Never decides policy or placement and never reports an install as
//! succeeded when the outcome was deferred or failed.

use super::WaitingMetadata;
use super::policy::Mode;
use serde_json::{Value, json};
use std::path::Path;
use std::process::ExitCode;

/// An already-completed updater outcome and its matching metadata.
pub(super) enum Outcome<'a> {
    ModeSet(&'a Mode),
    Pinned(&'a str),
    Unpinned(&'a Mode),
    Status {
        path: &'a Path,
        mode: &'a Mode,
        waiting: Option<&'a WaitingMetadata>,
        as_json: bool,
    },
    InstalledWaiting(&'a WaitingMetadata),
    NoWaitingUpdate,
    InstalledRelease(&'a WaitingMetadata),
    DeferredRelease(&'a WaitingMetadata),
    /// The release failed its first run, for the reason `why`: the engine it replaced is back.
    RolledBack {
        meta: &'a WaitingMetadata,
        why: &'a str,
    },
    Usage,
    BadUsage(&'a str),
    Failed(&'a str),
}

/// Rendered output of a completed outcome: stream routing, text, and exit status.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Rendered {
    pub(super) text: String,
    pub(super) is_error: bool,
    pub(super) exit: u8,
}

/// Renders an already-completed outcome into text and exit status without making any policy
/// or placement decision. Failed and deferred outcomes never report an installed success.
pub(super) fn render(outcome: Outcome<'_>) -> Rendered {
    match outcome {
        Outcome::ModeSet(mode) => ok(format!("update mode set to {}", mode.name())),
        Outcome::Pinned(version) => ok(format!("update mode pinned to version {version}")),
        Outcome::Unpinned(mode) => ok(format!("update mode unpinned to {}", mode.name())),
        Outcome::Status {
            path,
            mode,
            waiting,
            as_json: true,
        } => ok(status_json(path, mode, waiting)),
        Outcome::Status {
            mode,
            waiting,
            as_json: false,
            ..
        } => ok(status_text(mode, waiting)),
        Outcome::InstalledWaiting(meta) => ok(installed_waiting_text(meta)),
        Outcome::NoWaitingUpdate => ok("no waiting update is present".to_string()),
        Outcome::InstalledRelease(meta) => ok(installed_release_text(meta)),
        Outcome::DeferredRelease(meta) => ok(deferred_release_text(meta)),
        Outcome::RolledBack { meta, why } => Rendered {
            text: rolled_back_text(meta, why),
            is_error: true,
            exit: 1,
        },
        Outcome::Usage => Rendered {
            text: concat!(
                "usage: host update --mode automatic|on-press | --pin | --unpin\n",
                "usage: host update --status [--json] | --now\n",
                "usage: host update --offer <program file> --record <release record>"
            )
            .to_string(),
            is_error: true,
            exit: 2,
        },
        Outcome::BadUsage(message) => Rendered {
            text: message.to_string(),
            is_error: true,
            exit: 2,
        },
        Outcome::Failed(message) => Rendered {
            text: message.to_string(),
            is_error: true,
            exit: 1,
        },
    }
}

/// Reports a completed updater outcome to stdout or stderr and returns its exit code.
pub(super) fn report(outcome: Outcome<'_>) -> ExitCode {
    let rendered = render(outcome);
    if rendered.is_error {
        eprintln!("{}", rendered.text);
    } else {
        println!("{}", rendered.text);
    }
    ExitCode::from(rendered.exit)
}

fn ok(text: String) -> Rendered {
    Rendered {
        text,
        is_error: false,
        exit: 0,
    }
}

fn status_text(mode: &Mode, waiting: Option<&WaitingMetadata>) -> String {
    let mut text = match mode.pinned_version() {
        Some(version) => format!("update mode: pinned (pinned version {version})"),
        None => format!("update mode: {}", mode.name()),
    };
    if let Some(meta) = waiting {
        text.push_str(&format!("\nwaiting update: {}", meta.version));
        append_changes(&mut text, "waiting changes:", &meta.changes);
    }
    text
}

fn status_json(path: &Path, mode: &Mode, waiting: Option<&WaitingMetadata>) -> String {
    let pinned = match mode.pinned_version() {
        Some(version) => Value::String(version.to_string()),
        None => Value::Null,
    };
    let waiting_version = waiting.map(|meta| meta.version.as_str());
    let waiting_changes = match waiting {
        Some(meta) => json!(meta.changes),
        None => Value::Null,
    };
    let value = json!({
        "mode": mode.name(),
        "installed_version": env!("CARGO_PKG_VERSION"),
        "pinned_version": pinned,
        "waiting_version": waiting_version,
        "waiting_changes": waiting_changes,
        "path": path.display().to_string(),
    });
    value.to_string()
}

fn installed_waiting_text(meta: &WaitingMetadata) -> String {
    let mut text = format!("installed waiting update: {}", meta.version);
    append_changes(&mut text, "changes:", &meta.changes);
    text
}

fn installed_release_text(meta: &WaitingMetadata) -> String {
    let mut text = format!("installed update: {}", meta.version);
    append_changes(&mut text, "changes:", &meta.changes);
    text
}

fn deferred_release_text(meta: &WaitingMetadata) -> String {
    let mut text = format!("waiting update: {}", meta.version);
    append_changes(&mut text, "waiting changes:", &meta.changes);
    text
}

fn rolled_back_text(meta: &WaitingMetadata, why: &str) -> String {
    let version = &meta.version;
    format!("update {version} was rolled back: {why}; the previous engine was restored")
}

fn append_changes(text: &mut String, heading: &str, changes: &[String]) {
    if changes.is_empty() {
        return;
    }
    text.push('\n');
    text.push_str(heading);
    for change in changes {
        text.push_str("\n- ");
        text.push_str(change);
    }
}
