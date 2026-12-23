//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-e-sign` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_e_sign as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::ActiveContent, pack_e_sign::seal_port::ActiveContent>("ActiveContent");
    kept.holds::<forms::CleanRequest, pack_e_sign::seal_port::CleanRequest>("CleanRequest");
    kept.holds::<forms::Cleaned, pack_e_sign::seal_port::Cleaned>("Cleaned");
    kept.holds::<forms::FieldGeometry, pack_e_sign::request_forms::FieldGeometry>("FieldGeometry");
    kept.holds::<Vec<forms::FieldMeta>, Vec<pack_e_sign::request_forms::FieldMeta>>(
        "FieldMeta, every case",
    );
    kept.holds::<forms::InspectRequest, pack_e_sign::seal_port::InspectRequest>("InspectRequest");
    kept.holds::<forms::Inspected, pack_e_sign::seal_port::Inspected>("Inspected");
    kept.holds::<forms::PageBox, pack_e_sign::seal_port::PageBox>("PageBox");
    kept.holds::<forms::RenewRequest, pack_e_sign::seal_port::RenewRequest>("RenewRequest");
    kept.holds::<Vec<forms::SealAnswer>, Vec<pack_e_sign::seal_port::SealAnswer>>(
        "SealAnswer, every case",
    );
    kept.holds::<forms::SealDegrade, pack_e_sign::seal_port::SealDegrade>("SealDegrade");
    kept.holds::<Vec<forms::SealDegradeReason>, Vec<pack_e_sign::seal_port::SealDegradeReason>>(
        "SealDegradeReason, every case",
    );
    kept.holds::<forms::SealField, pack_e_sign::seal_port::SealField>("SealField");
    kept.holds::<Vec<forms::SealProfile>, Vec<pack_e_sign::seal_port::SealProfile>>(
        "SealProfile, every case",
    );
    kept.holds::<forms::SealRequest, pack_e_sign::seal_port::SealRequest>("SealRequest");
    kept.holds::<Vec<forms::SealValue>, Vec<pack_e_sign::seal_port::SealValue>>(
        "SealValue, every case",
    );
    kept.holds::<Vec<forms::SealVerdict>, Vec<pack_e_sign::seal_port::SealVerdict>>(
        "SealVerdict, every case",
    );
    kept.holds::<forms::Sealed, pack_e_sign::seal_port::Sealed>("Sealed");
    kept.holds::<Vec<forms::Unable>, Vec<pack_e_sign::seal_port::Unable>>("Unable, every case");
    kept.holds::<forms::Verdict, pack_e_sign::seal_port::Verdict>("Verdict");
    kept.holds::<Vec<forms::VerifyAnswer>, Vec<pack_e_sign::seal_port::VerifyAnswer>>(
        "VerifyAnswer, every case",
    );
    kept.holds::<forms::VerifyRequest, pack_e_sign::seal_port::VerifyRequest>("VerifyRequest");
    kept.all_were_read();
}
