//! A turn of a lead whose line says `program`: each answer of its model is one program, and each act of the lead is a
//! function the program calls, as often and in what order it likes. The functions stand behind the program and are
//! made of calls of its own, so the Gate judges each call by itself and keeps a receipt of it. A refused one throws
//! `Denied` and one that waits for the Owner's yes throws `Held`, for the program to catch or to end on. Its reply
//! ends the turn in the room, and Talk lets nobody go on with a turn that ended.
//!
//! No program is run twice, whatever became of it: a turn that waits stays as it stands, and the next wake opens one of
//! its own. What a program there may ask for once more, a ruling or an order, has a name of its own and is made once.

use super::super::ports::{self, Begun, Hands, Probe, Speaker};
use super::super::program::{FENCE, run, script_in, written_in};
use super::super::resident::{Language, Line, Reply};
use super::super::speech;
use super::{FORMS, LeadProof, Stop, Turn};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_code_mode::typed_prepare::prepare_program;
use pack_context_board::verbs as board;
use pack_gpu_jobs::verbs as gpu;
use pack_notes::verbs as notes;
use pack_program::files;
use pack_talk::forms::{End, TurnSeen};
use pack_talk::verbs as talk;
use pack_tasks::verbs as tasks;
use serde::de::IgnoredAny;
use serde_json::json;
use std::collections::BTreeSet;

/// An act of the lead as its program calls it.
pub(super) struct Function {
    /// Its words by their names; one with a `?` may be left out.
    takes: &'static str,
    /// The verbs it calls, each by the name its text has for it.
    calls: &'static [(&'static str, Name)],
    /// Its text. `ROOM` and `TURN` in it are the lead's own.
    text: &'static [&'static str],
}

impl Function {
    /// The call of it, as the model is told.
    pub(super) fn called(&self, name: &str) -> String {
        format!("{name}({})", self.takes)
    }
}

pub(super) const FIND_NOTES: Function = Function {
    takes: "words",
    calls: &[("find", notes::FIND)],
    text: &["return await find({ words });"],
};

pub(super) const READ_NOTE: Function = Function {
    takes: "note",
    calls: &[("read", notes::BRIEF_VIEW)],
    text: &["return await read({ note });"],
};

pub(super) const READ_PINS: Function = Function {
    takes: "",
    calls: &[("read", board::ROOM_PIN_READ)],
    text: &["return await read({ room: ROOM });"],
};

pub(super) const READ_TASK: Function = Function {
    takes: "task",
    calls: &[("read", tasks::GET)],
    text: &["return await read({ task });"],
};

pub(super) const READ_TURN: Function = Function {
    takes: "turn",
    calls: &[("read", talk::READ_TURN)],
    text: &["return await read({ room: ROOM, turn });"],
};

pub(super) const READ_PINNED: Function = Function {
    takes: "document, at, offset?",
    calls: &[("read", super::READ_PINNED)],
    text: &["return await read(offset == null ? { document, at } : { document, at, offset });"],
};

pub(super) const READ_FILE: Function = Function {
    takes: "alias, path, commit?",
    calls: &[("read", files::READ)],
    text: &["return await read({ alias, path, commit: commit ?? null });"],
};

/// The same ruling of the same day comes from the same words: kept once more, it is the note that stands.
pub(super) const RULE: Function = Function {
    takes: "title, text",
    calls: &[("keep", notes::CREATE)],
    text: &[
        r#"if (![title, text].every((said) => typeof said === "string" && said.trim()))
    throw new globalThis.Denied("native.no_words", "a ruling has a title and text: none was kept");
const day = new Date().toISOString().slice(0, 10);
const words = `${day}\n${title}\n${text}`;
const byte = (_, at) => (words.charCodeAt(at >> 1) >> (8 * (at & 1))) & 255;
const origin = Array.from({ length: 2 * words.length }, byte);
return await keep({
    kind: "decision",
    title: `${day} ${title.trim()}`,
    text: `Decided ${day}: ${text}`,
    source: "Generated",
    origin: origin.length > 65536 ? null : origin,
});"#,
    ],
};

/// The vault makes the order of what the operator approved under its name; the lead brings the note of its request,
/// which there is one of for a ticket.
pub(super) const ORDER: Function = Function {
    takes: "name",
    calls: &[
        ("look", gpu::ORDER_APPROVED),
        ("keep", notes::CREATE),
        ("submit", gpu::ORDER_SUBMIT),
    ],
    text: &[r#"const seen = await look({ name });
if (seen.request) return seen;
const ticket = `ticket:${seen.ticket}`;
const { note } = await keep({
    kind: "observation",
    title: `request job: ${ticket}`,
    text: ticket,
    tags: ["request", "request-job"],
    source: "Generated",
    origin: Array.from(`request-job:${seen.ticket}`, (byte) => byte.charCodeAt(0)),
});
return await submit({ name, request: note });"#],
};

const SPEAKS: &[(&str, Name)] = &[("read", talk::READ_ROOM), ("post", talk::TURN_POST)];
const SPOKEN: &str = r#"if (typeof text !== "string" || !text.trim())
    throw new globalThis.Denied("native.no_words", "there were no words: nothing was said");
const { head } = await read({ room: ROOM, rows: 1 });
const placing = { room: ROOM, head, continues: TURN, addressed: [] };
return await post({ placing, parts: [{ text }], end });"#;

pub(super) const SAY: Function = Function {
    takes: "text",
    calls: SPEAKS,
    text: &[r#"const end = "Incomplete";"#, SPOKEN],
};

pub(super) const REPLY: Function = Function {
    takes: "text",
    calls: SPEAKS,
    text: &[r#"const end = "Complete";"#, SPOKEN],
};

/// What the model is told of its answers, above the functions on offer.
pub(super) fn contract(line: Line) -> String {
    let language = match line.language {
        Language::TypeScript => "TypeScript",
        Language::JavaScript => "JavaScript",
    };
    let whole = match line.reply {
        Reply::Bare => "Your whole reply is the program, with no fence and no word beside it.",
        Reply::OneFencedBlock => {
            "Your whole reply is one fenced block that holds the program, with no word beside it."
        }
    };
    format!(
        "You lead this room and were woken for ONE turn. Answer each ask with ONE program in \
        {language}. {whole} What you do are its calls of the functions below, whose names are \
        taken: `await` each. A refused one throws `Denied`, and one that waits for the Owner's yes \
        throws `Held`, each with its `word`: catch it to go on, or the program ends there. What \
        was done by then stands. `finish(<value>)` shows a value with the next ask and starts \
        nothing. The program has no TextDecoder, no Node, no DOM; `await help()` tells what it \
        has. Your reply ends the turn."
    )
}

/// The verbs a program is handed: those of the acts that the lead's definition names all of. The Gate still judges each
/// call under the standing Grants.
fn imports(named: &BTreeSet<Name>) -> Vec<Name> {
    let acts = FORMS.iter().filter(|form| form.is_within(named));
    let verbs = acts.flat_map(|form| form.function.calls);
    let verbs: BTreeSet<Name> = verbs.map(|(_, verb)| verb.clone()).collect();
    verbs.into_iter().collect()
}

/// The acts that a reply speaks of, as functions to stand behind its program: no others are kept with it. One that the
/// definition does not name is refused here, for it is handed no verb.
fn functions(reply: &str, named: &BTreeSet<Name>, room: Id, turn: Id) -> String {
    let mut all = String::new();
    for form in FORMS.iter().filter(|form| reply.contains(form.op)) {
        let (op, function) = (form.op, &form.function);
        let mut text: Vec<String> = vec![];
        if form.is_within(named) {
            let verbs = function.calls.iter();
            text.extend(verbs.map(|(name, verb)| {
                format!(r#"const {name} = (asked) => globalThis.__callVerb("{verb}", asked);"#)
            }));
            text.extend(function.text.iter().map(|text| text.to_string()));
        } else {
            let why = format!("{op} is not offered: the lead's definition does not name it");
            text.push(format!(
                r#"throw new globalThis.Denied("native.not_offered", "{why}");"#
            ));
        }
        let text = text
            .join("\n")
            .replace("ROOM", &json!(room).to_string())
            .replace("TURN", &json!(turn).to_string());
        let takes = function.takes.replace('?', "");
        all.push_str(&format!("async function {op}({takes}) {{\n{text}\n}}\n"));
    }
    all
}

/// The program in a reply that is one and nothing else, where it reads with its `functions` behind it. `Err` says why
/// nothing is run: the vault never hears of such a reply.
fn program_in<'a>(line: Line, reply: &'a str, functions: &str) -> Result<&'a str, String> {
    let script = script_in(line.reply, reply)?;
    let none = |why: &str| {
        Err(format!(
            "the reply is no program, and nothing was run: {why}"
        ))
    };
    if script
        .lines()
        .any(|line| line.trim_start().starts_with(FENCE))
    {
        return none("there is a fence in it, and all of it is to be the program");
    }
    if script.trim_start().starts_with('<') {
        return none("it is markup");
    }
    if serde_json::from_str::<IgnoredAny>(script).is_ok() {
        return none("it is JSON");
    }
    // By itself first: what stands behind it must not end what it left open.
    for text in [script, &format!("{script}\n{functions}")] {
        if let Err(why) = prepare_program(written_in(line.language), text, &BTreeSet::new()) {
            return none(&why.to_string());
        }
    }
    Ok(script)
}

impl Turn<'_> {
    /// Reads the turn at `end` at the door, holding through a silent door rather than failing and
    /// retrying if a hold intervened.
    fn read_turn_at(
        &self,
        binding: &speech::Binding,
        end: End,
        why: &str,
    ) -> Result<(TurnSeen, Option<Id>), Stop> {
        let (seen, _) = ports::prove_while_live(
            &self.delivery.permission,
            || {
                let mut speaker = Speaker::new(&self.lead.seats, String::new());
                match binding.read_at(&mut speaker, end) {
                    Some(found) => Probe::Done(found),
                    None if speaker.lost => Probe::Lost,
                    None => Probe::Refused(why.into()),
                }
            },
            || Stop::Permission,
        )?;
        Ok(seen)
    }

    /// Runs one answer of the model. True: its program ended the turn with the lead's reply, and the turn is over.
    pub(super) fn run(&mut self, reply: &str) -> Result<bool, Stop> {
        let (lead, delivery) = (self.lead, self.delivery);
        let functions = functions(reply, &self.named, lead.room, self.turn);
        let script = match program_in(self.line, reply, &functions) {
            Ok(script) => script,
            Err(why) => {
                self.observe(&why);
                return Ok(false);
            }
        };
        self.proved()?;
        #[cfg(test)]
        ports::observe(ports::Point::Program);
        let binding = self.binding();
        // A turn that another hand ended is no program's to go on with.
        self.read_turn_at(
            &binding,
            End::Incomplete,
            "the turn is not open as its own any more",
        )?;
        let proof = LeadProof {
            delivery: self.delivery,
            lead: self.lead,
            due: self.due,
            word: self.word,
            powers: &self.powers,
            route: &self.route,
        };
        let mut proof_stop = None;
        let mut proved = || {
            proof_stop = proof.proved().err();
            proof_stop.is_none()
        };
        let mut hands = Hands {
            seats: &lead.seats,
            journal: &mut self.journal,
            permission: &delivery.permission,
            proved: &mut proved,
        };
        let language = written_in(self.line.language);
        let input = json!({"room": lead.room, "turn": self.turn, "ask": self.asks});
        let ran = run(
            &mut hands,
            &binding,
            language,
            imports(&self.named),
            &input,
            script,
            &functions,
        );
        let (ran, waits) = match ran {
            Ok(ran) => ran,
            Err(stop) => {
                self.not_ended()?;
                return Err(proof_stop.unwrap_or_else(|| stop.why.into()));
            }
        };
        if !ran.open {
            let (seen, _) =
                self.read_turn_at(&binding, End::Complete, "the turn does not read as its own")?;
            self.closed(&seen)?;
            return Ok(true);
        }
        if waits {
            return Err(format!("program: {}", ran.observed.join("\n")).into());
        }
        for seen in &ran.observed {
            self.observe(seen);
        }
        if !ran.acts.is_empty() {
            self.observe(
                "a lead's acts are calls of its program: what this one handed back started nothing",
            );
        }
        Ok(false)
    }

    /// Keeps the end of the turn, which its program made, by the last words as they stand in the room.
    fn closed(&mut self, seen: &TurnSeen) -> Result<(), Stop> {
        let last = seen.messages.last().ok_or("the turn ended with no word")?;
        let words = last.text.as_deref().unwrap_or_default();
        let step = loop {
            let mark = match self.journal.current_mark(&self.delivery.permission) {
                Some(mark) => mark,
                None => self.proved()?,
            };
            let (session, next) = (&self.delivery.session, self.journal.next());
            let name = format!("native/{session}/close/{next}");
            match self
                .journal
                .begin_in("close", None, words.as_bytes(), &name, mark)
            {
                Begun::Step(step) => break step,
                Begun::Held => continue,
                Begun::Ended => return Err(Stop::Permission),
                Begun::Refused => {
                    return Err("the end of the turn was not kept in the journal".into());
                }
            }
        };
        self.journal
            .complete(&step, &last.message.to_hex())
            .then_some(())
            .ok_or_else(|| "the end of the turn was not kept in the journal".into())
    }
}
