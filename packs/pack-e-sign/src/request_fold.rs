// PORTED FROM crates/oneiron/src/blob_artifact/esign/fold.rs @ fc850abbb26
// (with `next_reminder` of crates/oneiron/src/blob_artifact/esign/lifecycle.rs, `unsignable` of
// crates/oneiron/src/blob_artifact/esign/delivery_capability.rs and `placed_draft` of
// crates/oneiron/src/blob_artifact/esign/ledger.rs)
//! The state of a request, read from its events: each event is checked against the state before it and moves it.
//! The same rules judge an act before its event is written and read the chain back.
use crate::request_forms::*;
use std::collections::BTreeMap;

/// What one recipient's review bound.
#[derive(Debug, Clone, PartialEq)]
pub struct EsignReview {
    pub items: Vec<EsignItem>,
    pub values: BTreeMap<String, FieldValue>,
    pub authentication_method: EsignAuthenticationMethod,
    /// The version of the rules whose review text the signer was shown; none when the review named none.
    pub disclosure_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EsignState {
    pub document: EsignDocument,
    pub status: DocumentStatus,
    pub recipients: BTreeMap<String, RecipientState>,
    /// One current value per field.
    pub signatures: BTreeMap<String, SignatureRow>,
    pub rejection: Option<String>,
    pub sealed_sha256: Vec<[u8; 32]>,
    pub reseal_pending: bool,
    /// The filler's code for a seal it said will not be made; until the Owner asks for the seal again.
    pub seal_failed: Option<String>,
    frozen_at: Option<u64>,
    /// Reminders sent to each recipient: their rungs are 0 to the count less one, in order.
    reminders_sent: BTreeMap<String, u32>,
    reminder_at: BTreeMap<String, u64>,
    /// Each recipient's standing review, until their next saved field.
    reviews: BTreeMap<String, EsignReview>,
    /// Each recipient's fields, as places in `document.fields`: a lookup never scans every field.
    fields_of: BTreeMap<String, Vec<usize>>,
    /// Each field's place in `document.fields`, by its id.
    field_place: BTreeMap<String, usize>,
}

/// What a moment `now` asks of a request past a window: `Some(Some(recipient))` the first overdue recipient who
/// still acts, `Some(None)` the request's own deadline, `None` nothing.
pub type ExpiryTarget = Option<Option<String>>;

impl EsignState {
    /// The state of `document` drafted at `now`.
    pub fn draft(document: EsignDocument, now: u64) -> Checked<Self> {
        validate_document(&document, now)?;
        let mut fields_of: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut field_place = BTreeMap::new();
        for (place, field) in document.fields.iter().enumerate() {
            field_place.insert(field.id.clone(), place);
            fields_of
                .entry(field.recipient.clone())
                .or_default()
                .push(place);
        }
        let recipients = document
            .recipients
            .iter()
            .map(|r| {
                let signing = if r.role.acts() {
                    SigningStatus::Waiting
                } else {
                    SigningStatus::Completed
                };
                let progress = RecipientState {
                    delivery: DeliveryStatus::Unsent,
                    signing,
                    access: AccessStatus::Unverified,
                    expires_at: r.expires_at,
                };
                (r.id.clone(), progress)
            })
            .collect();
        Ok(Self {
            document,
            status: DocumentStatus::Draft,
            recipients,
            signatures: BTreeMap::new(),
            rejection: None,
            sealed_sha256: vec![],
            reseal_pending: false,
            seal_failed: None,
            frozen_at: None,
            reminders_sent: BTreeMap::new(),
            reminder_at: BTreeMap::new(),
            reviews: BTreeMap::new(),
            fields_of,
            field_place,
        })
    }

    /// The moment the request was sent, once it was.
    pub fn frozen_at(&self) -> Option<u64> {
        self.frozen_at
    }

    /// How many reminders `recipient` was sent.
    pub fn reminders_sent(&self, recipient: &str) -> u32 {
        self.reminders_sent.get(recipient).copied().unwrap_or(0)
    }

    /// The recipient's own field values as they stand, by field id: what a review binds.
    pub fn recipient_values(&self, recipient: &str) -> BTreeMap<String, FieldValue> {
        self.recipient_fields(recipient)
            .filter_map(|field| self.signatures.get(&field.id))
            .map(|row| (row.field.clone(), row.value.clone()))
            .collect()
    }

    /// The fields `recipient` fills, in the draft's order.
    pub fn recipient_fields(&self, recipient: &str) -> impl Iterator<Item = &EsignField> {
        let places = self.fields_of.get(recipient).map_or(&[][..], Vec::as_slice);
        places.iter().map(|place| &self.document.fields[*place])
    }

    /// The field `field` that `recipient` fills, or `None`.
    pub fn recipient_field(&self, recipient: &str, field: &str) -> Option<&EsignField> {
        let place = *self.field_place.get(field)?;
        Some(&self.document.fields[place]).filter(|f| f.recipient == recipient)
    }

    /// Whether the recipient's review still stands for a completion made as `completer`: it bound the frozen items
    /// and the values they hold now, and a person's completion stands only on a person's review.
    pub fn review_stands(&self, recipient: &str, completer: EsignAuthenticationMethod) -> bool {
        self.reviews.get(recipient).is_some_and(|review| {
            review.items == self.document.items
                && review.values == self.recipient_values(recipient)
                && (completer == EsignAuthenticationMethod::Agent
                    || review.authentication_method != EsignAuthenticationMethod::Agent)
        })
    }

    /// The version of the text the recipient's standing review says was shown: what a signature's evidence records.
    pub fn review_disclosure(&self, recipient: &str) -> Option<String> {
        self.reviews.get(recipient).and_then(|review| review.disclosure_version.clone())
    }

    /// One target at the first overdue recipient who still acts; an outcome already waiting for its seal wins.
    pub fn expiry_target(&self, now: u64) -> ExpiryTarget {
        if !matches!(self.status, DocumentStatus::Draft | DocumentStatus::Pending)
            || self.seal_owed()
        {
            return None;
        }
        let overdue = self.document.recipients.iter().find(|r| {
            let progress = &self.recipients[&r.id];
            r.role.acts()
                && progress.signing != SigningStatus::Completed
                && now >= progress.expires_at
        });
        if let Some(recipient) = overdue {
            return Some(Some(recipient.id.clone()));
        }
        (now >= self.document.expires_at).then_some(None)
    }

    /// A seal is owed and no filler said it will not be made: the seal work may try.
    pub fn ready_to_seal(&self) -> bool {
        self.seal_owed() && self.seal_failed.is_none()
    }

    /// The outcome is in (every needed answer, or a decline), or a reseal was asked: a seal is owed. Such a
    /// request no longer expires, whether or not a filler can make the seal.
    pub fn seal_owed(&self) -> bool {
        // FIX 9607: a request with only copies and viewers is sealable; no signer is invented.
        self.document.kind == DocumentKind::Document
            && ((self.status == DocumentStatus::Pending
                && (self.rejection.is_some()
                    || self
                        .recipients
                        .values()
                        .all(|r| r.signing == SigningStatus::Completed)))
                || self.reseal_pending)
    }

    fn promote(&mut self, dictated: Option<&str>) -> Checked<()> {
        if !self.document.sequential {
            if dictated.is_some() {
                return Err(Refused("next signer only applies to sequential documents"));
            }
            for r in self
                .recipients
                .values_mut()
                .filter(|r| r.signing == SigningStatus::Waiting)
            {
                r.signing = SigningStatus::Ready;
            }
            return Ok(());
        }
        let next = match dictated {
            Some(id)
                if self
                    .recipients
                    .get(id)
                    .is_none_or(|r| r.signing != SigningStatus::Waiting) =>
            {
                return Err(Refused("next signer is not waiting"));
            }
            Some(id) => Some(id.to_owned()),
            None => self
                .document
                .recipients
                .iter()
                .filter(|r| self.recipients[&r.id].signing == SigningStatus::Waiting)
                .min_by_key(|r| (r.order, &r.id))
                .map(|r| r.id.clone()),
        };
        if let Some(progress) = next.and_then(|id| self.recipients.get_mut(&id)) {
            progress.signing = SigningStatus::Ready;
        }
        Ok(())
    }

    /// Whether it is `recipient`'s turn at `now`: the request is pending and not declined, the recipient is ready,
    /// and neither the recipient's window nor the request's has ended.
    pub fn require_turn(&self, recipient: &str, now: u64) -> Checked<()> {
        let row = self
            .recipients
            .get(recipient)
            .ok_or(Refused("unknown recipient"))?;
        if self.status != DocumentStatus::Pending
            || self.rejection.is_some()
            || row.signing != SigningStatus::Ready
            || now >= row.expires_at
            || now >= self.document.expires_at
        {
            return Err(Refused("recipient turn unavailable"));
        }
        Ok(())
    }

    fn require_verified_turn(
        &self,
        recipient: &str,
        now: u64,
        refusal: &'static str,
    ) -> Checked<()> {
        self.require_turn(recipient, now)?;
        if self.recipients[recipient].access != AccessStatus::Verified {
            return Err(Refused(refusal));
        }
        Ok(())
    }

    fn progress_mut(&mut self, recipient: &str) -> Checked<&mut RecipientState> {
        self.recipients
            .get_mut(recipient)
            .ok_or(Refused("unknown recipient"))
    }

    /// The rung of the reminder due to `recipient` at `now`, or `None`. The same rule judges a reminder before it
    /// is sent and reads it back: an early, a second or a late reminder never moves the state; after a void or any
    /// end nothing is due (FIX 6424).
    pub fn next_reminder(&self, recipient: &str, now: u64) -> Checked<Option<u32>> {
        let Some(rules) = &self.document.lifecycle else {
            return Ok(None);
        };
        if !rules.notices.reminders {
            return Ok(None);
        }
        let progress = self
            .recipients
            .get(recipient)
            .ok_or(Refused("unknown reminder recipient"))?;
        if self.status != DocumentStatus::Pending
            || self.rejection.is_some()
            || progress.signing != SigningStatus::Ready
            || now >= progress.expires_at
            || now >= self.document.expires_at
        {
            return Ok(None);
        }
        let sent = self
            .frozen_at
            .ok_or(Refused("pending document has no send claim"))?;
        if now > sent.saturating_add(rules.reminder_cap_seconds) {
            return Ok(None);
        }
        let due = self.reminder_at.get(recipient).map_or_else(
            || sent.saturating_add(rules.first_reminder_after_seconds),
            |last| last.saturating_add(rules.repeat_reminder_every_seconds),
        );
        Ok((now >= due).then_some(self.reminders_sent(recipient)))
    }

    /// Why the request no longer takes the signature of `recipient` at `email`, or `None` while it does: what holds
    /// a notice that carries a link.
    pub fn unsignable(&self, recipient: &str, email: &str, now: u64) -> Option<&'static str> {
        if self.status != DocumentStatus::Pending || self.rejection.is_some() {
            return Some("the document no longer takes signatures");
        }
        if now >= self.document.expires_at {
            return Some("the document's deadline passed");
        }
        if !self
            .document
            .recipients
            .iter()
            .any(|r| r.id == recipient && r.email == email)
        {
            return Some("the recipient changed since the send");
        }
        let Some(progress) = self.recipients.get(recipient) else {
            return Some("the recipient changed since the send");
        };
        if matches!(
            progress.signing,
            SigningStatus::Completed | SigningStatus::Rejected
        ) {
            return Some("the recipient already answered");
        }
        (now >= progress.expires_at).then_some("the recipient's signing window closed")
    }

    fn required_fields_incomplete(&self, recipient: &str) -> bool {
        self.recipient_fields(recipient)
            .filter(|f| f.required)
            .any(|f| {
                self.signatures.get(&f.id).is_none_or(|s| match &s.value {
                    FieldValue::Text(v) => v.trim().is_empty(),
                    FieldValue::Checked(checked) => !checked,
                    FieldValue::Signature { .. } => false,
                })
            })
    }

    /// The draft event that places `fields` in place of the draft's own at `now`, checked as a draft; refused once
    /// the request left Draft. The pages the fields lie on are inspected behind the port, by the spine.
    pub fn placed_fields_draft(&self, fields: &[EsignField], now: u64) -> Checked<EsignEvent> {
        if self.status != DocumentStatus::Draft {
            return Err(Refused("sent content is frozen"));
        }
        let mut document = self.document.clone();
        document.fields = fields.to_vec();
        validate_document(&document, now)?;
        Ok(EsignEvent::Drafted { document })
    }

    /// Moves the state by `event` at `now`, or refuses it; a state an event was refused on is dropped, not kept.
    pub fn apply(&mut self, event: &EsignEvent, now: u64) -> Checked<()> {
        match event {
            EsignEvent::Drafted { document } => {
                if self.status != DocumentStatus::Draft {
                    return Err(Refused("sent content is frozen"));
                }
                *self = Self::draft(document.clone(), now)?;
            }
            EsignEvent::Frozen => {
                if self.status != DocumentStatus::Draft
                    || self.document.kind != DocumentKind::Document
                    || now >= self.document.expires_at
                {
                    return Err(Refused("document cannot be sent"));
                }
                self.status = DocumentStatus::Pending;
                self.frozen_at = Some(now);
                // No recipient is marked "sent" here: nothing has left. A delivery state moves with the outcome
                // of a send that names the recipient, and with their own first act ("viewed").
                self.promote(None)?;
            }
            EsignEvent::Viewed { recipient } => {
                let progress = self
                    .recipients
                    .get(recipient)
                    .ok_or(Refused("unknown recipient"))?;
                if self.status == DocumentStatus::Draft
                    || now >= progress.expires_at
                    || now >= self.document.expires_at
                    || (self.status == DocumentStatus::Pending
                        && progress.signing == SigningStatus::Waiting)
                {
                    return Err(Refused("recipient view unavailable"));
                }
                let row = self.progress_mut(recipient)?;
                row.delivery = DeliveryStatus::Viewed;
                row.access = AccessStatus::Verified;
            }
            EsignEvent::AccessVerified { recipient } => {
                // FIX 7855: an agent's proven access changes no delivery and writes no "viewed".
                self.progress_mut(recipient)?.access = AccessStatus::Verified;
            }
            EsignEvent::FieldSaved { signature } => {
                self.require_verified_turn(
                    &signature.recipient,
                    now,
                    "access authentication required",
                )?;
                let field = self
                    .recipient_field(&signature.recipient, &signature.field)
                    .ok_or(Refused("field is not assigned to recipient"))?;
                validate_value(field, &signature.value)?;
                self.signatures
                    .insert(signature.field.clone(), signature.clone());
                // A saved field voids the recipient's review: they review again before they complete.
                self.reviews.remove(&signature.recipient);
            }
            EsignEvent::Reviewed {
                recipient,
                items,
                values,
                authentication_method,
                shown,
            } => {
                self.require_verified_turn(recipient, now, "access authentication required")?;
                if *items != self.document.items || *values != self.recipient_values(recipient) {
                    return Err(Refused(
                        "a review binds the frozen items and the recipient's current values",
                    ));
                }
                let review = EsignReview {
                    items: items.clone(),
                    values: values.clone(),
                    authentication_method: *authentication_method,
                    disclosure_version: shown.as_ref().map(|shown| shown.disclosure_version.clone()),
                };
                self.reviews.insert(recipient.clone(), review);
            }
            EsignEvent::Signed {
                recipient, next, ..
            } => {
                self.require_verified_turn(recipient, now, "access authentication required")?;
                if self.required_fields_incomplete(recipient) {
                    return Err(Refused("required fields are incomplete"));
                }
                self.progress_mut(recipient)?.signing = SigningStatus::Completed;
                self.promote(next.as_deref())?;
            }
            EsignEvent::Declined { recipient, reason } => {
                self.require_verified_turn(recipient, now, "decline requires a reason")?;
                if reason.trim().is_empty() || reason.len() > TEXT_BYTES_AT_MOST {
                    return Err(Refused("decline requires a reason"));
                }
                self.progress_mut(recipient)?.signing = SigningStatus::Rejected;
                self.rejection = Some(reason.clone());
            }
            EsignEvent::Voided { reason } => {
                // FIX 9608: being ready for the seal is not completion; a void is refused only once the request
                // left Draft and Pending for good.
                if !matches!(self.status, DocumentStatus::Draft | DocumentStatus::Pending)
                    || reason.trim().is_empty()
                    || reason.len() > TEXT_BYTES_AT_MOST
                {
                    return Err(Refused("document cannot be voided"));
                }
                self.status = DocumentStatus::Voided;
            }
            EsignEvent::Expired { recipient } => {
                if self.expiry_target(now).as_ref() != Some(recipient) {
                    return Err(Refused("document has not expired"));
                }
                self.status = DocumentStatus::Expired;
            }
            EsignEvent::Reminded { recipient, rung } => {
                if self.next_reminder(recipient, now)? != Some(*rung) {
                    return Err(Refused("reminder is not due"));
                }
                let count = rung
                    .checked_add(1)
                    .ok_or(Refused("reminder rung overflow"))?;
                self.reminders_sent.insert(recipient.clone(), count);
                self.reminder_at.insert(recipient.clone(), now);
            }
            EsignEvent::Extended { expires_at } => {
                // Only a pending request whose windows are all still open moves, and only later; a request past a
                // window is the expiry's, and an ended one never opens again.
                if self.status != DocumentStatus::Pending
                    || self.rejection.is_some()
                    || self.expiry_target(now).is_some()
                    || *expires_at <= self.document.expires_at
                {
                    return Err(Refused("signing window cannot be extended"));
                }
                self.document.expires_at = *expires_at;
                for recipient in &mut self.document.recipients {
                    let progress = self
                        .recipients
                        .get_mut(&recipient.id)
                        .ok_or(Refused("unknown recipient"))?;
                    if !matches!(
                        progress.signing,
                        SigningStatus::Completed | SigningStatus::Rejected
                    ) {
                        progress.expires_at = *expires_at;
                        recipient.expires_at = *expires_at;
                    }
                }
            }
            EsignEvent::Sealed {
                rejected,
                item_sha256,
                item_profiles,
            } => {
                if !self.ready_to_seal()
                    || *rejected != self.rejection.is_some()
                    || item_sha256.len() != self.document.items.len()
                    || item_sha256.contains(&[0; 32])
                    || item_profiles.len() != item_sha256.len()
                {
                    return Err(Refused("seal outcome is not justified"));
                }
                self.status = if *rejected {
                    DocumentStatus::Rejected
                } else {
                    DocumentStatus::Completed
                };
                self.sealed_sha256 = item_sha256.clone();
                self.reseal_pending = false;
            }
            EsignEvent::SealFailed { code } => {
                if !self.ready_to_seal() || code.is_empty() || code.len() > TEXT_BYTES_AT_MOST {
                    return Err(Refused("seal failure is not justified"));
                }
                self.seal_failed = Some(code.clone());
                self.reseal_pending = false;
            }
            EsignEvent::ResealRequested { owner, authority } => {
                canonical_reference(owner)?;
                if authority.is_empty()
                    || authority.len() > TEXT_BYTES_AT_MOST
                    || !(matches!(
                        self.status,
                        DocumentStatus::Completed | DocumentStatus::Rejected
                    ) || self.seal_failed.is_some())
                {
                    return Err(Refused(
                        "reseal needs owner authorization and a sealed outcome",
                    ));
                }
                // A seal the filler refused is asked again: the failure no longer stands in its way.
                self.seal_failed = None;
                self.reseal_pending = true;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "request_fold_tests.rs"]
mod tests;
