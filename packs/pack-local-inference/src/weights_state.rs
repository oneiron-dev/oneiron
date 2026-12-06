// PORTED FROM crates/oneiron-server/src/model_artifacts/install.rs (lines 198-216 the install's order, 499-530
// `stage`, 691-712 `check`) @ fc850abbb26; REWRITE of the life of `local.weights` (brief section 3, the design's
// part 4)
//! THE HASH AND THE STATE. A row of `local.weights` is `Wanted`, `Present` or `Failed`. A file counts as checked
//! only when its length AND its SHA-256 are the pin's (the length first: the old `check`); a file that does not
//! check ends the row `Failed` with `local.hash_mismatch` naming that file, and nothing of the pin is loaded. The
//! row is `Present` only when EVERY pinned file was checked, in the pin's order, in ONE run of the fetch: a fetch
//! cut by a close starts again and checks every file from its first byte (the old record went in last; a list of
//! checked files from a cut run is trusted for nothing). A want of a pin that is present changes nothing; a want
//! of a wanted one arms its fetch again; a want of a failed one wants it again. A drop removes the row; a want and
//! one fetch bring the same hashes back (the key is the pin's digest).
//! Not kept: the stamps of verified files and the reuse of an installed directory without hashing (a cache: none;
//! the organ hashes at each fetch), the quarantine of a mismatched install (the organ's files), the token.

use crate::checkpoint_files::check_checkpoint_content;
use crate::forms::{LicenceYes, ModelPin, WeightsRow, WeightsState};
use crate::weights_pin::sha256_bytes;
use crate::words;

/// A new row for a checked pin, wanted, with the yes that took it (to the id its card showed) or none needed.
pub fn wanted(pin: ModelPin, pin_digest: String, licence_yes: Option<LicenceYes>) -> WeightsRow {
    WeightsRow { pin, pin_digest, licence_yes, state: WeightsState::Wanted, checked: Vec::new() }
}

/// What a want does to the row that stands. `None` back: the want changes nothing and arms nothing (present). A
/// wanted row is handed back as it is, to be armed again (arming again replaces the time: a fetch whose arming was
/// lost is never stuck); a failed one is wanted again from the first file.
pub fn want_again(row: &WeightsRow) -> Option<WeightsRow> {
    match row.state {
        WeightsState::Present => None,
        WeightsState::Wanted => Some(row.clone()),
        WeightsState::Failed { .. } => Some(WeightsRow { state: WeightsState::Wanted, checked: Vec::new(), ..row.clone() }),
    }
}

/// One run of the fetch. Only [`fetch_begins`] makes one, and it clears what a cut run checked; [`file_held`] takes a
/// run, never a row read back from storage, so no `checked` list a run did not clear itself makes a row present.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchRun(WeightsRow);

impl std::ops::Deref for FetchRun {
    type Target = WeightsRow;
    /// The row as this run leaves it, to be put after each file.
    fn deref(&self) -> &WeightsRow {
        &self.0
    }
}

impl FetchRun {
    /// The row as this run leaves it.
    pub fn row(&self) -> &WeightsRow {
        &self.0
    }
}

/// The start of one run of the fetch: nothing a cut run checked is trusted.
pub fn fetch_begins(row: &WeightsRow) -> FetchRun {
    FetchRun(WeightsRow { state: WeightsState::Wanted, checked: Vec::new(), ..row.clone() })
}

/// The next file this run must check (the pin's order), or None when every file is checked.
pub fn next_file(row: &WeightsRow) -> Option<&crate::forms::PinnedFile> {
    row.pin.files.get(row.checked.len())
}

/// One file held at `held_len` bytes whose SHA-256 the spine computed as `held_sha256`. The file must be the next
/// one of the pin; a match adds it to the checked list (and makes the row `Present` when it was the last), a
/// mismatch ends the row `Failed` with `local.hash_mismatch` and that file's path.
pub fn file_held(run: &FetchRun, path: &str, held_len: u64, held_sha256: &[u8; 32]) -> FetchRun {
    let row = &run.0;
    // Only a run that began (`fetch_begins`) and has not failed checks files: a failed or present row is left as it
    // is, so no hold after a mismatch can make it present.
    if row.state != WeightsState::Wanted {
        return run.clone();
    }
    let mut next = row.clone();
    let failed = |file: &str| WeightsState::Failed { word: words::HASH_MISMATCH.as_str().to_string(), file: Some(file.to_string()) };
    let Some(file) = next_file(row).filter(|file| file.path == path) else {
        // A file out of order or not of the pin is not the pinned file.
        next.state = failed(path);
        next.checked.clear();
        return FetchRun(next);
    };
    let pinned = sha256_bytes(&file.sha256);
    match pinned.map(|pinned| check_checkpoint_content(held_len, held_sha256, file.bytes, &pinned)) {
        Some(Ok(())) => {
            next.checked.push(file.path.clone());
            if next.checked.len() == next.pin.files.len() {
                next.state = WeightsState::Present;
            }
        }
        _ => {
            next.state = failed(path);
            next.checked.clear();
        }
    }
    FetchRun(next)
}

/// Whether the organ may load the weights of this row: present, and every file of the pin checked in order.
pub fn loadable(row: &WeightsRow) -> bool {
    row.state == WeightsState::Present && row.checked.len() == row.pin.files.len() && row.checked.iter().zip(&row.pin.files).all(|(checked, file)| *checked == file.path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weights_pin::tests::{DIGEST_A, DIGEST_B, pin};
    use proptest::prelude::*;

    fn digest(hex: &str) -> [u8; 32] {
        sha256_bytes(hex).unwrap()
    }

    fn fetched_whole(run: &FetchRun) -> FetchRun {
        let row = file_held(run, "LICENSE", 11, &digest(DIGEST_A));
        file_held(&row, "model.safetensors", 1024, &digest(DIGEST_B))
    }

    #[test]
    fn every_hash_matches_and_the_state_is_present() {
        let row = fetched_whole(&fetch_begins(&wanted(pin(), "d".into(), None)));
        assert_eq!(row.state, WeightsState::Present);
        assert!(loadable(&row));
    }

    #[test]
    fn a_wrong_byte_ends_in_hash_mismatch_and_nothing_is_loaded() {
        let row = file_held(&fetch_begins(&wanted(pin(), "d".into(), None)), "LICENSE", 11, &digest(DIGEST_A));
        let row = file_held(&row, "model.safetensors", 1024, &digest(DIGEST_A));
        assert_eq!(row.state, WeightsState::Failed { word: "local.hash_mismatch".into(), file: Some("model.safetensors".into()) });
        assert!(!loadable(&row));
        // The length is checked as well: the right digest at another length is no match.
        let row = file_held(&fetch_begins(&wanted(pin(), "d".into(), None)), "LICENSE", 12, &digest(DIGEST_A));
        assert!(matches!(row.state, WeightsState::Failed { .. }));
    }

    #[test]
    fn a_new_fetch_run_after_a_cut_one_checks_every_file_again_from_the_first() {
        let half = file_held(&fetch_begins(&wanted(pin(), "d".into(), None)), "LICENSE", 11, &digest(DIGEST_A));
        assert_eq!(half.state, WeightsState::Wanted);
        assert!(!loadable(&half), "half of the pin is not loaded");
        let again = fetch_begins(&half);
        assert_eq!(next_file(&again).map(|f| f.path.as_str()), Some("LICENSE"));
        // The second file alone does not make it present: the first is asked again.
        assert!(matches!(file_held(&again, "model.safetensors", 1024, &digest(DIGEST_B)).state, WeightsState::Failed { .. }));
        assert!(loadable(&fetched_whole(&again)));
    }

    #[test]
    fn no_hold_after_a_mismatch_makes_the_row_present() {
        let failed = file_held(&fetch_begins(&wanted(pin(), "d".into(), None)), "LICENSE", 11, &[0u8; 32]);
        assert!(matches!(failed.state, WeightsState::Failed { .. }));
        let after = file_held(&file_held(&failed, "LICENSE", 11, &digest(DIGEST_A)), "model.safetensors", 1024, &digest(DIGEST_B));
        assert_eq!(after, failed);
        assert!(!loadable(&after));
    }

    #[test]
    fn a_want_of_a_failed_or_wanted_pin_arms_it_again_and_of_a_present_one_changes_nothing() {
        let failed = file_held(&fetch_begins(&wanted(pin(), "d".into(), None)), "LICENSE", 1, &digest(DIGEST_A));
        assert_eq!(want_again(&failed).map(|r| r.state), Some(WeightsState::Wanted));
        assert_eq!(want_again(&fetched_whole(&fetch_begins(&wanted(pin(), "d".into(), None)))), None);
        let still_wanted = wanted(pin(), "d".into(), None);
        assert_eq!(want_again(&still_wanted), Some(still_wanted.clone()), "a wanted row is armed again, never stuck");
    }

    #[test]
    fn a_checked_list_read_back_from_a_cut_run_makes_nothing_present() {
        let stored = WeightsRow { checked: vec!["LICENSE".into()], ..wanted(pin(), "d".into(), None) };
        // The one door from a stored row to a held file is a new run: the second file alone is out of order.
        let held = file_held(&fetch_begins(&stored), "model.safetensors", 1024, &digest(DIGEST_B));
        assert_ne!(held.state, WeightsState::Present);
        assert!(!loadable(&held));
    }

    proptest! {
        /// Present only after every file matched: any sequence of holds ends present exactly when it was the pin's
        /// files in order with their lengths and digests, and present is never reached past a mismatch.
        #[test]
        fn present_only_when_every_file_matched_in_order(holds in proptest::collection::vec((0usize..3, 0u64..2, any::<bool>()), 0..6)) {
            let pins = pin();
            let mut row = fetch_begins(&wanted(pins.clone(), "d".into(), None));
            let mut clean = true;
            for (index, (which, len_off, right_digest)) in holds.iter().enumerate() {
                if row.state != WeightsState::Wanted { break; }
                let (path, len, hex) = match which {
                    0 => ("LICENSE", 11, DIGEST_A),
                    1 => ("model.safetensors", 1024, DIGEST_B),
                    _ => ("stray.bin", 1, DIGEST_A),
                };
                let good = *which < 2 && *which == index && *len_off == 0 && *right_digest;
                clean &= good;
                let held = if *right_digest { digest(hex) } else { [0u8; 32] };
                row = file_held(&row, path, len + len_off, &held);
            }
            prop_assert_eq!(loadable(&row), row.state == WeightsState::Present);
            if row.state == WeightsState::Present { prop_assert!(clean); }
        }
    }
}
