//! `hubs.take`: a fetched package is handed to the pack that takes its kind, as the caller, at the call's place.
//! The hub gives bytes and no approval: the taker's own rule decides the state. Old rules: the scan before a
//! take is a signal that is shown and holds nothing; the static pass runs again only when the bytes it read
//! changed (FIX 5995); "taken" is kept apart from "seen".

use super::hub_rows::hub_shown;
use super::package::{bounds, check_pin, checked_package, files_of, package_shown};
use super::scan::{
    SKILL_RECORD, input_digest, keep, seconds, standing, static_provider, static_receipt,
};
use super::{HubsBody, done, draft, encode, exactly, invalid, origin_prefix, own_row, own_rows, ref_key, stored};
use crate::forms::{Fetched, HubTrust, OriginHolder, OriginKept, PackageOfRef, RefRow, StaticScan, TakeDone, Taken};
use crate::signal::static_scan_is_current;
use crate::{keys, kinds, ports, receipt_words, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, BoundEnvelope, CoreCalls, HeldAct, PortAnswer, PortCall};

/// A take consumes the package row. Its held origin can still show that the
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

impl HubsBody {
    /// `hubs.take`.
    pub(super) fn take(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: PackageOfRef) -> Result<Answer, Refusal> {
        match self.take_package(cx, view, core, &args)? {
            Taking::Waiting(held) => Ok(Answer::waiting_on(held)),
            Taking::Taken { taken, batch } => Ok(done(&TakeDone { content_hash: args.content_hash, taken }, batch)?.ending_in(receipt_words::TAKEN)),
        }
    }

    /// The take itself, for `hubs.take` and for a proposed update that is taken.
    pub(super) fn take_package(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, of: &PackageOfRef) -> Result<Taking, Refusal> {
        let content_hash = of.content_hash.as_str();
        let changed = || {
            Refusal::new(
                words::UPDATE_CHANGED,
                "the ref or its resolved bytes changed; fetch and review a fresh diff",
            )
        };
        let (key, row, package) = match package_shown(view, cx, of) {
            Err(why) if why.word == words::NO_SUCH_PACKAGE && held_pin_changed(view, cx, of)? => {
                return Err(changed());
            }
            result => result?,
        };
        let ref_key = ref_key(&package.hub, &package.ref_string);
        let ref_row = own_row(view, cx, &ref_key).ok_or_else(changed)?;
        let followed: RefRow = stored(&ref_row)?;
        if followed.latest_seen.as_deref() != Some(content_hash)
            || followed.taker != package.taker
            || followed.kind != package.kind
        {
            return Err(changed());
        }
        let files = files_of(view, core, &key, &package)?;
        let (mut files, actual) = checked_package(files, &bounds(cx))?;
        if actual != content_hash {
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
        } else {
            let current = own_rows(
                view,
                cx,
                &kinds::ORIGIN,
                &origin_prefix(content_hash, &package.hub, &package.ref_string),
            )
            .into_iter()
            .filter_map(|(_, r)| stored::<OriginKept>(&r).ok())
            .any(|origin| check_pin(&followed.pin, &actual, &origin.revision).is_ok());
            if !current {
                return Err(changed());
            }
        }
        let mut batch = Batch::new().expect(
            ref_key.clone(),
            core_pack_api::rows::store::Expected::Version(ref_row.version()),
        );

        // The scan before a take (`hubs.scan.on_take`): the static pass, unless its word for these bytes stands.
        let mut signals = standing(view, cx, content_hash);
        let provider = static_provider(&package.kind);
        let scan_on = !matches!(cx.settings.get(&keys::SCAN_ON_TAKE), Some(Value::Bool(false)));
        let receipts: Vec<_> = signals.iter().map(|row| row.receipt()).collect();
        if scan_on && !static_scan_is_current(&receipts, provider, Some(&input_digest(&files))) {
            let receipt = static_receipt(core, &package.kind, &files, &bounds(cx), seconds(cx));
            let (with_signal, kept) = keep(
                view,
                cx,
                row.place,
                content_hash,
                receipt,
                Vec::new(),
                batch,
            )?;
            batch = with_signal;
            if let Some(kept) = kept {
                signals.retain(|row| row.signal.provider != kept.signal.provider);
                signals.push(kept);
            }
        }
        let scan = signals.iter().find(|row| row.signal.provider == provider).map(|row| StaticScan { verdict: row.signal.verdict, risk: row.signal.risk, governance: row.signal.governance });
        let mut advisory_ids: Vec<String> = signals.iter().flat_map(|row| row.signal.advisory_ids.iter().cloned()).collect();
        advisory_ids.sort();
        advisory_ids.dedup();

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

        // The fill is bound to the package's row at the version read: a held take whose package is dropped or
        // changed before its yes ends refused, and nothing is taken.
        let bound = BoundEnvelope::of_row(key.clone(), row.version(), cx.actor.id);
        let taken: Option<Taken> = match core.call_port(&PortCall::new(ports::TAKER, ports::TAKER_TAKE).filled_by(package.taker.clone()), &encode(&fetched), Some(&bound)) {
            PortAnswer::Answered(answer) => Some(exactly(&answer).ok_or_else(|| Refusal::new(words::UNREADABLE, "the taker's answer does not read as its form"))?),
            PortAnswer::Held(held) => return Ok(Taking::Waiting(held)),
            // The taker's act is done and its answer is not at hand (this act ran again): done once, and said so.
            PortAnswer::DoneNotAtHand(_) => None,
            PortAnswer::Refused(refusal) => return Err(refusal),
            PortAnswer::Journalled(_) => return Err(Refusal::new(words::UNREADABLE, "a taker answers inside the vault")),
        };

        // Taken: the package's row goes (the bytes with their last row), the origin of this source keeps a durable
        // link to its holder, and the ref says what was taken, apart from what was seen. A ref that is no longer
        // shown is left alone; the link on the origin row outlives it.
        batch = batch.delete(key);
        let holder = OriginHolder { taker: package.taker.clone(), version: taken.as_ref().map(|taken| taken.version) };
        for (origin_key, origin_row) in own_rows(view, cx, &kinds::ORIGIN, &origin_prefix(content_hash, &package.hub, &package.ref_string)) {
            let origin = OriginKept { holder: Some(holder.clone()), ..stored(&origin_row)? };
            batch = batch.put(draft(origin_key, kinds::ORIGIN, origin_row.place, &origin)?);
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
