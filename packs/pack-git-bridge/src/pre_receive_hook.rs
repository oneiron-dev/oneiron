// PORTED FROM crates/oneiron/src/origin/smart_http/hooks.rs @ fc850abbb26
//! The one vetted `pre-receive` script of a request (its text is the store half's,
//! `crates/oneiron-store/src/origin/smart_http/hooks.rs`, in `pre_receive_hook.sh` beside this file, unchanged).
//! It enumerates every pushed blob inside the quarantine window, frames each whole (`door_window_records`), hands
//! them to the door through the request file and blocks on the verdict; every failure exits non-zero. Writing it
//! into a fresh folder for one request, and removing that folder at the request's end, is the organ's host's.

/// The script, with its placeholders.
pub const PRE_RECEIVE_HOOK_TEMPLATE: &str = include_str!("pre_receive_hook.sh");
/// The hook's file name in its folder (`core.hooksPath` points at the folder).
pub const PRE_RECEIVE_HOOK_NAME: &str = "pre-receive";
/// The request the hook writes; the door reads it with `push_ref_requests::parse_hook_request`.
pub const REQUEST_FILE: &str = "pre-receive.request";
/// The framed tip stream, moved into place before the request.
pub const BLOBS_FILE: &str = "pre-receive.blobs";
/// The framed history stream: the blobs the new tips reach that the tip diffs did not frame.
pub const HISTORY_FILE: &str = "pre-receive.history";
/// The changed paths of a checkout push.
pub const PATHS_FILE: &str = "pre-receive.paths";
/// The verdict the blocked hook waits on, written whole under `VERDICT_STAGING_FILE` and renamed into place.
pub const VERDICT_FILE: &str = "pre-receive.verdict";
pub const VERDICT_STAGING_FILE: &str = "pre-receive.verdict.part";
/// How many polls the hook waits between two lines that say it is still waiting.
pub const WORK_HEARTBEAT_POLLS: u32 = 2000;
/// The refusal of a blob past the scan's bound.
pub const BLOB_TOO_LARGE: &str = "a blob is larger than limits.git_scan_blob_bytes";
/// The refusal of a push whose framed blobs would take the disk below the floor.
pub const DISK_FLOOR: &str = "its blobs would take the disk below limits.git_scan_disk_floor_bytes";

/// The script for one request: the scan's per-blob bound and disk floor, whether it lists each move's changed paths
/// (a checkout push), and whether it names each move that does not fast-forward (a push by anyone but the Owner).
#[must_use]
pub fn render_pre_receive_hook(
    blob_bytes: u64,
    disk_floor_bytes: u64,
    list_changed_paths: bool,
    flag_rewrites: bool,
) -> String {
    let flag = |on: bool| if on { "1" } else { "0" };
    PRE_RECEIVE_HOOK_TEMPLATE
        .replace("@DOOR_SCAN_BLOB_BYTES@", &blob_bytes.to_string())
        .replace("@DOOR_SCAN_DISK_FLOOR_BYTES@", &disk_floor_bytes.to_string())
        .replace("@DOOR_BLOB_TOO_LARGE@", BLOB_TOO_LARGE)
        .replace("@DOOR_DISK_FLOOR@", DISK_FLOOR)
        .replace("@DOOR_WORK_HEARTBEAT_POLLS@", &WORK_HEARTBEAT_POLLS.to_string())
        .replace("@DOOR_LIST_CHANGED_PATHS@", flag(list_changed_paths))
        .replace("@DOOR_FLAG_REWRITES@", flag(flag_rewrites))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_placeholder_is_filled_and_the_script_fails_closed() {
        let script = render_pre_receive_hook(256, 1024, true, false);
        assert!(script.starts_with("#!/bin/sh\n"));
        assert!(!script.contains("@DOOR_"), "a placeholder was left");
        assert!(script.contains(BLOB_TOO_LARGE));
        assert!(script.trim_end().ends_with("exit 1"), "a door that cannot answer refuses the push");
    }
}
