//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-claim-extraction` publishes (`pack-entity-resolution` publishes those of
//! `resolve.read` and `resolve.bind_name`), and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_claim_extraction as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::Binding>, Vec<pack_entity_resolution::forms::Binding>>(
        "Binding, every case",
    );
    kept.holds::<forms::ByteSpan, pack_claim_extraction::forms::ByteSpan>("ByteSpan");
    kept.holds::<forms::Candidate, pack_claim_extraction::forms::Candidate>("Candidate");
    kept.holds::<forms::Cited, pack_claim_extraction::forms::Cited>("Cited");
    kept.holds::<forms::Earlier, pack_entity_resolution::forms::Earlier>("Earlier");
    kept.holds::<forms::Link, pack_entity_resolution::forms::Link>("Link");
    kept.holds::<Vec<forms::LinkState>, Vec<pack_entity_resolution::forms::LinkState>>(
        "LinkState, every case",
    );
    kept.holds::<Vec<forms::MadeFrom>, Vec<pack_claim_extraction::forms::MadeFrom>>(
        "MadeFrom, every case",
    );
    kept.holds::<forms::MentionAt, pack_entity_resolution::forms::MentionAt>("MentionAt");
    kept.holds::<Vec<forms::ReadArgs>, Vec<pack_entity_resolution::forms::ReadArgs>>(
        "ReadArgs, every case",
    );
    kept.holds::<forms::ReadOutput, pack_entity_resolution::forms::ReadOutput>("ReadOutput");
    kept.holds::<Vec<forms::Rung>, Vec<pack_entity_resolution::forms::Rung>>("Rung, every case");
    kept.holds::<forms::SourceAt, pack_claim_extraction::forms::SourceAt>("SourceAt");
    kept.holds::<Vec<forms::Speaker>, Vec<pack_claim_extraction::forms::Speaker>>(
        "Speaker, every case",
    );
    kept.holds::<Vec<forms::Subject>, Vec<pack_claim_extraction::forms::Subject>>(
        "Subject, every case",
    );
    kept.holds::<Vec<forms::BindName>, Vec<pack_entity_resolution::forms::BindName>>(
        "BindName, every case",
    );
    kept.holds::<forms::BindNameArgs, pack_entity_resolution::forms::BindNameArgs>("BindNameArgs");
    kept.holds::<forms::BindNameOutput, pack_entity_resolution::forms::BindNameOutput>(
        "BindNameOutput",
    );
    kept.all_were_read();
}
