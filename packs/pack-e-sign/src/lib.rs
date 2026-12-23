//! The **e-sign** pack: what makes a signature on a frozen document count in the vault. The request, who may sign
//! and for whom, what the signer must see and say, and the evidence kept. The sealed copy is made behind the port
//! [`port::SEAL`], which another pack fills.
//!
//! A host adds the pack with [`declaration`] (data) and [`body`] (the compiled body). Every name the pack declares
//! is a constant of this file. The pure parts (the forms of a request, the fold of its events, the ceremony, the
//! rules that come with the pack, the template) are the modules named below; `PORTED.md` lists what each stands for.

mod body;
mod declaration;
pub mod event_chain;
pub mod forms;
pub mod html_template;
pub mod link_lifetime;
pub mod promise_moves;
pub mod request_fold;
pub mod request_forms;
pub mod rule_pack;
pub mod seal_port;
pub mod signature_image;
pub mod signing_ceremony;

#[cfg(test)]
mod tests;

pub use body::{EVENT_FIELD, EsignBody, PART_BYTES, coherent, day_text, event_hash, link_hash, values_hash};
pub use declaration::{RULES_SEED, RULES_SEED_VERSION, VERSION, declaration, disclosure_version};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("esign");

/// The port this pack offers and its five operations, all inside the vault. The forms are in [`seal_port`].
pub mod port {
    use core_pack_api::base::register::Name;
    pub const SEAL: Name = Name::new("esign.seal");
    /// The pages of a PDF: request [`crate::seal_port::InspectRequest`], answer [`crate::seal_port::Inspected`].
    pub const INSPECT: Name = Name::new("esign.seal.inspect");
    /// A PDF with its active content taken out: request `CleanRequest`, answer `Cleaned`.
    pub const CLEAN: Name = Name::new("esign.seal.clean");
    /// The sealed copy of one frozen item: request `SealRequest`, answer `SealAnswer`.
    pub const SEAL_ITEM: Name = Name::new("esign.seal.seal");
    /// The report on a sealed PDF: request `VerifyRequest`, answer `VerifyAnswer`.
    pub const VERIFY: Name = Name::new("esign.seal.verify");
    /// The renewal of a sealed PDF's own proof: request `RenewRequest`, answer `SealAnswer`.
    pub const RENEW: Name = Name::new("esign.seal.renew");
    pub const FORM_INSPECT_REQUEST: Name = Name::new("esign.form.seal.inspect_request");
    pub const FORM_INSPECTED: Name = Name::new("esign.form.seal.inspected");
    pub const FORM_CLEAN_REQUEST: Name = Name::new("esign.form.seal.clean_request");
    pub const FORM_CLEANED: Name = Name::new("esign.form.seal.cleaned");
    pub const FORM_SEAL_REQUEST: Name = Name::new("esign.form.seal.seal_request");
    pub const FORM_SEAL_ANSWER: Name = Name::new("esign.form.seal.seal_answer");
    pub const FORM_VERIFY_REQUEST: Name = Name::new("esign.form.seal.verify_request");
    pub const FORM_VERIFY_ANSWER: Name = Name::new("esign.form.seal.verify_answer");
    pub const FORM_RENEW_REQUEST: Name = Name::new("esign.form.seal.renew_request");
}

/// Its kinds of row, each in a table of its own of the same name.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One signing request: its state, the count of its events and the hash of the last one. Ids, states and
    /// moments, no word of content.
    pub const REQUEST: Name = Name::new("esign.request");
    /// One event of a request's chain: a record of Memory's (in Memory's own table), written once. It holds what
    /// the event says: names, addresses, values, evidence. The first event's record is the request's root (the
    /// request's id is that record's id); every later one is written from it, and all go with the request.
    pub const EVENT: Name = Name::new("esign.event");
    /// The place of one event in its request's chain: keyed by the request, the event's sequence and its hash; it
    /// holds the id of the event's record and no word of it. It goes with its request.
    pub const EVENT_REF: Name = Name::new("esign.event_ref");
    /// One frozen item of a request: the hash and length of its bytes; the row uses the bytes. It goes with its
    /// request.
    pub const ITEM: Name = Name::new("esign.item");
    /// One signature image of one recipient: PNG bytes this pack decoded and wrote again; the row uses them. It
    /// goes with its request.
    pub const SIGNATURE_IMAGE: Name = Name::new("esign.signature_image");
    /// One sealed copy of one item of a request: its hash, length and level; the row uses the sealed bytes. It
    /// goes with its request.
    pub const SEALED: Name = Name::new("esign.sealed");
    /// One link of an outsider (a recipient who names no person of the vault): the hash of the link, its recipient
    /// and how long it lives. It holds no link. It goes with its request.
    pub const LINK: Name = Name::new("esign.link");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const LIST: Name = Name::new("esign.list");
    pub const READ: Name = Name::new("esign.read");
    pub const VERIFY: Name = Name::new("esign.verify");
    /// A stretch of a frozen item's bytes, as the signers see it. Under the power `esign.read`.
    pub const ITEM_READ: Name = Name::new("esign.item.read");
    /// A stretch of a sealed copy's bytes. Under the power `esign.read`.
    pub const SEALED_READ: Name = Name::new("esign.sealed.read");
    pub const DRAFT: Name = Name::new("esign.draft");
    pub const FIELDS_PLACE: Name = Name::new("esign.fields.place");
    /// The recipients of a draft, whole; they replace the recipients set before.
    pub const RECIPIENTS_SET: Name = Name::new("esign.recipients.set");
    pub const DRAFT_DISCARD: Name = Name::new("esign.draft.discard");
    pub const SEND: Name = Name::new("esign.send");
    pub const EXTEND: Name = Name::new("esign.extend");
    pub const VOID: Name = Name::new("esign.void");
    /// A new sealed version of a sealed request, from the frozen original; the older one stays. An Owner's power.
    pub const RESEAL: Name = Name::new("esign.reseal");
    /// A person of the vault who is a recipient signs in their own name.
    pub const SIGN: Name = Name::new("esign.sign");
    /// A recipient's signature image, bound to that recipient before a field may name it.
    pub const SIGNATURE_PUT: Name = Name::new("esign.signature.put");
    /// The entry of the seal work; only the core calls it.
    pub const SEAL_STEP: Name = Name::new("esign.seal.step");
    /// The job armed for a request's window; its verb of the same name.
    pub const EXPIRE: Name = Name::new("esign.expire");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The pack that fills the port `esign.seal` for this vault, by its name; empty: no sealer here.
    pub const SEALER: Name = Name::new("esign.sealer");
    /// The level a seal is asked at: 0 to 3, lowest first.
    pub const SEAL_PROFILE: Name = Name::new("esign.seal.profile");
    /// The wait before the seal work is tried again, in milliseconds.
    pub const SEAL_RETRY_MS: Name = Name::new("esign.seal.retry_ms");
    /// The longest window of a request, in days: a request that names none takes it, a longer one is cut to it, and
    /// a signature after it is refused. Not set: a request ends when its sender says so, or never.
    pub const WINDOW: Name = Name::new("esign.window");
    /// The reminder steps a request is drafted under, in days: the first after, then every, none after.
    pub const REMIND_STEPS: Name = Name::new("esign.remind.steps");
    /// Whether signature reminders are sent for a request drafted under it.
    pub const REMIND_ON: Name = Name::new("esign.remind.on");
    /// Whether an automated sign act may sign: closed sends it to a human. RISKY.
    pub const AGENT_MAY_SIGN: Name = Name::new("esign.agent_may_sign");
}

/// The purposes its fingerprints are made under, each named once in the declaration.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::base::register::Name;
    /// The hash an event's row is named by in the row after it.
    pub const EVENT_HASH: Purpose = Purpose::new("esign.event_hash");
    /// The id that binds one seal to one item of one request.
    pub const SEAL_OPERATION: Purpose = Purpose::new("esign.seal_operation");
    /// The reference a field's value names a signature image by: the request, the recipient and the image's bytes.
    pub const SIGNATURE_IMAGE: Purpose = Purpose::new("esign.signature_image_ref");
    /// The hash a review names the values shown by: this recipient's current values, by field id.
    pub const REVIEW_VALUES: Purpose = Purpose::new("esign.review_values");
    /// The hash the vault keeps of an outsider's link, in the link's place.
    pub const LINK_HASH: Purpose = Purpose::new("esign.link_hash");
    pub const NAMES: &[Name] = &[Name::new("esign.event_hash"), Name::new("esign.seal_operation"), Name::new("esign.signature_image_ref"), Name::new("esign.review_values"), Name::new("esign.link_hash")];
}

/// The effect its writes reach: its own rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("esign.rows");
/// The effect of `esign.send`: the request is shown outside the vault.
pub const EFFECT_SENT_OUTSIDE: Name = Name::new("esign.sent_outside");

/// The words a receipt of a write ends in: the word of the last event the act wrote, under the pack's name.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const ALL: &[Name] = &[
        Name::new("esign.drafted"),
        Name::new("esign.frozen"),
        Name::new("esign.viewed"),
        Name::new("esign.access_verified"),
        Name::new("esign.field_saved"),
        Name::new("esign.reviewed"),
        Name::new("esign.signed"),
        Name::new("esign.declined"),
        Name::new("esign.voided"),
        Name::new("esign.expired"),
        Name::new("esign.extended"),
        Name::new("esign.completed"),
        Name::new("esign.rejected"),
        Name::new("esign.reseal_requested"),
        Name::new("esign.seal_failed"),
    ];

    /// The receipt word of an event's own word (`EsignEvent::receipt_word`), when the pack declares it.
    pub fn of(word: &str) -> Option<Name> {
        ALL.iter().find(|name| name.as_str().strip_prefix("esign.") == Some(word)).cloned()
    }
}

/// The words a refusal of this pack ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const UNREADABLE: Name = Name::new("esign.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("esign.no_such_entry");
    /// No request with that id at the call's place.
    pub const NO_SUCH_REQUEST: Name = Name::new("esign.no_such_request");
    /// The request, a field or a value breaks a rule of the request's form; the text says which.
    pub const REQUEST_INVALID: Name = Name::new("esign.request_invalid");
    pub const NOT_YOUR_TURN: Name = Name::new("esign.not_your_turn");
    /// The recipient's window ended: `esign.extend` opens it again.
    pub const WINDOW_ENDED: Name = Name::new("esign.window_ended");
    /// The request ended: no edit and no sign act.
    pub const REQUEST_ENDED: Name = Name::new("esign.request_ended");
    /// No pack fills the port here: the Setting `esign.sealer` names none, or the pack named is not installed.
    pub const NO_SEALER_HERE: Name = Name::new("esign.no_sealer_here");
    /// The frozen version is not the bytes the request was sent with.
    pub const VERSION_CHANGED: Name = Name::new("esign.version_changed");
    /// An automated sign act while the Setting `esign.agent_may_sign` is closed.
    pub const NEEDS_A_HUMAN: Name = Name::new("esign.needs_a_human");
    /// A review, a completion or a decline came from another body's call: a signer's act is the signer's own
    /// direct call, and no pack signs in a person's name.
    pub const NOT_A_DIRECT_ACT: Name = Name::new("esign.not_a_direct_act");
    /// What a review says was shown (the items' hashes, the recipient's fields, the rules' version) is not what
    /// the request holds, or the review says nothing of it.
    pub const REVIEW_MISMATCH: Name = Name::new("esign.review_mismatch");
    /// The verb is the Owner's own direct act: a Grant that names it gives it to nobody else.
    pub const OWNERS_DIRECT_ACT: Name = Name::new("esign.owners_direct_act");
    /// The sealer said the seal will not be made and named no code of its own: the code the event `seal_failed`
    /// then holds.
    pub const SEAL_NOT_MADE: Name = Name::new("esign.seal_not_made");
    /// A ceiling in code on a count or a size the caller chose; the text says which.
    pub const CEILING: Name = Name::new("esign.ceiling");
    /// Two events of the request name the same event before them (two machines each appended at one place). Both
    /// are kept; the request takes no signature, starts no seal and is not read until the fork is settled.
    pub const CHAIN_FORKED: Name = Name::new("esign.chain_forked");

    pub const ALL: &[Name] = &[UNREADABLE, NO_SUCH_ENTRY, NO_SUCH_REQUEST, REQUEST_INVALID, NOT_YOUR_TURN, WINDOW_ENDED, REQUEST_ENDED, NO_SEALER_HERE, VERSION_CHANGED, NEEDS_A_HUMAN, NOT_A_DIRECT_ACT, REVIEW_MISMATCH, OWNERS_DIRECT_ACT, SEAL_NOT_MADE, CEILING, CHAIN_FORKED];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> EsignBody {
    EsignBody::new()
}
