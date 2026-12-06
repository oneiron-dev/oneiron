// REWRITE of crates/oneiron-server/src/embedder/local/mod.rs and crates/oneiron-server/src/oneironer/mod.rs (the
// entry of the local models; brief section 3, REWRITE row; the design's part 4)
//! THE ORGAN'S ENTRIES, as values in and values out: what each verb of the pack decides, compiled in isolation.
//! NEEDS[G32]: the organ host calls none of them yet (the Gate calls no organ body), so no verb of the pack runs in a
//! vault. NEEDS[G81]: the want arms the fetch job for its pin. NEEDS[G26]: the fetch's GET and its answer.
//! NEEDS[G67] and NEEDS[G3]: the files the organ holds by hash. The pin's digest is the core's fingerprint of
//! [`pin_stored_bytes`], handed in: hashing is one place.

use crate::forms::slot::{Failure, FailureClass, ModelHere, SlotAnswer, SlotRequest};
use crate::forms::{ModelPin, WantAsked, WeightsNamed, WeightsRow, WeightsState, WeightsStatus};
use crate::slot_failure::{may_serve, unserved_answer};
use crate::weights_licence::{LicenceAnswer, admit_want, card_licence};
use crate::weights_pin::{PinRefusal, check_pin, fetch_path};
use crate::weights_state::{FetchRun, fetch_begins, next_file, want_again, wanted};

/// The stored form of a pin, the bytes the core fingerprints into the row's key.
pub fn pin_stored_bytes(pin: &ModelPin) -> Vec<u8> {
    postcard::to_allocvec(pin).expect("a pin encodes: plain data")
}

/// What `local.weights.want` decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WantOutcome {
    /// Put this row and arm the fetch job for its key. Its undo, `local.weights.drop`, removes a row that holds no
    /// present weights: a new one, or one wanted or failed before.
    Taken { row: WeightsRow },
    /// The weights are present already: nothing is written and nothing armed, so there is nothing to undo.
    Unchanged(WeightsNamed),
    /// Answer `local.licence_shown` with this line: nothing written, nothing armed.
    LicenceShown { line: String },
    /// Answer `local.pin_refused`.
    PinRefused(PinRefusal),
}

fn named(row: &WeightsRow) -> WeightsNamed {
    WeightsNamed { pin_digest: row.pin_digest.clone(), state: row.state.clone() }
}

/// `local.weights.want`: the pin is checked; a row of its key must hold the same pin and no other pin of its model
/// may stand among `rows` (this machine's rows); present weights change nothing; the licence is the one `card` (the
/// model card the spine fetched at `weights_pin::card_path`) declares, its line shown where a yes is needed; then
/// the row is put Wanted (a failed one wanted again, a wanted one armed again) and the fetch armed.
pub fn want(asked: &WantAsked, card: &[u8], rows: &[WeightsRow], pin_digest: String, noncommercial_without_yes: bool) -> WantOutcome {
    if let Err(refusal) = check_pin(&asked.pin) {
        return WantOutcome::PinRefused(refusal);
    }
    let standing = rows.iter().find(|row| row.pin_digest == pin_digest);
    if standing.is_some_and(|row| row.pin != asked.pin) {
        return WantOutcome::PinRefused(PinRefusal::NotTheStandingPin);
    }
    if rows.iter().any(|row| row.pin.model == asked.pin.model && row.pin_digest != pin_digest) {
        return WantOutcome::PinRefused(PinRefusal::ModelPinnedOtherwise);
    }
    if let Some(row) = standing.filter(|row| row.state == WeightsState::Present) {
        return WantOutcome::Unchanged(named(row));
    }
    let shown = match admit_want(&asked.pin.model, card_licence(card).as_deref(), &asked.pin.licence, noncommercial_without_yes, asked.licence_yes) {
        LicenceAnswer::ShowFirst { line } => return WantOutcome::LicenceShown { line },
        LicenceAnswer::Taken { yes_given, .. } => yes_given,
    };
    let row = match standing.and_then(want_again) {
        Some(row) => WeightsRow { licence_shown: row.licence_shown || shown, ..row },
        None => wanted(asked.pin.clone(), pin_digest, shown),
    };
    WantOutcome::Taken { row }
}

/// One step of the fetch job: the file to GET next (its request path) or `Done`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchStep {
    Get { path: String, request_path: String },
    Done,
}

/// The fetch job's first step on a row: a new run, every file from the first.
pub fn fetch_starts(row: &WeightsRow) -> (FetchRun, FetchStep) {
    let row = fetch_begins(row);
    let step = fetch_next(&row);
    (row, step)
}

/// The next step of a run after a file was held (`weights_state::file_held`): the next pinned file, or Done (present
/// or failed: nothing more is asked). It reads a run, never a stored row: a stored `checked` list plans nothing.
pub fn fetch_next(row: &FetchRun) -> FetchStep {
    if matches!(row.state, WeightsState::Failed { .. }) {
        return FetchStep::Done;
    }
    match next_file(row).and_then(|file| fetch_path(&row.pin, &file.path).map(|request_path| (file.path.clone(), request_path))) {
        Some((path, request_path)) => FetchStep::Get { path, request_path },
        None => FetchStep::Done,
    }
}

/// `local.weights.drop`: the row to delete (its files are freed by the organ), or None when no row stands. The
/// answer is the want that brings it back, the input of drop's undo: the pin it dropped, and the yes given to its
/// licence line when one was.
pub fn drop_row(standing: Option<&WeightsRow>) -> Option<WantAsked> {
    standing.map(|row| WantAsked { pin: row.pin.clone(), licence_yes: row.licence_shown })
}

/// `local.status`: every row of this machine, in key order.
pub fn status(rows: &[WeightsRow]) -> WeightsStatus {
    let mut rows: Vec<WeightsNamed> = rows.iter().map(named).collect();
    rows.sort_by(|a, b| a.pin_digest.cmp(&b.pin_digest));
    WeightsStatus { rows }
}

/// `serve`'s first half: the request read and judged servable here, or the failure that answers it. The request is
/// read as `SlotRequest`, the head of `SlotRequestOnRoute` (the route's name after it is not needed here), so a walk
/// that hands either is read alike. An unreadable request ends the call (`InvalidRequest`); nothing was done.
pub fn serve_admits(request: &[u8], here: &[ModelHere]) -> Result<SlotRequest, SlotAnswer> {
    let Ok((asked, _route_name)) = postcard::take_from_bytes::<SlotRequest>(request) else {
        let failure = Failure { class: FailureClass::InvalidRequest, retry_after_secs: None, resets_at: Vec::new(), spent: None, detail: "local.request_unreadable".into() };
        return Err(SlotAnswer::Failed(failure));
    };
    may_serve(&asked, here).map(|()| asked).map_err(unserved_answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::slot::SlotRequestOnRoute;
    use crate::slot_failure::tests::request;
    use crate::weights_pin::sha256_bytes;
    use crate::weights_pin::tests::pin;
    use crate::weights_state::{FetchRun, file_held, loadable};
    use proptest::prelude::*;

    fn asked(yes: bool) -> WantAsked {
        WantAsked { pin: pin(), licence_yes: yes }
    }

    /// The model card at the pinned commit, declaring a permissive licence.
    const CARD: &[u8] = b"---\nlicense: apache-2.0\n---\n# example-embed\n";

    /// Runs the fetch of `row` with the pinned bytes' digests (what the organ would hold), file by file.
    fn fetch_whole(row: &WeightsRow) -> FetchRun {
        let (mut row, mut step) = fetch_starts(row);
        while let FetchStep::Get { path, .. } = step {
            let file = row.pin.files.iter().find(|f| f.path == path).unwrap().clone();
            row = file_held(&row, &path, file.bytes, &sha256_bytes(&file.sha256).unwrap());
            step = fetch_next(&row);
        }
        row
    }

    #[test]
    fn want_checks_the_pin_then_the_licence_then_arms_the_fetch() {
        let mut bad = asked(false);
        bad.pin.source.revision = "main".into();
        assert_eq!(want(&bad, CARD, &[], "k".into(), false), WantOutcome::PinRefused(PinRefusal::RevisionNotACommit));
        let mut gated = asked(false);
        gated.pin.licence.id = "cc-by-nc-4.0".into();
        assert!(matches!(want(&gated, CARD_NONCOMMERCIAL, &[], "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("cc-by-nc-4.0")));
        gated.licence_yes = true;
        assert!(matches!(want(&gated, CARD_NONCOMMERCIAL, &[], "k".into(), false), WantOutcome::Taken { row } if row.licence_shown && row.state == WeightsState::Wanted));
    }

    #[test]
    fn the_fetch_asks_only_pinned_paths_in_order_and_ends_present() {
        let WantOutcome::Taken { row } = want(&asked(false), CARD, &[], "k".into(), false) else { panic!() };
        let (_, first) = fetch_starts(&row);
        assert_eq!(first, FetchStep::Get { path: "LICENSE".into(), request_path: format!("/example-org/example-embed/resolve/{}/LICENSE", "a".repeat(40)) });
        let present = fetch_whole(&row);
        assert!(loadable(&present));
        assert_eq!(fetch_next(&present), FetchStep::Done);
    }

    #[test]
    fn a_request_on_a_loopback_route_is_answered_and_handed_on() {
        let here = [ModelHere { model: "example-embed".into(), ready: true, kinds: vec![crate::forms::slot::CallKind::Embed] }];
        let on_route = SlotRequestOnRoute { request: request(crate::forms::slot::CallKind::Embed, "example-embed", Some("127.0.0.1")), route_name: "model.route.x".into() };
        let answer = serve_admits(&postcard::to_allocvec(&on_route).unwrap(), &here).unwrap_err();
        assert!(matches!(answer, SlotAnswer::Failed(Failure { class: FailureClass::RouteRefused, .. })));
        assert!(matches!(serve_admits(b"\xff\xff", &here), Err(SlotAnswer::Failed(Failure { class: FailureClass::InvalidRequest, .. }))));
    }

    #[test]
    fn a_stored_checked_list_plans_no_later_file_a_run_starts_at_the_first() {
        let WantOutcome::Taken { row } = want(&asked(false), CARD, &[], "k".into(), false) else { panic!() };
        let stored = WeightsRow { checked: vec!["LICENSE".into()], ..row };
        // `fetch_next` reads a run, and a run starts only through `fetch_starts`: the first file again.
        let (run, step) = fetch_starts(&stored);
        assert!(matches!(&step, FetchStep::Get { path, .. } if path == "LICENSE"));
        assert_eq!(fetch_next(&run), step);
    }

    #[test]
    fn a_want_whose_pin_is_not_the_standing_rows_is_refused() {
        let WantOutcome::Taken { row: standing } = want(&asked(false), CARD, &[], "k".into(), false) else { panic!() };
        let mut other = asked(false);
        other.pin.files[1].sha256 = "c".repeat(64);
        assert_eq!(want(&other, CARD, &[standing], "k".into(), false), WantOutcome::PinRefused(PinRefusal::NotTheStandingPin));
    }

    #[test]
    fn a_want_of_present_weights_changes_nothing_and_is_no_undoable_write() {
        let WantOutcome::Taken { row } = want(&asked(false), CARD, &[], "k".into(), false) else { panic!() };
        let present = fetch_whole(&row);
        let unchanged = WeightsNamed { pin_digest: "k".into(), state: WeightsState::Present };
        assert_eq!(want(&asked(false), CARD, &[present.row().clone()], "k".into(), false), WantOutcome::Unchanged(unchanged));
    }

    /// The model card at the pinned commit, declaring a non-commercial licence.
    const CARD_NONCOMMERCIAL: &[u8] = b"---\nlicense: cc-by-nc-4.0\n---\n# example-embed\n";

    #[test]
    fn the_licence_is_the_cards_at_the_pinned_commit_never_the_id_the_caller_typed() {
        let mut typed = asked(false);
        typed.pin.licence.id = "mit".into();
        assert!(matches!(want(&typed, CARD_NONCOMMERCIAL, &[], "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("cc-by-nc-4.0")));
        assert!(matches!(want(&typed, b"# a card with no front matter\n", &[], "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("none named")));
        typed.licence_yes = true;
        assert!(matches!(want(&typed, CARD_NONCOMMERCIAL, &[], "k".into(), false), WantOutcome::Taken { row } if row.licence_shown));
    }

    #[test]
    fn a_second_pin_of_one_model_is_refused() {
        let WantOutcome::Taken { row } = want(&asked(false), CARD, &[], "k".into(), false) else { panic!() };
        let mut second = asked(false);
        second.pin.source.revision = "b".repeat(40);
        assert_eq!(want(&second, CARD, &[row], "k2".into(), false), WantOutcome::PinRefused(PinRefusal::ModelPinnedOtherwise));
    }

    proptest! {
        /// Data with no copy: a drop and a want and one fetch bring the same key and the same hashes back.
        #[test]
        fn a_drop_then_a_want_and_one_fetch_bring_the_same_hashes_back(digest_seed: u8) {
            let key = format!("{digest_seed:02x}");
            let WantOutcome::Taken { row } = want(&asked(false), CARD, &[], key.clone(), false) else { panic!() };
            let present = fetch_whole(&row);
            let undo = drop_row(Some(present.row())).unwrap();
            prop_assert_eq!(&undo.pin, &present.pin);
            let WantOutcome::Taken { row: again } = want(&undo, CARD, &[], key.clone(), false) else { panic!() };
            let back = fetch_whole(&again);
            prop_assert_eq!(&back.pin, &present.pin);
            prop_assert_eq!(&back.checked, &present.checked);
            prop_assert_eq!(&back.pin_digest, &key);
            prop_assert_eq!(pin_stored_bytes(&back.pin), pin_stored_bytes(&present.pin));
        }

        /// A wrong byte in any one file ends the run failed at that file, and nothing more is asked.
        #[test]
        fn a_wrong_byte_anywhere_ends_failed_and_asks_nothing_more(wrong in 0usize..2, flip in 0usize..32) {
            let WantOutcome::Taken { row } = want(&asked(false), CARD, &[], "k".into(), false) else { panic!() };
            let (mut row, mut step) = fetch_starts(&row);
            let mut index = 0;
            while let FetchStep::Get { path, .. } = step {
                let file = row.pin.files[index].clone();
                let mut digest = sha256_bytes(&file.sha256).unwrap();
                if index == wrong { digest[flip] ^= 1; }
                row = file_held(&row, &path, file.bytes, &digest);
                step = fetch_next(&row);
                index += 1;
            }
            let failed_file = row.pin.files[wrong].path.clone();
            prop_assert_eq!(row.state.clone(), WeightsState::Failed { word: "local.hash_mismatch".into(), file: Some(failed_file) });
            prop_assert_eq!(index, wrong + 1);
        }
    }
}
