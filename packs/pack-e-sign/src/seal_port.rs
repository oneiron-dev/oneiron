//! The port `esign.seal` this pack offers, and the forms of its five operations. One pack fills it for one call
//! (the Setting `esign.sealer` names it); the offering pack decides what a signature is and the filler makes the
//! sealed copy. The forms are written in the crate `forms-e-sign`, which a filler names. Shaped on the old seal port
//! (`EsignSealer`, `EsignSealRequest`, `EsignSealed`, `EsignVerdict`, `EsignSealerError` of the old store's
//! `blob_artifact/esign/sealer.rs`).
// CHOICE[SIGN-draw]: the fields and the evidence lines are drawn behind the port; this pack hands them over.

pub use forms_e_sign::{
    ActiveContent, CleanRequest, Cleaned, InspectRequest, Inspected, PageBox, RenewRequest,
    SealAnswer, SealDegrade, SealDegradeReason, SealField, SealProfile, SealRequest, SealValue,
    SealVerdict, Sealed, Unable, Verdict, VerifyAnswer, VerifyRequest,
};
