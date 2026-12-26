//! One reply of a resident whose line says `program` (`super::resident::Line`): its text runs whole, as one program of
//! code mode and one step of the turn's journal. It reads, speaks and writes as often as it likes; the Gate judges each
//! of its calls by itself, and each leaves a receipt of its own. What is here hands the program over and tells the next
//! ask what became of it. It is never sent again: a step with no end stops every later step of its turn.

use super::ports::{Hands, Probe, Seats, Speaker, prove_while_live};
use super::resident::{Language, Line, Reply};
use super::{OBSERVED, speech};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use host_node::clock::native::Permission;
use pack_code_mode::call_journal::{CallAnswer, JournalEntry};
use pack_code_mode::forms::{
    CallsRead, CallsSlice, CodeSource, Execute, RunAnswer, RunState, read,
};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::verbs::CALLS_READ;
use pack_code_mode::words::{PROGRAM_FAILED, SCRIPT_REFUSED};
use pack_talk::forms::End;
use serde_json::{Value, value::RawValue};
use std::collections::BTreeSet;

/// How a program says a word in its turn: one more message of the turn its host opened. It stands behind the program,
/// whose line numbers stay its own, and it is no verb: its two calls are judged and kept as any others are.
const SAY: &str = r#"async function say(text) {
    const { room, turn } = JSON.parse(input);
    const { head } = await globalThis.__callVerb("talk.read.room", { room, rows: 1 });
    const placing = { room, head, continues: turn, addressed: [] };
    const said = { placing, parts: [{ text }], end: "Incomplete" };
    await globalThis.__callVerb("talk.turn.post", said);
}"#;

pub(crate) const FENCE: &str = "```";

/// How the thoughts of a model begin that its server left standing in its text.
const THOUGHTS: &str = "<think";

/// What stands over the calls of a run that ended before its program did.
const CALLS: &str = "
Its calls until then, as the run keeps them. \
One that is answered, erased, or done and not at hand is done, and stands:";

/// The most calls one observation can name: the shortest line of one takes this many bytes.
pub(crate) const NAMED: u64 = (OBSERVED / "\ncall 0 a: held".len()) as u64;

/// What one program came to.
#[derive(Debug)]
pub(crate) struct Ran {
    /// What the next ask is told: together no longer than one observation may be.
    pub observed: Vec<String>,
    /// What the program hands its caller to do, each the text of one JSON object, in the program's order.
    pub acts: Vec<String>,
    /// Whether the turn is still this session's own open one. Where it is not, the caller ends.
    pub open: bool,
}

/// Runs `reply` as the one program that the resident's `line` makes of it, with the verbs of `imports` to call. The
/// harness's `input` names the turn, under `room` and `turn`, and the number of the ask, by which the same text in two
/// asks is two steps. `Err`: the turn ends here, for the step was not its to make or nobody can tell what became of it.
pub(crate) fn step(
    hands: &mut Hands<'_>,
    turn: &speech::Binding,
    line: Line,
    imports: Vec<Name>,
    input: &Value,
    reply: &str,
) -> Result<Ran, Refusal> {
    let script = match script_in(line.reply, reply) {
        Ok(script) => script,
        Err(why) => {
            return Ok(Ran {
                observed: vec![why.into()],
                acts: vec![],
                open: true,
            });
        }
    };
    let language = written_in(line.language);
    let (ran, _) = run(hands, turn, language, imports, input, script, SAY)?;
    Ok(ran)
}

/// The same for the `script` that was found in a reply, with the functions of `behind` to call ([`SAY`], or those of
/// a harness that has more). Beside it, whether it waits for a yes: a call that ended the program, or the program
/// itself for its review.
pub(crate) fn run(
    hands: &mut Hands<'_>,
    turn: &speech::Binding,
    language: ProgramLanguage,
    imports: Vec<Name>,
    input: &Value,
    script: &str,
    behind: &str,
) -> Result<(Ran, bool), Refusal> {
    let program = Execute {
        code: format!("{script}\n{behind}"),
        input: input.to_string().into_bytes(),
        imports,
        source: CodeSource::Outside {
            origin: "native-program".into(),
        },
        framed: vec![],
        language,
    };
    let run = match hands.run(turn.place, &program) {
        Err(stop) if stop.word.as_str() == "native.stopped" => return Err(stop),
        run => run.and_then(|answer| {
            read::<RunAnswer>(&answer)
                .ok_or_else(|| Refusal::new(PROGRAM_FAILED, "its answer does not read"))
        }),
    };
    let left = ended_or_left(hands.seats, hands.permission, turn)?;
    let most = OBSERVED - left.map_or(0, str::len);
    let mut acts = vec![];
    let told = match &run {
        Ok(run) => {
            let said = String::from_utf8_lossy(&run.output);
            if run.state == RunState::Finished {
                acts = acts_in(&said);
            }
            told(hands.seats, turn.place, run, &said, acts.len(), most)
        }
        Err(why) => {
            let what = if why.word == SCRIPT_REFUSED {
                "the reply is no program, and nothing was run"
            } else {
                "the program was refused, and what it had done by then stands"
            };
            cut(&format!("{what}: {}: {}", why.word, why.why), most)
        }
    };
    let waits = |state| {
        matches!(
            state,
            RunState::EndedOnHeld { .. } | RunState::AwaitingReview
        )
    };
    let ran = Ran {
        observed: [Some(told), left.map(str::to_string)]
            .into_iter()
            .flatten()
            .collect(),
        acts,
        open: left.is_none(),
    };
    Ok((ran, run.is_ok_and(|run| waits(run.state))))
}

/// What a program is written in, as code mode names it.
pub(crate) fn written_in(language: Language) -> ProgramLanguage {
    match language {
        Language::TypeScript => ProgramLanguage::TypeScript,
        Language::JavaScript => ProgramLanguage::JavaScript,
    }
}

/// The verbs a program is handed: those its definition names, but for what the harness does by an act of its own, what
/// asks a model and what runs another program. The Gate still judges each call under the standing Grants.
pub(crate) fn imports(named: &BTreeSet<Name>, harness: &[Name]) -> Vec<Name> {
    let packs = [pack_model_routing::PACK, pack_code_mode::PACK];
    let kept =
        |verb: &&Name| !harness.contains(verb) && !packs.iter().any(|pack| verb.is_under(pack));
    named.iter().filter(kept).cloned().collect()
}

/// The program in a reply, or why there is none in it. Nothing is looked for in words around it, nor behind a model's
/// thoughts: they stay where they are, and what stands behind them is not run.
pub(crate) fn script_in(reply: Reply, text: &str) -> Result<&str, &'static str> {
    match reply {
        _ if text.trim_start().starts_with(THOUGHTS) => Err(
            "the reply begins with a thinking block, and that is no program: nothing was run. \
             Answer with the program alone",
        ),
        Reply::Bare if text.trim().is_empty() => {
            Err("the reply is empty: there is no program in it, and nothing was run")
        }
        Reply::Bare => Ok(text),
        Reply::OneFencedBlock => {
            fenced(text).ok_or("the reply is not one fenced block: nothing was run")
        }
    }
}

/// What stands inside `text` where it is one fence pair and nothing else: a first line of three backticks and at most
/// one word, a last line of three backticks, and no fence between them.
fn fenced(text: &str) -> Option<&str> {
    let (first, rest) = text.strip_suffix('\n').unwrap_or(text).split_once('\n')?;
    let (script, last) = rest.rsplit_once('\n')?;
    let word = first.strip_prefix(FENCE)?;
    let one_word = !word.contains(|c: char| c == '`' || c.is_whitespace());
    let another = script
        .lines()
        .any(|line| line.trim_start().starts_with(FENCE));
    (one_word && last == FENCE && !another && !script.trim().is_empty()).then_some(script)
}

/// The acts in what a program finished with: one JSON object, or an array of objects alone, each as it was written.
fn acts_in(said: &str) -> Vec<String> {
    let acts: Vec<&RawValue> = serde_json::from_str(said)
        .or_else(|_| serde_json::from_str(said).map(|act| vec![act]))
        .unwrap_or_default();
    if !acts.iter().all(|act| act.get().starts_with('{')) {
        return vec![];
    }
    acts.iter().map(|act| act.get().to_string()).collect()
}

/// What became of a run, in at most `most` bytes. Of one that ended before its program did, the calls it had settled by
/// then too, which one more read gives: what those did stands, and the next ask is not to do it again.
fn told(
    seats: &Seats,
    place: Place,
    run: &RunAnswer,
    said: &str,
    acts: usize,
    most: usize,
) -> String {
    // One line of JSON: no words of a program begin a line of the ask.
    let said = match said {
        "" => String::new(),
        said => format!(": {}", Value::from(said)),
    };
    let calls = run.calls;
    let ended = match &run.state {
        RunState::Finished => {
            let what = match acts {
                0 if said.is_empty() => " and answers nothing".to_string(),
                0 => " and answers".to_string(),
                acts => format!(" and hands back {acts} to do"),
            };
            return cut(
                &format!("the program finished (calls: {calls}){what}{said}"),
                most,
            );
        }
        RunState::AwaitingReview => {
            return "the program waits for a review, and nothing of it was run".into();
        }
        RunState::Failed { word } => format!("the program stopped (calls: {calls}): {word}{said}"),
        RunState::EndedOnHeld { .. } => {
            format!("the program ended (calls: {calls}) on a call that waits for the Owner's yes")
        }
        RunState::Expired => format!("the program ran out of its time (calls: {calls})"),
        state @ (RunState::Running | RunState::Cancelled) => {
            format!("the program has no end of its own (calls: {calls}): {state:?}")
        }
    };
    if calls == 0 {
        return cut(&ended, most);
    }
    let newest = CallsRead {
        run: run.run,
        from: calls.saturating_sub(NAMED),
        count: NAMED,
    };
    let room = most - ended.len().min(most / 2);
    let calls = match seats.read::<CallsSlice>(place, &CALLS_READ, &newest) {
        Some(read) => listed(&read.entries, room),
        None => "\nWhich calls those were does not read. What they did stands.".into(),
    };
    cut(&ended, most - calls.len()) + &calls
}

/// The calls of a run, in at most `most` bytes: the newest of them by number and verb and how each was answered, behind
/// one line that says how many older ones there are.
pub(crate) fn listed(calls: &[JournalEntry], most: usize) -> String {
    let older = |before: u64| match before {
        0 => String::new(),
        before => format!("\n... ({before} older calls omitted)"),
    };
    let mut first = calls.last().map_or(0, |call| call.number + 1);
    let mut lines = String::new();
    for call in calls.iter().rev() {
        let (number, verb) = (call.number, &call.verb);
        let line = format!("\ncall {number} {verb}: {}", said_of(&call.answer));
        if CALLS.len() + older(number).len() + line.len() + lines.len() > most {
            break;
        }
        lines.insert_str(0, &line);
        first = number;
    }
    format!("{CALLS}{}{lines}", older(first))
}

/// How a call was answered, in plain words and never with what. An answer that was kept is not opened.
fn said_of(answer: &CallAnswer) -> String {
    match answer {
        CallAnswer::AnswerWithheld | CallAnswer::Inline(_) => "answered".into(),
        CallAnswer::Kept { handle, len } => format!("answered (kept: {handle}, {len} bytes)"),
        CallAnswer::VerbRefused { word } | CallAnswer::GateRefused { word } => {
            format!("refused: {word}")
        }
        CallAnswer::Failed { word } => format!("failed: {word}"),
        CallAnswer::Held => "held".into(),
        CallAnswer::Erased => "erased".into(),
        CallAnswer::NotAtHand { word } => format!("done and not at hand: {word}"),
    }
}

/// `text` in at most `most` bytes, and that it was cut where it was.
fn cut(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_string();
    }
    let note = format!(" [cut here: {} bytes in all]", text.len());
    let end = text.floor_char_boundary(most.saturating_sub(note.len()));
    format!("{}{note}", &text[..end])
}

/// Why the turn is no longer the session's own open one, where the program ended or left it.
/// Holds through a silent door rather than mistaking a lost read for a changed turn.
fn ended_or_left(
    seats: &Seats,
    permission: &Permission,
    turn: &speech::Binding,
) -> Result<Option<&'static str>, Refusal> {
    let (left, _) = prove_while_live(
        permission,
        || {
            let mut talk = Speaker::new(seats, String::new());
            if turn.read_at(&mut talk, End::Incomplete).is_some() {
                return Probe::Done(None);
            }
            if talk.lost {
                return Probe::Lost;
            }
            if turn.read_at(&mut talk, End::Complete).is_some() {
                return Probe::Done(Some("the program ended the turn itself"));
            }
            if talk.lost {
                return Probe::Lost;
            }
            Probe::Done(Some(
                "the turn does not read as this session's own open one any more",
            ))
        },
        || Refusal::new(Name::new("native.stopped"), "the turn's permission ended"),
    )?;
    Ok(left)
}
