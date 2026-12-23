//! The forms of the port `esign.seal`, which the pack `esign` publishes: they are written once, in `forms-e-sign`, and
//! their path in this pack is this module.

pub use forms_e_sign::{
    ActiveContent, CleanRequest, Cleaned, FieldGeometry, FieldMeta, InspectRequest, Inspected,
    PageBox, RenewRequest, SealAnswer, SealDegrade, SealDegradeReason, SealField, SealProfile,
    SealRequest, SealValue, SealVerdict, Sealed, Unable, Verdict, VerifyAnswer, VerifyRequest,
};
