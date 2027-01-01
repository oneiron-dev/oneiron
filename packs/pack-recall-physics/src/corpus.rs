use crate::{PhysicsBody as Reader, spinor, triband};

include!("../../recall_arm.rs");

type Document = (Moment, String);

fn document(at: Moment, text: String, _: Option<WriterClass>) -> Document {
    (at, text)
}

fn search(
    name: &Name,
    asked: &ArmAsked,
    rows: Vec<Document>,
    seeds: &[usize],
    k: usize,
    check: Check<'_>,
) -> Work<(Hits, bool)> {
    let (times, texts): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    if [
        arms::PHYSICS_TRIBAND,
        arms::PHYSICS_SLEEP,
        arms::PHYSICS_SEEDED,
        arms::PHYSICS_FAST,
    ]
    .contains(name)
    {
        let seconds: Vec<_> = times.iter().map(|at| at.0 as f64 / 1000.0).collect();
        Ok((
            triband::search(name, asked, &texts, &seconds, seeds, k, check)?,
            false,
        ))
    } else {
        spinor::search(name, asked, &texts, None, seeds, k, check)
    }
}
