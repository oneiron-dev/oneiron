//! A result printed as one sentence with its limits in it, and the six lines of what it does not say (the design,
//! part 4.2). The wording rule: no sentence says "verified" or "bug-free"; it says what holds, for which inputs, on
//! what, checked by which tool.

use crate::forms::{RefereeClass, Strength, Subject, Verdict, VerdictRow};

/// What a statement no check ran on reads.
pub const NOT_CHECKED: &str = "not checked on this tree";

fn strength(s: &Strength) -> String {
    match s {
        Strength::OneInput => "one input".to_owned(),
        Strength::Sample { inputs, seed } => format!("a sample of {inputs} inputs (seed {seed})"),
        Strength::UpToBound { bound } => format!("every input up to the bound {bound}"),
        Strength::EveryInput => "every input".to_owned(),
        Strength::UpToTheCommandsBound => "every input up to the bound the command gave (the harness states none)".to_owned(),
    }
}

fn class(c: RefereeClass) -> &'static str {
    match c {
        RefereeClass::Kernel => "kernel",
        RefereeClass::Solver => "solver",
        RefereeClass::BoundedSearch => "bounded search",
        RefereeClass::Sampler => "sampler",
        RefereeClass::Runner => "runner",
    }
}

fn subject(s: Subject) -> &'static str {
    match s {
        Subject::Binary => "the binary",
        Subject::Source => "the source",
        Subject::Model => "a model of the code",
    }
}

/// The row as one sentence. A row is judged first ([`crate::verdict::judged`]). The ban on the words "verified"
/// and "bug-free" covers what THIS PACK writes: the sentence's own words. The repository's own names it quotes (a
/// symbol, a path, a tool's name and version) are printed as the repository and the plan spell them.
pub fn sentence(row: &VerdictRow) -> String {
    let who = format!("{} in {}", row.statement.symbol, row.statement.file);
    let by = format!("{}, {}: {} {}", row.rung.word(), class(row.referee.class), row.referee.tool, row.referee.version);
    match row.verdict {
        Verdict::Holds => {
            let mut assumed = row.assumptions.clone();
            if row.subject == Subject::Model {
                assumed.insert(0, "the model matches the code".to_owned());
            }
            let assumed = if assumed.is_empty() { "nothing the tool lists".to_owned() } else { assumed.join("; ") };
            let bites = row.bites.map(|b| format!(" Caught {} of {} seeded faults.", b.caught, b.tried)).unwrap_or_default();
            format!("{who} holds for {} ({by}), on {}, at this tree, assuming: {assumed}.{bites}", strength(&row.strength), subject(row.subject))
        }
        Verdict::Violated => {
            let replay = match row.counterexample.as_ref() {
                Some(c) if !c.test_path.is_empty() => format!(": the plain test {} replays the input", c.test_path),
                Some(_) => ": the failing input is named by its digest; its plain test is owed".to_owned(),
                None => ": the tool kept no failing input; its plain test is owed".to_owned(),
            };
            format!("{who} is violated ({by}){replay}.")
        }
        Verdict::NoVerdict => format!("{who}: no verdict ({by}); neither passed nor failed."),
        Verdict::Error => format!("{who}: the tool could not run ({by}); neither passed nor failed."),
    }
}

/// The six lines under every `holds`: what it does not say. Empty for any other verdict.
pub fn not_said(row: &VerdictRow) -> Vec<String> {
    if row.verdict != Verdict::Holds {
        return Vec::new();
    }
    let starts = if row.entry_points.is_empty() { "the functions it names".to_owned() } else { row.entry_points.join(", ") };
    vec![
        format!("Other entry points: it starts from {starts} only."),
        format!("Inputs past the bound: it covers {} and no more.", strength(&row.strength)),
        "The machine and the compiler under it: it was checked on one platform and trusts the compiler below it.".to_owned(),
        "Outside code behind a stand-in, and callers that misuse the code, are not covered.".to_owned(),
        match row.bites {
            Some(b) => format!("Whether the statement says enough: it caught {} of {} seeded faults; nothing more says it.", b.caught, b.tried),
            None => "Whether the statement says enough: no fault trial has run.".to_owned(),
        },
        "Any other tree: the result is about this tree only.".to_owned(),
    ]
}
