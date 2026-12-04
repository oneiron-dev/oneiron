//! The forms of the pack's own verbs and of its one row. Postcard, fields in the order written here.
use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration states them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const PDF_ARGS: Name = Name::new("seal.form.pdf_args");
    pub const REPORT: Name = Name::new("seal.form.report");
    pub const INSPECTED: Name = Name::new("seal.form.inspected");
    pub const IDENTITY_READ_ARGS: Name = Name::new("seal.form.identity_read_args");
    pub const IDENTITIES: Name = Name::new("seal.form.identities");
    pub const IDENTITY_SET_ARGS: Name = Name::new("seal.form.identity_set_args");
    pub const IDENTITY_WRITTEN: Name = Name::new("seal.form.identity_written");
}

/// `seal.verify` and `seal.inspect`: the bytes of one PDF, handed in by a reader who holds them.
// CHOICE[SEAL-8]: the verb takes the bytes, not a reference to another pack's artifact: this pack reads no row of
// another pack, so a reader who may not read an artifact has no bytes of it to hand in through this pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfArgs {
    pub pdf: Vec<u8>,
}

/// `seal.identity.read`: nothing; every identity of the vault is answered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityReadArgs {}

/// The stored form of one sealing identity, by name: the public part only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityRow {
    /// The Owner's label of the identity; the value `seal.identity.default` names.
    pub name: String,
    /// The certificate chain, DER, the signer's own first: public.
    pub chain: Vec<Vec<u8>>,
    /// The trust anchors a seal by this identity is checked against, DER: public.
    pub anchors: Vec<Vec<u8>>,
    /// The handle of the key in Secret's custody: an id, never the key.
    // CHOICE[SEAL-3]: the key is Secret's; no key file is read.
    pub key: Id,
}

/// `seal.identity.read`: every identity of the vault, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identities {
    pub identities: Vec<IdentityRow>,
}

/// `seal.identity.set`: a new identity; a name that stands is refused (`seal.identity_exists`), never replaced.
pub type IdentitySetArgs = IdentityRow;

/// `seal.identity.set`: the name written; a write answers names and states, never certificates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityWritten {
    pub name: String,
}
