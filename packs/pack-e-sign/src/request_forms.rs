// PORTED FROM crates/oneiron-store/src/blob_artifact/esign/model.rs @ fc850abbb26
// (with crates/oneiron/src/blob_artifact/esign/model.rs and the lifecycle forms of
// crates/oneiron-verb-wire/src/blob_artifact/esign/lifecycle.rs and model.rs)
//! The forms of a signing request and its events, and the check a draft passes before it is a request.
//!
//! A draft refuses what it cannot be, and the format bound of a mail address (RFC 5321 section 4.5.3.1). The
//! ceilings below bound what a caller can choose, so that no check here grows without end.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A refusal of a pure check: the reason in plain words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused(pub &'static str);

pub type Checked<T> = Result<T, Refused>;

/// The longest address an SMTP path carries: a 64-octet local part, `@` and a 255-octet domain. A format bound.
pub const EMAIL_MAX_BYTES: usize = 64 + 1 + 255;
/// Ceilings on what a caller chooses (added in the port: the old draft had none).
pub const ITEMS_AT_MOST: usize = 1_024;
pub const RECIPIENTS_AT_MOST: usize = 1_024;
pub const FIELDS_AT_MOST: usize = 16_384;
pub const CHOICES_AT_MOST: usize = 1_024;
pub const TEXT_BYTES_AT_MOST: usize = 65_536;
/// The one form version a draft is written in.
pub const DOCUMENT_FORM_VERSION: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentKind {
    Document,
    Template,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentStatus {
    Draft,
    Pending,
    Completed,
    Rejected,
    Voided,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecipientRole {
    Signer,
    Approver,
    Viewer,
    Cc,
}

impl RecipientRole {
    /// A signer or an approver acts; a viewer and a copy are done from the start.
    pub fn acts(self) -> bool {
        matches!(self, Self::Signer | Self::Approver)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryStatus {
    Unsent,
    Sent,
    Viewed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SigningStatus {
    Waiting,
    Ready,
    Completed,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccessStatus {
    Unverified,
    Verified,
}

/// One frozen file of a request: the hash and the length of its bytes, as the draft was handed them. The request,
/// its evidence and its sealed copies are bound to this hash; no file of another pack is claimed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EsignItem {
    pub sha256: [u8; 32],
    pub len: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EsignRecipient {
    pub id: String,
    pub email: String,
    pub name: String,
    pub role: RecipientRole,
    pub order: u32,
    pub expires_at: u64,
    /// The subject or principal the recipient signs for.
    pub principal_ref: Option<String>,
    pub automated: bool,
    /// The law that keeps this signature with a natural person, when one does; such a recipient is never automated.
    #[serde(default)]
    pub natural_person: Option<String>,
}

/// A field's place on its page, in parts of a hundred of the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldGeometry {
    pub page: u32,
    pub x_percent: f64,
    pub y_percent: f64,
    pub width_percent: f64,
    pub height_percent: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldMeta {
    Signature,
    Initials,
    Name,
    Email,
    Date,
    Text { max_bytes: u32 },
    Checkbox,
    Select { options: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EsignField {
    pub id: String,
    pub item: u32,
    pub recipient: String,
    pub required: bool,
    pub geometry: FieldGeometry,
    pub meta: FieldMeta,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EsignAuditActor {
    pub actor: String,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldValue {
    Text(String),
    Checked(bool),
    Signature { image_ref: String },
}

/// The one current value of one field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureRow {
    pub field: String,
    pub recipient: String,
    pub value: FieldValue,
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipientState {
    pub delivery: DeliveryStatus,
    pub signing: SigningStatus,
    pub access: AccessStatus,
    pub expires_at: u64,
}

/// How the signer got in: a link's holder, a person of the vault, an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EsignAuthenticationMethod {
    Bearer,
    Person,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EsignSigningIntent {
    Direct,
    HeldAllow,
}

/// The accepted act's evidence, kept apart from the seal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EsignSigningEvidence {
    pub authentication_method: EsignAuthenticationMethod,
    /// The version of the text agreed to; none when no text was shown (recorded, not invented).
    pub disclosure_version: Option<String>,
    pub stated_yes: bool,
    pub intent: EsignSigningIntent,
}

fn default_true() -> bool {
    true
}

/// The notices a request sends; all on unless a row turns one off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EsignNoticeSwitches {
    pub invite: bool,
    pub pending: bool,
    pub completed: bool,
    pub rejection: bool,
    pub void: bool,
    pub expiry: bool,
    #[serde(default = "default_true")]
    pub reminders: bool,
}

impl Default for EsignNoticeSwitches {
    fn default() -> Self {
        Self {
            invite: true,
            pending: true,
            completed: true,
            rejection: true,
            void: true,
            expiry: true,
            reminders: true,
        }
    }
}

/// The window ([`NO_END`]: none), the reminder steps and the link's cap of one request, in seconds from the send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EsignLifecycleRules {
    pub expiry_after_seconds: u64,
    pub first_reminder_after_seconds: u64,
    pub repeat_reminder_every_seconds: u64,
    pub reminder_cap_seconds: u64,
    pub notices: EsignNoticeSwitches,
    /// How long each link lives from its own making; unset, until the request's deadline.
    #[serde(default)]
    pub token_cap_seconds: Option<u64>,
}

impl EsignLifecycleRules {
    pub fn validate(&self) -> Checked<()> {
        if self.expiry_after_seconds == 0
            || self.first_reminder_after_seconds == 0
            || self.repeat_reminder_every_seconds == 0
            || self.reminder_cap_seconds < self.first_reminder_after_seconds
            || self.reminder_cap_seconds > self.expiry_after_seconds
            || self.token_cap_seconds == Some(0)
        {
            return Err(Refused("invalid lifecycle rules"));
        }
        Ok(())
    }
}

/// What is sent to be signed: the frozen items, who signs, the fields, the deadlines and the rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EsignDocument {
    pub schema_version: u8,
    pub kind: DocumentKind,
    pub title: String,
    pub sequential: bool,
    pub expires_at: u64,
    /// The latest moment any link lives to; it never moves a recipient's window.
    #[serde(default)]
    pub token_expires_at: Option<u64>,
    pub items: Vec<EsignItem>,
    pub recipients: Vec<EsignRecipient>,
    pub fields: Vec<EsignField>,
    pub full_trail_appendix: bool,
    #[serde(default)]
    pub lifecycle: Option<EsignLifecycleRules>,
}

/// The evidence of a seal for one item, as the port `esign.seal` reports it (its form is the port's).
pub type SealProfileEvidence = Vec<u8>;

/// What a review says the signer was shown, as the body checked it against the request before the event was
/// written: the hash of every frozen item, the ids of this recipient's fields, and the rules whose review text was
/// shown, by version and by the hash of their bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewEvidence {
    pub item_sha256: Vec<[u8; 32]>,
    pub fields: Vec<String>,
    pub disclosure_version: String,
    pub disclosure_sha256: [u8; 32],
}

/// One event of a request. The state is read from the events, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EsignEvent {
    Drafted {
        document: EsignDocument,
    },
    /// The version is fixed and the request is open to its signers. It says nothing of a notice: none has left
    /// by it, and a recipient's delivery state moves only with the outcome of a send that names them.
    Frozen,
    Viewed {
        recipient: String,
    },
    /// A link proved an agent's access: no "viewed" is written for an agent (FIX 7855).
    AccessVerified {
        recipient: String,
    },
    FieldSaved {
        signature: SignatureRow,
    },
    /// The signer reviewed the frozen items and their own values; the next saved field voids it.
    Reviewed {
        recipient: String,
        items: Vec<EsignItem>,
        values: BTreeMap<String, FieldValue>,
        authentication_method: EsignAuthenticationMethod,
        /// What was shown; none only in a review no body wrote (the pure ceremony alone).
        #[serde(default)]
        shown: Option<ReviewEvidence>,
    },
    Signed {
        recipient: String,
        next: Option<String>,
        evidence: EsignSigningEvidence,
        items: Vec<EsignItem>,
    },
    Declined {
        recipient: String,
        reason: String,
    },
    Voided {
        reason: String,
    },
    Expired {
        recipient: Option<String>,
    },
    Reminded {
        recipient: String,
        rung: u32,
    },
    /// The pending request's window moved to `expires_at`, and with it every recipient's window not yet finished.
    Extended {
        expires_at: u64,
    },
    /// Written only after the sealed copy of every item verified.
    Sealed {
        rejected: bool,
        item_sha256: Vec<[u8; 32]>,
        item_profiles: Vec<SealProfileEvidence>,
    },
    ResealRequested {
        owner: String,
        authority: String,
    },
    /// The filler said the seal will not be made with these bytes and this request: its own code, kept as its
    /// word. The seal waits for the Owner's `esign.reseal`; a reseal that failed is no longer pending.
    SealFailed {
        code: String,
    },
}

impl EsignEvent {
    /// The receipt word of the event.
    pub fn receipt_word(&self) -> &'static str {
        match self {
            Self::Drafted { .. } => "drafted",
            Self::Frozen => "frozen",
            Self::Viewed { .. } => "viewed",
            Self::AccessVerified { .. } => "access_verified",
            Self::FieldSaved { .. } => "field_saved",
            Self::Reviewed { .. } => "reviewed",
            Self::Signed { .. } => "signed",
            Self::Declined { .. } => "declined",
            Self::Voided { .. } => "voided",
            Self::Expired { .. } => "expired",
            Self::Reminded { .. } => "reminded",
            Self::Extended { .. } => "extended",
            Self::Sealed {
                rejected: false, ..
            } => "completed",
            Self::Sealed { rejected: true, .. } => "rejected",
            Self::ResealRequested { .. } => "reseal_requested",
            Self::SealFailed { .. } => "seal_failed",
        }
    }

    /// A decline, a void or an expiry narrows the request, so it lands even while an earlier event waits on an ask.
    pub fn narrows(&self) -> bool {
        matches!(
            self,
            Self::Declined { .. } | Self::Voided { .. } | Self::Expired { .. }
        )
    }
}

/// One event as written: its place in the chain, the hash of the one before, who and when.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EsignEventRow {
    pub sequence: u64,
    pub previous_sha256: [u8; 32],
    pub event: EsignEvent,
    pub actor: EsignAuditActor,
    pub at: u64,
}

/// A reference in the core's id form: the 66 lower-case hex characters of a stored id (`Id::to_hex`). The old
/// rule (32 hex characters, no reserved short id) was the old registry's; the core's reader of a stored id decides.
pub fn canonical_reference(value: &str) -> Checked<()> {
    core_pack_api::base::hex::decode::<33>(value)
        .and_then(|stored| core_pack_api::base::fingerprint::Id::from_stored(&stored))
        .map(|_| ())
        .ok_or(Refused("noncanonical reference"))
}

fn text_within(value: &str) -> bool {
    value.len() <= TEXT_BYTES_AT_MOST
}

/// Whether `doc` can be a request drafted at `now`. Linear in the draft: recipients are looked up in a map.
pub fn validate_document(doc: &EsignDocument, now: u64) -> Checked<()> {
    if doc.schema_version != DOCUMENT_FORM_VERSION
        || doc.title.is_empty()
        || !text_within(&doc.title)
        || doc.items.is_empty()
        || doc.items.len() > ITEMS_AT_MOST
        || doc.recipients.len() > RECIPIENTS_AT_MOST
        || doc.fields.len() > FIELDS_AT_MOST
        || doc.expires_at <= now
    {
        return Err(Refused("invalid document bounds"));
    }
    if let Some(rules) = &doc.lifecycle {
        rules.validate()?;
    }
    let mut items = BTreeSet::new();
    for item in &doc.items {
        if item.len == 0 || item.sha256 == [0; 32] || !items.insert(item.sha256) {
            return Err(Refused("invalid item"));
        }
    }
    let mut roles = BTreeMap::new();
    for r in &doc.recipients {
        canonical_reference(&r.id)?;
        if let Some(principal) = &r.principal_ref {
            canonical_reference(principal)?;
        }
        if roles.insert(&r.id, r.role).is_some()
            || r.email.len() > EMAIL_MAX_BYTES
            || !r.email.contains('@')
            || r.email.contains(['\r', '\n'])
            || !text_within(&r.name)
            || r.expires_at <= now
            || r.expires_at > doc.expires_at
        {
            return Err(Refused("invalid recipient"));
        }
        if let Some(basis) = &r.natural_person
            && (basis.trim().is_empty() || !text_within(basis) || !r.role.acts())
        {
            return Err(Refused("invalid natural-person requirement"));
        }
        if r.natural_person.is_some() && r.automated {
            return Err(Refused(
                "the law keeps this signature with a natural person",
            ));
        }
    }
    let mut fields = BTreeSet::new();
    for f in &doc.fields {
        canonical_reference(&f.id)?;
        let g = &f.geometry;
        if !fields.insert(&f.id)
            || !roles.get(&f.recipient).is_some_and(|role| role.acts())
            || f.item as usize >= doc.items.len()
            || g.page == 0
            || [g.x_percent, g.y_percent, g.width_percent, g.height_percent]
                .iter()
                .any(|v| !v.is_finite() || *v < 0.0 || *v > 100.0)
            || g.width_percent == 0.0
            || g.height_percent == 0.0
            || g.x_percent + g.width_percent > 100.0
            || g.y_percent + g.height_percent > 100.0
        {
            return Err(Refused("invalid field geometry or owner"));
        }
        match &f.meta {
            // The author's max_bytes is the form's contract.
            FieldMeta::Text { max_bytes } if *max_bytes == 0 => {
                return Err(Refused("invalid text field"));
            }
            FieldMeta::Select { options }
                if options.is_empty()
                    || options.len() > CHOICES_AT_MOST
                    || options.iter().any(|o| o.is_empty() || !text_within(o))
                    || options.iter().collect::<BTreeSet<_>>().len() != options.len() =>
            {
                return Err(Refused("invalid choices"));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Whether `value` fits `field`'s kind.
pub fn validate_value(field: &EsignField, value: &FieldValue) -> Checked<()> {
    let fits = match (&field.meta, value) {
        (FieldMeta::Signature | FieldMeta::Initials, FieldValue::Signature { image_ref }) => {
            return canonical_reference(image_ref);
        }
        (FieldMeta::Checkbox, FieldValue::Checked(_)) => true,
        (FieldMeta::Text { max_bytes }, FieldValue::Text(v)) => v.len() <= *max_bytes as usize,
        (FieldMeta::Select { options }, FieldValue::Text(v)) => options.contains(v),
        (FieldMeta::Email, FieldValue::Text(v)) => {
            v.len() <= EMAIL_MAX_BYTES && v.contains('@') && !v.contains(['\r', '\n'])
        }
        (FieldMeta::Date | FieldMeta::Name, FieldValue::Text(v)) => !v.is_empty() && text_within(v),
        _ => false,
    };
    if fits {
        Ok(())
    } else {
        Err(Refused("field value does not match field metadata"))
    }
}

/// The end of a request, or of a recipient's turn, that has none: no caller named one and no window is set. It is
/// also the window of the rules such a request is drafted under.
pub const NO_END: u64 = u64::MAX;

/// `body` under `rules`, as a request is drafted with its rules: a zero deadline of the request or of a recipient
/// is set from the window counted from `now` ([`NO_END`] where the rules set no window), and the rules are kept on
/// the draft.
pub fn with_lifecycle(
    body: &EsignDocument,
    now: u64,
    rules: &EsignLifecycleRules,
) -> Checked<EsignDocument> {
    rules.validate()?;
    let mut body = body.clone();
    let unset = body.expires_at == 0 || body.recipients.iter().any(|r| r.expires_at == 0);
    let expires = match rules.expiry_after_seconds {
        _ if !unset => 0,
        NO_END => NO_END,
        window => now.checked_add(window).ok_or(Refused("expiry overflow"))?,
    };
    if body.expires_at == 0 {
        body.expires_at = expires;
    }
    for recipient in &mut body.recipients {
        if recipient.expires_at == 0 {
            recipient.expires_at = body.expires_at.min(expires);
        }
    }
    body.lifecycle = Some(rules.clone());
    Ok(body)
}
