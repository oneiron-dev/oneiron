// REWRITE of crates/oneiron-server/src/embedder/local/mod.rs and crates/oneiron-server/src/oneironer/mod.rs (the
// entry of the local models; brief section 3, REWRITE row; the design's part 4)
//! THE ORGAN'S ENTRIES, as values in and values out: what each verb of the pack decides, compiled in isolation.
//! NEEDS[G32]: the organ host calls none of them yet (the Gate calls no organ body), so no verb of the pack runs in a
//! vault. NEEDS[G81]: the want arms the fetch job for its pin. NEEDS[G26]: the fetch's GET and its answer.
//! NEEDS[G67] and NEEDS[G3]: the files the organ holds by hash. The pin's digest is the core's fingerprint of
//! [`pin_stored_bytes`], handed in: hashing is one place.

use crate::forms::slot::{Failure, FailureClass, ModelHere, SlotAnswer, SlotRequest};
use crate::forms::{ModelPin, WantAsked, WeightsNamed, WeightsRow, WeightsStatus};
use crate::slot_failure::{may_serve, unserved_answer};
use crate::weights_licence::{LicenceAnswer, admit_want};
use crate::weights_pin::{PinRefusal, check_pin, fetch_path};
use crate::weights_state::{fetch_begins, next_file, want_again, wanted};

/// The stored form of a pin, the bytes the core fingerprints into the row's key.
pub fn pin_stored_bytes(pin: &ModelPin) -> Vec<u8> {
    postcard::to_allocvec(pin).expect("a pin encodes: plain data")
}

/// What `local.weights.want` decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WantOutcome {
    /// Put this row and arm the fetch job for its key (`arm_fetch`), or leave the standing row as it is.
    Taken { row: WeightsRow, arm_fetch: bool },
    /// Answer `local.licence_shown` with this line: nothing written, nothing armed.
    LicenceShown { line: String },
    /// Answer `local.pin_refused`.
    PinRefused(PinRefusal),
}

/// `local.weights.want`: the pin is checked, the licence line shown where a yes is needed, the row put Wanted and the
/// fetch armed; a pin present changes nothing; one already wanted is armed again; a failed one is wanted again.
pub fn want(asked: &WantAsked, standing: Option<&WeightsRow>, pin_digest: String, noncommercial_without_yes: bool) -> WantOutcome {
    if let Err(refusal) = check_pin(&asked.pin) {
        return WantOutcome::PinRefused(refusal);
    }
    let shown = match admit_want(&asked.pin.model, &asked.pin.licence, noncommercial_without_yes, asked.licence_yes) {
        LicenceAnswer::ShowFirst { line } => return WantOutcome::LicenceShown { line },
        LicenceAnswer::Taken { yes_given, .. } => yes_given,
    };
    match standing {
        Some(row) => match want_again(row) {
            Some(row) => WantOutcome::Taken { row: WeightsRow { licence_shown: row.licence_shown || shown, ..row }, arm_fetch: true },
            None => WantOutcome::Taken { row: row.clone(), arm_fetch: false },
        },
        None => WantOutcome::Taken { row: wanted(asked.pin.clone(), pin_digest, shown), arm_fetch: true },
    }
}

/// One step of the fetch job: the file to GET next (its request path) or `Done`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchStep {
    Get { path: String, request_path: String },
    Done,
}

/// The fetch job's first step on a row: every file from the first.
pub fn fetch_starts(row: &WeightsRow) -> (WeightsRow, FetchStep) {
    let row = fetch_begins(row);
    let step = fetch_next(&row);
    (row, step)
}

/// The next step after a file was held (`weights_state::file_held`): the next pinned file, or Done (present or
/// failed: nothing more is asked).
pub fn fetch_next(row: &WeightsRow) -> FetchStep {
    if matches!(row.state, crate::forms::WeightsState::Failed { .. }) {
        return FetchStep::Done;
    }
    match next_file(row).and_then(|file| fetch_path(&row.pin, &file.path).map(|request_path| (file.path.clone(), request_path))) {
        Some((path, request_path)) => FetchStep::Get { path, request_path },
        None => FetchStep::Done,
    }
}

/// `local.weights.drop`: the row's key to delete (its files are freed by the organ) or None when no row stands.
pub fn drop_row(standing: Option<&WeightsRow>) -> Option<WeightsNamed> {
    standing.map(|row| WeightsNamed { pin_digest: row.pin_digest.clone(), state: row.state.clone() })
}

/// `local.status`: every row of this machine, in key order.
pub fn status(rows: &[WeightsRow]) -> WeightsStatus {
    let mut rows: Vec<WeightsNamed> = rows.iter().map(|row| WeightsNamed { pin_digest: row.pin_digest.clone(), state: row.state.clone() }).collect();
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
    use crate::forms::WeightsState;
    use crate::forms::slot::SlotRequestOnRoute;
    use crate::slot_failure::tests::request;
    use crate::weights_pin::sha256_bytes;
    use crate::weights_pin::tests::pin;
    use crate::weights_state::{file_held, loadable};
    use proptest::prelude::*;

    fn asked(yes: bool) -> WantAsked {
        WantAsked { pin: pin(), licence_yes: yes }
    }

    /// Runs the fetch of `row` with the pinned bytes' digests (what the organ would hold), file by file.
    fn fetch_whole(row: &WeightsRow) -> WeightsRow {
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
        assert_eq!(want(&bad, None, "k".into(), false), WantOutcome::PinRefused(PinRefusal::RevisionNotACommit));
        let mut gated = asked(false);
        gated.pin.licence.id = "cc-by-nc-4.0".into();
        assert!(matches!(want(&gated, None, "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("cc-by-nc-4.0")));
        gated.licence_yes = true;
        assert!(matches!(want(&gated, None, "k".into(), false), WantOutcome::Taken { row, arm_fetch: true } if row.licence_shown && row.state == WeightsState::Wanted));
    }

    #[test]
    fn the_fetch_asks_only_pinned_paths_in_order_and_ends_present() {
        let WantOutcome::Taken { row, .. } = want(&asked(false), None, "k".into(), false) else { panic!() };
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

    proptest! {
        /// Data with no copy: a drop and a want and one fetch bring the same key and the same hashes back.
        #[test]
        fn a_drop_then_a_want_and_one_fetch_bring_the_same_hashes_back(digest_seed: u8) {
            let key = format!("{digest_seed:02x}");
            let WantOutcome::Taken { row, .. } = want(&asked(false), None, key.clone(), false) else { panic!() };
            let present = fetch_whole(&row);
            let dropped = drop_row(Some(&present)).unwrap();
            prop_assert_eq!(&dropped.pin_digest, &key);
            let WantOutcome::Taken { row: again, arm_fetch } = want(&asked(false), None, key.clone(), false) else { panic!() };
            prop_assert!(arm_fetch);
            let back = fetch_whole(&again);
            prop_assert_eq!(&back.pin, &present.pin);
            prop_assert_eq!(&back.checked, &present.checked);
            prop_assert_eq!(back.pin_digest, key);
            prop_assert_eq!(pin_stored_bytes(&back.pin), pin_stored_bytes(&present.pin));
        }

        /// A wrong byte in any one file ends the run failed at that file, and nothing more is asked.
        #[test]
        fn a_wrong_byte_anywhere_ends_failed_and_asks_nothing_more(wrong in 0usize..2, flip in 0usize..32) {
            let WantOutcome::Taken { row, .. } = want(&asked(false), None, "k".into(), false) else { panic!() };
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
            prop_assert_eq!(row.state, WeightsState::Failed { word: "local.hash_mismatch".into(), file: Some(failed_file) });
            prop_assert_eq!(index, wrong + 1);
        }
    }
}
