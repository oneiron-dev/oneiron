//! Which one agent a change is for. Waking the wrong one, or two, costs more than waking nobody and saying so.

use super::queue::{Kind, Signal};
use super::ranges::{By, Overlap, Writer};

/// Where an agent works.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    pub agent: String,
    pub branch: String,
    /// The commit its tree stands on.
    pub head: String,
    /// It is at work, and a wake would reach it.
    pub active: bool,
}

/// What a change is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    pub branch: String,
    /// The commit, where the change names one: who stands on another is not meant.
    pub head: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner<'a> {
    One(&'a str),
    Nobody,
    /// More than one fits: it is none of them.
    Unclear(Vec<&'a str>),
}

/// The one active agent a change is for.
pub fn owner<'a>(about: &About, seats: &'a [Seat]) -> Owner<'a> {
    let fits = |seat: &&Seat| {
        seat.active
            && seat.branch == about.branch
            && about.head.as_ref().is_none_or(|head| *head == seat.head)
    };
    let agents: Vec<&str> = seats
        .iter()
        .filter(fits)
        .map(|seat| seat.agent.as_str())
        .collect();
    match agents[..] {
        [] => Owner::Nobody,
        [one] => Owner::One(one),
        _ => Owner::Unclear(agents),
    }
}

/// Who is told of a change, and how. Where it is unclear whose it is, nobody is woken: each who could be meant finds a
/// note of it at the next wake, and the note says that it is unclear.
pub fn route(about: &About, seats: &[Seat], signal: &Signal) -> Vec<(String, Signal)> {
    match owner(about, seats) {
        Owner::One(agent) => vec![(agent.to_owned(), signal.clone())],
        Owner::Nobody => Vec::new(),
        Owner::Unclear(agents) => {
            let text = format!(
                "unclear which of {} agents on {} this is for, so none was woken. {}",
                agents.len(),
                about.branch,
                signal.text
            );
            agents
                .into_iter()
                .map(|agent| {
                    (
                        agent.to_owned(),
                        Signal {
                            kind: Kind::Noted,
                            text: text.clone(),
                            ..signal.clone()
                        },
                    )
                })
                .collect()
        }
    }
}

/// What the overlaps of one symbol or file say to each writer on it. Who comes after is told to look, and the first
/// one only that somebody does; where the place of a writer's code is not known, everybody is told that.
pub fn tell(
    key: &str,
    position: u64,
    report: &str,
    writers: &[Writer],
    overlaps: &[Overlap],
) -> Vec<(String, Signal)> {
    let signal = |lines, kind, from: &str, text: String| Signal {
        position,
        report: report.to_owned(),
        key: key.to_owned(),
        lines,
        kind,
        from: from.to_owned(),
        text,
        repeat: false,
        waiting: false,
    };
    let mut told = Vec::new();
    for overlap in overlaps {
        let (first, lines) = (&writers[overlap.first], Some(overlap.lines));
        let why = match overlap.by {
            By::Hold => "holds the symbol in the merge queue and lands first",
            By::FirstThere => "was at this code before you. Advice only: nothing waits",
        };
        for after in &overlap.after {
            told.push((
                writers[*after].id.clone(),
                signal(lines, Kind::Changed, &first.id, why.to_owned()),
            ));
            told.push((
                first.id.clone(),
                signal(
                    lines,
                    Kind::Noted,
                    &writers[*after].id,
                    "works on this code too and was told of you".to_owned(),
                ),
            ));
        }
    }
    let unknown = writers.iter().filter(|writer| writer.lines.is_none());
    for writer in unknown {
        for other in writers.iter().filter(|other| other.id != writer.id) {
            told.push((
                other.id.clone(),
                signal(
                    None,
                    Kind::Noted,
                    &writer.id,
                    "also works on this file; where in it is not known".to_owned(),
                ),
            ));
            if other.lines.is_some() {
                told.push((
                    writer.id.clone(),
                    signal(
                        None,
                        Kind::Noted,
                        &other.id,
                        "also works on this file; where your own change stands is not known"
                            .to_owned(),
                    ),
                ));
            }
        }
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_weave::overlap_wake::ranges::{Ranges, Stretch, overlaps};

    fn seat(agent: &str, branch: &str, head: &str) -> Seat {
        Seat {
            agent: agent.into(),
            branch: branch.into(),
            head: head.into(),
            active: true,
        }
    }

    fn signal() -> Signal {
        Signal {
            position: 3,
            report: "r".into(),
            key: "a.rs".into(),
            lines: None,
            kind: Kind::Changed,
            from: "ci".into(),
            text: "the run failed".into(),
            repeat: false,
            waiting: false,
        }
    }

    #[test]
    fn code_weave_a_change_wakes_its_one_owner_or_nobody() {
        let about = |head: Option<&str>| About {
            branch: "b".into(),
            head: head.map(str::to_owned),
        };
        let seats = [
            seat("ada", "b", "1"),
            seat("bo", "b", "2"),
            seat("cy", "c", "1"),
            Seat {
                active: false,
                ..seat("gone", "b", "1")
            },
        ];
        assert_eq!(owner(&about(Some("1")), &seats), Owner::One("ada"));
        assert_eq!(
            route(&about(Some("1")), &seats, &signal()),
            [("ada".to_owned(), signal())]
        );
        assert_eq!(owner(&about(Some("9")), &seats), Owner::Nobody);
        assert_eq!(
            owner(&about(None), &seats),
            Owner::Unclear(vec!["ada", "bo"])
        );
        let told = route(&about(None), &seats, &signal());
        assert_eq!(
            told.iter()
                .map(|(agent, _)| agent.as_str())
                .collect::<Vec<_>>(),
            ["ada", "bo"]
        );
        assert!(told.iter().all(|(_, signal)| !signal.wakes()
            && signal.text.starts_with("unclear which of 2 agents on b")));
    }

    #[test]
    fn code_weave_who_comes_after_is_woken_and_who_goes_first_is_not() {
        let lines = |from, to, since| Some(Ranges::of([(Stretch::new(from, to), since)]));
        let writer = |id: &str, lines| Writer {
            id: id.into(),
            change: None,
            lines,
            holds: Ranges::default(),
        };
        let writers = [
            writer("ada", lines(0, 9, 1)),
            writer("bo", lines(5, 12, 2)),
            writer("cy", None),
        ];
        let told = tell("a::f", 4, "r", &writers, &overlaps(&writers));
        let woken: Vec<&str> = told
            .iter()
            .filter(|(_, signal)| signal.wakes())
            .map(|(agent, _)| agent.as_str())
            .collect();
        assert_eq!(
            woken,
            ["bo"],
            "and code whose place is not known wakes nobody"
        );
        assert!(told.iter().any(|(agent, signal)| agent == "ada"
            && signal.from == "bo"
            && signal.lines == Some(Stretch::new(5, 9))));
        assert_eq!(
            told.iter()
                .filter(|(_, signal)| signal.from == "cy" && signal.lines.is_none())
                .count(),
            2
        );
        assert_eq!(told.iter().filter(|(agent, _)| agent == "cy").count(), 2);
    }
}
