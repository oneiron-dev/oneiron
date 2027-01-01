use crate::{GraphBody as Reader, SpeakerRole, search::Corpus};

include!("../../recall_arm.rs");

type Document = (u64, String, SpeakerRole);

fn document(at: Moment, text: String, writer: Option<WriterClass>) -> Document {
    let role = match writer {
        Some(WriterClass::Human) => SpeakerRole::User,
        Some(WriterClass::Agent) => SpeakerRole::Assistant,
        _ => SpeakerRole::Unknown,
    };
    (at.0, text, role)
}

fn search(
    name: &Name,
    asked: &ArmAsked,
    rows: Vec<Document>,
    seeds: &[usize],
    _: usize,
    check: Check<'_>,
) -> Work<(Hits, bool)> {
    let hits = Corpus::from_rows(rows).search(name, asked, seeds, check)?;
    Ok((hits, false))
}
