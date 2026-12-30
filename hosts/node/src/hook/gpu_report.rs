//! A START ASKS FOR ITS JOB REPORTS ONLY WHERE IT MAY READ THEM (row hook-start-skips-a-refused-gpu-report-page): a
//! start's request holds `gpu.report.page` whenever it has a place, and a seat whose grants do not give that power is
//! refused it at each start, a refused read kept in the vault each time. A refusal for want of the power
//! (`grant.missing_power`) is noted in the key folder ([`GPU_REPORT_SKIP`], the moment, 0600); while that note is
//! younger than [`GPU_REPORT_SKIP_SECONDS`] the start leaves the call out, and the first start after asks again. A done
//! answer takes the note away. A start without a key folder asks every time, as before.
use super::*;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// The verb, which also names its call in a start's request.
pub(super) const GPU_REPORT_PAGE: &str = "gpu.report.page";
/// The file of a key folder that holds the moment (milliseconds since the epoch) a start's `gpu.report.page` was
/// refused for want of the power.
pub const GPU_REPORT_SKIP: &str = "gpu-report-page.skip";
/// How long after such a refusal a start leaves the call out.
pub const GPU_REPORT_SKIP_SECONDS: u64 = 6 * 60 * 60;

/// What an answer to the call says of the starts after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    /// Done: the seat may read its reports.
    Done,
    /// Refused for want of the power.
    NoPower,
    /// Anything else: the note stays as it is.
    Other,
}

fn said_of(answer: &Value) -> Said {
    if answer.pointer("/result/answer").and_then(Value::as_str) == Some("done") {
        return Said::Done;
    }
    let word = answer.pointer("/error/data/word").and_then(Value::as_str);
    if word == Some(core_grant::words::MISSING_POWER.as_str()) {
        Said::NoPower
    } else {
        Said::Other
    }
}

/// Whether a start at `now_ms` leaves the call out, the refusal noted at `noted_ms`: while the note is younger than
/// [`GPU_REPORT_SKIP_SECONDS`] (a note from further on than that is no note).
fn skipped_at(noted_ms: Option<u64>, now_ms: u64) -> bool {
    let window = GPU_REPORT_SKIP_SECONDS * 1_000;
    noted_ms
        .is_some_and(|at| at <= now_ms.saturating_add(window) && now_ms.saturating_sub(at) < window)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn noted(folder: &Path) -> Option<u64> {
    let text = fs::read_to_string(folder.join(GPU_REPORT_SKIP)).ok()?;
    text.trim().parse().ok()
}

/// Whether a start of the key folder `folder` leaves `gpu.report.page` out of its request now.
pub(super) fn skipped(folder: Option<&Path>) -> bool {
    folder.is_some_and(|folder| skipped_at(noted(folder), now_ms()))
}

/// What a start's `answer` to the call (as the door gave it) says of the next starts: a refusal for want of the power
/// is noted, a done answer takes the note away, anything else leaves it. Nothing is said when it cannot be written.
pub(super) fn note(folder: Option<&Path>, answer: &Value) {
    let Some(folder) = folder else {
        return;
    };
    let file = folder.join(GPU_REPORT_SKIP);
    match said_of(answer) {
        Said::Done => {
            let _ = fs::remove_file(&file);
        }
        Said::NoPower => {
            let staged = folder.join(format!(".{GPU_REPORT_SKIP}.{}", door::fresh_name()));
            let written = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&staged)
                .and_then(|mut f| f.write_all(now_ms().to_string().as_bytes()))
                .and_then(|()| fs::rename(&staged, &file));
            if written.is_err() {
                let _ = fs::remove_file(&staged);
            }
        }
        Said::Other => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_refusal_leaves_the_call_out_for_six_hours_and_no_longer() {
        let now = 1_800_000_000_000;
        let window = GPU_REPORT_SKIP_SECONDS * 1_000;
        assert!(!skipped_at(None, now));
        assert!(skipped_at(Some(now), now));
        assert!(skipped_at(Some(now - window + 1), now));
        assert!(!skipped_at(Some(now - window), now));
        assert!(!skipped_at(Some(now - 3 * window), now));
        // A moment a little ahead (clocks differ) is a note; one far ahead is none.
        assert!(skipped_at(Some(now + 5_000), now));
        assert!(!skipped_at(Some(now + window + 1), now));
    }

    #[test]
    fn only_a_refusal_for_want_of_the_power_is_noted_and_a_done_answer_takes_it_away() {
        let done = json!({"result": {"answer": "done", "output": {"items": []}}});
        let why = "no standing Grant gives ordinary power gpu.report.page here";
        let no_power = json!({"error": {"code": 1, "message": "refused (grant.missing_power): no",
            "data": {"word": "grant.missing_power", "why": why}}});
        let other = json!({"error": {"code": 1, "message": "refused (gate.no_such_verb): x",
            "data": {"word": "gate.no_such_verb"}}});
        // The words of the message are not what is read: the word is.
        let said_so = json!({"error": {"code": 1, "message": "refused (grant.missing_power)",
            "data": {"word": "gpu.report_denied"}}});
        assert_eq!(said_of(&done), Said::Done);
        assert_eq!(said_of(&no_power), Said::NoPower);
        assert_eq!(said_of(&other), Said::Other);
        assert_eq!(said_of(&said_so), Said::Other);

        let folder = tempfile::tempdir().unwrap();
        let at = Some(folder.path());
        note(at, &other);
        assert!(!skipped(at));
        note(at, &no_power);
        assert!(skipped(at));
        let file = folder.path().join(GPU_REPORT_SKIP);
        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        note(at, &other);
        assert!(skipped(at), "another refusal leaves the note");
        note(at, &done);
        assert!(!skipped(at) && !file.exists());
        // Six hours on, the call is asked again.
        let old = now_ms() - GPU_REPORT_SKIP_SECONDS * 1_000 - 1;
        fs::write(&file, old.to_string()).unwrap();
        assert!(!skipped(at));
        fs::write(&file, "no moment").unwrap();
        assert!(!skipped(at));
        assert!(!skipped(None));
        note(None, &no_power);
        // Nothing but the note stands in the folder.
        let names: Vec<_> = fs::read_dir(folder.path()).unwrap().flatten().collect();
        assert_eq!(names.len(), 1);
    }
}
