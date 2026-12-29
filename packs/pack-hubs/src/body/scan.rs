//! Signals by hash: `hubs.scan`, `hubs.signals`, and the entry that fills `hubs.scanner` with the static pass.
//! Old rules: a scanner's word is a signal and holds no take; of two words of one scanner the newer scan stands; a
//! stamp from the future is clamped (`signal`); the advisory service is asked by dependency name and version
//! only, and a lookup that failed keeps an unknown, partial signal, never a clean one (`advisory`).

use super::package::{bounds, checked_package, files_of, package_shown};
use super::{
    HubsBody, bound, cap, done, draft, encode, exactly, invalid, key_of_this_act, own_rows,
    signal_prefix, stored, under_hash,
};
use crate::advisory::{ADVISORY_PROVIDER, DependencyCoordinate, advisory_outcome, advisory_request_bodies, dependency_inventory, read_advisory_answer};
use crate::declaration::defaults;
use crate::forms::{PackageArgs, PackageFile, PackageOfRef, ScanRequest, Scanned, Signal, SignalRow};
use crate::ref_policy::check_content_hash_hex;
use crate::signal::{ScanCompleteness, SignalReceipt, SignalStanding, check_provider, receipt_for_keeping, standing_after, static_input_digest};
use crate::skill_archive::PackageBounds;
use crate::static_scan::{
    DeclaredSurface, STATIC_PACK_SCAN_PROVIDER, STATIC_SCAN_PROVIDER, ScanBudget,
    parse_declared_surface, static_pack_scan, static_skill_scan,
};
use crate::{ADVISORY_HOST, ADVISORY_PATH, PACK, keys, kinds, ports, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, CoreCalls, FarAnswer, PortCall, RequestFrame};

/// The record of a skill package: the file the static pass reads as the skill's own text.
pub(super) const SKILL_RECORD: &str = "SKILL.md";
/// The kind of a skill package; any other kind is scanned as a pack/definition tree.
pub(super) const KIND_SKILL: Name = Name::new("skills.skill");

/// The static-pass provider selected for `kind`.
pub(super) fn static_provider(kind: &Name) -> &'static str {
    if *kind == KIND_SKILL {
        STATIC_SCAN_PROVIDER
    } else {
        STATIC_PACK_SCAN_PROVIDER
    }
}

/// The act's moment in seconds since 1 January 1970: the unit of a signal's scan time.
pub(super) fn seconds(cx: &ActContext) -> u64 {
    cx.at.0 / 1000
}

/// The digest of what the static pass read: every path and every content, each a part of its own.
pub(super) fn input_digest(files: &[PackageFile]) -> String {
    let parts: Vec<&[u8]> = files.iter().flat_map(|file| [file.path.as_bytes(), file.content.as_slice()]).collect();
    static_input_digest(&parts)
}

/// The static pass over a package's files, backed by `core.first_secret_pattern` (fail closed on error).
/// Skills (`skills.skill`) parse their declared surface from `SKILL.md` and run `static_skill_scan`;
/// other kinds run `static_pack_scan`. Completeness is `Complete` when the static pass and core secret
/// detector ran cleanly, and `Partial` only when incomplete or the detector errored.
pub(crate) fn static_receipt(
    core: &dyn CoreCalls,
    kind: &Name,
    files: &[PackageFile],
    bounds: &PackageBounds,
    scanned_at: u64,
) -> SignalReceipt {
    let contents: Vec<&[u8]> = files.iter().map(|file| file.content.as_slice()).collect();
    let detector_failed = std::cell::Cell::new(false);
    let carries_credential = |bytes: &[u8]| match core.first_secret_pattern(bytes) {
        Ok(Some(_)) => true,
        Ok(None) => false,
        Err(_) => {
            detector_failed.set(true);
            true
        }
    };
    let budget = ScanBudget {
        file_max_bytes: bounds.file_max_bytes,
        package_max_bytes: bounds.max_bytes,
    };
    let mut receipt = if *kind == KIND_SKILL {
        match files.iter().find(|file| file.path == SKILL_RECORD) {
            Some(record) => {
                let surface = parse_declared_surface(&record.content);
                static_skill_scan(
                    &contents,
                    &record.content,
                    surface,
                    budget,
                    scanned_at,
                    carries_credential,
                )
            }
            None => {
                let mut r = static_skill_scan(
                    &contents,
                    &[],
                    DeclaredSurface::default(),
                    budget,
                    scanned_at,
                    carries_credential,
                );
                r.completeness = ScanCompleteness::Partial;
                r
            }
        }
    } else {
        static_pack_scan(&contents, scanned_at, carries_credential)
    };
    if detector_failed.get() {
        receipt.completeness = ScanCompleteness::Partial;
    }
    receipt.static_input_digest = Some(input_digest(files));
    receipt
}

/// The signals that stand for a hash, as the call may see them: one row per scanner.
pub(super) fn standing(view: &dyn View, cx: &ActContext, content_hash: &str) -> Vec<SignalRow> {
    own_rows(view, cx, &kinds::SIGNAL, &under_hash(content_hash)).iter().filter_map(|(_, row)| stored(row).ok()).collect()
}

/// Keeps a scanner's receipt for a hash by the old rules: a stamp further in the future than
/// `hubs.signal.future_skew_seconds` is clamped to the act's moment and the declared stamp kept beside it; the
/// newer scan of the same scanner stands, and a tie goes to the later call. The row lands at `place`, the place of
/// the package it is about. Answers the row when the new one stands.
pub(super) fn keep(view: &dyn View, cx: &ActContext, place: Place, content_hash: &str, receipt: SignalReceipt, advisory_ids: Vec<String>, batch: Batch) -> Result<(Batch, Option<SignalRow>), Refusal> {
    check_provider(&receipt.provider).map_err(invalid)?;
    let skew = bound(cx, &keys::SIGNAL_FUTURE_SKEW_SECONDS, defaults::SIGNAL_FUTURE_SKEW_SECONDS) as u64;
    let receipt = receipt_for_keeping(receipt, seconds(cx), skew);
    let prefix = signal_prefix(content_hash, &receipt.provider);
    let earlier = own_rows(view, cx, &kinds::SIGNAL, &prefix);
    let earlier_at: Vec<u64> = earlier.iter().filter_map(|(_, row)| stored::<SignalRow>(row).ok()).map(|row| row.signal.scanned_at).collect();
    match standing_after(&earlier_at, receipt.scanned_at) {
        SignalStanding::EarlierStands { .. } => Ok((batch, None)),
        // The new word stands at a key of this act, and the scanner's earlier rows go: one row per scanner.
        SignalStanding::NewStands { .. } => {
            let row = SignalRow::of(receipt, advisory_ids);
            let key = key_of_this_act(kinds::SIGNAL, &prefix, cx);
            let batch = earlier.into_iter().filter(|(earlier_key, _)| *earlier_key != key).fold(batch.put(draft(key.clone(), kinds::SIGNAL, place, &row)?), |batch, (earlier_key, _)| batch.delete(earlier_key));
            Ok((batch, Some(row)))
        }
    }
}

/// The advisory lookup, one request per batch of coordinates. A refusal of the Gate before the FIRST request (the
/// route is closed, the request is not declared) refuses the act: nothing has left. A refusal at a later batch
/// comes after the earlier ones left: like an answer of the service that does not read, it is the lookup's
/// failure, which the outcome keeps as an unknown, partial signal; the act is not refused and says what it knows.
pub(crate) fn advisory_lookups(core: &dyn CoreCalls, coordinates: &[DependencyCoordinate], batch: usize, max_bytes: usize) -> Result<Result<Vec<Vec<String>>, &'static str>, Refusal> {
    let bodies = match advisory_request_bodies(coordinates, batch) {
        Ok(bodies) => bodies,
        Err(why) => return Ok(Err(why)),
    };
    let mut lists = Vec::new();
    for (sent, (body, asked)) in bodies.into_iter().zip(coordinates.chunks(batch)).enumerate() {
        let frame = RequestFrame { host: ADVISORY_HOST.into(), method: "POST".into(), path: ADVISORY_PATH.into(), headers: vec![("content-type".into(), "application/json".into())], body, ..RequestFrame::default() };
        let answer = match core.call_port(&PortCall::new(ports::SCANNER, ports::SCANNER_ADVISORY), &frame.encode(), None).answered() {
            Ok(answer) => answer,
            Err(refusal) if sent == 0 => return Err(refusal),
            Err(_) => return Ok(Err("advisory lookup refused after its first request")),
        };
        let far = FarAnswer::read(&answer).ok_or_else(|| Refusal::new(words::ADVISORY_UNREADABLE, "the advisory lookup's answer does not read as a far answer"))?;
        match read_advisory_answer(far.status, &far.body, asked.len(), max_bytes) {
            Ok(mut found) => lists.append(&mut found),
            Err(why) => return Ok(Err(why)),
        }
    }
    Ok(Ok(lists))
}

impl HubsBody {
    /// `hubs.scan`: the static pass over the package's bytes, and the advisory lookup for the dependencies its
    /// lock files name. The request holds names and versions of dependencies and nothing else of the vault.
    pub(super) fn scan(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: PackageOfRef) -> Result<Answer, Refusal> {
        let (key, package_row, package) = package_shown(view, cx, &args)?;
        let files = files_of(view, core, &key, &package)?;
        let mut providers: std::collections::BTreeSet<String> = standing(view, cx, &args.content_hash).into_iter().map(|row| row.signal.provider).collect();
        let scan_request = ScanRequest {
            kind: package.kind.clone(),
            files: files.clone(),
        };
        let scan_answer = core
            .call_port(
                &PortCall::new(ports::SCANNER, ports::SCANNER_SCAN).filled_by(PACK),
                &encode(&scan_request),
                None,
            )
            .answered()?;
        let signal: Signal = exactly(&scan_answer).ok_or_else(|| {
            Refusal::new(
                words::UNREADABLE,
                "the scanner's answer does not read as a signal",
            )
        })?;
        let receipt = SignalReceipt {
            provider: signal.provider,
            scanned_at: signal.scanned_at,
            verdict: signal.verdict,
            risk: signal.risk,
            completeness: signal.completeness,
            governance: signal.governance,
            scanned_at_declared: None,
            static_input_digest: Some(input_digest(&files)),
        };
        let (mut batch, kept) = keep(
            view,
            cx,
            package_row.place,
            &args.content_hash,
            receipt,
            signal.advisory_ids,
            Batch::new(),
        )?;
        providers.extend(kept.map(|row| row.signal.provider));

        let listed: Vec<(&str, &[u8])> = files.iter().map(|file| (file.path.as_str(), file.content.as_slice())).collect();
        let coordinates = dependency_inventory(&listed).map_err(|why| Refusal::new(words::PACKAGE_INVALID, why))?;
        let answers = if coordinates.is_empty() { None } else { Some(self.advisories(cx, core, &coordinates)?) };
        let kept_before = providers.contains(ADVISORY_PROVIDER);
        let (_, ids, receipt) = advisory_outcome(coordinates.len(), answers, kept_before, seconds(cx));
        if let Some(receipt) = receipt {
            let (with_advisory, kept) = keep(view, cx, package_row.place, &args.content_hash, receipt, ids, batch)?;
            batch = with_advisory;
            providers.extend(kept.map(|row| row.signal.provider));
        }
        done(&Scanned { signals: u32::try_from(providers.len()).unwrap_or(u32::MAX) }, batch)
    }

    /// The advisory lookup under the bounds in force for this act.
    fn advisories(&self, cx: &ActContext, core: &dyn CoreCalls, coordinates: &[DependencyCoordinate]) -> Result<Result<Vec<Vec<String>>, &'static str>, Refusal> {
        advisory_lookups(
            core,
            coordinates,
            bound(
                cx,
                &keys::SCAN_ADVISORY_BATCH,
                defaults::SCAN_ADVISORY_BATCH,
            ),
            cap(cx, &keys::SCAN_ADVISORY_ANSWER_MAX_BYTES),
        )
    }

    /// `hubs.signals`: what scanners said of a hash.
    pub(super) fn signals(&self, cx: &ActContext, view: &dyn View, args: PackageArgs) -> Result<Answer, Refusal> {
        check_content_hash_hex(&args.content_hash).map_err(invalid)?;
        let signals: Vec<Signal> = standing(view, cx, &args.content_hash).into_iter().map(|row| row.signal).collect();
        Ok(Answer { output: encode(&signals), ..Answer::default() })
    }

    /// The entry that fills `hubs.scanner` / `hubs.scanner.scan`: the static pass over the files it is handed,
    /// under the bounds of a package. It names no hub and no hash, keeps nothing and may run twice.
    pub(super) fn static_scan_entry(
        &self,
        cx: &ActContext,
        core: &dyn CoreCalls,
        request: ScanRequest,
    ) -> Result<Answer, Refusal> {
        let bounds = bounds(cx);
        let (files, _) = checked_package(request.files, &bounds)?;
        let signal = SignalRow::of(
            static_receipt(core, &request.kind, &files, &bounds, seconds(cx)),
            Vec::new(),
        )
        .signal;
        Ok(Answer { output: encode(&signal), ..Answer::default() })
    }
}
