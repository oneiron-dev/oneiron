//! Each import goes back through the Gate as the caller. In particular, use the literal
//! bridge rather than a discovered global: a revoked verb must still reach the Gate for denial.
use super::{CallerPort, Name, Place, Refusal};
use pack_code_mode::{
    forms::{self, CodeSource, Execute, RunAnswer, RunState},
    typed_prepare::ProgramLanguage,
    verbs, words,
};
use serde::{Serialize, de::DeserializeOwned};

pub(super) fn execute(
    port: &mut dyn CallerPort,
    place: Place,
    code: String,
    import: Name,
    input: Vec<u8>,
) -> Result<RunAnswer, Refusal> {
    let request = Execute {
        language: ProgramLanguage::TypeScript,
        source: CodeSource::Outside {
            origin: "host-native-tools".into(),
        },
        framed: vec![],
        imports: vec![import],
        code,
        input,
    };
    let bytes = port.call_verb(verbs::EXECUTE, place, forms::encode(&request))?;
    forms::read(&bytes)
        .ok_or_else(|| Refusal::new(words::PROGRAM_FAILED, "Unreadable code mode answer"))
}

/// One call of `verb` at `place` as the port's caller, by a program of its own: the verb's answer, or the word that it
/// was refused with.
pub fn call<T: DeserializeOwned>(
    port: &mut dyn CallerPort,
    place: Place,
    verb: Name,
    args: &impl Serialize,
) -> Result<T, Refusal> {
    if port.is_direct() {
        // An answer may end in fields that a later form of it added.
        let answer = port.call_verb(verb.clone(), place, forms::encode(args))?;
        return postcard::from_bytes(&answer)
            .map_err(|_| Refusal::new(words::PROGRAM_FAILED, format!("Unreadable {verb} answer")));
    }
    // Only pack constants name imports here. Neither the assignment nor action supplies code.
    let code = format!(
        r#"
        try {{
            const value = await (globalThis as any).__callVerb("{verb}", JSON.parse(input));
            finish(JSON.stringify({{ Ok: value }}));
        }} catch (e) {{
            if (!(e instanceof Denied)) throw e;
            finish(JSON.stringify({{ Err: e.word }}));
        }}"#
    );
    let input = serde_json::to_vec(args)
        .map_err(|e| Refusal::new(words::INPUT_UNREADABLE, e.to_string()))?;
    let answer = execute(port, place, code, verb.clone(), input)?;
    match answer.state {
        RunState::AwaitingReview => Err(Refusal::new(
            words::REVIEW_NEEDED,
            "Outside code awaits review",
        )),
        RunState::Failed { word } => Err(Refusal::new(
            word,
            format!("Code mode failed calling {verb}"),
        )),
        RunState::Finished if answer.calls == 1 => {
            let reply: Result<T, Name> = serde_json::from_slice(&answer.output).map_err(|e| {
                Refusal::new(words::PROGRAM_FAILED, format!("Invalid {verb} answer: {e}"))
            })?;
            reply.map_err(|word| Refusal::new(word, format!("The Gate refused {verb}")))
        }
        state => Err(Refusal::new(
            words::PROGRAM_FAILED,
            format!("{verb} did not finish: {state:?}"),
        )),
    }
}
