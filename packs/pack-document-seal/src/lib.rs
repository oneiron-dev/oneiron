//! The pack `seal` (crate `pack-document-seal`): what makes a sealed copy of a PDF verifiable. It fills the port
//! `esign.seal` of the pack `esign` and keeps one kind of row, the sealing identity. Every name it declares is a
//! constant here.
// CHOICE[SEAL-1]: a pack with no registry row, behind one port: `esign` names it by its Setting `esign.sealer`.

pub mod binding;
pub mod body;
pub mod declaration;
pub mod forms;
pub mod level;
pub mod origins;
pub mod seal_port;

#[cfg(test)]
mod tests;

use core_pack_api::base::register::Name;

pub use body::{SealBody, body};
pub use declaration::{VERSION, declaration};

/// The pack's name: the value `esign`'s Setting `esign.sealer` holds to name this filler.
pub const PACK: Name = Name::new("seal");

/// The effect of the one write: the identity rows.
pub const EFFECT_ROWS: Name = Name::new("seal.rows");

/// The port this pack fills, spelt as its offerer `esign` publishes it (its NAMES, commit 34b5806e, unchanged at 59b8c44b).
// NAMES[e-sign]: copied from `pack_e_sign::port`; this crate cannot name that crate.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const SEAL: Name = Name::new("esign.seal");
    pub const INSPECT: Name = Name::new("esign.seal.inspect");
    pub const CLEAN: Name = Name::new("esign.seal.clean");
    pub const SEAL_ITEM: Name = Name::new("esign.seal.seal");
    pub const VERIFY: Name = Name::new("esign.seal.verify");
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

/// Its one kind of row, in a table of its own of the same name.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One sealing identity: a name, the public chain, the trust anchors, the handle of the key in Secret. Not the
    /// key. Erased with nothing: an old identity stays so that old seals verify.
    pub const IDENTITY: Name = Name::new("seal.identity");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// The report on any PDF, also one sealed elsewhere.
    pub const VERIFY: Name = Name::new("seal.verify");
    /// What a PDF holds: its pages and its active content. No key, no fetch.
    pub const INSPECT: Name = Name::new("seal.inspect");
    /// The vault's sealing identities.
    pub const IDENTITY_READ: Name = Name::new("seal.identity.read");
    /// Set one sealing identity (an Owner's power): a key Secret already holds, with its certificates.
    pub const IDENTITY_SET: Name = Name::new("seal.identity.set");
    /// The entries of the port `esign.seal`, one per operation; only the core calls them.
    pub const ENTRY_INSPECT: Name = Name::new("seal.entry.inspect");
    pub const ENTRY_CLEAN: Name = Name::new("seal.entry.clean");
    pub const ENTRY_SEAL: Name = Name::new("seal.entry.seal");
    pub const ENTRY_VERIFY: Name = Name::new("seal.entry.verify");
    pub const ENTRY_RENEW: Name = Name::new("seal.entry.renew");
    /// The entries, in the order of the port's operations.
    pub const ENTRIES: [Name; 5] = [ENTRY_INSPECT, ENTRY_CLEAN, ENTRY_SEAL, ENTRY_VERIFY, ENTRY_RENEW];
}

/// Its Settings, all at the vault.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The highest level a seal is made at (`seal.level.*`); by default the highest the set services allow.
    pub const LEVEL: Name = Name::new("seal.level");
    /// The time stamp services, in the order they are asked; each gets a hash and no document.
    pub const TIMESTAMP_SERVICES: Name = Name::new("seal.timestamp.services");
    /// Milliseconds each time stamp service is given before the next is asked.
    pub const TIMESTAMP_WAIT: Name = Name::new("seal.timestamp.wait");
    /// RISKY: the origins revocation proofs may be fetched from; an origin not listed is not asked.
    pub const REVOCATION_ORIGINS: Name = Name::new("seal.revocation.origins");
    /// The most bytes of an outside answer, by purpose (`aia`, `ocsp`, `crl`, `tsa`).
    pub const ANSWER_SIZE: Name = Name::new("seal.answer.size");
    /// RISKY: the identity that seals in the owner's name; none: `seal.no_identity`.
    pub const IDENTITY_DEFAULT: Name = Name::new("seal.identity.default");
    /// Seconds a time stamp's or a status answer's time may run ahead of the clock.
    pub const VERIFY_TIME_SKEW: Name = Name::new("seal.verify.time_skew");
}

/// The values of `seal.level`.
pub mod levels {
    use core_pack_api::base::register::Name;
    pub const HIGHEST: Name = Name::new("seal.level.highest");
    pub const BASELINE_B: Name = Name::new("seal.level.baseline_b");
    pub const BASELINE_T: Name = Name::new("seal.level.baseline_t");
    pub const BASELINE_LT: Name = Name::new("seal.level.baseline_lt");
}

/// Its refusal words.
pub mod words {
    use core_pack_api::base::register::Name;
    /// No sealing identity is set (`seal.identity.default`); none is generated.
    pub const NO_IDENTITY: Name = Name::new("seal.no_identity");
    /// The input does not read as its form, or names what the pack does not take.
    pub const INPUT_REFUSED: Name = Name::new("seal.input_refused");
    /// No organ runs on this machine: no PDF is parsed.
    pub const ORGAN_NOT_HERE: Name = Name::new("seal.organ_not_here");
    /// An identity of that name stands: it is never replaced, so that seals made with it still verify; a new key
    /// or algorithm comes as an identity of a new name.
    pub const IDENTITY_EXISTS: Name = Name::new("seal.identity_exists");
    pub const ALL: [Name; 4] = [NO_IDENTITY, INPUT_REFUSED, ORGAN_NOT_HERE, IDENTITY_EXISTS];
}
