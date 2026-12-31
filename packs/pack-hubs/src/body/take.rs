//! `hubs.take`: a fetched package is handed to the pack that takes its kind, as the caller, at the call's place.
//! The hub gives bytes and no approval: the taker's own rule decides the state. Old rules: the scan before a
//! take is a signal that is shown and holds nothing; the static pass runs again only when the bytes it read
//! changed (FIX 5995); "taken" is kept apart from "seen".

use super::hub_rows::hub_shown;
use super::package::{FreshPackage, bounds, check_pin, checked_package, files_of, package_shown};
use super::scan::{
    SKILL_RECORD, input_digest, keep, seconds, standing, static_provider, static_receipt,
};
use super::{
    HubsBody, done, draft, encode, exactly, invalid, origin_prefix, own_row, own_rows, package_key,
    ref_key, stored,
};
use crate::forms::{
    Fetched, HubTrust, OriginHolder, OriginKept, PackageFile, PackageOfRef, RefRow, ScanCompleteness,
    ScanGovernance, ScanRisk, ScanVerdict, ShippedMemberTake, StaticScan, TakeDone, Taken,
};
use crate::signal::static_scan_is_current;
use crate::{PACK, keys, kinds, ports, receipt_words, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, BoundEnvelope, CoreCalls, HeldAct, PortAnswer, PortCall};

/// A pinned commit take consumes the package row. Its held origin can still show that the
/// commit pin moved, even before the next fetch restores the package bytes.
fn held_pin_changed(view: &dyn View, cx: &ActContext, of: &PackageOfRef) -> Result<bool, Refusal> {
    let Some(row) = own_row(view, cx, &ref_key(&of.hub, &of.ref_string)) else {
        return Ok(false);
    };
    let followed: RefRow = stored(&row)?;
    if followed.latest_taken.as_ref() != Some(&of.content_hash) {
        return Ok(false);
    }
    let prefix = origin_prefix(&of.content_hash, &of.hub, &of.ref_string);
    for (_, row) in own_rows(view, cx, &kinds::ORIGIN, &prefix) {
        let origin: OriginKept = stored(&row)?;
        if origin.holder.is_some()
            && check_pin(&followed.pin, &of.content_hash, &origin.revision).is_err()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What a take comes to, before its verb answers.
pub(super) enum Taking {
    /// The taker's entry waits for an ask: the act waits on it.
    Waiting(HeldAct),
    Taken { taken: Option<Taken>, batch: Batch },
}

/// The whole checked tree, before its main file is split out for the taker.
struct TakeTree<'a> {
    kind: &'a Name,
    content_hash: &'a str,
    files: &'a [PackageFile],
}

impl TakeTree<'_> {
    fn scan(
        self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        place: Place,
        automatic: bool,
        mut batch: Batch,
    ) -> Result<(Batch, Option<StaticScan>, Vec<String>), Refusal> {
        let Self {
            kind,
            content_hash,
            files,
        } = self;
        let mut signals = standing(view, cx, content_hash);
        let provider = static_provider(kind);
        let scan_on = !matches!(
            cx.settings.get(&keys::SCAN_ON_TAKE),
            Some(Value::Bool(false))
        );
        let receipts: Vec<_> = signals.iter().map(|row| row.receipt()).collect();
        let digest = (scan_on || automatic).then(|| input_digest(files));
        if scan_on && !static_scan_is_current(&receipts, provider, digest.as_deref()) {
            let receipt = static_receipt(core, kind, files, &bounds(cx), seconds(cx));
            let (with_signal, kept) =
                keep(view, cx, place, content_hash, receipt, Vec::new(), batch)?;
            batch = with_signal;
            if let Some(kept) = kept {
                signals.retain(|row| row.signal.provider != kept.signal.provider);
                signals.push(kept);
            }
        }
        let current = signals.iter().find(|row| row.signal.provider == provider);
        // A manual take passes the signal on. Without a person, insist on a
        // complete, current pass with no hit (the static pass never mints Clean).
        if automatic
            && !current.is_some_and(|row| {
                row.static_input_digest == digest
                    && row.signal.completeness == ScanCompleteness::Complete
                    && matches!(
                        row.signal.verdict,
                        ScanVerdict::Unknown | ScanVerdict::Clean
                    )
                    && row.signal.risk < ScanRisk::High
                    && row.signal.governance == ScanGovernance::Recommended
            })
        {
            return Err(Refusal::new(
                words::PACKAGE_INVALID,
                "automatic update requires a complete static scan without a hit",
            ));
        }
        let scan = current.map(|row| StaticScan {
            verdict: row.signal.verdict,
            risk: row.signal.risk,
            governance: row.signal.governance,
        });
        let mut advisory_ids: Vec<String> = signals
            .iter()
            .flat_map(|row| row.signal.advisory_ids.iter().cloned())
            .collect();
        advisory_ids.sort();
        advisory_ids.dedup();
        Ok((batch, scan, advisory_ids))
    }
}

impl Taking {
    fn ask(
        core: &dyn CoreCalls,
        call: PortCall,
        fetched: Fetched,
        bound: Option<&BoundEnvelope>,
        batch: Batch,
    ) -> Result<Self, Refusal> {
        let taken = match core.call_port(&call, &encode(&fetched), bound) {
            PortAnswer::Answered(answer) => Some(exactly(&answer).ok_or_else(|| {
                Refusal::new(
                    words::UNREADABLE,
                    "the taker's answer does not read as its form",
                )
            })?),
            PortAnswer::Held(held) => return Ok(Self::Waiting(held)),
            // A replay after a hold: the taker is done, but its answer is not at hand.
            PortAnswer::DoneNotAtHand(_) => None,
            PortAnswer::Refused(refusal) => return Err(refusal),
            PortAnswer::Journalled(_) => {
                return Err(Refusal::new(
                    words::UNREADABLE,
                    "a taker answers inside the vault",
                ));
            }
        };
        Ok(Self::Taken { taken, batch })
    }

    fn answer(self, content_hash: String) -> Result<Answer, Refusal> {
        match self {
            Self::Waiting(held) => Ok(Answer::waiting_on(held)),
            Self::Taken { taken, batch } => Ok(done(
                &TakeDone {
                    content_hash,
                    taken,
                },
                batch,
            )?
            .ending_in(receipt_words::TAKEN)),
        }
    }
}

fn shipped_main(kind: &Name, files: &[PackageFile]) -> Result<usize, Refusal> {
    if *kind == forms_skills::kinds::SKILL {
        return files
            .iter()
            .position(|file| file.path == SKILL_RECORD)
            .ok_or_else(|| {
                Refusal::new(
                    words::PACKAGE_INVALID,
                    "a shipped skill needs SKILL.md at its root",
                )
            });
    }
    if files.len() == 1 {
        return Ok(0);
    }
    let mut json = files
        .iter()
        .enumerate()
        .filter(|(_, file)| file.path.to_ascii_lowercase().ends_with(".json"));
    match (json.next(), json.next()) {
        (Some((index, _)), None) => Ok(index),
        _ => Err(Refusal::new(
            words::PACKAGE_INVALID,
            "a shipped lens of several files needs exactly one .json file",
        )),
    }
}

impl HubsBody {
    /// `hubs.take`.
    pub(super) fn take(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: PackageOfRef) -> Result<Answer, Refusal> {
        self.take_package(cx, view, core, &args, None)?.answer(args.content_hash)
    }

    /// The declaration supplies bytes, not a hub's trust or a choice of filler.
    pub(super) fn take_shipped(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: ShippedMemberTake,
    ) -> Result<Answer, Refusal> {
        let (taker, kind) = match args.folder.as_str() {
            "skills" => (Name::new("skills"), forms_skills::kinds::SKILL),
            "lenses" => (Name::new("lens"), forms_lens::kinds::LENS),
            _ => return Err(Refusal::new(words::PACKAGE_INVALID, "unknown shipped folder")),
        };
        if matches!(args.member.as_str(), "" | "." | "..")
            || args.member.contains(['/', '\\', ':'])
            || args.member.contains(char::is_control)
        {
            return Err(Refusal::new(words::PACKAGE_INVALID, "invalid shipped member name"));
        }
        let (mut files, content_hash) = checked_package(args.files, &bounds(cx))?;
        let tree = TakeTree { kind: &kind, content_hash: &content_hash, files: &files };
        let (batch, scan, advisory_ids) = tree.scan(cx, view, core, cx.place, false, Batch::new())?;
        let main = shipped_main(&kind, &files)?;
        let fetched = Fetched {
            kind,
            bytes: files.remove(main).content,
            files,
            content_hash: content_hash.clone(),
            hub_ref: format!("shipped:{}/{}", args.pack, args.member),
            trust: HubTrust::Untrusted,
            scan,
            advisory_ids,
            expected: None,
        };
        let call = PortCall::new(ports::TAKER, ports::TAKER_TAKE).filled_by(taker);
        // The request is fixed by this act's input. No stored package row backs it.
        Taking::ask(core, call, fetched, None, batch)?.answer(content_hash)
    }

    /// A manual take or settlement reads a committed package. An automatic take
    /// uses the checked files and origin of the fetch in this very act.
    pub(super) fn take_package(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        of: &PackageOfRef,
        mut fresh: Option<FreshPackage>,
    ) -> Result<Taking, Refusal> {
        let content_hash = of.content_hash.as_str();
        let changed = || {
            Refusal::new(
                words::UPDATE_CHANGED,
                "the ref or its resolved bytes changed; fetch and review a fresh diff",
            )
        };
        let automatic = fresh.is_some();
        let (cached, package) = match fresh.as_mut().and_then(|f| f.staged.take()) {
            Some(package) => (None, package),
            None => match package_shown(view, cx, of) {
                Err(why) if why.word == words::NO_SUCH_PACKAGE
                    && held_pin_changed(view, cx, of)? => {
                    return Err(changed());
                }
                Err(why) => return Err(why),
                Ok((key, row, package)) => (Some((key, row)), package),
            },
        };
        let ref_key = ref_key(&of.hub, &of.ref_string);
        let ref_row = own_row(view, cx, &ref_key).ok_or_else(changed)?;
        let mut followed: RefRow = stored(&ref_row)?;
        if package.hub != of.hub || package.ref_string != of.ref_string
            || followed.taker != package.taker || followed.kind != package.kind
        {
            return Err(changed());
        }
        // A newly staged package has no committed version to bind a held fill to.
        // Bind to the very ref version that authorized the fetch in that case.
        let (key, row) = cached.unwrap_or_else(|| (ref_key.clone(), ref_row.clone()));
        let (files, origins) = if let Some(fresh) = fresh {
            let (origin_key, origin) = fresh.origin;
            if !followed.take_updates || !followed.policy.allows_automatic_update()
                || origin.pin != followed.pin
            {
                return Err(changed());
            }
            followed.latest_seen = Some(origin.content_hash.clone());
            (fresh.files, vec![(origin_key, ref_row.place, origin)])
        } else {
            if followed.latest_seen.as_deref() != Some(content_hash) {
                return Err(changed());
            }
            let prefix = origin_prefix(content_hash, &of.hub, &of.ref_string);
            let origins = own_rows(view, cx, &kinds::ORIGIN, &prefix)
                .into_iter()
                .map(|(key, row)| Ok((key, row.place, stored::<OriginKept>(&row)?)))
                .collect::<Result<Vec<_>, Refusal>>()?;
            (files_of(view, core, &key, &package)?, origins)
        };
        let (mut files, actual) = checked_package(files, &bounds(cx))?;
        if actual != content_hash || followed.latest_seen.as_deref() != Some(content_hash) {
            return Err(changed());
        }
        if let Some(resolved) = &package.resolved {
            if ref_row.stamp != row.stamp
                || resolved.reference != ref_key
                || resolved.content_hash != actual
            {
                return Err(changed());
            }
            check_pin(&followed.pin, &actual, &resolved.member.commit)?;
        } else if !origins.iter().any(|(_, _, origin)| {
            origin.content_hash == actual
                && origin.hub == of.hub
                && origin.ref_string == of.ref_string
                && check_pin(&followed.pin, &actual, &origin.revision).is_ok()
        }) {
            return Err(changed());
        }
        let batch = Batch::new().expect(
            ref_key.clone(),
            core_pack_api::rows::store::Expected::Version(ref_row.version()),
        );

        let tree = TakeTree { kind: &package.kind, content_hash, files: &files };
        let (batch, scan, advisory_ids) = tree.scan(cx, view, core, row.place, automatic, batch)?;

        // The package's main file, and where the bytes came from. A hub that is no longer shown is named by its id.
        let main = if let Some(resolved) = &package.resolved {
            files
                .iter()
                .position(|file| {
                    file.path == resolved.member.member_path
                        && core_pack_api::ContentHash::of(&file.content) == resolved.member_hash
                })
                .ok_or_else(changed)?
        } else {
            files
                .iter()
                .position(|file| file.path == SKILL_RECORD)
                .or((files.len() == 1).then_some(0))
                .ok_or_else(|| {
                    Refusal::new(
                        words::PACKAGE_INVALID,
                        "a package of several files needs SKILL.md at its root",
                    )
                })?
        };
        let bytes = files.remove(main).content;
        let (hub_name, trust) = hub_shown(view, cx, &package.hub).map_or((package.hub.short(), HubTrust::Untrusted), |(_, hub)| (hub.name, hub.trust));
        let fetched = Fetched { kind: package.kind.clone(), bytes, files, content_hash: content_hash.to_owned(), hub_ref: format!("{hub_name}:{}", package.ref_string), trust, scan, advisory_ids, expected: package.expected.clone() };

        let bound = BoundEnvelope::of_row(key, row.version(), cx.actor.id);
        let call = PortCall::new(ports::TAKER, ports::TAKER_TAKE).filled_by(package.taker.clone());
        let call = if cx.is_own_act_of(&PACK) { call.at(ref_row.place) } else { call };
        let (taken, mut batch) = match Taking::ask(core, call, fetched, Some(&bound), batch)? {
            waiting @ Taking::Waiting(_) => return Ok(waiting),
            Taking::Taken { taken, batch } => (taken, batch),
        };

        // Opted-in moving refs need the current package as the comparison
        // baseline. Retire the previous baseline only once the taker succeeds.
        if followed.take_updates && followed.policy.allows_automatic_update() {
            if let Some(prior) = followed.latest_taken.as_deref().filter(|h| *h != content_hash) {
                let old = package_key(prior, &of.hub, &of.ref_string);
                if own_row(view, cx, &old).is_some() {
                    batch = batch.delete(old);
                }
            }
        } else {
            batch = batch.delete(package_key(content_hash, &of.hub, &of.ref_string));
        }
        let holder = OriginHolder {
            taker: package.taker.clone(),
            version: taken.as_ref().map(|taken| taken.version),
        };
        for (origin_key, place, mut origin) in origins {
            origin.holder = Some(holder.clone());
            batch = batch.put(draft(origin_key, kinds::ORIGIN, place, &origin)?);
        }
        let after = followed
            .followed()
            .after_taken(content_hash)
            .map_err(invalid)?;
        batch = batch.put(draft(
            ref_key,
            kinds::REF,
            ref_row.place,
            &RefRow {
                latest_taken: after.latest_taken,
                ..followed
            },
        )?);
        Ok(Taking::Taken { taken, batch })
    }
}
