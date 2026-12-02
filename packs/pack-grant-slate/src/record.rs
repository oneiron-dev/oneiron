//! The text of a slate's record: plain lines, one thing a line, its fields parted by tabs, so that Memory's readers
//! and its search read what an actor described. No mode is written here (the modes are in the slate's row) and no
//! line that restates the Owner's earlier answers (`draft::BY_EARLIER_ANSWERS` stands for it; `slate.read` works
//! the line out at each read).

use crate::body::SlateWords;
use crate::forms::{ActorKind, DataClass, Description, RowAsk, SlateRow, Subject, Thing};
use core_pack_api::base::fingerprint::Id;

const KINDS: [(ActorKind, &str); 4] =
    [(ActorKind::ToolServer, "tool server"), (ActorKind::ForeignAgent, "foreign agent"), (ActorKind::Pack, "pack"), (ActorKind::OwnAgent, "own agent")];
const CLASSES: [(DataClass, &str); 4] = [(DataClass::Public, "public"), (DataClass::Personal, "personal"), (DataClass::Secret, "secret"), (DataClass::Header, "header")];
const ASKS: [(RowAsk, &str); 3] = [(RowAsk::New, "new"), (RowAsk::AskedAgain, "asked again"), (RowAsk::Carried, "carried")];
/// A thing's marks, in the order of its fields.
const MARKS: [&str; 5] = ["read only", "destroys", "spends", "sends outward", "admitted by hand"];

fn word<T: PartialEq + Copy>(table: &[(T, &'static str)], value: T) -> &'static str {
    table.iter().find(|(v, _)| *v == value).map_or("", |(_, w)| w)
}

fn named<T: Copy>(table: &[(T, &'static str)], word: &str) -> Option<T> {
    table.iter().find(|(_, w)| *w == word).map(|(v, _)| *v)
}

fn hex(id: Id) -> String {
    id.to_stored().iter().map(|b| format!("{b:02x}")).collect()
}

fn id(text: &str) -> Option<Id> {
    let bytes: Option<Vec<u8>> = (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect();
    Id::from_stored(&bytes?)
}

/// A name is a caller's bytes: a tab or a line end inside it is written with a backslash.
fn escape(field: &str) -> String {
    field.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

fn unescape(field: &str) -> Option<String> {
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next()? {
                '\\' => '\\',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                _ => return None,
            },
            c => c,
        });
    }
    Some(out)
}

fn subject(s: &Subject) -> (&'static str, String) {
    match s {
        Subject::Thing(name) => ("thing", escape(name)),
        Subject::Elicitation => ("elicitation", String::new()),
    }
}

fn subject_of(kind: &str, name: &str) -> Option<Subject> {
    match kind {
        "thing" => Some(Subject::Thing(name.to_owned())),
        "elicitation" => Some(Subject::Elicitation),
        _ => None,
    }
}

/// The words as lines: the actor, its kind, its powers, its things, the rows and what dropped.
pub fn write(w: &SlateWords) -> String {
    let d = &w.description;
    let mut lines = vec![format!("actor\t{}", hex(d.actor)), format!("kind\t{}", word(&KINDS, d.kind))];
    if d.elicitation {
        lines.push("elicitation".into());
    }
    lines.extend(d.powers.iter().map(|p| format!("power\t{}", escape(p))));
    for t in &d.things {
        let marks = [t.read_only, t.destroys, t.spends, t.sends_outward, t.admitted_by_hand];
        let marks: Vec<&str> = MARKS.iter().zip(marks).filter(|(_, on)| *on).map(|(m, _)| *m).collect();
        let mut line = format!("thing\t{}\t{}\t{}\t{}", escape(&t.name), word(&CLASSES, t.data_class), marks.join(", "), hex(t.shape));
        t.header_parameters.iter().for_each(|h| line.extend(["\t", &escape(h)]));
        lines.push(line);
    }
    for r in &w.rows {
        let (kind, name) = subject(&r.subject);
        let shape = r.admitted_shape.map(hex).unwrap_or_default();
        lines.push(format!("row\t{kind}\t{name}\t{}\t{}\t{shape}\t{}", word(&CLASSES, r.shown), word(&ASKS, r.ask), escape(&r.reason)));
    }
    lines.extend(w.dropped.iter().map(subject).map(|(kind, name)| format!("dropped\t{kind}\t{name}")));
    lines.join("\n")
}

/// The lines back into words; a line outside the form reads as no words at all. The rows come back with no mode:
/// the slate's row holds the modes.
pub fn read(text: &str) -> Option<SlateWords> {
    let mut lines = text.split('\n');
    let actor = id(lines.next()?.strip_prefix("actor\t")?)?;
    let kind = named(&KINDS, lines.next()?.strip_prefix("kind\t")?)?;
    let mut w = SlateWords { description: Description { actor, kind, things: Vec::new(), elicitation: false, powers: Vec::new() }, rows: Vec::new(), dropped: Vec::new() };
    for line in lines {
        let fields: Vec<String> = line.split('\t').map(unescape).collect::<Option<_>>()?;
        match (fields[0].as_str(), &fields[1..]) {
            ("elicitation", []) => w.description.elicitation = true,
            ("power", [power]) => w.description.powers.push(power.clone()),
            ("thing", [name, class, marks, shape, headers @ ..]) => {
                let on = |mark: usize| marks.split(", ").any(|m| m == MARKS[mark]);
                w.description.things.push(Thing {
                    name: name.clone(),
                    data_class: named(&CLASSES, class)?,
                    header_parameters: headers.to_vec(),
                    read_only: on(0),
                    destroys: on(1),
                    spends: on(2),
                    sends_outward: on(3),
                    shape: id(shape)?,
                    admitted_by_hand: on(4),
                });
            }
            ("row", [kind, name, shown, ask, shape, reason]) => w.rows.push(SlateRow {
                subject: subject_of(kind, name)?,
                mode: None,
                shown: named(&CLASSES, shown)?,
                reason: reason.clone(),
                changed_by_owner: false,
                admitted_shape: if shape.is_empty() { None } else { Some(id(shape)?) },
                ask: named(&ASKS, ask)?,
            }),
            ("dropped", [kind, name]) => w.dropped.push(subject_of(kind, name)?),
            _ => return None,
        }
    }
    Some(w)
}
